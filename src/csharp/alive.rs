//! does anybody still want what's in a variable? ghidra uses the same one for lots of things, so "nobody ever reads it" isn't enough
use super::*;
use std::collections::BTreeSet;

struct Walk<'a> {
    me: &'a X,
    /// is it wanted at that label?
    labels: HashMap<String, bool>,
    /// a switch can go to any of its cases
    case: bool,
    /// counts every line, last one first
    at: usize,
    dead: BTreeSet<usize>,
}

impl Walk<'_> {
    fn reads(&self, x: &X) -> bool {
        let mut hit = false;
        each_x(x, &mut |x| hit |= x == self.me);
        hit
    }

    /// goes through it from the end to the start. after = is it wanted after this, out and again = where break and continue go
    fn list(&mut self, b: &[S], after: bool, out: bool, again: bool) -> bool {
        let mut want = after;
        for s in b.iter().rev() {
            let at = self.at;
            self.at += 1;
            want = match s {
                S::Do(X::Bin("=", to, x)) if **to == *self.me => {
                    if !want {
                        self.dead.insert(at);
                    }
                    self.reads(x)
                }
                S::Do(x) => self.reads(x) || want && !stops(s),
                S::Return(x) => x.as_ref().is_some_and(|x| self.reads(x)),
                S::Break => out,
                S::Continue => again,
                S::Goto(l) => self.labels.get(l).copied().unwrap_or(true),
                S::Label(l) => {
                    self.labels.insert(l.clone(), want);
                    want
                }
                S::Case(x) => {
                    self.case |= want;
                    want || x.as_ref().is_some_and(|x| self.reads(x))
                }
                S::If(c, yes, no) => {
                    let no = self.list(no, want, out, again);
                    self.list(yes, want, out, again) || no || self.reads(c)
                }
                S::Switch(x, b) => {
                    let was = std::mem::take(&mut self.case);
                    let first = self.list(b, want, want, again);
                    let any = std::mem::replace(&mut self.case, was);
                    first || any || want || self.reads(x)
                }
                S::While(c, b) => {
                    let end = want && !matches!(c, X::Name(t) if t == "true") || self.reads(c);
                    self.rounds(end, &mut |me, top| me.list(b, top, want, top) || end)
                }
                S::Until(b, c) => {
                    let end = want || self.reads(c);
                    self.rounds(false, &mut |me, top| me.list(b, top || end, want, top || end))
                }
                S::For(a, c, n, b) => {
                    let has = |me: &Self, x: &Option<X>| x.as_ref().is_some_and(|x| me.reads(x));
                    let (end, step) = (want || has(self, c), has(self, n));
                    self.rounds(end, &mut |me, top| me.list(b, top || step, want, top || step) || end) || has(self, a)
                }
                S::Each(v, l, b) => {
                    let end = want || self.reads(v) || self.reads(l);
                    self.rounds(end, &mut |me, top| me.list(b, top, want, top) || end)
                }
            };
        }
        want
    }

    /// what's wanted at the start of a loop is also wanted at its end. that can only go from no to yes, so the second time is always right
    fn rounds(&mut self, start: bool, go: &mut dyn FnMut(&mut Self, bool) -> bool) -> bool {
        let (at, dead) = (self.at, self.dead.clone());
        let first = go(self, start);
        if first == start {
            return first;
        }
        (self.at, self.dead) = (at, dead);
        go(self, first)
    }
}

/// throws out every `v = something` where nobody reads v before something else is in there. fine = which somethings can just go
pub fn forget(b: &mut Vec<S>, v: &str, fine: &dyn Fn(&X) -> bool) -> bool {
    let me = X::Name(v.into());
    let mut hidden = false;
    // somebody keeps where it is, so then anybody could look at it. `other(&v)` only looks right there
    let (mut all, mut there) = (0, 0);
    let is = |x: &X| matches!(x, X::Un("&", a) if first_name(a) == Some(v));
    each(b, &mut |x| {
        all += is(x) as usize;
        if let X::Call(_, args) = x {
            there += args.iter().filter(|a| is(bare_all(a))).count();
        }
    });
    hidden |= all != there;
    if hidden {
        return false;
    }
    let mut w = Walk { me: &me, labels: HashMap::new(), case: false, at: 0, dead: BTreeSet::new() };
    // a jump back wants to know about a label it hasn't seen yet
    let mut all = vec![];
    lists_ref(b, &mut |s| if let S::Label(l) = s { all.push(l.clone()) });
    w.labels = all.into_iter().map(|l| (l, false)).collect();
    loop {
        let before = w.labels.clone();
        (w.at, w.dead) = (0, BTreeSet::new());
        w.list(b, false, true, true);
        if w.labels == before {
            break;
        }
    }
    if w.dead.is_empty() {
        return false;
    }
    let (mut at, mut gone) = (0, false);
    throw(b, &mut at, &mut |i, s| {
        let go = w.dead.contains(&i) && matches!(s, S::Do(X::Bin("=", _, x)) if fine(x));
        gone |= go;
        go
    });
    gone
}

/// a for a, a.x and a[1]
fn first_name(x: &X) -> Option<&str> {
    match x {
        X::Name(n) => Some(n),
        X::Dot(a, _) | X::At(a, _) | X::Cast(_, a) => first_name(a),
        _ => None,
    }
}

/// same order as `list`
fn throw(b: &mut Vec<S>, at: &mut usize, go: &mut dyn FnMut(usize, &S) -> bool) {
    for i in (0..b.len()).rev() {
        let me = *at;
        *at += 1;
        match &mut b[i] {
            S::If(_, yes, no) => {
                throw(no, at, go);
                throw(yes, at, go);
            }
            S::While(_, b) | S::Switch(_, b) | S::Until(b, _) | S::For(_, _, _, b) | S::Each(_, _, b) => throw(b, at, go),
            s => if go(me, s) {
                b.remove(i);
            },
        }
    }
}
