//! texts that only exist when the app runs. finds calls to the app's own methods that make a text, works out what goes in, and runs
//! them. somebody reads what comes out of here, so a wrong one is worse than none: whenever it could be different on a phone, it's silent
use super::*;
use std::collections::BTreeMap;
use std::rc::Rc;

/// what an app's code really says. (where a method's code is, which instruction) -> the text, for every .dex
pub type Texts = Vec<HashMap<(usize, usize), String>>;

/// instructions to go through in one method, and registers x places to remember them for
const MOST: u64 = 2_000_000;
const PLACES: usize = 1 << 20;
/// all of an app together. counted and not timed, so a slow computer says the same as a fast one
const TOTAL: u64 = 4_000_000_000;

/// what's in a register, when that's certain
#[derive(Clone, PartialEq, Debug)]
enum K {
    Num(i64),
    /// this one and the next register
    Long(i64),
    Text(Rc<[u16]>),
    /// an array that was made here. what's in it is in `lists`
    List(usize),
    /// what a call gave back, when all that went in is known. nobody knows what it is, only that it's the same every time
    Made(usize),
    /// no idea, but not one of the arrays from here either
    Other,
}

#[derive(Clone)]
struct Known {
    regs: Vec<Option<K>>,
    last: Option<K>,
    lists: BTreeMap<usize, (u8, Rc<Vec<i64>>)>,
}

impl Known {
    fn new(regs: usize) -> Known {
        Known { regs: vec![None; regs], last: None, lists: BTreeMap::new() }
    }

    fn set(&mut self, r: usize, wide: bool, v: Option<K>) -> Res<()> {
        if r + wide as usize >= self.regs.len() {
            return Err("no such register".into());
        }
        if r > 0 && matches!(self.regs[r - 1], Some(K::Long(_))) {
            self.regs[r - 1] = None;
        }
        self.regs[r] = v;
        if wide {
            self.regs[r + 1] = None;
        }
        Ok(())
    }

    fn num(&self, r: usize) -> Option<i64> {
        if let Some(Some(K::Num(n))) = self.regs.get(r) { Some(*n) } else { None }
    }

    fn long(&self, r: usize) -> Option<i64> {
        if let Some(Some(K::Long(n))) = self.regs.get(r) { Some(*n) } else { None }
    }

    /// somebody else has that now, and can change it whenever they like
    fn lose(&mut self, r: usize) {
        match self.regs.get(r) {
            Some(Some(K::List(p))) => drop(self.lists.remove(p)),
            // could be another name for any of them
            Some(None | Some(K::Made(_))) => self.lists.clear(),
            _ => {}
        }
    }

    /// a new array. the one from the last time around isn't this one
    fn list(&mut self, at: usize, kind: u8, all: Vec<i64>) -> Option<K> {
        for r in &mut self.regs {
            if *r == Some(K::List(at)) {
                *r = None;
            }
        }
        self.lists.insert(at, (kind, Rc::new(all)));
        Some(K::List(at))
    }

    /// only what both agree on
    fn join(&mut self, o: &Known) -> bool {
        let mut new = false;
        for (a, b) in self.regs.iter_mut().zip(&o.regs).chain([(&mut self.last, &o.last)]) {
            if a.is_some() && a != b {
                (*a, new) = (None, true);
            }
        }
        let n = self.lists.len();
        self.lists.retain(|k, v| o.lists.get(k).is_some_and(|x| x == v));
        new || n != self.lists.len()
    }

    /// what's handed over in a call
    fn give(&self, r: usize, kind: &str) -> Option<Val> {
        match self.regs.get(r)?.as_ref()? {
            K::Num(0) if kind.starts_with(['L', '[']) => Some(Val::Null),
            K::Num(n) if !kind.starts_with(['L', '[', 'J', 'D']) => Some(Val::Num(*n)),
            K::Long(n) if kind.starts_with(['J', 'D']) => Some(Val::Num(*n)),
            K::Text(t) => Some(Val::Text(t.to_vec())),
            K::List(p) => self.lists.get(p).map(|(k, all)| Val::Nums(*k, all.to_vec())),
            _ => None,
        }
    }
}

/// can this register be the thing we're after, or something out of it?
#[derive(Clone)]
struct Taint {
    regs: Vec<bool>,
    last: bool,
}

impl Taint {
    fn join(&mut self, o: &Taint) -> bool {
        let mut new = false;
        for (a, b) in self.regs.iter_mut().zip(&o.regs).chain([(&mut self.last, &o.last)]) {
            if *b && !*a {
                (*a, new) = (true, true);
            }
        }
        new
    }
}

/// which register an instruction fills, and if it's two of them. Err = that's not an instruction
fn fills(op: usize, aa: usize, next: usize) -> Res<Option<(usize, bool)>> {
    let a = aa & 15;
    Ok(match op {
        0x01 | 0x07 | 0x12 | 0x20 | 0x21 | 0x23 | 0x52 | 0x54..=0x58 | 0x7b | 0x7c | 0x7f | 0x82 | 0x84 | 0x85 | 0x87 | 0x8a | 0x8c..=0x8f | 0xb0..=0xba | 0xc6..=0xca | 0xd0..=0xd7 => Some((a, false)),
        0x04 | 0x53 | 0x7d | 0x7e | 0x80 | 0x81 | 0x83 | 0x86 | 0x88 | 0x89 | 0x8b | 0xbb..=0xc5 | 0xcb..=0xcf => Some((a, true)),
        0x02 | 0x08 | 0x0a | 0x0c | 0x0d | 0x13..=0x15 | 0x1a..=0x1c | 0x1f | 0x22 | 0x2d..=0x31 | 0x44 | 0x46..=0x4a | 0x60 | 0x62..=0x66 | 0x90..=0x9a | 0xa6..=0xaa | 0xd8..=0xe2 | 0xfe | 0xff => Some((aa, false)),
        0x05 | 0x0b | 0x16..=0x19 | 0x45 | 0x61 | 0x9b..=0xa5 | 0xab..=0xaf => Some((aa, true)),
        0x03 | 0x09 => Some((next, false)),
        0x06 => Some((next, true)),
        0x3e..=0x43 | 0x73 | 0x79 | 0x7a | 0xe3..=0xf9 => return Err(format!("{op:#x} isn't an instruction")),
        _ => None,
    })
}

