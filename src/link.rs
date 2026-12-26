//! matches the names in the metadata to the code in libil2cpp.so.
//!
//! il2cpp has a table for every dll: its name, how many funcs, and where they are. and one with every type. the metadata
//! says what all of that has to be, so a table only counts when every name and number fits. nothing in here is a guess
use crate::csharp;
use crate::elf::{cstr, u32at, u64at, Elf, LOAD_BASE};
use crate::layout::Solved;
use std::cell::Cell;
use std::sync::OnceLock;
use std::collections::{HashMap, HashSet};
use std::fmt::Write;

mod header;

const NONE: u32 = u32::MAX;

pub struct Linked<'a> {
    e: &'a Elf,
    b: &'a [u8],
    s: &'a Solved,
    /// where the code of every method is, same order as in the metadata. None = it has no code
    methods: Vec<Option<u64>>,
    types: Option<Types>,
    generics: Option<Generics>,
    /// type definition -> the one it's inside of
    outer: HashMap<u32, u32>,
    /// field -> its class
    field_owner: Vec<u32>,
    /// method -> its property, and if it's the one that sets it
    props: HashMap<u32, (String, bool)>,
    events: HashMap<u32, (String, bool)>,
    first_slot: OnceLock<Option<u64>>,
    own: OnceLock<HashMap<u32, Option<u32>>>,
    /// what every simple constructor does
    starters: OnceLock<HashMap<u32, Vec<csharp::Starter>>>,
    list: OnceLock<Option<[u32; 3]>>,
    delegate: OnceLock<Option<(u32, [Option<u32>; 2], u32)>>,
    /// classes in il2cpp's own globals: where, which one
    basics: OnceLock<Vec<(u64, u32)>>,
    object: OnceLock<Option<u32>>,
    /// every List<int> there is -> the first one. il2cpp can have the same one a few times
    first: OnceLock<HashMap<u64, u64>>,
    lays: OnceLock<bool>,
}

/// il2cpp's own list of types. fields and methods only say "number 1234 in there"
struct Types {
    at: u64,
    count: u64,
    /// for every type definition: a pointer to where its fields are in an object
    offsets: u64,
    /// same for how big one is
    sizes: u64,
    /// "ref" is one bit, and it moved once
    by_ref: u32,
    /// generic types point at the real one. before v27 it's a number
    pointers: bool,
    /// the globals that get something from the metadata: where the list of them is, and how many. only before v27
    globals: Option<(u64, u64)>,
    /// where the one that points at all of these lists says how many types there are
    from: u64,
}

/// il2cpp's own list of every method that has its <T>s filled in, like `Get<Thing>()`
struct Generics {
    /// 3 numbers each: which method, what the class got, what the method got
    specs: u64,
    count: u64,
    /// what goes into the <>, a pointer for each
    insts: (u64, u64),
    /// number of one of those -> its code. different ones can share it
    code: HashMap<u32, u64>,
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
    let mut field_owner = vec![NONE; s.rows("fields", ["name"]).count()];
    for (i, [first, n]) in s.rows("typeDefinitions", ["fields", "fieldCount"]).enumerate() {
        field_owner.iter_mut().skip(first as usize).take(n as usize).for_each(|o| *o = i as u32);
    }
    // properties and events are both a name and two methods
    let pairs = |all: Vec<[u32; 3]>, columns| {
        let mut pairs = HashMap::new();
        for [first, n, m0, mn] in s.rows("typeDefinitions", columns).filter(|r| r[0] != NONE && r[2] != NONE) {
            for p in all.iter().skip(first as usize).take(n as usize) {
                let name = s.string(p[0]);
                // Thing.Name is for one interface only, nobody can write x.Thing.Name
                if name.is_empty() || name.contains('.') {
                    continue;
                }
                for (m, sets) in [(p[1], false), (p[2], true)] {
                    // counts from the type's first method
                    if let Some(at) = m0.checked_add(m).filter(|at| m < mn && (*at as usize) < methods.len()) {
                        pairs.insert(at, (name.clone(), sets));
                    }
                }
            }
        }
        pairs
    };
    let props = pairs(s.rows("properties", ["name", "get", "set"]).collect(), ["properties", "propertyCount", "methods", "methodCount"]);
    let events = pairs(s.rows("events", ["name", "add", "remove"]).collect(), ["events", "eventCount", "methods", "methodCount"]);
    let types = types_table(b, s);
    let generics = types.as_ref().and_then(|t| generics_table(b, t, methods.len() as u32, &code));
    let mut me = Linked { e, b, s, methods, types, generics, outer, field_owner, props, events, first_slot: OnceLock::new(), own: OnceLock::new(), starters: OnceLock::new(), list: OnceLock::new(), delegate: OnceLock::new(), basics: OnceLock::new(), object: OnceLock::new(), first: OnceLock::new(), lays: OnceLock::new() };
    me.share();
    Ok(me)
}

/// that one says which code belongs to which method. only believed when every row of it makes sense and there's only one list of code that fits
fn generics_table(b: &[u8], t: &Types, methods: u32, code: &dyn Fn(u64) -> bool) -> Option<Generics> {
    let list = |at: u64| Some((u64at(b, at as usize), follow(b, at + 8)?));
    let end = |(n, at): (u64, u64), size: u64| n.checked_mul(size)?.checked_add(at).filter(|e| n > 0 && *e <= b.len() as u64);
    let (insts, table, specs) = (list(t.from.checked_sub(32)?)?, list(t.from - 16)?, list(t.from + 16)?);
    (end(insts, 8)?, end(specs, 12)?, end(table, 12)?);
    let num = |at: u64, i: u64| u32at(b, (at + i * 4) as usize);
    let fine = |i: u32| i == NONE || (i as u64) < insts.0;
    if !(0..specs.0).all(|i| num(specs.1 + i * 12, 0) < methods && fine(num(specs.1 + i * 12, 1)) && fine(num(specs.1 + i * 12, 2))) {
        return None;
    }
    // a row got one number more in v24.5
    for size in [16, 12] {
        if end(table, size).is_none() {
            continue;
        }
        let rows: HashMap<u32, u32> = (0..table.0).map(|i| (num(table.1 + i * size, 0), num(table.1 + i * size, 1))).collect();
        if rows.len() as u64 != table.0 || !rows.iter().all(|(s, c)| (*s as u64) < specs.0 && (*c as u64) <= table.0) {
            continue;
        }
        let n = *rows.values().max()? as u64 + 1;
        let mut hit = None;
        for at in (0..(b.len() as u64).saturating_sub(16)).step_by(8).filter(|at| u64at(b, *at as usize) == n) {
            let Some(l) = list(at).filter(|l| end(*l, 8).is_some() && (0..n).all(|i| code(u64at(b, (l.1 + i * 8) as usize)))) else { continue };
            if hit.replace(l.1).is_some_and(|old| old != l.1) {
                return None;
            }
        }
        let hit = hit?;
        let code = rows.into_iter().filter_map(|(s, c)| Some((s, u64at(b, (hit + c as u64 * 8) as usize).checked_sub(LOAD_BASE)?))).collect();
        return Some(Generics { specs: specs.1, count: specs.0, insts, code });
    }
    None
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
        let (Some(offsets), Some(sizes)) = (follow(b, at + 8), follow(b, at + 24)) else { continue };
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
            let t = Types { at: list, count, offsets, sizes, by_ref: if new { 1 << 29 } else { 1 << 30 }, pointers: s.number() >= 27, globals: follow(b, at + 40).map(|p| (p, word(at + 32))), from: back };
            if hit.replace(t).is_some_and(|old: Types| old.at != list) {
                return None;
            }
        }
    }
    hit
}

/// the first bits of a type are what the parameter said: 1 = in, 2 = out, both = a normal ref
fn way(bits: u32) -> &'static str {
    match bits & 3 {
        1 => "in",
        2 => "out",
        _ => "ref",
    }
}

