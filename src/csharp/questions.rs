//! c can do things in the middle of a question: `if (a == 0 || (b = a.next, b == 0))`. c# can't, so those get lines of their own.
//! the easy ones are gone already (`commas`), this is for when the jumps are too

use super::*;

/// is there one in there?
fn has(x: &X) -> bool {
    let mut hit = false;
    each_x(x, &mut |x| hit |= matches!(x, X::Bin("," | ",,", ..)));
    hit
}

/// after these nothing gets to the next line
fn leaves(b: &[S]) -> bool {
    b.last().is_some_and(|s| stops(s) || matches!(s, S::Return(_) | S::Goto(_) | S::Break | S::Continue))
}

/// !(a && b) is !a || !b. only as far down as needed
fn turn(x: X) -> X {
    match x {
        X::Un("!", a) => match *a {
            X::Bin(o @ ("&&" | "||"), a, b) => X::Bin(if o == "&&" { "||" } else { "&&" }, Box::new(turn(not(&a))), Box::new(turn(not(&b)))),
            X::Bin("," | ",,", a, b) => X::Bin(",", a, Box::new(turn(not(&b)))),
            X::Un("!", a) => turn(*a),
            a => not(&a),
        },
        x => x,
    }
}

impl Work<'_> {
    pub(super) fn questions(&mut self, b: &mut Vec<S>) {
        let mut used: HashMap<String, usize> = HashMap::new();
        each(b, &mut |x| if let X::Name(n) = x { *used.entry(n.clone()).or_default() += 1 });
        // `(n = this.id, n == 5)` and nobody else wants n: `this.id == 5`
        change(b, &mut |x| {
            // and `(n = this.id) == 5`
            if let X::Bin(o, a, _) = x {
                if let (true, X::Bin("=", v, e)) = (power(o) > 1, &**a) {
                    if name(v).is_some_and(|n| used.get(n) == Some(&1) && self.kinds.contains_key(n) && !self.given.contains(n)) {
                        let e = (**e).clone();
                        **a = e;
                    }
                }
            }
            let X::Bin("," | ",,", ..) = x else { return };
            let mut lines = vec![];
            let mut last = x.clone();
            while let X::Bin("," | ",,", a, rest) = last {
                lines.insert(0, *rest);
                last = *a;
            }
            lines.insert(0, last);
            let mut i = lines.len() - 1;
            while i > 0 {
                i -= 1;
                let X::Bin("=", v, e) = &lines[i] else { continue };
                let (v, e) = ((**v).clone(), (**e).clone());
                if name(&v).is_some_and(|n| used.get(n) == Some(&2) && self.kinds.contains_key(n) && !self.given.contains(n)) {
                    let mut next = lines[i + 1].clone();
                    if slip(&mut next, &v, &e) == Some(true) {
                        lines[i + 1] = next;
                        lines.remove(i);
                    }
                }
            }
            let mut lines = lines.into_iter();
            let start = lines.next().unwrap_or(X::Num("0".into()));
            *x = lines.fold(start, |a, b| X::Bin(",", Box::new(a), Box::new(b)));
        });
        *b = self.asked(std::mem::take(b));
    }

    fn asked(&mut self, b: Vec<S>) -> Vec<S> {
        let mut out = vec![];
        for s in b {
            match s {
                S::If(c, yes, no) => self.ask(c, yes, no, &mut out),
                S::While(c, inside) if has(&c) => {
                    let mut all = vec![S::If(not(&c), vec![S::Break], vec![])];
                    all.extend(inside);
                    out.push(S::While(X::Name("true".into()), self.asked(all)));
                }
                S::While(c, inside) => out.push(S::While(c, self.asked(inside))),
                S::Until(inside, c) => {
                    // continue goes right to the question
                    let mut again = false;
                    lists_ref(&inside, &mut |s| again |= matches!(s, S::Continue));
                    let mut inside = self.asked(inside);
                    if has(&c) && !again {
                        let v = self.yes_or_no();
                        if let Some(l) = self.put(&v, turn(c.clone())) {
                            inside.extend(l);
                            out.push(S::Until(inside, v));
                            continue;
                        }
                    }
                    out.push(S::Until(inside, c));
                }
                S::For(a, c, n, inside) => out.push(S::For(a, c, n, self.asked(inside))),
                S::Each(a, l, inside) => out.push(S::Each(a, l, self.asked(inside))),
                S::Switch(x, inside) => out.push(S::Switch(x, self.asked(inside))),
                S::Return(Some(x)) if has(&x) && matches!(x, X::Bin("&&" | "||", ..) | X::Un("!", _)) => {
                    let v = self.yes_or_no();
                    match self.put(&v, turn(x.clone())) {
                        Some(l) => {
                            out.extend(l);
                            out.push(S::Return(Some(v)));
                        }
                        None => out.push(S::Return(Some(x))),
                    }
                }
                S::Do(X::Bin("=", to, x)) if has(&x) && matches!(*x, X::Bin("&&" | "||", ..) | X::Un("!", _)) => {
                    let v = self.yes_or_no();
                    match self.put(&v, turn((*x).clone())) {
                        Some(l) => {
                            out.extend(l);
                            out.push(S::Do(X::Bin("=", to, Box::new(v))));
                        }
                        None => out.push(S::Do(X::Bin("=", to, x))),
                    }
                }
                s => out.push(s),
            }
        }
        out
    }

    fn ask(&mut self, c: X, yes: Vec<S>, no: Vec<S>, out: &mut Vec<S>) {
        if !has(&c) {
            let (yes, no) = (self.asked(yes), self.asked(no));
            out.push(S::If(c, yes, no));
            return;
        }
        let c = turn(c);
        // else behind something that leaves isn't one
        if !no.is_empty() && leaves(&yes) {
            self.ask(c, yes, vec![], out);
            out.extend(self.asked(no));
            return;
        }
        if !no.is_empty() && leaves(&no) {
            self.ask(turn(not(&c)), no, vec![], out);
            out.extend(self.asked(yes));
            return;
        }
        match c {
            X::Bin(",", a, rest) => {
                self.step(*a, out);
                self.ask(*rest, yes, no, out);
            }
            X::Bin("&&", a, late) if no.is_empty() => {
                let mut inside = vec![];
                self.ask(*late, yes, vec![], &mut inside);
                self.ask(*a, inside, vec![], out);
            }
            // twice the same thing, so it has to be short
            X::Bin("||", a, late) if no.is_empty() && leaves(&yes) && yes.len() <= 2 && yes.iter().all(|s| matches!(s, S::Do(_) | S::Return(_) | S::Goto(_) | S::Break | S::Continue)) => {
                self.ask(*a, yes.clone(), vec![], out);
                self.ask(*late, yes, vec![], out);
            }
            c => {
                let v = self.yes_or_no();
                let (yes, no) = (self.asked(yes), self.asked(no));
                match self.put(&v, c.clone()) {
                    Some(l) => {
                        out.extend(l);
                        out.push(S::If(v, yes, no));
                    }
                    None => out.push(S::If(c, yes, no)),
                }
            }
        }
    }

    /// (a, b, c) as lines
    fn step(&self, x: X, out: &mut Vec<S>) {
        match x {
            X::Bin(",", a, b) => {
                self.step(*a, out);
                self.step(*b, out);
            }
            x => out.push(S::Do(x)),
        }
    }

    /// `v = a && (b = 5, b == c)` in lines. None = it's in a place where this can't get to
    fn put(&self, v: &X, x: X) -> Option<Vec<S>> {
        let mut out = vec![];
        if !has(&x) {
            let sure = matches!(x, X::Bin("==" | "!=" | "<" | ">" | "<=" | ">=" | "&&" | "||", ..) | X::Un("!", _)) || self.kind(&x).is_some_and(|k| k == "bool");
            let x = if sure { x } else { X::Bin("!=", Box::new(x), Box::new(X::Num("0".into()))) };
            return Some(vec![S::Do(X::Bin("=", Box::new(v.clone()), Box::new(x)))]);
        }
        match turn(x) {
            X::Bin(",", a, rest) => {
                self.step(*a, &mut out);
                out.extend(self.put(v, *rest)?);
            }
            X::Bin(o @ ("&&" | "||"), a, late) => {
                out.extend(self.put(v, *a)?);
                out.push(S::If(if o == "&&" { v.clone() } else { not(v) }, self.put(v, *late)?, vec![]));
            }
            _ => return None,
        }
        Some(out)
    }

    /// a new yes or no
    fn yes_or_no(&mut self) -> X {
        let n = (1..).map(|i| format!("either{i}")).find(|n| !self.kinds.contains_key(n)).unwrap_or_default();
        self.kinds.insert(n.clone(), "bool".into());
        X::Name(n)
    }
}