/// a method, taken apart: where it can jump to, and what's called when something goes wrong
struct Map<'a> {
    b: &'a [u8],
    regs: usize,
    ins: usize,
    /// where somebody can jump to
    heads: HashSet<usize>,
    /// from, to, where it goes on
    tries: Vec<(usize, usize, Vec<usize>)>,
}

/// where it can go after this one, and if it can just go on
fn goes(b: &[u8], pc: usize) -> Res<(Vec<usize>, bool)> {
    let unit = |i: usize| u16at(b, (pc + i) * 2);
    let (op, aa) = (unit(0) & 0xff, unit(0) >> 8);
    let to = |by: i64| usize::try_from(pc as i64 + by).map_err(|_| String::from("jumps to nowhere"));
    let word = |i: usize| (unit(i) | unit(i + 1) << 16) as u32 as i32 as i64;
    Ok(match op {
        0x0e..=0x11 | 0x27 => (vec![], false),
        0x28 => (vec![to(aa as u8 as i8 as i64)?], false),
        0x29 => (vec![to(unit(1) as u16 as i16 as i64)?], false),
        0x2a => (vec![to(word(1))?], false),
        0x32..=0x3d => (vec![to(unit(1) as u16 as i16 as i64)?], true),
        0x2b | 0x2c => {
            let at = to(word(1))?;
            let n = u16at(b, at.saturating_mul(2).saturating_add(2));
            let (id, skip) = if op == 0x2b { (0x100, 4) } else { (0x200, 2 + n * 2) };
            let all = at.checked_mul(2).and_then(|s| b.get(s..)).filter(|p| u16at(p, 0) == id).and_then(|p| p.get(skip * 2..(skip + n * 2) * 2)).ok_or("a broken switch")?;
            (all.chunks_exact(4).map(|c| to(u32at(c, 0) as i32 as i64)).collect::<Res<_>>()?, true)
        }
        _ => (vec![], true),
    })
}

impl<'a> Map<'a> {
    fn read(d: &Dex<'a>, at: usize) -> Res<Map<'a>> {
        let (b, regs, ins) = body(d, at).ok_or("its code is broken")?;
        let (len, mut starts, mut pc) = (b.len() / 2, vec![false; b.len() / 2], 0);
        let (mut heads, mut ways) = (HashSet::new(), 0);
        while pc < len {
            starts[pc] = true;
            if b[pc * 2] != 0 {
                let to = goes(b, pc)?.0;
                ways += to.len();
                if ways > PLACES {
                    return Err("too big".into());
                }
                heads.extend(to);
            }
            pc += size(b, pc);
        }
        let mut tries = vec![];
        let n = u16at(d.b, at + 6);
        let first = at + 16 + b.len() + (len % 2) * 2;
        for t in (0..n).map(|i| first + i * 8) {
            let item = d.b.get(t..t + 8).ok_or("its code is broken")?;
            let (from, count, mut h) = (u32at(item, 0) as usize, u16at(item, 4), first + n * 8 + u16at(item, 6));
            // a signed number, 0 or less = the last one is for everything
            let size = { let from = h; let v = uleb(d.b, &mut h); let bits = (h - from) * 7; if (1..32).contains(&bits) { ((v << (32 - bits)) as i32) >> (32 - bits) } else { v as i32 } };
            let mut to = vec![];
            for _ in 0..size.unsigned_abs() {
                if h >= d.b.len() || ways > PLACES {
                    return Err("its code is broken".into());
                }
                ways += 1;
                uleb(d.b, &mut h);
                to.push(uleb(d.b, &mut h) as usize);
            }
            if size <= 0 {
                to.push(uleb(d.b, &mut h) as usize);
            }
            heads.extend(&to);
            tries.push((from, from + count, to));
        }
        if pc != len || regs < ins || heads.iter().any(|h| !starts.get(*h).is_some_and(|s| *s)) || heads.len().saturating_mul(regs + 1) > PLACES {
            return Err("its code is broken, or too big".into());
        }
        Ok(Map { b, regs, ins, heads, tries })
    }

    /// goes down every path til nothing new comes up, then once more to say what it found
    fn walk<S: Clone>(&self, first: S, join: impl Fn(&mut S, &S) -> bool, caught: impl Fn(&S) -> S, steps: &mut u64, mut each: impl FnMut(usize, &mut S, bool) -> Res<()>) -> Res<()> {
        let mut at: HashMap<usize, S> = HashMap::from([(0, first)]);
        let (mut todo, mut waits) = (vec![0], HashSet::from([0]));
        let mut budget = MOST;
        for last in [false, true] {
            if last {
                todo = at.keys().copied().collect();
                todo.sort_unstable();
            }
            while let Some(from) = todo.pop() {
                waits.remove(&from);
                let (mut pc, mut s) = (from, at[&from].clone());
                loop {
                    let copy = 1 + self.regs as u64 / 32;
                    let (to, on) = goes(self.b, pc)?;
                    let caughts: Vec<&Vec<usize>> = self.tries.iter().filter(|t| (t.0..t.1).contains(&pc)).map(|t| &t.2).collect();
                    let cost = self.tries.len() as u64 / 16 + copy * (1 + to.len() + caughts.iter().map(|c| c.len()).sum::<usize>()) as u64;
                    *steps += cost;
                    budget = budget.checked_sub(cost).ok_or("takes too long")?;
                    if pc * 2 >= self.b.len() || self.b[pc * 2] == 0 && self.b[pc * 2 + 1] != 0 {
                        return Err("ran out of code".into());
                    }
                    let mut arrive = |to: usize, s: &S| {
                        let new = match at.get_mut(&to) {
                            Some(old) => join(old, s),
                            None => { at.insert(to, s.clone()); true }
                        };
                        // nothing's new the last time
                        if new && !last && waits.insert(to) {
                            todo.push(to);
                        }
                    };
                    for to in caughts {
                        let s = caught(&s);
                        to.iter().for_each(|to| arrive(*to, &s));
                    }
                    each(pc, &mut s, last)?;
                    to.into_iter().for_each(|to| arrive(to, &s));
                    if !on {
                        break;
                    }
                    pc += size(self.b, pc);
                    if self.heads.contains(&pc) || pc == 0 {
                        arrive(pc, &s);
                        break;
                    }
                }
            }
        }
        Ok(())
    }
}

/// what could be in the array we're after
#[derive(Clone, PartialEq, Eq, Hash)]
enum From {
    Field(String),
    /// the method's own register
    Reg(usize),
    /// what a call in there gave back
    Call(usize),
}

/// who reads and writes which field, everywhere in the app
#[derive(Default)]
struct Uses {
    reads: HashMap<String, Vec<Code>>,
    writes: HashMap<String, Vec<(Code, usize)>>,
}

struct Hidden<'a> {
    vm: Vm<'a>,
    uses: Option<Uses>,
    /// and if the text stands in the code like that anyway
    known: HashMap<(Who, Vec<Val>), Option<(Rc<[u16]>, bool)>>,
    /// is an array that's in there safe from being changed?
    safe: HashMap<(usize, usize, From, bool), bool>,
    fields: HashMap<String, bool>,
    sure: HashMap<(String, bool), Option<bool>>,
    steps: u64,
    /// how many of these questions are inside each other
    deep: usize,
}

