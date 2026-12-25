//! runs any method before and after the clean up, without knowing what anything is: what comes out of a field or a call just gets a name,
//! and every question about it gets a made-up answer that stays the same. both have to do the same calls and writes in the same order.
//! `UNMETA_CHECK=game.apk` or `libil2cpp.so,global-metadata.dat` (with `GHIDRA_INSTALL_DIR`) does that for a whole game
use super::*;
use std::collections::BTreeMap;
use std::sync::Mutex;

#[derive(Clone, PartialEq, Debug)]
enum V {
    /// what it's called, and how much got added to it. just a number has no name
    A(String, i64),
    /// where something is
    At(P),
}
#[derive(Clone, PartialEq, Debug)]
enum P {
    Local(String),
    /// the object, and what in it
    In(String, String),
}
enum Go {
    On,
    Break,
    Continue,
    Back(String),
    Jump(String),
}
enum No {
    Throw,
    /// says nothing about who's right
    Skip(&'static str),
}

struct Run<'a> {
    n: &'a dyn Names,
    kinds: &'a HashMap<String, String>,
    given: &'a HashSet<String>,
    vars: HashMap<String, V>,
    /// what's in a lot of bytes: from where, how many, and what
    bytes: HashMap<String, Vec<(u32, u32, V)>>,
    mem: HashMap<String, V>,
    said: Vec<String>,
    /// how many calls so far, any of them could have changed anything
    calls: usize,
    /// every object: what it is. and in which order the constructors ran
    made: Vec<u32>,
    built: Vec<usize>,
    /// from the first go: what the constructors will say
    order: Vec<usize>,
    /// what everything that got calculated is
    worth: HashMap<String, f64>,
    steps: usize,
    seed: u64,
    /// the interface it just found in a class's list: (object, cls_5)
    has: Option<(String, String)>,
    /// it stopped because something isn't the class it wanted
    class: bool,
    /// which class a thing turned out to be
    boxes: HashMap<String, u32>,
    /// every List somebody walks through: how far that is
    walks: Vec<u32>,
    /// and which class the things in there are
    items: HashMap<String, u32>,
}

fn num(n: i64) -> V {
    V::A(String::new(), n)
}
fn say_num(x: &X) -> String {
    if let X::Num(n) = x { n.clone() } else { String::new() }
}
fn times(a: &V, n: i64) -> V {
    match (n, say(a)) {
        (0, _) => num(0),
        (1, _) => a.clone(),
        (_, a) => match a.strip_suffix(')').and_then(|x| x.rsplit_once('*')).and_then(|(x, m)| Some((x, m.parse::<i64>().ok()?))) {
            Some((x, m)) if x.starts_with('(') => V::A(format!("{x}*{})", n.wrapping_mul(m)), 0),
            _ => V::A(format!("({a}*{n})"), 0),
        },
    }
}
fn say(v: &V) -> String {
    match v {
        V::A(s, n) if s.is_empty() => n.to_string(),
        V::A(s, 0) => s.clone(),
        V::A(s, n) => format!("({s}{n:+})"),
        V::At(P::Local(n)) => format!("&{n}"),
        V::At(P::In(a, f)) => format!("&{a}.{f}"),
    }
}

/// a part of something that got read at some point: `this.spot@3` and x is `this.spot.x@3`
fn part_of(s: &str, f: &str) -> String {
    match s.rsplit_once('@').filter(|(_, n)| n.parse::<u32>().is_ok()) {
        Some((s, n)) => format!("{s}.{f}@{n}"),
        None => format!("{s}.{f}"),
    }
}
/// and back
fn whole_of(s: &str, f: u32) -> Option<String> {
    let (s, n) = s.rsplit_once('@').filter(|(_, n)| n.parse::<u32>().is_ok()).map_or((s, None), |(s, n)| (s, Some(n)));
    let s = s.strip_suffix(&format!(".f_{f}"))?;
    Some(n.map_or(s.into(), |n| format!("{s}@{n}")))
}

/// v in v.x
fn v_name(x: &X) -> String {
    name(if let X::Dot(v, _) = x { v } else { x }).unwrap_or_default().into()
}

