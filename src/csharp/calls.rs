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
    let ours = |f: &str| ["m_", "v_", "inv_", "unbox_", "isa_", "same_", "generic_", "maker_", "new_", "make_"].iter().any(|p| f.starts_with(p));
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

/// `*(long *)(*v + 0x40)`: v. every class says in there what it's a kind of, for an enum that's still the enum
fn inside(x: &X) -> Option<&X> {
    let X::Un("*", x) = bare_all(x) else { return None };
    match bare_all(x) {
        X::Bin("+", k, n) if matches!(&**n, X::Num(n) if count(n) == Some(0x40)) => Some(bare_all(k)),
        X::Un("&", x) => match &**x {
            X::Dot(k, f) if f == "field_0x40" => Some(bare_all(k)),
            _ => None,
        },
        _ => None,
    }
}
/// (what's asked, which class, is it the same)
fn boxed_as(c: &X) -> Option<(&X, u32, bool)> {
    let X::Bin(o @ ("==" | "!="), a, k) = c else { return None };
    let of = match inside(a)? {
        X::Un("*", v) => v,
        X::Dot(v, f) if f == "klass" => v,
        _ => return None,
    };
    Some((bare_all(of), id(name(inside(k)?)?, "cls_")?, *o == "=="))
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
        let mut new = b.clone();
        // a variable that kept half of what it found could still be wanted somewhere. then that can't go
        *b = if self.look_up(&mut new, true) { new } else {
            self.look_up(b, false);
            return;
        };
    }
    /// between = ghidra put a few other lines between the search and the call
    fn look_up(&self, b: &mut Vec<S>, between: bool) -> bool {
        const GONE: &str = "found before";
        let mut halves: HashSet<String> = HashSet::new();
        let mut gone: HashSet<String> = HashSet::new();
        let why = |w: &str| if cfg!(test) && std::env::var("UNMETA_IFACES").is_ok() { eprintln!("iface: {w} m_{}", self.me.unwrap_or(0)) };
        lists(b, &mut |b| {
            let mut i = 0;
            while i + 1 < b.len() {
                i += 1;
                // r = lookup(x, Thing, 1);
                let S::Do(X::Bin("=", r, to)) = &b[i - 1] else { continue };
                let (Some(rn), X::Call(f, args)) = (name(r), bare_all(to)) else { continue };
                let [obj, k, X::Num(slot)] = &args[..] else { continue };
                let (true, Some(kind), Some(slot)) = (name(f).is_some_and(|f| !["m_", "v_", "inv_", "unbox_", "isa_", "same_", "generic_", "maker_", "new_", "is_", "swap_", "box_", "ready_", "start_", "make_", "barrier_", "check_", "stop_"].iter().any(|p| f.starts_with(p))), wanted(k), count(slot)) else { continue };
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
                        why("odd search"); continue;
                    }
                    from = i - 2;
                    to = i + 1;
                }
                // (*r[0])(x, 5, r[1]) has to be in the next line
                let (mut at, mut code, mut last) = (to, None, None);
                while let (true, Some(S::Do(X::Bin("=", v, x)))) = (between, b.get(at)) {
                    let mine = |x: &X| uses(&[S::Do(x.clone())], v) > 0;
                    if name(v).is_none() || **v == r || mine(&of) {
                        break;
                    }
                    match bare_all(x) {
                        X::Un("*", a) if **a == r && code.is_none() => code = Some((**v).clone()),
                        X::At(a, n) if **a == r && last.is_none() && matches!(&**n, X::Num(n) if n == "1") => last = Some((**v).clone()),
                        x if quiet(x) && uses(&[S::Do(x.clone())], &r) == 0 && code.as_ref() != Some(&**v) && last.as_ref() != Some(&**v) => {}
                        _ => break,
                    }
                    at += 1;
                }
                let Some(next) = b.get(at) else { why("nothing after"); continue };
                let mut hit = None;
                let mut also = 0;
                // numbers with a dot have registers of their own, so those come first
                let method = self.n.slot(kind.strip_suffix('*').unwrap_or(""), slot as u32).and_then(|n| Some((virt(self.n, &n)?, n))).filter(|(m, _)| {
                    let odd = |l: &String| l.starts_with(['?', 's', 'v']);
                    slot <= u32::MAX as u64 && !m.fixed && m.kinds.len() == m.takes && !m.kinds.iter().any(odd) && !m.back.starts_with(['?', 's'])
                });
                let is_dot = |l: &String| l == "f" || l == "d";
                let dots = method.as_ref().map_or(0, |m| m.0.kinds.iter().filter(|k| is_dot(k)).count());
                let is_first = |f: &X| matches!(f, X::Un("*", a) if matches!(bare_all(a), X::Un("*", a) if *bare_all(a) == r) || code.as_ref() == Some(bare_all(a)));
                let is_last = |args: &[X]| args.last().is_some_and(|a| matches!(bare_all(a), X::At(a, n) if **a == r && matches!(&**n, X::Num(n) if n == "1")) || last.as_ref() == Some(bare_all(a)));
                let mut reads_last = last.is_some();
                let mut look = |x: &X| if let (X::Call(f, args), Some((m, n))) = (x, &method) {
                    // the last one is only there for il2cpp, ghidra leaves it out sometimes
                    let there = is_last(args);
                    if is_first(f) && args.len() == m.takes + 1 + there as usize && *bare_all(&args[dots]) == of {
                        also += 1;
                        reads_last |= there;
                        hit = Some(n.clone());
                    }
                };
                match next {
                    S::Do(x) | S::If(x, ..) | S::Return(Some(x)) => each_x(x, &mut look),
                    _ => { why("no call"); continue }
                }
                let (Some(n), 1) = (hit.clone(), also) else { why(if method.is_some() { "another call" } else { "no method" }); continue };
                if uses(&b[to..=at], &r) != 1 + reads_last as usize {
                    why("used more");
                    continue;
                }
                let Some((m, _)) = &method else { continue };
                let new = |x: &mut X| if let X::Call(f, args) = x {
                    if is_first(f) {
                        **f = X::Name(n.clone());
                        if is_last(args) {
                            args.pop();
                        }
                        let mut rest = args.split_off(dots);
                        let mut out = vec![rest.remove(0)];
                        let (mut first, mut rest) = (args.drain(..), rest.into_iter());
                        out.extend(m.kinds.iter().filter_map(|k| if is_dot(k) { first.next() } else { rest.next() }));
                        drop(first);
                        out.push(X::Num("0".into()));
                        // it only does that when it isn't one already
                        if self.class_kind(&out[0]).as_ref() != Some(&kind) {
                            out[0] = X::Cast(kind.clone(), Box::new(bare_all(&out[0]).clone()));
                        }
                        *args = out;
                    }
                };
                match &mut b[at] {
                    S::Do(x) | S::If(x, ..) | S::Return(Some(x)) => change_x(x, &mut { new }),
                    _ => {}
                }
                for s in &mut b[to..at] {
                    if let S::Do(X::Bin("=", v, x)) = s {
                        if code.as_ref() == Some(&**v) || last.as_ref() == Some(&**v) {
                            **x = X::Name(GONE.into());
                            halves.extend(name(v).map(String::from));
                        }
                    }
                }
                b.drain(from..to);
                gone.extend(mine);
                gone.extend(reads);
                i = from;
            }
        });
        // every method gets one more than it takes, and only il2cpp looks at that one. whatever is still in x3 looks like it to ghidra
        change(b, &mut |x| if let X::Call(f, args) = x {
            if args.last().and_then(|a| name(bare_all(a))).is_some_and(|a| halves.contains(a)) && name(f).is_some_and(|f| f.starts_with("m_")) {
                if who(self.n, f, args).is_some_and(|m| args.len() == m.takes + !m.fixed as usize + 1) {
                    *args.last_mut().unwrap() = X::Num("0".into());
                }
            }
        });
        for v in &halves {
            alive::forget(b, v, &|x| name(x) == Some(GONE));
        }
        let mut left = false;
        each(b, &mut |x| left |= name(x) == Some(GONE));
        if !left {
            unread(b, &gone);
        }
        !left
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

    /// `if (thing != null && thing.klass == Coin)` is `if (thing is Coin)`, when nothing can be built on a coin. in there it's clear what comes out of the box.
    /// known = the things that aren't null, and what they are when that's known too
    fn kinds_of(&self, b: &mut [S], known: &[(X, Option<u32>)]) {
        type Known = Vec<(X, Option<u32>)>;
        let mut known = known.to_vec();
        // what a question says when the answer's yes, or no
        fn says(c: &X, yes: bool, out: &mut Known) {
            match c {
                X::Bin(o, a, b) if *o == if yes { "&&" } else { "||" } => {
                    says(a, yes, out);
                    says(b, yes, out);
                }
                X::Un("!", c) => says(c, !yes, out),
                X::Bin(o, v, z) if *o == if yes { "!=" } else { "==" } && zero(z) && name(bare_all(v)).is_some() => out.push((bare_all(v).clone(), None)),
                X::Bin("==" | "!=", ..) => if let Some((v @ X::Name(_), k, same)) = boxed_as(c) {
                    out.extend((same == yes).then(|| (v.clone(), Some(k))));
                },
                X::Call(f, args) if yes => if let (Some(k), Some(v @ X::Name(_))) = (name(f).and_then(|f| id(f, "isa_")), args.first()) {
                    out.push((v.clone(), Some(k)));
                },
                _ => {}
            }
        }
        // (thing, class, is it one) for `thing.klass == Coin`
        fn asks<'a>(n: &dyn Names, x: &'a X) -> Option<(&'a X, u32, bool)> {
            let X::Bin(o @ ("==" | "!="), of, k) = x else { return None };
            let of = match bare_all(of) {
                X::Un("*", v) => bare_all(v),
                X::Dot(v, f) if f == "klass" => bare_all(v),
                _ => return None,
            };
            let k = id(name(bare_all(k))?, "cls_").filter(|k| n.is_sealed(*k))?;
            quiet(of).then_some((of, k, *o == "=="))
        }
        let isa = |v: &X, k: u32, yes: bool| {
            let is = X::Call(Box::new(X::Name(format!("isa_{k}"))), vec![v.clone()]);
            if yes { is } else { X::Un("!", Box::new(is)) }
        };
        for s in b {
            // in a loop it could have changed the round before
            let here = std::slice::from_ref(s);
            known.retain(|(v, _)| !changes(here, v));
            let mut ask = |x: &mut X| {
                let new = match x {
                    X::Bin(o @ ("&&" | "||"), a, k) => {
                        let (X::Bin(o1, v, z), Some((of, k, yes))) = (&**a, asks(self.n, k)) else { return };
                        if !zero(z) || bare_all(v) != of || yes != (*o == "&&") || *o1 != if yes { "!=" } else { "==" } {
                            return;
                        }
                        isa(of, k, yes)
                    }
                    _ => match asks(self.n, x) {
                        Some((of, k, yes)) if known.iter().any(|(v, _)| v == of) => isa(of, k, yes),
                        _ => return,
                    },
                };
                *x = new;
            };
            match s {
                S::Do(x) | S::If(x, ..) | S::While(x, _) | S::Switch(x, _) | S::Return(Some(x)) => change_x(x, &mut ask),
                _ => {}
            }
            match s {
                S::If(c, a, b) => {
                    let (mut y, mut n) = (known.clone(), known.clone());
                    says(c, true, &mut y);
                    says(c, false, &mut n);
                    self.kinds_of(a, &y);
                    self.kinds_of(b, &n);
                    let over = |b: &[S]| matches!(b.last(), Some(S::Return(_) | S::Goto(_) | S::Break | S::Continue)) || b.last().is_some_and(stops);
                    if over(a) && b.is_empty() {
                        known = n;
                    }
                }
                S::While(_, b) | S::Switch(_, b) | S::Until(b, _) | S::For(_, _, _, b) | S::Each(_, _, b) => self.kinds_of(b, &known),
                // anybody can jump here
                S::Label(_) | S::Case(_) => known.clear(),
                S::Do(X::Bin("=", _, to)) => {
                    let Some((v, k)) = own_call(to, "open_").and_then(|a| if let [x] = a { known.iter().find(|k| k.0 == *bare_all(x) && k.1.is_some()) } else { None }) else { continue };
                    **to = X::Call(Box::new(X::Name(format!("open_in_{}", k.unwrap_or(0)))), vec![v.clone()]);
                }
                _ => {}
            }
        }
    }

    /// one variable for several boxes that have nothing to do with each other: everybody gets their own
    fn apart(&mut self, b: &mut Vec<S>) {
        let mut all = vec![];
        each(b, &mut |x| if let X::Bin("=", p, to) = x {
            if own_call(to, "open_").is_some() && !all.contains(&**p) && name(p).is_some_and(|p| self.kinds.contains_key(p) && !self.given.contains(p)) {
                all.push((**p).clone());
            }
        });
        for me in all {
            let writes = |s: &S| matches!(s, S::Do(X::Bin("=", p, _)) if **p == me);
            // from one write to the next in the same list, or to its end
            let end = |b: &[S], i: usize| (i + 1..b.len()).find(|k| writes(&b[*k])).unwrap_or(b.len());
            let (mut seen, mut parts, mut fine) = (0, 0, true);
            lists(b, &mut |b| for i in 0..b.len() {
                if writes(&b[i]) {
                    let part = &b[i + 1..end(b, i)];
                    fine &= !changes(part, &me);
                    // nobody gets in from somewhere else
                    lists_ref(part, &mut |s| fine &= !matches!(s, S::Case(_) | S::Label(_)));
                    // what the next one gets made of still belongs to this one
                    let next = b.get(end(b, i)).map_or(0, |s| uses(std::slice::from_ref(s), &me) - 1);
                    seen += 1 + uses(part, &me) + next;
                    parts += 1;
                }
            });
            if !fine || parts < 2 || seen != uses(b, &me) {
                continue;
            }
            let old = name(&me).unwrap().to_string();
            let mut n = 0;
            lists(b, &mut |b| {
                let all: Vec<usize> = (0..b.len()).filter(|i| writes(&b[*i])).collect();
                for (k, &i) in all.iter().enumerate() {
                    n += 1;
                    let new = X::Name(format!("{old}r{n}"));
                    let to = all.get(k + 1).copied().unwrap_or(b.len());
                    let mut put = |x: &mut X| if *x == me { *x = new.clone() };
                    change(&mut b[i + 1..to], &mut put);
                    if let Some(S::Do(X::Bin("=", _, x))) = b.get_mut(to) {
                        change_x(x, &mut put);
                    }
                    if let S::Do(X::Bin("=", p, _)) = &mut b[i] {
                        **p = new.clone();
                    }
                }
            });
            for k in 1..=n {
                let kind = self.kinds[&old].clone();
                self.kinds.insert(format!("{old}r{k}"), kind);
            }
        }
    }

    /// `if (thing's class isn't int) throw; p = open(thing); n = *p` is `n = (int)thing`
    pub(super) fn opens(&mut self, b: &mut Vec<S>) {
        /// the ones for something else say so
        fn wrong(s: &S) -> bool {
            matches!(s, S::Do(X::Call(f, args)) if args.is_empty() && name(f).is_some_and(|f| f.strip_prefix("stop_").is_some_and(|f| f.bytes().all(|c| c.is_ascii_digit()))))
        }
        fn size(k: &str) -> usize {
            match k {
                "bool" | "char" | "byte" | "sbyte" | "undefined" | "undefined1" => 1,
                "short" | "ushort" | "undefined2" => 2,
                "int" | "uint" | "float" | "undefined4" => 4,
                "long" | "ulong" | "longlong" | "ulonglong" | "double" | "undefined8" => 8,
                _ => 0,
            }
        }
        /// `*p`, `p[1]`, `*(int *)((long)p + 4)`: all of what was in the box, or the field that's there. old = what p was called before
        fn read(n: &dyn Names, x: &X, me: &X, old: &str, kind: &str) -> Option<X> {
            let old = old.strip_suffix('*')?;
            let num = |n: &X| if let X::Num(n) = n { count(n) } else { None };
            let (at, k) = match x {
                X::At(p, i) if **p == *me => ((num(i)?, size(old) as u64), old),
                X::Un("*", a) => {
                    let (a, k) = if let X::Cast(k, a) = &**a { (&**a, k.strip_suffix('*')?) } else { (&**a, old) };
                    (match a {
                        a if a == me => (0, 1),
                        X::Bin("+", p, i) if **p == *me => (num(i)?, size(old) as u64),
                        X::Bin("+", p, i) if matches!(&**p, X::Cast(l, p) if l == "long" && **p == *me) => (num(i)?, 1),
                        _ => return None,
                    }, k)
                }
                _ => return None,
            };
            let at = at.0.checked_mul(at.1).filter(|n| (at.0 == 0 || at.1 > 0) && *n < 1 << 16)? as u32;
            let (new, kind) = if k == kind && at == 0 {
                return Some(me.clone());
            } else if let Some(class) = id(kind, "T_") {
                // where fields are counts from the start of the box
                let (f, big) = n.field_at(class, at + 16)?;
                (size(k) == big as usize).then_some(())?;
                (X::Dot(Box::new(me.clone()), format!("f_{f}")), c_kind(&n.field(f)?.1)?)
            } else {
                (at == 0 && size(k) > 0 && size(k) == size(kind)).then_some((me.clone(), kind.to_string()))?
            };
            let dots = |k: &str| k == "float" || k == "double";
            Some(if k == kind || k.starts_with("undefined") || kind == "bool" {
                new
            } else if dots(k) != dots(&kind) || kind.ends_with('*') {
                return None;
            } else {
                X::Cast(k.into(), Box::new(new))
            })
        }
        // `if (it is) { .. return } throw` the other way around first
        lists(b, &mut |b| {
            if let [.., S::If(c, yes, no), end] = &b[..] {
                if no.is_empty() && wrong(end) && matches!(yes.last(), Some(S::Return(_) | S::Goto(_) | S::Break | S::Continue)) && boxed_as(c).is_some_and(|a| a.2) {
                    let (Some(end), Some(S::If(X::Bin(_, a, k), yes, _))) = (b.pop(), b.pop()) else { return };
                    b.push(S::If(X::Bin("!=", a, k), vec![end], vec![]));
                    b.extend(yes);
                }
            }
        });
        self.apart(b);
        self.kinds_of(b, &[]);
        /// (the class, where what's in it goes, is there a check in front)
        fn one<'a>(b: &'a [S], i: usize) -> Option<(u32, &'a X, bool)> {
            if let S::Do(X::Bin("=", p, to)) = b.get(i)? {
                if let (X::Call(f, args), Some(_)) = (bare_all(to), name(p)) {
                    if let (Some(k), [x]) = (name(f).and_then(|f| id(f, "open_in_")), &args[..]) {
                        return quiet(x).then_some((k, p, false));
                    }
                }
            }
            let (S::If(c, yes, no), S::Do(X::Bin("=", p, to))) = (b.get(i)?, b.get(i + 1)?) else { return None };
            let (v, k, same) = boxed_as(c)?;
            let ([stop], [], false) = (&yes[..], &no[..], same) else { return None };
            // it could already say which one
            let X::Call(f, args) = bare_all(to) else { return None };
            let ([x], Some(f)) = (&args[..], name(f)?.strip_prefix("open_")) else { return None };
            if !f.bytes().all(|c| c.is_ascii_digit()) && id(f, "in_") != Some(k) {
                return None;
            }
            (wrong(stop) && bare_all(x) == v && quiet(v) && name(p).is_some()).then_some((k, p, true))
        }
        let mut found: HashMap<String, (usize, Option<String>)> = HashMap::new();
        lists(b, &mut |b| for i in 0..b.len() {
            // that one went with the check in front of it
            if i > 0 && one(b, i - 1).is_some_and(|o| o.2) {
                continue;
            }
            if let Some((k, p, _)) = one(b, i) {
                let kind = self.n.unboxed(k).and_then(|l| c_kind(&l)).filter(|k| !k.ends_with('*'));
                let all = found.entry(name(p).unwrap().into()).or_insert((0, kind.clone()));
                all.0 += 1;
                if all.1 != kind { all.1 = None }
            }
        });
        found.retain(|v, (n, kind)| {
            let (Some(kind), Some(old)) = (kind, self.kinds.get(v)) else { return false };
            let me = X::Name(v.clone());
            let (mut writes, mut reads, mut into) = (0, 0, false);
            // something going in the box changes it for everybody who has it
            let mut there = |x: &X| each_x(x, &mut |x| into |= *x == me);
            each(b, &mut |x| match x {
                X::Bin("=", a, _) if **a == me => writes += 1,
                X::Bin(o, a, _) if power(o) == 1 => there(a),
                X::Un("&" | "++" | "--", a) | X::Post(a, _) => there(a),
                x => reads += read(self.n, x, &me, old, kind).is_some() as usize,
            });
            !into && !self.given.contains(v) && writes == *n && writes + reads == uses(b, &me)
        });
        lists(b, &mut |b| {
            let mut i = 0;
            while i < b.len() {
                if let Some((k, _, check)) = one(b, i).filter(|o| name(o.1).is_some_and(|p| found.contains_key(p))) {
                    if check {
                        b.remove(i);
                    }
                    if let S::Do(X::Bin("=", _, to)) = &mut b[i] {
                        if let X::Call(_, args) = bare_all(to) {
                            **to = X::Call(Box::new(X::Name(format!("unbox_{k}"))), vec![bare_all(&args[0]).clone()]);
                        }
                    }
                }
                i += 1;
            }
        });
        change(b, &mut |x| {
            if !matches!(x, X::Un("*", _) | X::At(..)) {
                return;
            }
            let mut v = None;
            each_x(x, &mut |x| v = v.take().or_else(|| name(x).filter(|n| found.contains_key(*n)).map(String::from)));
            let Some((v, Some((_, Some(kind))))) = v.as_ref().map(|v| (v, found.get(v))) else { return };
            if let Some(new) = self.kinds.get(v).and_then(|old| read(self.n, x, &X::Name(v.clone()), old, kind)) {
                *x = new;
            }
        });
        for (v, (_, kind)) in found {
            self.kinds.extend(kind.map(|k| (v, k)));
        }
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
        // the lowest bit of a yes or no is all of it
        let yes = |me: &Self, x: &X| -> Option<X> {
            let is = |x: &X| me.kind(bare_all(x)).is_some_and(|k| k == "bool").then(|| bare_all(x).clone());
            let one = |x: &X, all: bool| matches!(x, X::Num(n) if count(n) == Some(1) || all && count(n) == Some(0xffffffff));
            Some(match bare_all(x) {
                X::Bin("&", a, n) if one(n, false) && matches!(**a, X::Num(_)) => X::Name(if one(a, true) { "true" } else { return None }.into()),
                X::Bin("&", a, n) if one(n, false) => match bare_all(a) {
                    X::Bin("^", a, n) if one(n, true) => not(&is(a)?),
                    X::Un("~", a) => not(&is(a)?),
                    a => is(a)?,
                },
                X::Bin("^", a, n) if one(n, false) => not(&is(a)?),
                _ => return None,
            })
        };
        let low = |x: &X| if let X::Call(f, args) = x { if name(f) == Some("SUB41") && args.len() == 2 && zero(&args[1]) { return Some(args[0].clone()) } None } else { None };
        change(b, &mut |x| {
            let new = match x {
                X::Bin(o @ ("==" | "!="), a, z) if zero(z) => yes(self, a).map(|y| if *o == "!=" { y } else { not(&y) }),
                _ => low(x).and_then(|a| match bare_all(&a) {
                    // the highest one of a number says if it's below 0
                    X::Bin(">>", n, i) if matches!(&**i, X::Num(i) if count(i) == Some(31)) && matches!(&**n, X::Cast(k, _) if k == "uint") && self.kind(bare_all(n)).as_deref() == Some("int") => Some(X::Bin("<", Box::new(bare_all(n).clone()), Box::new(X::Num("0".into())))),
                    x if self.kind(x).as_deref() == Some("bool") => Some(x.clone()),
                    _ => yes(self, &a),
                }),
            };
            if let Some(new) = new {
                *x = new;
            }
        });
        let mut set: HashMap<String, bool> = HashMap::new();
        let mut asked: HashMap<String, usize> = HashMap::new();
        each(b, &mut |x| match x {
            X::Bin("=", v, to) => if let Some(v) = name(v) {
                let fine = self.kind(bare_all(to)).is_some_and(|k| k == "bool") || yes(self, to).is_some() || matches!(&**to, X::Num(n) if count(n).is_some_and(|n| n < 2));
                *set.entry(v.into()).or_insert(true) &= fine;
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
            let mut sure = false;
            each(b, &mut |x| {
                let (hit, really) = match x {
                    X::Cast(k, a) => (k == "bool" && **a == me, true),
                    X::Bin("==" | "!=", a, z) => (**a == me && (zero(z) || self.kind(z).as_deref() == Some("bool")) || **z == me && self.kind(a).as_deref() == Some("bool"), !zero(z)),
                    x => (low(x).is_some_and(|a| *bare_all(&a) == me), true),
                };
                plain += hit as usize;
                sure |= hit && really;
            });
            // 0 and 1 are numbers too, so somebody has to want a yes or no from it
            each(b, &mut |x| sure |= matches!(x, X::Bin("=", a, to) if **a == me && !matches!(**to, X::Num(_))));
            if !sure {
                continue;
            }
            if q + plain == 0 || writes + q + plain != uses(b, &me) {
                continue;
            }
            change(b, &mut |x| {
                let new = match x {
                    X::Bin(o @ ("==" | "!="), a, z) if zero(z) && matches!(bare(a), X::Bin("&", v, _) if *bare(v) == me) => if *o == "!=" { me.clone() } else { X::Un("!", Box::new(me.clone())) },
                    X::Bin(o @ ("==" | "!="), a, z) if **a == me && zero(z) => if *o == "!=" { me.clone() } else { not(&me) },
                    X::Bin("=", a, to) if **a == me => {
                        let to = match &**to {
                            X::Num(n) => X::Name(if count(n) == Some(0) { "false" } else { "true" }.into()),
                            to => yes(self, to).unwrap_or_else(|| bare_all(to).clone()),
                        };
                        X::Bin("=", Box::new(me.clone()), Box::new(to))
                    }
                    _ if low(x).is_some_and(|a| *bare_all(&a) == me) => me.clone(),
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
            alive::forget(b, v, &quiet);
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

/// how the machine code hands them over: the object, the numbers with a dot, then the others
#[cfg(test)]
pub fn dots_first<T: Clone>(kinds: &[String], all: &[T]) -> Vec<T> {
    let dot = |i: &usize| matches!(kinds.get(*i).map(|k| &k[..]), Some("f" | "d"));
    let n = all.len().saturating_sub(1);
    all.iter().take(1).chain((0..n).filter(dot).chain((0..n).filter(|i| !dot(i))).map(|i| &all[i + 1])).cloned().collect()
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
