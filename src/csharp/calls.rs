//! calls that don't say who they call. a virtual one looks it up in the object's class, an interface one searches a list first.
//! and what il2cpp has a helper for: `x as Thing`, and swapping a field when nobody else was quicker
use super::*;

/// what a slot is called when that's a name for something that never changes
fn always(x: &X) -> Option<&str> {
    name(bare_all(x)).filter(|n| ["cls_", "typ_", "arr_", "str_", "mth_", "gen_"].iter().any(|p| n.starts_with(p)))
}

/// one of il2cpp's own, by what the feed calls it
pub fn own_call<'a>(x: &'a X, what: &str) -> Option<&'a [X]> {
    match bare_all(x) {
        X::Call(f, args) if name(f)?.strip_prefix(what)?.bytes().all(|b| b.is_ascii_digit()) => Some(args),
        _ => None,
    }
}

/// the class something wants, as a kind: cls_5 -> T_5*, typ_5 -> Y_5*
pub fn wanted(k: &X) -> Option<String> {
    let k = name(bare_all(k))?;
    id(k, "cls_").map(|k| format!("T_{k}*")).or_else(|| Some(format!("Y_{}*", id(k, "typ_")?)))
}

/// `e = make_the_error(); throw e`
pub fn makes_error(b: &[S]) -> bool {
    let [S::Do(X::Bin("=", e, call)), S::Do(stop @ X::Call(_, args)), ..] = b else { return false };
    let ours = |f: &str| ["m_", "v_", "inv_", "same_", "generic_", "new_", "make_"].iter().any(|p| f.starts_with(p));
    stops(&S::Do(stop.clone())) && args.first().map(bare_all) == Some(&**e) && matches!(bare_all(call), X::Call(f, a) if name(f).is_some_and(|f| !ours(f)) && a.iter().all(junk))
}

fn sets<'a>(s: &'a S, v: &X) -> Option<&'a X> {
    match s {
        S::Do(X::Bin("=", a, to)) if **a == *v => Some(to),
        _ => None,
    }
}

/// does anything in here put something new in there
pub fn changes(b: &[S], v: &X) -> bool {
    let mut yes = false;
    each(b, &mut |x| yes |= matches!(x, X::Bin(o, a, _) if power(o) == 1 && **a == *v) || matches!(x, X::Un("&" | "++" | "--", a) | X::Post(a, _) if **a == *v));
    yes
}

fn jumps(b: &[S]) -> bool {
    let mut yes = false;
    lists_ref(b, &mut |s| yes |= matches!(s, S::Goto(_) | S::Label(_) | S::Break | S::Continue));
    yes
}

/// (object, how far into its class) for `x.klass + 5`
fn into_class(x: &X) -> Option<(&X, u64)> {
    let X::Cast(_, at) = x else { return None };
    let (of, n) = match &**at {
        X::Bin("+", of, n) => (&**of, match &**n { X::Num(n) => count(n)?, _ => return None }),
        of => (of, 0),
    };
    Some((bare_all(of), n))
}

