//! .dex to smali: everything that's in there as text, one file per class, the way smali and baksmali write it. `asm.rs`
//! turns it back. what can't be written down exactly makes the whole .dex fail, a wrong text is worse than none
use crate::dex::{Dex, Ref, F, OPS};
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;
use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};

pub type Res<T> = Result<T, String>;

/// reads on from somewhere, and says so when there's nothing left
#[derive(Clone, Copy)]
struct Read<'a> {
    b: &'a [u8],
    at: usize,
}

impl Read<'_> {
    fn n(&mut self, bytes: usize) -> Res<u64> {
        let x = self.at.checked_add(bytes).and_then(|end| self.b.get(self.at..end)).ok_or("it's cut short")?;
        self.at += bytes;
        Ok(x.iter().rev().fold(0, |v, b| v << 8 | *b as u64))
    }
    fn u8(&mut self) -> Res<u8> {
        Ok(self.n(1)? as u8)
    }
    fn u16(&mut self) -> Res<usize> {
        Ok(self.n(2)? as usize)
    }
    fn u32(&mut self) -> Res<u32> {
        Ok(self.n(4)? as u32)
    }
    /// 7 bits per byte, and how many bits that was
    fn leb(&mut self) -> Res<(u64, u32)> {
        let mut v = 0;
        for shift in (0..35).step_by(7) {
            let b = self.u8()?;
            v |= ((b & 0x7f) as u64) << shift;
            if b & 0x80 == 0 {
                return Ok((v, shift + 7));
            }
        }
        Err("a number in it never ends".into())
    }
    fn uleb(&mut self) -> Res<u32> {
        Ok(self.leb()?.0 as u32)
    }
    fn sleb(&mut self) -> Res<i32> {
        let (v, bits) = self.leb()?;
        Ok(((v << (64 - bits)) as i64 >> (64 - bits)) as i32)
    }
    /// how many of something. each takes a byte at least, so more than there are left is a lie
    fn count(&mut self) -> Res<usize> {
        let n = self.uleb()? as usize;
        if n > self.b.len() - self.at { Err("it says there's more than fits".into()) } else { Ok(n) }
    }
}

/// one instruction, for both directions
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Ins {
    pub op: u8,
    /// for a range only the first one
    pub regs: [u16; 5],
    /// how many, when it's a list
    pub n: u8,
    pub lit: i64,
    pub idx: u32,
    /// only the two polymorphic ones have a second one, a proto
    pub idx2: u32,
    /// where it jumps. the reader has an address in here, asm.rs a label
    pub to: u32,
}

/// what the number in an instruction points at
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Str,
    Type,
    Field,
    Method,
    Site,
    Handle,
    Proto,
}

pub fn op_name(op: u8) -> &'static str {
    // the listing calls that one shl
    if op == 0xdf { "xor-int/lit8" } else { OPS[op as usize].0 }
}

pub fn kind(op: u8) -> Option<Kind> {
    Some(match (op, OPS[op as usize].1) {
        (0xfc | 0xfd, _) => Kind::Site,
        (0xfe, _) => Kind::Handle,
        (0xff, _) => Kind::Proto,
        (_, F::F31c | F::F21c(Ref::Str)) => Kind::Str,
        (_, F::F21c(Ref::Type) | F::F22c(Ref::Type) | F::F35c(Ref::Type) | F::F3rc(Ref::Type)) => Kind::Type,
        (_, F::F21c(Ref::Field) | F::F22c(Ref::Field)) => Kind::Field,
        (_, F::F35c(Ref::Method) | F::F3rc(Ref::Method) | F::F45cc | F::F4rcc) => Kind::Method,
        _ => return None,
    })
}

/// how many bits each register gets, for the ones that aren't a list
pub fn reg_bits(f: F) -> &'static [u32] {
    match f {
        F::F12x | F::F22t | F::F22s | F::F22c(_) => &[4, 4],
        F::F11n => &[4],
        F::F11x | F::F21t | F::F21s | F::F21h | F::F21c(_) | F::F31t | F::F31i | F::F31c | F::F51l => &[8],
        F::F22x => &[8, 16],
        F::F23x => &[8, 8, 8],
        F::F22b => &[8, 8],
        F::F32x => &[16, 16],
        _ => &[],
    }
}

/// in 16 bit units
pub fn size(f: F) -> usize {
    match f {
        F::F10x | F::F12x | F::F11n | F::F11x | F::F10t | F::Unknown => 1,
        F::F20t | F::F22x | F::F21t | F::F21s | F::F21h | F::F21c(_) | F::F23x | F::F22b | F::F22t | F::F22s | F::F22c(_) => 2,
        F::F30t | F::F31t | F::F31i | F::F31c | F::F32x | F::F35c(_) | F::F3rc(_) => 3,
        F::F45cc | F::F4rcc => 4,
        F::F51l => 5,
    }
}

/// a value in an annotation or the start of a static field
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Enc {
    Byte(i8),
    Short(i16),
    Char(u16),
    Int(i32),
    Long(i64),
    Float(u32),
    Double(u64),
    /// anything with an index: 0x15 method type, 0x16 method handle, 0x17 text, 0x18 type, 0x19 field, 0x1a method, 0x1b enum
    Idx(u8, u32),
    Array(Vec<Enc>),
    Sub(u32, Vec<(u32, Enc)>),
    Null,
    Bool(bool),
}

/// the text of one class. all of them together can only get so big: a small file can point at the same code a thousand times
struct Out<'l> {
    s: String,
    counted: usize,
    left: &'l AtomicIsize,
}

impl Out<'_> {
    fn check(&mut self) -> Res<()> {
        let n = self.s.len() - self.counted;
        if n > 1 << 14 {
            self.counted = self.s.len();
            if self.left.fetch_sub(n as isize, Relaxed) < n as isize {
                return Err("it never ends".into());
            }
        }
        Ok(())
    }
}

impl Write for Out<'_> {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        self.s.push_str(s);
        Ok(())
    }
}

/// writing to a string can't fail
macro_rules! put {
    ($o:expr, $($x:tt)*) => { { let _ = write!($o, $($x)*); } };
}