/// java's own that only look at an array: class, name, which one of the things it takes
const LOOKS: [(&str, &str, usize); 14] = [
    ("Ljava/lang/String;", "<init>", 1), ("Ljava/lang/String;", "valueOf", 0), ("Ljava/lang/String;", "copyValueOf", 0), ("Ljava/lang/System;", "arraycopy", 0),
    ("Ljava/util/Arrays;", "copyOf", 0), ("Ljava/util/Arrays;", "copyOfRange", 0), ("Ljava/util/Arrays;", "equals", 0), ("Ljava/util/Arrays;", "equals", 1), ("Ljava/util/Arrays;", "hashCode", 0),
    ("Ljava/security/MessageDigest;", "update", 1), ("Landroid/util/Base64;", "decode", 0), ("Landroid/util/Base64;", "encodeToString", 0),
    ("Ljavax/crypto/spec/SecretKeySpec;", "<init>", 1), ("Ljavax/crypto/spec/IvParameterSpec;", "<init>", 1),
];

impl<'a> Hidden<'a> {
    fn map(&self, c: Code) -> Res<Map<'a>> {
        Map::read(&self.vm.dexes[c.dex], c.at)
    }

    /// the method a static or private call ends up at
    fn method(&mut self, class: &str, me: &str) -> Option<(String, Code)> {
        let mut at = class.to_string();
        for _ in 0..DEPTH {
            let c = self.vm.class(&at)?;
            if let Some(m) = c.methods.get(me) {
                return Some((at, *m));
            }
            at = c.parent.clone();
        }
        None
    }

    fn uses(&mut self) -> &Uses {
        if self.uses.is_none() {
            let mut all: Vec<(usize, usize, bool, Code, usize)> = vec![];
            let codes: Vec<Code> = self.vm.all().into_iter().map(|m| m.2).filter(|m| m.at != 0).collect();
            for c in codes {
                let Some((b, ..)) = body(&self.vm.dexes[c.dex], c.at) else { continue };
                let mut pc = 0;
                while pc * 2 < b.len() {
                    if let op @ (0x52..=0x6d) = b[pc * 2] {
                        all.push((c.dex, u16at(b, pc * 2 + 2), matches!(op, 0x59..=0x5f | 0x67..), c, pc));
                    }
                    pc += size(b, pc);
                }
                self.steps += b.len() as u64 / 8;
            }
            let (mut names, mut uses) = (HashMap::new(), Uses::default());
            for (dex, f, write, c, pc) in all {
                let name = names.entry((dex, f)).or_insert_with(|| {
                    let d = &self.vm.dexes[dex];
                    let &(class, kind, name) = d.fields.get(f)?;
                    let (class, name) = (d.type_name(class), format!("{}:{}", d.string(name), d.type_name(kind)));
                    [true, false].iter().find_map(|fixed| self.vm.owner(&class, &name, *fixed).ok()).map(|c| format!("{c}.{name}"))
                });
                if let Some(name) = name {
                    if write {
                        uses.writes.entry(name.clone()).or_default().push((c, pc));
                    } else if uses.reads.get(name).and_then(|r| r.last()).is_none_or(|l| (l.dex, l.idx) != (c.dex, c.idx)) {
                        uses.reads.entry(name.clone()).or_default().push(c);
                    }
                }
            }
            self.uses = Some(uses);
        }
        self.uses.as_ref().unwrap()
    }

    fn is(&self, c: Code, class: &str, name: &str) -> bool {
        let d = &self.vm.dexes[c.dex];
        d.methods.get(c.idx).is_some_and(|m| d.type_name(m.0) == class && d.string(m.2) == name)
    }

    /// does everybody who gets this array from there leave it as it is, and keep it to themselves? deep = there are arrays in it
    fn leaves(&mut self, c: Code, from: From, deep: bool) -> bool {
        let key = (c.dex, c.at, from.clone(), deep);
        if let Some(fine) = self.safe.get(&key) {
            return *fine;
        }
        // one that ends up at itself again: no
        self.safe.insert(key.clone(), false);
        self.deep += 1;
        let fine = self.deep < DEPTH / 2 && self.traces(c, from, deep).is_ok();
        self.deep -= 1;
        self.safe.insert(key, fine);
        fine
    }

    fn traces(&mut self, c: Code, from: From, deep: bool) -> Res<()> {
        if c.at == 0 {
            return Err("native".into());
        }
        if self.safe.len() > 1 << 16 || self.steps > TOTAL {
            return Err("takes too long".into());
        }
        let m = self.map(c)?;
        let mut first = Taint { regs: vec![false; m.regs], last: false };
        if let From::Reg(r) = from {
            *first.regs.get_mut(m.regs - m.ins + r).ok_or("no such register")? = true;
        }
        let mut steps = 0;
        let mut calls: HashSet<(String, String, usize)> = HashSet::new();
        let done = m.walk(first, Taint::join, Taint::clone, &mut steps, |pc, s, _| {
            let unit = |i: usize| u16at(m.b, (pc + i) * 2);
            let (op, aa) = (unit(0) & 0xff, unit(0) >> 8);
            let (a, bb) = (aa & 15, aa >> 4);
            let is = |r: usize| s.regs.get(r).copied().unwrap_or(true);
            let last = std::mem::take(&mut s.last);
            let no = || Err(String::from("somebody else gets it"));
            let new = match op {
                0x07 => is(bb),
                0x08 | 0x09 => is(unit(if op == 8 { 1 } else { 2 })),
                0x0c => last,
                0x1f => is(aa),
                0x11 if is(aa) => return no(),
                0x46 => deep && is(unit(1) & 255),
                0x26 if is(aa) => return no(),
                0x4b..=0x51 if is(unit(1) & 255) || op == 0x4d && is(aa) => return no(),
                0x5b if is(a) => return no(),
                0x69 if is(aa) => {
                    // that's how it got into the field
                    if !matches!(from, From::Call(_)) {
                        return no();
                    }
                    false
                }
                0x24 if [unit(2) & 15, unit(2) >> 4 & 15, unit(2) >> 8 & 15, unit(2) >> 12, a][..bb.min(5)].iter().any(|r| is(*r)) => return no(),
                0x25 if (0..aa).any(|i| is(unit(2) + i)) => return no(),
                0xfa..=0xfd if s.regs.contains(&true) => return no(),
                0x54 | 0x62 => match &from {
                    From::Field(f) => {
                        let d = &self.vm.dexes[c.dex];
                        let &(class, kind, name) = d.fields.get(unit(1)).ok_or("no such field")?;
                        let (class, name) = (d.type_name(class), format!("{}:{}", d.string(name), d.type_name(kind)));
                        f.ends_with(&name) && self.vm.owner(&class, &name, op == 0x62).is_ok_and(|c| format!("{c}.{name}") == *f)
                    }
                    _ => false,
                },
                0x6e..=0x72 | 0x74..=0x78 => {
                    let f = Frame { dex: c.dex, idx: c.idx, regs: vec![], last: None, pc };
                    let (class, name, sig, regs) = self.vm.args(&f, m.b);
                    let fixed = matches!(op, 0x71 | 0x77);
                    let kinds = takes(&sig);
                    for (i, _) in regs.iter().enumerate().filter(|(_, r)| is(**r)) {
                        let looks = !deep && (LOOKS.contains(&(&class, &name, i)) || class.starts_with('[') && name == "clone") || matches!((&class[..], &name[..]), ("Ljava/lang/String;", "<init>" | "valueOf")) && kinds.first() == Some(&"[C");
                        if looks {
                            continue;
                        }
                        if !fixed && !matches!(op, 0x70 | 0x76) || !self.vm.list.contains_key(&class) {
                            return no();
                        }
                        // its own number for that register. a long takes two
                        let r = !fixed as usize + kinds.iter().take(i - (!fixed as usize).min(i)).map(|k| 1 + matches!(*k, "J" | "D") as usize).sum::<usize>();
                        calls.insert((class.clone(), format!("{name}{sig}"), if !fixed && i == 0 { 0 } else { r }));
                    }
                    s.last = from == From::Call(pc);
                    return Ok(());
                }
                _ => false,
            };
            if let Some((r, wide)) = fills(op, aa, unit(1))? {
                *s.regs.get_mut(r).ok_or("no such register")? = new;
                if wide {
                    *s.regs.get_mut(r + 1).ok_or("no such register")? = false;
                }
            }
            Ok(())
        });
        self.steps += steps;
        done?;
        for (class, me, r) in calls {
            let (_, to) = self.method(&class, &me).ok_or("who's that?")?;
            if !self.leaves(to, From::Reg(r), deep) {
                return Err("somebody changes it".into());
            }
        }
        Ok(())
    }

    /// nobody but its own class puts something else in there. Some(false) = one method does, but it's the same every time
    fn steady(&mut self, field: &str, fixed: bool) -> Option<bool> {
        let key = (field.to_string(), fixed);
        if !self.sure.contains_key(&key) {
            let sure = self.writers(field, fixed);
            self.sure.insert(key.clone(), sure);
        }
        self.sure[&key]
    }

    fn writers(&mut self, field: &str, fixed: bool) -> Option<bool> {
        let class = field.split_once(".").map(|x| x.0)?.to_string();
        let writes = self.uses().writes.get(field).cloned().unwrap_or_default();
        if !fixed {
            // only when it gets made, and only its own
            return writes.into_iter().all(|(c, pc)| self.is(c, &class, "<init>") && self.map(c).is_ok_and(|m| {
                let me = m.regs - m.ins;
                let mut at = 0;
                while at * 2 < m.b.len() {
                    let w = u16at(m.b, at * 2);
                    if fills(w & 0xff, w >> 8, u16at(m.b, at * 2 + 2)).map_or(true, |f| f.is_some_and(|(r, wide)| r == me || wide && r + 1 == me)) {
                        return false;
                    }
                    at += size(m.b, at);
                }
                m.b[pc * 2 + 1] as usize >> 4 == me
            })).then_some(true);
        }
        let others: Vec<(Code, usize)> = writes.into_iter().filter(|w| !self.is(w.0, &class, "<clinit>")).collect();
        let [(c, pc)] = others[..] else { return others.is_empty().then_some(true) };
        // makes it the first time somebody needs it
        let mut what = None;
        self.follow(c, &mut |at, s, b| if at == pc { what = Some(s.regs.get(b[at * 2 + 1] as usize).cloned().flatten()) }).ok()?;
        match what?? {
            K::Num(_) | K::Long(_) | K::Text(_) => Some(false),
            K::Made(at) => self.leaves(c, From::Call(at), true).then_some(false),
            _ => None,
        }
    }

    /// everybody who gets an array out of that field only looks at it
    fn left_alone(&mut self, field: &str) -> bool {
        if let Some(fine) = self.fields.get(field) {
            return *fine;
        }
        let Some((class, name)) = field.split_once('.') else { return false };
        let kind = name.rsplit(':').next().unwrap_or("");
        // texts can't be changed, anything else in there can
        let deep = !matches!(kind.as_bytes(), [b'[', k] if *k != b'[') && kind != "[Ljava/lang/String;";
        let class = class.to_string();
        let reads = self.uses().reads.get(field).cloned().unwrap_or_default();
        let fine = reads.into_iter().all(|c| self.is(c, &class, "<clinit>") || self.leaves(c, From::Field(field.into()), deep));
        self.fields.insert(field.into(), fine);
        fine
    }

    /// would a phone say the same, whenever and however often somebody asks?
    fn certain(&mut self, seen: &Seen) -> bool {
        if seen.lost {
            return false;
        }
        let mut from: HashSet<String> = seen.arrays.values().flatten().cloned().collect();
        if !seen.arrays.is_empty() {
            // the same array can be in other places too
            let ours = |v: &V| matches!(v, O(i) if seen.arrays.contains_key(i));
            from.extend(self.vm.statics.iter().filter(|(_, v)| ours(v)).map(|(k, _)| k.clone()));
            for (i, o) in self.vm.heap.iter().enumerate() {
                match o {
                    Obj::Of(_, all) => from.extend(all.iter().filter(|(_, v)| ours(v)).map(|(k, _)| k.clone())),
                    Obj::Array(b'L', all) if !seen.arrays.contains_key(&i) && all.iter().any(ours) => return false,
                    _ => {}
                }
            }
        }
        // from here on the machine can be busy with other questions
        let mut late = 0;
        // empty, and nothing in the java code ever changes that. then it's native code or something else we can't see
        if seen.blank.iter().any(|f| !self.uses().writes.contains_key(f)) {
            return false;
        }
        for f in &seen.statics {
            match self.steady(f, true) {
                Some(true) => {}
                // only when we saw it happen, and there's nothing else it could be waiting for
                Some(false) if seen.wrote.contains(f) && late == 0 => late += 1,
                _ => return false,
            }
        }
        if !seen.inner.iter().all(|f| self.steady(f, false).is_some()) {
            return false;
        }
        from.iter().all(|f| self.left_alone(f))
    }

    /// what the app's own method says to that, when it's certain
    fn ask(&mut self, who: &Who, args: Vec<Val>) -> Option<Rc<[u16]>> {
        let key = (who.clone(), args);
        if let Some(t) = self.known.get(&key) {
            return t.clone().map(|t| t.0);
        }
        // it can need its own answer to get there
        self.known.insert(key.clone(), None);
        if self.deep >= 8 {
            return None;
        }
        let args = &key.1;
        self.vm.fresh(STEPS);
        self.vm.seen = Some(Seen::default());
        let mut once = || {
            self.vm.steps = 0;
            let v = args.iter().map(|a| self.vm.take(a)).collect::<Res<Vec<_>>>().and_then(|a| self.vm.invoke(&who.0, &who.1, &who.2, a, How::Static, 0));
            self.steps += self.vm.steps;
            match self.vm.give(v?, "L") { Ok(Val::Text(t)) => Ok(t), _ => Err(String::from("not a text")) }
        };
        let both = once().and_then(|a| Ok((a, once()?)));
        let seen = self.vm.seen.take().unwrap_or_default();
        self.deep += 1;
        let t: Option<Rc<[u16]>> = both.ok().filter(|(a, b)| a == b && self.certain(&seen)).map(|t| t.0.into());
        self.deep -= 1;
        self.known.insert(key, t.clone().map(|t| { let plain = seen.texts.contains(&t[..]); (t, plain) }));
        t
    }

    /// goes through a method with what's known, and says at every instruction what that is
    fn follow(&mut self, c: Code, each: &mut dyn FnMut(usize, &Known, &[u8])) -> Res<()> {
        let m = self.map(c)?;
        let mut steps = 0;
        let done = m.walk(Known::new(m.regs), Known::join, |s| Known::new(s.regs.len()), &mut steps, |pc, s, last| {
            if last {
                each(pc, s, m.b);
            }
            self.one(c, m.b, pc, s)
        });
        self.steps += steps;
        if self.steps > TOTAL { Err("takes too long".into()) } else { done }
    }

    fn one(&mut self, c: Code, b: &[u8], pc: usize, s: &mut Known) -> Res<()> {
        let unit = |i: usize| u16at(b, (pc + i) * 2);
        let (op, aa) = (unit(0) & 0xff, unit(0) >> 8);
        let (a, bb) = (aa & 15, aa >> 4);
        let short = |i: usize| unit(i) as u16 as i16 as i64;
        let word = |i: usize| (unit(i) | unit(i + 1) << 16) as u32 as i32 as i64;
        let last = s.last.take();
        let reg = |s: &Known, r: usize| s.regs.get(r).cloned().flatten();
        let kind = |i: usize| self.vm.dexes[c.dex].type_name(i);
        let new = match op {
            0x01 | 0x04 | 0x07 => reg(s, bb),
            0x02 | 0x05 | 0x08 => reg(s, unit(1)),
            0x03 | 0x06 | 0x09 => reg(s, unit(2)),
            0x0a..=0x0c => last,
            0x12 => Some(K::Num((bb as i64) << 60 >> 60)),
            0x13 => Some(K::Num(short(1))),
            0x14 => Some(K::Num(word(1))),
            0x15 => Some(K::Num(short(1) << 16)),
            0x16 => Some(K::Long(short(1))),
            0x17 => Some(K::Long(word(1))),
            0x18 => Some(K::Long((0..4).fold(0u64, |v, i| v | (unit(i + 1) as u64) << (16 * i)) as i64)),
            0x19 => Some(K::Long(short(1) << 48)),
            0x1a | 0x1b => self.vm.dexes[c.dex].strings.get(if op == 0x1a { unit(1) } else { word(1) as u32 as usize }).and_then(|t| units(t)).map(|t| K::Text(t.into())),
            0x1f => reg(s, aa),
            0x1c | 0x22 => Some(K::Other),
            0x21 => match reg(s, bb) { Some(K::List(p)) => s.lists.get(&p).map(|l| K::Num(l.1.len() as i64)), _ => None },
            0x23 => match (s.num(bb), kind(unit(1)).as_bytes()) {
                (Some(n @ 0..=0xffff), [b'[', k]) => s.list(pc, *k, vec![0; n as usize]),
                _ => Some(K::Other),
            },
            0x24 | 0x25 => {
                let regs: Vec<usize> = if op == 0x25 { (0..aa).map(|i| unit(2) + i).collect() } else { let w = unit(2); [w & 15, w >> 4 & 15, w >> 8 & 15, w >> 12, a][..bb.min(5)].to_vec() };
                let all: Option<Vec<i64>> = regs.iter().map(|r| s.num(*r)).collect();
                s.last = match (all, kind(unit(1)).as_bytes()) {
                    (Some(all), [b'[', k]) => s.list(pc, *k, all),
                    _ => { regs.into_iter().for_each(|r| s.lose(r)); Some(K::Other) }
                };
                return Ok(());
            }
            0x26 => {
                let Some(K::List(p)) = reg(s, aa) else { s.lose(aa); return Ok(()) };
                if let Some((k, all)) = s.lists.get_mut(&p) {
                    let from = usize::try_from(pc as i64 + word(1)).ok().and_then(|at| b.get(at.checked_mul(2)?..)).ok_or("data nowhere")?;
                    let (size, n) = (u16at(from, 2), u32at(from, 4) as usize);
                    let raw = from.get(8..).filter(|r| u16at(from, 0) == 0x300 && matches!(size, 1 | 2 | 4 | 8) && n <= r.len() / size && n <= all.len()).ok_or("broken data")?;
                    let all = Rc::make_mut(all);
                    for (t, r) in all.iter_mut().zip(raw.chunks_exact(size).take(n)) {
                        let v = r.iter().rev().fold(0u64, |a, b| a << 8 | *b as u64);
                        *t = fit(*k, ((v << (64 - 8 * size)) as i64) >> (64 - 8 * size));
                    }
                }
                return Ok(());
            }
            0x31 => s.long(unit(1) & 255).zip(s.long(unit(1) >> 8)).map(|(a, b)| K::Num(a.cmp(&b) as i64)),
            0x44..=0x4a => match (reg(s, unit(1) & 255), s.num(unit(1) >> 8)) {
                (Some(K::List(p)), Some(i)) => s.lists.get(&p).and_then(|l| l.1.get(usize::try_from(i).ok()?)).map(|n| if op == 0x45 { K::Long(*n) } else { K::Num(*n) }),
                _ => None,
            },
            0x4b..=0x51 => {
                if op == 0x4d {
                    s.lose(aa);
                }
                let v = if op == 0x4c { s.long(aa) } else { s.num(aa) };
                match (reg(s, unit(1) & 255), s.num(unit(1) >> 8), v) {
                    (Some(K::List(p)), Some(i), Some(v)) => match s.lists.get_mut(&p) {
                        Some((k, all)) if usize::try_from(i).is_ok_and(|i| i < all.len()) => {
                            self.steps += if Rc::strong_count(all) > 1 { all.len() as u64 / 16 } else { 0 };
                            let k = *k;
                            Rc::make_mut(all)[i as usize] = fit(k, v);
                        }
                        _ => drop(s.lists.remove(&p)),
                    },
                    _ => s.lose(unit(1) & 255),
                }
                return Ok(());
            }
            0x5b => { s.lose(a); return Ok(()) }
            0x69 => { s.lose(aa); return Ok(()) }
            0x6e..=0x72 | 0x74..=0x78 => {
                let f = Frame { dex: c.dex, idx: c.idx, regs: vec![], last: None, pc };
                let (class, name, sig, regs) = self.vm.args(&f, b);
                let fixed = matches!(op, 0x71 | 0x77);
                let kinds: Vec<&str> = if fixed { None } else { Some(&class[..]) }.into_iter().chain(takes(&sig)).collect();
                let vals: Option<Vec<Val>> = regs.iter().zip(&kinds).map(|(r, k)| s.give(*r, k)).collect();
                // the same array twice isn't two arrays
                let lists: Vec<K> = regs.iter().filter_map(|r| reg(s, *r)).filter(|k| matches!(k, K::List(_))).collect();
                let vals = vals.filter(|v| v.len() == kinds.len() && lists.iter().enumerate().all(|(i, l)| !lists[..i].contains(l)));
                for (r, k) in regs.iter().zip(&kinds) {
                    if k.starts_with(['L', '[']) && *k != "Ljava/lang/String;" && (fixed || *r != regs[0] || k.starts_with('[') || *k == "Ljava/lang/Object;") {
                        s.lose(*r);
                    }
                }
                s.last = match vals {
                    Some(vals) if fixed && self.ours(&class, &format!("{name}{sig}")) => self.ask(&(class, name, sig), vals).map(K::Text).or(Some(K::Made(pc))),
                    Some(_) => Some(K::Made(pc)),
                    None => None,
                };
                return Ok(());
            }
            0xfa..=0xfd => { s.lists.clear(); return Ok(()) }
            0x7b => s.num(bb).map(|n| K::Num((n as i32).wrapping_neg() as i64)),
            0x7c => s.num(bb).map(|n| K::Num(!n)),
            0x7d => s.long(bb).map(|n| K::Long(n.wrapping_neg())),
            0x7e => s.long(bb).map(|n| K::Long(!n)),
            0x81 => s.num(bb).map(K::Long),
            0x84 => s.long(bb).map(|n| K::Num(fit(b'I', n))),
            0x8d..=0x8f => s.num(bb).map(|n| K::Num(fit(b"BCS"[op - 0x8d], n))),
            0x90..=0x9a => s.num(unit(1) & 255).zip(s.num(unit(1) >> 8)).and_then(|(a, b)| int(op - 0x90, a, b).ok()).map(K::Num),
            0xb0..=0xba => s.num(a).zip(s.num(bb)).and_then(|(a, b)| int(op - 0xb0, a, b).ok()).map(K::Num),
            // the number of bits to move by is always a small one
            0x9b..=0xa5 => s.long(unit(1) & 255).zip(if op > 0xa2 { s.num(unit(1) >> 8) } else { s.long(unit(1) >> 8) }).and_then(|(a, b)| long(op - 0x9b, a, b).ok()).map(K::Long),
            0xbb..=0xc5 => s.long(a).zip(if op > 0xc2 { s.num(bb) } else { s.long(bb) }).and_then(|(a, b)| long(op - 0xbb, a, b).ok()).map(K::Long),
            0xd1 => s.num(bb).and_then(|n| int(1, short(1), n).ok()).map(K::Num),
            0xd9 => s.num(unit(1) & 255).and_then(|n| int(1, short(1) >> 8, n).ok()).map(K::Num),
            0xd0..=0xd7 => s.num(bb).and_then(|n| int(op - 0xd0, n, short(1)).ok()).map(K::Num),
            0xd8..=0xe2 => s.num(unit(1) & 255).and_then(|n| int(op - 0xd8, n, short(1) >> 8).ok()).map(K::Num),
            _ => None,
        };
        if let Some((r, wide)) = fills(op, aa, unit(1))? {
            // half of one of those
            let new = new.filter(|n| wide == matches!(n, K::Long(_)));
            s.set(r, wide, new)?;
        }
        Ok(())
    }

    /// one of the app's own, and it gives back a text
    fn ours(&mut self, class: &str, me: &str) -> bool {
        me.ends_with(")Ljava/lang/String;") && self.vm.list.contains_key(class) && self.method(class, me).is_some_and(|(_, m)| m.at != 0 && m.flags & STATIC != 0)
    }
}