impl Work<'_> {
    /// `if (x == null) throw`, and `if (!Thing.started) start(Thing)`, as funcs of their own
    pub(super) fn little_ones(&self, b: &mut Vec<S>) {
        lists(b, &mut |b| {
            b.retain(|s| !matches!(s, S::Do(x) if own_call(x, "start_").is_some_and(|a| a.first().is_some_and(|k| always(k).is_some()))));
            for s in b.iter_mut() {
                let S::Do(x) = s else { continue };
                if let Some([x]) = own_call(x, "check_") {
                    let stop = S::Do(X::Call(Box::new(X::Name("stop_null_0".into())), vec![]));
                    *s = S::If(X::Bin("==", Box::new(bare(x).clone()), Box::new(X::Num("0".into()))), vec![stop], vec![]);
                }
            }
        });
    }

    /// `v = Thing; make(v)`, and later v is something else. put it right where it gets used
    pub(super) fn carry(&self, b: &mut Vec<S>) {
        let mut never = HashSet::new();
        each(b, &mut |x| if let X::Un("&", a) = x { never.extend(name(a).map(String::from)) });
        let mut tried = HashSet::new();
        let fine = |v: &X| name(v).is_some_and(|v| self.kinds.contains_key(v) && !self.given.contains(v) && !never.contains(v));
        lists(b, &mut |b| {
            let mut i = 0;
            while i < b.len() {
                i += 1;
                let S::Do(X::Bin("=", v, to)) = &b[i - 1] else { continue };
                let (true, Some(what)) = (fine(v), always(to)) else { continue };
                let (v, what) = ((**v).clone(), X::Name(what.into()));
                tried.insert(name(&v).unwrap_or_default().to_string());
                let mut over = false;
                let mut j = i;
                while j < b.len() {
                    // somebody could get here from somewhere else
                    if matches!(b[j], S::Label(_) | S::Case(_)) {
                        break;
                    }
                    if let S::Do(X::Bin("=", a, to)) = &mut b[j] {
                        if **a == v {
                            swap_name(to, &v, &what);
                            over = true;
                            break;
                        }
                    }
                    let here = std::slice::from_ref(&b[j]);
                    if changes(here, &v) || jumps(here) && uses(here, &v) > 0 {
                        break;
                    }
                    change(&mut b[j..=j], &mut |x| if *x == v { *x = what.clone() });
                    if matches!(b[j], S::Return(_)) || stops(&b[j]) {
                        over = true;
                        break;
                    }
                    j += 1;
                }
                if over && !jumps(&b[i..j.min(b.len())]) {
                    i -= 1;
                    b.remove(i);
                }
            }
        });
        // nobody asks for those anymore
        for v in tried {
            let me = X::Name(v);
            let mut set = 0;
            lists_ref(b, &mut |s| set += sets(s, &me).is_some_and(|to| always(to).is_some()) as usize);
            if set == uses(b, &me) {
                lists(b, &mut |b| b.retain(|s| sets(s, &me).is_none()));
            }
        }
    }

    /// il2cpp's last thing, nobody can see it in c#. ghidra also calls whatever is in the same register later "method"
    pub(super) fn last_ones(&self, b: &mut Vec<S>) {
        let me = X::Name("method".into());
        let mut reads = 0;
        each(b, &mut |x| if let X::Call(f, args) = x {
            if args.last() == Some(&me) && who(self.n, f, args).is_some_and(|m| args.len() == m.takes + !m.fixed as usize + 1) {
                reads += 1;
            }
        });
        let mut set = 0;
        lists_ref(b, &mut |s| set += sets(s, &me).is_some_and(|to| quiet(to) && uses(&[S::Do(to.clone())], &me) == 0) as usize);
        if set == 0 || set + reads != uses(b, &me) {
            return;
        }
        change(b, &mut |x| if let X::Call(_, args) = x {
            if let Some(a) = args.last_mut().filter(|a| **a == me) {
                *a = X::Num("0".into());
            }
        });
        lists(b, &mut |b| b.retain(|s| sets(s, &me).is_none()));
    }

    /// the kind of an object, the closest anybody can say
    fn class_kind(&self, x: &X) -> Option<String> {
        let known = |k: &String| ["T_", "Y_", "G_"].iter().any(|p| k.starts_with(p)) && k.ends_with('*') && !k.ends_with("**");
        if let X::Cast(_, a) = x {
            if let Some(k) = self.class_kind(a) {
                return Some(k);
            }
        }
        self.kind(x).filter(known)
    }

    /// slot n of whatever that is, when what it takes fits. floats and structs go somewhere else, ghidra can't know the order there
    fn in_slot(&self, kind: &str, slot: u64, args: usize) -> Option<String> {
        let n = self.n.slot(kind.strip_suffix('*')?, u32::try_from(slot).ok()?)?;
        let m = virt(self.n, &n)?;
        let plain = |l: &String| !l.starts_with(['?', 's', 'f', 'd', 'v']);
        (!m.fixed && m.takes == args && m.kinds.len() == args && m.kinds.iter().all(plain) && !m.back.starts_with(['?', 's'])).then_some(n)
    }

    /// `(*x.klass[600])(x, 5, x.klass[608])` is `x.Method(5)`
    /// `(*d->code)(d->object, 5, d->method)` is `d(5)`
    pub(super) fn invokes(&self, b: &mut Vec<S>) {
        let Some((_, first, last)) = self.n.delegate() else { return };
        change(b, &mut |x| {
            let X::Call(f, args) = x else { return };
            let Some(d) = stored(self.n, f) else { return };
            let is = |a: &X, f: u32| matches!(bare_all(a), X::Dot(on, g) if bare_all(on) == bare_all(d) && id(g, "f_") == Some(f));
            let Some(at) = args.iter().position(|a| first.iter().flatten().any(|f| is(a, *f))) else { return };
            if at + 1 >= args.len() || !is(&args[args.len() - 1], last) || !quiet(d) {
                return;
            }
            let Some((name, m)) = self.kind(d).and_then(|k| self.n.invoke(k.strip_suffix('*')?)).and_then(|f| Some((f.clone(), virt(self.n, &f)?))) else { return };
            // numbers with a dot have registers of their own, so they come first in here
            let (mut dots, mut rest) = (args[..at].iter(), args[at + 1..args.len() - 1].iter());
            let mut out = vec![d.clone()];
            for k in &m.kinds {
                let a = match &k[..] {
                    "f" | "d" => dots.next(),
                    // could be in pieces
                    k if k.starts_with(['s', '?']) => rest.next().filter(|a| match a {
                        X::Un("&", a) => self.kind(a) == c_kind(k),
                        a => self.kind(a) == c_kind(k),
                    } && !k.starts_with('?')),
                    _ => rest.next(),
                };
                let Some(a) = a else { return };
                out.push(a.clone());
            }
            if dots.next().is_some() || rest.next().is_some() || m.kinds.len() != m.takes {
                return;
            }
            out.push(X::Num("0".into()));
            *x = X::Call(Box::new(X::Name(name)), out);
        });
    }

    pub(super) fn virtuals(&self, b: &mut Vec<S>) {
        let Some(start) = self.n.first_slot() else { return };
        // the class can be in a variable. right before, or it only ever gets that one thing
        let mut all: HashMap<String, Vec<X>> = HashMap::new();
        each(b, &mut |x| if let X::Bin("=", v, to) = x {
            if let Some(v) = name(v) {
                all.entry(v.into()).or_default().push((**to).clone());
            }
        });
        let never: HashSet<String> = self.given.iter().filter(|v| !all.contains_key(*v)).cloned().collect();
        let class_of = |k: &X, of: &X| match k {
            X::Dot(a, f) => f == "klass" && bare_all(a) == of,
            X::Un("*", a) => bare_all(a) == of,
            _ => false,
        };
        // only these were for finding out who to call
        let gone = std::cell::RefCell::new(HashSet::new());
        let one = |x: &mut X, near: &HashMap<String, X>| {
            let X::Call(f, args) = &*x else { return };
            let (X::Un("*", f), [me, mid @ .., last]) = (&**f, &args[..]) else { return };
            let (X::Un("*", f), X::Un("*", last)) = (&**f, bare_all(last)) else { return };
            let (Some((k, at)), Some((k2, at2))) = (into_class(f), into_class(last)) else { return };
            if k != k2 || at2 != at + 8 || at < start || (at - start) % 16 != 0 {
                return;
            }
            let of = bare_all(me);
            let known = class_of(k, of) || name(k).is_some_and(|v| {
                near.get(v).is_some_and(|k| class_of(bare_all(k), of)) || matches!(all.get(v).map(|a| &a[..]), Some([one]) if class_of(bare_all(one), of) && name(of).is_some_and(|o| never.contains(o)))
            });
            let Some(n) = self.class_kind(me).filter(|_| known).and_then(|kind| self.in_slot(&kind, (at - start) / 16, mid.len())) else { return };
            let mut args = args.clone();
            if let Some(last) = args.last_mut() {
                *last = X::Num("0".into());
            }
            gone.borrow_mut().extend(name(k).map(String::from));
            *x = X::Call(Box::new(X::Name(n)), args);
        };
        lists(b, &mut |b| {
            let mut near: HashMap<String, X> = HashMap::new();
            for s in b.iter_mut() {
                if matches!(s, S::Label(_) | S::Case(_)) {
                    near.clear();
                }
                // only the part that runs first, what's inside has its own turn
                match s {
                    S::Do(x) | S::If(x, ..) | S::Return(Some(x)) => change_x(x, &mut |x| one(x, &near)),
                    _ => {}
                }
                let here = std::slice::from_ref(&*s);
                near.retain(|v, k| {
                    let mut fine = !changes(here, &X::Name(v.clone()));
                    each_x(k, &mut |x| fine &= name(x).is_none() || !changes(here, x));
                    fine
                });
                if let S::Do(X::Bin("=", v, k)) = here.first().unwrap_or(&S::Break) {
                    if let (Some(v), X::Dot(..) | X::Un("*", _)) = (name(v), bare_all(k)) {
                        if self.kinds.contains_key(v) {
                            near.insert(v.into(), (**k).clone());
                        }
                    }
                }
            }
        });
        unread(b, &gone.into_inner());
    }

    /// it goes through the list of interfaces its class has, and asks a helper when it's not in there. what comes out is the same
    pub(super) fn interfaces(&self, b: &mut Vec<S>) {
        let mut gone: HashSet<String> = HashSet::new();
        lists(b, &mut |b| {
            let mut i = 0;
            while i + 1 < b.len() {
                i += 1;
                // r = lookup(x, Thing, 1);
                let S::Do(X::Bin("=", r, to)) = &b[i - 1] else { continue };
                let (Some(rn), X::Call(f, args)) = (name(r), bare_all(to)) else { continue };
                let [obj, k, X::Num(slot)] = &args[..] else { continue };
                let (true, Some(kind), Some(slot)) = (name(f).is_some_and(|f| !["m_", "v_", "inv_", "same_", "generic_", "new_", "is_", "swap_", "box_", "ready_", "start_", "make_", "barrier_", "check_", "stop_"].iter().any(|p| f.starts_with(p))), wanted(k), count(slot)) else { continue };
                let (r, of, k) = ((**r).clone(), bare_all(obj).clone(), bare_all(k).clone());
                let mut from = i - 1;
                let mut to = i;
                let mut reads = HashSet::new();
                let mut mine: HashSet<String> = [rn.to_string()].into();
                // the search in front of it
                if let (Some(s @ S::If(c, yes, no)), Some(S::Label(l))) = (i.checked_sub(2).and_then(|k| b.get(k)), b.get(i)) {
                    let (mut calls, mut asks, mut there, mut out) = (false, false, 0, 0);
                    let here = std::slice::from_ref(s);
                    each(here, &mut |x| {
                        calls |= matches!(x, X::Call(..)) || matches!(x, X::Bin(o, a, _) if power(o) == 1 && name(a).is_none());
                        asks |= matches!(x, X::Bin("==", _, b) if *bare_all(b) == k);
                        if let X::Bin("=", a, _) = x {
                            mine.extend(name(a).map(String::from));
                        }
                    });
                    each_x(c, &mut |x| mine.extend(name(x).map(String::from)));
                    // and the class it looks in
                    each(here, &mut |x| reads.extend(name(x).filter(|v| self.kinds.contains_key(*v) && !self.given.contains(*v)).map(String::from)));
                    reads.retain(|v| Some(&v[..]) != name(&of));
                    lists_ref(here, &mut |s| {
                        there += (*s == S::Goto(l.clone())) as usize;
                        out += matches!(s, S::Goto(_) | S::Return(_) | S::Break | S::Continue | S::Label(_)) as usize;
                    });
                    if calls || !asks || there != 1 || out != 1 || !no.is_empty() || yes.is_empty() || mine.iter().any(|v| self.given.contains(v)) {
                        continue;
                    }
                    from = i - 2;
                    to = i + 1;
                }
                // (*r[0])(x, 5, r[1]) has to be in the next line
                let Some(next) = b.get(to) else { continue };
                let mut hit = None;
                let mut also = 0;
                let mut look = |x: &X| if let X::Call(f, args) = x {
                    let first = matches!(&**f, X::Un("*", a) if matches!(bare_all(a), X::Un("*", a) if *bare_all(a) == r));
                    let last = args.last().is_some_and(|a| matches!(bare_all(a), X::At(a, n) if **a == r && matches!(&**n, X::Num(n) if n == "1")));
                    if first && last && args.len() >= 2 && *bare_all(&args[0]) == of {
                        also += 1;
                        hit = self.in_slot(&kind, slot, args.len() - 2);
                    }
                };
                match next {
                    S::Do(x) | S::If(x, ..) | S::Return(Some(x)) => each_x(x, &mut look),
                    _ => continue,
                }
                let (Some(n), 1) = (hit, also) else { continue };
                if uses(std::slice::from_ref(next), &r) != 2 {
                    continue;
                }
                let new = |x: &mut X| if let X::Call(f, args) = x {
                    if args.last().is_some_and(|a| matches!(bare_all(a), X::At(a, _) if **a == r)) {
                        **f = X::Name(n.clone());
                        *args.last_mut().unwrap() = X::Num("0".into());
                        // it only does that when it isn't one already
                        if self.class_kind(&args[0]).as_ref() != Some(&kind) {
                            args[0] = X::Cast(kind.clone(), Box::new(bare_all(&args[0]).clone()));
                        }
                    }
                };
                match &mut b[to] {
                    S::Do(x) | S::If(x, ..) | S::Return(Some(x)) => change_x(x, &mut { new }),
                    _ => {}
                }
                b.drain(from..to);
                gone.extend(mine);
                gone.extend(reads);
                i = from;
            }
        });
        unread(b, &gone);
    }

    /// `x is a Thing? if not, throw` is `(Thing)x`
    pub(super) fn checked_casts(&self, b: &mut [S]) {
        for i in 0..b.len() {
            // if (x == null) n = null; else { n = is(x, Thing); if (n == null) throw; }
            if let S::If(X::Bin("==", v, z), yes, no) = &b[i] {
                if let ([S::Do(X::Bin("=", n, null))], [S::Do(X::Bin("=", n2, is)), S::If(X::Bin("==", n3, z2), stop, none)]) = (&yes[..], &no[..]) {
                    if let Some([x, k, ..]) = own_call(is, "is_") {
                        let fine = zero(z) && zero(null) && zero(z2) && n == n2 && bare_all(n3) == &**n && name(n).is_some() && none.is_empty() && stop.len() == 1 && stops(&stop[0]) && bare_all(x) == bare_all(v);
                        if let (true, Some(k)) = (fine, wanted(k)) {
                            b[i] = S::Do(X::Bin("=", n.clone(), Box::new(X::Cast(k, Box::new(bare_all(x).clone())))));
                            continue;
                        }
                    }
                }
            }
            // if (x != null && x.klass != Thing) throw; and the next line uses x
            let S::If(c, stop, none) = &b[i] else { continue };
            if !none.is_empty() || stop.len() != 1 || !stops(&stop[0]) {
                continue;
            }
            let (null, klass) = match c {
                X::Bin("&&", a, b) => match (&**a, &**b) {
                    (X::Bin("!=", v, z), X::Bin("!=", a, k)) if zero(z) => (v, (a, k)),
                    _ => continue,
                },
                X::Un("!", c) => match &**c {
                    X::Bin("||", a, b) => match (&**a, &**b) {
                        (X::Bin("==", v, z), X::Bin("==", a, k)) if zero(z) => (v, (a, k)),
                        _ => continue,
                    },
                    _ => continue,
                },
                _ => continue,
            };
            let v = bare_all(null).clone();
            let (true, Some(k)) = (name(&v).is_some() && matches!(bare_all(klass.0), X::Dot(a, f) if f == "klass" && *bare_all(a) == v), wanted(klass.1)) else { continue };
            let Some(next @ S::Do(x)) = b.get(i + 1) else { continue };
            // it has to be in there before anything else happens
            let first = if let X::Bin("=", _, x) = x { bare_all(x) } else { x };
            let inside = matches!(first, X::Call(_, args) if args.contains(&v)) || *first == v;
            if !inside || uses(std::slice::from_ref(next), &v) != 1 {
                continue;
            }
            change(&mut b[i + 1..i + 2], &mut |x| match x {
                X::Call(_, args) => args.iter_mut().filter(|a| **a == v).for_each(|a| *a = X::Cast(k.clone(), Box::new(v.clone()))),
                X::Bin("=", _, x) if **x == v => **x = X::Cast(k.clone(), Box::new(v.clone())),
                _ => {}
            });
            b[i] = S::If(X::Num("0".into()), vec![], vec![]);
        }
    }

    /// `box(Thing, &v)` is `(object)v`. only when v is all of it
    pub(super) fn boxes(&mut self, b: &mut [S]) {
        // `int v[1]` that only ever gets used as v[0]
        let one = |x: &X| matches!(x, X::At(_, i) if zero(i));
        let mut lists: Vec<String> = self.kinds.iter().filter(|(_, k)| k.ends_with("[]")).map(|(v, _)| v.clone()).collect();
        lists.retain(|v| {
            let me = X::Name(v.clone());
            let (mut fine, mut boxed) = (0, 0);
            each(b, &mut |x| {
                fine += (one(x) && matches!(x, X::At(a, _) if **a == me)) as usize;
                boxed += own_call(x, "box_").is_some_and(|a| a.len() == 2 && bare_all(&a[1]) == &me && !matches!(x, X::Cast(..))) as usize;
            });
            boxed > 0 && fine + boxed == uses(b, &me)
        });
        for v in lists {
            let me = X::Name(v.clone());
            change(b, &mut |x| {
                if one(x) && matches!(x, X::At(a, _) if **a == me) {
                    *x = me.clone();
                } else if let X::Call(f, args) = x {
                    if name(f).is_some_and(|f| f.starts_with("box_")) && args.len() == 2 && *bare_all(&args[1]) == me {
                        args[1] = X::Un("&", Box::new(me.clone()));
                    }
                }
            });
            if let Some(k) = self.kinds.get_mut(&v) {
                k.truncate(k.len() - 2);
            }
        }
        change(b, &mut |x| {
            if own_call(x, "box_").is_none() || matches!(x, X::Cast(..)) {
                return;
            }
            let X::Call(_, args) = x else { return };
            let [k, at] = &args[..] else { return };
            let (Some(k), X::Un("&", v)) = (name(bare_all(k)).and_then(|k| id(k, "cls_")), bare_all(at)) else { return };
            let Some(kind) = name(v).and_then(|v| self.kinds.get(v)) else { return };
            let number = ["bool", "char", "sbyte", "byte", "short", "ushort", "int", "uint", "long", "ulong", "longlong", "ulonglong", "float", "double"].contains(&&kind[..]);
            if *kind == format!("T_{k}") || number && self.n.is_plain(k) {
                args[1] = (**v).clone();
            }
        });
    }

    /// before something goes in a list there's a check that it fits. c# does that by itself, so when it really goes in there nobody wrote this one
    pub(super) fn fits(&self, b: &mut Vec<S>) {
        // (what goes in, the list, where the answer goes)
        fn asks(s: &S) -> Option<(&X, &X, &X)> {
            let S::Do(X::Bin("=", v, is)) = s else { return None };
            let [x, k, ..] = own_call(is, "is_")? else { return None };
            let X::Un("*", k) = bare_all(k) else { return None };
            let (class, 0x40) = into_class(k)? else { return None };
            let X::Dot(l, f) = class else { return None };
            (f == "klass").then_some((bare_all(x), bare_all(l), v))
        }
        fn throws(s: &S, v: &X) -> bool {
            matches!(s, S::If(X::Bin("==", a, z), yes, no) if **a == *v && zero(z) && no.is_empty() && (yes.len() == 1 && stops(&yes[0]) || yes.len() == 2 && makes_error(yes)))
        }
        // it has to go in before anything else happens
        fn goes_in(b: &[S], x: &X, l: &X) -> bool {
            for s in b {
                match s {
                    S::Do(X::Bin("=", to, what)) => {
                        if matches!(&**to, X::At(a, _) if matches!(&**a, X::Dot(a, f) if f == "items" && **a == *l)) && bare_all(what) == x {
                            return true;
                        }
                        if !quiet(what) || name(to).is_none() || **to == *x || **to == *l {
                            return false;
                        }
                    }
                    S::If(c, yes, no) if quiet(c) && no.is_empty() => if !(yes.len() == 1 && stops(&yes[0])) {
                        return goes_in(yes, x, l);
                    },
                    _ => return false,
                }
            }
            false
        }
        // does somebody still want the old answer
        fn read(b: &[S], v: &X) -> Option<bool> {
            for s in b {
                let here = std::slice::from_ref(s);
                match s {
                    S::Return(_) => return Some(uses(here, v) > 0),
                    s if stops(s) => return Some(uses(here, v) > 0),
                    _ if uses(here, v) == 0 && !jumps(here) => {}
                    s if sets(s, v).is_some_and(|to| uses(&[S::Do(to.clone())], v) == 0) => return Some(false),
                    S::If(c, yes, no) if uses(&[S::Do(c.clone())], v) == 0 => match (read(yes, v), read(no, v)) {
                        (Some(true), _) | (_, Some(true)) => return Some(true),
                        (Some(false), Some(false)) => return Some(false),
                        _ => {}
                    },
                    _ => return Some(true),
                }
            }
            None
        }
        let whole = b.clone();
        lists(b, &mut |b| {
            let mut i = 0;
            while i < b.len() {
                let (found, n) = match &b[i] {
                    S::If(X::Bin("!=", x, z), yes, no) if zero(z) && no.is_empty() && yes.len() == 2 => (asks(&yes[0]).filter(|a| throws(&yes[1], a.2) && a.0 == bare_all(x)), 1),
                    s => (asks(s).filter(|a| b.get(i + 1).is_some_and(|s| throws(s, a.2))), 2),
                };
                let gone = found.is_some_and(|(x, l, v)| {
                    let old = read(&b[i + n..], v);
                    let elsewhere = || uses(&whole, v) == uses(b, v);
                    name(x).is_some() && name(l).is_some() && goes_in(&b[i + n..], x, l) && (old == Some(false) || old.is_none() && elsewhere())
                });
                if gone {
                    b.drain(i..i + n);
                } else {
                    i += 1;
                }
            }
        });
    }

    /// a bool that ghidra put in a bigger number: `(v & 1) != 0`
    pub(super) fn bools(&mut self, b: &mut [S]) {
        let mut set: HashMap<String, bool> = HashMap::new();
        let mut asked: HashMap<String, usize> = HashMap::new();
        each(b, &mut |x| match x {
            X::Bin("=", v, to) => if let Some(v) = name(v) {
                let yes = self.kind(to).is_some_and(|k| k == "bool");
                *set.entry(v.into()).or_insert(true) &= yes;
            },
            X::Bin("==" | "!=", a, z) if zero(z) => if let X::Bin("&", v, one) = bare(a) {
                if let (Some(v), X::Num(n)) = (name(bare(v)), &**one) {
                    *asked.entry(v.into()).or_default() += (count(n) == Some(1)) as usize;
                }
            },
            X::Cast(k, a) if k == "bool" => if let X::Bin("&", v, one) = bare(a) {
                if let (Some(v), X::Num(n)) = (name(bare(v)), &**one) {
                    *asked.entry(v.into()).or_default() += (count(n) == Some(1)) as usize;
                }
            },
            _ => {}
        });
        for (v, _) in set.into_iter().filter(|s| s.1) {
            let me = X::Name(v.clone());
            let mut writes = 0;
            each(b, &mut |x| writes += matches!(x, X::Bin("=", a, _) if **a == me) as usize);
            if self.given.contains(&v) || !self.kinds.get(&v).is_some_and(|k| ["ulong", "uint", "undefined8", "undefined4", "byte", "undefined", "undefined1", "long", "int"].contains(&&k[..])) {
                continue;
            }
            let q = asked.get(&v).copied().unwrap_or(0);
            let mut plain = 0;
            each(b, &mut |x| plain += matches!(x, X::Cast(k, a) if k == "bool" && **a == me) as usize);
            if q + plain == 0 || writes + q + plain != uses(b, &me) {
                continue;
            }
            change(b, &mut |x| {
                let new = match x {
                    X::Bin(o @ ("==" | "!="), a, z) if zero(z) && matches!(bare(a), X::Bin("&", v, _) if *bare(v) == me) => if *o == "!=" { me.clone() } else { X::Un("!", Box::new(me.clone())) },
                    X::Cast(k, a) if k == "bool" && (**a == me || matches!(bare(a), X::Bin("&", v, _) if *bare(v) == me)) => me.clone(),
                    _ => return,
                };
                *x = new;
            });
            self.kinds.insert(v, "bool".into());
        }
    }
}

