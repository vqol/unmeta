//! the chip moves two or three numbers at once, and then ghidra only sees a lot of bytes: `v._0_64_ = ZEXT3664(CONCAT432(y, ZEXT432(x)))`.
//! this works out which bytes are which number, and every number gets a variable of its own. a variable where that's not clear for every
//! single byte somebody looks at stays how it is
use super::*;
use std::collections::BTreeSet;

/// "432" -> 4 and 32. None = could be read in two ways
pub(super) fn widths(n: &str, grows: bool) -> Option<(u32, u32)> {
    const ALL: [u32; 24] = [1, 2, 3, 4, 5, 6, 7, 8, 12, 16, 20, 24, 28, 32, 36, 40, 48, 64, 68, 72, 96, 100, 128, 132];
    let mut all = (1..n.len()).filter_map(|i| Some((n.get(..i)?.parse().ok()?, n.get(i..)?.parse().ok()?))).filter(|(a, b)| ALL.contains(a) && ALL.contains(b) && (!grows || a < b));
    all.next().filter(|_| all.next().is_none())
}

/// `_8_4_` -> from 8, 4 of them
pub(super) fn range(f: &str) -> Option<(u32, u32)> {
    let (a, n) = f.strip_prefix('_')?.strip_suffix('_')?.split_once('_')?;
    Some((a.parse().ok()?, n.parse().ok()?)).filter(|(a, n): &(u32, u32)| *a < 4096 && *n < 4096)
}

pub(super) fn wide(k: &str) -> Option<u32> {
    Some(match k {
        "float" | "int" | "uint" | "undefined4" => 4,
        "double" | "long" | "ulong" | "undefined8" => 8,
        "short" | "ushort" | "undefined2" => 2,
        "bool" | "byte" | "sbyte" | "undefined1" | "undefined" => 1,
        k if k.ends_with('*') => 8,
        _ => return None,
    })
}

fn bx(x: X) -> Box<X> {
    Box::new(x)
}

/// always gives the same, and nothing happens
fn pure(x: &X) -> bool {
    let mut fine = true;
    each_x(x, &mut |x| fine &= match x {
        X::Call(f, _) => name(f).is_some_and(|f| ["ZEXT", "SEXT", "CONCAT", "NEON_", "SQRT", "ABS", "SUB", BITS].iter().any(|p| f.starts_with(p))),
        X::Un("++" | "--", _) | X::Post(..) => false,
        X::Bin(o, ..) => power(o) != 1,
        _ => true,
    });
    fine
}

/// somebody looked at a number's bytes as if it's an int
const BITS: &str = "bits_of";
/// in front of a variable that gets something new
const PUT: &str = "put ";

struct Cut<'w, 'a> {
    w: &'w mut Work<'a>,
    all: &'w HashSet<String>,
    /// which bytes of each somebody wants
    lanes: HashMap<String, BTreeSet<(u32, u32)>>,
    /// somebody used it as a float
    floats: HashSet<String>,
    bad: HashSet<String>,
}

fn lane(v: &str, at: u32, len: u32) -> String {
    // ghidra's own names for these start with something that says nobody knows what it is, so v goes last
    format!("at{at}{}_{v}", if len == 4 { "" } else { "_8" })
}

impl Cut<'_, '_> {
    fn want(&mut self, v: &str, at: u32, len: u32) -> Option<X> {
        if len != 4 && len != 8 {
            return None;
        }
        let all = self.lanes.entry(v.into()).or_default();
        if all.iter().any(|(a, n)| (*a, *n) != (at, len) && *a < at + len && at < a + n) {
            return None;
        }
        all.insert((at, len));
        Some(X::Name(lane(v, at, len)))
    }

    fn is(&self, x: &X) -> bool {
        name(x).is_some_and(|v| self.all.contains(v))
    }

    fn kind(&self, x: &X) -> Option<String> {
        match x {
            X::Num(n) if n.contains('.') => Some("float".into()),
            X::Un("-", a) => self.kind(a),
            X::Bin("+" | "-" | "*" | "/", a, b) => match (self.kind(a), self.kind(b)) {
                (Some(a), Some(b)) if a != b => None,
                (Some(k), _) | (None, Some(k)) => Some(k),
                _ => None,
            },
            X::If(_, a, b) => self.kind(a).or_else(|| self.kind(b)),
            X::Call(f, _) if matches!(name(f), Some("NEON_fmadd" | "NEON_fmsub" | "NEON_fnmsub" | "SQRT" | "ABS")) => Some("float".into()),
            x => self.w.kind(x),
        }
    }