/// nothing broken in there, nothing that messes up a line
fn reads(t: &[u16]) -> Option<String> {
    String::from_utf16(t).ok().filter(|s| !s.is_empty() && !s.chars().any(|c| c == '\u{fffd}' || c.is_control() && !matches!(c, '\t' | '\n')))
}

impl App {
    /// every scrambled text it's sure about. false = it ran out of time and there could be more
    pub fn hidden(&self) -> (Texts, bool) {
        let mut out: Texts = vec![HashMap::new(); self.dexes.len()];
        let mut h = Hidden { vm: Vm::new(&self.dexes), uses: None, known: HashMap::new(), safe: HashMap::new(), fields: HashMap::new(), sure: HashMap::new(), steps: 0, deep: 0 };
        let names = Vm::new(&self.dexes);
        // which methods are worth asking, in every .dex
        let mut asks: Vec<HashSet<usize>> = vec![];
        for i in 0..h.vm.dexes.len() {
            let all: Vec<(usize, String, String)> = (0..h.vm.dexes[i].methods.len()).filter_map(|m| {
                let d = &h.vm.dexes[i];
                let &(class, proto, name) = &d.methods[m];
                let sig = d.proto(proto);
                sig.ends_with(")Ljava/lang/String;").then(|| (m, d.type_name(class), d.string(name) + &sig))
            }).collect();
            asks.push(all.into_iter().filter(|(_, class, me)| h.ours(class, me)).map(|m| m.0).collect());
        }
        let codes: Vec<Code> = h.vm.all().into_iter().map(|m| m.2).filter(|m| m.at != 0).collect();
        let n = codes.len();
        for (i, c) in codes.into_iter().enumerate() {
            if i % 256 == 0 {
                crate::also(format_args!("looking for scrambled texts, method {i} of {n}"));
            }
            if !calls(&h.vm.dexes[c.dex], c.at).iter().any(|m| asks[c.dex].contains(m)) {
                continue;
            }
            let mut found: Vec<(usize, Who, Vec<Val>)> = vec![];
            let (dex, ids) = (c.dex, &asks[c.dex]);
            let done = h.follow(c, &mut |pc, s, b| {
                if matches!(b[pc * 2], 0x71 | 0x77) && ids.contains(&u16at(b, pc * 2 + 2)) {
                    let (class, name, sig, regs) = names.args(&Frame { dex, idx: c.idx, regs: vec![], last: None, pc }, b);
                    if let Some(vals) = regs.iter().zip(takes(&sig)).map(|(r, k)| s.give(*r, k)).collect() {
                        found.push((pc, (class, name, sig), vals));
                    }
                }
            });
            if h.steps > TOTAL {
                return (out, false);
            }
            if done.is_err() {
                continue;
            }
            for (pc, who, vals) in found {
                let key = (who, vals);
                let Some((t, plain)) = h.known.get(&key).cloned().flatten() else { continue };
                // what already stands there in plain sight isn't news
                if key.1.iter().any(|v| matches!(v, Val::Text(x) if x[..] == t[..])) || plain {
                    continue;
                }
                if let Some(t) = reads(&t) {
                    out[dex].insert((c.at, pc), t);
                }
            }
        }
        (out, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// every text it finds, in the order they stand in the file
    fn all(dexes: Vec<Vec<u8>>) -> Vec<(String, String)> {
        let a = App::new(dexes);
        let (texts, done) = a.hidden();
        assert!(done);
        let mut out = vec![];
        for (d, texts) in a.dexes.iter().zip(texts) {
            let d = Dex::read(d).unwrap();
            for at in d.class_defs() {
                d.members(at, &mut |_, idx, _, code| {
                    let mut here: Vec<_> = texts.iter().filter(|(k, _)| k.0 == code).collect();
                    here.sort();
                    out.extend(here.into_iter().map(|(_, t)| (d.string(d.methods[idx].2), t.clone())));
                });
            }
        }
        out
    }

    #[test]
    fn finds_what_java_hides() {
        let mut got = all(vec![include_bytes!("../../tests/fake/java/hidden.dex").to_vec()]);
        got.sort_by(|a, b| a.0.cmp(&b.0));
        let want = [
            ("after", "after an if"), ("bytes", "SELECT * FROM users"), ("fixed", "from a steady list"), ("fog", "api.example.com/v2"), ("later", "only after the key is made"),
            ("number", "hidden in a table"), ("number", "grüße 🎮 日本"), ("number", "https://example.com/login"), ("same", "in a loop"), ("twice", "HRkGTgUPEAsbHQ=="), ("twice", "two layers"),
        ];
        assert_eq!(got.iter().map(|(a, b)| (&a[..], &b[..])).collect::<Vec<_>>(), want);
    }

    /// one folder each: smali, and `want.txt` with a reason and then what has to come out
    #[test]
    fn doesnt_fall_for_traps() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fake/traps");
        let (mut n, mut bad) = (0, vec![]);
        for e in std::fs::read_dir(dir).unwrap() {
            let dir = e.unwrap().path();
            // windows can't have files with these names, and then nobody there gets the repo at all
            let name = dir.file_name().unwrap().to_string_lossy().into_owned();
            assert!(!["nul", "con", "aux", "prn"].contains(&&name[..]), "{name}");
            let mut files: Vec<(String, String)> = std::fs::read_dir(&dir).unwrap().map(|f| f.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "smali")).map(|p| (p.display().to_string(), std::fs::read_to_string(p).unwrap())).collect();
            files.sort();
            let want = std::fs::read_to_string(dir.join("want.txt")).unwrap();
            let got: Vec<String> = all(vec![crate::asm::read(&files, 35).unwrap()]).into_iter().map(|t| t.1).collect();
            if got != want.lines().skip(1).collect::<Vec<_>>() {
                bad.push(format!("{}: {got:?}, but {want}", dir.file_name().unwrap().display()));
            }
            n += 1;
        }
        assert!(bad.is_empty() && n > 30, "{}", bad.join("\n"));
    }

    #[test]
    fn survives_broken_code() {
        const DEX: &[u8] = include_bytes!("../../tests/fake/java/hidden.dex");
        let mut rng = 11u64;
        let mut next = |n: usize| { rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (rng >> 33) as usize % n };
        let (begin, mut worst, mut n) = (std::time::Instant::now(), 0, 0);
        while begin.elapsed().as_secs() < 12 && n < 4000 {
            let mut b = DEX.to_vec();
            for _ in 0..1 + n % 6 {
                let at = if next(3) == 0 { next(b.len()) } else { 0x100 + next(b.len() / 2) };
                b[at] = next(256) as u8;
            }
            let one = std::time::Instant::now();
            let a = App::new(vec![b]);
            for (d, t) in a.dexes.iter().zip(a.hidden().0) {
                let _ = Dex::read(d).unwrap().listing(&t);
            }
            worst = worst.max(one.elapsed().as_millis());
            assert!(worst < 20_000, "number {n} takes forever");
            n += 1;
        }
        println!("{n} broken ones, {worst} ms for the slowest");
    }
}