impl csharp::Names for Linked<'_> {
    fn field(&self, i: u32) -> Option<(String, String, u32, bool)> {
        let [name, of] = self.s.row("fields", i, ["name", "type"])?;
        // fields don't say whose they are, but they're in order
        let owner = *self.field_owner.get(i as usize)?;
        Some((self.own_name(&self.s.string(name)), self.letter_fine(of), owner, self.bits(of) & 0x10 != 0))
    }
    fn method(&self, i: u32) -> Option<csharp::Method> {
        let [name, owner, flags, takes, back, p0] = self.s.row("methods", i, ["name", "owner", "flags", "paramCount", "return", "params"])?;
        let params: Vec<u32> = (0..takes).map_while(|k| self.s.row("parameters", p0.checked_add(k)?, ["type"])).map(|r| r[0]).collect();
        let kinds = params.iter().map(|p| self.letter_fine(*p)).collect();
        let ways = params.iter().map(|p| self.way_of(*p)).collect();
        Some(csharp::Method { name: self.s.string(name), owner, fixed: flags & 0x10 != 0, takes: takes as usize, kinds, ways, back: self.letter_fine(back), open: flags & 0x40 != 0, prop: self.props.get(&i).cloned(), event: self.events.get(&i).cloned(), of: None })
    }
    fn generic(&self, i: u32) -> Option<(csharp::Method, u64)> {
        let g = self.generics.as_ref()?;
        let [m, of, with] = self.spec(i)?;
        let mut out = csharp::Names::method(self, m)?;
        let [back, takes, p0] = self.s.row("methods", m, ["return", "paramCount", "params"])?;
        let put = [self.inst(of), self.inst(with)];
        let letter = |i: u32| self.type_place(i).map_or("?".into(), |at| self.letter_in(at, 0, Some(&put), true));
        out.back = letter(back);
        out.kinds = (0..takes).map_while(|k| self.s.row("parameters", p0.checked_add(k)?, ["type"])).map(|r| letter(r[0])).collect();
        let t = self.types.as_ref()?;
        let all = |p: &[u64]| p.iter().map(|p| short(&self.spell(t, *p, &Cell::new(100)))).collect::<Vec<_>>().join(", ");
        if !put[1].is_empty() {
            out.name = format!("{}<{}>", out.name, all(&put[1]));
        }
        if !put[0].is_empty() {
            let n = short(&self.type_name(out.owner));
            out.of = Some(format!("{}<{}>", n.rsplit_once('<').map_or(&n[..], |x| x.0), all(&put[0])));
        }
        Some((out, *g.code.get(&i)?))
    }
    fn how_big(&self, class: u32) -> Option<u32> {
        let t = self.types.as_ref()?;
        let [open] = self.s.row("typeDefinitions", class, ["container"])?;
        follow(self.b, t.sizes + class as u64 * 8).filter(|p| open == NONE && p + 4 <= self.b.len() as u64).map(|p| u32at(self.b, p as usize)).filter(|s| (16..=1 << 20).contains(s))
    }
    fn walk(&self, i: u32) -> Option<csharp::Walk> {
        let t = self.types.as_ref()?;
        let [m, of, _] = self.spec(i)?;
        let [name, owner, back, takes, flags] = self.s.row("methods", m, ["name", "owner", "return", "paramCount", "flags"])?;
        let put = self.inst(of);
        let (step, d, args) = match &self.s.string(name)[..] {
            "GetEnumerator" => {
                let at = self.type_place(back).filter(|at| u32at(self.b, *at as usize + 8) >> 16 & 0xff == 0x15)?;
                (csharp::Step::Start, self.def_of(t, at)?, self.args(at, &put)?)
            }
            "MoveNext" => (csharp::Step::Next, owner, put),
            "Dispose" => (csharp::Step::End, owner, put),
            _ => return None,
        };
        let [bits, first, n] = self.s.row("typeDefinitions", d, ["bits", "fields", "fieldCount"])?;
        // c#'s own ones. one a game made could do anything in there
        let own = |d: u32, end: &str| self.type_name(d).strip_prefix("System.Collections.Generic.").is_some_and(|n| n.contains(end));
        if takes != 0 || flags & 0x10 != 0 || bits & 1 == 0 || !own(d, "Enumerator") {
            return None;
        }
        // same as filled_in: one wrong one and nobody gets told anything
        if !*self.lays.get_or_init(|| matches!(self.lays(), (1.., 0))) {
            return None;
        }
        let (all, size, _) = self.laid(d, &args, 0)?;
        let now = ["current", "currentValue", "currentKey", "currentElement"];
        let mut now = (first..first.checked_add(n)?).filter(|f| self.s.row("fields", *f, ["name"]).is_some_and(|r| now.contains(&self.s.string(r[0]).trim_start_matches('_'))));
        let f = now.next().filter(|_| now.next().is_none())?;
        let (at, of, _) = *all.iter().find(|x| x.2 == f)?;
        let filled = [args.clone(), vec![]];
        let letter = |at: u64, put: &[Vec<u64>; 2]| Some(self.letter_in(at, 0, Some(put), true)).filter(|l| !l.contains('?'));
        let mut out = csharp::Walk { step, size, at, each: self.room(of, &args, 0)?.0, kind: letter(of, &filled), parts: vec![] };
        // the T can be a struct itself
        let real = match u32at(self.b, of as usize + 8) >> 16 & 0xff {
            0x13 => *args.get(self.s.row("genericParameters", u64at(self.b, of as usize) as u32, ["num"])?[0] as usize)?,
            _ => of,
        };
        if out.kind.is_none() || out.kind.as_ref().is_some_and(|k| k.starts_with('s')) {
            let k = self.def_of(t, real)?;
            let pair = out.kind.is_none();
            if pair && !own(k, "KeyValuePair<") {
                return None;
            }
            let with = if pair { self.args(real, &args)? } else { vec![] };
            for (o, of, f) in self.laid(k, &with, 0)?.0 {
                let name = match &self.s.string(self.s.row("fields", f, ["name"])?[0])[..] {
                    "key" if pair => "Key".into(),
                    "value" if pair => "Value".into(),
                    _ if pair => return None,
                    _ => format!("f_{f}"),
                };
                // a struct in a struct can still be there as long as nobody looks at it
                let Some(l) = letter(of, &[with.clone(), vec![]]) else { continue };
                out.parts.push((o, self.room(of, &with, 0)?.0, name, l));
            }
        }
        Some(out)
    }
    fn slot(&self, class: &str, slot: u32) -> Option<String> {
        let t = self.types.as_ref()?;
        let (k, n) = class.split_once('_')?;
        let n: u64 = n.parse().ok()?;
        // where its type is, when that says what goes into the <>
        let (mut d, mut at) = match k {
            "T" => (n as u32, None),
            "Y" | "G" => {
                let at = if k == "Y" { self.type_place(n as u32)? } else { Some(n).filter(|at| at + 12 <= self.b.len() as u64)? };
                (self.def_of(t, at)?, (u32at(self.b, at as usize + 8) >> 16 & 0xff == 0x15).then_some(at))
            }
            _ => return None,
        };
        for _ in 0..32 {
            let [first, many, parent] = self.s.row("typeDefinitions", d, ["methods", "methodCount", "parent"])?;
            if first != NONE {
                for i in first..first.checked_add(many)? {
                    // 0x40 = virtual. a T in there needs to know what it is
                    if self.s.row("methods", i, ["slot", "flags"]).is_some_and(|r| r[0] == slot && r[1] & 0x40 != 0) {
                        return Some(at.map_or(format!("v_{i}"), |at| format!("v_{i}_{at}")));
                    }
                }
            }
            let up = self.type_place(parent)?;
            let filled = u32at(self.b, up as usize + 8) >> 16 & 0xff == 0x15;
            at = (filled && !self.open(up, 0)).then_some(up);
            // mscorlib's object is only a kind of type, not a number
            d = if u32at(self.b, up as usize + 8) >> 16 & 0xff == 0x1c { self.object()? } else { self.def_of(t, up)? };
        }
        None
    }
    #[cfg(test)]
    fn slot_of(&self, i: u32) -> Option<(u32, u32, bool)> {
        let [slot, owner] = self.s.row("methods", i, ["slot", "owner"])?;
        Some((slot, owner, self.s.row("typeDefinitions", owner, ["flags"])?[0] & 0x20 != 0))
    }
    #[cfg(test)]
    fn class_in(&self, k: &str) -> Option<u32> {
        let (k, n) = k.split_once('_')?;
        let n = n.parse().ok()?;
        match k {
            "T" => Some(n),
            "G" => self.def_of(self.types.as_ref()?, n as u64),
            _ => self.def_of(self.types.as_ref()?, self.type_place(n)?),
        }
    }
    fn starters(&self, class: u32) -> Option<&[csharp::Starter]> {
        self.starters.get()?.get(&class).map(|s| &s[..])
    }
    fn parent(&self, class: u32) -> Option<u32> {
        let [up] = self.s.row("typeDefinitions", class, ["parent"]).filter(|r| r[0] != NONE)?;
        self.def_of(self.types.as_ref()?, self.type_place(up)?)
    }
    fn way(&self, p: u32) -> Option<&'static str> {
        self.way_of(self.s.row("parameters", p, ["type"])?[0])
    }
    fn is_public(&self, field: u32) -> bool {
        self.s.row("fields", field, ["type"]).is_some_and(|r| self.bits(r[0]) & 7 == 6)
    }
    fn is_struct(&self, class: u32) -> bool {
        self.s.row("typeDefinitions", class, ["bits"]).is_some_and(|r| r[0] & 1 != 0)
    }
    fn parts(&self, class: u32) -> Option<Vec<u32>> {
        let [bits, first, n] = self.s.row("typeDefinitions", class, ["bits", "fields", "fieldCount"])?;
        let all = first..first.checked_add(n)?;
        // 0x50 = const or static
        (bits & 1 != 0 && n <= 64).then(|| all.filter(|f| self.s.row("fields", *f, ["type"]).is_some_and(|[t]| self.bits(t) & 0x50 == 0)).collect())
    }
    fn is_propertys(&self, field: u32) -> bool {
        self.s.row("fields", field, ["name"]).is_some_and(|r| self.own_name(&self.s.string(r[0])) != self.s.string(r[0]))
    }
    fn delegate(&self) -> Option<(u32, [Option<u32>; 2], u32)> {
        *self.delegate.get_or_init(|| {
            let of = self.fields_of("Delegate", "System")?;
            Some((of("invoke_impl")?, [of("method_code"), of("m_target")], of("method")?))
        })
    }
    fn invoke(&self, kind: &str) -> Option<String> {
        let (k, n) = kind.split_once('_')?;
        let n: u32 = n.parse().ok()?;
        let d = match k {
            "T" => n,
            "G" => self.def_of(self.types.as_ref()?, Some(n as u64).filter(|at| at + 12 <= self.b.len() as u64)?)?,
            "Y" => self.def_of(self.types.as_ref()?, self.type_place(n)?)?,
            _ => return None,
        };
        if !self.is_delegate(&d.to_string()) {
            return None;
        }
        let [first, many] = self.s.row("typeDefinitions", d, ["methods", "methodCount"])?;
        let mut all = (first..first.checked_add(many)?).filter(|m| self.s.row("methods", *m, ["name"]).is_some_and(|r| self.s.string(r[0]) == "Invoke"));
        let m = all.next().filter(|_| all.next().is_none())?;
        Some(match k {
            "T" => format!("inv_{m}"),
            "Y" => format!("inv_{m}_{}", self.type_place(n)?),
            _ => format!("inv_{m}_{n}"),
        })
    }
    fn list(&self) -> Option<[u32; 3]> {
        *self.list.get_or_init(|| {
            let of = self.fields_of("List`1", "System.Collections.Generic")?;
            Some([of("_items")?, of("_size")?, of("_version")?])
        })
    }
    fn first_slot(&self) -> Option<u64> {
        *self.first_slot.get_or_init(|| self.count_slots())
    }
    fn method_of(&self, i: u32, at: u64) -> Option<csharp::Method> {
        let mut out = csharp::Names::method(self, i)?;
        let data = u64at(self.b, at as usize).checked_sub(LOAD_BASE).filter(|p| *p + 24 <= self.b.len() as u64)?;
        let of = follow(self.b, data + 8).filter(|p| *p + 16 <= self.b.len() as u64)?;
        let list = follow(self.b, of + 8)?;
        let all: Option<Vec<u64>> = (0..u32at(self.b, of as usize).min(64) as u64).map(|k| follow(self.b, list + k * 8).filter(|p| *p + 12 <= self.b.len() as u64)).collect();
        let put = [all?, vec![]];
        let [back, takes, p0] = self.s.row("methods", i, ["return", "paramCount", "params"])?;
        let letter = |i: u32| self.type_place(i).map_or("?".into(), |at| self.letter_in(at, 0, Some(&put), true));
        out.back = letter(back);
        out.kinds = (0..takes).map_while(|k| self.s.row("parameters", p0.checked_add(k)?, ["type"])).map(|r| letter(r[0])).collect();
        Some(out)
    }
    fn is_delegate(&self, class: &str) -> bool {
        let d = match class.strip_prefix("typ_") {
            Some(n) => n.parse().ok().and_then(|n| self.def_of(self.types.as_ref()?, self.type_place(n)?)),
            None => class.parse().ok(),
        };
        // the one right above has to be it
        let up = d.and_then(|d| self.class_of(self.s.row("typeDefinitions", d, ["parent"])?[0]));
        up.and_then(|u| self.s.row("typeDefinitions", u, ["name"])).is_some_and(|r| self.s.string(r[0]) == "MulticastDelegate")
    }
    fn made_from(&self, i: u32, class: u32) -> bool {
        self.type_place(i).filter(|p| u32at(self.b, *p as usize + 8) >> 16 & 0xff == 0x15).and_then(|p| self.def_of(self.types.as_ref()?, p)) == Some(class)
    }
    fn numbers(&self, i: u32) -> Option<Vec<u8>> {
        let t = self.types.as_ref()?;
        let [of, k] = self.s.row("fieldRefs", i, ["type", "field"])?;
        let [first, many] = self.s.row("typeDefinitions", self.def_of(t, self.type_place(of)?)?, ["fields", "fieldCount"])?;
        let f = first.checked_add(k).filter(|_| k < many)?;
        let [of] = self.s.row("fields", f, ["type"])?;
        // 0x100 = there's data in the file for it. a const has some too, but that can be packed
        let d = Some(of).filter(|of| self.bits(*of) & 0x150 == 0x110).and_then(|of| self.def_of(t, self.type_place(of)?).or_else(|| self.basic(of)))?;
        let size = u32at(self.b, follow(self.b, t.sizes + d as u64 * 8).filter(|p| *p + 4 <= self.b.len() as u64)? as usize).checked_sub(16)? as usize;
        let mut all = self.s.rows("fieldDefaultValues", ["owner", "data"]).filter(|r| r[0] == f);
        let [_, at] = all.next().filter(|_| all.next().is_none())?;
        Some(self.s.constants().get(at as usize..(at as usize).checked_add(size)?)?.to_vec())
    }
    fn type_name(&self, i: u32) -> Option<String> {
        Some(short(&self.type_at(i))).filter(|n| !n.contains('?'))
    }
    fn type_of(&self, i: u32) -> Option<String> {
        let name = csharp::Names::type_name(self, i)?;
        let open = self.class_of(i).and_then(|c| self.s.row("typeDefinitions", c, ["container"])).is_some_and(|r| r[0] != NONE);
        let (start, args) = name.rsplit_once('<').filter(|_| open && name.ends_with('>')).unwrap_or((&name, ""));
        Some(if args.is_empty() { name } else { format!("{start}<{}>", ",".repeat(args.matches(',').count())) })
    }
    fn field_in(&self, at: u64, f: u32) -> Option<String> {
        self.filled_in(at)?.0.into_iter().find(|x| x.2 == f).map(|x| x.1)
    }
    fn field_from(&self, class: u32, f: u32) -> Option<String> {
        let container = |k: u32| Some(self.s.row("typeDefinitions", k, ["container"])?[0]);
        if container(*self.field_owner.get(f as usize)?)? == NONE {
            return None;
        }
        let mut k = class;
        for _ in 0..32 {
            let [parent] = self.s.row("typeDefinitions", k, ["parent"])?;
            let p = self.type_place(parent)?;
            if u32at(self.b, p as usize + 8) >> 16 & 0xff == 0x15 {
                return csharp::Names::field_in(self, p, f);
            }
            k = self.class_of(parent)?;
        }
        None
    }
    fn type_letter(&self, i: u32) -> Option<String> {
        Some(self.letter_fine(i))
    }
    fn param(&self, i: u32) -> Option<(String, String)> {
        let [name, of] = self.s.row("parameters", i, ["name", "type"])?;
        Some((self.s.string(name), self.letter_fine(of)))
    }
    fn class(&self, i: u32) -> Option<String> {
        Some(short(&self.type_name(i)))
    }
    fn text(&self, i: u32) -> Option<String> {
        String::from_utf8(self.s.literal(i as usize).to_vec()).ok()
    }
    fn comes_from(&self, a: u32, b: u32) -> bool {
        let mut at = a;
        // a broken file could go in circles
        for _ in 0..32 {
            let Some(up) = self.s.row("typeDefinitions", at, ["parent"]).filter(|r| r[0] != NONE) else { return false };
            if self.is_object(b) && self.bits(up[0]) >> 16 & 0xff == 0x1c {
                return true;
            }
            // List<int> is a List too
            match self.type_place(up[0]).and_then(|at| self.def_of(self.types.as_ref()?, at)) {
                Some(p) if p == b => return true,
                Some(p) => at = p,
                None => return false,
            }
        }
        false
    }
    fn field_at(&self, class: u32, at: u32) -> Option<(u32, u32)> {
        self.found_at(class, at, 0)
    }
    fn first_static(&self, class: u32) -> Option<u32> {
        // only things and lists, that's what gets swapped
        self.found_at(class, 0, 0x10).filter(|f| f.1 == 8).map(|f| f.0)
    }
    fn empty_new(&self, class: u32) -> Option<bool> {
        let [up] = self.s.row("typeDefinitions", class, ["parent"])?;
        if self.bits(up) >> 16 & 0xff != 0x1c {
            return None;
        }
        let mine = self.s.rows("methods", ["owner", "name", "paramCount", "flags"]).filter(|m| m[0] == class);
        Some(mine.into_iter().any(|m| m[2] == 0 && m[3] & 0x10 == 0 && self.s.string(m[1]) == ".ctor"))
    }
    fn is_sealed(&self, class: u32) -> bool {
        self.s.row("typeDefinitions", class, ["flags"]).is_some_and(|r| r[0] & 0x100 != 0)
    }
    fn unboxed(&self, class: u32) -> Option<String> {
        Some(self.letter(self.s.row("typeDefinitions", class, ["byval"])?[0])).filter(|l| !l.contains('?'))
    }
    fn is_plain(&self, i: u32) -> bool {
        let Some([byval, parent]) = self.s.row("typeDefinitions", i, ["byval", "parent"]) else { return false };
        let up = self.types.as_ref().and_then(|t| self.def_of(t, self.type_place(parent)?)).and_then(|u| self.s.row("typeDefinitions", u, ["name"]));
        matches!(self.bits(byval) >> 16 & 0xff, 2..=0xd) || up.is_some_and(|r| self.s.string(r[0]) == "Enum")
    }
    fn is_error(&self, mut i: u32) -> bool {
        for _ in 0..32 {
            let Some([name, parent]) = self.s.row("typeDefinitions", i, ["name", "parent"]) else { return false };
            let up = self.types.as_ref().and_then(|t| self.def_of(t, self.type_place(parent)?));
            if self.s.string(name) == "Exception" && self.type_place(parent).is_some_and(|p| u32at(self.b, p as usize + 8) >> 16 & 0xff == 0x1c) {
                return true;
            }
            let Some(up) = up else { return false };
            i = up;
        }
        false
    }
    fn is_object(&self, i: u32) -> bool {
        self.s.row("typeDefinitions", i, ["byval"]).is_some_and(|r| self.bits(r[0]) >> 16 & 0xff == 0x1c)
    }
    fn spell(&self, l: &str) -> Option<String> {
        let (c, rest) = (l.chars().next()?, l.get(1..)?);
        Some(match c {
            'c' | 's' => csharp::Names::class(self, rest.parse().ok()?)?,
            // a class with its <T>s filled in, by where it is
            'g' => short(&self.spell(self.types.as_ref()?, rest.parse().ok().filter(|at| *at < self.b.len() as u64)?, &Cell::new(100))),
            'a' => csharp::Names::spell(self, rest)? + "[]",
            _ => ["void", "bool", "char", "sbyte", "byte", "short", "ushort", "int", "uint", "long", "ulong", "float", "double", "string", "object"]["vbh12345678fdto".find(c)?].into(),
        })
    }
}