    fn width(&self, x: &X) -> Option<u32> {
        match x {
            X::Call(f, _) if name(f).is_some_and(|f| f.starts_with("ZEXT")) => widths(&name(f)?[4..], true).map(|w| w.1),
            X::Call(f, _) if name(f).is_some_and(|f| f.starts_with("CONCAT")) => widths(&name(f)?[6..], false).map(|w| w.0 + w.1),
            X::Dot(_, f) if range(f).is_some() => range(f).map(|r| r.1),
            X::Bin(">>" | "<<", a, _) => self.width(a),
            x => wide(&self.kind(x)?),
        }
    }

    /// the field of a struct that starts there. big = the way it sits in registers, 32 apart
    fn field(&self, v: &X, at: u32, len: u32, big: bool) -> Option<X> {
        let k = id(&self.kind(v)?, "T_")?;
        let f = if big {
            let all = self.w.n.parts(k)?;
            if at % 32 != 0 || !(2..=4).contains(&all.len()) || !all.iter().all(|f| self.w.n.field(*f).is_some_and(|f| f.1 == "f")) {
                return None;
            }
            *all.get(at as usize / 32)?
        } else {
            self.w.n.field_at(k, at + 16).filter(|f| f.1 == len)?.0
        };
        let l = self.w.n.field(f)?.1;
        (wide(&c_kind(&l)?)? == len).then(|| X::Dot(bx(v.clone()), format!("f_{f}")))
    }

    /// where `&thing.x` and so on points, as 4 bytes further
    fn next(&self, x: &X) -> Option<X> {
        let X::Dot(a, f) = x else { return None };
        let k = self.kind(a)?;
        let k = id(k.trim_end_matches('*'), "T_")?;
        let me = id(f, "f_")?;
        let at = (0..512).map(|i| i * 4).find(|at| self.w.n.field_at(k, at + 16) == Some((me, 4)))?;
        let (g, _) = self.w.n.field_at(k, at + 20).filter(|g| g.1 == 4)?;
        Some(X::Dot(a.clone(), format!("f_{g}")))
    }

    /// `v._8_8_ = w._8_8_; v._0_8_ = w._0_8_;` with nothing left out is `v = w`
    fn wholes(&self, b: &mut Vec<S>) {
        let half = |s: &S| {
            let S::Do(X::Bin("=", to, from)) = s else { return None };
            let (X::Dot(v, f), X::Dot(w, g)) = (&**to, &**from) else { return None };
            name(v).filter(|_| f == g && v != w && quiet(w))?;
            let (k, l) = (id(&self.w.kind(v)?, "T_")?, id(&self.w.kind(w)?, "T_")?);
            Some((k, (**v).clone(), (**w).clone(), f.clone())).filter(|_| k == l)
        };
        // which bytes one of its fields takes
        let place = |k: u32, f: u32| (16..528).find_map(|at| self.w.n.field_at(k, at).filter(|g| g.0 == f).map(|g| (at - 16, g.1)));
        lists(b, &mut |b| {
            let mut i = 0;
            while i < b.len() {
                i += 1;
                let Some((k, v, w, f)) = half(&b[i - 1]) else { continue };
                let mut all = vec![f];
                while let Some((_, _, _, f)) = b.get(i - 1 + all.len()).and_then(half).filter(|h| h.1 == v && h.2 == w) {
                    all.push(f);
                }
                if !all.iter().any(|f| range(f).is_some()) {
                    continue;
                }
                let got: Option<Vec<(u32, u32)>> = all.iter().map(|f| range(f).or_else(|| place(k, id(f, "f_")?))).collect();
                let (Some(got), Some(parts)) = (got, self.w.n.parts(k).filter(|p| !p.is_empty())) else { continue };
                if parts.iter().all(|p| place(k, *p).is_some_and(|(a, n)| (a..a + n).all(|x| got.iter().any(|(a, n)| (*a..a + n).contains(&x))))) {
                    b.splice(i - 1..i - 1 + all.len(), [S::Do(X::Bin("=", bx(v), bx(w)))]);
                }
            }
        });
    }