impl Run<'_> {
    fn roll(&self, of: &str, n: u64) -> u64 {
        let mut h = self.seed ^ 0xcbf2_9ce4_8422_2325;
        for b in of.bytes() {
            h = (h ^ b as u64).wrapping_mul(0x100_0000_01b3);
        }
        h ^= h >> 29;
        h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
        (h ^ h >> 32) % n
    }
    /// a number for something nobody knows, so all questions about it fit together
    fn value(&self, s: &str) -> f64 {
        if s.is_empty() {
            return 0.0;
        }
        if let Some(v) = self.worth.get(s).copied().or_else(|| s.parse().ok()) {
            return v;
        }
        if ["made#", "new_", "str_", "cls_", "arr_", "typ_", "gen_", "hnd_", "fld_", "found "].iter().any(|p| s.starts_with(p)) && !s.contains(['.', '@']) || s.strip_suffix(".statics").is_some_and(|k| id(k, "cls_").is_some()) || s.ends_with(".klass") || s.starts_with("box(") && s.ends_with(')') {
            return 1000.0 + self.roll(s, 1 << 40) as f64;
        }
        // a List always has one
        if let (Some(l), Some((_, last))) = (self.n.list(), s.rsplit_once('.')) {
            if last.split('@').next().and_then(|f| id(f, "f_")) == Some(l[0]) && !last.contains(['(', ' ', ')']) {
                return 1000.0 + self.roll(s, 1 << 40) as f64;
            }
        }
        [0, 0, 0, 1, 1, 2, 3, 4, 5, 7, -1, -2][self.roll(s, 12) as usize] as f64
    }
    fn all(&self, s: &str, n: i64) -> f64 {
        self.value(s) + n as f64
    }
    /// something calculated, and what that is
    fn calc(&mut self, s: String, v: f64) -> V {
        self.worth.insert(s.clone(), v);
        V::A(s, 0)
    }
    fn same(&mut self, a: &V, b: &V) -> bool {
        // what the class of something says it's a kind of, and the same for one we know: is it one of those
        if let (V::A(x, 0), V::A(y, 0)) = (a, b) {
            if let (Some(of), Some(k)) = (x.strip_prefix('(').and_then(|x| x.strip_suffix("+64).klass")).or(x.strip_suffix(".field_0x40").filter(|x| x.ends_with(".klass"))), y.strip_suffix(".field_0x40").filter(|y| y.starts_with("cls_"))) {
                return self.same(&V::A(of.into(), 0), &V::A(k.into(), 0));
            }
        }
        match (a, b) {
            (V::A(x, n), V::A(y, m)) if x.ends_with(".klass") != y.ends_with(".klass") && !x.is_empty() && !y.is_empty() => {
                // the list of interfaces every class has is at 0xb0
                let (list, k) = if y.starts_with("cls_") || y.starts_with("typ_") { (x, y) } else { (y, x) };
                if let Some((of, _)) = list.split_once(".klass+176)") {
                    let yes = n == m && self.roll(&format!("{list} is {k}"), 3) == 0;
                    if yes {
                        self.has = Some((of.trim_start_matches('(').into(), k.clone()));
                    }
                    return yes;
                }
                let yes = n == m && self.roll(&if x < y { format!("{x} is {y}") } else { format!("{y} is {x}") }, 8) > 0;
                if let (Some(of), Some(k), true) = (x.strip_suffix(".klass"), id(y, "cls_"), yes) {
                    self.boxes.insert(of.into(), k);
                }
                self.class |= !yes;
                yes
            }
            (V::A(x, n), V::A(y, m)) => self.all(x, *n) == self.all(y, *m),
            (a, b) => a == b,
        }
    }
    fn less(&mut self, a: &V, b: &V) -> Result<bool, No> {
        match (a, b) {
            (V::A(x, n), V::A(y, m)) => Ok(self.all(x, *n) < self.all(y, *m)),
            _ => Err(No::Skip("where something is, as a number")),
        }
    }
    /// null is null, wherever it's from
    fn say(&self, v: &V) -> String {
        match v {
            V::A(s, n) if self.all(s, *n) == 0.0 => "0".into(),
            v => say(v),
        }
    }
    fn yes(&mut self, x: &X) -> Result<bool, No> {
        let v = self.x(x)?;
        Ok(!self.same(&v, &num(0)))
    }
    /// something in this gets used, so it can't be null
    fn thing(&mut self, v: &V) -> Result<String, No> {
        if self.same(v, &num(0)) { Err(No::Throw) } else { Ok(say(v)) }
    }
    fn load(&mut self, p: &P) -> Result<V, No> {
        Ok(match p {
            P::Local(n) => {
                if let Some(v) = self.vars.get(n) {
                    return Ok(v.clone());
                }
                if self.given.contains(n) || !self.kinds.contains_key(n) {
                    return Ok(V::A(n.clone(), 0));
                }
                // one that got filled piece by piece is what's in the pieces
                let all = self.struct_parts(n).filter(|a| a.iter().any(|f| self.vars.contains_key(&format!("{n}.f_{f}")))).ok_or(No::Skip("a variable nobody put anything in"))?;
                let all: Vec<(u32, Option<V>)> = all.into_iter().map(|f| (f, self.vars.get(&format!("{n}.f_{f}")).cloned())).collect();
                // all of them out of the same one = it's that one
                let from = |(f, v): &(u32, Option<V>)| whole_of(&say(v.as_ref()?), *f);
                if let Some(w) = from(&all[0]).filter(|w| all.iter().all(|p| from(p).as_ref() == Some(w))) {
                    return Ok(V::A(w, 0));
                }
                let all: Vec<String> = all.iter().map(|(f, v)| v.as_ref().map_or(format!("{n}.f_{f}"), |v| self.say(v))).collect();
                self.calc(format!("{{{}}}", all.join(", ")), 1000.0)
            }
            P::In(a, f) if f == "Length" => num(self.roll(&format!("{a}.Length"), 4) as i64),
            // what something is never changes
            P::In(a, f) if f == "items" => V::A(format!("{a}.items"), 0),
            P::In(a, f) if f == "klass" => V::A(format!("{a}.klass"), 0),
            // a struct with only that in it
            P::In(a, _) if id(a, "hnd_").is_some() => V::A(a.clone(), 0),
            // nobody writes in a box
            P::In(a, f) if f == "boxed" || f.starts_with("boxed.") => V::A(format!("{a}.{f}"), 0),
            // and where a class keeps its static ones
            P::In(a, f) if f == "statics" && id(a, "cls_").is_some() => V::A(format!("{a}.{f}"), 0),
            P::In(a, f) if f == "field_0x40" && a.starts_with("cls_") => V::A(format!("{a}.field_0x40"), 0),
            P::In(a, f) => {
                let k = format!("{a}.{f}");
                self.mem.get(&k).cloned().unwrap_or(V::A(format!("{k}@{}", self.calls), 0))
            }
        })
    }
    fn struct_parts(&self, v: &str) -> Option<Vec<u32>> {
        self.n.parts(id(self.kinds.get(v)?, "T_")?).filter(|a| !a.is_empty())
    }
    /// `(&v[1].klass)` is 16 bytes into a new thing, when ghidra only knows that it's an object: (which one, its class, how far)
    fn far(&mut self, x: &X) -> Option<(String, u32, u32)> {
        let X::Dot(a, f) = x else { return None };
        let (X::At(v, n), true) = (&**a, matches!(&f[..], "klass" | "monitor")) else { return None };
        let k = id(self.kinds.get(name(v)?)?.strip_suffix('*')?, "T_")?;
        let X::Num(n) = &**n else { return None };
        let V::A(s, 0) = self.x(v).ok().filter(|_| self.n.is_object(k))? else { return None };
        let which = match (id(&s, "made#"), id(&s, "new_#")) {
            (Some(i), _) => i as usize,
            (_, Some(i)) => *self.order.get(i as usize).or(self.built.get(i as usize))?,
            _ => return None,
        };
        let k = self.made.get(which).copied().filter(|k| k & FILLED == 0)?;
        Some((s, k, n.parse::<u32>().ok()?.checked_mul(16)? + if f == "monitor" { 8 } else { 0 }))
    }
    fn far_field(&self, (s, k, at): (String, u32, u32), size: u32) -> Result<P, No> {
        self.n.field_at(k, at).filter(|f| f.1 == size).map(|f| P::In(s, format!("f_{}", f.0))).ok_or(No::Skip("memory after something"))
    }
    /// a piece of what's in a box: `p[1]`, `*(int *)((long)p + 4)`
    fn piece(&mut self, x: &X) -> Result<Option<P>, No> {
        let big = |k: &str| match k { "long" | "ulong" | "longlong" | "ulonglong" | "double" | "undefined8" => 8, "int" | "uint" | "float" | "undefined4" => 4, "short" | "ushort" | "undefined2" => 2, "bool" | "byte" | "sbyte" | "char" | "undefined" | "undefined1" => 1, k if k.ends_with('*') => 8, _ => 0u32 };
        let of = |me: &Self, x: &X| match x { X::Cast(k, _) => Some(k.clone()), X::Name(v) => me.kinds.get(v).cloned(), _ => None };
        let (p, at, k) = match x {
            X::At(p, i) => (&**p, Some(&**i), of(self, p)),
            X::Un("*", a) => {
                let k = of(self, a);
                let a = if let X::Cast(_, a) = &**a { a } else { a };
                match &**a {
                    X::Bin("+", p, i) => (&**p, Some(&**i), k.or(of(self, p))),
                    a => (a, None, k),
                }
            }
            _ => return Ok(None),
        };
        let step = of(self, p).map_or(0, |k| if k == "long" { 1 } else { big(&k[..k.len().saturating_sub(1)]) });
        let Some(V::At(P::In(obj, b))) = name(bare_all(p)).and_then(|p| self.vars.get(p)).cloned() else { return Ok(None) };
        let Some(class) = self.boxes.get(&obj).copied().filter(|_| b == "boxed") else { return Ok(None) };
        let k = k.unwrap_or_default();
        let k = &k[..k.len().saturating_sub(1)];
        let at = match at { None => 0, Some(X::Num(n)) => n.strip_prefix("0x").map_or(n.parse().ok(), |h| u32::from_str_radix(h, 16).ok()).and_then(|n| n.checked_mul(step)).ok_or(No::Skip("memory after something"))?, _ => return Err(No::Skip("memory after something")) };
        if at == 0 && (k == format!("T_{class}") || !self.n.unboxed(class).is_some_and(|l| l.starts_with('s'))) {
            return Ok(None);
        }
        let f = self.n.field_at(class, at + 16).filter(|f| f.1 == big(k)).ok_or(No::Skip("memory after something"))?;
        Ok(Some(P::In(obj, format!("boxed.f_{}", f.0))))
    }
    /// c for `c ^ 0xffffffff` and `~c`, when c is a bool
    fn flipped<'x>(&self, x: &'x X) -> Option<&'x X> {
        let a = match bare_all(x) {
            X::Bin("^", a, n) if matches!(&**n, X::Num(n) if n == "0xffffffff" || n == "1") => bare_all(a),
            X::Un("~", a) => bare_all(a),
            _ => return None,
        };
        let bool = match a {
            X::Name(n) => self.kinds.get(n).is_some_and(|k| k == "bool"),
            X::Dot(_, f) => id(f, "f_").and_then(|f| self.n.field(f)).is_some_and(|f| f.1 == "b"),
            _ => false,
        };
        bool.then_some(a)
    }
    fn place(&mut self, x: &X) -> Result<P, No> {
        if let Some(p) = self.piece(x)? {
            return Ok(p);
        }
        if let Some(at) = self.far(x) {
            return self.far_field(at, 8);
        }
        // the second half of what a foreach gives
        if let X::Dot(a, f) = x {
            if let Some(half) = name(a).map(|a| format!("{a}.{f}")).filter(|h| f.starts_with('_') && self.vars.contains_key(h)) {
                return Ok(P::Local(half));
            }
        }
        // the things in a List, we know what those are
        if let Some((v, at, _)) = walks::far(self.n, self.kinds, x).filter(|f| f.1 > 0) {
            if let Some((V::A(s, 0), c)) = self.vars.get(&v).and_then(|v| Some((v.clone(), if let V::A(s, 0) = v { *self.items.get(s)? } else { return None }))) {
                let f = self.n.field_at(c, at).ok_or(No::Skip("memory after something"))?;
                return Ok(P::In(self.thing(&V::A(s, 0))?, format!("f_{}", f.0)));
            }
        }
        if let X::Un("*", a) = x {
            if let X::Cast(to, a) = &**a {
                let (a, more) = match &**a {
                    X::Bin("+", a, n) => (&**a, if let X::Num(n) = &**n { n.parse().unwrap_or(u32::MAX) } else { u32::MAX }),
                    a => (a, 0),
                };
                if let X::Un("&", a) = bare_all(a) {
                    if let Some((s, k, at)) = self.far(a) {
                        let size = match to.trim_end_matches('*') {
                            "bool" | "byte" | "sbyte" | "undefined1" => 1,
                            "short" | "ushort" | "undefined2" => 2,
                            "int" | "uint" | "float" | "undefined4" => 4,
                            _ => 8,
                        };
                        return self.far_field((s, k, at.saturating_add(more)), size);
                    }
                }
            }
        }
        Ok(match x {
            X::Name(n) => P::Local(n.clone()),
            X::Un("*", a) => match self.x(a)? {
                V::A(s, n) if s.ends_with(".items") => return self.item(s.trim_end_matches(".items"), &num(n)),
                V::At(p) => {
                    if let P::In(a, _) = &p {
                        self.thing(&V::A(a.clone(), 0))?;
                    }
                    p
                }
                V::A(s, n) if n > 0 && self.items.contains_key(&s) => {
                    let f = self.n.field_at(self.items[&s], n as u32).ok_or(No::Skip("memory after something"))?;
                    P::In(self.thing(&V::A(s, 0))?, format!("f_{}", f.0))
                }
                v => P::In(self.thing(&v)?, "klass".into()),
            },
            X::Dot(a, f) => {
                // part of a struct that's right here
                let here = match &**a {
                    X::Name(n) => self.kinds.get(n).is_some_and(|k| !k.ends_with('*') && !["long", "ulong", "undefined8"].contains(&&k[..])),
                    X::Dot(_, _) => self.kind_struct(a),
                    // a list of structs has them right in there, so none of those is ever null
                    X::At(..) => id(f, "f_").and_then(|f| self.n.field(f)).is_some_and(|f| self.n.is_struct(f.2)),
                    _ => false,
                };
                if here {
                    return Ok(match self.place(a)? {
                        P::Local(n) => {
                            let whole = format!("{n}.{f}");
                            if !self.vars.contains_key(&whole) {
                                if let Some(v) = self.vars.get(&n).cloned() {
                                    self.vars.insert(whole.clone(), V::A(part_of(&say(&v), f), 0));
                                } else if self.given.contains(&n) {
                                    self.vars.insert(whole.clone(), V::A(whole.clone(), 0));
                                }
                            }
                            P::Local(whole)
                        }
                        P::In(a, g) => P::In(a, format!("{g}.{f}")),
                    });
                }
                let v = self.x(a)?;
                let f = if f == "Count" { format!("f_{}", self.n.list().map_or(0, |l| l[1])) } else { f.clone() };
                P::In(self.thing(&v)?, f)
            }
            X::At(list, i) => {
                let list = &**list;
                let (a, i) = (self.x(list)?, self.x(i)?);
                match (&a, i) {
                    (V::A(l, n), V::A(s, m)) if l.ends_with(".items") => return self.item(l.trim_end_matches(".items"), &V::A(s, n + m)),
                    (V::A(l, n), V::A(s, m)) if s.is_empty() && matches!(list, X::Name(v) if self.kinds.get(v).is_some_and(|k| k == "code**")) => P::In(self.thing(&V::A(l.clone(), n + m * 8))?, "klass".into()),
                    _ => return Err(No::Skip("memory after something")),
                }
            }
            _ => return Err(No::Skip("a place it can't do")),
        })
    }
    fn item(&mut self, l: &str, i: &V) -> Result<P, No> {
        match i {
            V::A(s, n) if !(0.0..self.roll(&format!("{l}.Length"), 4) as f64).contains(&self.all(s, *n)) => Err(No::Throw),
            V::A(..) => Ok(P::In(l.into(), format!("[{}]", say(i)))),
            _ => Err(No::Skip("odd index")),
        }
    }
    fn kind_struct(&self, x: &X) -> bool {
        let X::Dot(_, f) = x else { return false };
        id(f, "f_").and_then(|i| self.n.field(i)).is_some_and(|f| f.1.starts_with('s'))
    }
    fn store(&mut self, p: P, v: V) -> Result<(), No> {
        match p {
            P::Local(mut n) => {
                if let (V::A(h, 0), Some((whole, _))) = (&v, n.split_once('.')) {
                    if id(h, "hnd_").is_some() {
                        n = whole.into();
                    }
                }
                if !self.kinds.contains_key(n.split('.').next().unwrap_or("")) {
                    // the "did this already" ones
                    if n.contains("Ram") || n.contains("ready") {
                        return Ok(());
                    }
                    let new = self.say(&v);
                    self.said.push(format!("{n} = {new}"));
                }
                let part = format!("{n}.");
                self.vars.retain(|k, _| !k.starts_with(&part));
                if let Some((whole, _)) = n.split_once('.') {
                    // from now on it's only its parts
                    if let (Some(all), Some(V::A(s, 0)), 1) = (self.struct_parts(whole), self.vars.get(whole).cloned(), n.matches('.').count()) {
                        self.vars.remove(whole);
                        for f in all {
                            self.vars.entry(format!("{whole}.f_{f}")).or_insert(V::A(part_of(&s, &format!("f_{f}")), 0));
                        }
                    } else if let Some(V::A(s, _)) = self.vars.remove(whole) {
                        self.vars.insert(whole.into(), V::A(format!("{s}~"), 0));
                    }
                }
                self.vars.insert(n, v);
            }
            P::In(a, f) => {
                let k = format!("{a}.{f}");
                let new = self.say(&v);
                self.said.push(format!("{k} = {new}"));
                let part = format!("{k}.");
                self.mem.retain(|x, _| !x.starts_with(&part));
                self.mem.insert(k, v);
            }
        }
        Ok(())
    }
    fn x(&mut self, x: &X) -> Result<V, No> {
        let v = self.x_in(x)?;
        // x = x * y in a loop makes one that never stops growing
        if matches!(&v, V::A(s, _) if s.len() > 2000) {
            return Err(No::Skip("too long"));
        }
        Ok(v)
    }
    /// n bytes out of a lot of them
    fn cut(all: &[(u32, u32, V)], at: u32, n: u32) -> Option<Vec<(u32, u32, V)>> {
        let mut out = vec![];
        for (a, len, v) in all.iter().filter(|p| p.0 < at + n && at < p.0 + p.1) {
            match v {
                _ if *a >= at && a + len <= at + n => out.push((a - at, *len, v.clone())),
                // only a number can be cut
                V::A(s, v) if s.is_empty() && *len <= 8 => {
                    let from = at.max(*a);
                    let len = (a + len).min(at + n) - from;
                    let v = (*v as u64) >> ((from - a) * 8).min(63);
                    out.push((from - at, len, num(if len >= 8 { v as i64 } else { (v & ((1 << (len * 8)) - 1)) as i64 })));
                }
                V::A(s, 0) if s.is_empty() => out.push((at.max(*a) - at, (a + len).min(at + n) - at.max(*a), num(0))),
                _ => return None,
            }
        }
        Some(out)
    }
    /// all the bytes of something that's more than one thing. None = it's just one
    fn wide(&mut self, x: &X) -> Result<Option<Vec<(u32, u32, V)>>, No> {
        let odd = No::Skip("which bytes are these");
        Ok(match x {
            X::Name(v) => self.bytes.get(v).cloned(),
            X::Dot(v, f) => match (name(v).and_then(|v| self.bytes.get(v)), pieces::range(f)) {
                (Some(all), Some((a, n))) => Some(Self::cut(all, a, n).ok_or(odd)?),
                _ => None,
            },
            X::Call(f, args) => match (name(f).and_then(|f| f.strip_prefix("ZEXT")), name(f).and_then(|f| f.strip_prefix("CONCAT")), &args[..]) {
                (Some(n), _, [a]) => {
                    let (from, to) = pieces::widths(n, true).ok_or(odd)?;
                    let mut all = match self.wide(a)? { Some(a) => a, None => vec![(0, from, self.x(a)?)] };
                    all.push((from, to - from, num(0)));
                    Some(all)
                }
                (_, Some(n), [hi, lo]) => {
                    let (high, low) = pieces::widths(n, false).ok_or(odd)?;
                    let top = match self.wide(hi)? { Some(a) => a, None => vec![(0, high, self.x(hi)?)] };
                    let mut all = match self.wide(lo)? { Some(a) => a, None => vec![(0, low, self.x(lo)?)] };
                    all.extend(top.into_iter().map(|(a, n, v)| (a + low, n, v)));
                    Some(all)
                }
                _ => None,
            },
            X::Cast(k, a) if ["ulong", "undefined8", "long"].contains(&&k[..]) => self.wide(a)?,
            X::Cast(k, a) if ["uint", "undefined4", "int", "float"].contains(&&k[..]) => match self.wide(a)? { Some(a) => Some(Self::cut(&a, 0, 4).ok_or(odd)?), None => None },
            X::Bin(">>", a, n) if matches!(&**n, X::Num(n) if n == "0x20") => match self.wide(a)? { Some(a) => Some(Self::cut(&a, 4, 4).ok_or(odd)?), None => None },
            X::Un("*", _) => match self.two(x)? {
                Some((a, b)) => Some(vec![(0, 4, self.load(&a)?), (4, 4, self.load(&b)?)]),
                None => None,
            },
            _ => None,
        })
    }
    /// `*(undefined8 *)&a.x` is x and the 4 bytes after it, when that's a field too
    fn two(&mut self, x: &X) -> Result<Option<(P, P)>, No> {
        let X::Un("*", p) = x else { return Ok(None) };
        let X::Cast(k, p) = &**p else { return Ok(None) };
        let (true, X::Un("&", f)) = (k == "undefined8*", bare_all(p)) else { return Ok(None) };
        let X::Dot(of, g) = &**f else { return Ok(None) };
        let k = match &**of {
            X::Name(v) => self.kinds.get(v).cloned(),
            X::Dot(_, f) => id(f, "f_").and_then(|f| self.n.field(f)).and_then(|f| c_kind(&f.1)),
            _ => None,
        };
        let (Some(k), Some(g)) = (k.and_then(|k| id(k.trim_end_matches('*'), "T_")), id(g, "f_")) else { return Ok(None) };
        let Some(at) = (16..2064).find(|at| self.n.field_at(k, *at) == Some((g, 4))) else { return Ok(None) };
        let Some((h, _)) = self.n.field_at(k, at + 4).filter(|f| f.1 == 4) else { return Ok(None) };
        Ok(Some((self.place(f)?, self.place(&X::Dot(of.clone(), format!("f_{h}")))?)))
    }
    /// puts all of them where they go
    fn spread(&mut self, to: &X, e: &X) -> Result<bool, No> {
        let odd = No::Skip("which bytes are these");
        let one = |all: Vec<(u32, u32, V)>| match &all[..] {
            [(0, 4, v)] => Some(v.clone()),
            _ => None,
        };
        // a float in there is only its bytes when it's a number
        let real = |v: V| match &v {
            V::A(s, n) if s.is_empty() && *n != 0 => V::A(format!("{}", f32::from_bits(*n as u32)), 0),
            _ => v,
        };
        if let Some(two) = self.two(to)? {
            let Some(all) = self.wide(e)? else { return Ok(false) };
            let (a, b) = (Self::cut(&all, 0, 4).and_then(one), Self::cut(&all, 4, 4).and_then(one));
            let (Some(a), Some(b)) = (a, b) else { return Err(odd) };
            self.store(two.0, a)?;
            self.store(two.1, b)?;
            return Ok(true);
        }
        let (v, at) = match to {
            X::Dot(v, f) => match pieces::range(f) { Some(r) => (&**v, Some(r)), None => return Ok(false) },
            v => (v, None),
        };
        let Some(v) = name(v) else { return Ok(false) };
        let Some(k) = self.kinds.get(v).cloned() else { return Ok(false) };
        if k.starts_with("undefined[") || k == "undefined8" {
            let all = match (self.wide(e)?, at) {
                (Some(all), _) => all,
                (None, Some((_, n))) if !self.vars.contains_key(v) => vec![(0, n, self.x(e)?)],
                _ => {
                    self.bytes.remove(v);
                    return Ok(false);
                }
            };
            self.vars.remove(v);
            let old = self.bytes.remove(v).unwrap_or_default();
            let new = match at {
                None => all,
                Some((a, n)) => {
                    let mut new: Vec<_> = old.into_iter().filter(|p| p.0 + p.1 <= a || p.0 >= a + n).collect();
                    new.extend(all.into_iter().map(|(b, n, v)| (a + b, n, v)));
                    new
                }
            };
            self.bytes.insert(v.into(), new);
            return Ok(true);
        }
        // some bytes of one struct into another one, that's all the fields in there
        if let (Some(k), Some((a, n)), X::Dot(w, g)) = (id(&k, "T_"), at.filter(|r| r.1 < 32), e) {
            let from = match &**w {
                X::Name(w) => self.kinds.get(w).cloned(),
                X::Dot(_, f) => id(f, "f_").and_then(|f| self.n.field(f)).and_then(|f| c_kind(&f.1)),
                _ => None,
            };
            if from == Some(format!("T_{k}")) && pieces::range(g) == Some((a, n)) {
                for at in a..a + n {
                    let Some((f, len)) = self.n.field_at(k, at + 16) else { continue };
                    if at + len > a + n {
                        return Err(odd);
                    }
                    let v = self.x(&X::Dot(w.clone(), format!("f_{f}")))?;
                    let to = self.place(&X::Dot(Box::new(X::Name(v_name(to))), format!("f_{f}")))?;
                    self.store(to, v)?;
                }
                return Ok(true);
            }
        }
        // three numbers in registers, 32 apart
        if let (Some(k), Some((a, n))) = (id(&k, "T_"), at.filter(|r| r.1 >= 32)) {
            let (all, parts) = (self.wide(e)?.ok_or(No::Skip("which bytes are these"))?, self.n.parts(k).unwrap_or_default());
            for i in 0..n.div_ceil(32) {
                let v = Self::cut(&all, i * 32, 4).and_then(one).ok_or(No::Skip("which bytes are these"))?;
                let f = parts.get((a / 32 + i) as usize).ok_or(No::Skip("which bytes are these"))?;
                self.store(P::Local(format!("{}.f_{f}", v_name(to))), real(v))?;
            }
            return Ok(true);
        }
        Ok(false)
    }
    fn x_in(&mut self, x: &X) -> Result<V, No> {
        if !self.bytes.is_empty() && matches!(x, X::Dot(..) | X::Cast(..) | X::Bin(">>", ..)) {
            if let Some(all) = self.wide(x)? {
                return match &all[..] {
                    // nobody has an int that big, so that's a float's bytes
                    [(0, 4, V::A(s, n))] if s.is_empty() && *n as u32 > 0xff_ffff && f32::from_bits(*n as u32).is_finite() => Ok(V::A(format!("{}", f32::from_bits(*n as u32)), 0)),
                    [(0, 4 | 8, v)] => Ok(v.clone()),
                    _ => Err(No::Skip("which bytes are these")),
                };
            }
        }
        self.steps += 1;
        if self.steps > 3000 {
            return Err(No::Skip("too long"));
        }
        Ok(match x {
            X::Name(n) if n == "true" => num(1),
            X::Name(n) if n == "false" || n == "default" => num(0),
            // the first register of what a call gave back is all of it, when that's one thing
            X::Dot(v, f) if f.starts_with("_0_") && name(v).is_some_and(|v| self.kinds.get(v).is_some_and(|k| k.starts_with("undefined[")) && matches!(self.vars.get(v), Some(V::A(s, 0)) if s.contains('#') && !s.ends_with('~'))) => self.x(v)?,
            X::Name(n) => self.load(&P::Local(n.clone()))?,
            X::Num(n) => {
                let t = n.trim_end_matches(['U', 'u', 'L']);
                match t.strip_prefix("0x").map_or(t.parse().ok(), |h| u64::from_str_radix(h, 16).ok().map(|n| n as i64)) {
                    // -1 looks different in every size
                    Some(v) => num(if (0x8000_0000..=0xffff_ffff).contains(&v) { v as i32 as i64 } else { v }),
                    None => match n.trim_end_matches('f').parse::<f64>() {
                        Ok(v) if v == 0.0 => num(0),
                        Ok(v) => V::A(format!("{v}"), 0),
                        _ => return Err(No::Skip("a number it can't read")),
                    },
                }
            }
            X::Text(s) if s == "'\\0'" => num(0),
            X::Text(s) if s == "'\\x01'" => num(1),
            X::Text(s) => match s.trim_end_matches('f').parse::<f64>() {
                Ok(v) if v == 0.0 => num(0),
                Ok(v) => V::A(format!("{v}"), 0),
                _ => V::A(s.clone(), 0),
            },
            // nothing but zeros
            X::Call(f, args) if name(f).is_some_and(|f| f.starts_with("ZEXT")) && args.len() == 1 && zero(&args[0]) => num(0),
            // a * b + c
            X::Call(f, args) if matches!((name(f), args.len()), (Some("NEON_fmadd"), 3) | (Some("NEON_fmin" | "NEON_fmax"), 2)) => {
                // it doesn't always see that this is 0.5
                let half = |x: &X| match x {
                    X::Num(n) => n.strip_prefix("0x").and_then(|h| u32::from_str_radix(h, 16).ok()).filter(|n| *n > 0xffff).map_or(x.clone(), |n| X::Num(f32::from_bits(n).to_string())),
                    x => x.clone(),
                };
                match &args.iter().map(half).collect::<Vec<_>>()[..] {
                    [a, b, c] => self.x(&X::Bin("+", Box::new(X::Bin("*", Box::new(a.clone()), Box::new(b.clone()))), Box::new(c.clone())))?,
                    all => self.call(&X::Name(if name(f) == Some("NEON_fmin") { "Math.Min" } else { "Math.Max" }.into()), all)?,
                }
            }
            X::Cast(_, a) => self.x(a)?,
            X::Un("&", a) => {
                // asking where doesn't look inside
                if let X::Dot(of, f) = &**a {
                    if !matches!(&**of, X::Name(n) if self.kinds.get(n).is_some_and(|k| !k.ends_with('*'))) && !self.kind_struct(of) {
                        let v = self.x(of)?;
                        return Ok(V::At(P::In(say(&v), f.clone())));
                    }
                }
                V::At(self.place(a)?)
            }
            X::Un("*", _) | X::Dot(..) | X::At(..) => {
                let p = self.place(x)?;
                self.load(&p)?
            }
            X::Un(o @ ("++" | "--"), a) => self.x(&X::Bin("=", a.clone(), Box::new(X::Bin(if *o == "++" { "+" } else { "-" }, a.clone(), Box::new(X::Num("1".into()))))))?,
            X::Post(a, o) => {
                let v = self.x(a)?;
                self.x(&X::Un(o, a.clone()))?;
                v
            }
            X::Un("!", a) => num(!self.yes(a)? as i64),
            X::Un("-", a) => match self.x(a)? {
                V::A(s, n) if s.is_empty() => num(-n),
                V::A(s, n) => {
                    let v = -self.all(&s, n);
                    self.calc(format!("-{}", say(&V::A(s, n))), v)
                }
                _ => return Err(No::Skip("minus a place")),
            },
            X::Un(o, a) => {
                let v = self.x(a)?;
                V::A(format!("{o}{}", say(&v)), 0)
            }
            X::Bin("," | ",,", a, b) => {
                self.x(a)?;
                self.x(b)?
            }
            X::Bin("=", to, v) if self.spread(to, v)? => num(0),
            X::Bin("=", to, v) => {
                let v = self.x(v)?;
                let p = self.place(to)?;
                self.store(p, v.clone())?;
                v
            }
            X::Bin(o, a, b) if power(o) == 1 => {
                let o = OPS.iter().find(|x| **x == &o[..o.len() - 1]).ok_or(No::Skip("what does this do"))?;
                self.x(&X::Bin("=", a.clone(), Box::new(X::Bin(o, a.clone(), b.clone()))))?
            }
            X::Bin(o @ ("&&" | "||"), a, b) => {
                let a = self.yes(a)?;
                num(if a == (*o == "||") { a } else { self.yes(b)? } as i64)
            }
            X::If(c, a, b) => {
                let c = self.yes(c)?;
                self.x(if c { a } else { b })?
            }
            // no number in here is that big
            X::Bin(o @ ("==" | "!="), _, b) if name(b) == Some("INFINITY") => num((*o == "!=") as i64),
            X::Call(f, args) if name(f) == Some("NEON_ucvtf") && args.len() == 1 => self.x(&args[0])?,
            // the other way round, for a yes or no
            X::Bin("&", a, one) if matches!(&**one, X::Num(n) if n == "1") && self.flipped(a).is_some() => {
                let a = self.flipped(a).ok_or(No::Skip("what does this do"))?.clone();
                num(!self.yes(&a)? as i64)
            }
            // the highest bit
            X::Call(f, args) if name(f) == Some("SUB41") && matches!(args.first(), Some(X::Bin(">>", _, n)) if matches!(&**n, X::Num(n) if n == "0x1f")) => {
                let Some(X::Bin(_, a, _)) = args.first() else { return Err(No::Skip("what does this do")) };
                let a = self.x(a)?;
                num(self.less(&a, &num(0))? as i64)
            }
            X::Call(f, args) if name(f) == Some("SUB41") && args.len() == 2 => match self.x(&args[0])? {
                V::A(s, n) if s.is_empty() => num(n & 0xff),
                // only cuts it off
                v => v,
            },
            X::Call(f, args) if matches!(name(f), Some("SCARRY4" | "SBORROW4")) && args.len() == 2 => match (self.x(&args[0])?, self.x(&args[1])?) {
                (V::A(x, a), V::A(y, b)) if x.is_empty() && y.is_empty() => num(if name(f) == Some("SCARRY4") { (a as i32).overflowing_add(b as i32).1 } else { (a as i32).overflowing_sub(b as i32).1 } as i64),
                _ => return Err(No::Skip("does that fit")),
            },
            X::Bin(o, a, b) => {
                let (a, b) = (self.x(a)?, self.x(b)?);
                match *o {
                    "==" => return Ok(num(self.same(&a, &b) as i64)),
                    "!=" => return Ok(num(!self.same(&a, &b) as i64)),
                    "<" => return Ok(num(self.less(&a, &b)? as i64)),
                    ">=" => return Ok(num(!self.less(&a, &b)? as i64)),
                    ">" => return Ok(num(self.less(&b, &a)? as i64)),
                    "<=" => return Ok(num(!self.less(&b, &a)? as i64)),
                    _ => {}
                }
                match (o, a, b) {
                    (o, V::A(x, n), V::A(y, m)) if x.is_empty() && y.is_empty() => match *o {
                        "+" => num(n.wrapping_add(m)),
                        "-" => num(n.wrapping_sub(m)),
                        "*" => num(n.wrapping_mul(m)),
                        "/" if m != 0 => num(n.wrapping_div(m)),
                        "%" if m != 0 => num(n.wrapping_rem(m)),
                        "&" => num(n & m),
                        "|" => num(n | m),
                        "^" => num(n ^ m),
                        "<<" => num(n << (m & 63)),
                        ">>" => num(n >> (m & 63)),
                        _ => return Err(No::Throw),
                    },
                    (&"+", V::A(x, n), V::A(y, m)) if x.is_empty() || y.is_empty() => V::A(x + &y, n.wrapping_add(m)),
                    (&"-", V::A(x, n), V::A(y, m)) if y.is_empty() => V::A(x, n.wrapping_sub(m)),
                    // only cuts it off
                    (&"&", V::A(x, n), V::A(y, 1 | 0xff | 0xffff | -1)) if y.is_empty() => V::A(x, n),
                    // for loops that go on til nothing's left
                    (o @ &("/" | "%"), V::A(x, n), V::A(y, m)) if y.is_empty() && m != 0 => {
                        let v = self.all(&x, n);
                        // not when it's a float
                        if v.fract() != 0.0 || v % m as f64 != 0.0 && x.contains('.') {
                            return Ok(self.calc(format!("({}{o}{m})", say(&V::A(x, n))), if *o == "/" { v / m as f64 } else { v % m as f64 }));
                        }
                        num(if *o == "/" { v as i64 / m } else { v as i64 % m })
                    }
                    // times 8
                    (&"<<", V::A(x, k), V::A(y, n @ 0..=62)) if y.is_empty() => {
                        let v = self.all(&x, k) * (1i64 << n) as f64;
                        let V::A(s, k) = times(&V::A(x, k), 1 << n) else { unreachable!() };
                        if s.is_empty() || k != 0 { V::A(s, k) } else { self.calc(s, v) }
                    }
                    (&"*", V::A(x, k), V::A(y, n)) | (&"*", V::A(y, n), V::A(x, k)) if y.is_empty() => {
                        let v = self.all(&x, k) * n as f64;
                        let V::A(s, k) = times(&V::A(x, k), n) else { unreachable!() };
                        if s.is_empty() || k != 0 { V::A(s, k) } else { self.calc(s, v) }
                    }
                    (o, a, b) => {
                        let of = |v: &V| if let V::A(s, n) = v { self.all(s, *n) } else { 1000.0 };
                        let (x, y) = (of(&a), of(&b));
                        let (n, m) = (x as i64, y as i64);
                        let v = match *o {
                            "+" => x + y,
                            "-" => x - y,
                            "*" => x * y,
                            "/" => x / y,
                            "%" => x % y,
                            "&" => (n & m) as f64,
                            "|" => (n | m) as f64,
                            "^" => (n ^ m) as f64,
                            "<<" => (n << (m & 63)) as f64,
                            _ => (n >> (m & 63)) as f64,
                        };
                        let (mut a, mut b, mut o) = (say(&a), say(&b), *o);
                        // a - 0.5 is a + -0.5
                        if let (true, Ok(n)) = (o == "-", b.parse::<f64>()) {
                            (o, b) = ("+", (-n).to_string());
                        }
                        if ["+", "*", "&", "|", "^"].contains(&o) && b < a {
                            std::mem::swap(&mut a, &mut b);
                        }
                        // only what's above 0
                        if o == "&" && (b == format!("(({a}>>31)^-1)") || b == format!("(-1^({a}>>31))")) {
                            std::mem::swap(&mut a, &mut b);
                        }
                        if o == "&" && (a == format!("(({b}>>31)^-1)") || a == format!("(-1^({b}>>31))")) {
                            let b = if v == 0.0 { "0".into() } else { b };
                            return Ok(self.calc(format!("MAX({b}, 0)"), v));
                        }
                        self.calc(format!("({a}{o}{b})"), v)
                    }
                }
            }
            X::Call(f, args) => self.call(f, args)?,
        })
    }
    /// starts walking through a List
    fn walk(&mut self, l: &V) -> Result<usize, No> {
        let l = self.thing(l)?;
        self.said.push(format!("walk {l}"));
        self.walks.push(0);
        Ok(self.walks.len() - 1)
    }
    /// is there one more?
    fn next(&mut self, at: usize) -> bool {
        self.said.push(format!("next {at}"));
        self.walks[at] += 1;
        self.walks[at] < 4 && self.roll(&format!("walk#{at} goes on {}", self.walks[at]), 4) > 0
    }
    /// the same with everything of it on the stack
    fn steps(&mut self, w: Walk, v: &str, l: Option<&X>) -> Result<V, No> {
        let top = walks::place(v).unwrap_or(0);
        let all: Vec<(String, i64, Option<u32>)> = self.kinds.iter().filter_map(|(k, of)| Some((k.clone(), top - walks::place(k)?, walks::size(of)))).filter(|k| (0..w.size as i64).contains(&k.1)).collect();
        if let Some(l) = l {
            let l = self.x(l)?;
            let at = self.walk(&l)?;
            for (v, k, _) in all {
                self.vars.insert(v, V::A(format!("walk#{at} piece {k}"), 0));
            }
            return Ok(num(0));
        }
        // it has to be all there, a copy that forgot something doesn't work
        let at = match self.vars.get(v) {
            Some(V::A(s, 0)) => s.strip_prefix("walk#").and_then(|s| s.strip_suffix(" piece 0")).and_then(|s| s.parse::<usize>().ok()),
            _ => None,
        }.ok_or(No::Skip("walks through something else"))?;
        if w.step == Step::End {
            return Ok(num(0));
        }
        for (v, k, _) in all.iter().filter(|k| k.1 < w.at as i64) {
            if !matches!(self.vars.get(v), Some(V::A(s, 0)) if *s == format!("walk#{at} piece {k}")) {
                return Err(No::Skip("walks through something else"));
            }
        }
        let more = self.next(at);
        let it = format!("walk#{at}@{}", self.walks[at]);
        for (v, k, size) in all {
            let k = k - w.at as i64;
            if !(0..w.each as i64).contains(&k) {
                continue;
            }
            // (int)x of something bigger is its first half
            let part = w.parts.iter().find(|p| p.0 as i64 == k && Some(p.1) <= size);
            let class = |l: &str| id(l, "c");
            let new = match part {
                _ if !more => num(0),
                Some(p) => {
                    let it = part_of(&it, &p.2);
                    class(&p.3).map(|c| self.items.insert(it.clone(), c));
                    V::A(it, 0)
                }
                None if k == 0 && w.kind.is_some() && (size.is_none() || size >= Some(w.each)) => {
                    w.kind.as_deref().and_then(class).map(|c| self.items.insert(it.clone(), c));
                    V::A(it.clone(), 0)
                }
                None => V::A(format!("{it} piece {k}"), 0),
            };
            let old = format!("{v}._");
            self.vars.retain(|k, _| !k.starts_with(&old));
            for (at, many, name, l) in &w.parts {
                let o = *at as i64 - k;
                if o >= 0 && Some((o + *many as i64) as u32) <= size {
                    let it = part_of(&it, name);
                    class(l).map(|c| self.items.insert(it.clone(), c));
                    self.vars.insert(format!("{v}._{o}_{many}_"), if more { V::A(it, 0) } else { num(0) });
                }
            }
            self.vars.insert(v, new);
        }
        Ok(num(more as i64))
    }
    fn call(&mut self, f: &X, args: &[X]) -> Result<V, No> {
        let n = name(f).unwrap_or("").to_string();
        if let (true, Some((w, v, l, _))) = (n.starts_with("generic_"), walks::step(self.n, &X::Call(Box::new(f.clone()), args.to_vec()))) {
            return self.steps(w, v, l);
        }
        if n == lists::ADD || n == lists::CLEAR {
            return self.list(&n, args);
        }
        if n.starts_with("stop_") {
            // what it throws, if that's something of its own
            if let (false, Some(x)) = (n.starts_with("stop_null_") || n.starts_with("stop_range_"), args.first().filter(|x| !junk(x))) {
                if let Ok(x) = self.x(x) {
                    self.said.push(format!("throw {}", self.say(&x)));
                }
            }
            return Err(No::Throw);
        }
        if n.starts_with("ready_") {
            return match args.first() {
                Some(X::Un("&", x)) => self.x(x),
                _ => Ok(num(0)),
            };
        }
        if n.starts_with("start_") || n.starts_with("barrier_") {
            return Ok(num(0));
        }
        if n.starts_with("check_") {
            let v = self.x(args.first().unwrap_or(&X::Num("0".into())))?;
            self.thing(&v)?;
            return Ok(num(0));
        }
        if let (true, [x, k, ..]) = (n.starts_with("is_"), args) {
            let (x, k) = (self.x(x)?, self.x(k)?);
            if self.same(&x, &num(0)) {
                return Ok(num(0));
            }
            // what a list is of
            let yes = self.roll(&format!("{} can be {}", say(&x), say(&k)), 8) > 0;
            self.class |= !yes;
            return Ok(if yes { x } else { num(0) });
        }
        if let (true, [v]) = (n.starts_with("open_"), args) {
            let v = self.x(v)?;
            // sometimes the feed's own check already went away
            if let Some(k) = id(&n, "open_in_") {
                self.boxes.insert(say(&v), k);
            }
            return Ok(V::At(P::In(self.thing(&v)?, "boxed".into())));
        }
        if let (Some(k), [v]) = (id(&n, "isa_"), args) {
            let v = self.x(v)?;
            return Ok(num((!self.same(&v, &num(0)) && self.same(&V::A(format!("{}.klass", say(&v)), 0), &V::A(format!("cls_{k}"), 0))) as i64));
        }
        if let (Some(k), [v]) = (id(&n, "unbox_"), args) {
            let v = self.x(v)?;
            let v = self.thing(&v)?;
            if !self.same(&V::A(format!("{v}.klass"), 0), &V::A(format!("cls_{k}"), 0)) {
                return Err(No::Throw);
            }
            return self.load(&P::In(v, "boxed".into()));
        }
        if let (true, [k, v]) = (n.starts_with("box_"), args) {
            let k = self.x(k)?;
            let v = match bare_all(v) {
                X::Un("&", v) => self.x(v)?,
                X::Name(l) if self.kinds.get(l).is_some_and(|k| k.ends_with("[]")) => self.x(&X::At(Box::new(X::Name(l.clone())), Box::new(X::Num("0".into()))))?,
                v => self.x(v)?,
            };
            return Ok(V::A(format!("box({} {})", say(&k), self.say(&v)), 0));
        }
        if let (true, [at, new, old]) = (n.starts_with("swap_"), args) {
            let p = match at {
                X::Un("&", at) => self.place(at)?,
                // the first static one is where they start, so ghidra doesn't say which field
                at => match self.x(at)? {
                    V::A(s, 0) if s.ends_with(".statics") => match id(s.trim_end_matches(".statics"), "cls_").and_then(|k| self.n.first_static(k)) {
                        Some(f) => P::In(s, format!("f_{f}")),
                        None => return Err(No::Skip("a swap somewhere else")),
                    },
                    _ => return Err(No::Skip("a swap somewhere else")),
                },
            };
            let (new, old) = (self.x(new)?, self.x(old)?);
            let now = self.load(&p)?;
            if self.same(&now, &old) {
                self.store(p, new)?;
            }
            return Ok(now);
        }
        // the helper that finds an interface's slots
        if let (false, [x, k, X::Num(slot)]) = (n.is_empty() || ["m_", "v_", "inv_", "unbox_", "isa_", "generic_", "maker_", "same_", "new_", "make_"].iter().any(|p| n.starts_with(p)), args) {
            if let (V::A(x, 0), V::A(k, 0)) = (self.x(x)?, self.x(k)?) {
                if k.starts_with("cls_") || k.starts_with("typ_") {
                    return Ok(V::A(format!("found {x} {k} {slot}"), 0));
                }
            }
        }
        // a delegate: what it's called on, then the ones with a dot, then the rest
        if let (true, Some(m)) = (n.starts_with("inv_"), calls::virt(self.n, &n)) {
            let all = args[..args.len() - 1].iter().map(|a| self.x(a)).collect::<Result<Vec<_>, _>>()?;
            self.thing(&all[0])?;
            let sorted = calls::dots_first(&m.kinds, &all);
            return Ok(self.ran("invoke", &sorted));
        }
        if let (Some(d), Some((_, first, last))) = (calls::stored(self.n, f), self.n.delegate()) {
            let d = self.x(d)?;
            let of = self.thing(&d)?;
            let mut all = args.iter().map(|a| self.x(a)).collect::<Result<Vec<_>, _>>()?;
            let mut part = |f: u32| self.load(&P::In(of.clone(), format!("f_{f}"))).map(|v| say(&v));
            let (first, last) = (first.into_iter().flatten().map(&mut part).collect::<Result<Vec<_>, _>>()?, part(last)?);
            if let (Some(at), true) = (all.iter().position(|a| first.contains(&say(a))), all.last().map(say) == Some(last)) {
                all.pop();
                all.remove(at);
                all.insert(0, d);
                return Ok(self.ran("invoke", &all));
            }
        }
        if let Some(m) = calls::virt(self.n, &n) {
            let i = n[2..].split('_').next().and_then(|i| i.parse().ok()).unwrap_or(0);
            let Some((slot, owner, list)) = self.n.slot_of(i) else { return Err(No::Skip("no slot")) };
            let all = args[..args.len() - 1].iter().map(|a| self.x(a)).collect::<Result<Vec<_>, _>>()?;
            if all.len() != m.takes + 1 {
                return Err(No::Skip("not what it takes"));
            }
            let of = self.thing(&all[0])?;
            let all = calls::dots_first(&m.kinds, &all);
            return Ok(self.over_there(if list { format!("list {owner}") } else { "class".into() }, slot as i64, of, &all));
        }
        if let (true, [_, .., last]) = (n.is_empty(), args) {
            let to = say(&self.x(f)?);
            if let Some((how, slot, of)) = self.way(&to, ".klass.klass", 0) {
                let last = say(&self.x(last)?);
                let there = self.way(&last, ".klass", 8) == Some((how.clone(), slot, of.clone()));
                // ghidra leaves that one out sometimes
                if there || how.starts_with("list ") {
                    let mut all = args[..args.len() - there as usize].iter().map(|a| self.x(a)).collect::<Result<Vec<_>, _>>()?;
                    // after the numbers with a dot
                    if let Some(at) = all.iter().position(|a| say(a) == of) {
                        all[..=at].rotate_right(1);
                        return Ok(self.over_there(how, slot, of, &all));
                    }
                }
            }
        }
        let what = if n.is_empty() { say(&self.x(f)?) } else { n.clone() };
        // the last one is only there for il2cpp
        // which one it is can be in a variable
        let mut args = args.to_vec();
        if let (true, Some(X::Name(v))) = (n.starts_with("generic_"), args.last().map(bare_all)) {
            if let Some(V::A(g, 0)) = self.vars.get(v).filter(|g| matches!(g, V::A(g, _) if g.starts_with("gen_"))) {
                let g = X::Name(g.clone());
                args.pop();
                args.push(g);
            }
        }
        let args = &args[..];
        let m = who(self.n, f, args);
        // the ones with <T>s share their code, so which one it is counts too
        let what = if let (Some(_), Some(X::Name(g))) = (n.strip_prefix("generic_"), args.last().map(bare_all)) { format!("{what} {g}") } else { what };
        let ours = n.starts_with("m_") || n.starts_with("generic_");
        let some = match &m {
            // sometimes it isn't even there
            Some(m) => &args[..args.len().min(m.takes + !m.fixed as usize)],
            _ => args,
        };
        let mut all = vec![];
        for (i, a) in some.iter().enumerate() {
            // and which list it is
            if n.starts_with("func_") && i > 1 && i + 1 == some.len() && matches!(self.x(a), Ok(v) if say(&v).contains("gen_")) {
                continue;
            }
            match self.x(a) {
                Ok(v) => all.push(v),
                // it counts one too many sometimes
                Err(No::Skip(w)) if !ours && junk(a) => { let _ = w; }
                Err(e) => return Err(e),
            }
        }
        let list = |me: &Self, a: &[V]| a.iter().map(|v| me.say(v)).collect::<Vec<_>>().join(", ");
        let class = |v: Option<&V>, p: &str| match v { Some(V::A(s, 0)) => s.strip_prefix(p).filter(|s| !s.contains(['.', '@'])).map(String::from), _ => None };
        // new list
        if let (Some(k), [_, from, fill]) = (n.strip_prefix("full_arr_"), args) {
            let new = self.call(&X::Name(format!("new_arr_{k}")), &args[..1])?;
            let from = self.x(from)?;
            self.ran(name(fill).unwrap_or_default(), &[new.clone(), from]);
            return Ok(new);
        }
        if let ("typeof", [of, asks]) = (&n[..], args) {
            let of = self.x(of)?;
            return Ok(self.ran(name(asks).unwrap_or_default(), &[of]));
        }
        let arr = n.strip_prefix("new_arr_").map(|k| (k.to_string(), 0)).or_else(|| class(all.first(), "arr_").filter(|_| !ours && all.len() >= 2).map(|k| (k, 1)));
        if let Some((k, at)) = arr {
            self.calls += 1;
            self.said.push(format!("new {k}[{}]", list(self, &all[at..=at])));
            return Ok(V::A(format!("new_{k}#{}", self.calls), 0));
        }
        let fresh = |me: &mut Self, k: u32| {
            me.made.push(k);
            me.made.len() - 1
        };
        let called = |me: &Self, i: usize| V::A(me.order.iter().position(|x| *x == i).map_or(format!("made#{i}"), |x| format!("new_#{x}")), 0);
        if let Some((k, how)) = n.strip_prefix("new_in_").and_then(|n| n.split_once('_')).and_then(|(k, m)| {
            let (k, m) = (k.parse().ok()?, m.parse().ok()?);
            Some((k, self.n.starters(k)?.iter().find(|s| s.me == m)?))
        }) {
            let i = fresh(self, k);
            self.built.push(i);
            self.calls += 1;
            let it = format!("new_#{}", self.built.len() - 1);
            let mut put = |me: &mut Self, x: &X| match name(as_it_is(x)).and_then(|x| how.takes.iter().position(|t| t == x)) {
                Some(at) => Ok(all[at].clone()),
                None => me.x(x),
            };
            // everything it does, one after the other
            for i in 0..=how.sets.len() {
                if i == how.first {
                    let up = how.up.2.iter().map(|x| put(self, x)).collect::<Result<Vec<_>, _>>()?;
                    self.said.push(format!("new {k}({})", list(self, &up)));
                }
                if let Some((f, x)) = how.sets.get(i) {
                    let v = put(self, x)?;
                    self.store(P::In(it.clone(), format!("f_{f}")), v)?;
                }
            }
            return Ok(V::A(it, 0));
        }
        if let Some(k) = id(&n, "new_").or_else(|| id(&n, "new_typ_").map(|k| k | FILLED)) {
            let i = fresh(self, k);
            self.built.push(i);
            self.calls += 1;
            self.said.push(format!("new {k}({})", list(self, &all)));
            return Ok(V::A(format!("new_#{}", self.built.len() - 1), 0));
        }
        if let (false, Some(k)) = (ours || n.is_empty(), class(all.first(), "cls_").and_then(|k| k.parse().ok()).or_else(|| class(all.first(), "typ_").and_then(|k| k.parse::<u32>().ok()).map(|k| k | FILLED)).filter(|_| args[1..].iter().all(junk))) {
            let i = fresh(self, k);
            return Ok(called(self, i));
        }
        if let Some(m) = &m {
            // a struct, where it goes is the first thing it gets
            if let (true, Some(X::Un("&", v))) = (m.makes() && self.n.is_struct(m.owner), args.first()) {
                if name(v).is_some_and(|v| self.kinds.get(v) == Some(&format!("T_{}", m.owner))) {
                    self.calls += 1;
                    let i = fresh(self, m.owner);
                    self.built.push(i);
                    self.said.push(format!("new {}({})", m.owner, list(self, &all[1..])));
                    let it = V::A(format!("new_#{}", self.built.len() - 1), 0);
                    let to = self.place(v)?;
                    self.store(to, it)?;
                    return Ok(num(0));
                }
            }
            if m.makes() {
                let which = (0..self.made.len()).find(|i| !self.built.contains(i) && all.first() == Some(&called(self, *i)));
                if let Some(i) = which {
                    let k = self.made[i];
                    if if k & FILLED != 0 { m.of.is_some() && m.of == self.n.type_name(k ^ FILLED) || n.starts_with("maker_") && self.n.made_from(k ^ FILLED, m.owner) } else { m.owner == k || self.n.is_object(m.owner) || self.n.comes_from(k, m.owner) } {
                        self.built.push(i);
                        self.calls += 1;
                        self.said.push(format!("new {k}({})", list(self, &all[1..])));
                        return Ok(num(0));
                    }
                }
            }
            if !m.fixed && all.first().is_some_and(|a| self.same(&a.clone(), &num(0))) {
                return Err(No::Throw);
            }
        }
        if ["Math", "NEON_", "ABS", "SQRT", "NAN", "INFINITY"].iter().any(|p| n.starts_with(p)) {
            let of: Vec<f64> = all.iter().map(|v| if let V::A(s, n) = v { self.all(s, *n) } else { 0.0 }).collect();
            let v = match (n.rsplit(['.', '_']).next().unwrap_or("").to_lowercase().as_str(), &of[..]) {
                ("max", [a, b]) => a.max(*b),
                ("min", [a, b]) => a.min(*b),
                ("abs", [a]) => a.abs(),
                ("sqrt", [a]) => a.sqrt(),
                ("nan", [_]) => 0.0,
                _ => self.value(&format!("{n}({})", list(self, &all))),
            };
            if n.ends_with("Max") || n.ends_with("MAX") || n.ends_with("max") {
                if let [V::A(a, x), V::A(b, y)] = &all[..] {
                    if a.is_empty() && b.is_empty() {
                        return Ok(num(*x.max(y)));
                    }
                }
            }
            let s = format!("{}({})", n.rsplit(['.', '_']).next().unwrap_or("").to_uppercase(), list(self, &all));
            return Ok(self.calc(s, v));
        }
        Ok(self.ran(&what, &all))
    }
    fn ran(&mut self, what: &str, all: &[V]) -> V {
        let list = all.iter().map(|v| self.say(v)).collect::<Vec<_>>().join(", ");
        self.calls += 1;
        self.said.push(format!("{what}({})", list));
        self.mem.clear();
        for a in all {
            if let V::At(P::Local(n)) = a {
                let part = format!("{n}.");
                self.vars.retain(|k, _| !k.starts_with(&part));
                self.vars.insert(n.clone(), V::A(format!("out#{}", self.calls), 0));
            }
        }
        V::A(format!("{what}#{}", self.calls), 0)
    }
    /// everything those do on the inside, the long way
    fn list(&mut self, what: &str, args: &[X]) -> Result<V, No> {
        let [items, size, version] = self.n.list().ok_or(No::Skip("no list"))?.map(|i| X::Dot(Box::new(args[0].clone()), format!("f_{i}")));
        let set = |a: &X, b: X| X::Bin("=", Box::new(a.clone()), Box::new(b));
        let one = || Box::new(X::Num("1".into()));
        let zero = || X::Num("0".into());
        if what == lists::ADD {
            self.x(&set(&version, X::Bin("+", Box::new(version.clone()), one())))?;
            let all = self.x(&items)?;
            let all = self.thing(&all)?;
            let n = self.x(&size)?;
            let long = self.load(&P::In(all.clone(), "Length".into()))?;
            let parts = match &args[1] {
                X::Call(f, p) if name(f) == Some(lists::MADE) => p[1..].chunks(2).map(|p| (say_num(&p[0]), p[1].clone())).collect(),
                _ => vec![],
            };
            if !self.less(&n, &long)? {
                if parts.is_empty() {
                    return self.call(&args[2], &args[..2]);
                }
                let all: Vec<X> = parts.into_iter().map(|p| p.1).chain([args[0].clone()]).collect();
                return self.call(&args[2], &all);
            }
            let grow = set(&size, X::Bin("+", Box::new(X::Name("many".into())), one()));
            self.vars.insert("many".into(), n.clone());
            let late = matches!(args.get(3), Some(X::Num(n)) if n == "1");
            if !late {
                self.x(&grow)?;
            }
            if !parts.is_empty() {
                self.vars.insert("list".into(), V::A(all, 0));
                let at = X::At(Box::new(X::Dot(Box::new(X::Name("list".into())), "items".into())), Box::new(X::Name("many".into())));
                for (f, v) in parts {
                    self.x(&set(&X::Dot(Box::new(at.clone()), format!("f_{f}")), v))?;
                }
                return Ok(num(0));
            }
            let (v, p) = (self.x(&args[1])?, self.item(all.trim_end_matches(".items"), &n)?);
            self.store(p, v)?;
            if late {
                self.x(&grow)?;
            }
            return Ok(num(0));
        }
        let n = self.x(&size)?;
        let mut two = [set(&size, zero()), set(&version, X::Bin("+", Box::new(version.clone()), one()))];
        if matches!(&args[1], X::Num(n) if n == "1") {
            two.reverse();
        }
        for x in &two {
            self.x(x)?;
        }
        if let (Some(f), true) = (args.get(2), self.less(&num(0), &n)?) {
            let all = self.x(&items)?;
            self.vars.insert("list".into(), all);
            self.vars.insert("many".into(), n);
            self.call(f, &[X::Name("list".into()), zero(), X::Name("many".into()), zero()])?;
        }
        Ok(num(0))
    }
    /// `(thing.klass+376)` is slot 4 of thing's class: (whose slots, which one, the object)
    fn way(&self, to: &str, end: &str, more: i64) -> Option<(String, i64, String)> {
        let to = to.strip_suffix(end)?;
        let class = |k: &str| Some(format!("list {}", self.n.class_in(&k.replace("cls_", "T_").replace("typ_", "Y_"))?));
        if let Some(x) = to.strip_prefix("found ").or_else(|| to.strip_prefix("(found ")) {
            let x = if more == 0 { x } else { x.strip_suffix("+8)")? };
            let (x, slot) = x.rsplit_once(' ')?;
            let (of, k) = x.rsplit_once(' ')?;
            let slot = slot.strip_prefix("0x").map_or(slot.parse().ok(), |s| i64::from_str_radix(s, 16).ok())?;
            return Some((class(k)?, slot, of.into()));
        }
        let (of, n) = to.strip_prefix('(')?.strip_suffix(')')?.rsplit_once('+')?;
        let at = n.parse::<i64>().ok()? - more - self.n.first_slot()? as i64;
        if at < 0 || at % 16 != 0 {
            return None;
        }
        if let Some(of) = of.strip_suffix(".klass").filter(|of| !of.contains(".klass")) {
            return Some(("class".into(), at / 16, of.into()));
        }
        let (x, k) = self.has.as_ref()?;
        (of.contains(&format!("{x}.klass+(")) || of.ends_with(&format!("+{x}.klass)"))).then_some(())?;
        // (where they start + 1) * 16
        let more = of.split_once("*16)").and_then(|x| x.0.strip_suffix(')')?.rsplit_once('+')?.1.parse::<i64>().ok()).unwrap_or(0);
        Some((class(k)?, at / 16 + more, x.clone()))
    }
    /// whoever that is, it got called
    fn over_there(&mut self, how: String, slot: i64, of: String, all: &[V]) -> V {
        self.calls += 1;
        let list = all.iter().map(|v| self.say(v)).collect::<Vec<_>>().join(", ");
        self.said.push(format!("{how} slot {slot} of {of}({list})"));
        self.mem.clear();
        V::A(format!("{how} slot {slot}#{}", self.calls), 0)
    }
    fn body(&mut self, b: &[S], mut i: usize) -> Result<Go, No> {
        while i < b.len() {
            self.steps += 1;
            let r = self.one(&b[i])?;
            i += 1;
            match r {
                Go::On => {}
                Go::Jump(l) => match b.iter().position(|s| *s == S::Label(l.clone())) {
                    Some(at) => i = at,
                    None => return Ok(Go::Jump(l)),
                },
                r => return Ok(r),
            }
        }
        Ok(Go::On)
    }
    fn round(&mut self, b: &[S]) -> Result<Option<Go>, No> {
        if self.steps > 3000 {
            return Err(No::Skip("too long"));
        }
        self.steps += 1;
        Ok(match self.body(b, 0)? {
            Go::Break => Some(Go::On),
            r @ (Go::Back(_) | Go::Jump(_)) => Some(r),
            _ => None,
        })
    }
    fn one(&mut self, s: &S) -> Result<Go, No> {
        // what's in there says itself that it does nothing
        if set_up(s) {
            return Ok(Go::On);
        }
        match s {
            S::Do(x) => {
                self.x(x)?;
            }
            S::If(c, a, b) => {
                let c = self.yes(c)?;
                return self.body(if c { a } else { b }, 0);
            }
            S::While(c, b) => while self.yes(c)? {
                if let Some(r) = self.round(b)? {
                    return Ok(r);
                }
            },
            S::Until(b, c) => loop {
                if let Some(r) = self.round(b)? {
                    return Ok(r);
                }
                if !self.yes(c)? {
                    break;
                }
            },
            S::For(a, c, e, b) => {
                if let Some(a) = a {
                    self.x(a)?;
                }
                while c.as_ref().map_or(Ok(true), |c| self.yes(c))? {
                    if let Some(r) = self.round(b)? {
                        return Ok(r);
                    }
                    if let Some(e) = e {
                        self.x(e)?;
                    }
                }
            }
            S::Each(v, X::Call(f, l), b) if name(f) == Some(walks::LIST) => {
                let l0 = self.x(&l[0])?;
                let at = self.walk(&l0)?;
                while self.next(at) {
                    let p = self.place(v)?;
                    let it = format!("walk#{at}@{}", self.walks[at]);
                    if let Some(w) = l.get(1).and_then(name).and_then(|g| self.n.walk(id(g, "gen_")?)) {
                        w.kind.as_deref().and_then(|k| id(k, "c")).map(|c| self.items.insert(it.clone(), c));
                        for p in &w.parts {
                            id(&p.3, "c").map(|c| self.items.insert(part_of(&it, &p.2), c));
                        }
                    }
                    self.store(p, V::A(it, 0))?;
                    if let Some(r) = self.round(b)? {
                        return Ok(r);
                    }
                }
            }
            S::Each(v, l, b) => {
                let l = self.x(l)?;
                let l = self.thing(&l)?;
                for i in 0..self.roll(&format!("{l}.Length"), 4) {
                    let x = self.load(&P::In(l.clone(), format!("[{i}]")))?;
                    let p = self.place(v)?;
                    self.store(p, x)?;
                    if let Some(r) = self.round(b)? {
                        return Ok(r);
                    }
                }
            }
            S::Switch(x, b) => {
                let v = self.x(x)?;
                let mut to = None;
                for (i, s) in b.iter().enumerate() {
                    if let S::Case(Some(c)) = s {
                        let c = self.x(c)?;
                        if self.same(&v, &c) {
                            to = Some(i);
                            break;
                        }
                    }
                }
                if let Some(i) = to.or_else(|| b.iter().position(|s| *s == S::Case(None))) {
                    return Ok(match self.body(b, i)? {
                        Go::Break => Go::On,
                        r => r,
                    });
                }
            }
            S::Return(x) => return Ok(Go::Back(x.as_ref().map(|x| self.x(x)).transpose()?.map_or(String::new(), |v| self.say(&v)))),
            S::Goto(l) => return Ok(Go::Jump(l.clone())),
            S::Label(_) | S::Case(_) => {}
            S::Break => return Ok(Go::Break),
            S::Continue => return Ok(Go::Continue),
        }
        Ok(Go::On)
    }
}