impl Linked<'_> {
    /// name -> which field, for a class there's only one of
    fn fields_of(&self, name: &str, space: &str) -> Option<impl Fn(&str) -> Option<u32> + '_> {
        let mut all = self.s.rows("typeDefinitions", ["name", "namespace", "fields", "fieldCount"]).filter(|r| self.s.string(r[0]) == name && self.s.string(r[1]) == space);
        let [_, _, first, many] = all.next().filter(|_| all.next().is_none())?;
        let end = first.checked_add(many)?;
        Some(move |name: &str| (first..end).find(|i| self.s.row("fields", *i, ["name"]).is_some_and(|r| self.s.string(r[0]) == name)))
    }

    /// `delegate void Pressed(int n);` is all somebody wrote, the four methods in there are il2cpp's. gives back the one with the arguments
    fn delegate_call(&self, i: u32) -> Option<u32> {
        if !csharp::Names::is_delegate(self, &i.to_string()) {
            return None;
        }
        let [first, many] = self.s.row("typeDefinitions", i, ["methods", "methodCount"])?;
        let mut call = None;
        for m in first..first.checked_add(many)? {
            match &self.s.string(self.s.row("methods", m, ["name"])?[0])[..] {
                "Invoke" if call.is_none() => call = Some(m),
                ".ctor" | "BeginInvoke" | "EndInvoke" => {}
                _ => return None,
            }
        }
        call
    }

    /// `int Lives { get; set; }` keeps it in a field nobody can write the name of
    fn own_name(&self, n: &str) -> String {
        n.strip_prefix('<').and_then(|n| n.strip_suffix(">k__BackingField")).filter(|n| !n.contains('.')).unwrap_or(n).into()
    }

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
        if bits & t.by_ref != 0 { format!("{} {name}", way(bits)) } else { name }
    }

    /// what every class is called in c. two can end up with the same one, the second one gets a number
    fn struct_names(&self) -> Vec<String> {
        let mut used: HashMap<String, u32> = HashMap::new();
        let mut taken: HashSet<String> = HashSet::new();
        (0..self.s.rows("typeDefinitions", ["name"]).count() as u32).map(|i| {
            let n = c_name(&self.type_name(i));
            let mut one = n.clone();
            while !taken.insert(one.clone()) {
                let k = used.entry(n.clone()).or_default();
                *k += 1;
                one = format!("{n}_{k}");
            }
            one
        }).collect()
    }

    /// where il2cpp's own thing about a class says where the statics are, and if it's set up. it grew twice in v24
    fn class_places(&self) -> (u32, u32) {
        match self.s.version {
            "24.0" => (0xa0, 0xbc),
            v if v.starts_with("24.1") => (0xb8, 0xd8),
            _ => (0xb8, 0xe0),
        }
    }

    /// same as il2cppdumper's, so the ghidra and ida scripts that come with it can read it
    pub fn script(&self) -> String {
        let names: Vec<String> = (0..self.s.rows("typeDefinitions", ["name"]).count() as u32).map(|i| self.type_name(i)).collect();
        let structs = self.struct_names();
        let mut known: HashMap<u32, Option<(String, char)>> = HashMap::new();
        let mut c_type = |i: u32| known.entry(i).or_insert_with(|| self.c_type(self.type_place(i)?, &structs, 16)).clone();
        let mut out = String::from("{\n  \"ScriptMethod\": [");
        let mut all = vec![];
        for ([name, owner, back, p0, pn, flags], at) in self.s.rows("methods", ["name", "owner", "return", "params", "paramCount", "flags"]).zip(&self.methods) {
            let Some(at) = at else { continue };
            let full = format!("{}$${}", names.get(owner as usize).map_or("?", |n| n), self.s.string(name));
            // the c version, when every type in it makes sense
            let mut c = || {
                let (back, l) = c_type(back)?;
                let mut letters = l.to_string();
                let mut takes = vec![];
                if flags & 0x10 == 0 {
                    let (of, l) = c_type(self.s.row("typeDefinitions", owner, ["byval"])?[0])?;
                    letters.push(l);
                    takes.push(format!("{of} __this"));
                } else if self.s.version == "24.0" {
                    // the oldest ones give static methods one too, it's always empty
                    letters.push('i');
                    takes.push("Il2CppObject* __this".into());
                }
                for k in 0..pn {
                    let [name, of] = self.s.row("parameters", p0.checked_add(k)?, ["name", "type"])?;
                    let (of, l) = c_type(of)?;
                    letters.push(l);
                    takes.push(format!("{of} {}", c_name(&self.s.string(name))));
                }
                takes.push("const MethodInfo* method".into());
                Some((format!("{back} {} ({});", c_name(&full), takes.join(", ")), letters + "i"))
            };
            let (c, letters) = c().unwrap_or_default();
            let comma = if all.is_empty() { "" } else { "," };
            let _ = write!(out, "{comma}\n    {{\"Address\": {at}, \"Name\": {}, \"Signature\": {}, \"TypeSignature\": \"{letters}\"}}", quote(&full), quote(&c));
            all.push(*at);
        }
        all.sort_unstable();
        all.dedup();
        let all: Vec<String> = all.iter().map(|a| a.to_string()).collect();
        out.push_str("\n  ]");
        let mut lists = [vec![], vec![], vec![]];
        for (at, kind, n) in self.filled() {
            let Some((list, row)) = self.script_row(kind, n, &names, &structs) else { continue };
            lists[list].push(format!("\n    {{\"Address\": {at}, {row}}}"));
        }
        for (name, rows) in ["ScriptString", "ScriptMetadata", "ScriptMetadataMethod"].iter().zip(lists) {
            let _ = write!(out, ",\n  \"{name}\": [{}{}]", rows.join(","), if rows.is_empty() { "" } else { "\n  " });
        }
        let _ = write!(out, ",\n  \"Addresses\": [{}]\n}}\n", all.join(", "));
        out
    }

    /// what script.json says about a global: which list it's in, and the rest of the row
    fn script_row(&self, kind: u32, n: u32, names: &[String], structs: &[String]) -> Option<(usize, String)> {
        let t = self.types.as_ref()?;
        let spelled = |at: u64| Some(self.spell(t, at, &Cell::new(100))).filter(|n| !n.contains('?'));
        Some(match kind {
            1 | 2 => {
                let at = self.type_place(n)?;
                let name = spelled(at)?;
                if kind == 2 {
                    (1, format!("\"Name\": {}, \"Signature\": \"Il2CppType*\"", quote(&(name + "_var"))))
                } else {
                    let c = self.c_struct(at, structs, 16)?;
                    let c = if c.ends_with("_array") { "Il2CppClass*".into() } else { c + "_c*" };
                    (1, format!("\"Name\": {}, \"Signature\": {}", quote(&(name + "_TypeInfo")), quote(&c)))
                }
            }
            3 => {
                let [name, owner] = self.s.row("methods", n, ["name", "owner"])?;
                let name = format!("Method${}.{}()", names.get(owner as usize)?, self.s.string(name));
                (2, format!("\"Name\": {}, \"MethodAddress\": {}", quote(&name), self.methods.get(n as usize)?.unwrap_or(0)))
            }
            4 => {
                let [of, k] = self.s.row("fieldRefs", n, ["type", "field"])?;
                let at = self.type_place(of)?;
                let [first, count] = self.s.row("typeDefinitions", self.def_of(t, at)?, ["fields", "fieldCount"])?;
                let [f] = self.s.row("fields", first.checked_add(k).filter(|_| k < count)?, ["name"])?;
                (1, format!("\"Name\": {}, \"Signature\": null", quote(&format!("Field${}.{}", spelled(at)?, self.s.string(f)))))
            }
            5 if (n as usize) < self.s.literal_count() => (0, format!("\"Value\": {}", quote(&csharp::Names::text(self, n)?))),
            // 6 = a method with its <T>s filled in. how that list looks changed a few times, nobody checked it
            _ => return None,
        })
    }

    /// type number -> where it is
    fn type_place(&self, i: u32) -> Option<u64> {
        let t = self.types.as_ref()?;
        follow(self.b, t.at + i as u64 * 8).filter(|_| (i as u64) < t.count)
    }

    /// the class behind a type, also when it's one with its <T>s filled in
    fn def_of(&self, t: &Types, at: u64) -> Option<u32> {
        let data = u64at(self.b, at as usize);
        match u32at(self.b, at as usize + 8) >> 16 & 0xff {
            0x11 | 0x12 => u32::try_from(data).ok(),
            0x15 => {
                let g = data.checked_sub(LOAD_BASE).filter(|p| *p < self.b.len() as u64)?;
                if t.pointers { u32::try_from(u64at(self.b, follow(self.b, g)? as usize)).ok() } else { Some(u32at(self.b, g as usize)) }
            }
            _ => None,
        }
    }

    /// what's behind the pointer in a type. for int[,] there's one more in between
    fn inside(&self, at: u64) -> Option<u64> {
        let p = u64at(self.b, at as usize).checked_sub(LOAD_BASE).filter(|p| *p < self.b.len() as u64)?;
        if u32at(self.b, at as usize + 8) >> 16 & 0xff == 0x14 { follow(self.b, p) } else { Some(p) }
    }

    /// what the struct for a type is called in c, without the _o behind it
    fn c_struct(&self, at: u64, structs: &[String], deep: u32) -> Option<String> {
        let t = self.types.as_ref()?;
        let deep = deep.checked_sub(1)?;
        Some(match u32at(self.b, at as usize + 8) >> 16 & 0xff {
            k @ 0x01..=0x0e => format!("System_{}", ["Void", "Boolean", "Char", "SByte", "Byte", "Int16", "UInt16", "Int32", "UInt32", "Int64", "UInt64", "Single", "Double", "String"][k as usize - 1]),
            0x0f => self.c_struct(self.inside(at)?, structs, deep)?,
            0x11 | 0x12 => structs.get(self.def_of(t, at)? as usize)?.clone(),
            0x13 | 0x1c | 0x1e => "System_Object".into(),
            0x14 | 0x1d => self.c_struct(self.inside(at)?, structs, deep)? + "_array",
            0x15 => {
                let d = self.def_of(t, at)?;
                let name = self.spell(t, at, &Cell::new(100));
                if name.contains('?') {
                    return None;
                }
                // Thing<int> instead of Thing<T>, and the number if that one got one
                structs.get(d as usize)?.replace(&c_name(&self.type_name(d)), &c_name(["ref ", "out ", "in "].iter().find_map(|w| name.strip_prefix(w)).unwrap_or(&name)))
            }
            0x16 => "System_TypedReference".into(),
            0x18 => "System_IntPtr".into(),
            0x19 => "System_UIntPtr".into(),
            _ => return None,
        })
    }

    /// a type in c, and the letter for it. None = there's something in it that makes no sense
    fn c_type(&self, at: u64, structs: &[String], deep: u32) -> Option<(String, char)> {
        let t = self.types.as_ref()?;
        let deep = deep.checked_sub(1)?;
        let bits = u32at(self.b, at as usize + 8);
        let k = bits >> 16 & 0xff;
        let c = match k {
            0x01..=0x0e => ["void", "bool", "uint16_t", "int8_t", "uint8_t", "int16_t", "uint16_t", "int32_t", "uint32_t", "int64_t", "uint64_t", "float", "double", "System_String_o*"][k as usize - 1].into(),
            0x0f => self.c_type(self.inside(at)?, structs, deep)?.0 + "*",
            0x11 | 0x12 | 0x15 => {
                let [b, f] = self.s.row("typeDefinitions", self.def_of(t, at)?, ["bits", "fields"])?;
                if b & 2 != 0 {
                    // an enum is the number in its first field
                    self.c_type(self.type_place(self.s.row("fields", f, ["type"])?[0])?, structs, deep)?.0
                } else {
                    let value = if k == 0x15 { b & 1 != 0 } else { k == 0x11 };
                    self.c_struct(at, structs, deep)? + if value { "_o" } else { "_o*" }
                }
            }
            0x13 | 0x16 | 0x1c | 0x1e => "Il2CppObject*".into(),
            0x14 | 0x1d => self.c_struct(at, structs, deep)? + "*",
            0x18 => "intptr_t".into(),
            0x19 => "uintptr_t".into(),
            _ => return None,
        };
        if bits & t.by_ref != 0 {
            return Some((c + "*", 'i'));
        }
        Some((c, match k {
            0x01 => 'v',
            0x0a | 0x0b => 'j',
            0x0c => 'f',
            0x0d => 'd',
            _ => 'i',
        }))
    }

    /// every class with its fields and methods, close to how it was written
    pub fn dump(&self) -> String {
        let mut out = String::new();
        for [image, first, n] in self.s.rows("images", ["name", "types", "typeCount"]) {
            let _ = writeln!(out, "// {}", self.s.string(image));
            for i in (0..n).map_while(|k| first.checked_add(k)) {
                let Some(c) = self.class(i, None) else { break };
                let _ = write!(out, "\n{c}");
            }
            out.push('\n');
        }
        out
    }

    /// code = what goes in every method, if somebody knows
    fn class(&self, i: u32, code: Option<&HashMap<u32, Code>>) -> Option<String> {
        // Fake.Space.Player is just Player when it's in a file of its own
        let near = code.is_some();
        let say = |n: String| if near { short(&n) } else { n };
        let s = self.s;
        let mut out = String::new();
        let [flags, bits, parent, f0, m0, fn_, mn] = s.row("typeDefinitions", i, ["flags", "bits", "parent", "fields", "methods", "fieldCount", "methodCount"])?;
        if let Some(m) = self.delegate_call(i).filter(|_| near) {
            let [back, p0, pn] = s.row("methods", m, ["return", "params", "paramCount"])?;
            let args: Vec<String> = (0..pn).map_while(|k| s.row("parameters", p0.checked_add(k)?, ["name", "type"])).map(|p| format!("{} {}", say(self.type_at(p[1])), s.string(p[0]))).collect();
            return Some(format!("{}delegate {} {}({});\n", access(flags & 7, true), say(self.type_at(back)), say(self.type_name(i)), args.join(", ")));
        }
        let what = if flags & 0x20 != 0 { "interface" } else if bits & 2 != 0 { "enum" } else if bits & 1 != 0 { "struct" } else { "class" };
        let from = if what == "class" && parent != NONE { say(self.type_at(parent)) } else { "object".into() };
        let _ = writeln!(out, "{}{}{what} {}{}\n{{", access(flags & 7, true), if what == "class" && flags & 0x180 == 0x180 { "static " } else if what == "class" && flags & 0x80 != 0 { "abstract " } else { "" },
            say(self.type_name(i)), if matches!(&from[..], "object" | "?") { String::new() } else { format!(" : {from}") });
        let offsets = self.types.as_ref().and_then(|t| follow(self.b, t.offsets + i as u64 * 8));
        let empty = HashMap::new();
        let code = code.unwrap_or(&empty);
        let methods: Vec<u32> = (0..mn).map_while(|k| m0.checked_add(k)).collect();
        // `get { return Lives; }` for Lives itself is what `get;` turns into
        let auto = |m: u32| code.get(&m).zip(self.props.get(&m)).is_some_and(|(c, (p, sets))| c.body == if *sets { format!("{p} = value;\n") } else { format!("return {p};\n") });
        let hidden: HashSet<&str> = methods.iter().filter(|m| auto(**m)).map(|m| &self.props[m].0[..]).collect();
        let starts: HashMap<u32, &str> = code.values().flat_map(|c| &c.starts).map(|(f, x)| (*f, &x[..])).collect();
        // and `event Action Died;` is a field with two methods il2cpp's compiler made up
        let mut simple: HashMap<&str, String> = HashMap::new();
        for (f, [name, of]) in (0..fn_).map_while(|k| f0.checked_add(k)).filter_map(|f| Some((f, s.row("fields", f, ["name", "type"])?))) {
            let name = s.string(name);
            let both: Vec<_> = methods.iter().filter_map(|m| Some((*m, self.events.get(m).filter(|e| e.0 == name)?))).collect();
            let plain = |(m, e): &(u32, &(String, bool))| {
                let [p, n, bits] = s.row("methods", *m, ["params", "paramCount", "flags"])?;
                let [value, kind] = s.row("parameters", p, ["name", "type"]).filter(|_| n == 1 && (bits & 0x10 != 0) == (self.bits(of) & 0x10 != 0))?;
                let c = code.get(m).filter(|c| c.all && c.base.is_none())?;
                let class = short(&self.type_name(i));
                (self.type_at(kind) == self.type_at(of) && just_an_event(&c.body, e.1, &say(self.type_at(of)), &name, &class, &s.string(value))).then_some(())
            };
            if let [(_, a), (_, b)] = &both[..] {
                if a.1 != b.1 && both.iter().all(|x| plain(x).is_some()) {
                    simple.insert(&a.0, starts.get(&f).map_or(String::new(), |x| format!(" = {x}")));
                }
            }
        }
        for k in 0..fn_ {
            let Some((f, [name, of])) = f0.checked_add(k).and_then(|f| Some((f, s.row("fields", f, ["name", "type"])?))) else { break };
            let at = offsets.map(|o| u32at(self.b, (o + k as u64 * 4) as usize)).filter(|_| what != "enum");
            let kind = match self.bits(of) {
                b if b & 0x40 != 0 => "const ",
                b if b & 0x10 != 0 => "static ",
                _ => "",
            };
            let name = s.string(name);
            if simple.contains_key(&name[..]) {
                continue;
            }
            if near && self.own_name(&name) != name && hidden.contains(&self.own_name(&name)[..]) && !starts.contains_key(&f) {
                continue;
            }
            let start = starts.get(&f).map_or(String::new(), |x| format!(" = {x}"));
            let _ = writeln!(out, "    {}{} {name}{start};{}", if what == "enum" { "" } else { kind }, say(self.type_at(of)), at.map_or(String::new(), |a| format!(" // {a:#x}")));
        }
        let mut done = HashSet::new();
        for m in methods.iter().copied() {
            let Some([name, back, p0, pn, flags, container]) = s.row("methods", m, ["name", "return", "params", "paramCount", "flags", "container"]) else { break };
            let args: Vec<String> = (0..pn).map_while(|k| s.row("parameters", p0.checked_add(k)?, ["name", "type"])).map(|p| format!("{} {}", say(self.type_at(p[1])), s.string(p[0]))).collect();
            let kind = if flags & 0x2010 == 0x2010 { "static extern " } else if flags & 0x10 != 0 { "static " } else if what != "interface" && flags & 0x400 != 0 { "abstract " } else if flags & 0x140 == 0x140 { "virtual " } else if flags & 0x40 != 0 { "override " } else { "" };
            let at = self.methods[m as usize].map_or("no code".into(), |a| format!("{a:#x}"));
            let name = s.string(name);
            let mut head = format!("    {}{kind}{} {name}{}({})", access(flags & 7, false), say(self.type_at(back)), self.generics(container), args.join(", "));
            if near {
                let event = self.events.contains_key(&m);
                let pairs = if event { &self.events } else { &self.props };
                if let Some((p, sets)) = pairs.get(&m) {
                    if !done.insert((event, p)) {
                        continue;
                    }
                    let both: Vec<u32> = methods.iter().copied().filter(|m| pairs.get(m).is_some_and(|x| x.0 == *p)).collect();
                    // the setter gets it last, the getter gives it back
                    let (of, takes) = if *sets || event { args.split_last().map(|(v, rest)| (v.rsplit_once(' ').map_or("?", |v| v.0).to_string(), rest)).unwrap_or(("?".into(), &[])) } else { (say(self.type_at(back)), &args[..]) };
                    let head = format!("    {}{kind}{}{of} {}", access(flags & 7, false), if event { "event " } else { "" }, if takes.is_empty() { p.clone() } else { format!("this[{}]", takes.join(", ")) });
                    let part = |m: u32| match (event, pairs[&m].1) { (false, false) => "get", (false, true) => "set", (true, false) => "add", (true, true) => "remove" };
                    if let Some(start) = simple.get(&p[..]).filter(|_| event) {
                        let _ = writeln!(out, "\n{head}{start};");
                        continue;
                    }
                    if event && both.iter().all(|m| self.methods[*m as usize].is_none()) {
                        let _ = writeln!(out, "{head};");
                        continue;
                    }
                    let less = |m: u32| s.row("methods", m, ["flags"]).filter(|f| f[0] & 7 != flags & 7).map_or("", |f| access(f[0] & 7, false));
                    if both.iter().all(|m| auto(*m) || self.methods[*m as usize].is_none()) {
                        let all: Vec<String> = both.iter().map(|m| format!("{}{};", less(*m), part(*m))).collect();
                        let _ = writeln!(out, "{}{head} {{ {} }}", if self.methods[m as usize].is_some() { "\n" } else { "" }, all.join(" "));
                        continue;
                    }
                    let _ = writeln!(out, "\n{head}\n    {{");
                    for m in both {
                        let at = self.methods[m as usize].map_or("no code".into(), |a| format!("{a:#x}"));
                        let _ = match code.get(&m) {
                            Some(c) => writeln!(out, "        {}{} // {at}\n        {{\n{}        }}", less(m), part(m), indent(&c.body, 12)),
                            None => writeln!(out, "        {}{}; // {at}", less(m), part(m)),
                        };
                    }
                    out.push_str("    }\n");
                    continue;
                }
                let class = short(&self.type_name(i));
                let class = class.split('<').next().unwrap_or("");
                match &name[..] {
                    ".ctor" => head = format!("    {}{class}({})", access(flags & 7, false), args.join(", ")),
                    ".cctor" => head = format!("    static {class}()"),
                    _ => {}
                }
            }
            let _ = match code.get(&m) {
                None => writeln!(out, "{head}; // {at}"),
                Some(Code { outside: Some(from), .. }) => writeln!(out, "\n    {from}\n{head}; // {at}"),
                Some(c) => writeln!(out, "\n{head}{} // {at}\n    {{\n{}    }}", c.base.as_ref().map_or(String::new(), |b| format!(" : {b}")), indent(&c.body, 8)),
            };
        }
        out.push_str("}\n");
        Some(if near { csharp::line_up(&out) } else { out })
    }

    /// the one field that starts there and how big it is. kind 0 = in every object, 0x10 = static
    fn found_at(&self, class: u32, at: u32, kind: u32) -> Option<(u32, u32)> {
        let [first, n] = self.s.row("typeDefinitions", class, ["fields", "fieldCount"])?;
        let o = follow(self.b, self.types.as_ref()?.offsets + class as u64 * 8)?;
        let mut all = (0..n).filter_map(|k| {
            let f = first.checked_add(k)?;
            let [of] = self.s.row("fields", f, ["type"])?;
            (self.bits(of) & 0x50 == kind && self.b.get((o + k as u64 * 4) as usize..)?.len() >= 4 && u32at(self.b, (o + k as u64 * 4) as usize) == at).then(|| (f, self.letter(of)))
        });
        let (f, of) = all.next()?;
        let size = match of.chars().next()? {
            'b' | '1' | '2' => 1,
            'h' | '3' | '4' => 2,
            '5' | '6' | 'f' => 4,
            's' | 'v' => return None,
            _ => 8,
        };
        all.next().is_none().then_some((f, size))
    }

    /// what il2cpp says about a type besides which one it is
    fn bits(&self, i: u32) -> u32 {
        self.types.as_ref().and_then(|t| follow(self.b, t.at + i as u64 * 8).filter(|_| (i as u64) < t.count)).map_or(0, |p| u32at(self.b, p as usize + 8))
    }

    /// a file for every class of these dlls, with the c# that ghidra's c turned into. (name, text), and (all c#, only partly, not at all)
    pub fn sources(&self, wanted: &dyn Fn(&str) -> bool, c: &HashMap<u32, String>) -> (Vec<(String, String)>, [usize; 3]) {
        let mut makes: HashMap<u32, Vec<u32>> = HashMap::new();
        for (i, [name, owner, flags]) in self.s.rows("methods", ["name", "owner", "flags"]).enumerate() {
            if flags & 0x10 == 0 && self.s.string(name) == ".ctor" {
                makes.entry(owner).or_default().push(i as u32);
            }
        }
        let small = makes.into_iter().map(|(k, all)| (k, all.iter().filter_map(|m| csharp::starter(c.get(m)?, k, self)).collect()));
        let _ = self.starters.set(small.collect());
        let (mut out, n) = (vec![], Cell::new([0; 3]));
        for [image, first, count] in self.s.rows("images", ["name", "types", "typeCount"]) {
            let dll = self.s.string(image);
            if !wanted(&dll) {
                continue;
            }
            for i in (0..count).map_while(|k| first.checked_add(k)) {
                let Some([m0, mn]) = self.s.row("typeDefinitions", i, ["methods", "methodCount"]) else { break };
                let mut code = HashMap::new();
                let mn = if self.delegate_call(i).is_some() { 0 } else { mn };
                for m in (0..mn).map_while(|k| m0.checked_add(k)) {
                    if self.methods.get(m as usize).copied().flatten().is_none() {
                        continue;
                    }
                    // 0x2000 = only the name is in here, il2cpp wrote the code that looks for it
                    if let (true, Some(from)) = (self.s.row("methods", m, ["flags"]).is_some_and(|f| f[0] & 0x2000 != 0), c.get(&m).and_then(|c| self.outside(c, m))) {
                        code.insert(m, Code { all: true, body: String::new(), base: None, starts: vec![], outside: Some(from) });
                        continue;
                    }
                    let done = c.get(&m).and_then(|c| csharp::translate(c, i, self));
                    code.insert(m, match done {
                        Some(d) => Code { all: d.odd.is_empty(), body: if d.odd.is_empty() { d.body } else { format!("// not all c# yet: {}\n{}", d.odd.join(", "), d.body) }, base: d.base, starts: d.starts, outside: None },
                        None => Code { all: false, body: "// couldn't get this one\n".into(), base: None, starts: vec![], outside: None },
                    });
                }
                // `int health = 100;` ends up in every constructor. when they don't agree it was something else
                let first = |m: &u32| self.s.row("methods", *m, ["name", "flags"]).is_some_and(|r| self.s.string(r[0]) == ".ctor" && r[1] & 0x10 == 0);
                let mut makes: Vec<u32> = code.keys().copied().filter(first).filter(|m| code[m].base.as_ref().is_none_or(|b| !b.starts_with("this("))).collect();
                makes.sort_unstable();
                if makes.iter().any(|m| code[m].starts != code[&makes[0]].starts) {
                    for m in makes {
                        let c = code.get_mut(&m).unwrap();
                        let sets: String = std::mem::take(&mut c.starts).iter().map(|(f, x)| format!("{} = {x};\n", csharp::Names::field(self, *f).map_or("?".into(), |f| f.0))).collect();
                        if !sets.is_empty() {
                            // object's own one does nothing, so it doesn't matter who's first
                            if csharp::Names::parent(self, i).is_some() {
                                c.all = false;
                                c.body = format!("// not all c# yet: these come before the parent's constructor\n{sets}{}", c.body);
                            } else {
                                c.body.insert_str(c.body.find('\n').filter(|_| c.body.starts_with("//")).map_or(0, |n| n + 1), &sets);
                            }
                        }
                    }
                }
                let mut n1 = n.get();
                code.values().for_each(|c| n1[if c.all { 0 } else if c.body.starts_with("// couldn't") { 2 } else { 1 }] += 1);
                n.set(n1);
                let Some(mut text) = self.class(i, Some(&code)) else { break };
                let name = self.type_name(i);
                // what it's inside of, or the namespace
                let plain = name.split('<').next().unwrap_or("");
                if let Some((space, _)) = plain.rsplit_once('.') {
                    text = format!("{} {space}{}\n\n{text}", if self.outer.contains_key(&i) { "// inside of" } else { "namespace" }, if self.outer.contains_key(&i) { "" } else { ";" });
                }
                out.push((format!("{}/{}.cs", dll.trim_end_matches(".dll"), name.replace('.', "/")), text));
            }
        }
        (out, n.get())
    }

    /// which lib a method is in and what it's called in there. il2cpp puts both in a struct: a text, how long it is, another one, and then
    /// how to call it. this only believes it when all of that is there
    fn outside(&self, c: &str, m: u32) -> Option<String> {
        // ghidra starts counting there
        const BASE: usize = 0x10_0000;
        let hex = |s: &str| usize::from_str_radix(s, 16).ok();
        let num = |s: &str| if let Some(h) = s.strip_prefix("0x") { hex(h) } else { s.parse().ok() };
        // its name says where it is, counted from the end
        let place = |v: &str| hex(v.split_once("Stack_")?.1);
        let mut puts = HashMap::new();
        for (to, x) in c.lines().filter_map(|l| l.trim().strip_suffix(';')?.split_once(" = ")) {
            if let Some(at) = place(to) {
                if puts.insert(at, x).is_some() {
                    return None;
                }
            }
        }
        let mut all = c.match_indices("(&").filter_map(|(i, _)| place(c[i + 2..].split([',', ')']).next()?));
        let start = all.next().filter(|_| all.next().is_none())?;
        let part = |at: usize| puts.get(&start.checked_sub(at)?).copied();
        let text = |at: usize| {
            let from = hex(part(at)?.strip_prefix('&')?.rsplit_once('_')?.1)?.checked_sub(BASE)?;
            let n = num(part(at + 8)?).filter(|n| (1..1000).contains(n))?;
            let b = self.b.get(from..from.checked_add(n + 1)?)?;
            // it ends right there, and it's something you can write down
            let s = std::str::from_utf8(&b[..n]).ok().filter(|s| b[n] == 0 && s.bytes().all(|c| (32..127).contains(&c) && c != b'"' && c != b'\\'))?;
            Some(s.to_string())
        };
        let (lib, name) = (text(0)?, text(16)?);
        // two small numbers that got put there as one, when the second one isn't on its own
        let both = num(part(32)?)?;
        let (call, set) = match part(36) {
            Some(b) => (both, num(b)?),
            None => (both & 0xffff_ffff, both >> 32),
        };
        let mut from = format!("[DllImport(\"{lib}\"");
        if name != self.s.string(self.s.row("methods", m, ["name"])?[0]) {
            let _ = write!(from, ", EntryPoint = \"{name}\"");
        }
        match call {
            0 => {}
            1 => from.push_str(", CallingConvention = CallingConvention.Cdecl"),
            2 => from.push_str(", CallingConvention = CallingConvention.StdCall"),
            _ => return None,
        }
        match set {
            // that's what it is when nobody says
            0 | 2 => {}
            1 => from.push_str(", CharSet = CharSet.Unicode"),
            _ => return None,
        }
        Some(from + ")]")
    }

    /// what ghidra has to know, see unmeta_ghidra.java. every type is a letter: c12 = an object of class 12, s12 = struct 12, a5 = int[]
    pub fn feed(&self, wanted: &dyn Fn(&str) -> bool) -> String {
        let s = self.s;
        let mut out = String::new();
        let Some(t) = &self.types else { return out };
        let word = |p: u64, i: u64| follow(self.b, p + i * 8);
        let fields: Vec<u32> = s.rows("fields", ["type"]).map(|r| r[0]).collect();
        let params: Vec<u32> = s.rows("parameters", ["type"]).map(|r| r[0]).collect();
        let defs: Vec<[u32; 5]> = s.rows("typeDefinitions", ["bits", "fields", "fieldCount", "container", "parent"]).collect();
        // (where, type, which field) of the ones in an object or the static ones
        let layout = |i: usize, fixed: bool| -> Vec<(u32, String, u32)> {
            let Some(o) = word(t.offsets, i as u64) else { return vec![] };
            (0..defs[i][2]).filter_map(|k| {
                let f = defs[i][1].checked_add(k)?;
                let of = *fields.get(f as usize)?;
                let bits = self.bits(of);
                // 0x40 = const, those are nowhere
                (bits & 0x40 == 0 && (bits & 0x10 != 0) == fixed).then(|| (u32at(self.b, (o + k as u64 * 4) as usize), self.letter_fine(of), f))
            }).filter(|x| x.0 < 1 << 20).collect()
        };
        for (i, d) in defs.iter().enumerate() {
            // Thing<T>: how that looks inside depends on the T
            if d[3] != NONE {
                continue;
            }
            let value = d[0] & 1 != 0;
            let size = word(t.sizes, i as u64).map_or(0, |p| u32at(self.b, p as usize));
            let mut own = layout(i, false);
            if value {
                // these numbers count from the start of a boxed one
                let Some(size) = size.checked_sub(16).filter(|z| (1..=1 << 16).contains(z)) else { continue };
                let _ = writeln!(out, "T\t{i}\t{size}");
                own.iter_mut().for_each(|f| f.0 = f.0.wrapping_sub(16));
            } else {
                if !(16..=1 << 20).contains(&size) {
                    continue;
                }
                let _ = writeln!(out, "T\t{i}\t{size}\nH\t{i}");
                // what it got from its parents
                let mut up = d[4];
                for _ in 0..32 {
                    // Thing<int>: from there on it's something that gets worked out
                    if let Some((all, _)) = self.type_place(up).filter(|p| u32at(self.b, *p as usize + 8) >> 16 & 0xff == 0x15).and_then(|p| self.filled_in(p)) {
                        own.extend(all);
                        break;
                    }
                    let Some(p) = self.class_of(up).filter(|p| defs.get(*p as usize).is_some_and(|d| d[3] == NONE)) else { break };
                    own.extend(layout(p as usize, false));
                    up = defs[p as usize][4];
                }
            }
            for (at, of, f) in own {
                let _ = writeln!(out, "F\t{i}\t{at}\t{of}\t{f}");
            }
            for (at, of, f) in layout(i, true) {
                let _ = writeln!(out, "G\t{i}\t{at}\t{of}\t{f}");
            }
        }
        // il2cpp's own thing about a class: where it says where the statics are, and if it's set up. it grew twice in v24
        let (statics, started) = self.class_places();
        let _ = writeln!(out, "K\t{statics}\t{started}");
        for (at, what) in self.slots() {
            let _ = writeln!(out, "L\t{at}\t{what}");
        }
        // 2 = what the game's people wrote themselves, unity always calls that one the same. it goes first, for when there's not enough time
        let mut want = vec![0u8; defs.len()];
        for [name, first, n] in s.rows("images", ["name", "types", "typeCount"]) {
            let name = s.string(name);
            if wanted(&name) {
                let how = 1 + (name == "Assembly-CSharp.dll") as u8;
                want.iter_mut().skip(first as usize).take(n as usize).for_each(|w| *w = how);
            }
        }
        // nobody wrote what's in those
        for (i, w) in want.iter_mut().enumerate().filter(|w| *w.1 > 0) {
            if self.delegate_call(i as u32).is_some() {
                *w = 0;
            }
        }
        let mut same: HashMap<u64, u32> = HashMap::new();
        self.methods.iter().flatten().for_each(|m| *same.entry(*m).or_default() += 1);
        for (m, ([owner, back, p0, pn, flags], at)) in s.rows("methods", ["owner", "return", "params", "paramCount", "flags"]).zip(&self.methods).enumerate() {
            let Some(at) = at else { continue };
            let mine = want.get(owner as usize).copied().unwrap_or(0);
            if same[at] > 1 {
                // the linker made one out of a few that do the same. can't tell which one a call means
                let _ = writeln!(out, "M\t{at}\tsame_{at:x}\t0\t?");
                continue;
            }
            let _ = write!(out, "M\t{at}\tm_{m}\t{}\t{}", mine, self.letter_fine(back));
            if flags & 0x10 == 0 {
                let value = defs.get(owner as usize).is_some_and(|d| d[0] & 1 != 0);
                // structs: 27 has some that get it with the header and some without
                let _ = write!(out, "\t{}\tthis", if !value { format!("c{owner}") } else if s.number() > 27 { format!("ps{owner}") } else { "o".into() });
            }
            for k in 0..pn {
                let Some(p) = p0.checked_add(k).filter(|p| (*p as usize) < params.len()) else { break };
                let _ = write!(out, "\t{}\tp_{p}", self.letter_fine(params[p as usize]));
            }
            // every one of them gets this behind the rest
            out.push_str("\to\tmethod\n");
        }
        // the ones with their <T>s filled in that the code calls. ghidra has to know what they take, or it loses half of it
        let mut filled: std::collections::BTreeMap<u64, (u32, Option<Vec<String>>)> = Default::default();
        for n in self.filled().into_iter().filter(|f| f.1 == 6).map(|f| f.2) {
            let Some((m, at)) = csharp::Names::generic(self, n).filter(|g| !same.contains_key(&g.1)) else { continue };
            // every class looks the same from here
            let plain = |l: &String| if l.starts_with(['g', 'c', 'o', 't', 'a']) { "o".into() } else { l.clone() };
            let mut all = vec![m.back.clone()];
            if !m.fixed {
                all.push("o".into());
            }
            all.extend(m.kinds);
            // it gives back a struct we don't know: that changes where everything else is
            let fine = !all.iter().any(|l| l.contains('?')) && all.len() == m.takes + 1 + !m.fixed as usize;
            match filled.entry(at) {
                std::collections::btree_map::Entry::Vacant(e) => { e.insert((n, fine.then_some(all))); }
                std::collections::btree_map::Entry::Occupied(mut e) => {
                    let (first, old) = e.get_mut();
                    *first = n.min(*first);
                    if let (Some(o), true) = (&mut *old, fine) {
                        if o.len() == all.len() && o.iter().zip(&all).all(|(a, b)| a == b || plain(a) == plain(b)) {
                            o.iter_mut().zip(&all).filter(|(a, b)| a != b).for_each(|(a, _)| *a = "o".into());
                            continue;
                        }
                    }
                    *old = None;
                }
            }
        }
        // new Action<int>(Method): nobody says which one that is, but everything with that code is the same constructor
        let mut makers: std::collections::BTreeMap<u64, Option<u32>> = Default::default();
        for (n, at) in self.generics.iter().flat_map(|g| &g.code).filter(|g| !same.contains_key(g.1) && !filled.contains_key(g.1)) {
            let m = self.spec(*n).map(|s| s[0]);
            makers.entry(*at).and_modify(|old| *old = old.filter(|o| Some(*o) == m)).or_insert(m);
        }
        for (at, m) in makers.into_iter().filter_map(|(at, m)| Some((at, m?))) {
            let Some(what) = csharp::Names::method(self, m).filter(|w| w.name == ".ctor" && csharp::Names::is_delegate(self, &w.owner.to_string())) else { continue };
            let _ = write!(out, "M\t{at}\tmaker_{m}\t0\t{}\to\ta0", what.back);
            what.kinds.iter().enumerate().for_each(|(i, l)| { let _ = write!(out, "\t{l}\ta{}", i + 1); });
            out.push_str("\to\tmethod\n");
        }
        for (at, (n, all)) in filled {
            let Some(all) = all else {
                let _ = writeln!(out, "M\t{at}\tgeneric_{n}\t0\t?");
                continue;
            };
            let all: Vec<String> = all.into_iter().collect();
            let _ = write!(out, "M\t{at}\tgeneric_{n}\t0\t{}", all[0]);
            all[1..].iter().enumerate().for_each(|(i, l)| { let _ = write!(out, "\t{l}\ta{i}"); });
            out.push_str("\to\tmethod\n");
        }
        // how a List<int> looks inside, for every one somebody said so far, and what those have in them
        let mut seen: HashSet<u64> = HashSet::new();
        let mut next: Vec<u64> = vec![];
        let mut look = |l: &str, next: &mut Vec<u64>| if let Some(at) = l.trim_start_matches(['a', 'p']).strip_prefix('g').and_then(|n| n.parse().ok()) {
            if seen.insert(at) {
                next.push(at);
            }
        };
        out.split(['\t', '\n']).for_each(|l| look(l, &mut next));
        let mut n = 0;
        while let Some(at) = next.get(n).copied().filter(|_| n < 1 << 16) {
            n += 1;
            let Some((all, size)) = self.filled_in(at) else { continue };
            let _ = writeln!(out, "I\t{at}\t{size}");
            for (o, l, f) in all {
                look(&l, &mut next);
                let _ = writeln!(out, "E\t{at}\t{o}\t{l}\t{f}");
            }
        }
        let (stops, stubs) = self.ends();
        // `return other(x);` is only a jump, looks like the other one is a part of this one
        let mut starts: Vec<u64> = self.e.funcs.iter().map(|f| f.0).chain(self.methods.iter().flatten().copied()).chain(stubs.iter().map(|s| s.0)).chain(stops.iter().copied()).collect();
        starts.sort_unstable();
        starts.dedup();
        for at in s.rows("methods", ["owner"]).zip(&self.methods).filter(|(r, _)| want.get(r[0] as usize).is_some_and(|w| *w > 0)).filter_map(|(_, at)| *at) {
            let end = starts.get(starts.partition_point(|s| *s <= at)).copied().unwrap_or(0).min(self.b.len() as u64);
            for a in (at..end).step_by(4) {
                if matches!(step(u32at(self.b, a as usize), a), Step::Jump(t) if t != at && starts.binary_search(&t).is_ok()) {
                    let _ = writeln!(out, "B\t{a}");
                }
            }
        }
        let jumps: HashMap<u64, u64> = stubs.iter().copied().collect();
        let (null, range) = self.checks(&stops, &jumps);
        let mut own: Vec<_> = self.helpers(started as u64, &jumps).into_iter().filter(|h| stops.binary_search(&h.0).is_err()).collect();
        let start: Vec<u64> = own.iter().filter(|o| o.1 == "start").map(|o| o.0).collect();
        for o in self.little_ones(&start, null, started as u64, &jumps) {
            own.retain(|h| h.0 != o.0);
            own.push(o);
        }
        for (at, what) in own {
            let _ = writeln!(out, "W\t{at}\t{what}");
        }
        for at in stops {
            let what = if null == Some(at) { "\tnull" } else if range == Some(at) { "\trange" } else { "" };
            let _ = writeln!(out, "N\t{at}{what}");
        }
        for (at, to) in stubs {
            let _ = writeln!(out, "J\t{at}\t{to}");
        }
        out
    }

    /// which one of those is for `x is null`, and which for `list[i]` when the list is shorter. c# checks both all the time,
    /// so nearly everybody who calls it gets there right after an "is it 0" or "is it more than that"
    fn checks(&self, stops: &[u64], stubs: &HashMap<u64, u64>) -> (Option<u64>, Option<u64>) {
        let word = |a: u64| self.b.get(a as usize..a as usize + 4).map_or(0, |b| u32at(b, 0));
        // 1 = it's 0, 2 = it's too much. the other way around it jumps over the call
        let (mut there, mut calls): (HashMap<u64, u8>, Vec<(u64, u64)>) = Default::default();
        for x in &self.e.exec {
            for at in (x.0.next_multiple_of(4)..x.1.min(self.b.len() as u64)).step_by(4) {
                let w = word(at);
                match step(w, at) {
                    Step::Maybe(to) => {
                        let (goes, stays) = match w >> 24 {
                            0xb4 => (1, 0),
                            0xb5 => (0, 1),
                            // list[0] when there's nothing in it
                            0x34 => (2, 0),
                            0x35 => (0, 2),
                            // hs, ls, lo, hi, and it already knows it can't be more: eq, ne
                            0x54 => match w & 31 {
                                2 | 9 => (2, 0),
                                3 | 8 => (0, 2),
                                0 | 1 => (2, 2),
                                _ => continue,
                            },
                            _ => continue,
                        };
                        *there.entry(to).or_default() |= goes;
                        *there.entry(at + 4).or_default() |= stays;
                    }
                    Step::Call(to) | Step::Jump(to) => {
                        let to = stubs.get(&to).copied().unwrap_or(to);
                        if stops.binary_search(&to).is_ok() {
                            calls.push((at, to));
                        }
                    }
                    _ => {}
                }
            }
        }
        let mut votes: HashMap<u64, [u32; 3]> = HashMap::new();
        for (at, to) in calls {
            // a func that only needs the stack for the error saves it right before: stp x29, x30 or str x30, then mov x29, sp
            let mut from = at;
            for _ in 0..2 {
                if !there.contains_key(&from) && matches!(word(from.wrapping_sub(4)), 0xa9bf_7bfd | 0xf81f_0ffe | 0x9100_03fd) {
                    from -= 4;
                }
            }
            let (v, how) = (votes.entry(to).or_default(), there.get(&from).copied().unwrap_or(0));
            v[0] += 1;
            v[1] += (how & 1 != 0) as u32;
            v[2] += (how & 2 != 0) as u32;
        }
        let best = |k: usize| {
            let (at, v) = votes.iter().max_by_key(|(at, v)| (v[k], std::cmp::Reverse(**at)))?;
            (v[k] >= 4 && v[k] * 10 >= v[0] * 8).then_some(*at)
        };
        (best(1), best(2))
    }

    /// (funcs that never come back, like the one that throws, and little ones that only jump to another one: from, to)
    fn ends(&self) -> (Vec<u64>, Vec<(u64, u64)>) {
        let code = |a: u64| a % 4 == 0 && self.e.exec.iter().any(|x| (x.0..x.1).contains(&a));
        let word = |a: u64| u32at(self.b, a as usize);
        let mut called: Vec<u64> = self.e.exec.iter().flat_map(|x| (x.0.next_multiple_of(4)..x.1).step_by(4)).filter_map(|a| match step(word(a), a) {
            Step::Call(t) | Step::Jump(t) => Some(t),
            _ => None,
        }).filter(|t| code(*t)).collect();
        called.sort_unstable();
        called.dedup();
        let (mut stops, mut stubs) = (HashSet::new(), vec![]);
        for &t in &called {
            let at = t + 4 * (word(t) == 0xd503_245f) as u64;
            let (page, load, jump) = (word(at), word(at + 4), word(at + 12));
            // adrp x16; ldr x17, [x16, ..]; add; br x17. the linker makes one of these for everything that could be in another lib
            if page & 0x9f00_001f != 0x9000_0010 || load & 0xffc0_03ff != 0xf940_0211 || jump != 0xd61f_0220 {
                continue;
            }
            let far = ((page >> 5 & 0x7_ffff) << 2 | page >> 29 & 3) as i32;
            let slot = (at & !0xfff).wrapping_add_signed(((far << 11 >> 11) as i64) << 12) + (load >> 10 & 0xfff) as u64 * 8;
            if slot + 8 > self.b.len() as u64 {
                continue;
            }
            let to = u64at(self.b, slot as usize);
            match to.checked_sub(LOAD_BASE).filter(|p| code(*p)) {
                Some(p) => stubs.push((t, p)),
                None => {
                    let what = to.checked_sub(crate::elf::IMPORT_BASE).and_then(|i| self.e.imports.get(i as usize / 16));
                    if what.is_some_and(|n| matches!(&n[..], "__cxa_throw" | "__cxa_rethrow" | "__cxa_bad_cast" | "__stack_chk_fail" | "abort" | "exit" | "_exit" | "_Unwind_Resume" | "_ZSt9terminatev" | "__cxa_pure_virtual" | "longjmp" | "siglongjmp" | "__assert2")) {
                        stops.insert(t);
                    }
                }
            }
        }
        let jumps: HashMap<u64, u64> = stubs.iter().copied().collect();
        called.extend(jumps.values());
        called.sort_unstable();
        called.dedup();
        // it doesn't when no way through it gets to a return. one of those can be why the next one doesn't
        // a real throw goes through a lot of them. every round finds at least one, so this ends
        loop {
            let new: Vec<u64> = called.iter().copied().filter(|t| !stops.contains(t)).filter(|t| {
                let (mut todo, mut seen) = (vec![*t], HashSet::new());
                while let Some(mut a) = todo.pop() {
                    while seen.insert(a) {
                        if !code(a) || seen.len() > 2000 || stops.contains(&a) && a == *t {
                            return false;
                        }
                        if let Some(to) = jumps.get(&a) {
                            a = *to;
                            continue;
                        }
                        match step(word(a), a) {
                            Step::End => break,
                            Step::Back => return false,
                            Step::Call(t) if stops.contains(&t) => break,
                            Step::Jump(t) if stops.contains(&t) => break,
                            Step::Jump(t) => a = t,
                            Step::Maybe(t) => {
                                todo.push(t);
                                a += 4;
                            }
                            _ => a += 4,
                        }
                    }
                }
                true
            }).collect();
            if new.is_empty() {
                break;
            }
            stops.extend(new);
        }
        let mut stops: Vec<u64> = stops.into_iter().collect();
        stops.sort_unstable();
        (stops, stubs)
    }

    /// il2cpp's own funcs that the code calls all the time. they don't have names, but how they get used gives them away:
    /// start = gets a class right after asking if it's set up, ready = gets the place of a string or class, barrier = gets a place and what
    /// was just written there (that's for cleaning up memory), make = what comes out of it goes right into a constructor
    fn helpers(&self, started: u64, stubs: &HashMap<u64, u64>) -> Vec<(u64, &'static str)> {
        /// what's in a register, as far as anybody can tell
        #[derive(Clone, Copy, PartialEq)]
        enum R {
            Where(u64),
            /// this much more than what was in a register at some point
            More(u32, u64, u64),
            /// what's in there
            In(u64),
            /// what a list is of, that's at 0x40 in its class
            Item(u64),
        }
        const NAMES: [&str; 7] = ["start", "ready", "barrier", "make", "is", "swap", "box"];
        let slots: HashSet<u64> = self.slots().into_iter().map(|s| s.0).collect();
        let classes: HashSet<u64> = self.slots().into_iter().filter(|s| s.1.starts_with("cls_") || s.1.starts_with("typ_")).map(|s| s.0).collect();
        let named: HashSet<u64> = self.methods.iter().flatten().copied().collect();
        let makers: HashSet<u64> = self.s.rows("methods", ["name"]).zip(&self.methods).filter(|(r, _)| self.s.string(r[0]) == ".ctor").filter_map(|(_, at)| *at).collect();
        let word = |a: u64| self.b.get(a as usize..a as usize + 4).map_or(0, |b| u32at(b, 0));
        let mut votes: HashMap<u64, [u32; 9]> = HashMap::new();
        for x in &self.e.exec {
            let mut r: [Option<R>; 32] = [None; 32];
            // where it wrote something last, what, and when
            let mut wrote: Option<(R, Option<R>, u32, u64)> = None;
            // who got called last, and what it gave back
            let mut called: Option<(u64, R)> = None;
            // the class it got, and the third thing
            let mut got: (bool, Option<R>) = (false, None);
            for at in (x.0.next_multiple_of(4)..x.1.min(self.b.len() as u64)).step_by(4) {
                if named.contains(&at) {
                    (r, wrote, called) = ([None; 32], None, None);
                }
                let w = word(at);
                let (to, from, n) = ((w & 31) as usize, (w >> 5 & 31) as usize, (w >> 10 & 0xfff) as u64);
                let now = |r: &[Option<R>; 32], i: usize| r[i].unwrap_or(R::More(i as u32, at, 0));
                let plus = |r: R, n: u64| match r {
                    R::Where(a) => R::Where(a.wrapping_add(n)),
                    R::In(_) | R::Item(_) => R::More(33, at, n),
                    R::More(i, t, m) => R::More(i, t, m.wrapping_add(n)),
                };
                if w & 0x9f00_0000 == 0x9000_0000 {
                    let far = ((w >> 5 & 0x7_ffff) << 2 | w >> 29 & 3) as i32;
                    r[to] = Some(R::Where((at & !0xfff).wrapping_add_signed(((far << 11 >> 11) as i64) << 12)));
                } else if matches!(w & 0xffc0_0000, 0x9100_0000 | 0xd100_0000) {
                    let v = now(&r, from);
                    r[from] = Some(v);
                    r[to] = Some(plus(v, if w >> 24 == 0xd1 { n.wrapping_neg() } else { n }));
                } else if w & 0xffc0_0000 == 0xf940_0000 {
                    // the place of a slot is in another list most of the time
                    r[to] = match r[from] {
                        Some(R::Where(a)) if slots.contains(&a.wrapping_add(n * 8)) => Some(R::In(a.wrapping_add(n * 8))),
                        Some(R::Where(a)) => follow(self.b, a.wrapping_add(n * 8)).map(R::Where),
                        _ if n * 8 == 0x40 => Some(R::Item(at)),
                        _ => None,
                    };
                } else if w & 0xffe0_ffe0 == 0xaa00_03e0 {
                    let m = (w >> 16 & 31) as usize;
                    let v = now(&r, m);
                    r[m] = Some(v);
                    r[to] = Some(v);
                } else if w & 0xffc0_0000 == 0xf900_0000 || w & 0xffe0_0c00 == 0xf800_0c00 {
                    // str x, [y, 8]  and  str x, [y, 8]! which moves y too
                    let moves = w >> 24 == 0xf8;
                    let v = now(&r, from);
                    let place = plus(v, if moves { ((w << 11) as i32 >> 23) as i64 as u64 } else { n * 8 });
                    r[from] = Some(if moves { place } else { v });
                    let what = now(&r, to);
                    r[to] = Some(what);
                    wrote = Some((place, Some(what), to as u32, at));
                } else if w & 0xffe0_fc1f == 0xeb00_001f {
                    // is what came back the same as what it got third
                    let (a, b) = (r[from], r[(w >> 16 & 31) as usize]);
                    if let Some((h, c)) = called.filter(|c| got.1.is_some() && (a == Some(c.1) && b == got.1 || b == Some(c.1) && a == got.1)) {
                        let _ = c;
                        votes.entry(h).or_default()[5] += 1;
                        got.1 = None;
                    }
                } else if w >> 25 == 0x5a {
                    // cbz, cbnz with all 8 bytes
                    if let Some((h, _)) = called.filter(|c| got.0 && r[to] == Some(c.1)) {
                        votes.entry(h).or_default()[4] += 1;
                        got.0 = false;
                    }
                } else if let Step::Call(t) = step(w, at) {
                    let t = stubs.get(&t).copied().unwrap_or(t);
                    if let Some((h, _)) = called.filter(|c| makers.contains(&t) && r[0] == Some(c.1)) {
                        votes.entry(h).or_default()[3] += 1;
                    }
                    let v = votes.entry(t).or_default();
                    v[7] += 1;
                    let class = |r: Option<R>| matches!(r, Some(R::In(a)) if classes.contains(&a));
                    got = (class(r[1]) || matches!(r[1], Some(R::Item(_))), r[2]);
                    // a class, and something on the stack
                    let stack = matches!(r[1], Some(R::More(29 | 31, ..)));
                    v[6] += (class(r[0]) && stack) as u32;
                    v[8] += stack as u32;
                    v[1] += matches!(r[0], Some(R::Where(a)) if slots.contains(&a)) as u32;
                    // ldr w, [class, started]; cbnz w, over it; bl
                    let asked = (1..=2).any(|k| word(at.wrapping_sub(k * 4)) >> 24 == 0x35) && (2..=6).any(|k| {
                        let w = word(at.wrapping_sub(k * 4));
                        w & 0xffc0_0000 == 0xb940_0000 && ((w >> 10 & 0xfff) as u64 * 4) & !4 == started & !4
                    });
                    v[0] += asked as u32;
                    v[2] += wrote.is_some_and(|(place, what, reg, when)| at - when <= 24 && r[0] == Some(place) && (r[1] == what && what.is_some() || reg == 1 && r[1].is_none())) as u32;
                    // whoever got called can change all of these
                    r[..19].fill(None);
                    wrote = None;
                    r[0] = Some(R::More(32, at, 0));
                    called = r[0].map(|r| (t, r));
                } else if !matches!(step(w, at), Step::Jump(_) | Step::Maybe(_)) {
                    r[to] = None;
                }
            }
        }
        // nearly always used like that, and not only a few times
        votes.into_iter().filter(|v| !named.contains(&v.0)).filter_map(|(t, v)| {
            let k = (0..7).max_by_key(|k| v[*k])?;
            // that one has to really swap something
            if k == 5 && !self.swaps(t) {
                return None;
            }
            // the class isn't always easy to see, but what goes in is on the stack every time
            if k == 6 && v[8] * 10 < v[7] * 8 {
                return None;
            }
            (v[k] >= 4 && v[k] as u64 * 100 >= v[7] as u64 * [90, 50, 50, 20, 40, 50, 10][k]).then_some((t, NAMES[k]))
        }).collect::<std::collections::BTreeMap<_, _>>().into_iter().collect()
    }

    /// is there a "put this in if nobody else did" in there, or in something it calls
    fn swaps(&self, at: u64) -> bool {
        let word = |a: u64| self.b.get(a as usize..a as usize + 4).map_or(0, |b| u32at(b, 0));
        let one = |at: u64| (0..24).map(|k| word(at + k * 4)).take_while(|w| *w != 0xd65f_03c0).any(|w| w & 0xffff_fc00 == 0xc85f_fc00 || w & 0xffa0_7c00 == 0xc8a0_7c00);
        one(at) || (0..24).map(|k| (at + k * 4, word(at + k * 4))).take_while(|w| w.1 != 0xd65f_03c0).any(|(a, w)| matches!(step(w, a), Step::Call(t) if one(t)))
    }

    /// some lines are a func of their own when a lot of code has them: `if (!Thing.started) start(Thing)`, and `if (x == null) throw`
    fn little_ones(&self, start: &[u64], null: Option<u64>, started: u64, stubs: &HashMap<u64, u64>) -> Vec<(u64, &'static str)> {
        let word = |a: u64| self.b.get(a as usize..a as usize + 4).map_or(0, |b| u32at(b, 0));
        let to = |t: u64| stubs.get(&t).copied().unwrap_or(t);
        let mut all = vec![];
        let named: HashSet<u64> = self.methods.iter().flatten().copied().collect();
        let mut opens = HashSet::new();
        for x in &self.e.exec {
            for at in (x.0.next_multiple_of(4)..x.1.min(self.b.len() as u64).saturating_sub(16)).step_by(4) {
                let (a, b, c) = (word(at), word(at + 4), word(at + 8));
                // what's in a box is right behind its first 16 bytes. add x0, x0, 16; ret
                // the one that gets called can be a hop to the real one
                if let Step::Call(t) = step(a, at) {
                    let mut way = vec![t];
                    while let (Some(&at), 0..=5) = (way.last(), way.len()) {
                        match (stubs.get(&at).copied(), step(word(at), at)) {
                            (Some(n), _) | (_, Step::Jump(n)) => way.push(n),
                            _ => break,
                        }
                    }
                    let real = way[way.len() - 1];
                    if word(real) == 0x9100_4000 && word(real.wrapping_add(4)) == 0xd65f_03c0 {
                        all.extend(way.into_iter().filter(|t| !named.contains(t) && opens.insert(*t)).map(|t| (t, "open")));
                    }
                }
                // ldr w8, [x0, started]; cbz w8, over the ret; ret; b start
                if a & 0xffff_ffe0 & !(1 << 10) == 0xb940_0000 | ((started as u32 & !4) / 4) << 10 && b & 0xffff_ffe0 == 0x3400_0040 && a & 31 == b & 31 && c == 0xd65f_03c0 && matches!(step(word(at + 12), at + 12), Step::Jump(t) if start.contains(&to(t))) {
                    all.push((at, "start"));
                }
                // cbz x0, over the ret; ret; save where it came from; bl throw
                if a == 0xb400_0040 && b == 0xd65f_03c0 && (2..=4).any(|k| matches!(step(word(at + k * 4), at + k * 4), Step::Call(t) | Step::Jump(t) if null == Some(to(t)))) {
                    all.push((at, "check"));
                }
            }
        }
        all
    }

    /// what the script should call them
    fn slots(&self) -> Vec<(u64, String)> {
        let (strings, methods) = (self.s.literal_count(), self.methods.len());
        // `typeof(Coin)` and the numbers of a `new int[] { 1, 2 }` are both a pointer in a struct
        let handle = |name: &str| {
            let mut all = self.s.rows("typeDefinitions", ["name", "namespace"]).enumerate().filter(|(_, r)| self.s.string(r[0]) == name && self.s.string(r[1]) == "System");
            all.next().filter(|_| all.next().is_none()).map(|x| x.0)
        };
        let refs = self.s.rows("fieldRefs", ["field"]).count();
        let (of_type, of_field) = (handle("RuntimeTypeHandle"), handle("RuntimeFieldHandle"));
        self.filled().into_iter().filter_map(|(at, kind, n)| {
            let what = match kind {
                2 => format!("hnd_{n}\ts{}", self.type_place(n).and(of_type)?),
                4 if (n as usize) < refs => format!("fld_{n}\ts{}", of_field?),
                1 => match self.class_of(n).or_else(|| self.basic(n)) {
                    Some(c) => format!("cls_{c}"),
                    None => match self.list_of(n) {
                        Some(l) => format!("arr_{l}"),
                        // List<int> and so on
                        None => self.type_place(n).filter(|at| u32at(self.b, *at as usize + 8) >> 16 & 0xff == 0x15).map(|_| format!("typ_{n}"))?,
                    },
                },
                6 if self.generics.as_ref().is_some_and(|g| g.code.contains_key(&n)) => format!("gen_{n}"),
                3 if (n as usize) < methods => format!("mth_{n}"),
                5 if (n as usize) < strings => format!("str_{n}"),
                _ => return None,
            };
            Some((at, what))
        }).chain(self.basics().iter().map(|(at, c)| (*at, format!("cls_{c}")))).collect()
    }

    /// int, string and so on have a kind of their own. which class that is, when only one says so
    fn basic(&self, n: u32) -> Option<u32> {
        let own = self.own.get_or_init(|| {
            let mut own: HashMap<u32, Option<u32>> = HashMap::new();
            for (i, [t]) in self.s.rows("typeDefinitions", ["byval"]).enumerate() {
                own.entry(self.bits(t) >> 16 & 0xff).and_modify(|c| *c = None).or_insert(Some(i as u32));
            }
            own
        });
        let kind = u32at(self.b, self.type_place(n)? as usize + 8) >> 16 & 0xff;
        if matches!(kind, 2..=0xe | 0x18 | 0x19 | 0x1c) { *own.get(&kind)? } else { None }
    }

    /// il2cpp keeps the classes it needs all the time (int, bool, string..) in globals of its own. it looks every one of them up by name
    /// when the game starts: `int_class = from_name(mscorlib, "System", "Int32")`
    fn basics(&self) -> &[(u64, u32)] {
        self.basics.get_or_init(|| self.find_basics())
    }
    fn find_basics(&self) -> Vec<(u64, u32)> {
        // every class in System, None = there are two
        let mut classes: HashMap<String, Option<u32>> = HashMap::new();
        for (i, [name, space]) in self.s.rows("typeDefinitions", ["name", "namespace"]).enumerate() {
            if !self.outer.contains_key(&(i as u32)) && self.s.string(space) == "System" {
                classes.entry(self.s.string(name)).and_modify(|c| *c = None).or_insert(Some(i as u32));
            }
        }
        let text = |at: u64| ((at as usize) < self.b.len()).then(|| cstr(self.b, at as usize));
        let mut found: Vec<(u64, u32)> = vec![];
        for x in &self.e.exec {
            let mut r: [Option<u64>; 32] = [None; 32];
            let mut new: Option<(u32, u64)> = None;
            for at in (x.0.next_multiple_of(4)..x.1.min(self.b.len() as u64).saturating_sub(4)).step_by(4) {
                let w = u32at(self.b, at as usize);
                let (to, from, n) = ((w & 31) as usize, (w >> 5 & 31) as usize, (w >> 10 & 0xfff) as u64);
                if w & 0x9f00_0000 == 0x9000_0000 {
                    let far = ((w >> 5 & 0x7_ffff) << 2 | w >> 29 & 3) as i32;
                    r[to] = Some((at & !0xfff).wrapping_add_signed(((far << 11 >> 11) as i64) << 12));
                } else if w & 0x9f00_0000 == 0x1000_0000 {
                    let far = ((w >> 5 & 0x7_ffff) << 2 | w >> 29 & 3) as i32;
                    r[to] = Some(at.wrapping_add_signed((far << 11 >> 11) as i64));
                } else if w & 0xffc0_0000 == 0x9100_0000 {
                    r[to] = r[from].map(|a| a.wrapping_add(n));
                } else if w & 0xffe0_ffe0 == 0xaa00_03e0 {
                    r[to] = r[(w >> 16 & 31) as usize];
                } else if w & 0xffc0_0000 == 0xf940_0000 {
                    // where the globals are can be in another list
                    r[to] = r[from].and_then(|a| follow(self.b, a.wrapping_add(n * 8)));
                } else if w & 0xffc0_0000 == 0xf900_0000 {
                    if let (0, Some((class, when)), Some(place)) = (to, new, r[from]) {
                        if at - when <= 24 {
                            found.push((place.wrapping_add(n * 8), class));
                        }
                        new = None;
                    }
                } else if let Step::Call(_) = step(w, at) {
                    let class = (r[1].and_then(text).as_deref() == Some("System")).then(|| r[2].and_then(text)).flatten().and_then(|n| *classes.get(&n)?);
                    new = class.map(|c| (c, at));
                    r[..19].fill(None);
                } else if w == 0xd65f_03c0 {
                    (r, new) = ([None; 32], None);
                } else if !matches!(step(w, at), Step::Jump(_) | Step::Maybe(_)) {
                    if to == 0 {
                        new = None;
                    }
                    r[to] = None;
                }
            }
        }
        // a lot of them right next to each other, and every place only once
        found.sort_unstable();
        found.dedup();
        let part = found.chunk_by(|a, b| b.0 - a.0 < 0x100).max_by_key(|p| p.len()).unwrap_or(&[]);
        let near = part.len() >= 5 && part.windows(2).all(|w| w[0].0 != w[1].0) && part.iter().all(|p| p.0 % 8 == 0);
        if near { part.to_vec() } else { vec![] }
    }

    /// every global that gets something from the metadata: where, what kind, its number.
    /// 1 = a class, 2 = a type, 3 = a method, 4 = a field, 5 = a string, 6 = a method with its <T>s filled in
    fn filled(&self) -> Vec<(u64, u32, u32)> {
        let gone = match self.s.number() {
            ..27 => return self.old_globals().unwrap_or_default(),
            // one of the 106 ones threw kind 2 out, so everything after it is one lower. the file doesn't say which 106 it is
            106 => return vec![],
            v => (v > 106) as u64,
        };
        // the game writes the real thing over it later, so it can't be anywhere else
        // writable while loading doesn't mean writable afterwards. even the dynamic tag
        // DT_ANDROID_RELA looks exactly like a reference to method 8, including without relro
        let mut linker = self.e.linker.clone();
        linker.sort_unstable();
        let mut linker = linker.as_slice();
        let mut parts = self.e.write.clone();
        parts.sort_unstable();
        // a broken lib can say the same part a thousand times
        let mut done = 0;
        parts.into_iter().flat_map(|(from, to)| {
            let from = from.max(done);
            done = done.max(to);
            (from.next_multiple_of(8)..to.min(self.b.len() as u64).saturating_sub(7)).step_by(8)
        }).filter_map(|at| {
            while linker.first().is_some_and(|&(_, end)| end <= at) {
                linker = &linker[1..];
            }
            if linker.first().is_some_and(|&(start, _)| start < at + 8) {
                return None;
            }
            let v = u64at(self.b, at as usize);
            let kind = (v >> 29) + if v >> 29 > 1 { gone } else { 0 };
            (v & 1 == 1 && (1..=6).contains(&kind)).then_some((at, kind as u32, (v as u32 & 0x1fff_ffff) >> 1))
        }).collect()
    }

    /// til v26 the lib has a list with all of them, and the metadata says "number 5 in there is string 3"
    fn old_globals(&self) -> Option<Vec<(u64, u32, u32)>> {
        let (list, n) = self.types.as_ref()?.globals?;
        let mut gets: HashMap<u32, u32> = HashMap::new();
        for [slot, what] in self.s.rows("metadataUsagePairs", ["slot", "source"]) {
            // a lot of methods want the same one, but it's always the same thing
            if slot as u64 >= n || !matches!(what >> 29, 1..=6) || gets.insert(slot, what).is_some_and(|old| old != what) {
                return None;
            }
        }
        let mut seen = HashSet::new();
        let mut out = vec![];
        for (slot, what) in gets {
            let at = follow(self.b, list.checked_add(slot as u64 * 8)?).filter(|at| at % 8 == 0 && seen.insert(*at))?;
            out.push((at, what >> 29, what & 0x1fff_ffff));
        }
        out.sort_unstable();
        Some(out)
    }

    /// type number -> class number, when it's just a class
    fn class_of(&self, i: u32) -> Option<u32> {
        let t = self.types.as_ref()?;
        let at = follow(self.b, t.at.checked_add(i as u64 * 8)?).filter(|_| (i as u64) < t.count)?;
        matches!(u32at(self.b, at as usize + 8) >> 16 & 0xff, 0x11 | 0x12).then(|| u64at(self.b, at as usize) as u32)
    }

    /// type number -> what `new` has to say for it, when it's a list. `o` can be a few different things, so only when it's really an object
    fn list_of(&self, i: u32) -> Option<String> {
        let t = self.types.as_ref()?;
        let l = self.letter(i);
        let of = l.trim_start_matches('a');
        let mut at = follow(self.b, t.at + i as u64 * 8)?;
        for _ in 0..l.len() - of.len() {
            at = follow(self.b, at)?;
        }
        let real = of != "o" || u32at(self.b, at as usize + 8) >> 16 & 0xff == 0x1c;
        (l.starts_with('a') && !l.contains(['?', 'p']) && real).then_some(l)
    }

    /// System.Object
    fn object(&self) -> Option<u32> {
        *self.object.get_or_init(|| {
            let n = self.s.rows("typeDefinitions", ["byval"]).position(|r| self.bits(r[0]) >> 16 & 0xff == 0x1c)?;
            u32::try_from(n).ok()
        })
    }

    /// the search for an interface ends with `class + number * 16 + where the slots start`, everywhere in the lib. so it's the number most of them add
    fn count_slots(&self) -> Option<u64> {
        let mut votes: HashMap<u64, u32> = HashMap::new();
        for x in &self.e.exec {
            for at in (x.0.next_multiple_of(4)..x.1.min(self.b.len() as u64).saturating_sub(16)).step_by(4) {
                let w = u32at(self.b, at as usize);
                // add x, y, w or x, 4 times shifted
                let shifted = w & 0xffe0_fc00 == 0x8b00_1000 || matches!(w & 0xffe0_fc00, 0x8b20_5000 | 0x8b20_d000);
                if !shifted {
                    continue;
                }
                let to = w & 31;
                for k in 1..=3 {
                    let w = u32at(self.b, (at + k * 4) as usize);
                    if w >> 5 & 31 != to {
                        continue;
                    }
                    if w & 0xffc0_0000 == 0x9100_0000 {
                        *votes.entry((w >> 10 & 0xfff) as u64).or_default() += 1;
                    } else if w & 0xffc0_0000 == 0xa940_0000 {
                        *votes.entry((w >> 15 & 0x3f) as u64 * 8).or_default() += 1;
                    }
                    break;
                }
            }
        }
        let all: u32 = votes.iter().filter(|v| *v.0 >= 0x100).map(|v| v.1).sum();
        let (at, n) = votes.into_iter().filter(|v| v.0 >= 0x100).max_by_key(|v| (v.1, v.0))?;
        (n >= 4 && n as u64 * 10 >= all as u64 * 8).then_some(at)
    }

    /// [method, what the class got, what the method got]
    fn spec(&self, i: u32) -> Option<[u32; 3]> {
        let g = self.generics.as_ref().filter(|g| (i as u64) < g.count)?;
        Some([0, 4, 8].map(|k| u32at(self.b, (g.specs + i as u64 * 12 + k) as usize)))
    }

    /// what goes into the <>
    fn inst(&self, i: u32) -> Vec<u64> {
        let of = self.generics.as_ref().filter(|g| (i as u64) < g.insts.0).and_then(|g| follow(self.b, g.insts.1 + i as u64 * 8));
        let of = of.filter(|p| p + 16 <= self.b.len() as u64).and_then(|p| Some((u32at(self.b, p as usize), follow(self.b, p + 8)?)));
        of.map_or(vec![], |(n, list)| (0..n.min(64) as u64).map_while(|k| follow(self.b, list + k * 8).filter(|p| p + 12 <= self.b.len() as u64)).collect())
    }

    /// same as letter, but List<int> isn't just any object
    /// ref, out or in. `?` = a ref to an enum, a char or an IntPtr: our letters call those a number, and for a ref it has to be the real thing
    fn way_of(&self, i: u32) -> Option<&'static str> {
        let (t, at) = (self.types.as_ref()?, self.type_place(i)?);
        let bits = u32at(self.b, at as usize + 8);
        let number = || match bits >> 16 & 0xff {
            0x03 | 0x18 | 0x19 => true,
            0x11 | 0x12 => self.s.row("typeDefinitions", u64at(self.b, at as usize) as u32, ["bits"]).is_some_and(|r| r[0] & 2 != 0),
            _ => false,
        };
        (bits & t.by_ref != 0).then(|| if number() { "?" } else { way(bits) })
    }

    fn letter_fine(&self, i: u32) -> String {
        self.type_place(i).map_or("?".into(), |at| self.letter_in(at, 0, None, true))
    }

    fn letter(&self, i: u32) -> String {
        let at = self.types.as_ref().and_then(|t| follow(self.b, t.at + i as u64 * 8).filter(|_| (i as u64) < t.count));
        at.map_or("?".into(), |at| self.letter_at(at, 0))
    }

    fn letter_at(&self, at: u64, deep: u32) -> String {
        self.letter_in(at, deep, None, false)
    }

    /// put = what goes in for every T, the class's and the method's
    fn letter_in(&self, at: u64, deep: u32, put: Option<&[Vec<u64>; 2]>, fine: bool) -> String {
        let Some(t) = &self.types else { return "?".into() };
        let (data, bits) = (u64at(self.b, at as usize), u32at(self.b, at as usize + 8));
        let inside = || data.checked_sub(LOAD_BASE).filter(|p| *p < self.b.len() as u64 && deep < 8).map_or("?".into(), |p| self.letter_in(p, deep + 1, put, fine));
        let l = match bits >> 16 & 0xff {
            k @ 0x01..=0x0e => ["v", "b", "h", "1", "2", "3", "4", "5", "6", "7", "8", "f", "d", "t"][k as usize - 1].into(),
            0x0f => format!("p{}", inside()),
            0x11 | 0x12 => match self.s.row("typeDefinitions", data as u32, ["bits", "fields"]) {
                // an enum is the number in its first field
                Some([b, f]) if b & 2 != 0 && deep < 8 => {
                    let of = self.s.row("fields", f, ["type"]).and_then(|r| follow(self.b, t.at + r[0] as u64 * 8).filter(|_| (r[0] as u64) < t.count));
                    of.map_or("?".into(), |p| self.letter_at(p, deep + 1))
                }
                Some([b, _]) => format!("{}{data}", if b & 1 != 0 { "s" } else { "c" }),
                None => "?".into(),
            },
            0x14 | 0x1c => "o".into(),
            // List<int> is an object, Nullable<int> isn't
            0x15 => {
                let of = data.checked_sub(LOAD_BASE).filter(|p| *p < self.b.len() as u64);
                let of = of.and_then(|g| if t.pointers { follow(self.b, g).map(|p| u64at(self.b, p as usize) as u32) } else { Some(u32at(self.b, g as usize)) });
                match of.and_then(|d| self.s.row("typeDefinitions", d, ["bits"])) {
                    // with a T in it that nobody filled in it's not the same as the one it's from
                    Some([b]) if b & 1 == 0 => if fine && !self.open(at, 0) { format!("g{}", self.first(at)) } else { "o".into() },
                    _ => "?".into(),
                }
            }
            k @ (0x13 | 0x1e) if deep < 8 => {
                let n = self.s.row("genericParameters", data as u32, ["num"]).map_or(NONE, |r| r[0]);
                put.and_then(|p| p[(k == 0x1e) as usize].get(n as usize)).map_or("?".into(), |p| self.letter_in(*p, deep + 1, None, fine))
            }
            0x18 => "7".into(),
            0x19 => "8".into(),
            0x1d => format!("a{}", inside()),
            _ => "?".into(),
        };
        if bits & t.by_ref != 0 { format!("p{l}") } else { l }
    }

    /// il2cpp has one copy of the code for all classes: `Get<Thing>()` has no row, it uses the one of `Get<object>()`. same for enums
    fn share(&mut self) {
        let Some(g) = &self.generics else { return };
        let mut all: HashMap<(u32, Vec<String>, Vec<String>), Option<u64>> = HashMap::new();
        let key = |i: u32, exact: bool| {
            let [m, a, b] = self.spec(i)?;
            let of = |i: u32| if i == NONE { Some(vec![]) } else { Some(self.inst(i)).filter(|l| !l.is_empty())?.iter().map(|p| self.shared(*p, exact, 0)).collect() };
            Some((m, of(a)?, of(b)?))
        };
        for (i, at) in &g.code {
            if let Some(k) = key(*i, true) {
                all.entry(k).and_modify(|old| *old = old.filter(|o| o == at)).or_insert(Some(*at));
            }
        }
        let more: Vec<(u32, u64)> = (0..g.count as u32).filter(|i| !g.code.contains_key(i)).filter_map(|i| Some((i, (*all.get(&key(i, false)?)?)?))).collect();
        if let Some(g) = &mut self.generics {
            g.code.extend(more);
        }
    }

    /// what a type counts as when code gets shared. exact = only if it's the one the code is made for
    fn shared(&self, at: u64, exact: bool, deep: u32) -> Option<String> {
        let t = self.types.as_ref().filter(|_| deep < 8)?;
        let (data, bits) = (u64at(self.b, at as usize), u32at(self.b, at as usize + 8));
        if bits & t.by_ref != 0 {
            return None;
        }
        let object = || (!exact).then(|| "o".to_string());
        Some(match bits >> 16 & 0xff {
            0x1c => "o".into(),
            0x0e | 0x14 | 0x1d => object()?,
            k @ (0x02..=0x0d | 0x18 | 0x19) => format!("k{k}"),
            0x11 | 0x12 => {
                let [b, f, name] = self.s.row("typeDefinitions", data as u32, ["bits", "fields", "name"])?;
                match b & 3 {
                    0 | 2 => object()?,
                    1 => format!("s{data}"),
                    _ => {
                        // there's one made up enum for every kind of number
                        if exact && !matches!(&self.s.string(name)[..], "SByteEnum" | "ByteEnum" | "Int16Enum" | "UInt16Enum" | "Int32Enum" | "UInt32Enum" | "Int64Enum" | "UInt64Enum") {
                            return None;
                        }
                        let of = self.type_place(self.s.row("fields", f, ["type"])?[0])?;
                        format!("e{}", u32at(self.b, of as usize + 8) >> 16 & 0xff)
                    }
                }
            }
            0x15 => {
                let d = self.def_of(t, at)?;
                if self.s.row("typeDefinitions", d, ["bits"])?[0] & 1 == 0 {
                    return object();
                }
                let of = follow(self.b, data.checked_sub(LOAD_BASE)?.checked_add(8)?).filter(|p| p + 16 <= self.b.len() as u64)?;
                let (n, list) = (u32at(self.b, of as usize), follow(self.b, of + 8)?);
                let all: Option<Vec<String>> = (0..n.min(64) as u64).map(|i| self.shared(follow(self.b, list + i * 8).filter(|p| p + 12 <= self.b.len() as u64)?, exact, deep + 1)).collect();
                format!("s{d}<{}>", all?.join(","))
            }
            _ => return None,
        })
    }

    fn first(&self, at: u64) -> u64 {
        let all = self.first.get_or_init(|| {
            let Some(t) = &self.types else { return HashMap::new() };
            let table = (0..t.count).filter_map(|i| follow(self.b, t.at + i * 8));
            let more = (0..self.generics.as_ref().map_or(0, |g| g.insts.0)).flat_map(|i| self.inst(i as u32));
            let (mut names, mut all): (HashMap<String, u64>, _) = (HashMap::new(), HashMap::new());
            for at in table.chain(more).filter(|p| p + 12 <= self.b.len() as u64 && u32at(self.b, *p as usize + 8) >> 16 & 0xff == 0x15) {
                if let Some(n) = self.exactly(at, 0) {
                    all.insert(at, *names.entry(n).or_insert(at));
                }
            }
            all
        });
        all.get(&at).copied().unwrap_or(at)
    }

    /// two types are the same one when this is
    fn exactly(&self, at: u64, deep: u32) -> Option<String> {
        let t = self.types.as_ref().filter(|_| deep < 8)?;
        let (data, kind) = (u64at(self.b, at as usize), u32at(self.b, at as usize + 8) >> 16 & 0xff);
        Some(match kind {
            1..=0xe | 0x16..=0x1c => format!("{kind}"),
            0x11 | 0x12 => format!("d{data}"),
            0x1d => format!("{}[]", self.exactly(self.inside(at)?, deep + 1)?),
            0x15 => {
                let all: Option<Vec<String>> = self.args(at, &[])?.into_iter().map(|a| self.exactly(a, deep + 1)).collect();
                format!("d{}<{}>", self.def_of(t, at)?, all?.join(","))
            }
            _ => return None,
        })
    }

    /// (where, its type, which field) of everything in a List<int>, and how big one is
    fn filled_in(&self, at: u64) -> Option<(Vec<(u32, String, u32)>, u32)> {
        // one wrong one and nobody gets told anything
        if !*self.lays.get_or_init(|| matches!(self.lays(), (1.., 0))) {
            return None;
        }
        let args = self.args(at, &[])?;
        let (all, size, _) = self.laid(self.def_of(self.types.as_ref()?, at)?, &args, 0)?;
        let own = all.into_iter().map(|(o, of, f)| (o, self.letter_in(of, 0, Some(&[args.clone(), vec![]]), true), f)).collect();
        Some((own, size))
    }

    /// what's in the <> of a List<int>. put = what its own T is right now
    fn args(&self, at: u64, put: &[u64]) -> Option<Vec<u64>> {
        let of = follow(self.b, u64at(self.b, at as usize).checked_sub(LOAD_BASE)?.checked_add(8)?).filter(|p| p + 16 <= self.b.len() as u64)?;
        let (n, list) = (u32at(self.b, of as usize), follow(self.b, of + 8)?);
        (0..n as u64).take(17).map(|i| {
            let p = follow(self.b, list + i * 8).filter(|p| p + 12 <= self.b.len() as u64)?;
            if u32at(self.b, p as usize + 8) >> 16 & 0xff == 0x13 {
                let [n] = self.s.row("genericParameters", u64at(self.b, p as usize) as u32, ["num"])?;
                return put.get(n as usize).copied();
            }
            Some(p)
        }).collect::<Option<Vec<u64>>>().filter(|l| l.len() <= 16)
    }

    /// (how many bytes, what it has to be a multiple of) for something of that type in a field
    fn room(&self, at: u64, put: &[u64], deep: u32) -> Option<(u32, u32)> {
        let t = self.types.as_ref().filter(|_| deep < 12)?;
        let (data, bits) = (u64at(self.b, at as usize), u32at(self.b, at as usize + 8));
        if bits & t.by_ref != 0 {
            return Some((8, 8));
        }
        let n = match bits >> 16 & 0xff {
            2 | 4 | 5 => 1,
            3 | 6 | 7 => 2,
            8 | 9 | 0xc => 4,
            0xa | 0xb | 0xd | 0xe | 0xf | 0x12 | 0x14 | 0x18 | 0x19 | 0x1c | 0x1d => 8,
            k @ (0x11 | 0x15) => {
                let d = self.def_of(t, at)?;
                let [b, f] = self.s.row("typeDefinitions", d, ["bits", "fields"])?;
                if b & 1 == 0 {
                    return Some((8, 8));
                }
                if b & 2 != 0 {
                    return self.room(self.type_place(self.s.row("fields", f, ["type"])?[0])?, &[], deep + 1);
                }
                let args = if k == 0x15 { self.args(at, put)? } else { vec![] };
                // a T in there would be somebody else's T
                if args.iter().any(|a| self.open(*a, 0)) {
                    return None;
                }
                let (_, size, by) = self.laid(d, &args, deep + 1)?;
                return Some((size, by));
            }
            0x13 => {
                let [n] = self.s.row("genericParameters", data as u32, ["num"])?;
                return self.room(*put.get(n as usize)?, &[], deep + 1);
            }
            _ => return None,
        };
        Some((n, n))
    }

    /// il2cpp doesn't say where the fields of a List<int> are, it works that out when the game runs. so this does the same.
    /// (where, its type, which field) for each one, how big all of it is, and what that has to be a multiple of
    #[allow(clippy::type_complexity)]
    fn laid(&self, d: u32, args: &[u64], deep: u32) -> Option<(Vec<(u32, u64, u32)>, u32, u32)> {
        let t = self.types.as_ref().filter(|_| deep < 12)?;
        let [bits, first, n, parent, flags] = self.s.row("typeDefinitions", d, ["bits", "fields", "fieldCount", "parent", "flags"])?;
        // this one says itself where everything goes, or that it's packed closer
        if flags & 0x18 == 0x10 || bits >> 6 & 0xf != 0 {
            return None;
        }
        let up = if bits & 1 != 0 { None } else { self.type_place(parent) };
        let (mut all, mut end, mut by) = match up {
            None => (vec![], 0, 1),
            Some(up) if u32at(self.b, up as usize + 8) >> 16 & 0xff == 0x1c => (vec![], 16, 8),
            Some(up) => {
                let of = if u32at(self.b, up as usize + 8) >> 16 & 0xff == 0x15 { self.args(up, args)? } else { vec![] };
                self.laid(self.def_of(t, up)?, &of, deep + 1)?
            }
        };
        for f in (0..n).map(|k| first.checked_add(k)) {
            let [of] = self.s.row("fields", f?, ["type"])?;
            if self.bits(of) & 0x50 != 0 {
                continue;
            }
            let of = self.type_place(of)?;
            let (size, to) = self.room(of, args, deep + 1)?;
            let at = end.checked_next_multiple_of(to)?;
            all.push((at, of, f?));
            end = at.checked_add(size).filter(|e| *e < 1 << 20)?;
            by = by.max(to);
        }
        if bits & 1 != 0 {
            end = end.max(1).next_multiple_of(by);
            // some are bigger than what's in them. no <T>s = the game says how big. that one counts from the start of a boxed one
            if args.is_empty() {
                end = follow(self.b, t.sizes + d as u64 * 8).filter(|p| p + 4 <= self.b.len() as u64).and_then(|p| u32at(self.b, p as usize).checked_sub(16)).filter(|s| *s >= end)?;
            }
        }
        Some((all, end, by))
    }

    /// how many come out right and wrong for the classes where the game says where everything is
    fn lays(&self) -> (usize, usize) {
        let (mut right, mut wrong) = (0, 0);
        for (i, [value, first, n, container]) in self.s.rows("typeDefinitions", ["bits", "fields", "fieldCount", "container"]).enumerate() {
            let Some(o) = self.types.as_ref().filter(|_| container == NONE && value & 2 == 0).and_then(|t| follow(self.b, t.offsets + i as u64 * 8)) else { continue };
            let Some((all, ..)) = self.laid(i as u32, &[], 0) else { continue };
            for (at, _, f) in all.into_iter().filter(|x| x.2.checked_sub(first).is_some_and(|k| k < n)) {
                let p = o + (f - first) as u64 * 4;
                if p + 4 > self.b.len() as u64 {
                    continue;
                }
                let ok = u32at(self.b, p as usize) == at + 16 * (value & 1);
                (right, wrong) = (right + ok as usize, wrong + !ok as usize);
            }
        }
        (right, wrong)
    }

    /// is there still a T in it?
    fn open(&self, at: u64, deep: u32) -> bool {
        if deep > 8 {
            return true;
        }
        let inside = || u64at(self.b, at as usize).checked_sub(LOAD_BASE).filter(|p| *p + 16 <= self.b.len() as u64);
        match u32at(self.b, at as usize + 8) >> 16 & 0xff {
            0x13 | 0x1e => true,
            0x0f | 0x1d => inside().is_none_or(|p| self.open(p, deep + 1)),
            0x14 => inside().and_then(|p| follow(self.b, p)).is_none_or(|p| self.open(p, deep + 1)),
            0x15 => {
                let of = inside().and_then(|g| follow(self.b, g + 8)).filter(|p| p + 16 <= self.b.len() as u64).and_then(|a| Some((u32at(self.b, a as usize), follow(self.b, a + 8)?)));
                of.is_none_or(|(n, list)| n > 16 || (0..n as u64).any(|i| follow(self.b, list + i * 8).is_none_or(|p| self.open(p, deep + 1))))
            }
            _ => false,
        }
    }

    /// (with code, all of them)
    pub fn count(&self) -> (usize, usize) {
        (self.methods.iter().flatten().count(), self.methods.len())
    }

    pub fn knows_types(&self) -> bool {
        self.types.is_some()
    }
}