    /// what's in those bytes of x
    fn take(&mut self, x: &X, at: u32, len: u32) -> Option<X> {
        let zero = || Some(X::Num("0".into()));
        match x {
            X::Name(v) if self.all.contains(v) => self.want(v, at, len),
            X::Dot(v, f) if range(f).is_some() => {
                let (a, n) = range(f)?;
                if at + len > n {
                    return None;
                }
                match name(v) {
                    Some(v) if self.all.contains(v) => self.want(v, a + at, len),
                    _ => self.field(v, a + at, len, n >= 32 || a >= 32),
                }
            }
            X::Call(f, args) => {
                let f = name(f)?;
                match (f.strip_prefix("ZEXT"), f.strip_prefix("CONCAT"), &args[..]) {
                    (Some(n), _, [a]) => {
                        let (from, _) = widths(n, true)?;
                        if at >= from { zero() } else if at + len <= from { self.take(a, at, len) } else { None }
                    }
                    (_, Some(n), [hi, lo]) => {
                        let (_, low) = widths(n, false)?;
                        if at >= low { self.take(hi, at - low, len) } else if at + len <= low { self.take(lo, at, len) } else { None }
                    }
                    _ => (at == 0 && self.kind(x).and_then(|k| wide(&k)) == Some(len)).then(|| x.clone()),
                }
            }
            X::Bin(">>", a, n) if matches!(&**n, X::Num(n) if count(n) == Some(32)) && self.width(bare(a)) == Some(8) => if at + len <= 4 { self.take(a, at + 4, len) } else { None },
            X::Bin("<<", a, n) if matches!(&**n, X::Num(n) if count(n) == Some(64)) => if at >= 8 { self.take(a, at - 8, len) } else if at + len <= 8 { zero() } else { None },
            X::Cast(k, a) => {
                let (to, from) = (wide(k)?, self.width(a));
                let plain = |k: &str| ["uint", "ulong", "long", "undefined4", "undefined8"].contains(&k);
                if plain(k) && from == Some(to) || plain(k) && from == Some(8) && at + len <= to {
                    return self.take(a, at, len);
                }
                if ["ulong", "undefined8"].contains(&&k[..]) && from == Some(4) {
                    let signed = self.kind(a).is_none_or(|k| k == "int");
                    return if at == 0 && len == 4 { self.take(a, 0, 4) } else if at == 4 && !signed { zero() } else { None };
                }
                (at == 0 && to == len).then(|| x.clone())
            }
            X::Num(n) => {
                if n.contains('.') {
                    return (at == 0 && len == 4).then(|| x.clone());
                }
                let n = count(n.trim_end_matches(['U', 'u', 'L', 'l']))?;
                Some(X::Num(match (at, len) { (0, 8) => format!("0x{n:x}"), (0, 4) => format!("0x{:x}", n as u32), (4, 4) => format!("0x{:x}", (n >> 32) as u32), _ => "0".into() }))
            }
            // two fields at once
            X::Un("*", p) => match &**p {
                X::Cast(k, a) if ["undefined8*", "ulong*", "long*"].contains(&&k[..]) && len == 4 => {
                    let X::Un("&", f) = bare_all(a) else { return None };
                    let two = self.next(f)?;
                    Some(if at == 0 { (**f).clone() } else { two }).filter(|_| at == 0 || at == 4)
                }
                _ => (at == 0 && self.width(x) == Some(len)).then(|| x.clone()),
            },
            X::If(c, a, b) => Some(X::If(c.clone(), bx(self.take(a, at, len)?), bx(self.take(b, at, len)?))),
            x => (at == 0 && self.width(x) == Some(len)).then(|| x.clone()),
        }
    }

    /// everybody who only looks at a part
    fn looks(&mut self, b: &mut Vec<S>) {
        change(b, &mut |x| {
            let new = match x {
                X::Dot(v, f) if self.is(v) => match (range(f), name(v)) {
                    (Some((a, n)), Some(v)) => self.want(v, a, n),
                    _ => None,
                },
                X::Cast(k, a) if wide(k) == Some(4) => {
                    let half = match &**a {
                        X::Bin(">>", v, _) => bare(v),
                        a => bare(a),
                    };
                    if !self.is(half) || matches!(&**a, X::Bin("<<", ..)) {
                        return;
                    }
                    self.take(a, 0, 4).map(|x| if k == "float" { self.floats.extend(name(&x).map(String::from)); x } else { X::Call(bx(X::Name(BITS.into())), vec![x]) })
                }
                _ => return,
            };
            if let Some(new) = new {
                *x = new;
            }
        });
    }