#[test]
fn steps_get_their_own_lines() {
    let say = |body: &str| {
        let d = translate(&format!("int m_5(T_33 *this,int x,T_33 *t,void *method)\n{{\n  int k;\n  int n;\n{body}\n}}\n"), 33, &same::Fake).expect("can't read that");
        (d.body.split_whitespace().collect::<Vec<_>>().join(" "), d.odd.is_empty())
    };
    for (c, want) in [
        ("if (x == 1 && (k = this->f_160, k == 3)) { m_8(this,1,0); } else { m_8(this,2,0); } return x;", "if (num == 1 && field160 == 3) { Method8(1); } else { Method8(2); } return num;"),
        ("if (x == 1 || (k = m_7(this,x,0), x == 2)) { m_8(this,1,0); return 5; } m_8(this,k,0); return x;", "if (num == 1) { Method8(1); return 5; } int num2 = Method7(num); if (num == 2) { Method8(1); return 5; } Method8(num2); return num;"),
        ("k = 0; if (x == 1 || (k = m_7(this,x,0), x == 2)) { m_8(this,1,0); } else { m_8(this,k,0); } return x;", "bool flag = num2 == 1; if (!flag) { num = Method7(num2); flag = num2 == 2; } if (flag) { Method8(1); } else { Method8(num); } return num2;"),
        ("k = 0; while (x < 9 && (k = m_7(this,x,0), k != x)) { x = x + k; } return k;", "while (num2 < 9 && (num = Method7(num2)) != num2) { num2 += num; } return num;"),
        ("k = 0; while (x < 9 && (k = m_7(this,x,0), x != 4)) { x = x + k; } return k;", "while (num2 < 9) { num = Method7(num2); if (num2 == 4) { break; } num2 += num; } return num;"),
        ("k = 0; do { x = x + 1; } while (x < 9 && (k = m_7(this,x,0), n = m_7(this,k,0), n != k)); return k;", "flag = num2 < 9; if (flag) { num = Method7(num2); flag = Method7(num) != num; } } while (flag);"),
        ("k = 0; if (!(x == 1 || (k = m_7(this,x,0), x == 2))) { m_8(this,k,0); } return x;", "if (num != 1) { int num2 = Method7(num); if (num != 2) { Method8(num2); } } return num;"),
    ] {
        let (s, clean) = say(c);
        assert!(s.contains(want) && clean, "{clean} {s}\n{want}");
    }
}
