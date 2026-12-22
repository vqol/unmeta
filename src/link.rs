//! matches the names in the metadata to the code in libil2cpp.so.
//!
//! il2cpp has a table for every dll: its name, how many funcs, and where they are. and one with every type. the metadata
//! says what all of that has to be, so a table only counts when every name and number fits. nothing in here is a guess
use crate::elf::{cstr, u32at, u64at, Elf, LOAD_BASE};
use crate::layout::Solved;
use std::cell::Cell;
use std::collections::HashMap;
use std::fmt::Write;

const NONE: u32 = u32::MAX;

pub struct Linked<'a> {
    b: &'a [u8],
    s: &'a Solved,
    /// where the code of every method is, same order as in the metadata. None = it has no code
    methods: Vec<Option<u64>>,
    types: Option<Types>,
    /// type definition -> the one it's inside of
    outer: HashMap<u32, u32>,
}

/// il2cpp's own list of types. fields and methods only say "number 1234 in there"
struct Types {
    at: u64,
    count: u64,
    /// for every type definition: a pointer to where its fields are in an object
    offsets: u64,
    /// "ref" is one bit, and it moved once
    by_ref: u32,
    /// generic types point at the real one. before v27 it's a number
    pointers: bool,
}

/// a pointer in the lib that points into the lib
fn follow(b: &[u8], at: u64) -> Option<u64> {
    b.get(at as usize..(at as usize).checked_add(8)?)?;
    u64at(b, at as usize).checked_sub(LOAD_BASE).filter(|p| *p < b.len() as u64)
}

pub fn link<'a>(e: &'a Elf, b: &'a [u8], s: &'a Solved) -> Result<Linked<'a>, String> {
    let owner_of_types: Vec<(u32, u32)> = s.rows("images", ["types", "typeCount"]).map(|r| (r[0], r[1])).collect();
    let types: Vec<[u32; 2]> = s.rows("typeDefinitions", ["methods", "methodCount"]).collect();
    let tokens: Vec<u32> = s.rows("methods", ["token"]).map(|r| r[0] & 0xff_ffff).collect();
    // dll name -> (which, its methods, the biggest number one of them has)
    let mut dlls: HashMap<String, (Vec<usize>, u32)> = HashMap::new();
    for ([name], (first, n)) in s.rows("images", ["name"]).zip(owner_of_types) {
        let mine: Vec<usize> = types.iter().skip(first as usize).take(n as usize).filter(|t| t[0] != NONE).flat_map(|t| t[0] as usize..t[0] as usize + t[1] as usize).filter(|m| *m < tokens.len()).collect();
        if let Some(most) = mine.iter().map(|m| tokens[*m]).max() {
            if dlls.insert(s.string(name), (mine, most)).is_some() {
                return Err("two dlls have the same name".into());
            }
        }
    }
    let code = |p: u64| p == 0 || p.checked_sub(LOAD_BASE).is_some_and(|p| p % 4 == 0 && e.exec.iter().any(|x| (x.0..x.1).contains(&p)));
    let mut methods = vec![None; tokens.len()];
    let mut found: HashMap<&str, u64> = HashMap::new();
    for at in (0..(b.len() as u64).saturating_sub(24)).step_by(8) {
        let Some(name) = follow(b, at) else { continue };
        // most pointers aren't text, no need to read all of those
        if !b[name as usize].is_ascii_graphic() {
            continue;
        }
        let Some((name, (_, most))) = dlls.get_key_value(&cstr(b, name as usize)) else { continue };
        let Some(list) = follow(b, at + 16) else { continue };
        if u64at(b, at as usize + 8) != *most as u64 || list + *most as u64 * 8 > b.len() as u64 || !(0..*most as u64).all(|i| code(u64at(b, (list + i * 8) as usize))) {
            continue;
        }
        if found.insert(name, list).is_some_and(|old| old != list) {
            return Err(format!("two tables could be the one for {name}"));
        }
    }
    if let Some(n) = dlls.keys().filter(|n| !found.contains_key(&n[..])).min() {
        return Err(format!("no table for {n} that fits, {} of {} found", found.len(), dlls.len()));
    }
    for (name, list) in found {
        for &m in &dlls[name].0 {
            // tokens count from 1
            if let Some(i) = tokens[m].checked_sub(1) {
                methods[m] = u64at(b, (list + i as u64 * 8) as usize).checked_sub(LOAD_BASE);
            }
        }
    }
    let nested: Vec<u32> = s.rows("nestedTypes", ["type"]).map(|r| r[0]).collect();
    let outer = s.rows("typeDefinitions", ["nestedTypes", "nestedCount"]).enumerate().filter(|(_, r)| r[0] != NONE)
        .flat_map(|(i, r)| nested.iter().skip(r[0] as usize).take(r[1] as usize).map(move |t| (*t, i as u32))).collect();
    Ok(Linked { b, s, methods, types: types_table(b, s), outer })
}