    /// `v = all of that` as one line for each number. None = not one of those lines, Err = it is, but it's not clear
    fn split(&mut self, to: &X, e: &X) -> Option<Result<Vec<(X, X)>, ()>> {
        let put = |x: &X| name(x).and_then(|n| n.strip_prefix(PUT)).map(String::from);
        let mut to_lanes = vec![];
        if let Some((v, (from, len))) = match to {
            X::Dot(v, f) => put(v).and_then(|v| Some((v, range(f)?))),
            v => put(v).map(|v| (v, (0, 4096))),
        } {
            for (a, n) in self.lanes.get(&v).cloned().unwrap_or_default() {
                if a >= from && a + n <= from + len {
                    to_lanes.push((X::Name(lane(&v, a, n)), a - from, n));
                } else if a < from + len && from < a + n {
                    return Some(Err(()));
                }
            }
        } else if let X::Dot(v, f) = to {
            let (from, len) = range(f)?;
            let big = len >= 32;
            let step = if big { 32 } else { 4 };
            // the end of a register is room, but only there
            for i in 0..len.div_ceil(step) {
                match self.field(v, from + i * step, 4, big) {
                    Some(f) => to_lanes.push((f, i * step, 4)),
                    None => return Some(Err(())),
                }
            }
        } else if let X::Un("*", p) = to {
            let X::Cast(k, a) = &**p else { return None };
            let X::Un("&", f) = bare_all(a) else { return None };
            if !["undefined8*", "ulong*", "long*"].contains(&&k[..]) {
                return None;
            }
            let Some(two) = self.next(f) else { return Some(Err(())) };
            to_lanes = vec![((**f).clone(), 0, 4), (two, 4, 4)];
        } else {
            return None;
        }
        if !pure(e) {
            return Some(Err(()));
        }
        let mut out = vec![];
        for (to, at, len) in to_lanes {
            let Some(x) = self.take(e, at, len) else { return Some(Err(())) };
            out.push((to, x));
        }
        // the second one could still want what was in the first
        let fine = |l: &[(X, X)]| (0..l.len()).all(|i| l[..i].iter().all(|(to, _)| uses(&[S::Do(l[i].1.clone())], to) == 0));
        if !fine(&out) {
            out.reverse();
            if !fine(&out) {
                return Some(Err(()));
            }
        }
        Some(Ok(out))
    }

    fn named(&self, x: &X, bad: &mut HashSet<String>) {
        each_x(x, &mut |x| if let X::Name(n) = x {
            let n = n.strip_prefix(PUT).unwrap_or(n);
            if self.all.contains(n) {
                bad.insert(n.into());
            }
        });
    }

