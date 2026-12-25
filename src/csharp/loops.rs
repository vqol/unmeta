//! loops back to how somebody wrote them. a compiler turns `for (i = 0; i < n; i++)` into "is there anything to do? then do it til i isn't n",
//! or walks a pointer and counts down. every step in here only happens when both ways do exactly the same, everything else stays how it is
use super::*;

/// what comes after the last line of a list
#[derive(Clone, Copy, PartialEq)]
enum End {
    Method,
    /// the next round
    Loop,
    Other,
}

struct Look<'a, 'b> {
    w: &'a Work<'b>,
    /// how often every variable is in the whole method
    all: HashMap<String, usize>,
    /// everything that ever gets put in one
    sets: HashMap<String, Vec<X>>,
    /// counters around here, those are never below 0
    count: Vec<String>,
}

impl Work<'_> {
    /// last = the checks c# does by itself are gone already, so what's left is what somebody wrote
    pub(super) fn loops(&mut self, b: &mut Vec<S>, last: bool) {
        tails(b);
        if !last {
            let look = Look { w: self, all: HashMap::new(), sets: HashMap::new(), count: vec![] };
            jumps::undo(b, &|c| look.not(c));
        }
        // every round changes one thing. a method that needs more than this isn't one somebody wrote
        let mut names = false;
        for _ in 0..400 {
            let mut all: HashMap<String, usize> = HashMap::new();
            each(b, &mut |x| if let X::Name(n) = x { *all.entry(n.clone()).or_default() += 1 });
            let mut sets: HashMap<String, Vec<X>> = HashMap::new();
            each(b, &mut |x| if let X::Bin("=", a, to) = x {
                if let Some(n) = name(a) {
                    sets.entry(n.into()).or_default().push((**to).clone());
                }
            });
            let mut look = Look { w: self, all, sets, count: vec![] };
            let mut kinds = vec![];
            if !look.list(b, End::Method, (last, names), &mut kinds) {
                // foreach wants the list to have a name, so those go after
                if names || !last {
                    break;
                }
                names = true;
            }
            self.kinds.extend(kinds);
        }
    }
}

/// `goto end; .. end: return x;` is just `return x`
fn tails(b: &mut Vec<S>) {
    let mut ends = HashMap::new();
    lists(b, &mut |b| for i in 1..b.len() {
        if let (S::Label(l), S::Return(_)) = (&b[i - 1], &b[i]) {
            ends.insert(l.clone(), b[i].clone());
        }
    });
    let mut left = HashSet::new();
    lists(b, &mut |b| for s in b.iter_mut() {
        if let S::Goto(l) = s {
            match ends.get(l) {
                Some(r) => *s = r.clone(),
                None => drop(left.insert(l.clone())),
            }
        }
    });
    lists(b, &mut |b| b.retain(|s| !matches!(s, S::Label(l) if !left.contains(l))));
}

fn var(n: &str) -> X {
    X::Name(n.into())
}
fn num(n: i64) -> X {
    X::Num(n.to_string())
}
fn bin(o: &'static str, a: X, b: X) -> X {
    X::Bin(o, Box::new(a), Box::new(b))
}
fn is_true(x: &X) -> bool {
    name(x) == Some("true")
}

fn value(x: &X) -> Option<i64> {
    let X::Num(n) = x else { return None };
    let n = n.trim_end_matches(['U', 'u', 'L', 'l']);
    match n.strip_prefix("0x") {
        Some(h) => i64::from_str_radix(h, 16).ok(),
        None => n.parse().ok(),
    }
}

/// `v = x;`
fn set(s: &S) -> Option<(&str, &X)> {
    match s {
        S::Do(X::Bin("=", a, x)) => Some((name(a)?, x)),
        _ => None,
    }
}

/// this.a.b
fn path(x: &X) -> bool {
    matches!(x, X::Dot(a, f) if f.starts_with("f_") && (name(a).is_some_and(|n| n == "this") || path(a)))
}

/// `v = v + 1;` -> (v, 1)
fn moves(s: &S) -> Option<(&str, i64)> {
    let (v, X::Bin(o, a, k)) = set(s)? else { return None };
    match (*o, name(a) == Some(v), value(k)?) {
        ("+", true, k) => Some((v, k)),
        ("-", true, k) => Some((v, -k)),
        _ => None,
    }
}

fn has(b: &[S], v: &str) -> usize {
    uses(b, &var(v))
}
fn in_x(x: &X, v: &str) -> bool {
    let mut hit = false;
    each_x(x, &mut |x| hit |= name(x) == Some(v));
    hit
}

/// how often something gets put in there
fn writes(b: &[S], v: &str) -> usize {
    let mut n = 0;
    each(b, &mut |x| n += match x {
        X::Bin(o, a, _) if power(o) == 1 => name(a) == Some(v),
        X::Un("++" | "--" | "&", a) | X::Post(a, _) => name(a) == Some(v),
        _ => false,
    } as usize);
    n
}