type Said = Result<Vec<String>, &'static str>;
fn run(n: &dyn Names, b: &[S], kinds: &HashMap<String, String>, given: &HashSet<String>, seed: u64) -> (Said, bool) {
    let mut order = vec![];
    loop {
        let mut r = Run { n, kinds, given, vars: HashMap::new(), bytes: HashMap::new(), mem: HashMap::new(), said: vec![], calls: 0, made: vec![], built: vec![], order: order.clone(), worth: HashMap::new(), steps: 0, seed, has: None, class: false, boxes: HashMap::new(), walks: vec![], items: HashMap::new() };
        let end = match r.body(b, 0) {
            Ok(Go::Back(v)) => format!("back {v}"),
            Ok(Go::Jump(_)) => return (Err("a jump into something"), false),
            Ok(_) => "back ".into(),
            Err(No::Throw) => "throw".into(),
            Err(No::Skip(w)) => return (Err(w), false),
        };
        // with the right names it can get further, and make more
        if r.built.len() > order.len() {
            order = r.built;
            continue;
        }
        r.said.push(end);
        // fields of a new thing, one right after the other: nobody can tell which was first. two in the same field stay in order
        let field = |l: &String| if l.starts_with("new_#") { l.split_once(" = ").map_or("", |x| x.0).to_string() } else { String::new() };
        for l in r.said.chunk_by_mut(|a, b| !field(a).is_empty() && !field(b).is_empty()) {
            l.sort_by_key(field);
        }
        return (Ok(r.said), r.class);
    }
}