    fn run(&mut self, b: &mut Vec<S>) {
        lists(b, &mut |b| for s in b.iter_mut() {
            let S::Do(X::Bin("=", to, _)) = s else { continue };
            let v = match &mut **to { X::Dot(v, f) if range(f).is_some() => &mut **v, v => v };
            if let X::Name(n) = v {
                if self.all.contains(n) {
                    *n = format!("{PUT}{n}");
                }
            }
        });
        self.looks(b);
        // one that wants a part of another one makes that one want it too
        loop {
            let before: usize = self.lanes.values().map(|l| l.len()).sum();
            let mut lines = vec![];
            lists_ref(b, &mut |s| if let S::Do(X::Bin("=", to, e)) = s { lines.push((to.clone(), e.clone())) });
            for (to, e) in &lines {
                if let Some(Err(())) = self.split(to, e) {
                    let mut bad = HashSet::new();
                    self.named(to, &mut bad);
                    self.named(e, &mut bad);
                    self.bad.extend(bad);
                }
            }
            if !self.bad.is_empty() {
                return;
            }
            if self.lanes.values().map(|l| l.len()).sum::<usize>() == before {
                break;
            }
        }
        let mut new: Vec<(X, X)> = vec![];
        lists(b, &mut |b| {
            let mut i = 0;
            while i < b.len() {
                i += 1;
                let S::Do(X::Bin("=", to, e)) = &b[i - 1] else { continue };
                let Some(Ok(lines)) = self.split(to, e) else { continue };
                new.extend(lines.iter().cloned());
                let n = lines.len();
                b.splice(i - 1..i, lines.into_iter().map(|(to, x)| S::Do(X::Bin("=", bx(to), bx(x)))));
                i = i - 1 + n;
            }
        });
        // whoever is still in there got used in a way this doesn't know
        let mut bad = HashSet::new();
        each(b, &mut |x| if let X::Name(n) = x {
            let n = n.strip_prefix(PUT).unwrap_or(n);
            if self.all.contains(n) {
                bad.insert(n.to_string());
            }
        });
        // when it's always the same number, where that goes says what it is
        let mut goes = vec![];
        each(b, &mut |x| if let X::Bin("=", to, x) = x { if let X::Name(l) = &**x { goes.push((l.clone(), self.kind(to))) } });
        self.floats.extend(goes.into_iter().filter(|g| g.1.as_deref() == Some("float")).map(|g| g.0));
        // what kind of number is it?
        let mut left: Vec<(String, String)> = self.lanes.iter().flat_map(|(v, l)| l.iter().map(move |(a, n)| (v.clone(), lane(v, *a, *n)))).collect();
        loop {
            let before = left.len();
            left.retain(|(v, l)| {
                let me = X::Name(l.clone());
                let from: Vec<&X> = new.iter().filter(|(to, _)| *to == me).map(|(_, x)| x).filter(|x| !matches!(x, X::Num(n) if !n.contains('.'))).collect();
                let kinds: Vec<Option<String>> = from.iter().map(|x| if matches!(x, X::Num(_)) { Some("float".into()) } else { self.kind(x) }).collect();
                // the ones that aren't clear yet are maybe after another round
                let known: Vec<&String> = kinds.iter().flatten().collect();
                let k = match &known[..] {
                    [] if from.is_empty() => if self.floats.contains(l) { "float".to_string() } else { "int".into() },
                    [] => return true,
                    [k, rest @ ..] if rest.iter().all(|r| r == k) => k.to_string(),
                    _ => {
                        bad.insert(v.clone());
                        return false;
                    }
                };
                if wide(&k).is_none() || k.starts_with("undefined") || self.floats.contains(l) && k != "float" {
                    bad.insert(v.clone());
                    return false;
                }
                self.w.kinds.insert(l.clone(), k);
                false
            });
            if left.len() == before {
                break;
            }
        }
        bad.extend(left.into_iter().map(|l| l.0));
        // and does everybody agree with that?
        for (to, x) in &new {
            let (a, b) = (self.kind(to), if matches!(x, X::Num(_)) { None } else { self.kind(x) });
            if b.is_some() && a != b || b.is_none() && !matches!(x, X::Num(_)) {
                self.named(x, &mut bad);
                for (v, l) in &self.lanes {
                    if l.iter().any(|(a, n)| { let me = X::Name(lane(v, *a, *n)); *to == me || uses(&[S::Do(x.clone())], &me) > 0 }) {
                        bad.insert(v.clone());
                    }
                }
            }
        }
        change(b, &mut |x| match x {
            X::Cast(k, a) if k == "float" => if let X::Call(f, args) = &**a {
                if name(f) == Some(BITS) && self.kind(&args[0]).as_deref() == Some("float") {
                    *x = args[0].clone();
                }
            },
            X::Bin("=", to, n) if matches!(**n, X::Num(_)) && self.kind(to).as_deref() == Some("float") => if let X::Num(t) = &**n {
                if let Some(v) = count(t).filter(|_| !t.contains('.')) {
                    let v = f32::from_bits(v as u32);
                    if v.is_finite() {
                        **n = X::Num(format!("{v:?}"));
                    }
                }
            },
            _ => {}
        });
        change(b, &mut |x| if let X::Call(f, args) = x {
            if name(f) == Some(BITS) {
                let a = args[0].clone();
                if self.kind(&a).as_deref() == Some("float") {
                    for (v, l) in &self.lanes {
                        if l.iter().any(|(at, n)| name(&a) == Some(&lane(v, *at, *n))) {
                            bad.insert(v.clone());
                        }
                    }
                }
                *x = a;
            }
        });
        self.bad = bad;
    }
}

