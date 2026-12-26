//! turns a .dex into a readable listing: classes, fields, methods, and the dalvik bytecode with strings, types, fields
//! and methods written out by name. not a decompiler, a disassembler. input is hostile, so everything is bounds checked

use crate::elf::u32at;
use std::collections::HashMap;

pub fn u16at(b: &[u8], o: usize) -> usize {
    b.get(o..o.wrapping_add(2)).map_or(0, |x| u16::from_le_bytes([x[0], x[1]]) as usize)
}

/// reads a .dex once, then hands back a string per class
pub struct Dex<'a> {
    pub b: &'a [u8],
    pub strings: Vec<&'a [u8]>,
    /// descriptor per type id
    pub types: Vec<usize>,
    /// (shorty, return type, params offset) per proto
    pub protos: Vec<(usize, usize, usize)>,
    /// (class type, type, name) per field
    pub fields: Vec<(usize, usize, usize)>,
    /// (class type, proto, name) per method
    pub methods: Vec<(usize, usize, usize)>,
}

/// uleb128, moves the cursor
pub fn uleb(b: &[u8], at: &mut usize) -> u32 {
    let (mut v, mut shift) = (0u32, 0);
    while let Some(c) = b.get(*at) {
        *at += 1;
        v |= ((c & 0x7f) as u32) << shift;
        shift += 7;
        if c & 0x80 == 0 || shift >= 32 {
            break;
        }
    }
    v
}