/// is this what c# makes out of `event Action Died;` by itself? it puts one more in (or takes one out), and does it again when somebody else was faster
fn just_an_event(body: &str, off: bool, kind: &str, field: &str, class: &str, value: &str) -> bool {
    let words = |s: &str| {
        let mut out: Vec<String> = vec![];
        let mut open = false;
        for c in s.chars() {
            let part = c.is_alphanumeric() || c == '_';
            match out.last_mut().filter(|_| part && open) {
                Some(w) => w.push(c),
                None => if !c.is_whitespace() { out.push(c.into()) },
            }
            open = part;
        }
        out
    };
    let swap = |all: Vec<String>, from: &[String], to: &str| {
        let (mut out, mut i) = (vec![], 0);
        while i < all.len() {
            let hit = all[i..].starts_with(from);
            out.push(if hit { to.to_string() } else { all[i].clone() });
            i += if hit { from.len() } else { 1 };
        }
        out
    };
    let mut all = swap(words(body), &words(kind), "$T");
    // with `this.` or the class in front when something else has the same name
    let ways = [format!("this.{field}"), format!("{class}.{field}"), field.to_string()].map(|w| words(&w));
    let Some(way) = ways.iter().find(|w| all.windows(w.len()).any(|x| x == &w[..])) else { return false };
    all = swap(all, way, "$F");
    // variables are 1, 2, 3.. and nobody cares where they get their type
    let (mut names, mut out, mut i): (Vec<String>, String, usize) = (vec![], String::new(), 0);
    while i < all.len() {
        let typed = matches!(&all[i][..], "$T" | "Delegate" | "bool") && all.get(i + 1).is_some_and(|w| w.starts_with(|c: char| c.is_alphabetic() || c == '_'));
        if typed && all.get(i + 2).is_some_and(|w| w == ";") {
            i += 3;
            continue;
        }
        let w = &all[i + typed as usize];
        i += 1 + typed as usize;
        match &w[..] {
            "do" | "while" | "true" | "if" | "return" | "ref" | "Delegate" | "Combine" | "Remove" | "Interlocked" | "CompareExchange" | "$T" | "$F" => out += w,
            w if w == value => out += "$v",
            w if w.starts_with(|c: char| c.is_alphabetic() || c == '_') => {
                let n = names.iter().position(|n| n == w).unwrap_or_else(|| { names.push(w.into()); names.len() - 1 });
                let _ = write!(out, "{}", n + 1);
            }
            w => out += w,
        }
    }
    let by = if off { "Remove" } else { "Combine" };
    let one = format!("2=Delegate.{by}((Delegate)1,(Delegate)$v);");
    [("3=($T)2;4=Interlocked.CompareExchange(ref$F,3,1);", 4, 5), ("3=Interlocked.CompareExchange(ref$F,($T)2,1);", 3, 4)].iter().any(|(put, now, flag)| {
        [(1, *now), (*now, 1)].iter().any(|(a, b)| {
            out == format!("1=$F;do{{{one}{put}{flag}={a}!={b};1={now};}}while({flag});") || out == format!("1=$F;while(true){{{one}{put}{flag}={a}=={b};1={now};if({flag}){{return;}}}}")
        })
    })
}

