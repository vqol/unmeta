//! two things that are a pointer in the lib and a word in c#: `typeof(Coin)`, and the numbers in `new int[] { 1, 2, 3 }`.
//! il2cpp hands both around as a struct with nothing but that pointer in it
use super::*;

/// is this il2cpp's version of `Type.GetTypeFromHandle`, or of the one that fills a new list?
fn is_one(n: &dyn Names, f: &X, args: &[X], class: &str, method: &str) -> bool {
    who(n, f, args).is_some_and(|m| m.fixed && m.name == method && n.class(m.owner).as_deref() == Some(class))
}

/// every class has its own type inside, `&int's.type`
fn own_type(x: &X) -> Option<u32> {
    let X::Un("&", x) = x else { return None };
    let X::Dot(k, f) = &**x else { return None };
    id(name(bare_all(k))?, "cls_").filter(|_| f == "field_0x20")
}

impl Work<'_> {
    /// `h = Coin's; t = Type.GetTypeFromHandle(h)` -> `t = typeof(Coin)`
    pub(super) fn typeofs(&self, b: &mut Vec<S>) {
        let handle = |x: &X| name(bare_all(x)).filter(|n| id(n, "hnd_").is_some()).map(String::from);
        // h.value = Coin's.value, there's nothing else in there
        change(b, &mut |x| {
            let X::Bin("=", a, to) = x else { return };
            let (X::Dot(v, _), of) = (&**a, bare_all(to)) else { return };
            let h = handle(if let X::Dot(h, _) = of { h } else { of });
            let is = |k: &String| id(k, "T_").and_then(|k| self.n.class(k)).as_deref() == Some("RuntimeTypeHandle");
            if let (Some(h), Some(v), true) = (h, name(v), name(v).and_then(|v| self.kinds.get(v)).is_some_and(is)) {
                *x = X::Bin("=", Box::new(X::Name(v.into())), Box::new(X::Name(h)));
            }
        });
        let asks = |f: &X, args: &[X]| is_one(self.n, f, args, "Type", "GetTypeFromHandle");
        let mut put: Vec<X> = vec![];
        lists(b, &mut |b| {
            for i in 0..b.len() {
                let S::Do(X::Bin("=", v, h)) = &b[i] else { continue };
                let (Some(h), true) = (handle(h), name(v).is_some_and(|v| self.kinds.contains_key(v) && !self.given.contains(v))) else { continue };
                let v = (**v).clone();
                // til somebody puts something else in there. true = that happened
                fn fill(b: &mut [S], v: &X, h: &X, asks: &dyn Fn(&X, &[X]) -> bool, any: &mut bool) -> bool {
                    for s in b {
                        if let S::Do(X::Bin("=", a, _)) = s {
                            if **a == *v {
                                return true;
                            }
                        }
                        if let S::If(c, yes, no) = s {
                            let mut one = [S::Do(c.clone())];
                            if fill(&mut one, v, h, asks, any) {
                                return true;
                            }
                            if let [S::Do(new)] = one {
                                *c = new;
                            }
                            let (yes, no) = (fill(yes, v, h, asks, any), fill(no, v, h, asks, any));
                            if yes || no {
                                return true;
                            }
                            continue;
                        }
                        // somebody can come from somewhere else
                        if matches!(s, S::Label(_) | S::Case(_)) {
                            return true;
                        }
                        let one = std::slice::from_mut(s);
                        let mut asked = 0;
                        each(one, &mut |x| asked += matches!(x, X::Call(f, args) if args.first() == Some(v) && asks(f, args)) as usize);
                        if asked != uses(one, v) {
                            return true;
                        }
                        if asked > 0 {
                            change(one, &mut |x| if *x == *v { *x = h.clone() });
                            *any = true;
                        }
                    }
                    false
                }
                let mut any = false;
                fill(&mut b[i + 1..], &v, &X::Name(h), &asks, &mut any);
                if any {
                    put.push(v);
                }
            }
        });
        for v in put {
            let mut set = 0;
            each(b, &mut |x| set += matches!(x, X::Bin("=", a, h) if **a == v && handle(h).is_some()) as usize);
            if set == uses(b, &v) {
                lists(b, &mut |b| b.retain(|s| !matches!(s, S::Do(X::Bin("=", a, _)) if **a == v)));
            }
        }
        change(b, &mut |x| {
            let X::Call(f, args) = x else { return };
            let Some(of) = args.first().map(bare_all) else { return };
            if (handle(of).is_some() || own_type(of).is_some()) && asks(f, args) {
                *x = X::Call(Box::new(X::Name("typeof".into())), vec![of.clone(), (**f).clone()]);
            }
        });
    }

    /// `typeof(Coin)`
    pub(super) fn type_of(&mut self, of: &X) -> Option<String> {
        let t = match own_type(of) {
            Some(k) => {
                let kind = format!("T_{k}");
                self.basic_name(&kind).unwrap_or_else(|| self.spell(&kind))
            }
            None => self.n.type_of(id(name(of)?, "hnd_")?)?,
        };
        Some(format!("typeof({t})"))
    }

    /// a new list that gets its numbers right after
    pub(super) fn full_lists(&self, b: &mut Vec<S>) {
        lists(b, &mut |b| {
            let mut i = 0;
            while i + 1 < b.len() {
                i += 1;
                let (S::Do(X::Bin("=", v, new)), S::Do(X::Call(f, args))) = (&b[i - 1], &b[i]) else { continue };
                let (X::Call(kind, many), [to, from, ..]) = (&**new, &args[..]) else { continue };
                let (Some(of), [X::Num(many)]) = (name(kind).and_then(|k| k.strip_prefix("new_arr_a")), &many[..]) else { continue };
                let Some(from) = name(bare_all(from)).filter(|n| id(n, "fld_").is_some()) else { continue };
                let here = name(v).is_some() && bare_all(to) == &**v && is_one(self.n, f, args, "RuntimeHelpers", "InitializeArray");
                if !here || self.filling(from, of, many).is_none() {
                    continue;
                }
                let full = X::Call(Box::new(X::Name(format!("full_arr_a{of}"))), vec![X::Num(many.clone()), X::Name(from.into()), (**f).clone()]);
                b[i - 1] = S::Do(X::Bin("=", v.clone(), Box::new(full)));
                b.remove(i);
            }
        });
    }

    /// what's in there, the way c# writes it
    fn filling(&self, from: &str, of: &str, many: &str) -> Option<Vec<String>> {
        let size = match of { "b" | "1" | "2" => 1, "h" | "3" | "4" => 2, "5" | "6" | "f" => 4, "7" | "8" | "d" => 8, _ => return None };
        let bytes = self.n.numbers(id(from, "fld_")?)?;
        if count(many)?.checked_mul(size as u64)? != bytes.len() as u64 {
            return None;
        }
        bytes.chunks(size).map(|p| {
            let n = p.iter().rev().fold(0u64, |n, b| n << 8 | *b as u64);
            Some(match of {
                "b" => ["false", "true"].get(n as usize)?.to_string(),
                "h" => match char::from_u32(n as u32) {
                    Some('\n') => "'\\n'".into(),
                    Some('\r') => "'\\r'".into(),
                    Some('\t') => "'\\t'".into(),
                    Some(c @ ('\'' | '\\')) => format!("'\\{c}'"),
                    Some(c @ ' '..='~') => format!("'{c}'"),
                    _ => format!("'\\u{n:04x}'"),
                },
                "1" => (n as i8).to_string(),
                "3" => (n as i16).to_string(),
                "5" => (n as i32).to_string(),
                "7" => (n as i64).to_string(),
                // there's no way to write those down as a number
                "f" => Some(f32::from_bits(n as u32)).filter(|v| v.is_finite()).map(|v| if v.fract() == 0.0 && v.abs() < 1e7 { format!("{v:?}").replace(".0", "") + "f" } else { format!("{v:?}f") })?,
                "d" => Some(f64::from_bits(n)).filter(|v| v.is_finite()).map(|v| format!("{v:?}"))?,
                _ => n.to_string(),
            })
        }).collect()
    }

    /// `new int[] { 1, 2, 3 }`. a lot of them get lines of their own, `lines` moves those to where they go
    pub(super) fn full_list(&self, of: &str, args: &[X]) -> Option<String> {
        let [X::Num(many), X::Name(from), _] = args else { return None };
        let (kind, all) = (self.n.spell(of)?, self.filling(from, of, many)?);
        if all.len() <= 16 {
            return Some(format!("new {kind}[] {{ {} }}", all.join(", ")));
        }
        let rows: Vec<String> = all.chunks(16).map(|r| format!("{MORE}    {}", r.join(", "))).collect();
        Some(format!("new {kind}[] {{\n{}\n{MORE}}}", rows.join(",\n")))
    }
}

/// a line that belongs to the one above it
pub const MORE: char = '\u{1}';
/// puts those as far in as the one they belong to
pub fn line_up(s: &str) -> String {
    let mut pad = "";
    let mut out = String::with_capacity(s.len());
    for l in s.lines() {
        match l.trim_start().strip_prefix(MORE) {
            Some(l) => out.extend([pad, l, "\n"]),
            None => {
                pad = &l[..l.len() - l.trim_start().len()];
                out.extend([l, "\n"]);
            }
        }
    }
    out
}