/// only locals and numbers in there, so it doesn't matter when it runs
fn still(x: &X) -> bool {
    match x {
        X::Name(n) => local(n) || n.starts_with("p_") || n == "this",
        X::Num(_) | X::Text(_) => true,
        X::Cast(_, a) | X::Un("-" | "~" | "!", a) => still(a),
        X::Bin("+" | "-" | "*" | "&" | "|" | "^" | "<<" | ">>" | "==" | "!=" | "<" | ">" | "<=" | ">=" | "&&" | "||", a, b) => still(a) && still(b),
        // how long a list is never changes, and items is only where they start
        X::Dot(a, f) => matches!(&f[..], "Length" | "items") && name(a).is_some_and(|n| still(&var(n))),
        X::Call(f, args) => name(f) == Some("Math.Max") && args.iter().all(still),
        _ => false,
    }
}

/// `v = something still;`, and the something doesn't have v in it
fn quiet(s: &S) -> Option<(&str, &X)> {
    set(s).filter(|(v, x)| still(x) && !in_x(x, v) && still(&var(v)))
}

/// it changes something other than a local, or runs code that could
fn acts(b: &[S]) -> bool {
    let mut hit = false;
    each(b, &mut |x| hit |= match x {
        X::Call(f, _) => !name(f).is_some_and(|n| n.starts_with("Math")),
        X::Bin(o, a, _) if power(o) == 1 => name(a).is_none(),
        X::Un("++" | "--", a) | X::Post(a, _) => name(a).is_none(),
        _ => false,
    });
    hit
}

#[derive(Default)]
struct Jumps {
    breaks: usize,
    next: usize,
    /// goto, or somewhere one could go
    odd: usize,
}

/// the ones that belong to the loop with this inside
fn jumps(b: &[S]) -> Jumps {
    fn go(b: &[S], j: &mut Jumps, mine: bool, next: bool) {
        for s in b {
            match s {
                S::Break => j.breaks += mine as usize,
                S::Continue => j.next += next as usize,
                S::Goto(_) | S::Label(_) => j.odd += 1,
                S::If(_, a, b) => {
                    go(a, j, mine, next);
                    go(b, j, mine, next);
                }
                S::Switch(_, b) => go(b, j, false, next),
                S::While(_, b) | S::Until(b, _) | S::For(_, _, _, b) | S::Each(_, _, b) => go(b, j, false, false),
                _ => {}
            }
        }
    }
    let mut j = Jumps::default();
    go(b, &mut j, true, true);
    j
}

/// where in this list v moves on by itself, when that's the only place that changes it
fn counter(b: &[S], v: &str) -> Option<(usize, i64)> {
    let at = b.iter().position(|s| moves(s).is_some_and(|m| m.0 == v))?;
    (writes(b, v) == 1).then(|| (at, moves(&b[at]).unwrap().1))
}

fn flip(o: &str) -> &'static str {
    match o {
        "<" => ">",
        ">" => "<",
        "<=" => ">=",
        ">=" => "<=",
        "==" => "==",
        _ => "!=",
    }
}

fn put(x: &mut X, v: &str, to: &X) {
    change_x(x, &mut |x| if name(x) == Some(v) { *x = to.clone() });
}

impl Look<'_, '_> {
    /// never below 0, and small enough for an int
    fn small(&self, x: &X) -> bool {
        match x {
            X::Num(_) => value(x).is_some_and(|v| (0..=i32::MAX as i64).contains(&v)),
            X::Dot(_, l) => l == "Length",
            X::Call(f, a) => name(f) == Some("Math.Max") && a.len() == 2 && zero(&a[1]) && self.int(&a[0]),
            X::Name(n) => self.count.contains(n) && self.w.kind(x).as_deref() == Some("int"),
            X::Cast(k, a) => matches!(&k[..], "int" | "uint" | "long" | "ulong" | "longlong" | "ulonglong") && self.small(a),
            _ => false,
        }
    }
    /// a variable, and not something the method gets
    fn mine(&self, v: &str) -> bool {
        self.w.kinds.contains_key(v) && !self.w.given.contains(v)
    }
    /// nothing goes in there that an int can't have
    fn could_be_int(&self, v: &str) -> bool {
        self.mine(v) && self.sets.get(v).is_some_and(|all| all.iter().all(|x| self.small(x) || self.int(x) || moves(&S::Do(bin("=", var(v), x.clone()))).is_some()))
    }
    fn int(&self, x: &X) -> bool {
        matches!(x, X::Dot(_, l) if l == "Length") || self.w.kind(x).as_deref() == Some("int") || matches!(x, X::Cast(k, _) if k == "int")
    }

    /// without the casts that change nothing
    fn plain(&self, x: &X) -> X {
        match x {
            X::Cast(k, a) if matches!(&k[..], "int" | "uint" | "long" | "ulong" | "longlong" | "ulonglong") && self.small(a) => self.plain(a),
            X::Cast(k, a) if matches!(&k[..], "int" | "long" | "longlong") && self.int(a) => self.plain(a),
            // a length is never below 0
            X::Call(f, a) if name(f) == Some("Math.Max") && a.len() == 2 && zero(&a[1]) && self.small(&a[0]) => self.plain(&a[0]),
            x => x.clone(),
        }
    }

