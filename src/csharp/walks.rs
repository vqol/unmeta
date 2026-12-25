//! `foreach` over a List or a Dictionary. those walk through with a struct that lives on the stack, so ghidra shows a few loose variables:
//! where one sits is in its name, so that says which part of the struct it is. all of them have to add up, or everything stays how it is
use super::*;

/// what goes into an S::Each for those: the list, and which way through it
pub const LIST: &str = "walked";
/// for as long as it's being put together: a part of the struct that start number 5 made
const PIECE: &str = "piece of";
const START: &str = "start of";

/// the list somebody wrote in the foreach
pub fn list(x: &X) -> &X {
    match x {
        X::Call(f, a) if name(f) == Some(LIST) => bare_all(&a[0]),
        x => x,
    }
}

/// uStack_60: 0x60 below the top
pub fn place(v: &str) -> Option<i64> {
    i64::from_str_radix(v.split_once("Stack_")?.1, 16).ok()
}
fn number(n: i64) -> X {
    X::Num(n.to_string())
}
fn call(f: &str, a: Vec<X>) -> X {
    X::Call(Box::new(X::Name(f.into())), a)
}
fn put(v: &str, x: X) -> S {
    S::Do(X::Bin("=", Box::new(X::Name(v.into())), Box::new(x)))
}
fn stored(s: &S) -> Option<(&str, &X)> {
    match s {
        S::Do(X::Bin("=", v, x)) => Some((name(v)?, x)),
        _ => None,
    }
}
fn piece(x: &X) -> Option<(usize, i64)> {
    match bare_all(x) {
        X::Call(f, a) if name(f) == Some(PIECE) => match &a[..] {
            [X::Num(n), X::Num(k), ..] => Some((n.parse().ok()?, k.parse().ok()?)),
            _ => None,
        },
        _ => None,
    }
}
/// CONCAT44(b, a): 8 bytes from two halves, the first one is the last
fn halves(x: &mut X) -> Option<(&mut X, &mut X)> {
    match x {
        X::Call(f, a) if name(f) == Some("CONCAT44") => match &mut a[..] {
            [b, a] => Some((a, b)),
            _ => None,
        },
        X::Cast(k, x) if size(k) == Some(8) => halves(x),
        _ => None,
    }
}
fn fine(x: &X) -> bool {
    quiet(x) || piece(x).is_some() || halves(&mut x.clone()).is_some_and(|(a, b)| fine(a) && fine(b))
}
/// both halves are from the same place? then it's one piece, that also has what's 4 further
fn whole(x: &mut X) {
    let Some((a, b)) = halves(x) else { return };
    if let (Some((n, k)), Some(b)) = (piece(a), piece(b)) {
        if b == (n, k + 4) {
            *x = call(PIECE, vec![number(n as i64), number(k), number(4)]);
        }
    }
}
/// `goto top;` where that's the next round. how many there were
fn again(b: &mut [S], top: &str) -> usize {
    b.iter_mut().map(|s| match s {
        S::Goto(l) if l == top => {
            *s = S::Continue;
            1
        }
        S::If(_, yes, no) => again(yes, top) + again(no, top),
        S::Switch(_, b) => again(b, top),
        _ => 0,
    }).sum()
}
/// goes somewhere else at the end, never on to the next line
fn leaves(b: &[S]) -> bool {
    b.last().is_some_and(|s| matches!(s, S::Return(_) | S::Break | S::Continue | S::Goto(_)) || stops(s))
}
/// is there one of those that's for the loop this is in?
fn has(b: &[S], what: &S) -> bool {
    b.iter().any(|s| s == what || match s {
        S::If(_, yes, no) => has(yes, what) || has(no, what),
        // continue goes right through a switch
        S::Switch(_, b) => *what == S::Continue && has(b, what),
        _ => false,
    })
}
fn instead(b: &mut Vec<S>, new: &[S]) {
    let mut i = 0;
    while i < b.len() {
        match &mut b[i] {
            S::Break => {
                b.splice(i..=i, new.iter().cloned());
                i += new.len();
                continue;
            }
            S::If(_, yes, no) => {
                instead(yes, new);
                instead(no, new);
            }
            _ => {}
        }
        i += 1;
    }
}
/// any loop as what's inside of a `while (true)`. when the first thing in there is a loop too, going round that one is the same as going round this one
fn flat(s: &S) -> Option<Vec<S>> {
    let mut b = match s {
        S::While(X::Name(t), b) if t == "true" => b.clone(),
        S::While(c, b) => [vec![S::If(not(c), vec![S::Break], vec![])], b.clone()].concat(),
        S::Until(b, c) if !has(b, &S::Continue) => [b.clone(), vec![S::If(not(c), vec![S::Break], vec![])]].concat(),
        _ => return None,
    };
    while let Some(first) = b.first().filter(|s| matches!(s, S::While(..) | S::Until(..))) {
        let mut inner = match first {
            S::Until(b, c) if !has(b, &S::Continue) && !has(b, &S::Break) => [b.clone(), vec![S::If(c.clone(), vec![S::Continue], vec![])]].concat(),
            // nobody gets out of that one
            S::While(X::Name(t), b) if t == "true" && !has(b, &S::Break) => {
                let mut b = b.clone();
                b.push(S::Continue);
                return Some(b);
            }
            _ => return Some(b),
        };
        inner.extend_from_slice(&b[1..]);
        b = inner;
    }
    Some(b)
}