impl<'a> Dex<'a> {
    pub fn read(b: &'a [u8]) -> Option<Dex<'a>> {
        if !b.starts_with(b"dex\n") || b.len() < 0x70 {
            return None;
        }
        let ids = |size_at: usize, item: usize, _n: usize| {
            let (count, off) = (u32at(b, size_at) as usize, u32at(b, size_at + 4) as usize);
            // a count that doesn't fit the file is a lie
            (count <= b.len() / item).then_some(count).map(|count| (0..count).map(move |i| off + i * item).filter(move |o| o + item <= b.len() && o + item >= off))
        };
        let strings: Vec<&[u8]> = ids(0x38, 4, 1)?.map(|o| {
            let mut at = u32at(b, o) as usize;
            uleb(b, &mut at); // utf16 length, we go by the null instead
            let end = b.get(at..).map_or(at, |s| at + s.iter().position(|c| *c == 0).unwrap_or(0));
            b.get(at..end).unwrap_or(&[])
        }).collect();
        let types: Vec<usize> = ids(0x40, 4, 1)?.map(|o| u32at(b, o) as usize).collect();
        let protos = ids(0x48, 12, 1)?.map(|o| (u32at(b, o) as usize, u32at(b, o + 4) as usize, u32at(b, o + 8) as usize)).collect();
        let fields = ids(0x50, 8, 1)?.map(|o| (u16at(b, o), u16at(b, o + 2), u32at(b, o + 4) as usize)).collect();
        let methods = ids(0x58, 8, 1)?.map(|o| (u16at(b, o), u16at(b, o + 2), u32at(b, o + 4) as usize)).collect();
        Some(Dex { b, strings, types, protos, fields, methods })
    }

    pub fn string(&self, i: usize) -> String {
        String::from_utf8_lossy(self.strings.get(i).copied().unwrap_or(b"")).into_owned()
    }

    /// a type descriptor like "Ljava/lang/String;" or "[I"
    pub fn type_name(&self, i: usize) -> String {
        self.types.get(i).map_or_else(|| format!("type@{i}"), |s| self.string(*s))
    }

    /// the whole signature of a proto, like "(II)I"
    pub fn proto(&self, i: usize) -> String {
        let Some(&(_, ret, params)) = self.protos.get(i) else { return format!("proto@{i}") };
        let mut s = String::from("(");
        if params != 0 {
            // a method takes 255 things at most, a file that says more is lying
            let n = (u32at(self.b, params) as usize).min(255);
            for k in 0..n {
                s += &self.type_name(u16at(self.b, params + 4 + k * 2));
            }
        }
        s += ")";
        s + &self.type_name(ret)
    }

    pub fn field(&self, i: usize) -> String {
        let Some(&(cls, ty, name)) = self.fields.get(i) else { return format!("field@{i}") };
        format!("{}.{}:{}", self.type_name(cls), self.string(name), self.type_name(ty))
    }

    pub fn method(&self, i: usize) -> String {
        let Some(&(cls, proto, name)) = self.methods.get(i) else { return format!("method@{i}") };
        format!("{}.{}:{}", self.type_name(cls), self.string(name), self.proto(proto))
    }

    /// what one instruction refers to, written out
    fn reference(&self, kind: Ref, idx: usize) -> String {
        match kind {
            Ref::Str => format!("{:?}", self.string(idx)),
            Ref::Type => self.type_name(idx),
            Ref::Field => self.field(idx),
            Ref::Method => self.method(idx),
            Ref::Other => format!("@{idx}"),
        }
    }

    /// the whole file as readable text, one block per class. texts = what goes next to an instruction, by (where the code is, which one)
    pub fn listing(&self, texts: &HashMap<(usize, usize), String>) -> String {
        let mut out = String::new();
        for o in self.class_defs() {
            self.class(o, texts, &mut out);
        }
        out
    }

    pub fn class_defs(&self) -> Vec<usize> {
        let (count, off) = (u32at(self.b, 0x60) as usize, u32at(self.b, 0x64) as usize);
        (0..count.min(self.b.len() / 32)).map(|i| off + i * 32).filter(|o| o + 32 <= self.b.len()).collect()
    }

    /// everything in a class_def: (is it a method, which one, flags, where its code is)
    pub fn members(&self, o: usize, each: &mut dyn FnMut(bool, usize, u32, usize)) {
        let mut at = u32at(self.b, o.saturating_add(24)) as usize;
        if at == 0 || at >= self.b.len() {
            return;
        }
        // every entry is at least two bytes
        let n: Vec<u32> = (0..4).map(|_| uleb(self.b, &mut at).min(self.b.len() as u32 / 2)).collect();
        for (i, n) in n.into_iter().enumerate() {
            let mut idx = 0u32;
            for _ in 0..n {
                if at >= self.b.len() {
                    return;
                }
                idx = idx.wrapping_add(uleb(self.b, &mut at));
                let flags = uleb(self.b, &mut at);
                let code = if i > 1 { uleb(self.b, &mut at) as usize } else { 0 };
                each(i > 1, idx as usize, flags, code);
            }
        }
    }

    fn class(&self, o: usize, texts: &HashMap<(usize, usize), String>, out: &mut String) {
        let class_ty = u32at(self.b, o) as usize;
        let access = u32at(self.b, o + 4);
        let sup = u32at(self.b, o + 8) as usize;
        out.push_str(&format!("\n.class {}{}\n", flags(access, true), self.type_name(class_ty)));
        if sup != u32::MAX as usize {
            out.push_str(&format!(".super {}\n", self.type_name(sup)));
        }
        let data = u32at(self.b, o + 24) as usize;
        if data == 0 || data >= self.b.len() {
            return;
        }
        let mut at = data;
        // a count from a hostile file can be huge. every entry is at least two bytes, so the file length caps the loop
        let cap = self.b.len() as u32;
        let counts: Vec<u32> = (0..4).map(|_| uleb(self.b, &mut at).min(cap)).collect();
        // static fields, instance fields: each is idx_diff, access
        for (title, n) in [("static fields", counts[0]), ("instance fields", counts[1])] {
            let mut idx = 0u32;
            for k in 0..n {
                idx = idx.wrapping_add(uleb(self.b, &mut at));
                let acc = uleb(self.b, &mut at);
                if k == 0 {
                    out.push_str(&format!("\n    # {title}\n"));
                }
                out.push_str(&format!("    .field {}{}\n", flags(acc, false), self.field(idx as usize)));
            }
        }
        // direct methods, then virtual: idx_diff, access, code offset
        for (title, n) in [("direct methods", counts[2]), ("virtual methods", counts[3])] {
            let mut idx = 0u32;
            for k in 0..n {
                idx = idx.wrapping_add(uleb(self.b, &mut at));
                let acc = uleb(self.b, &mut at);
                let code = uleb(self.b, &mut at) as usize;
                if k == 0 {
                    out.push_str(&format!("\n    # {title}\n"));
                }
                out.push_str(&format!("\n    .method {}{}\n", flags(acc, false), self.method(idx as usize)));
                self.code(code, texts, out);
                out.push_str("    .end method\n");
            }
        }
    }

    fn code(&self, off: usize, texts: &HashMap<(usize, usize), String>, out: &mut String) {
        if off == 0 || off + 16 > self.b.len() {
            return;
        }
        let regs = u16at(self.b, off);
        let (ins, outs) = (u16at(self.b, off + 2), u16at(self.b, off + 4));
        let units = u32at(self.b, off + 12) as usize;
        let start = off + 16;
        let end = start.saturating_add(units * 2).min(self.b.len());
        out.push_str(&format!("        # registers={regs} ins={ins} outs={outs}\n"));
        let insns = &self.b[start..end];
        let mut pc = 0usize;
        while pc * 2 + 2 <= insns.len() {
            let before = pc;
            let line = self.one(insns, &mut pc);
            let text = texts.get(&(off, before)).map_or(String::new(), |t| format!("  # = {t:?}"));
            out.push_str(&format!("        {before:04x}: {line}{text}\n"));
            // a decoder that can't move on would spin forever
            if pc <= before {
                break;
            }
        }
    }

    /// one instruction, moves pc on by however many 16-bit units it took
    fn one(&self, b: &[u8], pc: &mut usize) -> String {
        let unit = |i: usize| u16at(b, (*pc + i) * 2);
        let w0 = unit(0);
        let (op, aa) = (w0 & 0xff, w0 >> 8);
        // a switch or array-data payload sits right in the code, after a branch to it. it isn't instructions, so count
        // its size and step over it, or the sweep decodes the data as garbage ops
        if op == 0 && (1..=3).contains(&aa) {
            let size = unit(1);
            let (what, units) = match aa {
                1 => ("packed-switch-data", 4 + size * 2),
                2 => ("sparse-switch-data", 2 + size * 4),
                // ident, element width, size as u32, then that many bytes rounded up to whole units
                _ => ("array-data", 4 + ((unit(2) | unit(3) << 16) * unit(1)).div_ceil(2)),
            };
            let count = if aa == 3 { unit(2) | unit(3) << 16 } else { size };
            *pc += units.max(1);
            return format!("{what} ({count} entries)");
        }
        let (a, bn) = (aa & 0xf, aa >> 4);
        let (name, fmt) = OPS[op as usize];
        let signed16 = |v: usize| v as u16 as i16 as i64;
        let out = match fmt {
            F::F10x => {
                *pc += 1;
                name.to_string()
            }
            F::F12x => {
                *pc += 1;
                format!("{name} v{a}, v{bn}")
            }
            F::F11n => {
                *pc += 1;
                format!("{name} v{a}, #{}", (bn as u8 as i8) << 4 >> 4)
            }
            F::F11x => {
                *pc += 1;
                format!("{name} v{aa}")
            }
            F::F10t => {
                let t = *pc as i64 + (aa as u8 as i8 as i64);
                *pc += 1;
                format!("{name} {t:04x}")
            }
            F::F20t => {
                let t = *pc as i64 + signed16(unit(1));
                *pc += 2;
                format!("{name} {t:04x}")
            }
            F::F22x => {
                let v = format!("{name} v{aa}, v{}", unit(1));
                *pc += 2;
                v
            }
            F::F21t => {
                let t = *pc as i64 + signed16(unit(1));
                *pc += 2;
                format!("{name} v{aa}, {t:04x}")
            }
            F::F21s => {
                let v = format!("{name} v{aa}, #{}", signed16(unit(1)));
                *pc += 2;
                v
            }
            F::F21h => {
                // the literal is the top 16 bits of a 32- or 64-bit value
                let shift = if op == 0x15 { 16 } else { 48 };
                let v = format!("{name} v{aa}, #{:#x}", (signed16(unit(1))) << shift);
                *pc += 2;
                v
            }
            F::F21c(r) => {
                let v = format!("{name} v{aa}, {}", self.reference(r, unit(1)));
                *pc += 2;
                v
            }
            F::F23x => {
                let w = unit(1);
                let v = format!("{name} v{aa}, v{}, v{}", w & 0xff, w >> 8);
                *pc += 2;
                v
            }
            F::F22b => {
                let w = unit(1);
                let v = format!("{name} v{aa}, v{}, #{}", w & 0xff, (w >> 8) as u8 as i8);
                *pc += 2;
                v
            }
            F::F22t => {
                let t = *pc as i64 + signed16(unit(1));
                *pc += 2;
                format!("{name} v{a}, v{bn}, {t:04x}")
            }
            F::F22s => {
                let v = format!("{name} v{a}, v{bn}, #{}", signed16(unit(1)));
                *pc += 2;
                v
            }
            F::F22c(r) => {
                let v = format!("{name} v{a}, v{bn}, {}", self.reference(r, unit(1)));
                *pc += 2;
                v
            }
            F::F30t => {
                let t = *pc as i64 + (unit(1) as i64 | (unit(2) as i64) << 16) as i32 as i64;
                *pc += 3;
                format!("{name} {t:04x}")
            }
            F::F31t => {
                let t = *pc as i64 + ((unit(1) | unit(2) << 16) as i64);
                *pc += 3;
                format!("{name} v{aa}, {t:04x}")
            }
            F::F31i => {
                let v = format!("{name} v{aa}, #{}", (unit(1) | unit(2) << 16) as i32);
                *pc += 3;
                v
            }
            F::F31c => {
                let v = format!("{name} v{aa}, {}", self.reference(Ref::Str, unit(1) | unit(2) << 16));
                *pc += 3;
                v
            }
            F::F32x => {
                let v = format!("{name} v{}, v{}", unit(1), unit(2));
                *pc += 3;
                v
            }
            F::F35c(r) => {
                let (count, g) = (bn, a);
                let w = unit(2);
                let regs = [w & 0xf, w >> 4 & 0xf, w >> 8 & 0xf, w >> 12 & 0xf, g];
                let list = regs.iter().take(count as usize).map(|v| format!("v{v}")).collect::<Vec<_>>().join(", ");
                let v = format!("{name} {{{list}}}, {}", self.reference(r, unit(1)));
                *pc += 3;
                v
            }
            F::F3rc(r) => {
                let (count, first) = (aa, unit(2));
                let list = (0..count).map(|k| format!("v{}", first + k)).collect::<Vec<_>>().join(", ");
                let v = format!("{name} {{{list}}}, {}", self.reference(r, unit(1)));
                *pc += 3;
                v
            }
            F::F51l => {
                let lo = (unit(1) | unit(2) << 16) as u64 | ((unit(3) | unit(4) << 16) as u64) << 32;
                let v = format!("{name} v{aa}, #{}", lo as i64);
                *pc += 5;
                v
            }
            F::F45cc => {
                // invoke-polymorphic: like 35c but a method and a proto
                let (count, g) = (bn, a);
                let w = unit(2);
                let regs = [w & 0xf, w >> 4 & 0xf, w >> 8 & 0xf, w >> 12 & 0xf, g];
                let list = regs.iter().take(count as usize).map(|v| format!("v{v}")).collect::<Vec<_>>().join(", ");
                let v = format!("{name} {{{list}}}, {}, {}", self.method(unit(1)), self.proto(unit(3)));
                *pc += 4;
                v
            }
            F::F4rcc => {
                let (count, first) = (aa, unit(2));
                let list = (0..count).map(|k| format!("v{}", first + k)).collect::<Vec<_>>().join(", ");
                let v = format!("{name} {{{list}}}, {}, {}", self.method(unit(1)), self.proto(unit(3)));
                *pc += 4;
                v
            }
            F::Unknown => {
                *pc += 1;
                format!("{name} ; {w0:04x}")
            }
        };
        out
    }
}

/// which pool a c-format instruction points into
#[derive(Clone, Copy)]
pub enum Ref {
    Str,
    Type,
    Field,
    Method,
    Other,
}

/// dalvik instruction formats, enough of them for every real opcode
#[derive(Clone, Copy)]
pub enum F {
    F10x,
    F12x,
    F11n,
    F11x,
    F10t,
    F20t,
    F22x,
    F21t,
    F21s,
    F21h,
    F21c(Ref),
    F23x,
    F22b,
    F22t,
    F22s,
    F22c(Ref),
    F30t,
    F31t,
    F31i,
    F31c,
    F32x,
    F35c(Ref),
    F3rc(Ref),
    F51l,
    F45cc,
    F4rcc,
    Unknown,
}

/// access flags, written out. a class keeps interface/abstract, a member keeps the rest
fn flags(f: u32, class: bool) -> String {
    const NAMES: [(u32, &str); 15] = [
        (0x1, "public"), (0x2, "private"), (0x4, "protected"), (0x8, "static"), (0x10, "final"), (0x20, "synchronized"), (0x40, "volatile"),
        (0x80, "transient"), (0x100, "native"), (0x200, "interface"), (0x400, "abstract"), (0x800, "strictfp"), (0x1000, "synthetic"), (0x4000, "enum"), (0x10000, "constructor"),
    ];
    let mut s = String::new();
    for (bit, name) in NAMES {
        // volatile and bridge share a bit, transient and varargs too, but the common reading is fine for a listing
        let hide = class && matches!(bit, 0x40 | 0x80 | 0x100 | 0x10000);
        if f & bit != 0 && !hide {
            s += name;
            s += " ";
        }
    }
    s
}

use F::*;
use Ref::{Field as RF, Method as RM, Str as RS, Type as RT};

/// op -> (mnemonic, format). every real opcode; the gaps are "unknown". the big const payloads (switch, array data)
/// are left as a branch target, enough to read the flow without reprinting the table
pub const OPS: [(&str, F); 256] = {
    let mut t = [("unknown", Unknown); 256];
    macro_rules! set {
        ($($op:literal $name:literal $fmt:expr,)*) => { $(t[$op] = ($name, $fmt);)* };
    }
    set! {
        0x00 "nop" F10x, 0x01 "move" F12x, 0x02 "move/from16" F22x, 0x03 "move/16" F32x,
        0x04 "move-wide" F12x, 0x05 "move-wide/from16" F22x, 0x06 "move-wide/16" F32x,
        0x07 "move-object" F12x, 0x08 "move-object/from16" F22x, 0x09 "move-object/16" F32x,
        0x0a "move-result" F11x, 0x0b "move-result-wide" F11x, 0x0c "move-result-object" F11x, 0x0d "move-exception" F11x,
        0x0e "return-void" F10x, 0x0f "return" F11x, 0x10 "return-wide" F11x, 0x11 "return-object" F11x,
        0x12 "const/4" F11n, 0x13 "const/16" F21s, 0x14 "const" F31i, 0x15 "const/high16" F21h,
        0x16 "const-wide/16" F21s, 0x17 "const-wide/32" F31i, 0x18 "const-wide" F51l, 0x19 "const-wide/high16" F21h,
        0x1a "const-string" F21c(RS), 0x1b "const-string/jumbo" F31c, 0x1c "const-class" F21c(RT),
        0x1d "monitor-enter" F11x, 0x1e "monitor-exit" F11x, 0x1f "check-cast" F21c(RT),
        0x20 "instance-of" F22c(RT), 0x21 "array-length" F12x, 0x22 "new-instance" F21c(RT), 0x23 "new-array" F22c(RT),
        0x24 "filled-new-array" F35c(RT), 0x25 "filled-new-array/range" F3rc(RT), 0x26 "fill-array-data" F31t,
        0x27 "throw" F11x, 0x28 "goto" F10t, 0x29 "goto/16" F20t, 0x2a "goto/32" F30t,
        0x2b "packed-switch" F31t, 0x2c "sparse-switch" F31t,
        0x2d "cmpl-float" F23x, 0x2e "cmpg-float" F23x, 0x2f "cmpl-double" F23x, 0x30 "cmpg-double" F23x, 0x31 "cmp-long" F23x,
        0x32 "if-eq" F22t, 0x33 "if-ne" F22t, 0x34 "if-lt" F22t, 0x35 "if-ge" F22t, 0x36 "if-gt" F22t, 0x37 "if-le" F22t,
        0x38 "if-eqz" F21t, 0x39 "if-nez" F21t, 0x3a "if-ltz" F21t, 0x3b "if-gez" F21t, 0x3c "if-gtz" F21t, 0x3d "if-lez" F21t,
        0x44 "aget" F23x, 0x45 "aget-wide" F23x, 0x46 "aget-object" F23x, 0x47 "aget-boolean" F23x, 0x48 "aget-byte" F23x, 0x49 "aget-char" F23x, 0x4a "aget-short" F23x,
        0x4b "aput" F23x, 0x4c "aput-wide" F23x, 0x4d "aput-object" F23x, 0x4e "aput-boolean" F23x, 0x4f "aput-byte" F23x, 0x50 "aput-char" F23x, 0x51 "aput-short" F23x,
        0x52 "iget" F22c(RF), 0x53 "iget-wide" F22c(RF), 0x54 "iget-object" F22c(RF), 0x55 "iget-boolean" F22c(RF), 0x56 "iget-byte" F22c(RF), 0x57 "iget-char" F22c(RF), 0x58 "iget-short" F22c(RF),
        0x59 "iput" F22c(RF), 0x5a "iput-wide" F22c(RF), 0x5b "iput-object" F22c(RF), 0x5c "iput-boolean" F22c(RF), 0x5d "iput-byte" F22c(RF), 0x5e "iput-char" F22c(RF), 0x5f "iput-short" F22c(RF),
        0x60 "sget" F21c(RF), 0x61 "sget-wide" F21c(RF), 0x62 "sget-object" F21c(RF), 0x63 "sget-boolean" F21c(RF), 0x64 "sget-byte" F21c(RF), 0x65 "sget-char" F21c(RF), 0x66 "sget-short" F21c(RF),
        0x67 "sput" F21c(RF), 0x68 "sput-wide" F21c(RF), 0x69 "sput-object" F21c(RF), 0x6a "sput-boolean" F21c(RF), 0x6b "sput-byte" F21c(RF), 0x6c "sput-char" F21c(RF), 0x6d "sput-short" F21c(RF),
        0x6e "invoke-virtual" F35c(RM), 0x6f "invoke-super" F35c(RM), 0x70 "invoke-direct" F35c(RM), 0x71 "invoke-static" F35c(RM), 0x72 "invoke-interface" F35c(RM),
        0x74 "invoke-virtual/range" F3rc(RM), 0x75 "invoke-super/range" F3rc(RM), 0x76 "invoke-direct/range" F3rc(RM), 0x77 "invoke-static/range" F3rc(RM), 0x78 "invoke-interface/range" F3rc(RM),
        0x7b "neg-int" F12x, 0x7c "not-int" F12x, 0x7d "neg-long" F12x, 0x7e "not-long" F12x, 0x7f "neg-float" F12x,
        0x80 "neg-double" F12x, 0x81 "int-to-long" F12x, 0x82 "int-to-float" F12x, 0x83 "int-to-double" F12x,
        0x84 "long-to-int" F12x, 0x85 "long-to-float" F12x, 0x86 "long-to-double" F12x, 0x87 "float-to-int" F12x,
        0x88 "float-to-long" F12x, 0x89 "float-to-double" F12x, 0x8a "double-to-int" F12x, 0x8b "double-to-long" F12x,
        0x8c "double-to-float" F12x, 0x8d "int-to-byte" F12x, 0x8e "int-to-char" F12x, 0x8f "int-to-short" F12x,
        0x90 "add-int" F23x, 0x91 "sub-int" F23x, 0x92 "mul-int" F23x, 0x93 "div-int" F23x, 0x94 "rem-int" F23x, 0x95 "and-int" F23x, 0x96 "or-int" F23x, 0x97 "xor-int" F23x, 0x98 "shl-int" F23x, 0x99 "shr-int" F23x, 0x9a "ushr-int" F23x,
        0x9b "add-long" F23x, 0x9c "sub-long" F23x, 0x9d "mul-long" F23x, 0x9e "div-long" F23x, 0x9f "rem-long" F23x, 0xa0 "and-long" F23x, 0xa1 "or-long" F23x, 0xa2 "xor-long" F23x, 0xa3 "shl-long" F23x, 0xa4 "shr-long" F23x, 0xa5 "ushr-long" F23x,
        0xa6 "add-float" F23x, 0xa7 "sub-float" F23x, 0xa8 "mul-float" F23x, 0xa9 "div-float" F23x, 0xaa "rem-float" F23x, 0xab "add-double" F23x, 0xac "sub-double" F23x, 0xad "mul-double" F23x, 0xae "div-double" F23x, 0xaf "rem-double" F23x,
        0xb0 "add-int/2addr" F12x, 0xb1 "sub-int/2addr" F12x, 0xb2 "mul-int/2addr" F12x, 0xb3 "div-int/2addr" F12x, 0xb4 "rem-int/2addr" F12x, 0xb5 "and-int/2addr" F12x, 0xb6 "or-int/2addr" F12x, 0xb7 "xor-int/2addr" F12x, 0xb8 "shl-int/2addr" F12x, 0xb9 "shr-int/2addr" F12x, 0xba "ushr-int/2addr" F12x,
        0xbb "add-long/2addr" F12x, 0xbc "sub-long/2addr" F12x, 0xbd "mul-long/2addr" F12x, 0xbe "div-long/2addr" F12x, 0xbf "rem-long/2addr" F12x, 0xc0 "and-long/2addr" F12x, 0xc1 "or-long/2addr" F12x, 0xc2 "xor-long/2addr" F12x, 0xc3 "shl-long/2addr" F12x, 0xc4 "shr-long/2addr" F12x, 0xc5 "ushr-long/2addr" F12x,
        0xc6 "add-float/2addr" F12x, 0xc7 "sub-float/2addr" F12x, 0xc8 "mul-float/2addr" F12x, 0xc9 "div-float/2addr" F12x, 0xca "rem-float/2addr" F12x, 0xcb "add-double/2addr" F12x, 0xcc "sub-double/2addr" F12x, 0xcd "mul-double/2addr" F12x, 0xce "div-double/2addr" F12x, 0xcf "rem-double/2addr" F12x,
        0xd0 "add-int/lit16" F22s, 0xd1 "rsub-int" F22s, 0xd2 "mul-int/lit16" F22s, 0xd3 "div-int/lit16" F22s, 0xd4 "rem-int/lit16" F22s, 0xd5 "and-int/lit16" F22s, 0xd6 "or-int/lit16" F22s, 0xd7 "xor-int/lit16" F22s,
        0xd8 "add-int/lit8" F22b, 0xd9 "rsub-int/lit8" F22b, 0xda "mul-int/lit8" F22b, 0xdb "div-int/lit8" F22b, 0xdc "rem-int/lit8" F22b, 0xdd "and-int/lit8" F22b, 0xde "or-int/lit8" F22b, 0xdf "xor-int/lit8" F22b, 0xe0 "shl-int/lit8" F22b, 0xe1 "shr-int/lit8" F22b, 0xe2 "ushr-int/lit8" F22b,
        0xfa "invoke-polymorphic" F45cc, 0xfb "invoke-polymorphic/range" F4rcc,
        0xfc "invoke-custom" F35c(RM), 0xfd "invoke-custom/range" F3rc(RM), 0xfe "const-method-handle" F21c(Ref::Other), 0xff "const-method-type" F21c(Ref::Other),
    }
    t
};

#[cfg(test)]
mod tests {
    use super::Dex;
    use std::process::Command;