/// java's way to store a text. None = broken
pub fn units(b: &[u8]) -> Option<Vec<u16>> {
    let (mut out, mut i) = (Vec::with_capacity(b.len()), 0);
    let c = |i: usize| b.get(i).filter(|x| **x & 0xc0 == 0x80).map(|x| (*x & 0x3f) as u16);
    while let Some(x) = b.get(i) {
        let x16 = *x as u16;
        let (v, n) = match x {
            1..=0x7f => (x16, 1),
            0xc0..=0xdf => ((x16 & 0x1f) << 6 | c(i + 1)?, 2),
            0xe0..=0xef => ((x16 & 0xf) << 12 | c(i + 1)? << 6 | c(i + 2)?, 3),
            _ => return None,
        };
        out.push(v);
        i += n;
    }
    Some(out)
}

fn escape(u: u16, out: &mut String) {
    match u {
        0x0a => out.push_str("\\n"),
        0x0d => out.push_str("\\r"),
        0x09 => out.push_str("\\t"),
        0x22 | 0x27 | 0x5c => {
            out.push('\\');
            out.push(u as u8 as char)
        }
        0x20..=0x7e => out.push(u as u8 as char),
        _ => put!(out, "\\u{u:04x}"),
    }
}

fn quote(b: &[u8]) -> Res<String> {
    let mut s = String::from("\"");
    units(b).ok_or("a text in it is broken")?.into_iter().for_each(|u| escape(u, &mut s));
    s.push('"');
    Ok(s)
}

/// can a name have that in it without quotes?
pub fn plain(c: char) -> bool {
    matches!(c, 'a'..='z' | 'A'..='Z' | '0'..='9' | '$' | '-' | '_' | '\u{a1}'..='\u{1fff}' | '\u{2010}'..='\u{2027}' | '\u{2030}'..='\u{d7ff}' | '\u{e000}'..='\u{ffef}' | '\u{10000}'..)
}

/// newer phones are fine with spaces in names
pub fn spacy(c: char) -> bool {
    matches!(c, ' ' | '\u{a0}' | '\u{2000}'..='\u{200a}' | '\u{202f}')
}

fn name(b: &[u8]) -> Res<String> {
    let s = units(b).and_then(|u| String::from_utf16(&u).ok()).filter(|s| !s.is_empty() && s.chars().all(|c| plain(c) || spacy(c)));
    let s = s.ok_or_else(|| format!("a name in it can't be written down: {:?}", String::from_utf8_lossy(b)))?;
    Ok(if s.chars().any(spacy) { format!("`{s}`") } else { s })
}

/// [[Lcom/x/Y;
fn descriptor(b: &[u8]) -> Res<String> {
    let deep = b.iter().take_while(|c| **c == b'[').count();
    let dims = "[".repeat(deep);
    match &b[deep..] {
        [c] if b"ZBSCIJFD".contains(c) || *c == b'V' && deep == 0 => Ok(format!("{dims}{}", *c as char)),
        [b'L', x @ .., b';'] => Ok(format!("{dims}L{};", x.split(|c| *c == b'/').map(name).collect::<Res<Vec<_>>>()?.join("/"))),
        _ => Err(format!("{:?} isn't a type", String::from_utf8_lossy(b))),
    }
}

/// the way java writes them. short = 0.5, long = 5e-1
fn float(v: f64, short: String, long: String) -> String {
    if v.is_nan() {
        return "NaN".into();
    }
    if v.is_infinite() {
        return if v > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    let (digits, exp) = long.split_once('e').unwrap_or((&long, "0"));
    let dot = |s: &str| if s.contains('.') { s.to_string() } else { format!("{s}.0") };
    if (-3..7).contains(&exp.parse().unwrap_or(0)) { dot(&short) } else { format!("{}E{exp}", dot(digits)) }
}

fn hex(v: i64) -> String {
    format!("{}0x{:x}", if v < 0 { "-" } else { "" }, v.unsigned_abs())
}

pub const CLASS: u8 = 1;
pub const FIELD: u8 = 2;
pub const METHOD: u8 = 4;

/// (bit, word, whose it is). the same bit means something else on a field than on a method
const FLAGS: [(u32, &str, u8); 19] = [
    (0x1, "public", 7), (0x2, "private", 7), (0x4, "protected", 7), (0x8, "static", 7), (0x10, "final", 7), (0x20, "synchronized", METHOD),
    (0x40, "volatile", FIELD), (0x40, "bridge", METHOD), (0x80, "transient", FIELD), (0x80, "varargs", METHOD), (0x100, "native", METHOD), (0x200, "interface", CLASS),
    (0x400, "abstract", CLASS | METHOD), (0x800, "strictfp", METHOD), (0x1000, "synthetic", 7), (0x2000, "annotation", CLASS), (0x4000, "enum", CLASS | FIELD),
    (0x10000, "constructor", METHOD), (0x20000, "declared-synchronized", METHOD),
];

pub fn flag(word: &str, whose: u8) -> Option<u32> {
    FLAGS.iter().find(|f| f.1 == word && f.2 & whose != 0).map(|f| f.0)
}

/// android's list of what apps shouldn't use. only the phone's own code has these
pub const HIDDEN: [&str; 7] = ["whitelist", "greylist", "blacklist", "greylist-max-o", "greylist-max-p", "greylist-max-q", "greylist-max-r"];
pub const HIDDEN_MORE: [(u32, &str); 2] = [(8, "core-platform-api"), (16, "test-api")];

fn flags(f: u32, whose: u8, hidden: Option<u32>) -> Res<String> {
    let mut s: String = FLAGS.iter().filter(|x| f & x.0 != 0 && x.2 & whose != 0).map(|x| format!("{} ", x.1)).collect();
    if let Some(h) = hidden {
        s += HIDDEN.get(h as usize & 7).filter(|_| h < 32).ok_or("it hides something in a way unmeta doesn't know")?;
        s.push(' ');
        s.extend(HIDDEN_MORE.iter().filter(|x| h & x.0 != 0).map(|x| format!("{} ", x.1)));
    }
    Ok(s)
}

/// the first four are about fields, the rest about methods
pub const HANDLES: [&str; 9] = ["static-put", "static-get", "instance-put", "instance-get", "invoke-static", "invoke-instance", "invoke-constructor", "invoke-direct", "invoke-interface"];

#[derive(Clone, Copy)]
struct Member {
    idx: usize,
    flags: u32,
    code: usize,
    hidden: Option<u32>,
}

struct Smali<'a> {
    d: Dex<'a>,
    /// (how many, where). these have no place in the header, only in the list at the end
    sites: (usize, usize),
    handles: (usize, usize),
    types: Vec<Res<String>>,
}