    /// the same question always looks the same: a < b, a <= b, a == b or a != b
    fn ask(&self, c: &X) -> X {
        let X::Bin(o, a, b) = c else { return c.clone() };
        if !matches!(*o, "<" | ">" | "<=" | ">=" | "==" | "!=") {
            return c.clone();
        }
        let (mut o, mut a, mut b) = (*o, self.plain(a), self.plain(b));
        if matches!(o, ">" | ">=") || matches!(o, "==" | "!=") && matches!(a, X::Num(_)) {
            (a, b, o) = (b, a, flip(o));
        }
        // 1 <= x is 0 < x
        if o == "<=" {
            if let Some(k) = value(&a).filter(|k| *k > 0) {
                return bin("<", num(k - 1), b);
            }
        }
        if o == "<" {
            if let Some(k) = value(&b).filter(|k| *k > 0) {
                return bin("<=", a, num(k - 1));
            }
        }
        bin(o, a, b)
    }

    fn not(&self, c: &X) -> X {
        let whole = |x: &X| value(x).is_some() || self.small(x) || self.w.kind(x).is_some_and(|k| k != "float" && k != "double");
        match c {
            X::Un("!", c) => (**c).clone(),
            X::Bin(o @ ("==" | "!="), a, b) => bin(if *o == "==" { "!=" } else { "==" }, (**a).clone(), (**b).clone()),
            // nan is neither
            X::Bin(o @ ("<" | ">" | "<=" | ">="), a, b) if whole(a) && whole(b) => bin(flip(match *o { "<" => "<=", ">" => ">=", "<=" => "<", _ => ">" }), (**a).clone(), (**b).clone()),
            c => X::Un("!", Box::new(c.clone())),
        }
    }

    /// nothing in there changes while this runs
    fn holds(&self, x: &X, b: &[S]) -> bool {
        let mut ok = still(x);
        each_x(x, &mut |x| if let X::Name(n) = x { ok &= writes(b, n) == 0 });
        ok
    }