/// what's in a method, and what has to go around it
struct Code {
    /// it's all c#
    all: bool,
    body: String,
    base: Option<String>,
    starts: Vec<(u32, String)>,
    /// `[DllImport("sounds")]`, for one that's in another lib
    outside: Option<String>,
}

fn indent(b: &str, by: usize) -> String {
    b.lines().map(|l| if l.is_empty() { "\n".into() } else { format!("{}{l}\n", " ".repeat(by)) }).collect()
}

/// List<Fake.Space.Player> -> List<Player>
fn short(n: &str) -> String {
    let mut out = String::new();
    let mut word = String::new();
    for c in n.chars() {
        match c {
            '.' => word.clear(),
            '<' | '>' | ',' | ' ' | '[' | ']' | '*' => {
                out += &std::mem::take(&mut word);
                out.push(c);
            }
            c => word.push(c),
        }
    }
    out + &word
}

/// where an instruction goes next
enum Step {
    Next,
    Call(u64),
    Jump(u64),
    /// there or on
    Maybe(u64),
    /// returns, or jumps to who knows where
    Back,
    /// crashes on purpose
    End,
}

fn step(w: u32, at: u64) -> Step {
    let far = |shift: u32, bits: u32| at.wrapping_add_signed(((w << (32 - shift - bits)) as i32 >> (32 - bits)) as i64 * 4);
    match w {
        _ if w >> 26 == 0b100101 => Step::Call(far(0, 26)),
        _ if w >> 26 == 0b000101 => Step::Jump(far(0, 26)),
        // b.cond, cbz, cbnz
        _ if w >> 24 == 0x54 || w >> 25 & 0x3f == 0x1a => Step::Maybe(far(5, 19)),
        // tbz, tbnz
        _ if w >> 25 & 0x3f == 0x1b => Step::Maybe(far(5, 14)),
        // blr comes back
        _ if w & 0xffff_fc1f == 0xd63f_0000 => Step::Next,
        // every other kind of br, ret, eret
        _ if w >> 25 == 0x6b => Step::Back,
        // brk, udf
        _ if w & 0xffe0_001f == 0xd420_0000 || w >> 16 == 0 => Step::End,
        _ => Step::Next,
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

/// a name c is fine with
fn c_name(s: &str) -> String {
    const WORDS: &str = "auto bool break case char class const continue default delete do double else enum extern false float for goto if inline int long namespace new operator private protected public register return short signed sizeof static struct switch template this throw true try typedef union unsigned using virtual void volatile while";
    let extra = s.starts_with(|c: char| c.is_ascii_digit()) || WORDS.split(' ').any(|w| w == s && !w.is_empty());
    extra.then_some('_').into_iter().chain(s.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })).collect()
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

#[test]
fn events() {
    let is = |b: &str| just_an_event(b, false, "Action<int, Thing>", "Died", "Player", "value");
    let good = "Action<int, Thing> a = Died;\nDelegate delegate;\nbool flag;\nAction<int, Thing> action;\ndo {\n    delegate = Delegate.Combine((Delegate)a, (Delegate)value);\n    action = Interlocked.CompareExchange(ref Died, (Action<int, Thing>)delegate, a);\n    flag = action != a;\n    a = action;\n} while (flag);\n";
    assert!(is(good) && is(&good.replace("Died", "Player.Died")) && is(&good.replace("Died", "this.Died").replace("action", "Died")));
    for (a, b) in [("ref Died", "ref Hurt"), ("Combine", "Remove"), ("a = action;", "a = Died;"), ("!=", "=="), ("(Delegate)value", "(Delegate)a"), ("while (flag);", "while (flag);\nvalue();")] {
        assert!(good.contains(a) && !is(&good.replace(a, b)), "{a}");
    }
}