    /// a Dex with made-up pools, so one instruction can be decoded on its own
    fn fake<'a>(b: &'a [u8], strings: Vec<&'a [u8]>, methods: Vec<(usize, usize, usize)>, fields: Vec<(usize, usize, usize)>) -> Dex<'a> {
        Dex { b, strings, types: vec![], protos: vec![], fields, methods }
    }

    fn line(d: &Dex, units: &[u16]) -> String {
        let bytes: Vec<u8> = units.iter().flat_map(|u| u.to_le_bytes()).collect();
        let mut pc = 0;
        d.one(&bytes, &mut pc)
    }

    // exact dalvik byte sequences taken from a real d8-compiled dex (dexdump as the oracle), decoded on their own
    #[test]
    fn decodes_real_bytecode() {
        let d = fake(&[], vec![b"hi", b"secret"], vec![(0, 0, 0)], vec![(0, 0, 0)]);
        assert_eq!(line(&d, &[0x10b0]), "add-int/2addr v0, v1");
        assert_eq!(line(&d, &[0x000e]), "return-void");
        assert_eq!(line(&d, &[0x000f]), "return v0");
        assert_eq!(line(&d, &[0x0011]), "return-object v0");
        assert_eq!(line(&d, &[0x000c]), "move-result-object v0");
        // const-string pulls the literal out of the string pool: this is the whole point, readable text from code
        assert_eq!(line(&d, &[0x011a, 1]), "const-string v1, \"secret\"");
        // invoke-virtual {v1, v0}: count in the high nibble, regs packed low-to-high
        assert!(line(&d, &[0x206e, 0, 0x0001]).starts_with("invoke-virtual {v1, v0}, "));
        // invoke-direct {v0}
        assert!(line(&d, &[0x1070, 0, 0]).starts_with("invoke-direct {v0}, "));
        // branch target is relative to the instruction, written as an absolute offset
        assert_eq!(line(&d, &[0x0128]), "goto 0001");
        assert_eq!(line(&d, &[0x01df, 0x0502]), "xor-int/lit8 v1, v2, #5");
        // registers come before the proto in these two
        let d = Dex { types: vec![0], protos: vec![(0, 0, 0)], ..d };
        assert_eq!(line(&d, &[0x20fa, 0, 0x0043, 0]), "invoke-polymorphic {v3, v4}, hi.hi:()hi, ()hi");
        assert_eq!(line(&d, &[0x02fb, 0, 3, 0]), "invoke-polymorphic/range {v3, v4}, hi.hi:()hi, ()hi");
    }