/// how often each thing happened, and the ones that came out wrong
pub static ALL: Mutex<(BTreeMap<String, usize>, Vec<String>)> = Mutex::new((BTreeMap::new(), vec![]));

pub fn check(n: &dyn Names, c: &str, before: &[S], after: &[S], kinds: (&HashMap<String, String>, &HashMap<String, String>), given: &HashSet<String>, clean: bool) {
    let mut out = "the same".to_string();
    let mut wrong = None;
    let mut ran = 0;
    for seed in 1..=24u64 {
        let seed = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let (want, class) = run(n, before, kinds.0, given, seed);
        let want = match want {
            Ok(w) => w,
            Err(w) => {
                out = format!("before: {w}");
                continue;
            }
        };
        // (Thing)x also stops there, but it doesn't look like it in here
        if class && want.last().is_some_and(|w| w == "throw") {
            continue;
        }
        let (got, _) = run(n, after, kinds.1, given, seed);
        match got {
            Ok(g) if g == want => ran += 1,
            Ok(g) => {
                wrong = Some(format!("{c}\nwant {want:#?}\ngot {g:#?}"));
                break;
            }
            Err(w) => out = format!("after: {w}"),
        }
    }
    let mut all = ALL.lock().unwrap();
    if wrong.is_some() {
        out = "WRONG".into();
    } else if ran > 0 {
        out = "the same".into();
    }
    *all.0.entry(format!("{} {out}", if clean { "clean" } else { "leftovers" })).or_default() += 1;
    if all.1.len() < 500 {
        all.1.extend(wrong.filter(|w| w.len() < 20_000).map(|w| format!("{} {w}", if clean { "clean" } else { "leftovers" })));
    }
}