/// two lists in a row have one entry for every type definition, and somewhere before those is the one with all types.
/// it's right when every definition's own type leads back to that definition
fn types_table(b: &[u8], s: &Solved) -> Option<Types> {
    let own: Vec<[u32; 2]> = s.rows("typeDefinitions", ["byval", "bits"]).collect();
    let n = own.len() as u64;
    let most = own.iter().map(|r| r[0] as u64).max()?;
    let word = |at: u64| u64at(b, at as usize);
    let mut hit = None;
    for at in (0..(b.len() as u64).saturating_sub(32)).step_by(8).filter(|at| word(*at) == n && word(at + 16) == n) {
        let (Some(offsets), Some(_)) = (follow(b, at + 8), follow(b, at + 24)) else { continue };
        for back in (2..14).map(|i| at.checked_sub(i * 8)) {
            let Some((back, list)) = back.and_then(|x| Some((x, follow(b, x + 8)?))) else { continue };
            let count = word(back);
            if count <= most || count.checked_mul(8).and_then(|x| x.checked_add(list)).is_none_or(|end| end > b.len() as u64) {
                continue;
            }
            let get = |i: u32| follow(b, list + i as u64 * 8).map(|t| (word(t), u32at(b, t as usize + 8)));
            // class or struct, or one of the few that have their own number, like int
            let fits = own.iter().enumerate().all(|(i, r)| get(r[0]).is_some_and(|(data, bits)| match bits >> 16 & 0xff {
                0x11 | 0x12 => data == i as u64,
                0x01..=0x0e | 0x16 | 0x18 | 0x19 | 0x1c => true,
                _ => false,
            }));
            let real = own.iter().filter(|r| get(r[0]).is_some_and(|t| matches!(t.1 >> 16 & 0xff, 0x11 | 0x12))).count();
            if !fits || real == 0 {
                continue;
            }
            // newer ones use the top bit for "it's a struct", and that pushed "ref" down
            let new = own.iter().any(|r| get(r[0]).is_some_and(|t| t.1 >> 16 & 0xff == 0x11 && t.1 >> 31 == 1));
            let t = Types { at: list, count, offsets, by_ref: if new { 1 << 29 } else { 1 << 30 }, pointers: s.number() >= 27 };
            if hit.replace(t).is_some_and(|old: Types| old.at != list) {
                return None;
            }
        }
    }
    hit
}

