//! runs a method before and after the clean up, on made-up objects. both have to do exactly the same: same calls, same writes, same answer.
//! also with small mistakes in the code, that's where a rule that's only right most of the time gives itself away
use super::*;

#[derive(Clone, PartialEq, Debug)]
enum V {
    /// value, bits, unsigned
    I(i64, u8, bool),
    /// an object. 0 = null
    P(usize),
    /// somewhere in a list
    In(usize, i64),
}
#[derive(Clone, Debug)]
enum O {
    Thing(HashMap<String, V>),
    List(Vec<V>),
}
#[derive(PartialEq, Debug, Clone)]
enum Out {
    Back(Option<i64>),
    Throw,
}
enum Go {
    On,
    Break,
    Continue,
    Stop(Out),
    Jump(String),
}
/// what ends a run without an answer
#[derive(Debug, PartialEq)]
enum No {
    Throw,
    /// too long, or something it can't do. says nothing about who's right
    Skip,
}

pub struct Fake;
impl Names for Fake {
    fn parts(&self, i: u32) -> Option<Vec<u32>> {
        match i { 40 => Some(vec![160, 161]), 60 => Some(vec![260, 261, 262]), _ => None }
    }
    fn list(&self) -> Option<[u32; 3]> {
        Some([901, 902, 903])
    }
    fn field(&self, i: u32) -> Option<(String, String, u32, bool)> {
        let of = match i {
            154 | 165 | 175 | 901 => "a5",
            904 => "as40",
            166 | 176 => "ac31",
            153 => "c31",
            157 | 167 | 177 => "c30",
            // 60 = three floats, and 61 has one of those
            260..=262 => "f",
            263 => "s60",
            _ => "5",
        };
        // 34 has a parent with fields
        let owner = match i { 186 | 187 => 42, 188 | 189 => 34, 260..=262 => 60, 263 => 61, _ => 33 };
        Some((format!("field{i}"), of.into(), owner, false))
    }
    fn method(&self, i: u32) -> Option<Method> {
        // Type.GetTypeFromHandle(..), RuntimeHelpers.InitializeArray(.., ..)
        if let 71 | 72 = i {
            let (name, kinds, back) = if i == 71 { ("GetTypeFromHandle", vec!["s71"], "c72") } else { ("InitializeArray", vec!["o", "s74"], "v") };
            return Some(Method { name: name.into(), owner: i + 1, fixed: true, takes: kinds.len(), ways: vec![None; kinds.len()], kinds: kinds.iter().map(|k| k.to_string()).collect(), back: back.into(), open: false, prop: None, event: None, of: None });
        }
        // a delegate that takes (int, float, struct 40)
        if i == 99 {
            let kinds = ["5", "f", "s40"].map(String::from).to_vec();
            return Some(Method { name: "Invoke".into(), owner: 47, fixed: false, takes: 3, kinds, ways: vec![None; 3], back: "5".into(), open: false, prop: None, event: None, of: None });
        }
        // constructors: 91 = object's own, 92 = Type42(int), 93 = Type33's, 94 = List<T>'s
        if (91..=94).contains(&i) {
            let (owner, takes) = [(41, 0), (42, 1), (33, 0), (43, 0)][i as usize - 91];
            return Some(Method { name: ".ctor".into(), owner, fixed: false, takes, kinds: vec!["5".into(); takes], ways: vec![None; takes], back: "v".into(), open: false, prop: None, event: None, of: None });
        }
        // what 34 is built on: 101 = Type42(), 102 = Type42(int), 103 = Type43(), 104 = Type43(int, int), 106 = its own, 108 = Type49()
        if (101..=104).contains(&i) || i == 106 || i == 108 {
            let (owner, takes) = [(42, 0), (42, 1), (43, 0), (43, 2), (0, 0), (34, 1), (0, 0), (49, 0)][i as usize - 101];
            return Some(Method { name: ".ctor".into(), owner, fixed: false, takes, kinds: vec!["5".into(); takes], ways: vec![None; takes], back: "v".into(), open: false, prop: None, event: None, of: None });
        }
        // a struct's: Type40(int) and Type40(float)
        if i == 107 || i == 109 {
            return Some(Method { name: ".ctor".into(), owner: 40, fixed: false, takes: 1, kinds: vec![if i == 107 { "5" } else { "f" }.into()], ways: vec![None], back: "v".into(), open: false, prop: None, event: None, of: None });
        }
        // something you can ask an int
        if i == 98 {
            return Some(Method { name: "Method98".into(), owner: 48, fixed: false, takes: 0, kinds: vec![], ways: vec![], back: "5".into(), open: false, prop: None, event: None, of: None });
        }
        // static, takes nothing
        if i == 105 {
            return Some(Method { name: "Method105".into(), owner: 40, fixed: true, takes: 0, kinds: vec![], ways: vec![], back: "5".into(), open: false, prop: None, event: None, of: None });
        }
        // Method81(ref int), Method82(out struct 40), Method83(struct 40), Method84() of struct 40, Method85(ref some enum)
        if (81..=85).contains(&i) {
            let (kinds, ways) = [("p5", Some("ref")), ("ps40", Some("out")), ("s40", None), ("", None), ("p5", Some("?"))][i as usize - 81];
            let takes = (i != 84) as usize;
            return Some(Method { name: format!("Method{i}"), owner: 40, fixed: i != 84, takes, kinds: vec![kinds.into(); takes], ways: vec![ways; takes], back: "5".into(), open: false, prop: None, event: None, of: None });
        }
        // one an interface has
        if i == 86 {
            return Some(Method { name: "Method86".into(), owner: 35, fixed: false, takes: 1, kinds: vec!["5".into()], ways: vec![None], back: "5".into(), open: false, prop: None, event: None, of: None });
        }
        if i == 87 {
            return Some(Method { name: "Method87".into(), owner: 35, fixed: false, takes: 2, kinds: vec!["5".into(), "f".into()], ways: vec![None; 2], back: "5".into(), open: false, prop: None, event: None, of: None });
        }
        Some(Method { name: format!("Method{i}"), owner: 30, fixed: false, takes: 1, kinds: vec![], ways: vec![], back: "5".into(), open: false, prop: None, event: None, of: None })
    }
    fn generic(&self, i: u32) -> Option<(Method, u64)> {
        // 195 to 197 = walking through a list, 295 to 297 through a dictionary, 395 through one with two ints
        if let Some(name) = [(195, "GetEnumerator"), (196, "MoveNext"), (197, "Dispose")].iter().find(|x| x.0 == i || x.0 + 100 == i || x.0 + 200 == i).map(|x| x.1) {
            return Some((Method { name: name.into(), owner: 43, fixed: false, takes: 0, kinds: vec![], ways: vec![], back: "?".into(), open: false, prop: None, event: None, of: None }, i as u64));
        }
        (i == 94).then(|| Some((self.method(94)?, 94)))?
    }
    fn walk(&self, i: u32) -> Option<Walk> {
        let step = match i % 100 { 95 => Step::Start, 96 => Step::Next, 97 => Step::End, _ => return None };
        Some(match i / 100 {
            1 => Walk { step, size: 24, at: 16, each: 8, kind: Some("c33".into()), parts: vec![] },
            2 => Walk { step, size: 40, at: 16, each: 16, kind: None, parts: vec![(0, 4, "Key".into(), "5".into()), (8, 8, "Value".into(), "c33".into())] },
            3 => Walk { step, size: 24, at: 16, each: 8, kind: None, parts: vec![(0, 4, "Key".into(), "5".into()), (4, 4, "Value".into(), "5".into())] },
            _ => return None,
        })
    }
    fn type_name(&self, i: u32) -> Option<String> {
        (i == 7).then(|| "Coin".into())
    }
    // 1, -1, 1.5, and something that isn't a number
    fn numbers(&self, i: u32) -> Option<Vec<u8>> {
        (i == 5).then(|| [1, u32::MAX, 0x3fc0_0000, 0x7fc0_0000].iter().flat_map(|n: &u32| n.to_le_bytes()).collect())
    }
    fn delegate(&self) -> Option<(u32, [Option<u32>; 2], u32)> {
        Some((171, [Some(172), None], 173))
    }
    fn invoke(&self, kind: &str) -> Option<String> {
        (kind == "T_47").then(|| "inv_99".into())
    }
    /// 48 = int, 49 = a struct, 50 = nobody can build on it
    fn unboxed(&self, i: u32) -> Option<String> {
        match i { 48 => Some("5".into()), 49 => Some("s49".into()), _ => None }
    }
    fn is_sealed(&self, i: u32) -> bool {
        (48..=50).contains(&i)
    }
    /// 34 comes from 46 (without any constructor), that from 42, and 42 from 43. Type42() { field186 = 5; } and Type42(int a) : base(a, 3) { field187 = a; }
    fn parent(&self, i: u32) -> Option<u32> {
        match i { 34 => Some(46), 46 => Some(42), 42 => Some(43), _ => None }
    }
    fn starters(&self, i: u32) -> Option<&[Starter]> {
        static ALL: std::sync::OnceLock<Vec<Starter>> = std::sync::OnceLock::new();
        // Type44(int a) { field160 = a; field161 = 7; } and Type45(int a) { field160 = a; field161 = something(); }
        static MORE: std::sync::OnceLock<[Vec<Starter>; 2]> = std::sync::OnceLock::new();
        let more = || ["n = 7;", "n = m_105(0);"].map(|n| Vec::from_iter(starter(&format!("void m_95(T_33 *this,int p_801,void *method)\n{{\n  int n;\n  m_91(this,0);\n  this->f_160 = p_801;\n  {n}\n  this->f_161 = n;\n  return;\n}}\n"), 33, &Fake)));
        if let 44 | 45 = i {
            return Some(&MORE.get_or_init(more)[i as usize - 44]);
        }
        let c = [
            "void m_101(T_42 *this,void *method)\n{\n  this->f_186 = 5;\n  m_103(this,0);\n  return;\n}\n",
            "void m_108(T_49 *this,void *method)\n{\n  m_91(this,0);\n  return;\n}\n",
            "void m_102(T_42 *this,int p_802,void *method)\n{\n  m_104(this,p_802,3,0);\n  this->f_187 = p_802;\n  return;\n}\n",
        ];
        let all = ALL.get_or_init(|| c.iter().filter_map(|c| starter(c, 42, &Fake)).collect());
        match i { 42 => Some(&all[..]), 49 => all.iter().find(|s| s.me == 108).map(std::slice::from_ref), _ => None }
    }
    fn is_public(&self, f: u32) -> bool {
        f != 52
    }
    fn way(&self, p: u32) -> Option<&'static str> {
        (p == 801).then_some("ref")
    }
    fn is_struct(&self, i: u32) -> bool {
        i == 40 || i == 60
    }

    fn is_propertys(&self, f: u32) -> bool {
        f == 161
    }
    fn param(&self, i: u32) -> Option<(String, String)> {
        if i == 801 {
            return Some(("some".into(), "p5".into()));
        }
        Some((format!("param{i}"), "5".into()))
    }
    fn class(&self, i: u32) -> Option<String> {
        Some(match i {
            71 => "RuntimeTypeHandle".into(),
            72 => "Type".into(),
            73 => "RuntimeHelpers".into(),
            48 => "Int32".into(),
            _ => format!("Type{i}"),
        })
    }
    fn comes_from(&self, a: u32, b: u32) -> bool {
        a == 33 && (b == 42 || b == 43) || (a == 34 || a == 42) && (41..=43).contains(&b)
    }
    fn slot(&self, class: &str, slot: u32) -> Option<String> {
        (class == "T_35" && matches!(slot, 2 | 3)).then(|| format!("v_{}", 84 + slot))
    }
    fn first_slot(&self) -> Option<u64> {
        None
    }
    fn method_of(&self, _: u32, _: u64) -> Option<Method> {
        None
    }
    fn is_delegate(&self, _: &str) -> bool {
        false
    }
    fn is_plain(&self, i: u32) -> bool {
        i == 48
    }
    fn is_error(&self, _: u32) -> bool {
        false
    }
    fn is_object(&self, i: u32) -> bool {
        i == 41
    }
    fn field_at(&self, k: u32, at: u32) -> Option<(u32, u32)> {
        match (k, at) { (49, 16) => Some((180, 4)), (49, 20) => Some((181, 4)), (60, 16 | 20 | 24) => Some((256 + at / 4, 4)), _ => None }
    }
    fn empty_new(&self, i: u32) -> Option<bool> {
        match i { 44 | 45 => Some(false), 49 => Some(true), _ => None }
    }
    fn text(&self, _: u32) -> Option<String> {
        None
    }
    fn spell(&self, l: &str) -> Option<String> {
        Some(format!("spelled_{l}"))
    }
}

