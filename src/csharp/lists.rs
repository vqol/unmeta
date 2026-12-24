//! what a List does on the inside got copied into everybody who uses one. `list.Add(x)`, `list.Clear()` and `list.Count` again
use super::*;
use super::calls::{changes, unread};

/// `list.Add(x)`: the list, x, who gets called when it's full, and what the game does first: 0 = count, 1 = put it in. the other two can't fail like that
pub const ADD: &str = "list.Add";
/// a struct, piece by piece: its kind, then a field and what goes in there, again and again
pub const MADE: &str = "made";
/// `list.Clear()`: the list, 0 = the count goes first, 1 = last. with a second one: numbers don't have to be wiped, things do
pub const CLEAR: &str = "list.Clear";

/// (where in the list, x) or so, without casts
fn field<'a>(x: &'a X, f: &str) -> Option<&'a X> {
    match bare_all(x) {
        X::Dot(a, g) if g == f => Some(bare_all(a)),
        _ => None,
    }
}
fn store(s: &S) -> Option<(&X, &X)> {
    match s {
        S::Do(X::Bin("=", to, x)) => Some((to, x)),
        _ => None,
    }
}
fn is_num(x: &X, n: u64) -> bool {
    matches!(bare_all(x), X::Num(k) if count(k) == Some(n))
}
/// is this x + 1?
fn one_more(x: &X, of: &X) -> bool {
    matches!(bare_all(x), X::Bin("+", a, b) if bare_all(a) == of && is_num(b, 1))
}
/// a variable, or a field of one
fn steady(x: &X) -> bool {
    match bare_all(x) {
        X::Name(_) => true,
        X::Dot(a, _) => steady(a),
        _ => false,
    }
}

/// what's left of a question when some of it is known. Err = the answer
fn answer(c: X, v: &X) -> Result<X, bool> {
    match c {
        X::Bin(o @ ("==" | "!="), a, z) if bare_all(&a) == v && zero(&z) => Err(o == "!="),
        X::Un("!", a) => answer(*a, v).map(|a| X::Un("!", Box::new(a))).map_err(|x| !x),
        // the left one gets asked first, so only that one can take the other one with it
        X::Bin(o @ ("&&" | "||"), a, b) => match (answer(*a, v), answer(*b, v)) {
            (Err(a), b) if a == (o == "&&") => b,
            (Err(a), _) => Err(a),
            (Ok(a), Err(b)) if b == (o == "&&") => Ok(a),
            (Ok(a), Err(b)) => Ok(X::Bin(o, Box::new(a), Box::new(X::Num((b as u8).to_string())))),
            (Ok(a), Ok(b)) => Ok(X::Bin(o, Box::new(a), Box::new(b))),
        },
        c => Ok(c),
    }
}