/// 35 for "dex\n035\0"
pub fn version(b: &[u8]) -> Option<u32> {
    b.strip_prefix(b"dex\n")?.get(..3).filter(|_| b.get(7) == Some(&0)).and_then(|v| std::str::from_utf8(v).ok()?.parse().ok())
}

/// (com/x/Y, its text) for every class, in the order they're in the file
pub fn write(b: &[u8]) -> Res<Vec<(String, String)>> {
    if !version(b).is_some_and(|v| (35..=40).contains(&v)) {
        return Err("it's a kind of .dex unmeta doesn't know".into());
    }
    let d = Dex::read(b).ok_or("its lists are broken")?;
    let mut head = Read { b, at: 0x24 };
    if head.u32()? != 0x70 || head.u32()? != 0x12345678 {
        return Err("its start is broken".into());
    }
    let mut lists = [(0, 0); 3];
    let mut map = Read { b, at: Read { b, at: 0x34 }.u32()? as usize };
    if map.at > 0 {
        for _ in 0..map.u32()? {
            let (kind, _, n, at) = (map.u16()?, map.u16()?, map.u32()? as usize, map.u32()? as usize);
            if let Some(i) = [7, 8, 0xf000].iter().position(|k| *k == kind) {
                lists[i] = (n, at);
            }
        }
    }
    let [sites, handles, hidden] = lists;
    let types = d.types.iter().map(|t| descriptor(d.strings.get(*t).ok_or("a type without a name")?)).collect();
    let s = Smali { sites, handles, types, d };
    let defs = s.d.class_defs();
    if defs.len() != (Read { b, at: 0x60 }).u32()? as usize {
        return Err("it's cut short".into());
    }
    let left = AtomicIsize::new((b.len() as isize).saturating_mul(40) + (1 << 24));
    let jobs: Vec<(usize, usize)> = defs.into_iter().enumerate().collect();
    crate::threads::each(&jobs, |&(i, at)| {
        let hidden = match hidden {
            (0, _) => None,
            (_, start) => Some(s.read(start.saturating_add(4 + i * 4)).u32()? as usize).filter(|o| *o > 0).map(|o| start.saturating_add(o)),
        };
        s.class(at, hidden, &left)
    }).into_iter().collect()
}