/// a class with its <T>s filled in has its own numbers
const FILLED: u32 = 1 << 30;

#[test]
fn every_method_of_a_real_game() {
    let Ok(game) = std::env::var("UNMETA_CHECK") else { return };
    let to = std::env::temp_dir().join(format!("unmeta-check-{}", std::process::id()));
    crate::run(game.split(',').chain([to.to_str().unwrap(), "--source"]).map(String::from).collect());
    let _ = std::fs::remove_dir_all(&to);
    let all = ALL.lock().unwrap();
    println!("{:#?}", all.0);
    if let Ok(f) = std::env::var("UNMETA_WRONG") {
        std::fs::write(f, all.1.join("\n\u{1}\n")).unwrap();
    }
}

/// the ones from the made-up game, every time
#[test]
fn every_method_of_the_fake_one() {
    let mut n = 0;
    for c in include_str!("../../tests/fake/ghidra.txt").split('\u{1}').filter_map(|p| Some(p.split_once('\n')?.1)).filter(|c| c.contains('{')) {
        n += translate(c, 33, &same::Fake).is_some() as usize;
    }
    let all = ALL.lock().unwrap();
    assert!(n >= 71 && all.1.is_empty(), "{n} {:#?}\n{}", all.0, all.1.join("\n"));
}