impl Work<'_> {
    /// a List always has something to put things in, even an empty one. so nobody has to ask, and then it's not in an if of its own
    pub(super) fn always_there(&self, b: &mut Vec<S>) {
        let Some([items, ..]) = self.n.list().map(|f| f.map(|i| format!("f_{i}"))) else { return };
        lists(b, &mut |b| {
            let mut i = 0;
            while i < b.len() {
                i += 1;
                let Some((v, x)) = store(&b[i - 1]) else { continue };
                if self.var(v).is_none() || !matches!(bare_all(x), X::Dot(_, f) if *f == items) {
                    continue;
                }
                let v = v.clone();
                let mut k = i;
                while k < b.len() && !matches!(b[k], S::Label(_) | S::Case(_)) {
                    if let S::If(c, yes, no) = &mut b[k] {
                        match answer(std::mem::replace(c, X::Num("0".into())), &v) {
                            Ok(x) => *c = x,
                            Err(way) => {
                                let all = std::mem::take(if way { yes } else { no });
                                b.splice(k..=k, all);
                                continue;
                            }
                        }
                    }
                    if changes(std::slice::from_ref(&b[k]), &v) {
                        break;
                    }
                    k += 1;
                }
            }
        });
    }

    pub(super) fn lists(&self, b: &mut Vec<S>) {
        let Some(f) = self.n.list() else { return };
        let [items, size, version] = f.map(|i| format!("f_{i}"));
        let mut helped = HashSet::new();
        // the end of a method is a return too
        if !matches!(b.last(), Some(S::Return(_))) && !b.last().is_some_and(stops) {
            b.push(S::Return(None));
        }
        lists(b, &mut |b| {
            let mut i = 0;
            while i < b.len() {
                // `if (fits) { put it in; return; } bigger(list, x); return;`
                let back = matches!(&b[i], S::If(_, yes, no) if no.is_empty() && matches!((yes.last(), b.get(i + 1), b.get(i + 2)), (Some(S::Return(a)), Some(S::Do(X::Call(..))), Some(S::Return(c))) if a == c));
                let two = back.then(|| b[i..i + 2].to_vec());
                if back {
                    let call = b.remove(i + 1);
                    if let S::If(_, yes, no) = &mut b[i] {
                        yes.pop();
                        no.push(call);
                    }
                }
                let hit = self.add(b, i, [&items, &size, &version]);
                if let (None, Some(two)) = (&hit, two) {
                    b.splice(i..=i, two);
                }
                if let Some((at, call, after, vars)) = hit {
                    b.splice(i..=i, [call].into_iter().chain(after));
                    b.remove(at);
                    helped.extend(vars);
                    continue;
                }
                if let Some((gone, call, after, vars)) = self.empties(b, i, [&items, &size, &version]) {
                    b.splice(i..=i, [call].into_iter().chain(after));
                    for g in gone {
                        b.remove(g);
                    }
                    helped.extend(vars);
                    continue;
                }
                i += 1;
            }
        });
        unread(b, &helped);
        // somebody's still writing in there, so it's not all put back together
        let mut writes = false;
        each(b, &mut |x| writes |= match x {
            X::Bin(o, a, _) if power(o) == 1 => field(a, &size).is_some(),
            X::Un("&" | "++" | "--", a) | X::Post(a, _) => field(a, &size).is_some(),
            _ => false,
        });
        if !writes {
            change(b, &mut |x| if let X::Dot(_, g) = x {
                if *g == size {
                    *g = "Count".into();
                }
            });
        }
    }

    /// a variable of this method that nobody has the place of
    pub(super) fn var<'a>(&self, x: &'a X) -> Option<&'a str> {
        name(x).filter(|v| self.kinds.contains_key(*v))
    }

    /// the line that says `list.version++` between here and there, and nothing in between can have changed the list or done something people see
    fn before(&self, b: &[S], i: usize, list: &X, version: &str, mut want: Vec<(&X, &str)>) -> Option<usize> {
        let mut at = None;
        for j in (0..i).rev() {
            if let Some((to, x)) = store(&b[j]) {
                if at.is_none() && field(to, version) == Some(list) && one_more(x, bare_all(to)) {
                    at = Some(j);
                } else if let Some(k) = want.iter().position(|w| w.0 == to) {
                    if field(x, want[k].1) != Some(list) {
                        return None;
                    }
                    want.remove(k);
                } else if self.var(to).is_none() || !quiet(x) || uses(&[S::Do(list.clone())], to) > 0 {
                    return None;
                }
            } else {
                // only "is there a list in there at all?". any other check belongs to something else
                let S::If(X::Bin("==", a, z), yes, no) = &b[j] else { return None };
                if !zero(z) || self.var(bare_all(a)).is_none() || !no.is_empty() || !matches!(&yes[..], [s] if stops(s)) {
                    return None;
                }
            }
            if at.is_some() && want.is_empty() {
                return at;
            }
        }
        None
    }

    /// v = x, and it already was that when the list wasn't full
    fn was_that(&self, b: &[S], i: usize, v: &X, x: &X) -> bool {
        if self.var(v).is_none() || !steady(x) {
            return false;
        }
        let mut inside = vec![];
        each_x(x, &mut |x| if let X::Dot(_, f) = x { inside.push(f.clone()) });
        for s in b[..i].iter().rev() {
            match store(s) {
                Some((to, from)) if to == v => return bare_all(from) == bare_all(x),
                Some((to, from)) if quiet(from) && uses(&[S::Do(x.clone())], to) == 0 && !matches!(bare_all(to), X::Un(..)) && !matches!(to, X::Dot(_, f) if inside.contains(f)) => {}
                None if matches!(s, S::Do(X::Post(a, _)) if !matches!(&**a, X::Dot(_, f) if inside.contains(f))) => {}
                None if matches!(s, S::If(c, yes, no) if quiet(c) && no.is_empty() && matches!(&yes[..], [s] if stops(s))) => {}
                _ => return false,
            }
        }
        false
    }

    /// looks something up again that's still the same when nobody got called
    fn still(&self, b: &[S], i: usize, list: &X, s: &S) -> bool {
        match store(s) {
            Some((v, x)) => self.was_that(b, i, v, x),
            None => matches!(s, S::If(X::Bin("==", a, z), yes, no) if zero(z) && bare_all(a) == list && no.is_empty() && matches!(&yes[..], [s] if stops(s))),
        }
    }

    /// `items = list.items; list.version++; n = list.size; if (n < items.Length) { list.size = n + 1; items[n] = x; } else bigger(list, x);`
    /// Some((the version line, Add, what comes after it, variables that only helped))
    fn add(&self, b: &[S], i: usize, [items, size, version]: [&str; 3]) -> Option<(usize, S, Vec<S>, Vec<String>)> {
        let S::If(c, yes, no) = &b[i] else { return None };
        let (n, long, yes, no) = match c {
            X::Bin("<", n, l) => (n, l, yes, no),
            X::Bin(">", l, n) => (n, l, yes, no),
            X::Bin("<=", l, n) => (n, l, no, yes),
            X::Bin(">=", n, l) => (n, l, no, yes),
            _ => return None,
        };
        let (n, all) = (bare_all(n), field(long, "Length")?);
        let (vn, va) = (self.var(n)?, self.var(all)?);
        // it gives nothing back, ghidra sometimes thinks it does
        let calls = |s: &'_ S| match s {
            S::Do(X::Call(f, a)) => Some((f.clone(), a.clone())),
            S::Do(X::Bin("=", v, x)) if self.var(v).is_some() => if let X::Call(f, a) = &**x { Some((f.clone(), a.clone())) } else { None },
            _ => None,
        };
        let (at, (f, args)) = no.iter().enumerate().find_map(|(k, s)| Some((k, calls(s)?)))?;
        let item = |a: &X, k: &X| field(a, "items") == Some(all) && bare_all(k) == n;
        let grows = |s: &S| store(s).is_some_and(|(to, x)| field(to, size).is_some() && one_more(x, n));
        let grow = yes.iter().take(2).position(grows)?;
        let list = field(store(&yes[grow])?.0, size)?;
        // the ones before the call only get the thing ready that il2cpp wants to know
        let ready = |s: &S| store(s).is_some_and(|(v, x)| self.var(v).is_some() && quiet(x) && args.iter().take(args.len().max(3) - 1).all(|a| uses(&[S::Do(a.clone())], v) == 0));
        if !steady(list) || !no[..at].iter().all(ready) || !name(&f)?.starts_with("func_") {
            return None;
        }
        // a struct can go in one piece at a time. whoever makes it bigger gets all of the pieces, so that's how many there have to be
        let parts: Vec<(&str, &X)> = yes.iter().filter_map(|s| match store(s)? {
            (X::Dot(a, f), x) if f.starts_with("f_") => matches!(&**a, X::At(a, k) if item(a, k)).then_some((&f[..], x)),
            _ => None,
        }).collect();
        let (x, last, many) = if parts.is_empty() {
            let x = yes[..2.min(yes.len())].iter().find_map(|s| match store(s)? {
                (X::At(a, k), x) if item(a, k) => Some(x.clone()),
                _ => None,
            })?;
            if args.len() < 2 || bare_all(&args[0]) != list || bare_all(&args[1]) != bare_all(&x) {
                return None;
            }
            (x, 2, 2)
        } else {
            let k = parts.len();
            if k < 2 || args.len() <= k || bare_all(&args[k]) != list || !parts.iter().zip(&args).all(|(p, a)| bare_all(p.1) == bare_all(a)) {
                return None;
            }
            let mut made = vec![X::Text(self.kinds.get(va)?.strip_prefix("A_")?.strip_suffix('*')?.into())];
            made.extend(parts.iter().flat_map(|(f, x)| [X::Num(f[2..].into()), (*x).clone()]));
            (X::Call(Box::new(X::Name(MADE.into())), made), k + 1, k + 1)
        };
        let mut inside = false;
        each_x(&x, &mut |x| inside |= matches!(x, X::Dot(_, g) if [items, size, version].contains(&&g[..])) || matches!(x, X::Bin(o, ..) if power(o) == 1));
        if inside || !args[..last].iter().all(quiet) || args.len() > last + 1 {
            return None;
        }
        // what comes after can be in both. a list that got bigger has to look some things up again, the other one still knows
        let (after, again) = (&yes[many..], &no[at + 1..]);
        let known = |s: &S| matches!(store(s), Some((v, x)) if v == all && field(x, items) == Some(list)) || self.still(b, i, list, s);
        let mut left = after.iter().peekable();
        for s in again {
            if left.peek() == Some(&s) {
                left.next();
            } else if !known(s) {
                return None;
            }
        }
        if left.next().is_some() {
            return None;
        }
        let at = self.before(b, i, list, version, vec![(n, size), (all, items)])?;
        let mut vars = vec![vn.to_string(), va.to_string()];
        // where it said which list this is
        no.iter().chain([&S::Do(args.get(last).cloned().unwrap_or(X::Num("0".into())))]).for_each(|s| each(std::slice::from_ref(s), &mut |x| if let Some(v) = self.var(x) { vars.push(v.into()) }));
        vars.retain(|v| !self.given.contains(v));
        Some((at, S::Do(X::Call(Box::new(X::Name(ADD.into())), vec![list.clone(), x, (*f).clone(), X::Num((grow as u8).to_string())])), again.to_vec(), vars))
    }

    /// `list.size = 0; list.version++;`, or `n = list.size; list.size = 0; list.version++; if (n > 0) Array.Clear(list.items, 0, n);`
    fn empties(&self, b: &[S], i: usize, [items, size, version]: [&str; 3]) -> Option<(Vec<usize>, S, Vec<S>, Vec<String>)> {
        let order = |late: bool| X::Num((late as u8).to_string());
        let clear = |args| S::Do(X::Call(Box::new(X::Name(CLEAR.into())), args));
        // looks at what's about to change, or at something that could be null: then it stops with the list half empty
        let asks = |x: &X, list: &X| {
            let mut hit = false;
            each_x(x, &mut |x| hit |= matches!(x, X::Dot(a, f) if f == size || f == version || bare_all(a) != list) || matches!(x, X::At(..) | X::Un("*", _)));
            hit
        };
        let quiet_til = |from: usize, list: &X| b[from + 1..i].iter().all(|s| matches!(store(s), Some((v, x)) if self.var(v).is_some() && quiet(x) && !asks(x, list) && uses(&[S::Do(list.clone())], v) == 0));
        if let S::If(c, yes, no) = &b[i] {
            let n = match c {
                X::Bin(">", n, z) | X::Bin("<", z, n) if zero(bare_all(z)) => bare_all(n),
                _ => return None,
            };
            let vn = self.var(n)?;
            let ([S::Do(X::Call(f, args)), again @ ..], []) = (&yes[..], &no[..]) else { return None };
            let list = args.first().and_then(|a| field(a, items)).filter(|l| steady(l))?;
            let m = who(self.n, f, args)?;
            if m.name != "Clear" || !m.fixed || m.of.is_some() || self.n.class(m.owner)? != "Array" || !is_num(args.get(1)?, 0) || bare_all(args.get(2)?) != n {
                return None;
            }
            let at = (0..i).rev().find(|j| store(&b[*j]).is_some_and(|(to, x)| field(to, version) == Some(list) && one_more(x, bare_all(to))))?;
            let gone = (0..i).rev().find(|j| store(&b[*j]).is_some_and(|(to, x)| field(to, size) == Some(list) && zero(bare_all(x))))?;
            let first = gone.min(at);
            // how many there were comes right before
            let from = (0..first).rev().find(|j| store(&b[*j]).is_some_and(|s| s.0 == n))?;
            let fine = |j: usize| j == at || j == gone || matches!(store(&b[j]), Some((v, x)) if self.var(v).is_some() && quiet(x) && !asks(x, list) && v != n && uses(&[S::Do(list.clone())], v) == 0);
            if field(store(&b[from])?.1, size) != Some(list) || !(from + 1..i).all(fine) {
                return None;
            }
            if !again.iter().all(|s| self.still(b, i, list, s)) {
                return None;
            }
            return Some((vec![gone.max(at), first], clear(vec![list.clone(), order(at < gone), (**f).clone()]), again.to_vec(), vec![vn.into()]));
        }
        let (to, x) = store(&b[i])?;
        // whichever comes second
        let (list, other) = if zero(bare_all(x)) { (field(to, size)?, version) } else { (field(to, version).filter(|_| one_more(x, bare_all(to)))?, size) };
        let from = (0..i).rev().find(|j| store(&b[*j]).is_some_and(|(to, x)| field(to, other) == Some(list) && if other == size { zero(bare_all(x)) } else { one_more(x, bare_all(to)) }))?;
        // the other kind of clear isn't done yet
        let more = b[i + 1..].iter().any(|s| matches!(s, S::If(..)) && uses(std::slice::from_ref(s), &X::Dot(Box::new(list.clone()), items.into())) > 0);
        (steady(list) && quiet_til(from, list) && !more).then(|| (vec![from], clear(vec![list.clone(), order(other == version)]), vec![], vec![]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// what a method with that in it looks like
    fn say(body: &str) -> String {
        let c = format!("void m_5(T_33 *this,T_30 *l,int x,float f,float g,void *method)\n{{\n  A_5 *pA;\n  A_s40 *pS;\n  uint n;\n  void *pv;\n  int k;\n{body}\n}}\n");
        let d = translate(&c, 33, &same::Fake).expect("can't read that");
        let all = all::ALL.lock().unwrap();
        assert!(all.1.is_empty(), "{}", all.1.join("\n"));
        d.body.split_whitespace().collect::<Vec<_>>().join(" ")
    }
    const ADDS: &str = "pv = gen_7; pA = l->f_901; l->f_903 = l->f_903 + 1; if (pA == (A_5 *)0x0) { stop_null_1(); } n = l->f_902;
        if (n < (uint)pA->Length) { l->f_902 = n + 1; pA->items[(int)n] = x; } else { func_0x0100(l,x,*(undefined8 *)((long)pv + 0x20)); }";

    #[test]
    fn add() {
        assert_eq!(say(ADDS), "type30.Add(num);");
        // the count comes last
        assert_eq!(say(&ADDS.replace("l->f_902 = n + 1; pA->items[(int)n] = x;", "pA->items[(int)n] = x; l->f_902 = n + 1;")), "type30.Add(num);");
        // the other way round, and it leaves right after
        assert_eq!(say("pA = l->f_901; n = l->f_902; l->f_903 = l->f_903 + 1; if (n < (uint)pA->Length) { l->f_902 = n + 1; pA->items[(int)n] = 7; return; } func_0x0100(l,7);"), "type30.Add(7);");
        // two that got melted together: the second one starts inside of both ways
        let two = "pv = gen_7; pA = l->f_901; l->f_903 = l->f_903 + 1; n = l->f_902;
            if (n < (uint)pA->Length) { l->f_902 = n + 1; pA->items[(int)n] = x; l->f_903 = l->f_903 + 1; }
            else { func_0x0100(l,x,pv); pv = gen_7; pA = l->f_901; l->f_903 = l->f_903 + 1; }
            n = l->f_902; if (n < (uint)pA->Length) { l->f_902 = n + 1; pA->items[(int)n] = 9; } else { func_0x0100(l,9,pv); }";
        assert_eq!(say(two), "type30.Add(num); type30.Add(9);");
        // a struct goes in piece by piece
        let s = "pS = l->f_901; l->f_903 = l->f_903 + 1; n = l->f_902; if (n < (uint)pS->Length) { l->f_902 = n + 1; pS->items[(int)n].f_50 = f; pS->items[(int)n].f_51 = g; } else { func_0x0100(f,g,l,gen_7); }";
        assert_eq!(say(s), "type30.Add(new spelled_s40 { field50 = value, field51 = value2 });");
        // one of the pieces isn't in there, so it's not the whole thing
        assert!(say(&s.replace("pS->items[(int)n].f_51 = g; ", "")).contains("field903"));
    }

    #[test]
    fn only_the_real_thing() {
        for (from, to) in [
            ("func_0x0100(l,x", "func_0x0100(l,k"), ("func_0x0100(l,x", "func_0x0100(this,x"), ("l->f_902 = n + 1", "l->f_902 = n + 2"), ("l->f_903 = l->f_903 + 1", "l->f_903 = l->f_903 + 2"),
            ("n = l->f_902", "n = l->f_160"), ("n = l->f_902;", "n = l->f_902; func_0x0200(l);"), ("pA->items[(int)n]", "pA->items[(int)k]"), ("n = l->f_902;", "l = this->f_153; n = l->f_902;"),
        ] {
            assert!(ADDS.contains(from));
            let s = say(&format!("k = this->f_160; {}", ADDS.replacen(from, to, 1)));
            assert!(!s.contains(".Add("), "{to}: {s}");
        }
    }

    #[test]
    fn clear_and_count() {
        assert_eq!(say("l->f_902 = 0; l->f_903 = l->f_903 + 1;"), "type30.Clear();");
        assert_eq!(say("l->f_903 = l->f_903 + 1; k = x; l->f_902 = 0; this->f_161 = k + k;"), "type30.Clear(); field161 = num + num;");
        // this could be null, and then the list would only be half empty
        assert!(!say("l->f_903 = l->f_903 + 1; k = this->f_160; l->f_902 = 0; this->f_161 = k;").contains("Clear"));
        // it asks in the middle of it
        assert!(!say("l->f_902 = 0; k = l->f_902; l->f_903 = l->f_903 + 1; this->f_160 = k;").contains("Clear"));
        assert_eq!(say("this->f_160 = l->f_902;"), "field160 = type30.Count;");
        // somebody still writes in there, so nothing gets a nicer name
        assert_eq!(say("l->f_902 = 0; this->f_160 = l->f_902;"), "type30.field902 = 0; field160 = type30.field902;");
    }
}