fn swap_name(x: &mut X, v: &X, to: &X) {
    change_x(x, &mut |x| if x == v { *x = to.clone() });
}

/// variables that only helped to find out who to call: the lines that fill them can go when nobody reads what's in there
pub fn unread(b: &mut Vec<S>, all: &HashSet<String>) {
    // those can be a part of the thing next to them
    let all: Vec<&String> = all.iter().filter(|v| !v.contains("Stack_")).collect();
    loop {
        let before = all.iter().map(|v| uses(b, &X::Name(v.to_string()))).sum::<usize>();
        for v in &all {
            let me = X::Name(v.to_string());
            let mut set = 0;
            lists_ref(b, &mut |s| set += sets(s, &me).is_some_and(|to| quiet(to) && uses(&[S::Do(to.clone())], &me) == 0) as usize);
            if set > 0 && set == uses(b, &me) {
                lists(b, &mut |b| b.retain(|s| sets(s, &me).is_none()));
                continue;
            }
            // something else goes in there before anybody looks
            lists(b, &mut |b| {
                let mut i = 0;
                while i < b.len() {
                    i += 1;
                    if !sets(&b[i - 1], &me).is_some_and(quiet) {
                        continue;
                    }
                    let over = b[i..].iter().find_map(|s| match s {
                        s if sets(s, &me).is_some_and(|to| uses(&[S::Do(to.clone())], &me) == 0) => Some(true),
                        s if uses(std::slice::from_ref(s), &me) > 0 || jumps(std::slice::from_ref(s)) => Some(false),
                        S::Return(_) => Some(true),
                        s if stops(s) => Some(true),
                        _ => None,
                    });
                    if over == Some(true) {
                        i -= 1;
                        b.remove(i);
                    }
                }
            });
        }
        if all.iter().map(|v| uses(b, &X::Name(v.to_string()))).sum::<usize>() == before {
            return;
        }
    }
}

/// v_12 = method 12, v_12_345 = the same in the type at 345
/// d, when this is the code in it
pub fn stored<'a>(n: &dyn Names, f: &'a X) -> Option<&'a X> {
    let f = if let X::Un("*", f) = f { f } else { f };
    match bare_all(f) {
        X::Dot(d, f) if id(f, "f_").is_some_and(|f| n.delegate().is_some_and(|d| d.0 == f)) => Some(d),
        _ => None,
    }
}

pub fn virt(n: &dyn Names, f: &str) -> Option<Method> {
    let f = f.strip_prefix("v_").or(f.strip_prefix("inv_"))?;
    let mut m = match f.split_once('_') {
        Some((m, at)) => n.method_of(m.parse().ok()?, at.parse().ok()?)?,
        None => n.method(f.parse().ok()?)?,
    };
    // `base.` would be somebody else
    m.open = false;
    Some(m)
}