    // hostile input: a truncated or random "dex" must give nothing or a listing, never a panic or a hang
    #[test]
    fn survives_garbage() {
        let real = {
            let out = Command::new("python3").arg(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fake/dex.py")).output().unwrap();
            out.stdout
        };
        // every truncation of a real dex
        for n in 0..real.len() {
            if let Some(d) = Dex::read(&real[..n]) {
                let _ = d.listing(&Default::default());
            }
        }
        // a header that claims absurd counts and offsets
        let mut evil = real.clone();
        for o in (0x38..0x70).step_by(4) {
            evil[o..o + 4].copy_from_slice(&0xffff_fff0u32.to_le_bytes());
        }
        if let Some(d) = Dex::read(&evil) {
            let _ = d.listing(&Default::default());
        }
        // a pseudo-random pile of bytes that happens to start like a dex
        let mut rng = 0x9e3779b97f4a7c15u64;
        let mut junk = b"dex\n035\0".to_vec();
        junk.resize(4096, 0);
        for b in &mut junk[8..] {
            rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
            *b = (rng >> 33) as u8;
        }
        if let Some(d) = Dex::read(&junk) {
            let _ = d.listing(&Default::default());
        }
    }

    // a switch payload isn't code: it gets named and stepped over, so the sweep stays lined up
    #[test]
    fn steps_over_a_payload() {
        let d = fake(&[], vec![], vec![], vec![]);
        // sparse-switch-data, 2 entries: ident, size, 2 keys (s32), 2 targets (s32) = 10 units
        let units: Vec<u16> = vec![0x0200, 2, 1, 0, 2, 0, 9, 0, 9, 0];
        let bytes: Vec<u8> = units.iter().flat_map(|u| u.to_le_bytes()).collect();
        let mut pc = 0;
        assert_eq!(d.one(&bytes, &mut pc), "sparse-switch-data (2 entries)");
        assert_eq!(pc, 10);
    }

    // the whole pipeline on a hand-built dex: header, class, methods, code, with refs resolved
    #[test]
    fn reads_a_whole_dex() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fake/dex.py");
        let out = Command::new("python3").arg(dir).output().expect("run dex.py");
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let dex = Dex::read(&out.stdout).expect("not a dex");
        let text = dex.listing(&Default::default());
        assert!(text.contains(".class public Lcom/x/T;"), "{text}");
        assert!(text.contains(".super Ljava/lang/Object;"));
        assert!(text.contains("add-int/2addr v0, v1"), "{text}");
        // a string written into dalvik code comes back out in plain text
        assert!(text.contains("const-string v0, \"secret-key-123\""), "{text}");
        // a method call resolves to who it calls
        assert!(text.contains("invoke-virtual {v0, v1}, Ljava/io/PrintStream;.println:(Ljava/lang/String;)V"), "{text}");
    }
}