impl Smali<'_> {
    fn read(&self, at: usize) -> Read<'_> {
        Read { b: self.d.b, at }
    }

    fn bytes(&self, i: usize) -> Res<&[u8]> {
        self.d.strings.get(i).copied().ok_or("it uses a text that isn't there".into())
    }

    fn name(&self, i: usize) -> Res<String> {
        match self.bytes(i)? {
            b"<init>" => Ok("<init>".into()),
            b"<clinit>" => Ok("<clinit>".into()),
            b => name(b),
        }
    }

    fn ty(&self, i: usize) -> Res<&str> {
        self.types.get(i).ok_or("it uses a type that isn't there")?.as_deref().map_err(|e| e.clone())
    }

    /// a list of types, like the parameters of a method
    fn list(&self, at: usize) -> Res<Vec<usize>> {
        if at == 0 {
            return Ok(vec![]);
        }
        let mut r = self.read(at);
        let n = r.u32()? as usize;
        if n > (self.d.b.len() - r.at) / 2 {
            return Err("it says there's more than fits".into());
        }
        (0..n).map(|_| r.u16()).collect()
    }

    fn proto(&self, i: usize) -> Res<String> {
        let &(_, ret, params) = self.d.protos.get(i).ok_or("it uses a proto that isn't there")?;
        let mut s = String::from("(");
        for p in self.list(params)? {
            s += self.ty(p)?;
        }
        Ok(s + ")" + self.ty(ret)?)
    }

    fn field(&self, i: usize) -> Res<String> {
        let &(cls, ty, name) = self.d.fields.get(i).ok_or("it uses a field that isn't there")?;
        Ok(format!("{}->{}:{}", self.ty(cls)?, self.name(name)?, self.ty(ty)?))
    }

    fn method(&self, i: usize) -> Res<String> {
        let &(cls, proto, name) = self.d.methods.get(i).ok_or("it uses a method that isn't there")?;
        Ok(format!("{}->{}{}", self.ty(cls)?, self.name(name)?, self.proto(proto)?))
    }

    fn handle(&self, i: usize) -> Res<String> {
        if i >= self.handles.0 {
            return Err("it uses a method handle that isn't there".into());
        }
        let mut r = self.read(self.handles.1.saturating_add(i * 8));
        let (kind, _, id) = (r.u16()?, r.u16()?, r.u16()?);
        let word = HANDLES.get(kind).ok_or("a method handle in it is broken")?;
        Ok(format!("{word}@{}", if kind < 4 { self.field(id)? } else { self.method(id)? }))
    }

    /// call_site_3("name", (I)V, more..)@La/b/C;->who_decides(..)..
    fn site(&self, i: usize) -> Res<String> {
        if i >= self.sites.0 {
            return Err("it uses a call site that isn't there".into());
        }
        let at = self.read(self.sites.1.saturating_add(i * 4)).u32()? as usize;
        let v = self.array(&mut self.read(at), 0)?;
        let [Enc::Idx(0x16, who), Enc::Idx(0x17, _), Enc::Idx(0x15, _), ..] = v[..] else { return Err("a call site in it is broken".into()) };
        let who = self.handle(who as usize)?;
        // the normal way to write it has no place for any other kind
        let who = who.strip_prefix("invoke-static@").ok_or("a call site in it can't be written down")?;
        let mut all = vec![];
        for x in &v[1..] {
            let mut s = String::new();
            self.value(x, 0, &mut s)?;
            all.push(s);
        }
        Ok(format!("call_site_{i}({})@{who}", all.join(", ")))
    }

    fn array(&self, r: &mut Read, deep: usize) -> Res<Vec<Enc>> {
        (0..r.count()?).map(|_| self.enc(r, deep + 1)).collect()
    }

    fn sub(&self, r: &mut Read, deep: usize) -> Res<(u32, Vec<(u32, Enc)>)> {
        let ty = r.uleb()?;
        Ok((ty, (0..r.count()?).map(|_| Ok((r.uleb()?, self.enc(r, deep + 1)?))).collect::<Res<_>>()?))
    }

    fn enc(&self, r: &mut Read, deep: usize) -> Res<Enc> {
        if deep > 50 {
            return Err("an annotation in it never ends".into());
        }
        let head = r.u8()?;
        let (kind, arg) = (head & 0x1f, head >> 5);
        let size = arg as usize + 1;
        let most = match kind {
            0 | 0x1c..=0x1e => 1,
            2 | 3 | 0x1f => 2,
            6 | 0x11 => 8,
            _ => 4,
        };
        if size > most {
            return Err("a value in it is broken".into());
        }
        let bits = 64 - size as u32 * 8;
        // whole numbers keep their sign. for floats it's the end that's missing, not the start
        let signed = |r: &mut Read| r.n(size).map(|v| (v << bits) as i64 >> bits);
        Ok(match kind {
            0 => Enc::Byte(signed(r)? as i8),
            2 => Enc::Short(signed(r)? as i16),
            3 => Enc::Char(r.n(size)? as u16),
            4 => Enc::Int(signed(r)? as i32),
            6 => Enc::Long(signed(r)?),
            0x10 => Enc::Float((r.n(size)? << bits >> 32) as u32),
            0x11 => Enc::Double(r.n(size)? << bits),
            0x15..=0x1b => Enc::Idx(kind, r.n(size)? as u32),
            0x1c => Enc::Array(self.array(r, deep)?),
            0x1d => self.sub(r, deep).map(|(t, v)| Enc::Sub(t, v))?,
            0x1e => Enc::Null,
            0x1f => Enc::Bool(arg == 1),
            _ => return Err("a value in it is broken".into()),
        })
    }

    fn value(&self, v: &Enc, pad: usize, o: &mut String) -> Res<()> {
        // every value takes a few bytes in the file, but the text it points at can be any size
        if o.len() > 50 * self.d.b.len() + (1 << 20) {
            return Err("it never ends".into());
        }
        match v {
            Enc::Byte(v) => put!(o, "{}t", hex(*v as i64)),
            Enc::Short(v) => put!(o, "{}s", hex(*v as i64)),
            Enc::Char(v) => {
                o.push('\'');
                escape(*v, o);
                o.push('\'')
            }
            Enc::Int(v) => o.push_str(&hex(*v as i64)),
            Enc::Long(v) => put!(o, "{}L", hex(*v)),
            Enc::Float(v) => {
                let f = f32::from_bits(*v);
                put!(o, "{}f", float(f as f64, f.to_string(), format!("{f:e}")))
            }
            Enc::Double(v) => {
                let f = f64::from_bits(*v);
                o.push_str(&float(f, f.to_string(), format!("{f:e}")))
            }
            Enc::Idx(k, i) => {
                let i = *i as usize;
                match k {
                    0x15 => o.push_str(&self.proto(i)?),
                    0x16 => o.push_str(&self.handle(i)?),
                    0x17 => o.push_str(&quote(self.bytes(i)?)?),
                    0x18 => o.push_str(self.ty(i)?),
                    0x1a => o.push_str(&self.method(i)?),
                    _ => put!(o, "{}{}", if *k == 0x1b { ".enum " } else { "" }, self.field(i)?),
                }
            }
            Enc::Array(all) if all.is_empty() => o.push_str("{}"),
            Enc::Array(all) => {
                o.push_str("{\n");
                for (i, v) in all.iter().enumerate() {
                    put!(o, "{:1$}", "", pad + 4);
                    self.value(v, pad + 4, o)?;
                    o.push_str(if i + 1 < all.len() { ",\n" } else { "\n" });
                }
                put!(o, "{:pad$}}}", "");
            }
            Enc::Sub(ty, all) => {
                put!(o, ".subannotation {}\n", self.ty(*ty as usize)?);
                self.pairs(all, pad + 4, o)?;
                put!(o, "{:pad$}.end subannotation", "");
            }
            Enc::Null => o.push_str("null"),
            Enc::Bool(v) => put!(o, "{v}"),
        }
        Ok(())
    }

    fn pairs(&self, all: &[(u32, Enc)], pad: usize, o: &mut String) -> Res<()> {
        for (n, v) in all {
            put!(o, "{:pad$}{} = ", "", self.name(*n as usize)?);
            self.value(v, pad, o)?;
            o.push('\n');
        }
        Ok(())
    }

    /// all annotations on one thing. blank = an empty line between them
    fn notes(&self, at: usize, pad: usize, blank: bool, out: &mut Out) -> Res<()> {
        if at == 0 {
            return Ok(());
        }
        let mut list = self.read(at);
        for i in 0..list.u32()? {
            let mut r = self.read(list.u32()? as usize);
            let seen = ["build", "runtime", "system"].get(r.u8()? as usize).ok_or("an annotation in it is broken")?;
            let (ty, all) = self.sub(&mut r, 0)?;
            put!(out, "{}{:pad$}.annotation {seen} {}\n", if blank && i > 0 { "\n" } else { "" }, "", self.ty(ty as usize)?);
            let mut s = String::new();
            self.pairs(&all, pad + 4, &mut s)?;
            put!(out, "{s}{:pad$}.end annotation\n", "");
            out.check()?;
        }
        Ok(())
    }

    fn class(&self, at: usize, hidden: Option<usize>, left: &AtomicIsize) -> Res<(String, String)> {
        let ty = self.ty(self.read(at).u32()? as usize)?;
        let path = ty.strip_prefix('L').and_then(|t| t.strip_suffix(';')).ok_or("one of its classes isn't one")?.replace('`', "");
        let mut out = Out { s: String::new(), counted: 0, left };
        self.body(at, hidden, &mut out).map_err(|e| format!("{path}: {e}"))?;
        Ok((path, out.s))
    }

    fn body(&self, at: usize, hidden: Option<usize>, out: &mut Out) -> Res<()> {
        let mut head = [0; 8];
        let mut r = self.read(at);
        for x in &mut head {
            *x = r.u32()? as usize;
        }
        let [me, access, parent, interfaces, source, notes, data, values] = head;
        const NONE: usize = u32::MAX as usize;
        put!(out, ".class {}{}\n", flags(access as u32, CLASS, None)?, self.ty(me)?);
        if parent != NONE {
            put!(out, ".super {}\n", self.ty(parent)?);
        }
        if source != NONE {
            put!(out, ".source {}\n", quote(self.bytes(source)?)?);
        }
        let all = self.list(interfaces)?;
        if !all.is_empty() {
            out.s.push_str("\n# interfaces\n");
        }
        for i in all {
            put!(out, ".implements {}\n", self.ty(i)?);
        }
        // where the annotations of every field, method, and the parameters of every method are
        let mut on = [HashMap::new(), HashMap::new(), HashMap::new()];
        if notes != 0 {
            let mut r = self.read(notes);
            let own = r.u32()? as usize;
            let n = [r.u32()?, r.u32()?, r.u32()?];
            for (to, n) in on.iter_mut().zip(n) {
                for _ in 0..n {
                    to.insert(r.u32()? as usize, r.u32()? as usize);
                }
            }
            if own != 0 {
                out.s.push_str("\n\n# annotations\n");
                self.notes(own, 0, true, out)?;
            }
        }
        if data == 0 {
            return Ok(());
        }
        let mut r = self.read(data);
        let mut n = [0; 4];
        for n in &mut n {
            *n = r.count()?;
        }
        let mut hidden = hidden.map(|o| self.read(o));
        let mut members = |n: usize, code: bool| -> Res<Vec<Member>> {
            let mut idx = 0usize;
            (0..n).map(|_| {
                idx = idx.saturating_add(r.uleb()? as usize);
                Ok(Member { idx, flags: r.uleb()?, code: if code { r.uleb()? as usize } else { 0 }, hidden: hidden.as_mut().map(|f| f.uleb()).transpose()? })
            }).collect()
        };
        let (statics, fields, direct, virt) = (members(n[0], false)?, members(n[1], false)?, members(n[2], true)?, members(n[3], true)?);
        let values = if values == 0 { vec![] } else { self.array(&mut self.read(values), 0)? };
        if values.len() > statics.len() {
            return Err("it has more values than fields".into());
        }
        for (title, list, values) in [("static", &statics, &values[..]), ("instance", &fields, &[])] {
            if !list.is_empty() {
                put!(out, "\n\n# {title} fields");
            }
            for (i, m) in list.iter().enumerate() {
                let &(_, ty, name) = self.d.fields.get(m.idx).filter(|f| f.0 == me).ok_or("it has a field that isn't its own")?;
                put!(out, "\n.field {}{}:{}", flags(m.flags, FIELD, m.hidden)?, self.name(name)?, self.ty(ty)?);
                if let Some(v) = values.get(i) {
                    let mut s = String::from(" = ");
                    self.value(v, 0, &mut s)?;
                    out.s.push_str(&s);
                }
                out.s.push('\n');
                if let Some(at) = on[0].get(&m.idx) {
                    self.notes(*at, 4, true, out)?;
                    out.s.push_str(".end field\n");
                }
                out.check()?;
            }
        }
        for (title, list) in [("direct", direct), ("virtual", virt)] {
            if !list.is_empty() {
                put!(out, "\n\n# {title} methods");
            }
            for m in list {
                let &(_, proto, name) = self.d.methods.get(m.idx).filter(|x| x.0 == me).ok_or("it has a method that isn't its own")?;
                let name = self.name(name)?;
                put!(out, "\n.method {}{name}{}\n", flags(m.flags, METHOD, m.hidden)?, self.proto(proto)?);
                let find = |i: usize| on[i].get(&m.idx).copied().unwrap_or(0);
                self.inside(&m, proto, find(1), find(2), out).map_err(|e| format!("{name}: {e}"))?;
                out.s.push_str(".end method\n");
                out.check()?;
            }
        }
        Ok(())
    }

    /// everything between .method and .end method
    fn inside(&self, m: &Member, proto: usize, notes: usize, per_param: usize, out: &mut Out) -> Res<()> {
        // (register it starts at, type). long and double take two, and "this" is the first one
        let mut at = (m.flags & 8 == 0) as usize;
        let mut params = vec![];
        for p in self.list(self.d.protos[proto].2)? {
            let t = self.ty(p)?;
            params.push((at, t));
            at += if matches!(t, "J" | "D") { 2 } else { 1 };
        }
        let code = if m.code == 0 { None } else { Some(self.code(m.code, at)?) };
        let mut names = vec![None; params.len()];
        let mut events = vec![];
        if let Some(c) = &code {
            put!(out, "    .locals {}\n", c.regs - c.ins);
            if c.debug != 0 {
                let this = (m.flags & 8 == 0).then_some(self.d.methods[m.idx].0);
                events = self.debug(c, &params, this, &mut names, out.left.load(Relaxed))?;
            }
        }
        let mut sets = vec![0; params.len()];
        if per_param != 0 {
            let mut r = self.read(per_param);
            let n = r.u32()? as usize;
            for s in sets.get_mut(..n).ok_or("it has annotations for more parameters than there are")? {
                *s = r.u32()? as usize;
            }
        }
        for ((name, set), (reg, ty)) in names.iter().zip(sets).zip(&params) {
            if name.is_none() && set == 0 {
                continue;
            }
            put!(out, "    .param p{reg}{}    # {ty}\n", name.as_ref().map_or(String::new(), |n| format!(", {n}")));
            if set != 0 {
                self.notes(set, 8, false, out)?;
                out.s.push_str("    .end param\n");
            }
        }
        self.notes(notes, 4, true, out)?;
        code.map_or(Ok(()), |c| self.instructions(&c, events, out))
    }

    fn code(&self, at: usize, ins: usize) -> Res<Code<'_>> {
        let mut r = self.read(at);
        // how many it hands over to others isn't in the text, asm.rs sees that itself
        let (regs, has, _, tries, debug, n) = (r.u16()?, r.u16()?, r.u16()?, r.u16()?, r.u32()? as usize, r.u32()? as usize);
        if has != ins || regs < ins {
            return Err("it doesn't have the registers its parameters need".into());
        }
        let end = n.checked_mul(2).and_then(|n| r.at.checked_add(n)).ok_or("its code is cut short")?;
        let units = self.d.b.get(r.at..end).ok_or("its code is cut short")?;
        let mut c = Code { regs, ins, debug, units, tries: vec![] };
        r.at = end.next_multiple_of(4);
        let handlers = r.at + tries * 8;
        for _ in 0..tries {
            let (start, len, off) = (r.u32()?, r.u16()? as u32, r.u16()?);
            let mut h = self.read(handlers + off);
            let n = h.sleb()?;
            let mut to = vec![];
            for _ in 0..n.unsigned_abs() {
                to.push((Some(h.uleb()? as usize), h.uleb()?));
            }
            if n <= 0 {
                to.push((None, h.uleb()?));
            }
            c.tries.push((start, start.checked_add(len).ok_or("a try in it is broken")?, to));
        }
        Ok(c)
    }

    /// (address, what to say there), and the names of the parameters. this = the class, when there's a "this"
    fn debug(&self, c: &Code, params: &[(usize, &str)], this: Option<usize>, names: &mut [Option<String>], left: isize) -> Res<Vec<(u32, String)>> {
        const BROKEN: &str = "its debug info is broken";
        let mut r = self.read(c.debug);
        let mut line = r.uleb()?;
        let maybe = |r: &mut Read| r.uleb().map(|x| x.checked_sub(1).map(|x| x as usize));
        let text = |i: Option<usize>| i.map(|i| quote(self.bytes(i)?)).transpose();
        for i in 0..r.count()? {
            let n = text(maybe(&mut r)?)?;
            *names.get_mut(i).ok_or(BROKEN)? = n;
        }
        // what's in every register, only to say it next to .end local
        let mut held: Vec<String> = vec![String::new(); c.regs];
        let first = c.regs - c.ins;
        if let Some(t) = this {
            held[first] = format!("    # \"this\":{}", self.ty(t)?);
        }
        for ((reg, ty), n) in params.iter().zip(names) {
            if let Some(n) = n {
                held[first + reg] = format!("    # {n}:{ty}");
            }
        }
        let (mut at, mut out, mut size) = (0u32, vec![], 0);
        loop {
            let op = r.u8()?;
            let say = match op {
                0 => return Ok(out),
                1 => {
                    at = at.checked_add(r.uleb()?).ok_or(BROKEN)?;
                    continue;
                }
                2 => {
                    line = line.wrapping_add_signed(r.sleb()?);
                    continue;
                }
                3 | 4 => {
                    let (reg, name, ty) = (r.uleb()? as usize, text(maybe(&mut r)?)?, maybe(&mut r)?.ok_or(BROKEN)?);
                    let sig = if op == 4 { text(maybe(&mut r)?)? } else { None };
                    let what = format!("{}:{}{}", name.as_deref().unwrap_or("null"), self.ty(ty)?, sig.map_or(String::new(), |s| format!(", {s}")));
                    *held.get_mut(reg).ok_or(BROKEN)? = format!("    # {what}");
                    format!(".local {}, {what}", c.reg(reg))
                }
                5 | 6 => {
                    let reg = r.uleb()? as usize;
                    format!(".{} local {}{}", if op == 5 { "end" } else { "restart" }, c.reg(reg), held.get(reg).ok_or(BROKEN)?)
                }
                7 => ".prologue".into(),
                8 => ".epilogue".into(),
                9 => format!(".source {}", text(maybe(&mut r)?)?.ok_or("its debug info can't be written down")?),
                op => {
                    let op = (op - 10) as u32;
                    at = at.checked_add(op / 15).ok_or(BROKEN)?;
                    line = line.wrapping_add_signed((op % 15) as i32 - 4);
                    format!(".line {line}")
                }
            };
            // some tools share one list between methods, the end of it is for a longer one
            if at as usize > c.units.len() / 2 {
                continue;
            }
            size += say.len() as isize;
            if size > left {
                return Err("it never ends".into());
            }
            out.push((at, say));
        }
    }

    fn instructions(&self, c: &Code, events: Vec<(u32, String)>, out: &mut Out) -> Res<()> {
        let end = c.units.len() as u32 / 2;
        // first where everything starts and who jumps where, then the text
        let (mut starts, mut all, mut at) = (vec![], vec![], 0);
        // (address, kind) -> number
        let mut labels = BTreeMap::<(u32, &str), usize>::new();
        let mut switches = HashMap::<u32, u32>::new();
        while at < end {
            starts.push(at);
            let (x, n) = decode(c.units, at as usize)?;
            if let Item::Op(i) = &x {
                if let Some(kind) = label_for(i.op) {
                    labels.insert((i.to, kind), 0);
                }
                if matches!(i.op, 0x2b | 0x2c) && switches.insert(i.to, at).is_some() {
                    return Err("two switches share a list".into());
                }
            }
            all.push(x);
            at += n as u32;
        }
        if at != end {
            return Err("its code is cut short".into());
        }
        // in the middle of one = from the next one on
        let up = |a: u32| starts.get(starts.partition_point(|s| *s < a)).copied().unwrap_or(end);
        for (at, x) in starts.iter().zip(&all) {
            let (kind, to): (_, Vec<i32>) = match x {
                Item::Packed(_, to) => ("pswitch", to.clone()),
                Item::Sparse(to) => ("sswitch", to.iter().map(|t| t.1).collect()),
                _ => continue,
            };
            let from = switches.get(at).ok_or("a list in it belongs to no switch")?;
            labels.extend(to.iter().map(|t| ((from.wrapping_add_signed(*t), kind), 0)));
        }
        let mut tries = BTreeMap::<u32, Vec<(u32, &Handlers)>>::new();
        for (from, to, handlers) in &c.tries {
            let (from, to) = (up(*from), up(*to));
            if from >= to {
                continue;
            }
            labels.insert((from, "try_start"), 0);
            labels.insert((to, "try_end"), 0);
            labels.extend(handlers.iter().map(|(ty, to)| ((*to, if ty.is_some() { "catch" } else { "catchall" }), 0)));
            tries.entry(to).or_default().push((from, handlers));
        }
        let mut seen = HashMap::<&str, usize>::new();
        for ((at, kind), n) in &mut labels {
            if starts.binary_search(at).is_err() && (*at, *kind) != (end, "try_end") {
                return Err("it jumps into the middle of something".into());
            }
            let k = seen.entry(kind).or_default();
            *n = *k;
            *k += 1;
        }
        let label = |at: u32, kind: &str| format!(":{kind}_{:x}", labels[&(at, kind)]);
        let mut events = events.into_iter().peekable();
        for (i, at) in starts.iter().copied().chain([end]).enumerate() {
            if let Some(list) = tries.get(&at) {
                put!(out, "    {}\n", label(at, "try_end"));
                for (from, handlers) in list {
                    for (ty, to) in *handlers {
                        let (word, kind) = match ty {
                            Some(t) => (format!("catch {}", self.ty(*t)?), "catch"),
                            None => ("catchall".into(), "catchall"),
                        };
                        put!(out, "    .{word} {{{} .. {}}} {}\n", label(*from, "try_start"), label(at, "try_end"), label(*to, kind));
                    }
                    out.check()?;
                }
            }
            if at < end {
                out.s.push('\n');
            }
            let mut here = vec![];
            while let Some(e) = events.next_if(|e| e.0 <= at) {
                // only the last line number before something counts
                if e.1.starts_with(".line") {
                    here.retain(|x: &String| !x.starts_with(".line"));
                }
                here.push(e.1);
            }
            // and one behind everything is for nothing
            here.iter().filter(|e| at < end || !e.starts_with(".line")).for_each(|e| put!(out, "    {e}\n"));
            let Some(x) = all.get(i) else { break };
            for ((_, kind), n) in labels.range((at, "")..(at + 1, "")).filter(|l| l.0.1 != "try_end") {
                put!(out, "    :{kind}_{n:x}\n");
            }
            match x {
                Item::Op(x) => self.op(c, x, &label, out)?,
                Item::Packed(first, to) => {
                    put!(out, "    .packed-switch {}\n", hex(*first as i64));
                    to.iter().for_each(|t| put!(out, "        {}\n", label(switches[&at].wrapping_add_signed(*t), "pswitch")));
                    out.s.push_str("    .end packed-switch\n");
                }
                Item::Sparse(to) => {
                    out.s.push_str("    .sparse-switch\n");
                    to.iter().for_each(|(k, t)| put!(out, "        {} -> {}\n", hex(*k as i64), label(switches[&at].wrapping_add_signed(*t), "sswitch")));
                    out.s.push_str("    .end sparse-switch\n");
                }
                Item::Array(width, b) => {
                    put!(out, "    .array-data {width}\n");
                    for x in b.chunks_exact(*width) {
                        let bits = 64 - width * 8;
                        let v = (Read { b: x, at: 0 }.n(*width)? << bits) as i64 >> bits;
                        put!(out, "        {}{}\n", hex(v), match width { 1 => "t", 2 => "s", 8 if i32::try_from(v).is_err() => "L", _ => "" });
                    }
                    out.s.push_str("    .end array-data\n");
                }
            }
            out.check()?;
        }
        Ok(())
    }

    fn op(&self, c: &Code, x: &Ins, label: &dyn Fn(u32, &str) -> String, out: &mut Out) -> Res<()> {
        let f = OPS[x.op as usize].1;
        let reg = |r: u16| if (r as usize) < c.regs { Ok(c.reg(r as usize)) } else { Err("it uses a register that isn't there".to_string()) };
        let mut args = x.regs.iter().zip(reg_bits(f)).map(|(r, _)| reg(*r)).collect::<Res<Vec<_>>>()?;
        match f {
            F::F35c(_) | F::F45cc => args.push(format!("{{{}}}", x.regs[..x.n as usize].iter().map(|r| reg(*r)).collect::<Res<Vec<_>>>()?.join(", "))),
            F::F3rc(_) | F::F4rcc if x.n == 0 => args.push("{}".into()),
            F::F3rc(_) | F::F4rcc => args.push(format!("{{{} .. {}}}", reg(x.regs[0])?, reg(x.regs[0].saturating_add(x.n as u16 - 1))?)),
            F::F11n | F::F21s | F::F22b | F::F22s | F::F31i => args.push(hex(x.lit)),
            F::F21h | F::F51l => args.push(hex(x.lit) + if x.op == 0x15 { "" } else { "L" }),
            _ => args.extend(label_for(x.op).map(|k| label(x.to, k))),
        }
        let i = x.idx as usize;
        args.extend(match kind(x.op) {
            None => None,
            Some(Kind::Str) => Some(quote(self.bytes(i)?)?),
            Some(Kind::Type) => Some(self.ty(i)?.into()),
            Some(Kind::Field) => Some(self.field(i)?),
            Some(Kind::Method) => Some(self.method(i)?),
            Some(Kind::Site) => Some(self.site(i)?),
            Some(Kind::Handle) => Some(self.handle(i)?),
            Some(Kind::Proto) => Some(self.proto(i)?),
        });
        if matches!(f, F::F45cc | F::F4rcc) {
            args.push(self.proto(x.idx2 as usize)?);
        }
        put!(out, "    {}{}{}\n", op_name(x.op), if args.is_empty() { "" } else { " " }, args.join(", "));
        Ok(())
    }
}