pub fn size(kind: &str) -> Option<u32> {
    Some(match kind {
        k if k.ends_with('*') => 8,
        "long" | "ulong" | "longlong" | "ulonglong" | "double" | "undefined8" => 8,
        "int" | "uint" | "float" | "undefined4" => 4,
        "short" | "ushort" | "undefined2" | "wchar16" => 2,
        "bool" | "char" | "uchar" | "byte" | "sbyte" | "undefined1" | "undefined" => 1,
        _ => return None,
    })
}

/// `Step(&stack, .., gen_5)`: which one, on what, and the list if it's the first step
pub fn step<'a>(n: &dyn Names, x: &'a X) -> Option<(Walk, &'a str, Option<&'a X>, u32)> {
    let X::Call(f, args) = x else { return None };
    let gen = id(name(bare_all(args.last()?))?, "gen_")?;
    let w = n.walk(gen).filter(|_| who(n, f, args).is_some())?;
    // auStack_48 is a few bytes ghidra knows nothing about, and with those the name is where they are
    let v = match bare_all(&args[0]) {
        X::Un("&", v) => &**v,
        X::Name(v) if v.starts_with('a') => bare_all(&args[0]),
        _ => return None,
    };
    let v = name(v).filter(|v| place(v).is_some())?;
    match (w.step, &args[1..]) {
        (Step::Start, [l, _]) => Some((w, v, Some(l), gen)),
        (Step::Next | Step::End, [_]) => Some((w, v, None, gen)),
        _ => None,
    }
}

/// yes = it asks if this is true, no = if it isn't
fn asks(c: &X, of: &X) -> Option<bool> {
    if c == of {
        return Some(true);
    }
    match c {
        X::Un("!", a) => asks(a, of).map(|x| !x),
        X::Cast(k, a) if k == "bool" => asks(a, of),
        X::Bin("&", a, k) if matches!(&**k, X::Num(k) if count(k) == Some(1)) => asks(a, of),
        X::Bin(o @ ("==" | "!="), a, z) if zero(z) => asks(a, of).map(|x| x == (*o == "!=")),
        _ => None,
    }
}

/// how far into something a pointer goes: the variable, and how many bytes
fn along(n: &dyn Names, kinds: &HashMap<String, String>, x: &X) -> Option<(String, u32)> {
    let many = |x: &X| if let X::Num(k) = x { u32::try_from(count(k)?).ok() } else { None };
    // what one step is
    let step = |x: &X| -> Option<u32> {
        let k = match x {
            X::Name(v) => kinds.get(v)?,
            X::Cast(k, _) => k,
            _ => return None,
        };
        match k.strip_suffix('*') {
            Some(k) => id(k, "T_").map_or_else(|| size(k), |c| n.how_big(c)),
            None => size(k).filter(|s| *s == 8).map(|_| 1),
        }
    };
    match x {
        X::Name(v) => Some((v.clone(), 0)),
        X::Cast(k, a) if size(k) == Some(8) => along(n, kinds, a),
        X::Bin("+", a, k) => {
            let (v, at) = along(n, kinds, a)?;
            Some((v, at.checked_add(many(k)?.checked_mul(step(a)?)?)?))
        }
        X::Un("&", a) => match &**a {
            X::Dot(b, f) if matches!(&f[..], "klass" | "monitor") => {
                let X::At(p, k) = &**b else { return None };
                let (v, at) = along(n, kinds, p)?;
                Some((v, at.checked_add(many(k)?.checked_mul(step(p)?)?)?.checked_add(if f == "monitor" { 8 } else { 0 })?))
            }
            _ => None,
        },
        _ => None,
    }
}
/// the same for something that gets read or written: the variable, how far, and what it reads there
pub fn far(n: &dyn Names, kinds: &HashMap<String, String>, x: &X) -> Option<(String, u32, String)> {
    let kind = |x: &X| match x {
        X::Name(v) => kinds.get(v).cloned(),
        X::Cast(k, _) => Some(k.clone()),
        _ => None,
    };
    match x {
        X::Un("*", a) => {
            let to = kind(a)?.strip_suffix('*')?.to_string();
            along(n, kinds, a).map(|(v, at)| (v, at, to))
        }
        X::Dot(a, _) if matches!(&**a, X::At(..)) => along(n, kinds, &X::Un("&", Box::new(x.clone()))).map(|(v, at)| (v, at, "undefined8".into())),
        X::At(a, k) if !kind(a)?.starts_with("A_") => {
            let to = kind(a)?.strip_suffix('*')?.to_string();
            along(n, kinds, &X::Bin("+", a.clone(), k.clone())).map(|(v, at)| (v, at, to))
        }
        _ => None,
    }
}

struct Begun {
    walk: Walk,
    list: X,
    gen: u32,
    /// the pieces that say where it is. those all have to come along
    has: Vec<i64>,
    /// where the first step puts it
    top: i64,
}