impl Work<'_> {
    pub(super) fn pieces(&mut self, b: &mut Vec<S>) {
        let none = HashSet::new();
        Cut { w: self, all: &none, lanes: HashMap::new(), floats: HashSet::new(), bad: HashSet::new() }.wholes(b);
        // all of it is 0
        change(b, &mut |x| if let X::Bin("=", v, to) = x {
            let empty = matches!(&**to, X::Call(f, args) if name(f).is_some_and(|f| f.starts_with("ZEXT")) && zero(&args[0]));
            if empty && self.kind(v).and_then(|k| id(&k, "T_")).is_some_and(|k| self.n.is_struct(k)) {
                **to = X::Name("default".into());
            }
        });
        // things on the stack can belong to what's next to them
        let mut all: HashSet<String> = self.kinds.iter().filter(|(v, k)| (k.starts_with("undefined[") || *k == "undefined[]" || *k == "undefined8") && !self.given.contains(*v) && !v.contains("Stack_")).map(|k| k.0.clone()).collect();
        let mut never = HashSet::new();
        let mut any = false;
        each(b, &mut |x| match x {
            X::Un("&", a) => never.extend(name(a).map(String::from)),
            X::Dot(_, f) => any |= range(f).is_some(),
            X::Call(f, _) => any |= name(f) == Some("CONCAT44"),
            _ => {}
        });
        all.retain(|v| !never.contains(v));
        if !any {
            return;
        }
        for _ in 0..40 {
            let (kinds, mut new) = (self.kinds.clone(), b.clone());
            let mut cut = Cut { w: self, all: &all, lanes: HashMap::new(), floats: HashSet::new(), bad: HashSet::new() };
            cut.run(&mut new);
            let bad = cut.bad;
            if bad.is_empty() {
                *b = new;
                return;
            }
            self.kinds = kinds;
            all.retain(|v| !bad.contains(v));
        }
    }
}

impl Work<'_> {
    /// `v = something(); x = v._0_8_;`: ghidra didn't know what comes back from there and took two registers. by now it's clear
    pub(super) fn first_half(&mut self, b: &mut [S]) {
        let all: Vec<String> = self.kinds.iter().filter(|(v, k)| k.starts_with("undefined[") && !self.given.contains(*v) && !v.contains("Stack_")).map(|k| k.0.clone()).collect();
        for v in all {
            let me = X::Name(v.clone());
            let (mut kinds, mut fine) = (HashSet::new(), 0);
            lists_ref(b, &mut |s| if let S::Do(X::Bin("=", a, to)) = s {
                if **a == me && matches!(&**to, X::Call(..)) {
                    kinds.insert(self.kind(to));
                    fine += 1;
                }
            });
            let k = match kinds.into_iter().collect::<Vec<_>>().pop() { Some(Some(k)) if fine > 0 => k, _ => continue };
            let Some(n) = wide(&k).filter(|_| k != "undefined8" && k != "void*") else { continue };
            let mut one = true;
            lists_ref(b, &mut |s| if let S::Do(X::Bin("=", a, to)) = s { one &= **a != me || self.kind(to).as_ref() == Some(&k) });
            let half = |x: &X| matches!(x, X::Dot(a, f) if **a == me && range(f).is_some_and(|r| r.0 == 0 && r.1 >= n && r.1 <= 8));
            each(b, &mut |x| fine += half(x) as usize);
            if !one || fine != uses(b, &me) {
                continue;
            }
            let new = X::Name(format!("half_{v}"));
            change(b, &mut |x| if half(x) || *x == me { *x = new.clone() });
            // what got changed from the inside out
            change(b, &mut |x| if matches!(x, X::Dot(a, f) if **a == new && range(f).is_some()) { *x = new.clone() });
            self.kinds.insert(format!("half_{v}"), k);
        }
    }
}