impl Linked<'_> {
    /// Space.Outer.Inner<T>
    fn type_name(&self, i: u32) -> String {
        let (mut parts, mut at) = (vec![], i);
        // a broken file could go in circles
        for _ in 0..16 {
            let Some([name, space, container]) = self.s.row("typeDefinitions", at, ["name", "namespace", "container"]) else { return "?".into() };
            let n = self.s.string(name);
            // the real name is List`1
            let n = n.split('`').next().unwrap_or("");
            // an inner type repeats what the outer one has, il2cpp gives both a list
            parts.push(format!("{n}{}", self.generics(container)));
            match self.outer.get(&at) {
                Some(o) => at = *o,
                None => {
                    let space = self.s.string(space);
                    if !space.is_empty() {
                        parts.push(space);
                    }
                    break;
                }
            }
        }
        parts.reverse();
        parts.join(".")
    }

    /// <T, U>, or nothing
    fn generics(&self, container: u32) -> String {
        let Some([n, start]) = self.s.row("genericContainers", container, ["argc", "start"]) else { return String::new() };
        let all: Vec<String> = (0..n.min(64)).filter_map(|k| self.s.row("genericParameters", start.checked_add(k)?, ["name"])).map(|r| self.s.string(r[0])).collect();
        if all.is_empty() { String::new() } else { format!("<{}>", all.join(", ")) }
    }

    /// number i in il2cpp's list
    fn type_at(&self, i: u32) -> String {
        let Some(t) = &self.types else { return "?".into() };
        match follow(self.b, t.at + i as u64 * 8).filter(|_| (i as u64) < t.count) {
            Some(at) => self.spell(t, at, &Cell::new(100)),
            None => "?".into(),
        }
    }

    /// left = how many more pieces it can have. a broken one can be full of itself, that never ends
    fn spell(&self, t: &Types, at: u64, left: &Cell<u32>) -> String {
        if left.get() == 0 {
            return "?".into();
        }
        left.set(left.get() - 1);
        let (data, bits) = (u64at(self.b, at as usize), u32at(self.b, at as usize + 8));
        let inside = data.checked_sub(LOAD_BASE).filter(|p| *p < self.b.len() as u64);
        let next = |p: Option<u64>| p.map_or("?".into(), |p| self.spell(t, p, left));
        let name = match bits >> 16 & 0xff {
            0x01 => "void".into(),
            0x02 => "bool".into(),
            0x03 => "char".into(),
            0x04 => "sbyte".into(),
            0x05 => "byte".into(),
            0x06 => "short".into(),
            0x07 => "ushort".into(),
            0x08 => "int".into(),
            0x09 => "uint".into(),
            0x0a => "long".into(),
            0x0b => "ulong".into(),
            0x0c => "float".into(),
            0x0d => "double".into(),
            0x0e => "string".into(),
            0x0f => next(inside) + "*",
            0x11 | 0x12 => self.type_name(u32::try_from(data).unwrap_or(NONE)),
            0x13 | 0x1e => self.s.row("genericParameters", u32::try_from(data).unwrap_or(NONE), ["name"]).map_or("?".into(), |r| self.s.string(r[0])),
            0x14 => {
                let rank = inside.and_then(|p| self.b.get(p as usize + 8)).copied().unwrap_or(1).clamp(1, 32);
                format!("{}[{}]", next(inside.and_then(|p| follow(self.b, p))), ",".repeat(rank as usize - 1))
            }
            0x15 => match inside {
                None => "?".into(),
                Some(g) => {
                    let of = if t.pointers { next(follow(self.b, g)) } else { self.type_name(u32at(self.b, g as usize)) };
                    let args = follow(self.b, g + 8).and_then(|a| Some((u32at(self.b, a as usize), follow(self.b, a + 8)?)));
                    let args: Vec<String> = args.map_or(vec![], |(n, list)| (0..n.min(64) as u64).map(|i| next(follow(self.b, list + i * 8))).collect());
                    // Dictionary<K, V> with the real ones in it
                    format!("{}<{}>", of.rsplit_once('<').map_or(&of[..], |x| x.0), args.join(", "))
                }
            },
            0x16 => "TypedReference".into(),
            0x18 => "IntPtr".into(),
            0x19 => "UIntPtr".into(),
            0x1c => "object".into(),
            0x1d => next(inside) + "[]",
            _ => "?".into(),
        };
        if bits & t.by_ref != 0 { format!("ref {name}") } else { name }
    }

    /// same as il2cppdumper's, so the ghidra and ida scripts that come with it can read it
    pub fn script(&self) -> String {
        let owners: Vec<[u32; 2]> = self.s.rows("methods", ["name", "owner"]).collect();
        let mut names: HashMap<u32, String> = HashMap::new();
        let mut out = String::from("{\n  \"ScriptMethod\": [");
        let mut all = vec![];
        for (r, at) in owners.iter().zip(&self.methods) {
            let Some(at) = at else { continue };
            let of = names.entry(r[1]).or_insert_with(|| self.type_name(r[1]));
            let comma = if all.is_empty() { "" } else { "," };
            let _ = write!(out, "{comma}\n    {{\"Address\": {at}, \"Name\": {}, \"Signature\": \"\", \"TypeSignature\": \"\"}}", quote(&format!("{of}$${}", self.s.string(r[0]))));
            all.push(*at);
        }
        all.sort_unstable();
        all.dedup();
        let all: Vec<String> = all.iter().map(|a| a.to_string()).collect();
        let _ = write!(out, "\n  ],\n  \"ScriptString\": [],\n  \"ScriptMetadata\": [],\n  \"ScriptMetadataMethod\": [],\n  \"Addresses\": [{}]\n}}\n", all.join(", "));
        out
    }

    /// every class with its fields and methods, close to how it was written
    pub fn dump(&self) -> String {
        let s = self.s;
        let mut out = String::new();
        let params: Vec<[u32; 2]> = s.rows("parameters", ["name", "type"]).collect();
        let fields: Vec<[u32; 2]> = s.rows("fields", ["name", "type"]).collect();
        let methods: Vec<[u32; 6]> = s.rows("methods", ["name", "return", "params", "paramCount", "flags", "container"]).collect();
        for [image, first, n] in s.rows("images", ["name", "types", "typeCount"]) {
            let _ = writeln!(out, "// {}", s.string(image));
            for i in (0..n).map_while(|k| first.checked_add(k)) {
                let Some([flags, bits, parent, f0, m0, fn_, mn]) = s.row("typeDefinitions", i, ["flags", "bits", "parent", "fields", "methods", "fieldCount", "methodCount"]) else { break };
                let what = if flags & 0x20 != 0 { "interface" } else if bits & 2 != 0 { "enum" } else if bits & 1 != 0 { "struct" } else { "class" };
                let from = if what == "class" && parent != NONE { self.type_at(parent) } else { "object".into() };
                let _ = writeln!(out, "\n{}{}{what} {}{}\n{{", access(flags & 7, true), if what == "class" && flags & 0x180 == 0x180 { "static " } else if what == "class" && flags & 0x80 != 0 { "abstract " } else { "" },
                    self.type_name(i), if matches!(&from[..], "object" | "?") { String::new() } else { format!(" : {from}") });
                let offsets = self.types.as_ref().and_then(|t| follow(self.b, t.offsets + i as u64 * 8));
                for k in 0..fn_ {
                    let Some([name, of]) = f0.checked_add(k).and_then(|f| fields.get(f as usize)) else { break };
                    let at = offsets.map(|o| u32at(self.b, (o + k as u64 * 4) as usize)).filter(|_| what != "enum");
                    let _ = writeln!(out, "    {} {};{}", self.type_at(*of), s.string(*name), at.map_or(String::new(), |a| format!(" // {a:#x}")));
                }
                for k in 0..mn {
                    let Some((m, [name, back, p0, pn, flags, container])) = m0.checked_add(k).and_then(|m| Some((m, methods.get(m as usize)?))) else { break };
                    let args: Vec<String> = (0..*pn).map_while(|k| params.get(p0.checked_add(k)? as usize)).map(|p| format!("{} {}", self.type_at(p[1]), s.string(p[0]))).collect();
                    let kind = if flags & 0x10 != 0 { "static " } else if what != "interface" && flags & 0x400 != 0 { "abstract " } else if flags & 0x140 == 0x140 { "virtual " } else if flags & 0x40 != 0 { "override " } else { "" };
                    let at = self.methods[m as usize].map_or("no code".into(), |a| format!("{a:#x}"));
                    let _ = writeln!(out, "    {}{kind}{} {}{}({}); // {at}", access(flags & 7, false), self.type_at(*back), s.string(*name), self.generics(*container), args.join(", "));
                }
                out.push_str("}\n");
            }
            out.push('\n');
        }
        out
    }

    /// (with code, all of them)
    pub fn count(&self) -> (usize, usize) {
        (self.methods.iter().flatten().count(), self.methods.len())
    }

    pub fn knows_types(&self) -> bool {
        self.types.is_some()
    }
}

fn access(flags: u32, class: bool) -> &'static str {
    match (class, flags) {
        (true, 1 | 2) | (false, 6) => "public ",
        (true, 0 | 5) | (false, 3) => "internal ",
        (true, 3) | (false, 1) => "private ",
        (true, 4) | (false, 4) => "protected ",
        (true, 7) | (false, 5) => "protected internal ",
        (true, 6) | (false, 2) => "private protected ",
        _ => "",
    }
}

fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            c if c.is_control() => drop(write!(out, "\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