struct Run<'a> {
    kinds: &'a HashMap<String, String>,
    vars: HashMap<String, V>,
    all: Vec<O>,
    said: Vec<String>,
    steps: usize,
    seed: u64,
    /// what's in a variable nobody put anything in. None = that ends it
    junk: Option<i64>,
}

fn dice(s: &mut u64, n: u64) -> u64 {
    *s ^= *s << 13;
    *s ^= *s >> 7;
    *s ^= *s << 17;
    *s % n
}

fn fit(v: i64, bits: u8, un: bool) -> V {
    V::I(match (bits, un) { (32, true) => v as u32 as i64, (32, false) => v as i32 as i64, _ => v }, bits, un)
}
fn size(k: &str) -> Option<(u8, bool)> {
    Some(match k {
        "int" | "bool" => (32, false),
        "uint" => (32, true),
        "long" => (64, false),
        "ulong" => (64, true),
        _ => return None,
    })
}

impl Run<'_> {
    fn turn(&self, v: V, k: &str) -> V {
        match (v, size(k)) {
            (V::I(v, ..), Some((b, u))) => fit(v, b, u),
            // where something is in memory, as a number. nobody can rely on it
            (V::P(p), Some((b, u))) => fit(if p == 0 { 0 } else { 0x7000_0000 + p as i64 * 64 }, b, u),
            (V::I(0, ..), None) if k.ends_with('*') => V::P(0),
            (v, _) => v,
        }
    }
    /// il2cpp asks first and then throws, it never just crashes. so when the c does, that's one of our mistakes in there
    fn fault(&self) -> No {
        if self.junk.is_some() { No::Throw } else { No::Skip }
    }
    fn thing(&mut self, x: &X) -> Result<usize, No> {
        match self.x(x)? {
            V::P(0) => Err(self.fault()),
            V::P(p) => Ok(p),
            _ => Err(No::Skip),
        }
    }
    fn get(&mut self, list: usize, i: i64) -> Result<&mut V, No> {
        let no = self.fault();
        match &mut self.all[list] {
            O::List(l) => usize::try_from(i).ok().and_then(|i| l.get_mut(i)).ok_or(no),
            _ => Err(No::Skip),
        }
    }
    fn place(&mut self, to: &X, v: V) -> Result<(), No> {
        match to {
            X::Name(n) => {
                let k = self.kinds.get(n).ok_or(No::Skip)?;
                // a pointer in a number, or the other way around. the machine doesn't care, but then nobody knows what's right either
                if self.junk.is_none() && (matches!(v, V::In(..)) && !k.ends_with('*') || matches!(v, V::I(1.., ..)) && k.ends_with('*')) {
                    return Err(No::Skip);
                }
                let v = self.turn(v, k);
                self.vars.insert(n.clone(), v);
            }
            X::Dot(a, f) => {
                let p = self.thing(a)?;
                let v = self.turn(v, "int");
                self.said.push(format!("{p}.{f} = {v:?}"));
                let O::Thing(t) = &mut self.all[p] else { return Err(No::Skip) };
                t.insert(f.clone(), v);
            }
            X::At(..) | X::Un("*", _) => {
                let (l, i) = self.spot(to)?;
                let v = self.turn(v, "int");
                *self.get(l, i)? = v.clone();
                self.said.push(format!("{l}[{i}] = {v:?}"));
            }
            _ => return Err(No::Skip),
        }
        Ok(())
    }
    fn spot(&mut self, x: &X) -> Result<(usize, i64), No> {
        match x {
            X::At(a, i) => {
                let V::In(l, from) = self.x(a)? else { return Err(No::Skip) };
                let V::I(i, ..) = self.x(i)? else { return Err(No::Skip) };
                Ok((l, from + i))
            }
            X::Un("*", a) => match self.x(a)? {
                V::In(l, i) => Ok((l, i)),
                _ => Err(No::Skip),
            },
            _ => Err(No::Skip),
        }
    }
    fn len(&mut self, a: &X) -> Result<i64, No> {
        let p = self.thing(a)?;
        match &self.all[p] { O::List(l) => Ok(l.len() as i64), _ => Err(No::Skip) }
    }
    fn x(&mut self, x: &X) -> Result<V, No> {
        self.steps += 1;
        if self.steps > 4000 {
            return Err(No::Skip);
        }
        Ok(match x {
            X::Name(n) if n == "true" => V::I(1, 32, false),
            X::Name(n) => match (self.vars.get(n), self.junk) {
                (Some(v), _) => v.clone(),
                (_, Some(j)) => self.turn(V::I(j, 32, false), self.kinds.get(n).map_or("", |k| if k.ends_with('*') { "" } else { k })),
                _ => return Err(No::Skip),
            },
            X::Num(n) => {
                let (t, u) = (n.trim_end_matches(['U', 'u']), n.ends_with(['U', 'u']));
                let v = t.strip_prefix("0x").map_or(t.parse().ok(), |h| i64::from_str_radix(h, 16).ok()).ok_or(No::Skip)?;
                let small = (i32::MIN as i64..=i32::MAX as i64).contains(&v);
                V::I(v, if small || v <= u32::MAX as i64 && v > 0 { 32 } else { 64 }, u || !small)
            }
            X::Cast(k, a) if k == "ulong*" => match &**a {
                X::Un("&", l) => match &**l { X::Dot(l, _) => V::In(self.len(l)? as usize, i64::MIN), _ => return Err(No::Skip) },
                _ => return Err(No::Skip),
            },
            X::Cast(k, a) => {
                let v = self.x(a)?;
                self.turn(v, k)
            }
            X::Un("*", a) => match self.x(a)? {
                V::In(n, i64::MIN) => V::I(n as i64, 64, true),
                V::In(l, i) => self.get(l, i)?.clone(),
                _ => return Err(No::Skip),
            },
            X::Un(o @ ("-" | "!" | "~"), a) => {
                let V::I(v, b, u) = self.x(a)? else { return Err(No::Skip) };
                match *o { "-" => fit(-v, b, u), "~" => fit(!v, b, u), _ => V::I((v == 0) as i64, 32, false) }
            }
            X::Un(..) => return Err(No::Skip),
            X::Post(a, o) => {
                let v = self.x(a)?;
                self.x(&X::Bin("=", a.clone(), Box::new(X::Bin(if *o == "++" { "+" } else { "-" }, a.clone(), Box::new(X::Num("1".into()))))))?;
                v
            }
            X::Bin("=", to, v) => {
                let v = self.x(v)?;
                self.place(to, v.clone())?;
                v
            }
            X::Bin(o @ ("+=" | "-=" | "*=" | "/="), a, b) => {
                let o = OPS.iter().find(|x| x.len() == 1 && o.starts_with(**x)).unwrap();
                self.x(&X::Bin("=", a.clone(), Box::new(X::Bin(o, a.clone(), b.clone()))))?
            }
            X::Bin(o @ ("&&" | "||"), a, b) => {
                let yes = |v: V| !matches!(v, V::I(0, ..) | V::P(0));
                let a = self.x(a).map(yes)?;
                V::I(if a == (*o == "||") { a } else { self.x(b).map(yes)? } as i64, 32, false)
            }
            X::Bin(o, a, b) => match (self.x(a)?, self.x(b)?) {
                (V::I(a, ab, au), V::I(b, bb, bu)) => {
                    let mut bits = ab.max(bb);
                    if au != bu && (a < 0 || b < 0) && matches!(*o, "<" | ">" | "<=" | ">=" | "/") {
                        // ghidra always says which one it means, so this can only be a mistake of ours. c# makes both a long
                        if self.junk.is_none() {
                            return Err(No::Skip);
                        }
                        bits = 64;
                    }
                    let un = au && ab == bits || bu && bb == bits;
                    let (V::I(a, ..), V::I(b, ..)) = (fit(a, bits, un), fit(b, bits, un)) else { unreachable!() };
                    let less = if un { (a as u64) < b as u64 } else { a < b };
                    match *o {
                        "+" => fit(a.wrapping_add(b), bits, un),
                        "-" => fit(a.wrapping_sub(b), bits, un),
                        "*" => fit(a.wrapping_mul(b), bits, un),
                        "/" if b == 0 => return Err(No::Skip),
                        "/" => fit(if un { (a as u64 / b as u64) as i64 } else { a.wrapping_div(b) }, bits, un),
                        "&" => fit(a & b, bits, un),
                        "|" => fit(a | b, bits, un),
                        "^" => fit(a ^ b, bits, un),
                        "<<" => fit(a << (b & 63), bits, un),
                        ">>" => fit(if un { (a as u64 >> (b & 63)) as i64 } else { a >> (b & 63) }, bits, un),
                        "<" => V::I(less as i64, 32, false),
                        ">=" => V::I(!less as i64, 32, false),
                        ">" => V::I((!less && a != b) as i64, 32, false),
                        "<=" => V::I((less || a == b) as i64, 32, false),
                        "==" => V::I((a == b) as i64, 32, false),
                        "!=" => V::I((a != b) as i64, 32, false),
                        _ => return Err(No::Skip),
                    }
                }
                (V::In(l, i), V::I(n, ..)) if *o == "+" => V::In(l, i + n),
                (a, b) if matches!(*o, "==" | "!=") => {
                    let null = |v: V| if matches!(v, V::I(0, ..)) { V::P(0) } else { v };
                    let (a, b) = (null(a), null(b));
                    if matches!(a, V::I(..)) || matches!(b, V::I(..)) {
                        return Err(No::Skip);
                    }
                    V::I(((a == b) == (*o == "==")) as i64, 32, false)
                }
                _ => return Err(No::Skip),
            },
            X::At(..) => {
                let (l, i) = self.spot(x)?;
                self.get(l, i)?.clone()
            }
            X::Dot(a, f) if f == "Length" => fit(self.len(a)?, 32, false),
            X::Dot(a, f) if f == "items" => V::In(self.thing(a)?, 0),
            X::Dot(a, f) => {
                let p = self.thing(a)?;
                match &self.all[p] { O::Thing(t) => t.get(f).cloned().ok_or(No::Skip)?, _ => return Err(No::Skip) }
            }
            X::Call(f, args) if name(f) == Some("Math.Max") => match (self.x(&args[0])?, self.x(&args[1])?) {
                (V::I(a, _, false), V::I(b, _, false)) => fit(a.max(b), 32, false),
                _ => return Err(No::Skip),
            },
            X::Call(f, args) => {
                let f = name(f).unwrap_or("?").to_string();
                if f.starts_with("stop_") {
                    return Err(No::Throw);
                }
                let args = args[..args.len() - 1].iter().map(|a| self.x(a)).collect::<Result<Vec<_>, _>>()?;
                if args.first() == Some(&V::P(0)) {
                    return Err(self.fault());
                }
                // what a number is called differs, what it is doesn't
                let args: Vec<V> = args.into_iter().map(|a| self.turn(a, "int")).collect();
                self.said.push(format!("{f}{args:?}"));
                // it can do anything to the objects it knows
                let n = self.all.len();
                let mut s = self.seed;
                for _ in 0..dice(&mut s, 3) {
                    let (a, k) = (dice(&mut s, n as u64) as usize, dice(&mut s, 9) as i64);
                    let lists: Vec<usize> = (1..n).filter(|i| matches!(self.all[*i], O::List(_))).collect();
                    let swap = lists[dice(&mut s, lists.len() as u64) as usize];
                    match &mut self.all[a] {
                        O::List(l) => if let Some(V::I(v, ..)) = l.first_mut() { *v = k },
                        O::Thing(t) => {
                            t.values_mut().for_each(|v| if let V::I(v, ..) = v { *v = k });
                            if t.contains_key("f_165") {
                                t.insert("f_175".into(), V::P(if k == 0 { 0 } else { swap }));
                            }
                        }
                    }
                }
                self.seed = s;
                V::I(dice(&mut s, 14) as i64 - 3, 32, false)
            }
            _ => return Err(No::Skip),
        })
    }
    fn yes(&mut self, x: &X) -> Result<bool, No> {
        Ok(!matches!(self.x(x)?, V::I(0, ..) | V::P(0)))
    }
    fn body(&mut self, b: &[S]) -> Result<Go, No> {
        let mut i = 0;
        while i < b.len() {
            self.steps += 1;
            if self.steps > 4000 {
                return Err(No::Skip);
            }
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
    fn one(&mut self, s: &S) -> Result<Go, No> {
        match s {
            S::Do(x) => {
                self.x(x)?;
            }
            S::If(c, a, b) => return if self.yes(c)? { self.body(a) } else { self.body(b) },
            S::While(c, b) => while self.yes(c)? {
                match self.body(b)? {
                    Go::Break => break,
                    r @ (Go::Stop(_) | Go::Jump(_)) => return Ok(r),
                    _ => {}
                }
            },
            S::Until(b, c) => loop {
                match self.body(b)? {
                    Go::Break => break,
                    r @ (Go::Stop(_) | Go::Jump(_)) => return Ok(r),
                    _ => {}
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
                    match self.body(b)? {
                        Go::Break => break,
                        r @ (Go::Stop(_) | Go::Jump(_)) => return Ok(r),
                        _ => {}
                    }
                    if let Some(e) = e {
                        self.x(e)?;
                    }
                }
            }
            S::Each(v, l, b) => {
                let l = self.thing(l)?;
                let mut i = 0;
                while i < match &self.all[l] { O::List(l) => l.len(), _ => 0 } {
                    let x = self.get(l, i as i64)?.clone();
                    self.place(v, x)?;
                    i += 1;
                    match self.body(b)? {
                        Go::Break => break,
                        r @ (Go::Stop(_) | Go::Jump(_)) => return Ok(r),
                        _ => {}
                    }
                }
            }
            S::Return(x) => {
                let v = x.as_ref().map(|x| self.x(x)).transpose()?;
                return Ok(Go::Stop(Out::Back(v.map(|v| match self.turn(v, "int") { V::I(v, ..) => v, V::P(p) => p as i64, V::In(..) => -99 }))));
            }
            S::Goto(l) => return Ok(Go::Jump(l.clone())),
            S::Label(_) => {}
            S::Break => return Ok(Go::Break),
            S::Continue => return Ok(Go::Continue),
            S::Switch(..) | S::Case(_) => return Err(No::Skip),
        }
        Ok(Go::On)
    }
}

/// (what it did, how it ended)
fn run(b: &[S], kinds: &HashMap<String, String>, given: &HashSet<String>, mut seed: u64, junk: Option<i64>) -> Result<(Vec<String>, Out), No> {
    let s = &mut seed;
    let int = |v: i64| V::I(v, 32, false);
    let mut all = vec![O::Thing(HashMap::new())];
    for _ in 0..3 {
        all.push(O::Thing([("f_150", dice(s, 9) as i64), ("f_155", dice(s, 9) as i64), ("f_156", dice(s, 9) as i64)].map(|(n, v)| (n.to_string(), int(v))).into()));
    }
    for _ in 0..3 {
        let n = dice(s, 5);
        all.push(O::List((0..n).map(|_| int(dice(s, 9) as i64 - 2)).collect()));
    }
    for _ in 0..2 {
        let n = dice(s, 5);
        all.push(O::List((0..n).map(|_| V::P(dice(s, 8).min(3) as usize)).collect()));
    }
    let mut this = HashMap::new();
    for f in [154, 165, 175] {
        this.insert(format!("f_{f}"), V::P(if dice(s, 9) == 0 { 0 } else { 4 + dice(s, 3) as usize }));
    }
    for f in [166, 176] {
        this.insert(format!("f_{f}"), V::P(if dice(s, 9) == 0 { 0 } else { 7 + dice(s, 2) as usize }));
    }
    for f in [153, 157, 167, 177] {
        this.insert(format!("f_{f}"), V::P(if dice(s, 9) == 0 { 0 } else { 1 + dice(s, 3) as usize }));
    }
    all.push(O::Thing(this));
    let mut vars = HashMap::new();
    let mut names: Vec<&String> = given.iter().collect();
    names.sort();
    for v in names {
        vars.insert(v.clone(), if v == "this" || v == "method" { V::P(all.len() - 1) } else { int(dice(s, 14) as i64 - 3) });
    }
    let mut r = Run { kinds, vars, all, said: vec![], steps: 0, seed, junk };
    let end = match r.body(b) {
        Ok(Go::Stop(o)) => o,
        Ok(_) => Out::Back(None),
        Err(No::Throw) => Out::Throw,
        Err(e) => return Err(e),
    };
    Ok((r.said, end))
}

/// a small mistake, somewhere
fn break_it(b: &mut Vec<S>, s: &mut u64) {
    let kind = dice(s, 4);
    let mut n = 0;
    if kind == 0 {
        // two lines the other way around
        lists(b, &mut |b| n += b.len().saturating_sub(1));
        let mut at = dice(s, n.max(1) as u64) as i64;
        lists(b, &mut |b| for i in 1..b.len() {
            if at == 0 {
                b.swap(i - 1, i);
            }
            at -= 1;
        });
        return;
    }
    let hit = |x: &X| matches!((kind, x), (1, X::Num(_)) | (2, X::Bin("<" | "<=" | ">" | ">=" | "==" | "!=" | "+" | "-", ..)) | (3, X::Name(_)));
    each(b, &mut |x| n += hit(x) as usize);
    let mut at = dice(s, n.max(1) as u64) as i64;
    let (r, r2) = (dice(s, 1000), dice(s, 1000));
    let mut names = BTreeSet::new();
    each(b, &mut |x| if let X::Name(n) = x { if !n.starts_with("m_") && !n.starts_with("stop") { names.insert(n.clone()); } });
    let names: Vec<String> = names.into_iter().collect();
    change(b, &mut |x| {
        if !hit(x) {
            return;
        }
        if at == 0 {
            match x {
                X::Num(n) => *n = ["0", "1", "2", "9", "10", "0xffffffff"][r as usize % 6].into(),
                X::Bin(o, ..) if matches!(*o, "+" | "-") => *o = if *o == "+" { "-" } else { "+" },
                X::Bin(o, ..) => *o = ["<", "<=", ">", ">=", "==", "!="][r as usize % 6],
                X::Name(n) if names.contains(n) => *n = names[r2 as usize % names.len()].clone(),
                _ => {}
            }
        }
        at -= 1;
    });
}

const MORE: &str = include_str!("../../tests/fake/loops.txt");

fn text(b: &[S], kinds: &HashMap<String, String>) -> String {
    let mut w = Work { n: &Fake, kinds: kinds.clone(), odd: BTreeSet::new(), taken: HashSet::new(), class: 33, given: HashSet::new(), me: None, refs: HashSet::new(), wants: RefCell::default() };
    let mut out = String::new();
    w.lines(b, 0, &HashMap::new(), &mut out);
    out
}

#[test]
fn does_the_same_as_before() {
    let from = [include_str!("../../tests/fake/ghidra.txt"), MORE].concat();
    let all: Vec<&str> = from.split('\u{1}').filter(|p| p.contains("do {") || p.contains("while") || p.contains("for (")).collect();
    assert!(all.len() >= 18, "{}", all.len());
    let mut s = 0x1234_5678_9abc_def1;
    let (mut ran, mut changed) = (0, 0);
    for c in &all {
        let (b, kinds, given) = read(c.split_once('\n').unwrap().1).unwrap();
        for mistakes in 0..std::env::var("UNMETA_TRIES").map_or(300, |n| n.parse().unwrap()) {
            let mut b = b.clone();
            for _ in 0..mistakes % 4 {
                break_it(&mut b, &mut s);
            }
            let mut w = Work { n: &Fake, kinds: kinds.clone(), odd: BTreeSet::new(), taken: HashSet::new(), class: 33, given: given.clone(), me: None, refs: HashSet::new(), wants: RefCell::default() };
            let mut new = b.clone();
            w.clean(&mut new);
            changed += (new != b) as usize;
            for _ in 0..12 {
                let seed = dice(&mut s, u64::MAX) | 1;
                let Ok(want) = run(&b, &kinds, &given, seed, None) else { continue };
                let got = run(&new, &w.kinds, &given, seed, Some(77));
                if got == Err(No::Skip) {
                    continue;
                }
                ran += 1;
                assert!(got.as_ref() == Ok(&want), "before\n{}\nafter\n{}\nwant {want:?}\ngot {got:?}", text(&b, &kinds), text(&new, &w.kinds));
            }
        }
    }
    println!("{ran} runs, {changed} changed");
    assert!(ran > 10_000 && changed > 1000);
}

/// `a = &this.x; *a = v; .. *a ..` with one `a` for several fields
#[test]
fn a_pointer_to_a_field_goes_away() {
    let c = "\nvoid m_1(T_33 *this,void *method)\n\n{\n  T_31 **a;\n  T_31 *b;\n  \n  a = &this->f_153;\n  *a = (T_31 *)0x0;\n  barrier_1(a,0);\n  b = *a;\n  a = &this->f_157;\n  *a = b;\n  barrier_1(a,b);\n  if (*a != (T_31 *)0x0) {\n    this->f_167 = *a;\n  }\n  return;\n}\n";
    let (mut b, kinds, given) = read(c).unwrap();
    let mut w = Work { n: &Fake, kinds, odd: BTreeSet::new(), taken: HashSet::new(), class: 33, given, me: None, refs: HashSet::new(), wants: RefCell::default() };
    w.clean(&mut b);
    let out = text(&b, &w.kinds);
    assert!(!out.contains('*') && !out.contains('&'), "{out}");
    // the thing it's in is another one by then, so it has to stay
    let c = "\nvoid m_1(T_33 *this,void *method)\n\n{\n  T_31 **a;\n  T_33 *b;\n  \n  b = this;\n  a = &b->f_153;\n  b = (T_33 *)m_7(this);\n  *a = (T_31 *)0x0;\n  a = &b->f_157;\n  *a = (T_31 *)0x0;\n  return;\n}\n";
    let (mut b, kinds, given) = read(c).unwrap();
    let mut w = Work { n: &Fake, kinds, odd: BTreeSet::new(), taken: HashSet::new(), class: 33, given, me: None, refs: HashSet::new(), wants: RefCell::default() };
    w.clean(&mut b);
    let out = text(&b, &w.kinds);
    assert!(out.contains("a = &b.field153;\nb = Type30.Method7(this);\n*a = null;"), "{out}");
}

#[test]
fn refs() {
    let say = |body: &str| {
        let d = translate(&format!("int m_1(T_33 *this,int *p_801,void *method)\n{{\n  int n;\n  float f;\n  T_40 s;\n  T_41 o;\n  int *q;\n{body}\n}}\n"), 33, &Fake).unwrap();
        (d.body.split_whitespace().collect::<Vec<_>>().join(" "), d.odd.is_empty())
    };
    for (c, want) in [
        ("n = 5; m_81(&n,0); return n;", "Type40.Method81(ref num);"),
        ("m_81(&this->f_160,0); return 1;", "Type40.Method81(ref field160);"),
        ("m_82(&s,0); return m_84(&s,0);", "Type40.Method82(out type40); return type40.Method84();"),
        ("m_82(&s,0); m_83(&s,0); return 1;", "Type40.Method83(type40);"),
        ("q = p_801; *q = 3; return 1;", "some = 3; return 1;"),
        // its own ref: what's in it, and handing it on
        ("*p_801 = 3; m_81(p_801,0); return *p_801;", "some = 3; Type40.Method81(ref some); return some;"),
    ] {
        let (s, clean) = say(c);
        assert!(clean && s.contains(want), "{clean} {s}");
    }
    for c in [
        // not exactly what it wants
        "f = 1.0; m_81(&f,0); return 1;", "m_82(&o,0); return 1;", "m_83(&o,0); return 1;", "return m_84(&o,0);",
        // a number, not a ref to one
        "n = 5; m_81(n,0); return n;",
        // it says int, but it's an enum
        "n = 5; m_85(&n,0); return n;",
        // that's a property
        "m_81(&this->f_161,0); return 1;",
        // where it is, not what's in there
        "this->f_160 = p_801; return 1;", "p_801 = p_801 + 1; return *p_801;",
    ] {
        let (s, clean) = say(c);
        assert!(!clean, "{s}");
    }
}

#[test]
fn new_things() {
    let say = |body: &str| {
        let d = translate(&format!("void m_93(T_33 *this,int p_4,void *method)\n{{\n  int n;\n  T_44 *t;\n  int k;\n{body}\n}}\n"), 33, &Fake).unwrap();
        let starts: String = d.starts.iter().map(|(f, x)| format!("{f} = {x}; ")).collect();
        (format!("{starts}| {} | {}", d.base.unwrap_or_default(), d.body.split_whitespace().collect::<Vec<_>>().join(" ")), d.odd.is_empty())
    };
    for (c, want) in [
        // what comes before the parent
        ("this->f_160 = 5; m_92(this,p_4,0); this->f_161 = 1; return;", "160 = 5; | base(param4) | field161 = 1;"),
        ("n = m_7(p_4,3,0); m_92(this,n,0); return;", "| base(param4.Method7(3)) |"),
        ("n = 5; this->f_160 = n; n = 6; this->f_161 = n; generic_94(this,gen_94); return;", "160 = 5; 161 = 6; |  | "),
        // a small constructor that got copied in here
        ("m_92(this,1,0); t = (T_44 *)make_1(cls_44); m_91(t,0); t->f_160 = p_4; t->f_161 = 7; this->f_162 = t; return;", "new Type44(param4)"),
    ] {
        let (s, clean) = say(c);
        assert!(s.contains(want) && clean, "{clean} {s}");
    }
    for c in [
        // the second one isn't what that constructor puts in there
        "m_92(this,1,0); t = (T_44 *)make_1(cls_44); m_91(t,0); t->f_160 = p_4; t->f_161 = 8; this->f_162 = t; return;",
        // and here one's missing
        "m_92(this,1,0); t = (T_44 *)make_1(cls_44); m_91(t,0); t->f_160 = p_4; this->f_162 = t; return;",
        // somebody still needs the n
        "n = p_4 + 1; m_92(this,n,0); this->f_160 = n; return;",
        // that would run k's code after n's
        "k = m_84(p_4,0); n = m_84(5,0); m_92(this,n + k,0); return;",
    ] {
        let (s, clean) = say(c);
        assert!(!clean, "{s}");
    }
}

/// a constructor of 34, whose parent is 42, whose parent is 43
#[test]
fn copied_parents() {
    let say = |body: &str| {
        let d = translate(&format!("void m_106(T_34 *this,int p_4,void *method)\n{{\n  int n;\n  int k;\n  T_45 *t;\n  bool b;\n{body}\n}}\n"), 34, &Fake).unwrap();
        let starts: String = d.starts.iter().map(|(f, x)| format!("{f} = {x}; ")).collect();
        (format!("{starts}| {} | {}", d.base.unwrap_or_default(), d.body.split_whitespace().collect::<Vec<_>>().join(" ")), d.odd.is_empty())
    };
    for (c, want) in [
        ("m_101(this,0); return;", "|  | "),
        // Type42() got copied in here
        ("this->f_186 = 5; m_103(this,0); return;", "|  | "),
        ("this->f_188 = 1; this->f_186 = 5; this->f_189 = 2; m_103(this,0); this->f_188 = 3; return;", "188 = 1; 189 = 2; |  | field188 = 3;"),
        // and here Type42(int)
        ("m_104(this,p_4,3,0); this->f_187 = p_4; this->f_188 = 1; return;", "| base(param4) | field188 = 1;"),
        ("m_104(this,7,3,0); this->f_187 = 7; return;", "| base(7) |"),
        // in any order, that's the same
        ("m_104(this,p_4,3,0); this->f_188 = 1; this->f_187 = p_4; return;", "| base(param4) | field188 = 1;"),
        ("m_101(this,0); t = (T_45 *)make_1(cls_44); m_91(t,0); t->f_161 = 7; t->f_160 = p_4; this->f_188 = t; return;", "new Type44(param4)"),
        // the same variable twice
        ("n = m_105(0); n = n + p_4; m_102(this,n,0); return;", "| base(Type40.Method105() + param4) |"),
        // base(b ? 1 : 2)
        ("n = 5; if (p_4 == 0) { n = 6; } m_102(this,n,0); return;", "| base(param4 == 0 ? 6 : 5) |"),
        ("if (p_4 == 0) { p_4 = m_105(0); } m_102(this,p_4,0); this->f_188 = 1; return;", "| base(param4 == 0 ? Type40.Method105() : param4) | field188 = 1;"),
        ("if (p_4 == 0) { n = 1; } else { n = 2; } m_102(this,n,0); return;", "| base(param4 == 0 ? 1 : 2) |"),
        ("n = m_105(0); this->f_188 = n + 1000; m_101(this,0); return;", "188 = Type40.Method105() + 1000; |  |"),
        // a constructor that calls something, with somebody else's line in there, and an n that gets used again
        ("m_101(this,0); n = m_105(0); this->f_189 = n; t = (T_45 *)make_1(cls_45); m_91(t,0); t->f_160 = 4; n = m_105(0); k = this->f_188; t->f_161 = n; t->f_163 = k; this->f_188 = t; return;", "= new Type45(4);"),
        ("m_101(this,0); t = (T_45 *)make_1(cls_45); m_91(t,0); t->f_160 = 4; n = m_105(0); t->f_161 = n; this->f_188 = t; return;", "new Type45(4)"),
    ] {
        let (s, clean) = say(c);
        assert!(s.contains(want) && clean, "{clean} {s}\n{want}");
    }
    for c in [
        // Type42() puts a 5 in there
        "this->f_186 = 6; m_103(this,0); return;",
        // nobody in the middle calls it like that
        "m_103(this,0); return;", "m_104(this,p_4,4,0); this->f_187 = p_4; return;", "m_104(this,p_4,3,0); return;", "m_104(this,p_4,3,0); this->f_187 = 1; return;",
        // 43 does it by itself
        "m_91(this,0); return;",
        // it's needed after that too
        "if (p_4 == 0) { p_4 = 1; } m_102(this,p_4,0); this->f_188 = p_4; return;",
        // somebody else's
        "m_101(this,0); t = (T_45 *)make_1(cls_45); m_91(t,0); t->f_160 = 4; n = m_7(p_4,1,0); t->f_161 = n; this->f_188 = t; return;",
        // somebody still wants that n
        "m_101(this,0); t = (T_45 *)make_1(cls_45); m_91(t,0); t->f_160 = 4; n = m_105(0); t->f_161 = n; this->f_188 = t; this->f_189 = n; return;",
        // the number comes from after that call
        "m_101(this,0); t = (T_45 *)make_1(cls_45); m_91(t,0); n = m_105(0); t->f_161 = n; t->f_160 = 4; this->f_188 = t; return;",
    ] {
        let (s, clean) = say(c);
        assert!(!clean, "{c}\n{s}");
    }
}

/// new things whose own constructor got copied in, and structs
#[test]
fn more_new_things() {
    let say = |body: &str| {
        let d = translate(&format!("void m_12(T_33 *this,int p_4,void *method)\n{{\n  int n;\n  T_42 *t;\n  T_40 s;\n  T_41 *o;\n{body}\n}}\n"), 33, &Fake).unwrap();
        (d.body.split_whitespace().collect::<Vec<_>>().join(" "), d.odd.is_empty())
    };
    for (c, want) in [
        // Type42(int a) : base(a, 3) { field187 = a; }
        ("t = (T_42 *)make_1(cls_42); m_104(t,p_4,3,0); t->f_187 = p_4; this->f_162 = t; return;", "field162 = new Type42(param4);"),
        ("t = (T_42 *)make_1(cls_42); t->f_186 = 5; m_103(t,0); this->f_162 = t; return;", "field162 = new Type42();"),
        // a float, and it says so. Type40(float)
        ("m_109(&s,1.5,0); this->f_160 = s.f_160; return;", "= new Type40(1.5f);"),
        // ghidra only knows that it's an object
        ("o = (T_41 *)make_1(cls_49); m_91(o,0); *(int *)&o[1].klass = p_4; this->f_162 = o; return;", "type49.field180 = param4;"),
        ("m_107(&s,p_4,0); this->f_160 = s.f_160; return;", "= new Type40(param4);"),
        ("s.f_160 = 0; s.f_161 = 0; m_107(&s,p_4,0); this->f_160 = s.f_160; return;", "= new Type40(param4);"),
    ] {
        let (s, clean) = say(c);
        assert!(s.contains(want) && clean && !s.contains("= 0"), "{clean} {s}\n{want}");
    }
    for c in [
        "t = (T_42 *)make_1(cls_42); m_104(t,p_4,4,0); t->f_187 = p_4; this->f_162 = t; return;",
        "t = (T_42 *)make_1(cls_42); m_104(t,p_4,3,0); this->f_162 = t; return;",
        "t = (T_42 *)make_1(cls_42); m_103(t,0); this->f_162 = t; return;",
        "m_107(&n,p_4,0); return;",
    ] {
        let (s, clean) = say(c);
        assert!(!clean, "{c}\n{s}");
    }
}

#[test]
fn stored_code() {
    let say = |body: &str| {
        let d = translate(&format!("int m_1(T_33 *this,int p_4,T_47 *d,T_47 *e,T_30 *o,void *method)\n{{\n  long *l;\n  T_40 s;\n  T_41 t;\n{body}\n}}\n"), 33, &Fake).unwrap();
        (d.body.split_whitespace().collect::<Vec<_>>().join(" "), d.odd.is_empty())
    };
    let call = "return (*(code *)d->f_171)(1.5,d->f_172,p_4,&s,d->f_173);";
    let (s, clean) = say(call);
    assert!(clean && s.ends_with("return type47(param4, 1.5f, type40);"), "{clean} {s}");
    for (from, to) in [
        // somebody else's, not enough, in the wrong place, another struct
        ("d->f_173", "e->f_173"), ("d->f_172", "e->f_172"), ("p_4,&s", "&s"), ("1.5,d->f_172,", "d->f_172,1.5,"), ("&s", "&t"), ("d->f_171", "d->f_170"),
    ] {
        assert!(call.contains(from));
        let (s, clean) = say(&call.replacen(from, to, 1));
        assert!(!clean, "{s}");
    }
    // a `long *` that's only ever one kind of thing
    let (s, clean) = say("l = (long *)o; if (l == (long *)0x0) { return 1; } return m_7((T_30 *)l,2,0);");
    assert!(clean && s.contains("type30.Method7(2)") && !s.contains("long"), "{clean} {s}");
    for c in ["l = (long *)o; return *l;", "l = (long *)o; p_4 = m_7((T_30 *)l,2,0); l = (long *)d; return m_7((T_30 *)l,p_4,0);", "l = (long *)o; return m_7((T_30 *)(l + 1),2,0);"] {
        let (s, clean) = say(c);
        assert!(!clean, "{s}");
    }
}

#[test]
fn out_of_the_box() {
    let say = |body: &str| {
        let d = translate(&format!("int m_1(T_33 *this,void *o,T_30 *a,T_30 **q,void *method)\n{{\n  long *l;\n  int *i;\n  uint *u;\n  float *f;\n  int n;\n  undefined4 k;\n  T_49 s;\n{body}\n}}\n"), 33, &Fake).unwrap();
        (d.body.split_whitespace().collect::<Vec<_>>().join(" "), d.odd.is_empty())
    };
    let class = "*(long *)(*(long *)o + 0x40)";
    let check = |k: u32| format!("if ({class} != *(long *)&cls_{k}->field_0x40) {{ stop_5(); }} ");
    let open = |k: u32, rest: &str| say(&format!("{}{rest}", check(k)));
    for (c, want) in [
        ((48, "i = (int *)open_9(o); return *i;"), "(int)thing"),
        // a - in here would be somebody else's number
        ((48, "u = (uint *)open_9(o); if (*u < 5) { return 1; } return 2;"), "(uint)num < 5"),
        // one variable, two boxes
        ((48, "i = (int *)open_9(o); n = *i; if (*(long *)(*(long *)a + 0x40) != *(long *)&cls_48->field_0x40) { stop_5(); } i = (int *)open_9(a); return n + *i;"), "(int)type30"),
        // pieces of a struct
        ((49, "i = (int *)open_9(o); n = *(int *)((long)i + 4); return n + *i;"), "field181"),
        ((49, "i = (int *)open_9(o); return i[1];"), "field181"),
    ] {
        let (s, clean) = open(c.0, c.1);
        assert!(clean && s.contains(want) && !s.contains("throw"), "{clean} {s}");
    }
    for c in [
        // no check at all, the check's for somebody else, and it only gets checked after
        "i = (int *)open_9(o); return *i;".to_string(),
        format!("{}i = (int *)open_9(a); return *i;", check(48)),
        format!("i = (int *)open_9(o); {}return *i;", check(48)),
        // 4 bytes with a dot out of an int, a place where there's no field, and nobody knows what 47 is
        format!("{}f = (float *)open_9(o); if (*f < 1.5) {{ return 1; }} return 2;", check(48)),
        format!("{}i = (int *)open_9(o); return i[2];", check(49)),
        format!("{}i = (int *)open_9(o); return *i;", check(47)),
        // somebody writes in there
        format!("{}i = (int *)open_9(o); *i = 5; return *i;", check(48)),
        // the check for null isn't a wrong class
        format!("{}i = (int *)open_9(o); return *i;", check(48)).replace("stop_5", "stop_null_5"),
    ] {
        let (s, clean) = say(&c);
        assert!(!clean, "{c}: {s}");
    }
    let (s, clean) = say("if (o != (void *)0x0 && *(long *)o == cls_48) { i = (int *)open_9(o); return *i; } return 0;");
    assert!(clean && s.contains("if (thing is int)") && s.contains("(int)thing"), "{clean} {s}");
    for c in [
        // others can be built on 47, so it's not the same question
        "if (o != (void *)0x0 && *(long *)o == cls_47) { return 1; } return 0;",
        // null isn't fine here, and here it's about somebody else
        "if (*(long *)o == cls_48) { return 1; } return 0;",
        "if (a != (T_30 *)0x0 && *(long *)o == cls_48) { return 1; } return 0;",
        // not in there anymore
        "if (o != (void *)0x0 && *(long *)o == cls_48) { n = 1; } i = (int *)open_9(o); return *i;",
    ] {
        let (s, clean) = say(c);
        assert!(!clean, "{s}");
    }
}

#[test]
fn a_pointer_that_came_in() {
    let say = |body: &str| {
        let d = translate(&format!("int m_1(T_33 *this,T_30 *a,T_30 **q,void *method)\n{{\n  undefined u [16];\n{body}\n}}\n"), 33, &Fake).unwrap();
        d.body.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    // it was about something else before
    let s = say("*q = a; q = &this->f_157; *q = (T_30 *)0x0; return 1;");
    assert!(s.starts_with("*type30 = type302;"), "{s}");
    // ghidra writes 16 bytes at once like that
    assert!(say("if ((u & (undefined  [16])0x1) != (undefined  [16])0x0) { return 2; } return 1;").contains("return 2;"));
}

#[test]
fn types_and_full_lists() {
    let say = |vars: &str, body: &str| {
        let d = translate(&format!("int m_1(T_33 *this,int a,void *method)\n{{\n{vars}\n{body}\n}}\n"), 33, &Fake).unwrap();
        (d.body.split_whitespace().collect::<Vec<_>>().join(" "), d.odd.is_empty())
    };
    let ask = |h: &str| say("  T_71 h;\n  T_72 *t;\n  T_72 *w;\n", h);
    // the handle as a whole, by its only field, and the same variable twice
    let (s, clean) = ask("h = hnd_7; if (cls_72->started == 0) { start_1(cls_72); } t = m_71(h,(void *)0x0); h.f_9 = hnd_7.f_9; w = m_71(h,(void *)0x0); if (t == w) { return 1; } return 2;");
    assert!(s.matches("typeof(Coin)").count() == 2 && !s.contains("hnd_") && clean, "{s}");
    // somebody else wants it too
    let (s, clean) = ask("h = hnd_7; t = m_71(h,(void *)0x0); m_80(h,t,(void *)0x0); return 1;");
    assert!(s.contains("hnd_7") && !clean, "{s}");
    let list = |of: &str, n: &str, from: &str| say(&format!("  A_{of} *l;\n"), &format!("l = (A_{of} *)func_0x01(arr_a{of},{n}); m_72((T_9 *)l,{from},(void *)0x0); return l->Length;"));
    let (s, clean) = list("5", "4", "fld_5");
    assert!(s.contains("new spelled_5[] { 1, -1, 1069547520, 2143289344 }") && clean, "{s}");
    let (s, _) = list("1", "0x10", "fld_5");
    assert!(s.contains("new spelled_1[] { 1, 0, 0, 0, -1, -1, -1, -1, 0, 0, -64, 63, 0, 0, -64, 127 }"), "{s}");
    // no number, not enough of them, too many, a true that's 255, and a field that isn't there
    for (of, n, from) in [("f", "4", "fld_5"), ("5", "3", "fld_5"), ("5", "5", "fld_5"), ("b", "0x10", "fld_5"), ("5", "4", "fld_6")] {
        let (s, clean) = list(of, n, from);
        assert!(s.contains("InitializeArray") && !clean, "{of} {n}: {s}");
    }
}

#[test]
fn where_the_statics_are() {
    let say = |body: &str| {
        let d = translate(&format!("int m_1(T_33 *this,int a,void *method)\n{{\n  S_33 *s;\n  S_33 *w;\n{body}\n}}\n"), 33, &Fake).unwrap();
        d.body.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    // both ways in get it from the same place
    let s = say("if (a == 1) { s = cls_33->statics; } else { m_81(&a,(void *)0x0); s = cls_33->statics; } s->f_160 = s->f_161 + a; return s->f_160;");
    assert!(!s.contains("statics;") && !s.contains("S_33"), "{s}");
    // it could be another one, or somebody else has it
    let s = say("s = cls_33->statics; if (a == 1) { s = w; } return s->f_160;");
    assert!(s.contains("S_33*"), "{s}");
    let s = say("s = cls_33->statics; m_80(&s,(void *)0x0); return s->f_160;");
    assert!(s.contains("S_33*"), "{s}");
}

#[test]
fn small_leftovers() {
    let say = |vars: &str, body: &str| {
        let d = translate(&format!("int m_1(T_33 *this,int a,float t,void *method)\n{{\n{vars}\n{body}\n}}\n"), 33, &Fake).unwrap();
        (d.body.split_whitespace().collect::<Vec<_>>().join(" "), d.odd.len())
    };
    // nobody ever looks at these two
    let s = say("  T_33 *p;\n  T_33 *q;", "p = (T_33 *)(ulong)(uint)a; q = p; return a;");
    assert_eq!(s, ("return num;".into(), 0));
    let s = say("  void *p;", "p = (void *)(ulong)(uint)a; m_80(this,1,p); return a;").0;
    assert!(!s.contains("ulong"), "{s}");
    // this one can go wrong, and somebody has this one's address
    let s = say("  T_33 *p;", "p = this->f_160; return a;").0;
    assert!(s.contains("field160"), "{s}");
    let s = say("  int n;", "n = 5; m_80(&n,(void *)0x0); return a;").0;
    assert!(s.contains("= 5;"), "{s}");
    // smaller, but never more than 1
    let s = say("  float f;", "f = (float)NEON_fmin(t,0x3f800000); this->f_160 = (int)(f * 5.0); return a;");
    assert!(s.0.contains("Math.Min(") && s.0.contains("1f)") && s.1 == 0, "{s:?}");
    // (int)t, the way il2cpp has to say it
    let s = say("  int n;", "n = -0x80000000; if (t != INFINITY) { n = (int)t; } return n;");
    assert_eq!(s, ("return (int)value;".into(), 0));
    let s = say("  int n;", "n = -0x80000000; if (t != INFINITY) { n = (int)(t + 1.0); } return n;").0;
    assert!(s.contains("PositiveInfinity"), "{s}");
    let s = say("  int n;", "n = 5; if (t != INFINITY) { n = (int)t; } return n;").0;
    assert!(s.contains("PositiveInfinity"), "{s}");
    let s = say("  float f;", "f = (float)NEON_ucvtf((uint)a); this->f_160 = (int)f; return a;");
    assert!(s.0.contains("(float)(uint)num") && s.1 == 0, "{s:?}");
    // how the chip says "smaller than" with an if there's no room for it
    for (c, want) in [("a - 7 < 0 != SBORROW4(a,7)", "num < 7"), ("a + 0x8000 < 0 != SCARRY4(a,0x8000)", "num < -32768"), ("a == -2 || a + 2 < 0 != SCARRY4(a,2)", "num <= -2"), ("a + -7 < 0 == SBORROW4(a,7)", "num >= 7")] {
        let s = say("", &format!("if ({c}) {{ return 5; }} return a;"));
        assert!(s.0.contains(want) && s.1 == 0, "{s:?} {want}");
    }
    let s = say("", "if (a - 7 < 0 != SBORROW4(a,8)) { return 5; } return a;");
    assert!(s.0.contains("SBORROW") && s.1 > 0, "{s:?}");
    // a set-up that also left something in a register nobody reads
    let s = say("  T_33 *p;", "p = this; if ((bRam0001 & 1) == 0) { p = (T_33 *)ready_1(&str_5); bRam0001 = 1; } return a;");
    assert_eq!(s, ("return num;".into(), 0));
}

/// a yes or no that spent some time as a number
#[test]
fn yes_or_no() {
    let say = |body: &str| {
        let d = translate(&format!("bool m_1(T_33 *this,bool c,int a,void *method)\n{{\n  uint n;\n  bool d;\n{body}\n}}\n"), 33, &Fake).unwrap();
        (d.body.split_whitespace().collect::<Vec<_>>().join(" "), d.odd.len())
    };
    for (c, want) in [
        ("n = c & 1; d = this->f_160 == 4; m_9(this,3,0); if (d != n) { return SUB41(n,0); } return c;", "!= flag"),
        ("n = (c ^ 0xffffffff) & 1; m_9(this,3,0); return SUB41(n,0);", "!flag"),
        ("if ((~(uint)c & 1) == 0) { m_9(this,3,0); } return c;", "if (flag)"),
        ("return SUB41((uint)a >> 0x1f,0);", "return num < 0;"),
        ("if (a == 4) { n = 0; } else { n = (uint)(a == 9); } m_9(this,3,0); return SUB41(n,0);", "= false;"),
    ] {
        let s = say(c);
        assert!(s.0.contains(want) && s.1 == 0 && !s.0.contains("SUB"), "{s:?} {want}");
    }
    // that's a number
    for c in ["n = a & 1; m_9(this,n,0); return SUB41(n,0);", "n = 1; m_9(this,n,0); return SUB41(a + n,0);"] {
        assert!(say(c).0.contains("SUB41"), "{c}");
    }
}

/// a small struct with room next to it isn't a list
#[test]
fn only_one_of_them() {
    let say = |body: &str| translate(&format!("int m_1(T_33 *this,int a,void *method)\n{{\n  T_40 v [2];\n{body}\n}}\n"), 33, &Fake).unwrap().body.split_whitespace().collect::<Vec<_>>().join(" ");
    let s = say("v[0].f_160 = a; m_80(v,(void *)0x0); return v[0].f_160;");
    assert!(!s.contains('[') && s.contains("Type40 ") && s.contains("(ref ") || s.contains("(&"), "{s}");
    // and one that's really an int
    let s = translate("int m_1(T_33 *this,int a,void *method)\n{\n  T_48 v [2];\n  int s;\nv[0].f_160 = 0; if (a != 4) { v[0].f_160 = a; } s = m_98(v,(void *)0x0); return s;\n}\n", 33, &Fake).unwrap();
    let s = s.body.split_whitespace().collect::<Vec<_>>().join(" ");
    assert_eq!(s, "int num = 0; if (num2 != 4) { num = num2; } return num.Method98();");
    let s = say("v[0].f_160 = a; v[1].f_160 = 5; return v[0].f_160;");
    assert!(s.contains("[1]"), "{s}");
}

#[test]
fn jumps_that_were_ifs() {
    let say = |body: &str| {
        let d = translate(&format!("void m_1(T_33 *this,int a,int c,void *method)\n{{\n  int n;\n{body}\n}}\n"), 33, &Fake).unwrap();
        (d.body.split_whitespace().collect::<Vec<_>>().join(" "), d.odd.len())
    };
    let (one, two, three) = ("this->f_160 = 1;", "this->f_160 = 2;", "this->f_160 = 3;");
    let same = |a: &str, b: &str| {
        let (a, b) = (say(a), say(b));
        assert_eq!(b.1, 0, "{b:?}");
        assert_eq!(a, b);
    };
    // it gets there anyway
    same(&format!("if (a == 1) {{ {one} goto end; }} end: {three}"), &format!("if (a == 1) {{ {one} }} {three}"));
    // skips something
    same(&format!("if (a == 1) {{ {one} goto end; }} {two} end: {three}"), &format!("if (a == 1) {{ {one} }} else {{ {two} }} {three}"));
    same(&format!("if (a == 1) goto end; {two} end: {three}"), &format!("if (a != 1) {{ {two} }} {three}"));
    same(&format!("if (a != 0) {{ if (a == 1) goto end; if (a != 2) return; }} {two} end: {three}"),
        &format!("if (a != 0) {{ if (a != 1) {{ if (a != 2) return; {two} }} }} else {{ {two} }} {three}"));
    // into the other half
    same(&format!("if (a == 1) {{ if (c == 2) goto odd; {one} }} else {{ odd: {two} }} {three}"), &format!("if (a == 1) {{ if (c == 2) {{ {two} }} else {{ {one} }} }} else {{ {two} }} {three}"));
    same(&format!("if (a == 1) {{ odd: {two} return; }} if (c == 2) goto odd; {three}"), &format!("if (a == 1) {{ {two} return; }} if (c == 2) {{ {two} return; }} {three}"));
    same(&format!("switch (a) {{ case 1: {one} break; default: goto odd; }} if (c == 1) {{ odd: {two} }}"), &format!("switch (a) {{ case 1: {one} break; default: {two} return; }} if (c == 1) {{ {two} }}"));
    // out of a loop, and to the next round
    same(&format!("n = 0; do {{ if (n == a) goto end; m_80(this,n,(void *)0x0); n = n + c; }} while (n != 50); end: {three}"), &format!("n = 0; do {{ if (n == a) break; m_80(this,n,(void *)0x0); n = n + c; }} while (n != 50); {three}"));
    same(&format!("n = c; do {{ n = n + c; if (n == a) goto next; m_80(this,n,(void *)0x0); next: }} while (n != 50); {three}"), &format!("n = c; do {{ n = n + c; if (n == a) continue; m_80(this,n,(void *)0x0); }} while (n != 50); {three}"));
    // from one case into another
    same(&format!("switch (a) {{ case 1: {one} odd: {two} return; case 2: goto odd; default: return; }}"), &format!("switch (a) {{ case 1: {one} {two} return; case 2: {two} return; default: return; }}"));
    // too long to be there twice, but it's how the method ends
    let much = "m_80(this,a,(void *)0x0); ".repeat(9);
    same(&format!("if (a == 1) {{ {one} goto odd; }} if (c == 2) {{ {two} odd: {much} return; }} {three}"), &format!("if (a == 1) {{ {one} }} else {{ if (c == 2) {{ {two} }} else {{ {three} return; }} }} {much}"));
    // too long for twice, and break means something else over there
    let long = "m_80(this,a,(void *)0x0); ".repeat(9);
    for body in [format!("n = 0; do {{ if (a == 1) {{ odd: {long} return; }} if (c == n) goto odd; n = n + c; m_80(this,n,(void *)0x0); }} while (n != 50); {three}"),
        format!("n = 0; do {{ if (a == 1) {{ odd: {one} break; }} n = n + c; m_80(this,n,(void *)0x0); }} while (n != 50); if (c == 2) goto odd; {three}")] {
        let s = say(&body);
        assert!(s.0.contains("goto") && s.1 == 1, "{s:?}");
    }
}

#[test]
fn a_whole_struct() {
    let say = |body: &str| translate(&format!("T_40 m_1(T_33 *this,T_40 p,void *method)\n{{\n  T_40 v;\n  T_40 w;\n{body}\n}}\n"), 33, &Fake).unwrap().body.split_whitespace().collect::<Vec<_>>().join(" ");
    assert_eq!(say("w = p; v.f_161 = w.f_161; v.f_160 = w.f_160; return v;"), "return type40;");
    // not all of it, the same one twice, two different ones, and the other way round
    for body in ["v.f_160 = p.f_160; return v;", "v.f_160 = p.f_160; v.f_160 = p.f_160; return v;", "v.f_160 = p.f_160; v.f_161 = w.f_161; return v;", "v.f_160 = p.f_161; v.f_161 = p.f_160; return v;"] {
        let s = say(body);
        assert!(s.contains(".field160 = "), "{s}");
    }
}

#[test]
fn wanted_or_not() {
    // n = 1 has to go only when nobody can still see it
    for (goes, c) in [
        (true, "n = 1; n = 2; return n;"), (false, "n = 1; if (p_4 == 3) { n = 2; } return n;"), (true, "n = 1; if (p_4 == 3) { n = 2; } else { n = 3; } return n;"),
        (true, "n = 1; if (p_4 == 3) { return 5; } n = 2; return n;"), (false, "n = 1; if (p_4 == 3) { return n; } n = 2; return n;"),
        (false, "n = 1; while (p_4 < 9) { p_4 = p_4 + 1; n = 2; } return n;"), (false, "k = 0; do { p_4 = p_4 + k; k = n; n = 1; } while (p_4 < 9); return 0;"),
        (true, "do { n = 1; if (p_4 == 3) { break; } n = 2; p_4 = p_4 + n; } while (p_4 < 9); return 0;"), (false, "do { n = 1; if (p_4 == 3) { break; } n = 2; p_4 = p_4 + n; } while (p_4 < 9); return n;"),
        (true, "while (true) { n = 1; if (p_4 == 3) { return 0; } n = 2; p_4 = p_4 + n; }"), (false, "n = 1; goto a; b: return n; a: if (p_4 == 3) { goto b; } n = 2; goto b;"),
        (false, "switch (p_4) { case 1: n = 1; break; case 2: n = 3; } return n;"), (true, "switch (p_4) { case 1: n = 1; default: n = 3; } return n;"),
        (false, "n = 1; m_81(&n,0); n = 2; return n;"),
    ] {
        let (mut b, ..) = read(&format!("int m_1(int p_4,void *method)\n{{\n  int n;\n  int k;\n{c}\n}}\n")).unwrap();
        let had = lines(&b);
        alive::forget(&mut b, "n", &|x| *x == X::Num("1".into()));
        assert_eq!(lines(&b) != had, goes, "{c}");
    }
}

fn lines(b: &[S]) -> usize {
    let mut n = 0;
    lists_ref(b, &mut |_| n += 1);
    n
}

/// `while (a, b)` does a every round, then asks b
#[test]
fn steps_in_a_question() {
    let say = |body: &str| translate(&format!("int m_5(T_33 *this,int x,void *method)\n{{\n  int k;\n{body}\n}}\n"), 33, &Fake).expect("can't read that").body.split_whitespace().collect::<Vec<_>>().join(" ");
    assert_eq!(say("while (k = m_7(this,x,0), k != 0) { m_8(this,k,0); } return x;"), "while (true) { int num = Method7(num2); if (num == 0) { break; } Method8(num); } return num2;");
    assert_eq!(say("if (k = m_7(this,x,0), k != 0) { m_8(this,k,0); } return x;"), "int num = Method7(num2); if (num != 0) { Method8(num); } return num2;");
}

/// a jump to the last few lines is just those lines
#[test]
fn short_way_out() {
    let say = |body: &str| translate(&format!("int m_5(T_33 *this,int x,void *method)\n{{\n  int k;\n  int n;\n{body}\n}}\n"), 33, &Fake).expect("can't read that").body;
    let s = say("if (x != 1) { for (k = 0; k < x; k = k + 1) { n = m_7(this,k,0); if (n == 3) { m_8(this,1,0); goto end; } } m_8(this,2,0); m_9(this,k,0); end: m_10(this,3,0); } return x;");
    assert!(!s.contains("goto") && s.matches("Method10(3)").count() == 2 && s.matches("return num;").count() == 2, "{s}");
}

/// a call through an interface: look it up, and then a few other lines before it gets called
#[test]
fn looked_up() {
    let at = |slot: u32, rest: &str| {
        let find = "h = *(long *)p; n = (ulong)*(ushort *)(h + 0x12e); if (n != 0) { q = (int *)(*(long *)(h + 0xb0) + 8); do { if (*(K_35 **)(q + -2) == cls_35) { r = (code **)(h + (long)*q * 0x10 + 0x158); goto got; } n = n - 1; q = q + 4; } while (n != 0); } r = (code **)func_0x1234(p,cls_35,SLOT); got:".replace("SLOT", &slot.to_string());
        translate(&format!("int m_5(T_33 *this,T_35 *p,int x,void *method)\n{{\n  long h;\n  ulong n;\n  int *q;\n  code **r;\n  code *c;\n  void *o;\n  int k;\n{find} {rest}\n}}\n"), 33, &Fake).expect("can't read that").body.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let say = |rest: &str| at(2, rest);
    for rest in ["k = (**r)(p,x,r[1]); return k;", "c = *r; o = r[1]; k = (*c)(p,x,o); return k;", "o = r[1]; k = (**r)(p,x,o); return k;", "method = r[1]; k = (**r)(p,x,method); return k;", "k = (**r)(p,x); return k;", "o = r[1]; k = (**r)(p,x,o); k = m_9(this,k,o); return k;"] {
        let s = say(rest);
        assert!(s.contains(".Method86(") && !s.contains("*"), "{rest}: {s}");
    }
    // Method87(int, float): the float comes first
    let s = at(3, "k = (**r)(1.5,p,x,r[1]); return k;");
    assert!(s.contains(".Method87(num, 1.5") || s.contains(".Method87(num2, 1.5"), "{s}");
    // something else in between stays, and still happens before
    let s = say("k = x + 1; k = (**r)(p,k,r[1]); return k;");
    assert!(s.contains(".Method86(") && s.contains("+ 1") && !s.contains("*"), "{s}");
    // somebody wants it later, it's called on something else, or a call comes first
    for rest in ["o = r[1]; k = (**r)(p,x,o); m_9(this,o,0); return k;", "p = 0; k = (**r)(p,x,r[1]); return k;", "k = m_7(this,x,0); k = (**r)(p,k,r[1]); return k;", "o = r[2]; k = (**r)(p,x,o); return k;", "k = (**r)(p); return k;", "k = (**r)(p,x,x,x); return k;", "k = (**r)(x,p,r[1]); return k;"] {
        let s = say(rest);
        assert!(s.contains("(*(") || s.contains("**"), "{rest}: {s}");
    }
}