/// what the place it jumps to is called
fn label_for(op: u8) -> Option<&'static str> {
    Some(match (op, OPS[op as usize].1) {
        (0x26, _) => "array",
        (0x2b, _) => "pswitch_data",
        (0x2c, _) => "sswitch_data",
        (_, F::F10t | F::F20t | F::F30t) => "goto",
        (_, F::F21t | F::F22t) => "cond",
        _ => return None,
    })
}

/// (what it catches, where that goes). None = everything
type Handlers = Vec<(Option<usize>, u32)>;

struct Code<'a> {
    regs: usize,
    ins: usize,
    debug: usize,
    units: &'a [u8],
    /// from, to, who catches what
    tries: Vec<(u32, u32, Handlers)>,
}

impl Code<'_> {
    /// parameters are p0, p1.. so nobody has to count
    fn reg(&self, r: usize) -> String {
        match r.checked_sub(self.regs - self.ins) {
            Some(p) => format!("p{p}"),
            None => format!("v{r}"),
        }
    }
}

/// an instruction, or a list that belongs to one
enum Item<'a> {
    Op(Ins),
    Packed(i32, Vec<i32>),
    Sparse(Vec<(i32, i32)>),
    Array(usize, &'a [u8]),
}

/// what's there and how many units it takes
fn decode(b: &[u8], at: usize) -> Res<(Item<'_>, usize)> {
    const CUT: &str = "its code is cut short";
    let u = |i: usize| b.get((at + i) * 2..(at + i) * 2 + 2).map(|x| u16::from_le_bytes([x[0], x[1]])).ok_or(CUT);
    let long = |i: usize| Ok::<_, &str>(u(i)? as u32 | (u(i + 1)? as u32) << 16);
    let w = u(0)?;
    let (op, aa) = (w as u8, w >> 8);
    let (a, bb) = (aa & 15, aa >> 4);
    let odd = || Err(format!("it has an instruction that isn't one, {w:04x}"));
    if op == 0 && aa > 0 {
        let n = u(1)? as usize;
        return Ok(match aa {
            1 => (Item::Packed(long(2)? as i32, (0..n).map(|i| Ok(long(4 + i * 2)? as i32)).collect::<Res<_>>()?), 4 + n * 2),
            2 => (Item::Sparse((0..n).map(|i| Ok((long(2 + i * 2)? as i32, long(2 + (n + i) * 2)? as i32))).collect::<Res<_>>()?), 2 + n * 4),
            3 if matches!(n, 1 | 2 | 4 | 8) => {
                let size = (long(2)? as usize).checked_mul(n).ok_or(CUT)?;
                let from = (at + 4) * 2;
                // half a unit at the end still takes all of it
                let units = size.div_ceil(2);
                b.get(from..).filter(|b| b.len() / 2 >= units).ok_or(CUT)?;
                (Item::Array(n, &b[from..from + size]), 4 + units)
            }
            _ => return odd(),
        });
    }
    let f = OPS[op as usize].1;
    let mut x = Ins { op, ..Default::default() };
    let jump = |by: i32| (at as u32).wrapping_add_signed(by);
    match f {
        F::Unknown => return odd(),
        // these don't use the second half of theirs
        F::F10x | F::F20t | F::F30t | F::F32x if aa > 0 => return odd(),
        F::F10x => {}
        F::F12x => x.regs[..2].copy_from_slice(&[a, bb]),
        F::F11n => (x.regs[0], x.lit) = (a, (((bb as i8) << 4) >> 4) as i64),
        F::F11x => x.regs[0] = aa,
        F::F10t => x.to = jump(aa as i8 as i32),
        F::F20t => x.to = jump(u(1)? as i16 as i32),
        F::F30t => x.to = jump(long(1)? as i32),
        F::F22x => x.regs[..2].copy_from_slice(&[aa, u(1)?]),
        F::F21t => (x.regs[0], x.to) = (aa, jump(u(1)? as i16 as i32)),
        F::F21s => (x.regs[0], x.lit) = (aa, u(1)? as i16 as i64),
        F::F21h => (x.regs[0], x.lit) = (aa, (u(1)? as i16 as i64) << if op == 0x15 { 16 } else { 48 }),
        F::F21c(_) => (x.regs[0], x.idx) = (aa, u(1)? as u32),
        F::F23x => x.regs[..3].copy_from_slice(&[aa, u(1)? & 0xff, u(1)? >> 8]),
        F::F22b => (x.regs[0], x.regs[1], x.lit) = (aa, u(1)? & 0xff, (u(1)? >> 8) as i8 as i64),
        F::F22t => (x.regs[0], x.regs[1], x.to) = (a, bb, jump(u(1)? as i16 as i32)),
        F::F22s => (x.regs[0], x.regs[1], x.lit) = (a, bb, u(1)? as i16 as i64),
        F::F22c(_) => (x.regs[0], x.regs[1], x.idx) = (a, bb, u(1)? as u32),
        F::F31t => (x.regs[0], x.to) = (aa, jump(long(1)? as i32)),
        F::F31i => (x.regs[0], x.lit) = (aa, long(1)? as i32 as i64),
        F::F31c => (x.regs[0], x.idx) = (aa, long(1)?),
        F::F32x => x.regs[..2].copy_from_slice(&[u(1)?, u(2)?]),
        F::F35c(_) | F::F45cc if bb > 5 => return odd(),
        F::F35c(_) | F::F45cc => {
            let r = u(2)?;
            (x.n, x.idx, x.regs) = (bb as u8, u(1)? as u32, [r & 15, r >> 4 & 15, r >> 8 & 15, r >> 12, a]);
        }
        F::F3rc(_) | F::F4rcc => (x.n, x.idx, x.regs[0]) = (aa as u8, u(1)? as u32, u(2)?),
        F::F51l => (x.regs[0], x.lit) = (aa, (long(1)? as u64 | (long(3)? as u64) << 32) as i64),
    }
    if matches!(f, F::F45cc | F::F4rcc) {
        x.idx2 = u(3)? as u32;
    }
    Ok((Item::Op(x), size(f)))
}