#[test]
fn halves_and_wholes() {
    let say = |back: &str, vars: &str, body: &str| {
        let d = translate(&format!("{back} m_1(T_61 *this,T_60 p_1,void *method)\n{{\n{vars}\n{body}\n}}\n"), 61, &same::Fake).expect("can't read that");
        (d.body.split_whitespace().collect::<Vec<_>>().join(" "), d.odd.into_iter().collect::<Vec<_>>())
    };
    let (s, odd) = say("T_60", "  T_60 v;", "v._8_4_ = p_1._8_4_; v._0_8_ = p_1._0_8_; m_9(this,3,0); return v;");
    assert!(odd.is_empty() && s.contains("return param1;"), "{s} {odd:?}");
    let (s, odd) = say("T_60", "  T_60 v;", "v.f_262 = p_1.f_262; v._0_8_ = p_1._0_8_; m_9(this,3,0); return v;");
    assert!(odd.is_empty() && s.contains("return param1;"), "{s} {odd:?}");
    // the last 4 are missing
    let (s, _) = say("T_60", "  T_60 v;", "v._4_4_ = p_1._4_4_; v._0_4_ = p_1._0_4_; m_9(this,3,0); return v;");
    assert!(!s.contains("return param1;"), "{s}");
    let (s, odd) = say("T_60", "  T_60 v;", "v = ZEXT812(0); m_9(this,3,0); return v;");
    assert!(odd.is_empty() && s.contains("= default;"), "{s} {odd:?}");
    let (s, odd) = say("int", "  undefined v [16];", "v = m_7(this,3,0); m_9(this,3,0); return v._0_4_;");
    assert!(odd.is_empty() && s.contains("int num = Method7(3);"), "{s} {odd:?}");
    // somebody wants the other half
    let (s, odd) = say("int", "  undefined v [16];", "v = m_7(this,3,0); m_9(this,v._8_4_,0); return v._0_4_;");
    assert!(!odd.is_empty(), "{s}");
}

#[test]
fn numbers_side_by_side() {
    let say = |vars: &str, body: &str| {
        let d = translate(&format!("T_60 m_1(T_61 *this,float p_1,float p_2,void *method)\n{{\n  T_60 r;\n{vars}\n{body}\n}}\n"), 61, &same::Fake).expect("can't read that");
        (d.body.split_whitespace().collect::<Vec<_>>().join(" "), d.odd.into_iter().collect::<Vec<_>>())
    };
    let end = "r.f_260 = v._0_4_; r.f_261 = v._32_4_; r.f_262 = v._64_4_; return r;";
    // the way it sits in registers
    let (s, odd) = say("  undefined v [68];", &format!("if (p_1 < 1.0) {{ v._0_64_ = ZEXT3664(CONCAT432((this->f_263).f_261,ZEXT432((uint)(this->f_263).f_260))); v._64_4_ = (this->f_263).f_262; }} else {{ v._0_64_ = ZEXT3664(CONCAT432(p_2 / p_1,ZEXT432((uint)p_1))); v._64_4_ = 0x40a00000; }} {end}"));
    assert!(odd.is_empty() && s.contains("= param2 / param1;") && s.contains("= 5.0f;") && s.contains("= field263.field261;"), "{s} {odd:?}");
    // right into the struct
    let (s, odd) = say("  R_60 v;", "v._0_64_ = ZEXT3664(CONCAT432(p_2,ZEXT432((uint)p_1))); v.f_262 = p_1; r.f_260 = v.f_260; r.f_261 = v.f_261; r.f_262 = v.f_262; return r;");
    assert!(odd.is_empty() && s.contains(".field261 = param2;"), "{s} {odd:?}");
    // two next to each other, and what one of them was has to stay til the other one had it
    let (s, odd) = say("  undefined8 v;\n  undefined8 w;", "v = *(undefined8 *)&(this->f_263).f_260; w = CONCAT44((float)((ulong)v >> 0x20) * p_1,(float)v * p_2); *(undefined8 *)&(this->f_263).f_260 = w; r.f_260 = (float)(int)w; r.f_261 = (float)(int)((ulong)w >> 0x20); r.f_262 = 0.0; return r;");
    assert!(odd.is_empty() && s.contains("* param1") && s.contains("* param2") && s.contains("field263.field261 = "), "{s} {odd:?}");
    // those go around in a circle, somebody wants its bytes as an int, and one where nobody says what the third one is
    for (vars, body) in [
        ("  undefined8 v;", "v = CONCAT44(p_1,p_2); v = CONCAT44((float)v,(float)((ulong)v >> 0x20)); r.f_260 = (float)v; r.f_261 = (float)((ulong)v >> 0x20); return r;"),
        ("  undefined8 v;", "v = CONCAT44(p_1,p_2); r.f_260 = p_1; if (((int)v & 5) == 0) { r.f_260 = (float)v; } return r;"),
        ("  undefined v [68];", &format!("v._0_64_ = ZEXT3664(CONCAT432(p_2,ZEXT432((uint)p_1))); v._62_4_ = p_1; {end}")),
    ] {
        let (s, odd) = say(vars, body);
        assert!(!odd.is_empty(), "{s}");
    }
}