impl Work<'_> {
    pub(super) fn walks(&mut self, b: &mut Vec<S>) {
        let mut any = false;
        each(b, &mut |x| any |= step(self.n, x).is_some_and(|s| s.0.step == Step::Start));
        if !any {
            return;
        }
        let (mut new, kinds) = (b.clone(), self.kinds.clone());
        match self.walked(&mut new) {
            Ok(()) => *b = new,
            Err(_why) => {
                self.kinds = kinds;
                #[cfg(test)]
                if std::env::var("UNMETA_WALKS").is_ok() {
                    eprintln!("walk: {_why} m_{}", self.me.unwrap_or(0));
                }
            }
        }
    }

    /// everything on the stack from there on, and how far in
    fn within(&self, v: &str, size: u32) -> Vec<(String, i64)> {
        let top = place(v).unwrap_or(0);
        let mut all: Vec<_> = self.kinds.keys().filter_map(|k| Some((k.clone(), top - place(k)?))).filter(|k| (0..size as i64).contains(&k.1)).collect();
        all.sort_by(|a, b| (a.1, &a.0).cmp(&(b.1, &b.0)));
        all
    }

    fn forget(&self, b: &mut Vec<S>, vars: &std::collections::BTreeSet<String>, home: &std::collections::BTreeSet<String>) {
        let mut seen = vec![];
        each(b, &mut |x| if let X::Un("&", a) = x {
            seen.extend(name(if let X::Dot(a, _) = &**a { a } else { a }).and_then(place));
        });
        let mut own = vec![];
        each(b, &mut |x| own.extend(step(self.n, x).and_then(|s| place(s.1))));
        seen.retain(|p| !own.contains(p));
        for v in vars {
            // whoever gets the address of what's in front of it could look at this too
            let near = !home.contains(v) && place(v).is_some_and(|v| seen.iter().any(|p| (1..0x60).contains(&(p - v))));
            alive::forget(b, v, &|x| if near { piece(x).is_some() } else { fine(x) });
        }
    }

    fn walked(&mut self, b: &mut Vec<S>) -> Result<(), &'static str> {
        // what the first step does, written out: it fills all of these
        let mut begun: Vec<Begun> = vec![];
        let mut vars = std::collections::BTreeSet::new();
        lists(b, &mut |b| {
            let mut i = 0;
            while i < b.len() {
                i += 1;
                let S::Do(x) = &b[i - 1] else { continue };
                let Some((walk, v, l, gen)) = step(self.n, x) else { continue };
                match (walk.step, l) {
                    // those have nothing to clean up
                    (Step::End, _) => {
                        b.remove(i - 1);
                        i -= 1;
                    }
                    (Step::Start, Some(l)) => {
                        let n = number(begun.len() as i64);
                        let mut new = vec![S::Do(call(START, vec![n.clone()]))];
                        let mut has = vec![];
                        for (v, k) in self.within(v, walk.size) {
                            if k < walk.at as i64 {
                                has.push(k);
                            }
                            new.push(put(&v, call(PIECE, vec![n.clone(), number(k)])));
                            vars.insert(v);
                        }
                        begun.push(Begun { list: l.clone(), top: place(v).unwrap_or(0), walk, gen, has });
                        let many = new.len();
                        b.splice(i - 1..i, new);
                        i += many - 1;
                    }
                    _ => {}
                }
            }
        });
        // and most of the time all of that gets copied to where it stays
        lists(b, &mut |b| {
            for i in 0..b.len() {
                let Some((v, x)) = stored(&b[i]).filter(|s| piece(s.1).is_some()).map(|(v, x)| (v.to_string(), x.clone())) else { continue };
                for s in &mut b[i + 1..] {
                    if let S::Do(X::Bin("=", _, from)) = s {
                        if let Some((a, z)) = halves(from) {
                            for half in [a, z] {
                                if name(bare_all(half)) == Some(&v) {
                                    *half = x.clone();
                                }
                            }
                        }
                        whole(from);
                    }
                    if !stored(s).is_some_and(|s| fine(s.1)) && !matches!(s, S::Do(X::Call(f, _)) if name(f) == Some(START)) {
                        break;
                    }
                    if let S::Do(X::Bin("=", _, from)) = s {
                        if name(bare_all(from)) == Some(&v) {
                            **from = x.clone();
                        }
                    }
                    if stored(s).is_some_and(|s| s.0 == v) {
                        break;
                    }
                }
            }
        });
        self.forget(b, &vars, &Default::default());
        // the ones a loop really walks with
        let mut home = std::collections::BTreeSet::new();
        for n in 0..begun.len() {
            let (mut found, mut why) = (0, Ok(()));
            let mut jumps: HashMap<String, usize> = HashMap::new();
            lists_ref(b, &mut |s| if let S::Goto(l) = s { *jumps.entry(l.clone()).or_default() += 1 });
            // the list this one is in
            let mut go = |b: &mut Vec<S>| {
                let me = S::Do(call(START, vec![number(n as i64)]));
                if let (Some(i), Ok(())) = (b.iter().position(|s| *s == me), why) {
                    found += 1;
                    why = self.turn(b, i, n, &begun[n], &mut home, &jumps);
                }
            };
            lists(b, &mut go);
            why?;
            if found != 1 {
                return Err("nowhere");
            }
        }
        // nobody wants those anymore. if somebody does, something isn't what it looked like. the first copy is different, ghidra can use
        // that spot for something else later. nothing of the list is left in there, that's enough
        vars.extend(home.iter().cloned());
        self.forget(b, &vars, &home);
        let mut left = false;
        each(b, &mut |x| left |= name(x).is_some_and(|x| home.contains(x) && place(x).is_some() || x == PIECE || x == START) || step(self.n, x).is_some());
        #[cfg(test)]
        if left && std::env::var("UNMETA_WALKS").is_ok() {
            lists_ref(b, &mut |s| {
                let mut hit = false;
                match s {
                    S::Do(x) | S::Return(Some(x)) => each_x(x, &mut |x| hit |= name(x).is_some_and(|x| home.contains(x) && place(x).is_some() || x == PIECE || x == START) || step(self.n, x).is_some()),
                    S::If(c, ..) | S::While(c, _) | S::Until(_, c) => each_x(c, &mut |x| hit |= name(x).is_some_and(|x| home.contains(x) && place(x).is_some())),
                    _ => {}
                }
                if hit {
                    eprintln!("left: m_{} {}", self.me.unwrap_or(0), format!("{s:?}").chars().take(260).collect::<String>());
                }
            });
        }
        if left { Err("still needed") } else { Ok(()) }
    }

    /// `*(long *)((long)coin + 16)`: now that we know what a coin is, that's a field. now = what the variables ghidra had really are
    fn settle(&self, x: &mut X, now: &HashMap<String, X>) {
        if let Some((v, at, to)) = far(self.n, &self.kinds, x).filter(|f| now.contains_key(&f.0)) {
            let new = bare_all(&now[&v]).clone();
            let kind = self.kind(&new).unwrap_or_default();
            if at == 0 && kind.ends_with('*') && size(&to) == Some(8) {
                *x = X::Dot(Box::new(new), "klass".into());
            } else if let Some((f, many)) = id(kind.strip_suffix('*').unwrap_or(""), "T_").and_then(|c| self.n.field_at(c, at)) {
                // a float that gets read as an int isn't that number
                let dot = |k: &str| k == "float" || k == "double";
                if size(&to) == Some(many) && self.n.field(f).and_then(|f| c_kind(&f.1)).is_some_and(|k| dot(&k) == dot(&to) || to.starts_with("undefined")) {
                    *x = X::Dot(Box::new(new), format!("f_{f}"));
                }
            }
        }
    }

    /// b[i] is where it starts
    fn turn(&mut self, b: &mut Vec<S>, i: usize, n: usize, me: &Begun, vars: &mut std::collections::BTreeSet<String>, jumps: &HashMap<String, usize>) -> Result<(), &'static str> {
        let (mut home, mut at, mut there) = (None, i + 1, vec![]);
        while let Some((v, x)) = b.get(at).and_then(stored).filter(|s| fine(s.1)) {
            if let Some((m, k)) = piece(x) {
                let top = place(v).ok_or("a piece somewhere else")? + k;
                if m != n || home.is_some_and(|h| h != top) {
                    return Err("two in one");
                }
                home = Some(top);
                there.push(k);
                // both halves
                if matches!(bare_all(x), X::Call(_, a) if a.len() == 3) {
                    there.push(k + 4);
                }
            }
            // the list could be in there
            if uses(&[S::Do(me.list.clone())], &X::Name(v.into())) > 0 {
                return Err("the list changes");
            }
            at += 1;
        }
        // when it just stays where it was, all of it is there
        let home = home.filter(|h| *h == me.top || me.has.contains(&0) && me.has.iter().all(|k| there.contains(k))).ok_or("no pieces")?;
        let all: Vec<String> = self.within(&format!("Stack_{home:x}"), me.walk.size).into_iter().map(|v| v.0).collect();
        if b[i + 1..at].iter().filter_map(stored).any(|(v, x)| piece(x).is_none() && all.iter().any(|a| a == v)) {
            return Err("somebody else writes in there");
        }
        let end_of_start = at;
        let mut tops = vec![];
        while let Some(S::Label(l)) = b.get(at) {
            tops.push(l.clone());
            at += 1;
        }
        let mut inside = b.get(at).and_then(flat).ok_or("no loop")?;
        if tops.iter().any(|l| again(&mut inside, l) != jumps.get(l).copied().unwrap_or(0)) {
            return Err("somebody comes back");
        }
        // things that get ready for the next one, those happen every time
        let ready = inside.iter().take_while(|s| stored(s).is_some_and(|s| quiet(s.1))).count();
        let (ready, inside) = inside.split_at(ready);
        let next = |x: &X| step(self.n, x).is_some_and(|(w, v, ..)| w.step == Step::Next && place(v) == Some(home) && Walk { step: Step::Start, ..w } == me.walk);
        // `ok = Next(); some = now; if (!ok) ..`
        let (flag, mut from) = match inside.first() {
            Some(S::Do(X::Bin("=", v, x))) if next(x) && name(v).is_some_and(|v| self.kinds.contains_key(v)) => ((**v).clone(), 1),
            Some(S::If(c, ..)) => {
                let mut hit = None;
                each_x(c, &mut |x| if next(x) { hit = Some(x.clone()) });
                (hit.ok_or("no next")?, 0)
            }
            _ => return Err("no next"),
        };
        let mut early = vec![];
        while let Some((v, x)) = inside.get(from).and_then(stored).filter(|s| fine(s.1)) {
            if flag == X::Name(v.into()) {
                return Err("no question");
            }
            early.push((v.to_string(), x.clone()));
            from += 1;
        }
        let Some(S::If(c, yes, no)) = inside.get(from) else { return Err("no question") };
        if ready.iter().any(|s| stored(s).is_some_and(|s| uses(&[S::Do(me.list.clone())], &X::Name(s.0.into())) > 0)) {
            return Err("the list changes");
        }
        let on = asks(c, &flag).ok_or("another question")?;
        let rest = &inside[from + 1..];
        let (mut body, mut end) = match (on, no.is_empty()) {
            (false, _) if leaves(yes) => ([no, rest].concat(), yes.clone()),
            (true, false) if leaves(no) => ([yes, rest].concat(), no.clone()),
            (true, true) if leaves(yes) && leaves(rest) => (yes.clone(), rest.to_vec()),
            _ => return Err("no way out"),
        };
        let out = end.last() == Some(&S::Break);
        if out {
            end.pop();
        }
        if has(&end, &S::Break) || has(&end, &S::Continue) {
            return Err("no way out");
        }

        // what's in the struct, for whoever reads it
        let now = format!("walk_{n}");
        let kind = match &me.walk.kind {
            Some(l) => c_kind(l).ok_or("odd kind")?,
            None => "var".into(),
        };
        self.kinds.insert(now.clone(), kind.clone());
        let mut has_now: HashMap<String, X> = HashMap::new();
        // an int that ghidra has as the first half of something
        let mut half: HashMap<String, (u32, X)> = HashMap::new();
        // and what's in the second half, uStack_60._4_4_
        let mut later: HashMap<(String, String), X> = HashMap::new();
        let mut first = vec![];
        for (v, k) in self.within(&format!("Stack_{home:x}"), me.walk.size) {
            vars.insert(v.clone());
            let (of, k) = (self.kinds[&v].clone(), k - me.walk.at as i64);
            let same = |k: &str, x: X| {
                let long = matches!(&of[..], "long" | "ulong" | "undefined8") && k.ends_with('*');
                if long { X::Cast("long".into(), Box::new(x)) } else { x }
            };
            if k == 0 && me.walk.parts.is_empty() && size(&of) > Some(me.walk.each) {
                half.insert(v.clone(), (me.walk.each, X::Name(now.clone())));
            } else if k == 0 && (of == kind || me.walk.parts.is_empty() && size(&of) == Some(me.walk.each)) {
                has_now.insert(v.clone(), same(&kind, X::Name(now.clone())));
            }
            // with more than one thing in there: a variable can be one of them, or two that are next to each other
            for (at, many, name, l) in &me.walk.parts {
                let (o, wide) = (*at as i64 - k, size(&of).unwrap_or(0));
                if k < 0 || o < 0 || o + *many as i64 > wide as i64 || has_now.contains_key(&v) {
                    continue;
                }
                let l = c_kind(l).ok_or("odd kind")?;
                let mut part = X::Dot(Box::new(X::Name(now.clone())), name.clone());
                if me.walk.kind.is_none() {
                    let own = format!("walk_{n}_{name}");
                    if !self.kinds.contains_key(&own) {
                        self.kinds.insert(own.clone(), l.clone());
                        first.push(put(&own, part));
                    }
                    part = X::Name(own);
                }
                if o > 0 {
                    later.insert((v.clone(), format!("_{o}_{many}_")), part);
                } else if wide != *many {
                    half.insert(v.clone(), (*many, part));
                } else {
                    has_now.insert(v.clone(), same(&l, part));
                }
            }
        }
        let mut writes = false;
        let mine = |x: &X| name(if let X::Dot(a, _) = x { a } else { x }).is_some_and(|a| all.iter().any(|v| v == a));
        each(inside, &mut |x| writes |= match x {
            X::Bin(o, a, _) => power(o) == 1 && mine(a),
            X::Un("++" | "--", a) | X::Post(a, _) => mine(a),
            X::Un("&", a) => matches!(&**a, X::Dot(..)) && mine(a) || name(a).is_some_and(|a| has_now.contains_key(a) || half.contains_key(a)),
            _ => false,
        });
        if writes {
            return Err("somebody else writes in there");
        }
        // at the end there's nothing in it anymore
        if let X::Name(v) = &flag {
            first.push(put(v, X::Name("true".into())));
            end.insert(0, put(v, X::Name("false".into())));
        }
        // `thing2 = thing`, and nobody writes in thing2 til the next round: that's just a second name for it
        for (v, x) in &early {
            let to = X::Name(v.clone());
            let Some(new) = name(x).and_then(|x| has_now.get(x)).map(|x| bare_all(x).clone()) else { continue };
            if calls::changes(&body, &to) || has_now.contains_key(v) || half.contains_key(v) {
                continue;
            }
            match (size(&self.kinds[v]), self.kind(&new)) {
                (Some(8), Some(k)) if k.ends_with('*') && self.kinds[v].ends_with('*') => drop(has_now.insert(v.clone(), new)),
                (Some(8), Some(k)) if k.ends_with('*') => drop(has_now.insert(v.clone(), X::Cast("long".into(), Box::new(new)))),
                (_, Some(k)) if k == self.kinds[v] => drop(has_now.insert(v.clone(), new)),
                _ => {}
            }
        }
        let own: Vec<String> = self.kinds.keys().filter(|k| **k == now || k.starts_with(&format!("{now}_"))).cloned().collect();
        let fill = |b: &mut [S]| {
            change(b, &mut |x| self.settle(x, &has_now));
            // how far [3] is depends on what ghidra thought it was
            change(b, &mut |x| if let X::At(a, _) = x {
                if let Some(k) = name(a).filter(|a| has_now.contains_key(*a)).and_then(|a| self.kinds.get(a)).filter(|k| !k.starts_with("A_")) {
                    **a = X::Cast(k.clone(), Box::new(bare_all(&has_now[name(a).unwrap()]).clone()));
                }
            });
            change(b, &mut |x| match x {
                // only the first half of it
                X::Cast(k, a) if name(a).and_then(|a| half.get(a)).is_some_and(|h| size(k) == Some(h.0)) => **a = half[name(a).unwrap()].1.clone(),
                X::Bin("&", a, m) if matches!(&**m, X::Num(m) if m.trim_end_matches(['U', 'u', 'L']) == "0xffffffff") && name(a).and_then(|a| half.get(a)).is_some_and(|h| h.0 == 4) => *x = half[name(a).unwrap()].1.clone(),
                X::Dot(a, f) if name(a).and_then(|a| half.get(a)).is_some_and(|h| *f == format!("_0_{}_", h.0)) => *x = half[name(a).unwrap()].1.clone(),
                X::Dot(a, f) if f.starts_with('_') && name(a).is_some() => if let Some(new) = later.get(&(name(a).unwrap().into(), f.clone())) { *x = new.clone() },
                x => if let Some(new) = name(x).and_then(|x| has_now.get(x)) { *x = new.clone() },
            });
            change(b, &mut |x| if let X::Bin("==" | "!=", a, z) = x {
                if zero(z) && name(bare_all(a)).is_some_and(|a| own.iter().any(|o| o == a)) {
                    **a = bare_all(a).clone();
                }
            });
        };
        for (k, (v, x)) in early.into_iter().enumerate() {
            let mut none = x.clone();
            change_x(&mut none, &mut |x| if name(x).is_some_and(|x| has_now.contains_key(x)) { *x = X::Num("0".into()) });
            end.insert(k + matches!(flag, X::Name(_)) as usize, put(&v, none));
            // that's where the second name gets its thing, not where it's used
            let mut x = [S::Do(x)];
            fill(&mut x);
            if let [S::Do(x)] = x {
                first.push(put(&v, x));
            }
        }
        fill(&mut body);
        body.splice(0..0, ready.iter().cloned().chain(first));
        end.splice(0..0, ready.iter().cloned());
        // a break goes past what only happens when it got to the end
        let mut after = b[at + 1..].to_vec();
        if has(&body, &S::Break) && !(out && end.is_empty()) {
            let label = match end.last() {
                Some(S::Goto(l)) => after.iter().position(|s| *s == S::Label(l.clone())).map(|k| (k, S::Goto(l.clone()))),
                _ => None,
            };
            let cut = label.as_ref().map_or(after.len(), |l| l.0);
            let mut many = 0;
            lists_ref(&body, &mut |s| many += (*s == S::Break) as usize);
            let odd = has(&after[..cut], &S::Break) || has(&after[..cut], &S::Continue) || after[..cut].iter().any(|s| matches!(s, S::Label(_) | S::Case(_)));
            if !out && !odd && (many == 1 || cut < 2) && (label.is_some() || leaves(&after)) {
                let mut new: Vec<S> = after.drain(..cut).collect();
                new.extend(label.map(|l| l.1).filter(|_| !leaves(&new)));
                instead(&mut body, &new);
            } else {
                let l = format!("past_{n}");
                instead(&mut body, &[S::Goto(l.clone())]);
                end.push(S::Label(l));
            }
        }
        let list = call(LIST, vec![me.list.clone(), X::Name(format!("gen_{}", me.gen))]);
        let mut new: Vec<S> = b[i + 1..end_of_start].iter().filter(|s| !stored(s).is_some_and(|s| piece(s.1).is_some())).cloned().collect();
        new.push(S::Each(X::Name(now), list, body));
        new.append(&mut end);
        new.append(&mut after);
        b.splice(i.., new);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// what a method with that in it looks like
    fn say(body: &str) -> String {
        let c = format!("int m_5(T_33 *this,G_9 *l,int x,void *method)\n{{\n  bool ok;\n  int k;\n  T_33 *p;\n  long q;\n  undefined8 uStack_90;\n  undefined8 uStack_88;\n  T_33 *pTStack_80;\n  undefined8 uStack_60;\n  undefined8 uStack_58;\n  T_33 *pTStack_50;\n  T_33 *pTStack_48;\n  undefined8 uStack_40;\n  undefined auStack_b8 [16];\n  T_33 *pTStack_a8;\n  int iStack_f0;\n  undefined4 uStack_ec;\n  undefined8 uStack_e8;\n  T_33 *pTStack_e0;\n  undefined8 uStack_130;\n  undefined8 uStack_128;\n  undefined8 uStack_120;\n{body}\n}}\n");
        let d = translate(&c, 33, &same::Fake).expect("can't read that");
        let all = all::ALL.lock().unwrap();
        assert!(all.1.is_empty(), "{}", all.1.join("\n"));
        d.body.split_whitespace().collect::<Vec<_>>().join(" ")
    }
    const COPY: &str = "uStack_60 = 0; uStack_58 = 0; pTStack_50 = (T_33 *)0x0; generic_195(&uStack_90,l,gen_195); uStack_58 = uStack_88; uStack_60 = uStack_90; pTStack_50 = pTStack_80;";
    const LOOP: &str = "while (ok = generic_196(&uStack_60,gen_196), ok) { m_7(pTStack_50,1,0); } generic_197(&uStack_60,gen_197); return x;";

    #[test]
    fn list() {
        let want = "foreach (Type33 type33 in thing) { type33.Method7(1); } return num;";
        assert_eq!(say(&format!("{COPY}{LOOP}")), want);
        // it stays where it is, and the other way to write that loop
        let same = "generic_195(&uStack_60,l,gen_195); while (true) { ok = generic_196(&uStack_60,gen_196); p = pTStack_50; if (!ok) break; m_7(p,1,0); } generic_197(&uStack_60,gen_197); return x;";
        assert_eq!(say(same), want);
        // it stops for nothing by itself, but not when something else comes first
        assert_eq!(say(&format!("if (l == (G_9 *)0x0) {{ stop_null_1(); }} {COPY}{LOOP}")), want);
        assert!(say(&format!("if (l == (G_9 *)0x0) {{ stop_null_1(); }} m_7(this,1,0); {COPY}{LOOP}")).starts_with("if (thing == null) {"));
        // out of the middle of it
        let out = "generic_195(&uStack_60,l,gen_195); do { ok = generic_196(&uStack_60,gen_196); if (!ok) { generic_197(&uStack_60,gen_197); return x; } k = m_7(pTStack_50,1,0); } while (k != 3); generic_197(&uStack_60,gen_197); return 9;";
        let s = say(out);
        assert!(s.starts_with("foreach (") && s.contains("if (num == 3) { return 9; }") && s.ends_with("return num2;") && !s.contains("goto"), "{s}");
        // two loops that both start with the next one
        let two = "generic_195(&uStack_60,l,gen_195); do { do { ok = generic_196(&uStack_60,gen_196); if (!ok) { return x; } k = m_7(pTStack_50,1,0); } while (k == 3); k = m_8(pTStack_50,k,0); } while (k != 4); return 9;";
        let s = say(two);
        assert!(s.starts_with("foreach (") && !s.contains("goto") && !s.contains("while"), "{s}");
    }

    #[test]
    fn chunk() {
        // when nobody looks at the start of it, that's one piece
        let c = "generic_195(auStack_b8,l,gen_195); while (ok = generic_196(auStack_b8,gen_196), ok) { m_7(pTStack_a8,1,0); } generic_197(auStack_b8,gen_197); return x;";
        assert_eq!(say(c), "foreach (Type33 type33 in thing) { type33.Method7(1); } return num;");
        for (from, to) in [("m_7(pTStack_a8,1,0);", "m_7(pTStack_a8,1,0); auStack_b8[3] = 1;"), ("return x;", "m_7(auStack_b8,1,0); return x;")] {
            let s = say(&c.replacen(from, to, 1));
            assert!(!s.contains("foreach"), "{to}: {s}");
        }
    }

    #[test]
    fn same_spot() {
        // the first copy is done, and then that spot gets used again
        let s = say(&format!("{COPY}{LOOP}").replacen("return x;", "uStack_90 = 3; m_9(this,(int)uStack_90,0); return x;", 1));
        assert!(s.starts_with("foreach (") && s.contains("Method9("), "{s}");
        // before anything new is in there it's still about the list
        let s = say(&format!("{COPY}{LOOP}").replacen("return x;", "m_9(this,(int)uStack_90,0); uStack_90 = 3; return x;", 1));
        assert!(!s.contains("foreach"), "{s}");
    }

    #[test]
    fn halves() {
        // two halves that get put together again
        let c = "generic_195(&iStack_f0,l,gen_195); uStack_60 = CONCAT44(uStack_ec,iStack_f0); uStack_58 = uStack_e8; pTStack_50 = pTStack_e0; ";
        let want = "foreach (Type33 type33 in thing) { type33.Method7(1); } return num;";
        assert_eq!(say(&format!("{c}{LOOP}")), want);
        for (from, to) in [("uStack_ec,iStack_f0", "iStack_f0,uStack_ec"), ("uStack_ec,iStack_f0", "0,iStack_f0"), ("uStack_ec,iStack_f0", "uStack_e8,iStack_f0"), ("CONCAT44(uStack_ec,iStack_f0)", "iStack_f0")] {
            let s = say(&format!("{c}{LOOP}").replacen(from, to, 1));
            assert!(!s.contains("foreach"), "{to}: {s}");
        }
    }

    #[test]
    fn back_to_the_top() {
        // goto the line right before a loop is the next round
        let c = "generic_195(&uStack_60,l,gen_195); top: while (ok = generic_196(&uStack_60,gen_196), ok) { k = m_7(pTStack_50,1,0); if (k == 3) goto top; m_8(pTStack_50,k,0); } generic_197(&uStack_60,gen_197); return x;";
        let s = say(c);
        assert!(s.starts_with("foreach (") && !s.contains("goto") && !s.contains("top"), "{s}");
        // but not when somebody comes back later
        let s = say(&c.replacen("return x;", "x = x + 1; if (x < 9) goto top; return x;", 1));
        assert!(!s.contains("foreach"), "{s}");
    }

    #[test]
    fn dictionary() {
        let s = say("generic_295(&uStack_60,l,gen_295); while (ok = generic_296(&uStack_60,gen_296), ok) { m_7(pTStack_48,(int)pTStack_50,0); } generic_297(&uStack_60,gen_297); return x;");
        assert!(s.starts_with("foreach (var pair in thing) {") && s.contains("pair.Key") && s.contains("pair.Value"), "{s}");
    }

    #[test]
    fn two_in_one_variable() {
        // two ints in 8 bytes
        let c = "generic_395(&uStack_130,l,gen_395); while (ok = generic_396(&uStack_130,gen_396), ok) { m_7(this,uStack_120._4_4_,0); m_8(this,uStack_120 & 0xffffffff,0); m_7(this,(int)uStack_120,0); m_8(this,uStack_120._0_4_,0); } generic_397(&uStack_130,gen_397); return x;";
        let s = say(c);
        assert_eq!(s, "foreach (var pair in thing) { int key = pair.Key; int value = pair.Value; Method7(value); Method8(key); Method7(key); Method8(key); } return num;");
        for (from, to) in [("uStack_120._4_4_,0", "uStack_120._2_4_,0"), ("(int)uStack_120", "uStack_120"), ("m_7(this,(int)uStack_120,0);", "uStack_120._4_4_ = 3;"), ("& 0xffffffff", "& 0xffffff")] {
            let s = say(&c.replacen(from, to, 1));
            assert!(!s.contains("foreach"), "{to}: {s}");
        }
    }

    #[test]
    fn only_the_real_thing() {
        for (from, to) in [
            // a piece that's from somewhere else, one that's missing, two that got mixed up
            ("uStack_60 = uStack_90;", "uStack_60 = 0;"), ("uStack_60 = uStack_90;", ""), ("uStack_58 = uStack_88; uStack_60 = uStack_90;", "uStack_58 = uStack_90; uStack_60 = uStack_88;"),
            // somebody reads how far it is, or writes in there, or still wants it after
            ("m_7(pTStack_50,1,0)", "m_7(pTStack_50,(int)uStack_58,0)"), ("m_7(pTStack_50,1,0);", "m_7(pTStack_50,1,0); pTStack_50 = this;"), ("m_7(pTStack_50,1,0);", "m_7(pTStack_50,1,0); uStack_58 = 0;"),
            ("return x;", "m_7(pTStack_50,1,0); return x;"), ("return x;", "return (int)uStack_90;"),
            // twice in one round
            ("m_7(pTStack_50,1,0);", "m_7(pTStack_50,1,0); generic_196(&uStack_60,gen_196);"),
            // the dictionary's one on a list
            ("generic_196(&uStack_60,gen_196)", "generic_296(&uStack_60,gen_296)"),
        ] {
            let c = format!("{COPY}{LOOP}");
            assert!(c.contains(from));
            let s = say(&c.replacen(from, to, 1));
            assert!(!s.contains("foreach"), "{to}: {s}");
        }
    }

    #[test]
    fn how_far() {
        let kinds: HashMap<String, String> = [("a", "T_33*"), ("q", "long"), ("i", "int*")].map(|(a, b)| (a.into(), b.into())).into();
        let at = |x: X| far(&same::Fake, &kinds, &x).map(|x| (x.0, x.1, x.2));
        let plus = |v: &str, k: u32| Box::new(X::Bin("+", Box::new(X::Name(v.into())), Box::new(number(k as i64))));
        let read = |k: &str, a: Box<X>| X::Un("*", Box::new(X::Cast(k.into(), a)));
        assert_eq!(at(read("int*", plus("q", 24))), Some(("q".into(), 24, "int".into())));
        // that's 6 ints further
        assert_eq!(at(read("int*", plus("i", 6))), Some(("i".into(), 24, "int".into())));
        assert_eq!(at(read("long*", Box::new(X::Cast("long".into(), plus("i", 2))))), Some(("i".into(), 8, "long".into())));
        // nobody knows how big a T_33 is in here
        assert_eq!(at(read("int*", plus("a", 1))), None);
    }
}