    /// `v != n`, when v goes up from start by one: that's v < n as long as n isn't below the start. gives back n
    fn til<'x>(&self, c: &'x X, v: &str) -> Option<&'x X> {
        match c {
            X::Bin("!=", a, n) if name(bare(a)) == Some(v) => Some(n),
            X::Bin("!=", n, a) if name(bare(a)) == Some(v) => Some(n),
            _ => None,
        }
    }

    /// one change in here or further in. true = there was one
    fn list(&mut self, b: &mut Vec<S>, end: End, last: (bool, bool), kinds: &mut Vec<(String, String)>) -> bool {
        let len = b.len();
        for (i, s) in b.iter_mut().enumerate() {
            let end = if i + 1 == len { end } else { End::Other };
            let hit = match s {
                S::If(_, yes, no) => self.list(yes, end, last, kinds) || self.list(no, end, last, kinds),
                S::For(Some(a), _, Some(step), b) => {
                    let up = match (&*a, moves(&S::Do(step.clone()))) {
                        (X::Bin("=", v, x), Some((m, 1..))) if self.small(x) => name(v).filter(|v| *v == m && writes(b, v) == 0).map(String::from),
                        _ => None,
                    };
                    let n = self.count.len();
                    self.count.extend(up);
                    let hit = self.list(b, End::Loop, last, kinds);
                    self.count.truncate(n);
                    hit
                }
                S::While(_, b) | S::Until(b, _) | S::For(_, _, _, b) | S::Each(_, _, b) => self.list(b, End::Loop, last, kinds),
                S::Switch(_, b) => self.list(b, End::Other, last, kinds),
                _ => false,
            };
            if hit {
                return true;
            }
        }
        match (end, b.last()) {
            (End::Method, Some(S::Return(None))) | (End::Loop, Some(S::Continue)) => {
                b.pop();
                return true;
            }
            _ => {}
        }
        for i in 0..b.len() {
            if self.checks_first(b, i) || self.counts_up(b, i, kinds) || self.guard(b, i, kinds) || self.known(b, i) || self.stops_after(b, i) || self.leaves_first(b, i) || self.back_to_for(b, i, kinds) || self.below(b, i) || self.gives_back(b, i)
                || self.down(b, i, kinds) || last.0 && self.each_of(b, i, kinds) || last.1 && self.straight(b, i) {
                return true;
            }
        }
        false
    }

    /// `do { .. } while (c)`, and with what's known before it c is true the first time too
    fn known(&self, b: &mut [S], i: usize) -> bool {
        let S::Until(_, c) = &b[i] else { return false };
        let mut c = c.clone();
        for s in b[..i].iter().rev() {
            let Some((v, x)) = quiet(s) else { break };
            if value(x).is_some() {
                put(&mut c, v, x);
            }
        }
        let X::Bin(o, a, n) = &self.ask(&c) else { return false };
        let (Some(a), Some(n)) = (value(a), value(n)) else { return false };
        if !match *o { "<" => a < n, "<=" => a <= n, "==" => a == n, "!=" => a != n, _ => false } {
            return false;
        }
        let S::Until(b2, c) = std::mem::replace(&mut b[i], S::Break) else { unreachable!() };
        b[i] = S::While(c, b2);
        true
    }

    /// `while (p != null) { ..; p = next; } throw` is `while (true) { p = next; if (p == null) throw; .. }`
    fn checks_first(&self, b: &mut Vec<S>, i: usize) -> bool {
        let (S::While(c, body), true) = (&b[i], i + 2 == b.len() && stops(b.get(i + 1).unwrap_or(&S::Break))) else { return false };
        let j = jumps(body);
        if is_true(c) || j.breaks + j.next + j.odd > 0 {
            return false;
        }
        let X::Bin("!=", p, z) = c else { return false };
        let Some(p) = name(p).filter(|p| zero(z) && self.mine(p)).map(String::from) else { return false };
        // the last lines of a round, the one that gets p and only quiet ones behind it
        let get = |b: &[S]| {
            let at = b.iter().rposition(|s| quiet(s).is_none() && moves(s).is_none_or(|m| !still(&var(m.0))) || set(s).is_some_and(|x| x.0 == p))?;
            let (v, x) = set(&b[at])?;
            let mut fine = v == p && !acts(&b[at..=at]) && !in_x(x, &p);
            for s in &b[at + 1..] {
                let v = set(s)?.0;
                fine &= !in_x(x, v) && has(std::slice::from_ref(s), &p) == 0;
            }
            fine.then(|| (at, x.clone()))
        };
        let (Some((a, x)), Some((z, x2))) = (get(&b[..i]), get(body)) else { return false };
        if x != x2 || writes(body, &p) != 1 {
            return false;
        }
        let stop = b.pop().unwrap();
        let S::While(c, mut body) = b.pop().unwrap() else { unreachable!() };
        let line = body.remove(z);
        b.remove(a);
        body.splice(0..0, [line, S::If(self.not(&c), vec![stop], vec![])]);
        b.push(S::While(var("true"), body));
        true
    }

    /// a counter that goes down to 0 and is only there to count goes up instead, and a pointer that walks through a list with it is list[i]
    fn counts_up(&self, b: &mut Vec<S>, i: usize, kinds: &mut Vec<(String, String)>) -> bool {
        let (S::Until(body, c) | S::While(c, body)) = &b[i] else { return false };
        let j = jumps(body);
        let X::Bin("!=", v, z) = c else { return false };
        let Some(v) = name(v).filter(|v| zero(z) && self.mine(v)).map(String::from) else { return false };
        let Some((at, -1)) = counter(body, &v) else { return false };
        let from = b[..i].iter().rposition(|s| quiet(s).is_none()).map_or(0, |p| p + 1);
        let Some(start) = (from..i).rev().find(|k| set(&b[*k]).is_some_and(|s| s.0 == v)) else { return false };
        let n = self.plain(set(&b[start]).unwrap().1);
        // the same number has to come out later, and it can't be used for anything else
        if j.next + j.odd > 0 || !self.small(&n) || !self.holds(&n, body) || !self.holds(&n, &b[start + 1..i]) || has(body, &v) != 2 || self.all[&v] != 4 {
            return false;
        }
        let mut walk = vec![];
        for k in start.min(from)..i {
            let (p, X::Dot(list, items)) = set(&b[k]).unwrap() else { continue };
            let Some((step, 1)) = counter(body, p) else { continue };
            let me = var(p);
            let mut read = 0;
            each(&body[..step], &mut |x| read += matches!(x, X::Un("*", a) if **a == me) as usize);
            if items == "items" && self.holds(&X::Dot(list.clone(), items.clone()), body) && self.holds(list, &b[k + 1..i]) && has(&body[..step], p) == read && has(body, p) == read + 2 && self.all[p] == read + 3 {
                walk.push((k, step, p.to_string(), X::Dot(list.clone(), items.clone())));
            }
        }
        let (S::Until(body, c) | S::While(c, body)) = &mut b[i] else { unreachable!() };
        let me = var(&v);
        *c = bin("!=", me.clone(), n);
        let mut gone = vec![at];
        for (_, step, p, items) in &walk {
            gone.push(*step);
            let p = var(p);
            change(body, &mut |x| if matches!(x, X::Un("*", a) if **a == p) { *x = X::At(Box::new(items.clone()), Box::new(me.clone())) });
        }
        let mut k = 0;
        body.retain(|_| (k += 1, !gone.contains(&(k - 1))).1);
        body.push(S::Do(bin("=", me.clone(), bin("+", me.clone(), num(1)))));
        b[start] = S::Do(bin("=", me, num(0)));
        let mut k = 0;
        b.retain(|_| (k += 1, !walk.iter().any(|w| w.0 == k - 1)).1);
        kinds.push((v, "int".into()));
        true
    }

    /// `if (c) { start; do { .. } while (c); }` is `start; while (c) { .. }`, when nobody can tell that start ran for nothing
    fn guard(&self, b: &mut Vec<S>, i: usize, kinds: &mut Vec<(String, String)>) -> bool {
        let S::If(c, yes, no) = &b[i] else { return false };
        let looped = |b: &[S]| b.iter().position(|s| quiet(s).is_none()).filter(|k| matches!(b[*k], S::Until(..)));
        let (c, yes, no, at) = match (looped(yes), looped(no)) {
            (Some(at), None) => (c.clone(), yes, no, at),
            (None, Some(at)) => (self.not(c), no, yes, at),
            _ => return false,
        };
        let S::Until(body, again) = &yes[at] else { unreachable!() };
        let start: Vec<(&str, &X)> = yes[..at].iter().map(|s| quiet(s).unwrap()).collect();
        // one that needs another one, or gets something twice. nobody writes that
        if start.iter().enumerate().any(|(k, s)| start.iter().enumerate().any(|(l, o)| k != l && (o.0 == s.0 || in_x(o.1, s.0))) || in_x(&c, s.0)) {
            return false;
        }
        let first = |x: &X| {
            let mut x = x.clone();
            start.iter().for_each(|(v, to)| put(&mut x, v, to));
            x
        };
        let asked = self.ask(&c);
        let (mut body, mut again) = (body.clone(), again.clone());
        let mut fits = self.ask(&first(&again)) == asked;
        let mut better = vec![];
        for (v, x) in &start {
            let (Some(k), Some((_, 1)), Some(n)) = (value(x), counter(&body, v), self.til(&again, v)) else { continue };
            if !self.holds(n, &body) {
                continue;
            }
            // max(n, 0) and n are the same as long as it started at 0
            let mut n = self.plain(n);
            if let X::Call(f, a) = &n {
                if k == 0 && name(f) == Some("Math.Max") && zero(&a[1]) {
                    n = a[0].clone();
                }
            }
            if self.ask(&bin("<", num(k), n.clone())) == asked && (self.int(&n) || self.small(&n)) {
                (again, fits) = (bin("<", var(v), n), true);
                if k >= 0 {
                    better.push((v.to_string(), "int".to_string()));
                }
                break;
            }
        }
        // `flag = 9 < (uint)n; n = (uint)n / 10; } while (flag)` with n > 0 before it is n > 0 again
        if let (Some(flag), false) = (name(&again).map(String::from), fits) {
            for k in 1..body.len() {
                let (Some((f, X::Bin(o, a, m))), Some((v, X::Bin("/", w, d)))) = (set(&body[k - 1]), set(&body[k])) else { continue };
                let (least, m) = match (value(a), value(m), *o) {
                    (Some(l), None, "<") => (l, m),
                    (None, Some(l), ">") => (l, a),
                    _ => continue,
                };
                let v = v.to_string();
                let unsigned = |x: &X| matches!(x, X::Cast(k, a) if k == "uint" && name(a) == Some(&v));
                let from_int = self.w.kinds.get(&v).is_some_and(|k| k == "int");
                if f == flag && has(&body, f) == 1 && self.all[f] == 2 && writes(&body, &v) == 1 && unsigned(m) && unsigned(w) && from_int && value(d) == Some(least + 1) && least > 0 && asked == bin("<", num(0), var(&v)) {
                    body[k] = S::Do(bin("=", var(&v), bin("/", var(&v), num(least + 1))));
                    body.remove(k - 1);
                    (again, fits) = (bin(">", var(&v), num(0)), true);
                    break;
                }
            }
        }
        if !fits {
            return false;
        }
        // does somebody look at these after, when the loop never ran?
        let (after, rest) = (&yes[at + 1..], &b[i + 1..]);
        let unseen = |v: &str| {
            let (here, later) = (has(&b[i..=i], v), has(rest, v));
            let anew = rest.iter().find(|s| has(std::slice::from_ref(s), v) > 0).is_none_or(|s| quiet(s).is_some_and(|q| q.0 == v));
            here + later == self.all.get(v).copied().unwrap_or(0) && anew
        };
        let same = |v: &str, x: &X| no.iter().any(|s| set(s) == Some((v, x)));
        let only_sets = no.iter().all(|s| quiet(s).is_some_and(|q| start.contains(&q)));
        let mut new: Vec<S> = yes[..at].to_vec();
        new.push(S::While(again.clone(), body));
        if after.is_empty() && only_sets && start.iter().all(|(v, x)| same(v, x) || unseen(v)) {
            b.splice(i..=i, new);
        } else if let ([S::Return(x)], [S::Return(y)], true) = (after, if no.is_empty() { rest } else { &no[..] }, no.is_empty() || rest.is_empty()) {
            // both ways out have to give the same back
            if x.as_ref().map(first) != *y || x.as_ref().is_some_and(|x| !still(x)) {
                return false;
            }
            new.push(S::Return(x.clone()));
            b.splice(i.., new);
        } else {
            return false;
        }
        kinds.extend(better);
        true
    }

    /// the only way out of `while (true)` with a break is a throw behind it, so throw right there
    fn stops_after(&self, b: &mut Vec<S>, i: usize) -> bool {
        let (S::While(c, body), true) = (&b[i], i + 2 == b.len() && stops(b.get(i + 1).unwrap_or(&S::Break))) else { return false };
        if !is_true(c) || jumps(body).odd > 0 {
            return false;
        }
        fn go(b: &mut [S], stop: &S) {
            for s in b {
                match s {
                    S::Break => *s = stop.clone(),
                    S::If(_, a, b) => {
                        go(a, stop);
                        go(b, stop);
                    }
                    _ => {}
                }
            }
        }
        let stop = b.pop().unwrap();
        let Some(S::While(_, body)) = b.last_mut() else { unreachable!() };
        go(body, &stop);
        true
    }

    /// `while (true) { if (c) return x; .. }` is `while (!c) { .. } return x;`
    fn leaves_first(&self, b: &mut Vec<S>, i: usize) -> bool {
        let len = b.len();
        let S::While(c, body) = &mut b[i] else { return false };
        let Some(S::If(out, yes, no)) = body.first() else { return false };
        let j = jumps(&body[1..]);
        if !is_true(c) || !no.is_empty() || jumps(yes).odd > 0 {
            return false;
        }
        let new = match &yes[..] {
            [S::Break] => vec![],
            // with a break in there somebody else gets to what's behind it
            [.., S::Return(_)] if j.breaks == 0 && i + 1 == len && jumps(yes).breaks + jumps(yes).next == 0 => yes.clone(),
            _ => return false,
        };
        *c = self.not(out);
        body.remove(0);
        b.extend(new);
        true
    }

    fn back_to_for(&self, b: &mut Vec<S>, i: usize, kinds: &mut Vec<(String, String)>) -> bool {
        let S::While(c, body) = &b[i] else { return false };
        let Some((v, step)) = body.last().and_then(moves).map(|(v, k)| (v.to_string(), k)) else { return false };
        let j = jumps(body);
        if !in_x(c, &v) || !self.mine(&v) || writes(body, &v) != 1 || j.next + j.odd > 0 {
            return false;
        }
        let from = b[..i].iter().rposition(|s| quiet(s).is_none()).map_or(0, |p| p + 1);
        let start = (from..i).rev().find(|k| set(&b[*k]).is_some_and(|s| s.0 == v)).or(i.checked_sub(1).filter(|k| set(&b[*k]).is_some_and(|s| s.0 == v && !in_x(s.1, &v))));
        let Some(start) = start else { return false };
        let x = set(&b[start]).unwrap().1.clone();
        if b[start + 1..i].iter().any(|s| has(std::slice::from_ref(s), &v) > 0 || in_x(&x, set(s).unwrap().0)) {
            return false;
        }
        let mut c = c.clone();
        // it stays inside of what an int can do when it starts there and the end is one
        if let X::Bin(o @ ("<" | "<=" | ">" | ">="), a, n) = &c {
            let (o, a, n) = if name(bare(a)) == Some(&v) { (*o, a, n) } else { (flip(o), n, a) };
            let n = self.plain(n);
            let up = step > 0 && matches!(o, "<" | "<=") && self.small(&x);
            if name(bare(a)) == Some(&v) && step == 1 && up && self.could_be_int(&v) && (self.small(&n) || self.int(&n) && !matches!(&**a, X::Cast(k, _) if k.starts_with('u'))) {
                let odd = self.w.kinds.get(&v).is_some_and(|k| k.starts_with('u'));
                // unsigned with something below 0 is a different question
                if !odd || self.small(&n) {
                    kinds.push((v.clone(), "int".into()));
                    c = bin(o, var(&v), n);
                }
            }
        }
        let S::While(_, mut body) = std::mem::replace(&mut b[i], S::Break) else { unreachable!() };
        let S::Do(step) = body.pop().unwrap() else { unreachable!() };
        b[i] = S::For(Some(bin("=", var(&v), x)), Some(c), Some(step), body);
        b.remove(start);
        true
    }

    /// backwards: the machine likes "one more than i" better, and sometimes has two or three of the same counter
    fn down(&self, b: &mut Vec<S>, i: usize, kinds: &mut Vec<(String, String)>) -> bool {
        let S::While(c, body) = &b[i] else { return false };
        // every line at the start as "that one plus so many"
        fn plus(x: &X, now: &HashMap<String, (String, i64)>) -> Option<(String, i64)> {
            match x {
                X::Name(n) => Some(now.get(n).cloned().unwrap_or((n.clone(), 0))),
                X::Cast(k, a) if matches!(&k[..], "int" | "uint" | "long" | "ulong") => plus(a, now),
                X::Bin("&", a, m) if value(m) == Some(0xffff_ffff) => plus(a, now),
                X::Bin(o @ ("+" | "-"), a, k) => plus(a, now).and_then(|(v, n)| Some((v, n.checked_add(if *o == "+" { value(k)? } else { -value(k)? })?))),
                _ => None,
            }
        }
        let mut now = HashMap::new();
        let mut n = 0;
        while let Some((v, x)) = body.get(n).and_then(set) {
            let Some(p) = plus(x, &now) else { return false };
            if now.insert(v.to_string(), p).is_some() {
                return false;
            }
            n += 1;
        }
        let Some(S::If(X::Bin("<", t, one), out, no)) = body.get(n) else { return false };
        let (Some(t), Some(1), true) = (name(bare(t)), value(one), is_true(c) && no.is_empty()) else { return false };
        // t is what the counter was, and the counter is one less now
        let Some((v, 0)) = now.get(t).cloned() else { return false };
        let j = jumps(&body[n + 1..]);
        let before: HashMap<&str, &X> = b[..i].iter().rev().map_while(quiet).collect();
        let Some(from) = before.get(&v[..]).map(|x| self.plain(x)).filter(|x| self.small(x)) else { return false };
        if now.get(&v) != Some(&(v.clone(), -1)) || j.breaks + j.next + j.odd > 0 || i + 1 != b.len() || !matches!(&out[..], [S::Return(_)]) {
            return false;
        }
        for (x, (of, by)) in &now {
            // all of them are only in the loop, and none is in the way out
            let here = has(&b[i..=i], x) + b[..i].iter().rev().map_while(|s| quiet(s).map(|_| s)).filter(|s| set(s).is_some_and(|q| q.0 == x)).count();
            let twin = of == x && *by == -1 && before.get(&x[..]).is_some_and(|x| self.plain(x) == from);
            if !self.mine(x) || self.all[x] != here || has(out, x) > 0 || writes(&body[n..], x) > 0 || !(twin || *of == v && matches!(by, 0 | -1)) {
                return false;
            }
        }
        // the upper half of a big one is something else once it's below 0, so that can't be what somebody looks at
        let (mut raw, mut masked) = (0, 0);
        each(&body[n + 1..], &mut |x| match x {
            X::Name(v) if now.contains_key(v) && self.w.kinds[v].contains("long") => raw += 1,
            X::Bin("&", a, m) if value(m) == Some(0xffff_ffff) && name(a).is_some_and(|v| now.contains_key(v) && self.w.kinds[v].contains("long")) => masked += 1,
            X::Cast(k, a) if matches!(&k[..], "int" | "uint") && name(a).is_some_and(|v| now.contains_key(v) && self.w.kinds[v].contains("long")) => masked += 1,
            _ => {}
        });
        if raw != masked {
            return false;
        }
        let me = var(&v);
        let S::While(_, mut body) = b.pop().unwrap() else { unreachable!() };
        let mut rest = body.split_off(n + 1);
        let Some(S::If(_, out, _)) = body.pop() else { unreachable!() };
        change(&mut rest, &mut |x| {
            let new = match x {
                X::Name(n) => match now.get(n) {
                    Some((of, 0)) if *of == v => bin("+", me.clone(), num(1)),
                    Some(_) => me.clone(),
                    None => return,
                },
                X::Bin("&", a, m) if **a == me && value(m) == Some(0xffff_ffff) => me.clone(),
                X::Cast(k, a) if matches!(&k[..], "int" | "uint") && **a == me => me.clone(),
                _ => return,
            };
            *x = new;
        });
        rest.push(S::Do(bin("=", me.clone(), bin("-", me.clone(), num(1)))));
        b.retain(|s| !set(s).is_some_and(|q| now.contains_key(q.0)));
        b.push(S::Do(bin("=", me.clone(), bin("-", from, num(1)))));
        b.push(S::While(bin(">=", me, num(0)), rest));
        b.extend(out);
        kinds.push((v, "int".into()));
        true
    }

    /// from 0 up til it's n, and n is never below 0: that's i < n
    fn below(&self, b: &mut [S], i: usize) -> bool {
        let S::For(Some(X::Bin("=", v, z)), Some(c), Some(step), body) = &mut b[i] else { return false };
        let (Some(v), true) = (name(v), zero(z)) else { return false };
        let Some(n) = self.til(c, v).map(|n| self.plain(n)) else { return false };
        if moves(&S::Do(step.clone())) != Some((v, 1)) || writes(body, v) != 0 || !self.small(&n) || !self.holds(&n, body) {
            return false;
        }
        *c = bin("<", var(v), n);
        true
    }

    /// `v = 5; return v;`
    fn gives_back(&self, b: &mut Vec<S>, i: usize) -> bool {
        let (Some((v, x)), Some(S::Return(Some(y)))) = (quiet(&b[i]), b.get(i + 1)) else { return false };
        if !self.mine(v) || !in_x(y, v) || !still(y) {
            return false;
        }
        let mut y = y.clone();
        put(&mut y, v, x);
        b[i + 1] = S::Return(Some(y));
        b.remove(i);
        true
    }

    /// `for (i = 0; i < list.Length; i++)` that only wants list[i], once and before anything else happens
    fn each_of(&self, b: &mut [S], i: usize, kinds: &mut Vec<(String, String)>) -> bool {
        let S::For(Some(X::Bin("=", v, z)), Some(X::Bin("<", v2, n)), Some(step), body) = &b[i] else { return false };
        let (Some(v), X::Dot(list, len)) = (name(v), &**n) else { return false };
        let named = name(list).is_some_and(|l| writes(body, l) == 0);
        if len != "Length" || !zero(z) || name(v2) != Some(v) || !named && (!path(list) || acts(body) || self.sets.contains_key("this")) {
            return false;
        }
        let one = moves(&S::Do(step.clone())) == Some((v, 1));
        let item = X::At(Box::new(X::Dot(list.clone(), "items".into())), Box::new(var(v)));
        let is = |x: &X| matches!(x, X::At(a, i) if matches!(&**a, X::Dot(a, f) if f == "items" && a == list) && name(bare(i)) == Some(v));
        let (mut n, mut inside) = (0, false);
        each(body, &mut |x| {
            n += is(x) as usize;
            // list[i] = .. or list[i].x = .. isn't something foreach can do
            let to = match x {
                X::Bin(o, a, _) if power(o) == 1 => Some(a),
                X::Un("&" | "++" | "--", a) | X::Post(a, _) => Some(a),
                _ => None,
            };
            if let Some(mut to) = to {
                while let X::Dot(a, _) = &**to {
                    to = a;
                }
                inside |= is(to);
            }
        });
        let Some(kind) = self.w.kind(&item) else { return false };
        // v is in the start, the check and twice in the step
        if !one || n == 0 || inside || has(body, v) != n || self.all[v] != n + 4 {
            return false;
        }
        // foreach gets it once at the start of a round, so nothing can happen before the last time it's used
        let more = body.iter().rposition(|s| has(std::slice::from_ref(s), v) > 0).unwrap();
        if acts(&body[..more]) {
            return false;
        }
        let once = |x: &X| {
            // a call gets everything it takes first. one that doesn't take it could run before it
            let (mut n, mut calls, mut other) = (0, 0, false);
            each_x(x, &mut |x| {
                n += is(x) as usize;
                if acts(&[S::Do(x.clone())]) && matches!(x, X::Call(..)) {
                    calls += 1;
                    let mut with = false;
                    each_x(x, &mut |x| with |= is(x));
                    other |= !with;
                }
            });
            !other && (n < 2 || calls < 2)
        };
        let fine = match &body[more] {
            S::Do(x) | S::Return(Some(x)) => once(x),
            S::If(c, yes, no) if has(yes, v) + has(no, v) == 0 => once(c),
            s => !acts(std::slice::from_ref(s)),
        };
        if !fine {
            return false;
        }
        // `x = list[i];` and then only x
        let only = set(&body[more]).is_some_and(|(x, to)| is(to) && n == 1 && self.w.kinds.get(x) == Some(&kind) && self.mine(x) && writes(body, x) == 1 && has(body, x) == self.all[x] && has(&body[..more], x) == 0);
        let list = (**list).clone();
        let v = v.to_string();
        let S::For(_, _, _, mut body) = std::mem::replace(&mut b[i], S::Break) else { unreachable!() };
        let me = if only {
            let S::Do(X::Bin("=", x, _)) = body.remove(more) else { unreachable!() };
            name(&x).unwrap().to_string()
        } else {
            let new = (1..).map(|k| format!("each{k}")).find(|n| !self.w.kinds.contains_key(n)).unwrap();
            change(&mut body, &mut |x| {
                let hit = matches!(x, X::At(a, i) if matches!(&**a, X::Dot(a, f) if f == "items" && **a == list) && name(bare(i)) == Some(&v));
                if hit {
                    *x = var(&new);
                }
            });
            kinds.push((new.clone(), kind));
            new
        };
        b[i] = S::Each(var(&me), list, body);
        true
    }

    /// `list = this.list; .. list[i]` only had a name because the machine needs one
    fn straight(&self, b: &mut Vec<S>, i: usize) -> bool {
        let Some((v, x)) = set(&b[i]) else { return false };
        // the machine puts other things in `this` when nobody needs it anymore
        if !path(x) || self.sets.contains_key("this") || !self.mine(v) || !self.w.kinds.get(v).is_some_and(|k| k.starts_with("A_")) || writes(b, v) != 1 || self.all[v] != has(b, v) {
            return false;
        }
        let rest = &b[i + 1..];
        let Some(end) = rest.iter().rposition(|s| has(std::slice::from_ref(s), v) > 0) else { return false };
        let fine = !acts(&rest[..end]) && match &rest[end] {
            S::Each(_, l, inside) => name(l) == Some(v) && has(inside, v) == 0,
            S::If(c, yes, no) if has(yes, v) + has(no, v) == 0 => !acts(&[S::Do(c.clone())]),
            // the right side comes before the = does anything
            S::Do(X::Bin(o, to, from)) if power(o) == 1 => !acts(&[S::Do((**from).clone())]) && !acts(&[S::Do((**to).clone())]),
            s => !acts(std::slice::from_ref(s)),
        };
        // only worth it for loops, everywhere else a name reads better
        if !fine || !rest[..=end].iter().any(|s| matches!(s, S::For(..) | S::While(..) | S::Each(..))) && !matches!(rest.last(), Some(S::Do(s)) if moves(&S::Do(s.clone())).is_some()) {
            return false;
        }
        let (v, x) = (v.to_string(), x.clone());
        b.remove(i);
        change(b, &mut |y| if name(y) == Some(&v) { *y = x.clone() });
        true
    }
}
