//! ghidra's c to c# like somebody would write it. reads the c into a tree, throws out what il2cpp added, puts the real names in.
//! what it can't turn into c# stays how the machine has it, and gets counted so the file can say so. it never fills in a guess
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt::Write;

mod alive;
mod questions;
mod pieces;
mod walks;
mod calls;
mod handles;
mod lists;
mod jumps;
mod loops;
pub use handles::line_up;
#[cfg(test)]
mod all;
#[cfg(test)]
mod same;

/// where the names come from
pub trait Names {
    /// (name, its type as a letter, class it's in, static)
    fn field(&self, i: u32) -> Option<(String, String, u32, bool)>;
    fn method(&self, i: u32) -> Option<Method>;
    /// one with its <T>s filled in, and where its code is
    fn generic(&self, i: u32) -> Option<(Method, u64)>;
    /// what's in slot 3 of a class: v_12. the class is T_5, Y_5 = type 5 or G_5 = the type at 5
    fn slot(&self, class: &str, slot: u32) -> Option<String>;
    /// (its slot, its class, is that an interface). the metadata says so
    #[cfg(test)]
    fn slot_of(&self, _: u32) -> Option<(u32, u32, bool)> {
        None
    }
    /// T_5 or Y_5: which class
    #[cfg(test)]
    fn class_in(&self, _: &str) -> Option<u32> {
        None
    }
    /// where in il2cpp's class the slots start
    fn first_slot(&self) -> Option<u64>;
    /// method 5 of the type at 12, with its <T>s filled in
    fn method_of(&self, i: u32, at: u64) -> Option<Method>;
    /// cls_5 or typ_5
    fn is_delegate(&self, class: &str) -> bool;
    /// is this type that class with its <T>s filled in?
    fn made_from(&self, _type: u32, _class: u32) -> bool {
        false
    }
    /// where a delegate keeps its code, what that wants first (two ways, it changed once), and what it wants last
    fn delegate(&self) -> Option<(u32, [Option<u32>; 2], u32)> {
        None
    }
    /// what calling one of these is: T_5 -> inv_12
    fn invoke(&self, _kind: &str) -> Option<String> {
        None
    }
    /// nothing can be built on top of this one
    fn is_sealed(&self, _class: u32) -> bool {
        false
    }
    /// what comes out of a box of class 5, as a letter
    fn unboxed(&self, _class: u32) -> Option<String> {
        None
    }
    /// the raw bytes a `new int[] { 1, 2 }` keeps its numbers in. il2cpp puts them behind a field, this is reference 5 to one
    fn numbers(&self, _: u32) -> Option<Vec<u8>> {
        None
    }
    /// type number 5 -> List<int>
    fn type_name(&self, i: u32) -> Option<String>;
    /// the same for `typeof(List<>)`, that's a List of nothing yet
    fn type_of(&self, i: u32) -> Option<String> {
        self.type_name(i)
    }
    /// a field that class has from a parent like Thing<int>, and what's in it then
    fn field_from(&self, _class: u32, _field: u32) -> Option<String> {
        None
    }
    /// what's in that field when it's the type at 5, so with its <T>s filled in
    fn field_in(&self, _: u64, _: u32) -> Option<String> {
        None
    }
    /// type number 5 as a letter
    fn type_letter(&self, _: u32) -> Option<String> {
        None
    }
    fn param(&self, i: u32) -> Option<(String, String)>;
    fn class(&self, i: u32) -> Option<String>;
    fn text(&self, i: u32) -> Option<String>;
    /// a5 -> int[]
    fn spell(&self, letter: &str) -> Option<String>;
    /// is class a one of b's children, or their children?
    fn comes_from(&self, a: u32, b: u32) -> bool;
    /// the field that's that far into one of these, and how many bytes it has. None when there's not exactly one
    fn field_at(&self, class: u32, at: u32) -> Option<(u32, u32)>;
    /// how many bytes one of these has
    fn how_big(&self, _class: u32) -> Option<u32> {
        None
    }
    /// the static field right where a class's statics start
    fn first_static(&self, _class: u32) -> Option<u32> {
        None
    }
    /// what each of its constructors does, the ones that are that simple. None = it has no constructor at all
    fn starters(&self, _class: u32) -> Option<&[Starter]> {
        None
    }
    /// what it's built on. None = nothing but object
    fn parent(&self, _class: u32) -> Option<u32> {
        None
    }
    /// ref, out or in, when that's how the method gets this one
    fn way(&self, _param: u32) -> Option<&'static str> {
        None
    }
    /// anybody can use this field
    fn is_public(&self, _field: u32) -> bool {
        true
    }
    /// everything in one of those, for structs
    fn parts(&self, _class: u32) -> Option<Vec<u32>> {
        None
    }
    fn is_struct(&self, _class: u32) -> bool {
        false
    }
    /// what an `int Lives { get; set; }` keeps it in. nobody can write its name, and a property can't be a ref
    fn is_propertys(&self, _field: u32) -> bool {
        false
    }
    /// the fields of a List: what's in it, how many, and how often it changed
    fn list(&self) -> Option<[u32; 3]> {
        None
    }
    /// gen_5 is a step of walking through a List, a Dictionary..: which one, and what that keeps where
    fn walk(&self, _: u32) -> Option<Walk> {
        None
    }
    /// comes right from object, and `new Thing()` works without anything in there
    fn empty_new(&self, class: u32) -> Option<bool>;
    /// the one that everything comes from
    fn is_object(&self, i: u32) -> bool;
    /// can you throw it?
    fn is_error(&self, i: u32) -> bool;
    /// a number, a bool or an enum
    fn is_plain(&self, i: u32) -> bool;
}

pub struct Method {
    pub name: String,
    pub owner: u32,
    pub fixed: bool,
    pub takes: usize,
    /// what kind of thing each of those is
    pub kinds: Vec<String>,
    /// ref, out or in
    pub ways: Vec<Option<&'static str>>,
    pub back: String,
    /// a child can have its own one of these
    pub open: bool,
    /// the property it belongs to, and if it's the one that sets it
    pub prop: Option<(String, bool)>,
    /// same for an event, and if it's the one that takes something off it
    pub event: Option<(String, bool)>,
    /// List<int>, when its class has <T>s
    pub of: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Step {
    Start,
    Next,
    End,
}

/// `foreach` over a List: the struct that remembers how far it is
#[derive(Clone, PartialEq, Debug)]
pub struct Walk {
    pub step: Step,
    /// how big, and where in there it keeps the one it's at
    pub size: u32,
    pub at: u32,
    /// how big that one is, and what it is as a letter. None = a key and a value
    pub each: u32,
    pub kind: Option<String>,
    /// what's in that one if it's a struct: (where, how big, its name, letter)
    pub parts: Vec<(u32, u32, String, String)>,
}

impl Method {
    fn makes(&self) -> bool {
        self.name == ".ctor" && !self.fixed
    }
}

/// what a small constructor does. those get copied into whoever calls them
pub struct Starter {
    me: u32,
    takes: Vec<String>,
    /// in order. a name from `takes`, or always the same thing
    sets: Vec<(u32, X)>,
    /// that many of them come before the parent's constructor
    first: usize,
    /// whose constructor that is, its name, and what goes in
    up: (u32, X, Vec<X>),
}

impl Starter {
    /// comes right from object, and it's clear what went in
    pub fn is_plain(&self, n: &dyn Names) -> bool {
        n.is_object(self.up.0) && !self.takes.is_empty() && self.takes.iter().all(|t| self.sets.iter().filter(|s| name(as_it_is(&s.1)) == Some(t)).count() == 1)
    }
}

/// a thing stays the same one, whatever it gets called
fn as_it_is(mut x: &X) -> &X {
    while let X::Cast(k, a) = x {
        if !k.ends_with('*') {
            break;
        }
        x = a;
    }
    x
}

/// reads one
pub fn starter(c: &str, class: u32, n: &dyn Names) -> Option<Starter> {
    let me = c.split_once('(').and_then(|x| id(x.0.rsplit(|c: char| c.is_whitespace() || c == '*').next()?, "m_"))?;
    let (mut b, kinds, given) = read(c).filter(|_| c.len() < 5000)?;
    let mut takes: Vec<String> = given.iter().filter(|v| v.starts_with("p_")).cloned().collect();
    takes.sort_by_key(|v| id(v, "p_"));
    let mut w = Work { n, kinds, odd: BTreeSet::new(), taken: HashSet::new(), class, given, me: None, refs: HashSet::new(), wants: RefCell::default() };
    w.clean(&mut b);
    let mut lines = b.iter().take_while(|s| matches!(s, S::Do(_))).count();
    w.handed_on(&mut b, &mut lines);
    // always the same, or exactly what went in
    let fine = |x: &X| {
        let mut own = false;
        each_x(x, &mut |x| own |= name(x).is_some_and(|v| w.kinds.contains_key(v)));
        !own || name(as_it_is(x)).is_some_and(|v| takes.iter().any(|t| t == v))
    };
    let (mut sets, mut up, mut first) = (vec![], None, 0);
    for s in b {
        match s {
            S::Return(None) => {}
            S::Do(X::Bin("=", to, x)) => {
                let X::Dot(on, f) = *to else { return None };
                let f = id(&f, "f_").filter(|f| name(&on) == Some("this") && n.field(*f).is_some_and(|f| !f.3))?;
                if !fine(&x) || sets.iter().any(|s: &(u32, X)| s.0 == f) {
                    return None;
                }
                sets.push((f, *x));
            }
            S::Do(X::Call(f, args)) if up.is_none() && name(bare_all(args.first()?)) == Some("this") => {
                let m = who(n, &f, &args).filter(|m| m.makes() && m.owner != class && args.len() == m.takes + 2)?;
                let args = args[1..=m.takes].to_vec();
                if !args.iter().all(fine) {
                    return None;
                }
                first = sets.len();
                up = Some((m.owner, *f, args));
            }
            _ => return None,
        }
    }
    Some(Starter { me, takes, sets, first, up: up? })
}

#[derive(Clone, PartialEq, Debug)]
enum X {
    Name(String),
    Num(String),
    /// done already, printed as it is
    Text(String),
    Un(&'static str, Box<X>),
    Post(Box<X>, &'static str),
    Bin(&'static str, Box<X>, Box<X>),
    Call(Box<X>, Vec<X>),
    At(Box<X>, Box<X>),
    Dot(Box<X>, String),
    Cast(String, Box<X>),
    If(Box<X>, Box<X>, Box<X>),
}

#[derive(Clone, PartialEq, Debug)]
enum S {
    Do(X),
    If(X, Vec<S>, Vec<S>),
    While(X, Vec<S>),
    Until(Vec<S>, X),
    For(Option<X>, Option<X>, Option<X>, Vec<S>),
    /// foreach: the variable, the list
    Each(X, X, Vec<S>),
    Switch(X, Vec<S>),
    Case(Option<X>),
    Return(Option<X>),
    Goto(String),
    Label(String),
    Break,
    Continue,
}

const OPS: [&str; 33] = ["<<=", ">>=", "->", "++", "--", "<<", ">>", "<=", ">=", "==", "!=", "&&", "||", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "::",
    "+", "-", "*", "/", "%", "&", "|", "^", "<", ">", "="];
const BASE: [&str; 30] = ["void", "bool", "char", "uchar", "sbyte", "byte", "short", "ushort", "int", "uint", "long", "ulong", "longlong", "ulonglong", "float", "double",
    "undefined", "undefined1", "undefined2", "undefined3", "undefined4", "undefined5", "undefined6", "undefined7", "undefined8", "code", "STR", "wchar16", "int3", "uint3"];

#[derive(Clone, PartialEq, Debug)]
enum T {
    Word(String),
    Num(String),
    Text(String),
    Op(&'static str),
    One(char),
}

fn cut(c: &str) -> Option<Vec<T>> {
    let b: Vec<char> = c.chars().collect();
    let (mut i, mut out) = (0, vec![]);
    while i < b.len() {
        let c = b[i];
        let from = i;
        if c.is_whitespace() {
            i += 1;
        } else if c == '/' && b.get(i + 1) == Some(&'*') {
            i += 2;
            while i < b.len() && !(b[i] == '*' && b.get(i + 1) == Some(&'/')) {
                i += 1;
            }
            i += 2;
        } else if c == '/' && b.get(i + 1) == Some(&'/') {
            while i < b.len() && b[i] != '\n' {
                i += 1;
            }
        } else if c.is_ascii_digit() {
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == '.' || matches!(b[i], '+' | '-') && matches!(b[i - 1], 'e' | 'E') && b.get(from + 1) != Some(&'x')) {
                i += 1;
            }
            out.push(T::Num(b[from..i].iter().collect()));
        } else if c.is_alphanumeric() || matches!(c, '_' | '$') {
            while i < b.len() && (b[i].is_alphanumeric() || matches!(b[i], '_' | '$')) {
                i += 1;
            }
            out.push(T::Word(b[from..i].iter().collect()));
        } else if matches!(c, '"' | '\'') {
            i += 1;
            while i < b.len() && b[i] != c {
                i += if b[i] == '\\' { 2 } else { 1 };
            }
            i += 1;
            out.push(T::Text(b.get(from..i)?.iter().collect()));
        } else if let Some(o) = OPS.iter().find(|o| o.chars().enumerate().all(|(k, x)| b.get(i + k) == Some(&x))) {
            i += o.len();
            out.push(T::Op(o));
        } else {
            i += 1;
            out.push(T::One(c));
        }
    }
    Some(out)
}

/// how strong it holds on to what's next to it
fn power(op: &str) -> u8 {
    match op {
        "=" | "+=" | "-=" | "*=" | "/=" | "%=" | "&=" | "|=" | "^=" | "<<=" | ">>=" => 1,
        "||" => 3,
        "&&" => 4,
        "|" => 5,
        "^" => 6,
        "&" => 7,
        "==" | "!=" => 8,
        "<" | ">" | "<=" | ">=" => 9,
        "<<" | ">>" => 10,
        "+" | "-" => 11,
        "*" | "/" | "%" => 12,
        _ => 0,
    }
}

/// the part that runs before everything else in there
fn first(x: &mut X) -> &mut X {
    let deeper = match x {
        X::Bin(o, ..) => power(o) > 1,
        X::Un(o, _) => !matches!(*o, "&" | "++" | "--"),
        X::Call(f, args) => matches!(**f, X::Name(_)) && !args.is_empty(),
        X::Cast(..) | X::Dot(..) | X::At(..) | X::If(..) => true,
        _ => false,
    };
    if !deeper {
        return x;
    }
    match x {
        X::Bin(_, a, _) | X::Un(_, a) | X::Cast(_, a) | X::Dot(a, _) | X::At(a, _) | X::If(a, ..) => first(a),
        X::Call(_, args) => first(&mut args[0]),
        _ => unreachable!(),
    }
}

/// the other way round
fn not(c: &X) -> X {
    match c {
        X::Un("!", a) => (**a).clone(),
        X::Bin("==", a, b) => X::Bin("!=", a.clone(), b.clone()),
        X::Bin("!=", a, b) => X::Bin("==", a.clone(), b.clone()),
        c => X::Un("!", Box::new(c.clone())),
    }
}

/// c can do `(a = b, c == d)` in the middle of something, c# can't. as much as possible gets a line of its own
fn commas(b: Vec<S>) -> Vec<S> {
    // takes out what runs before it
    fn lead(x: &mut X, out: &mut Vec<S>) {
        while let X::Bin(",", a, rest) = first(x) {
            let (mut a, rest) = (std::mem::replace(&mut **a, X::Num("0".into())), std::mem::replace(&mut **rest, X::Num("0".into())));
            *first(x) = rest;
            lead(&mut a, out);
            out.push(S::Do(a));
        }
    }
    // `(v = b, v == 0)` in a place where it has to stay is `(v = b) == 0`
    fn stay(x: &mut X) {
        change_x(x, &mut |x| {
            let X::Bin(",", a, rest) = x else { return };
            let mut rest = (**rest).clone();
            if matches!(&**a, X::Bin("=", v, _) if matches!(**v, X::Name(_)) && *first(&mut rest) == **v) {
                *first(&mut rest) = (**a).clone();
                *x = rest;
            } else {
                *x = X::Bin(",,", a.clone(), Box::new(rest));
            }
        });
    }
    let mut out = vec![];
    let mut b = b.into_iter().peekable();
    while let Some(s) = b.next() {
        match s {
            S::Do(mut x) => {
                lead(&mut x, &mut out);
                stay(&mut x);
                out.push(S::Do(x));
            }
            S::Return(Some(mut x)) => {
                lead(&mut x, &mut out);
                stay(&mut x);
                out.push(S::Return(Some(x)));
            }
            S::Switch(mut x, b) => {
                lead(&mut x, &mut out);
                stay(&mut x);
                out.push(S::Switch(x, commas(b)));
            }
            S::If(mut c, yes, no) => {
                lead(&mut c, &mut out);
                match c {
                    // the second half only runs sometimes
                    X::Bin("&&", a, late) if no.is_empty() && matches!(first(&mut late.clone()), X::Bin(",", ..)) => out.extend(commas(vec![S::If(*a, vec![S::If(*late, yes, vec![])], vec![])])),
                    // both halves go to the same throw
                    X::Bin("||", a, late) if no.is_empty() && yes.len() == 1 && stops(&yes[0]) && matches!(first(&mut late.clone()), X::Bin(",", ..)) => out.extend(commas(vec![S::If(*a, yes.clone(), vec![]), S::If(*late, yes, vec![])])),
                    mut c => {
                        stay(&mut c);
                        out.push(S::If(c, commas(yes), commas(no)));
                    }
                }
            }
            S::While(mut c, inside) => {
                let mut before = vec![];
                lead(&mut c, &mut before);
                stay(&mut c);
                let mut inside = commas(inside);
                if before.is_empty() {
                    out.push(S::While(c, inside));
                } else {
                    // `while (x = .., x is fine) { .. } throw` checks x and throws right there. only when nothing else gets to that throw
                    let mut out_of = false;
                    lists(&mut inside, &mut |b| out_of |= b.contains(&S::Break));
                    let end = if out_of { None } else { b.next_if(stops) };
                    before.push(S::If(not(&c), vec![end.unwrap_or(S::Break)], vec![]));
                    before.append(&mut inside);
                    out.push(S::While(X::Name("true".into()), before));
                }
            }
            S::Until(b, mut c) => {
                stay(&mut c);
                out.push(S::Until(commas(b), c));
            }
            // those can have commas
            S::For(a, c, n, b) => out.push(S::For(a, c, n, commas(b))),
            s => out.push(s),
        }
    }
    out
}

struct Read {
    t: Vec<T>,
    at: usize,
    deep: usize,
}

impl Read {
    fn peek(&self) -> Option<&T> {
        self.t.get(self.at)
    }
    fn one(&mut self, c: char) -> bool {
        let hit = self.peek() == Some(&T::One(c));
        self.at += hit as usize;
        hit
    }
    fn op(&mut self, o: &str) -> bool {
        let hit = matches!(self.peek(), Some(T::Op(x)) if *x == o);
        self.at += hit as usize;
        hit
    }
    fn word(&mut self, w: &str) -> bool {
        let hit = matches!(self.peek(), Some(T::Word(x)) if x == w);
        self.at += hit as usize;
        hit
    }
    fn need(&mut self, c: char) -> Option<()> {
        self.one(c).then_some(())
    }

    /// `T_30 *`, or nothing and it stays where it was
    fn kind(&mut self) -> Option<String> {
        let from = self.at;
        let mut out = match self.peek() {
            Some(T::Word(w)) if BASE.contains(&&w[..]) || ["T_", "A_", "G_", "K_", "S_"].iter().any(|p| w.starts_with(p)) => w.clone(),
            // the same struct, just how it comes back
            Some(T::Word(w)) if id(w, "R_").is_some() => w.replacen('R', "T", 1),
            _ => return None,
        };
        self.at += 1;
        // (undefined [16])0x1
        if out == "undefined" && self.one('[') {
            let Some(T::Num(n)) = self.peek().cloned() else { return None };
            self.at += 1;
            if !self.one(']') {
                return None;
            }
            out = format!("undefined[{n}]");
        }
        while self.op("*") {
            out.push('*');
        }
        if self.at == from { None } else { Some(out) }
    }

    fn expr(&mut self, least: u8) -> Option<X> {
        // somebody could make one that's a million deep
        self.deep += 1;
        let x = if self.deep > 200 { None } else { self.expr_in(least) };
        self.deep -= 1;
        x
    }

    fn expr_in(&mut self, least: u8) -> Option<X> {
        let mut a = self.unary()?;
        let mut n = 0;
        loop {
            // a + a + a + .. is deep too, just to the other side
            n += 1;
            if n > 500 {
                return None;
            }
            if least <= 2 && self.one('?') {
                let b = self.expr(1)?;
                self.need(':')?;
                a = X::If(Box::new(a), Box::new(b), Box::new(self.expr(2)?));
                continue;
            }
            let Some(T::Op(o)) = self.peek() else { return Some(a) };
            let o = *o;
            let p = power(o);
            if p == 0 || p < least {
                return Some(a);
            }
            self.at += 1;
            // = goes right to left
            let b = self.expr(if p == 1 { 1 } else { p + 1 })?;
            a = X::Bin(o, Box::new(a), Box::new(b));
        }
    }

    fn unary(&mut self) -> Option<X> {
        self.deep += 1;
        let x = if self.deep > 200 { None } else { self.unary_in() };
        self.deep -= 1;
        x
    }

    fn unary_in(&mut self) -> Option<X> {
        for o in ["*", "&", "-", "++", "--"] {
            if self.op(o) {
                return Some(X::Un(o, Box::new(self.unary()?)));
            }
        }
        for o in ['!', '~'] {
            if self.one(o) {
                return Some(X::Un(if o == '!' { "!" } else { "~" }, Box::new(self.unary()?)));
            }
        }
        let from = self.at;
        if self.one('(') {
            if let Some(k) = self.kind() {
                if self.one(')') {
                    return Some(X::Cast(k, Box::new(self.unary()?)));
                }
            }
            self.at = from;
        }
        let mut a = match self.t.get(self.at)?.clone() {
            T::Word(w) => {
                self.at += 1;
                X::Name(w)
            }
            T::Num(n) => {
                self.at += 1;
                X::Num(n)
            }
            T::Text(s) => {
                self.at += 1;
                X::Text(s)
            }
            T::One('(') => {
                self.at += 1;
                let mut x = self.expr(1)?;
                while self.one(',') {
                    x = X::Bin(",", Box::new(x), Box::new(self.expr(1)?));
                }
                self.need(')')?;
                x
            }
            _ => return None,
        };
        let mut n = 0;
        loop {
            n += 1;
            if n > 200 {
                return None;
            }
            if self.one('(') {
                let mut args = vec![];
                while !self.one(')') {
                    args.push(self.expr(1)?);
                    if !self.one(',') {
                        self.need(')')?;
                        break;
                    }
                }
                a = X::Call(Box::new(a), args);
            } else if self.one('[') {
                let i = self.expr(1)?;
                self.need(']')?;
                a = X::At(Box::new(a), Box::new(i));
            } else if self.op("->") || self.one('.') {
                let Some(T::Word(w)) = self.peek().cloned() else { return None };
                self.at += 1;
                a = X::Dot(Box::new(a), w);
            } else if self.op("++") {
                a = X::Post(Box::new(a), "++");
            } else if self.op("--") {
                a = X::Post(Box::new(a), "--");
            } else {
                return Some(a);
            }
        }
    }

    /// what's between { and }, or just one
    fn body(&mut self) -> Option<Vec<S>> {
        if !self.one('{') {
            let mut one = vec![];
            self.line(&mut one)?;
            return Some(one);
        }
        let mut out = vec![];
        while !self.one('}') {
            self.line(&mut out)?;
        }
        Some(out)
    }

    fn line(&mut self, out: &mut Vec<S>) -> Option<()> {
        self.deep += 1;
        let r = if self.deep > 200 { None } else { self.line_in(out) };
        self.deep -= 1;
        r
    }

    /// `a, b`: does a, then it's about b
    fn steps(&mut self) -> Option<X> {
        let mut x = self.expr(1)?;
        while self.one(',') {
            x = X::Bin(",", Box::new(x), Box::new(self.expr(1)?));
        }
        Some(x)
    }

    fn line_in(&mut self, out: &mut Vec<S>) -> Option<()> {
        if self.one(';') {
            return Some(());
        }
        if self.peek() == Some(&T::One('{')) {
            out.extend(self.body()?);
            return Some(());
        }
        let s = if self.word("if") {
            self.need('(')?;
            let c = self.steps()?;
            self.need(')')?;
            let yes = self.body()?;
            let no = if self.word("else") { self.body()? } else { vec![] };
            S::If(c, yes, no)
        } else if self.word("while") {
            self.need('(')?;
            let c = self.steps()?;
            self.need(')')?;
            S::While(c, self.body()?)
        } else if self.word("do") {
            let b = self.body()?;
            self.word("while").then_some(())?;
            self.need('(')?;
            let c = self.steps()?;
            self.need(')')?;
            self.need(';')?;
            if c == X::Name("true".into()) { S::While(c, b) } else { S::Until(b, c) }
        } else if self.word("for") {
            self.need('(')?;
            let mut part = |end: char| -> Option<Option<X>> {
                if self.one(end) {
                    return Some(None);
                }
                let x = self.steps()?;
                self.need(end)?;
                Some(Some(x))
            };
            let (a, b, c) = (part(';')?, part(';')?, part(')')?);
            S::For(a, b, c, self.body()?)
        } else if self.word("switch") {
            self.need('(')?;
            let c = self.steps()?;
            self.need(')')?;
            S::Switch(c, self.body()?)
        } else if self.word("case") {
            let c = self.expr(3)?;
            self.need(':')?;
            S::Case(Some(c))
        } else if self.word("default") {
            self.need(':')?;
            S::Case(None)
        } else if self.word("return") {
            let x = if self.peek() == Some(&T::One(';')) { None } else { Some(self.steps()?) };
            self.need(';')?;
            S::Return(x)
        } else if self.word("goto") {
            let Some(T::Word(w)) = self.peek().cloned() else { return None };
            self.at += 1;
            self.need(';')?;
            S::Goto(w)
        } else if self.word("break") {
            self.need(';')?;
            S::Break
        } else if self.word("continue") {
            self.need(';')?;
            S::Continue
        } else if let (Some(T::Word(w)), Some(T::One(':'))) = (self.peek().cloned(), self.t.get(self.at + 1)) {
            self.at += 2;
            S::Label(w)
        } else {
            let x = self.expr(1)?;
            self.need(';')?;
            S::Do(x)
        };
        out.push(s);
        Some(())
    }
}

// little helpers for looking at a tree

fn each_x(x: &X, f: &mut dyn FnMut(&X)) {
    f(x);
    match x {
        X::Un(_, a) | X::Post(a, _) | X::Dot(a, _) | X::Cast(_, a) => each_x(a, f),
        X::Bin(_, a, b) | X::At(a, b) => {
            each_x(a, f);
            each_x(b, f);
        }
        X::Call(a, all) => {
            each_x(a, f);
            all.iter().for_each(|x| each_x(x, f));
        }
        X::If(a, b, c) => [a, b, c].into_iter().for_each(|x| each_x(x, f)),
        X::Name(_) | X::Num(_) | X::Text(_) => {}
    }
}

/// inside first, then itself
fn change_x(x: &mut X, f: &mut dyn FnMut(&mut X)) {
    match x {
        X::Un(_, a) | X::Post(a, _) | X::Dot(a, _) | X::Cast(_, a) => change_x(a, f),
        X::Bin(_, a, b) | X::At(a, b) => {
            change_x(a, f);
            change_x(b, f);
        }
        X::Call(a, all) => {
            change_x(a, f);
            all.iter_mut().for_each(|x| change_x(x, f));
        }
        X::If(a, b, c) => [a, b, c].into_iter().for_each(|x| change_x(x, f)),
        X::Name(_) | X::Num(_) | X::Text(_) => {}
    }
    f(x);
}

fn each(b: &[S], f: &mut dyn FnMut(&X)) {
    for s in b {
        match s {
            S::Do(x) | S::Case(Some(x)) | S::Return(Some(x)) => each_x(x, f),
            S::If(c, a, b) => {
                each_x(c, f);
                each(a, f);
                each(b, f);
            }
            S::While(c, b) | S::Switch(c, b) => {
                each_x(c, f);
                each(b, f);
            }
            S::Until(b, c) => {
                each(b, f);
                each_x(c, f);
            }
            S::For(a, b, c, d) => {
                [a, b, c].into_iter().flatten().for_each(|x| each_x(x, f));
                each(d, f);
            }
            S::Each(a, l, b) => {
                each_x(a, f);
                each_x(l, f);
                each(b, f);
            }
            _ => {}
        }
    }
}

fn change(b: &mut [S], f: &mut dyn FnMut(&mut X)) {
    for s in b {
        match s {
            S::Do(x) | S::Case(Some(x)) | S::Return(Some(x)) => change_x(x, f),
            S::If(c, a, b) => {
                change_x(c, f);
                change(a, f);
                change(b, f);
            }
            S::While(c, b) | S::Switch(c, b) => {
                change_x(c, f);
                change(b, f);
            }
            S::Until(b, c) => {
                change(b, f);
                change_x(c, f);
            }
            S::For(a, b, c, d) => {
                [a, b, c].into_iter().flatten().for_each(|x| change_x(x, f));
                change(d, f);
            }
            S::Each(a, l, b) => {
                change_x(a, f);
                change_x(l, f);
                change(b, f);
            }
            _ => {}
        }
    }
}

/// every list of lines, the ones inside first
fn lists(b: &mut Vec<S>, f: &mut dyn FnMut(&mut Vec<S>)) {
    for s in b.iter_mut() {
        match s {
            S::If(_, a, b) => {
                lists(a, f);
                lists(b, f);
            }
            S::While(_, b) | S::Switch(_, b) | S::Until(b, _) | S::For(_, _, _, b) | S::Each(_, _, b) => lists(b, f),
            _ => {}
        }
    }
    f(b);
}

/// every line
fn lists_ref(b: &[S], f: &mut dyn FnMut(&S)) {
    for s in b {
        f(s);
        match s {
            S::If(_, a, b) => {
                lists_ref(a, f);
                lists_ref(b, f);
            }
            S::While(_, b) | S::Switch(_, b) | S::Until(b, _) | S::For(_, _, _, b) | S::Each(_, _, b) => lists_ref(b, f),
            _ => {}
        }
    }
}

fn name(x: &X) -> Option<&str> {
    match x {
        X::Name(n) => Some(n),
        _ => None,
    }
}

/// str_12 -> 12
fn id(s: &str, start: &str) -> Option<u32> {
    s.strip_prefix(start)?.parse().ok()
}

fn zero(x: &X) -> bool {
    match x {
        X::Num(n) => n == "0" || n == "0x0",
        X::Text(s) => s == "'\\0'",
        X::Cast(_, x) => zero(x),
        _ => false,
    }
}

/// il2cpp's own helpers. they never have a name
fn helper(x: &X) -> bool {
    matches!(x, X::Call(f, _) if name(f).is_some_and(|n| !["m_", "v_", "inv_", "unbox_", "isa_", "generic_", "maker_", "same_", "new_", "NEON_", "SUB", "ZEXT", "SEXT", "CONCAT", "Math"].iter().any(|p| n.starts_with(p))))
}

/// which method this calls. the ones with <T>s share their code, the last thing they get says which one it is. and the code has to be the same
fn who(n: &dyn Names, f: &X, args: &[X]) -> Option<Method> {
    let f = name(f)?;
    if let Some(i) = id(f, "m_") {
        return n.method(i);
    }
    if f.starts_with("v_") || f.starts_with("inv_") {
        return calls::virt(n, f);
    }
    if let Some(i) = id(f, "maker_") {
        return n.method(i);
    }
    let at = n.generic(id(f, "generic_")?)?.1;
    let (m, code) = n.generic(id(name(bare_all(args.last()?))?, "gen_")?)?;
    (code == at).then_some(m)
}

/// one that throws
fn stops(x: &S) -> bool {
    matches!(x, S::Do(X::Call(f, _)) if name(f).is_some_and(|n| n.starts_with("stop_")))
}

fn uses(b: &[S], what: &X) -> usize {
    let mut n = 0;
    each(b, &mut |x| n += (x == what) as usize);
    n
}

/// what kind of thing something goes in as, and if that's as a ref
type Ways = Vec<(String, Option<&'static str>)>;

fn ways(m: &Method) -> Ways {
    m.kinds.iter().cloned().zip(m.ways.iter().copied().chain(std::iter::repeat(None))).collect()
}

struct Work<'a> {
    n: &'a dyn Names,
    /// what a `new_5` with that many things takes. one that's empty = there are two and they don't agree
    wants: RefCell<HashMap<(String, usize), Ways>>,
    /// what ghidra says every variable is
    kinds: HashMap<String, String>,
    /// what's not c# yet
    odd: BTreeSet<&'static str>,
    taken: HashSet<String>,
    class: u32,
    /// what the method takes, with this
    given: HashSet<String>,
    /// which method this is
    me: Option<u32>,
    /// the ones it got as a ref, that stay what they are the whole time
    refs: HashSet<String>,
}

/// what comes out for one method
pub struct Done {
    pub body: String,
    /// `base(5)`, for a constructor that starts with one
    pub base: Option<String>,
    /// fields that have a value before that. those were `int health = 100;` once, nothing else can come first
    pub starts: Vec<(u32, String)>,
    /// empty = all of it is c#
    pub odd: Vec<&'static str>,
}

/// the lines, what every variable is, and which ones the method gets
type Parts = (Vec<S>, HashMap<String, String>, HashSet<String>);

fn read(c: &str) -> Option<Parts> {
    let t = cut(c)?;
    let open = t.iter().position(|x| *x == T::One('{'))?;
    let mut r = Read { t, at: 0, deep: 0 };
    let mut kinds = HashMap::new();
    // `int m_12(T_30 *this,int p_4)`
    let from = r.t[..open].iter().position(|x| *x == T::One('('))?;
    r.at = from + 1;
    while r.at < open {
        match (r.kind(), r.peek().cloned()) {
            (Some(k), Some(T::Word(w))) => {
                kinds.insert(w, k);
            }
            _ => break,
        }
        r.at += 1;
        r.one(',');
    }
    let given: HashSet<String> = kinds.keys().cloned().collect();
    r.at = open + 1;
    // variables are all at the top
    loop {
        let from = r.at;
        let Some(k) = r.kind() else { break };
        let Some(T::Word(w)) = r.peek().cloned() else {
            r.at = from;
            break;
        };
        r.at += 1;
        let mut k = k;
        while r.one('[') {
            r.at += 1;
            r.need(']')?;
            k.push_str("[]");
        }
        if !r.one(';') {
            r.at = from;
            break;
        }
        kinds.insert(w, k);
    }
    r.at -= 1;
    r.t[r.at] = T::One('{');
    let mut b = r.body()?;
    if r.at != r.t.len() {
        return None;
    }
    // ghidra also calls something in the middle `this`. in c# that's always the one the method is on
    let this = X::Name("this".into());
    let mut set = false;
    each(&b, &mut |x| set |= matches!(x, X::Bin(o, a, _) if power(o) == 1 && **a == this) || matches!(x, X::Un("&" | "++" | "--", a) | X::Post(a, _) if **a == this));
    if let (Some(k), true) = (kinds.get("this").cloned(), set || !given.contains("this")) {
        let other = X::Name("thisVar1".into());
        change(&mut b, &mut |x| if *x == this { *x = other.clone() });
        if given.contains("this") {
            b.insert(0, S::Do(X::Bin("=", Box::new(other), Box::new(this))));
        } else {
            kinds.remove("this");
        }
        kinds.insert("thisVar1".into(), k);
    }
    Some((b, kinds, given))
}

/// the ones c# keeps for itself that a type could be called too
const WORDS: [&str; 24] = [
    "base", "bool", "byte", "char", "class", "decimal", "delegate", "double", "enum", "event", "float", "in", "int", "interface", "lock", "long", "object", "params", "sbyte", "short", "string", "switch", "uint", "ulong",
];

/// a small struct on the stack has room next to it, and then ghidra says it's a list: `T_5 v[2]`. when nobody asks for more than the first one, it's just that
fn one_thing(b: &mut [S], kinds: &mut HashMap<String, String>) {
    let all: Vec<String> = kinds.iter().filter(|k| k.1.strip_suffix("[]").is_some_and(|k| id(k, "T_").is_some())).map(|k| k.0.clone()).collect();
    for v in all {
        let me = X::Name(v.clone());
        let first = |x: &X| matches!(x, X::At(a, n) if **a == me && zero(n));
        let mut other = false;
        each(b, &mut |x| other |= !first(x) && match x {
            X::At(a, _) | X::Un(_, a) | X::Post(a, _) | X::Dot(a, _) => **a == me,
            X::Bin(_, a, b) => **a == me || **b == me,
            _ => false,
        });
        if other {
            continue;
        }
        // `v[0]` is v, and v alone is where it is
        let new = X::Name(format!("{v}_0"));
        change(b, &mut |x| if first(x) { *x = new.clone() });
        change(b, &mut |x| if *x == me { *x = X::Un("&", Box::new(new.clone())) });
        if let (Some(k), Some(v)) = (kinds.remove(&v), name(&new)) {
            kinds.insert(v.into(), k.trim_end_matches("[]").into());
        }
    }
}

/// None = this isn't c it can read
pub fn translate(c: &str, class: u32, n: &dyn Names) -> Option<Done> {
    // nobody wrote a method that long
    if c.len() > 300_000 {
        return None;
    }
    let (mut b, mut kinds, given) = read(c)?;
    one_thing(&mut b, &mut kinds);
    let me = c.split_once('(').and_then(|x| id(x.0.rsplit(|c: char| c.is_whitespace() || c == '*').next()?, "m_"));
    let mut w = Work { n, kinds, odd: BTreeSet::new(), taken: HashSet::new(), class, given, me, refs: HashSet::new(), wants: RefCell::default() };
    #[cfg(test)]
    let before = (b.clone(), w.kinds.clone());
    w.clean(&mut b);
    #[cfg(test)]
    let after = (b.clone(), w.kinds.clone());
    w.boxed_numbers(&mut b);
    w.find_refs(&b);
    w.in_pieces(&b);
    let (base, starts) = w.constructor(&mut b);
    let mut names = w.names(&mut b);
    let mut body = String::new();
    w.lines(&b, 0, &names, &mut body);
    let base = base.map(|(what, args, ways)| {
        let args = w.handed(&args, &ways, &names);
        format!("{what}({})", w.list(&args, &names))
    });
    names.clear();
    let starts = starts.into_iter().map(|(f, x)| (f, w.x(&x, 0, &names))).collect();
    #[cfg(test)]
    all::check(n, c, &before.0, &after.0, (&before.1, &after.1), &w.given, w.odd.is_empty());
    Some(Done { body: handles::line_up(&body), base, starts, odd: w.odd.into_iter().collect() })
}

impl Work<'_> {
    /// il2cpp's own stuff goes, one kind at a time
    fn clean(&mut self, b: &mut Vec<S>) {
        *b = commas(std::mem::take(b));
        self.pieces(b);
        // several places jump to the one throw at the end
        let mut throws = HashMap::new();
        lists(b, &mut |b| {
            for i in 1..b.len() {
                let S::Label(l) = &b[i - 1] else { continue };
                // the error can come out of a helper first
                let n = if calls::makes_error(&b[i..]) { 2 } else { 1 };
                if n == 2 || stops(&b[i]) {
                    throws.insert(l.clone(), b[i..i + n].to_vec());
                }
            }
        });
        lists(b, &mut |b| {
            let mut i = 0;
            while i < b.len() {
                if let Some(t) = if let S::Goto(l) = &b[i] { throws.get(l) } else { None } {
                    b.splice(i..=i, t.clone());
                }
                i += 1;
            }
        });
        let mut left = HashSet::new();
        lists(b, &mut |b| left.extend(b.iter().filter_map(|s| if let S::Goto(l) = s { Some(l.clone()) } else { None })));
        lists(b, &mut |b| {
            b.retain(|s| !matches!(s, S::Label(l) if !left.contains(l)));
            b.retain(|s| !set_up(s));
        });
        own(b);
        self.walks(b);
        change(b, &mut simpler);
        self.little_ones(b);
        self.always_there(b);
        self.boxes(b);
        self.statics(b);
        self.points(b);
        self.pointers(b);
        self.carry(b);
        self.copies(b);
        self.last_ones(b);
        self.interfaces(b);
        self.virtuals(b);
        self.invokes(b);
        self.first_half(b);
        lists(b, &mut |b| {
            b.retain(|s| !set_up(s));
            // nothing left in there, and asking doesn't do anything either
            b.retain(|s| !matches!(s, S::If(c, yes, no) if yes.is_empty() && no.is_empty() && quiet(c)));
        });
        let mut all = vec![];
        lists(b, &mut |b| self.casts(b, &mut all));
        for (v, k) in all {
            self.before_cast(b, &v, k);
        }
        lists(b, &mut |b| {
            self.checked_casts(b);
            b.retain(|s| !matches!(s, S::If(X::Num(_), yes, no) if yes.is_empty() && no.is_empty()));
        });
        self.opens(b);
        lists(b, &mut |b| turned(b, false));
        lists(b, &mut |b| {
            // else behind a throw isn't one
            let mut i = 0;
            while i < b.len() {
                if let S::If(_, yes, no) = &mut b[i] {
                    if yes.len() == 1 && stops(&yes[0]) && !no.is_empty() {
                        let no = std::mem::take(no);
                        b.splice(i + 1..i + 1, no);
                    }
                }
                i += 1;
            }
        });
        self.unread(b);
        lists(b, &mut |b| b.retain(|s| !set_up(s)));
        self.fits(b);
        change(b, &mut simpler);
        self.loops(b, false);
        jumps::short(b);
        self.questions(b);
        lists(b, &mut |b| unasked(self.n, b));
        self.loops(b, true);
        // the loops want to see how it was before this
        lists(b, &mut |b| turned(b, true));
        lists(b, &mut |b| unasked(self.n, b));
        self.longs(b);
        self.better_kinds(b);
        self.bools(b);
        change(b, &mut |x| {
            // (int)x when x is one
            if let X::Cast(k, a) = x {
                let same = self.kind(a).as_ref() == Some(k) || matches!((&k[..], &**a), ("int", X::Num(_)));
                if same {
                    *x = std::mem::replace(a, X::Num("0".into()));
                }
            }
        });
        lists(b, &mut rounded);
        change(b, &mut |x| if let X::Bin("=", a, to) = x {
            // a whole number to a float
            if let X::Call(f, args) = bare_all(to) {
                let whole = |x: &X| self.kind(x).is_some_and(|k| ["uint", "ulong", "ushort", "byte"].contains(&&k[..]));
                let k = self.kind(a).filter(|k| k == "float" || k == "double");
                if let (Some("NEON_ucvtf"), [n], Some(k)) = (name(f), &args[..], k) {
                    if whole(n) {
                        **to = X::Cast(k, Box::new(n.clone()));
                    }
                }
            }
        });
        self.typeofs(b);
        self.lists(b);
        lists(b, &mut bigger);
        self.news(b);
        self.whole(b);
        self.once(b);
        self.unread(b);
        lists(b, &mut |b| b.iter_mut().for_each(shorter));
        if b.last() == Some(&S::Return(None)) {
            b.pop();
        }
    }

    /// `a.x = b.x; a.y = b.y; a.z = b.z;` is `a = b`
    fn whole(&self, b: &mut Vec<S>) {
        let one = |s: &S| match s {
            S::Do(X::Bin("=", to, from)) => match (&**to, &**from) {
                (X::Dot(a, f), X::Dot(b, g)) if f == g && name(a).is_some() => Some(((**a).clone(), (**b).clone(), id(f, "f_")?)),
                _ => None,
            },
            _ => None,
        };
        lists(b, &mut |b| {
            let mut i = 0;
            while i < b.len() {
                i += 1;
                let Some((to, from, f)) = one(&b[i - 1]) else { continue };
                let kind = self.kind(&to).filter(|k| Some(k) == self.kind(&from).as_ref() && quiet(&from));
                let Some(mut all) = kind.and_then(|k| self.n.parts(id(&k, "T_")?)).filter(|a| a.len() > 1 && a.contains(&f) && uses(&[S::Do(from.clone())], &to) == 0) else { continue };
                let n = all.len();
                let rest = b[i - 1..].iter().take(n).map_while(one).filter(|(a, b, _)| *a == to && *b == from);
                rest.for_each(|(_, _, f)| all.retain(|x| *x != f));
                if all.is_empty() {
                    b.splice(i - 1..i - 1 + n, [S::Do(X::Bin("=", Box::new(to), Box::new(from)))]);
                }
            }
        });
    }

    /// a variable nobody ever looks at. only when working out what goes in there can't do anything
    fn unread(&self, b: &mut Vec<S>) {
        let harmless = |x: &X| {
            let mut fine = quiet(x);
            each_x(x, &mut |x| fine &= !matches!(x, X::Un("*", _) | X::At(..) | X::Dot(..) | X::Bin("/" | "%", ..)));
            fine
        };
        // nobody sees il2cpp's last one, and it's often just what was still lying around
        change(b, &mut |x| if let X::Call(f, args) = x {
            if who(self.n, f, args).is_some_and(|m| args.len() == m.takes + !m.fixed as usize + 1) {
                if let Some(a) = args.last_mut().filter(|a| name(bare_all(a)).is_some_and(|v| self.kinds.contains_key(v))) {
                    *a = X::Num("0".into());
                }
            }
        });
        loop {
            let (mut all, mut set): (HashMap<String, usize>, HashMap<String, usize>) = Default::default();
            each(b, &mut |x| if let X::Name(v) = x { *all.entry(v.clone()).or_default() += 1 });
            lists_ref(b, &mut |s| if let S::Do(X::Bin("=", v, _)) = s {
                if let Some(v) = name(v) {
                    *set.entry(v.into()).or_default() += 1;
                }
            });
            let mut gone = false;
            lists(b, &mut |b| b.retain(|s| {
                let S::Do(X::Bin("=", v, to)) = s else { return true };
                let dead = name(v).is_some_and(|v| self.kinds.contains_key(v) && !self.given.contains(v) && all[v] == set[v]) && harmless(to);
                gone |= dead;
                !dead
            }));
            // or something else goes in there first
            for v in set.keys().filter(|v| self.kinds.contains_key(*v) && !self.given.contains(*v) && !v.contains("Stack_")) {
                gone |= alive::forget(b, v, &harmless);
            }
            if !gone {
                return;
            }
        }
    }

    /// `s = Vector3's statics; s.up` is `Vector3.up`. where a class keeps those never changes
    fn statics(&self, b: &mut Vec<S>) {
        let of = |x: &X| match bare_all(x) {
            X::Dot(k, s) if s == "statics" => id(name(k)?, "cls_"),
            _ => None,
        };
        change(b, &mut |x| if let X::Call(f, args) = x {
            if name(f).is_some_and(|f| f.starts_with("swap_")) {
                if let Some(f) = args.first().and_then(of).and_then(|k| self.n.first_static(k)) {
                    args[0] = X::Un("&", Box::new(X::Dot(Box::new(args[0].clone()), format!("f_{f}"))));
                }
            }
        });
        // only when it's never anything else
        let mut all: HashMap<String, Option<u32>> = HashMap::new();
        let mut set: HashMap<String, usize> = HashMap::new();
        each(b, &mut |x| match x {
            X::Bin(o, a, to) if power(o) == 1 => if let Some(v) = name(a).filter(|v| self.kinds.contains_key(*v)) {
                let k = of(to).filter(|k| *o == "=" && self.kinds[v] == format!("S_{k}*") && !self.given.contains(v));
                all.entry(v.into()).and_modify(|was| if *was != k { *was = None }).or_insert(k);
                *set.entry(v.into()).or_default() += 1;
            },
            X::Un("&" | "++" | "--", a) | X::Post(a, _) => if let Some(v) = name(a) {
                all.insert(v.into(), None);
            },
            _ => {}
        });
        for (v, k) in all.into_iter().filter_map(|(v, k)| Some((X::Name(v), k?))) {
            let whole = X::Dot(Box::new(X::Name(format!("cls_{k}"))), "statics".into());
            change(b, &mut |x| if matches!(x, X::Dot(a, _) if **a == v) {
                if let X::Dot(a, _) = x {
                    **a = whole.clone();
                }
            });
            if uses(b, &v) == name(&v).map_or(0, |v| set[v]) {
                lists(b, &mut |b| b.retain(|s| !matches!(s, S::Do(X::Bin("=", a, _)) if **a == v)));
            }
        }
    }

    /// `p = &a.x; *p = 5; use(*p)` is `a.x = 5; use(a.x)`, til p or a is something else. ghidra has one p for lots of fields
    fn pointers(&self, b: &mut Vec<S>) {
        // what it's in, as long as finding it again always gives the same thing
        fn from<'a>(x: &'a X, all: &mut Vec<&'a X>) -> bool {
            match x {
                X::Name(n) => { all.push(x); !helper(x) && !n.starts_with("m_") }
                X::Dot(a, l) => l == "statics" && name(a).is_some_and(|n| n.starts_with("cls_")) || l == "items" && from(a, all),
                X::Num(_) => true,
                X::Cast(_, a) => from(a, all),
                _ => false,
            }
        }
        fn steady(x: &X) -> Option<Vec<&X>> {
            let mut all = vec![];
            match x {
                X::Dot(a, _) => from(a, &mut all),
                X::At(a, i) => from(a, &mut all) && from(i, &mut all),
                _ => false,
            }.then_some(all)
        }
        let to = |s: &S| match s {
            S::Do(X::Bin("=", p, x)) => match (&**p, &**x) {
                (X::Name(p), X::Un("&", of)) => {
                    let k = self.kinds.get(p)?.strip_suffix('*')?;
                    (k.ends_with('*') || self.kind(of).as_deref() == Some(k)).then(|| (p.clone(), (**of).clone()))
                }
                _ => None,
            },
            _ => None,
        };
        let mut shared = vec![];
        each(b, &mut |x| if let X::Un("&", a) = x { shared.push((**a).clone()) });
        let mut all = HashSet::new();
        lists(b, &mut |b| for i in 0..b.len() {
            let Some((p, of)) = to(&b[i]) else { continue };
            let me = X::Name(p.clone());
            let Some(names) = steady(&of).filter(|all| !all.iter().any(|x| **x == me || shared.contains(x))) else { continue };
            if shared.contains(&me) {
                continue;
            }
            all.insert(p);
            let there = X::Un("*", Box::new(me.clone()));
            for s in &mut b[i + 1..] {
                let s = std::slice::from_mut(s);
                let mut stop = false;
                lists_ref(s, &mut |s| stop |= matches!(s, S::Label(_) | S::Case(_)));
                each(s, &mut |x| stop |= match x {
                    X::Bin(o, a, _) if power(o) == 1 => **a == me || names.contains(&&**a),
                    X::Un("++" | "--", a) | X::Post(a, _) => **a == me || names.contains(&&**a),
                    _ => false,
                });
                if stop {
                    break;
                }
                change(s, &mut |x| if *x == there { *x = of.clone() });
            }
        });
        for p in all {
            let me = X::Name(p.clone());
            let mut sets = 0;
            lists_ref(b, &mut |s| sets += to(s).is_some_and(|(v, of)| v == p && steady(&of).is_some()) as usize);
            if sets == uses(b, &me) {
                lists(b, &mut |b| b.retain(|s| to(s).is_none_or(|(v, _)| v != p)));
            }
        }
    }

    /// `p = &this.a; *p = 5` is `this.a = 5`. and `p = &a; if (..) p = &b; use(*p)` is just `p = a; ..`
    fn points(&mut self, b: &mut Vec<S>) {
        let all: Vec<String> = self.kinds.keys().filter(|k| self.kinds[*k].ends_with("**") && !self.given.contains(*k)).cloned().collect();
        for v in all {
            let me = X::Name(v.clone());
            let there = X::Un("*", Box::new(me.clone()));
            // every time something new goes somewhere, in order. and if anything else could change a field
            let (mut set, mut read, mut new, mut acts) = (vec![], 0, vec![], false);
            each(b, &mut |x| {
                match x {
                    X::Bin("=", a, to) if **a == me => {
                        if let X::Un("&", of) = &**to {
                            set.push((**of).clone());
                        }
                    }
                    X::Un("*", a) if **a == me => read += 1,
                    X::Call(f, _) => acts |= !name(f).is_some_and(|n| n.starts_with("Math") || n.starts_with("stop_")),
                    _ => {}
                }
                match x {
                    X::Bin(o, a, _) if power(o) == 1 => new.push((**a).clone()),
                    X::Un("&", a) => new.push(X::Un("&", a.clone())),
                    X::Un("++" | "--", a) | X::Post(a, _) => new.push((**a).clone()),
                    _ => {}
                }
            });
            if set.is_empty() || set.len() + read != uses(b, &me) {
                continue;
            }
            if let [of @ X::Dot(from, _)] = &set[..] {
                // that field stays where it is, so this is right for writes too
                if name(from).is_some_and(|n| self.given.contains(n)) && !new.iter().any(|x| x == &**from || matches!(x, X::Un("&", x) if x == from)) {
                    lists(b, &mut |b| b.retain(|s| !matches!(s, S::Do(X::Bin("=", a, _)) if **a == me)));
                    change(b, &mut |x| if *x == there { *x = of.clone() });
                    continue;
                }
            }
            // from here it's about what's in there, so that can't change after
            acts |= new.iter().any(|x| name(x).is_none() && !matches!(x, X::Un("&", _)));
            let start = new.iter().position(|x| *x == me).unwrap_or(0);
            let stays = |of: &X| match of {
                X::Name(_) => new.iter().filter(|x| matches!(x, X::Un("&", a) if **a == *of)).count() == set.iter().filter(|x| *x == of).count() && !new[start..].contains(of),
                // two objects can have the same field, or be the same object
                _ => !acts,
            };
            if new.contains(&there) || new.contains(&X::Un("&", Box::new(there.clone()))) || !set.iter().all(stays) {
                continue;
            }
            change(b, &mut |x| {
                let new = match x {
                    X::Bin("=", a, to) if **a == me => match &**to {
                        X::Un("&", of) => X::Bin("=", a.clone(), of.clone()),
                        _ => return,
                    },
                    X::Un("*", a) if **a == me => me.clone(),
                    _ => return,
                };
                *x = new;
            });
            if let Some(k) = self.kinds.get_mut(&v) {
                k.pop();
            }
        }
    }

    /// `if (x == null) a = null; else { if (x.klass != Thing) throw; a = x; }` is `a = (Thing)x`
    fn casts(&mut self, b: &mut [S], all: &mut Vec<(X, u32)>) {
        // which variable it asks, and what it wants
        fn asks(s: &S) -> Option<(&X, u32)> {
            let S::If(X::Bin("!=", a, k), yes, no) = s else { return None };
            let a = if let X::Cast(_, a) = &**a { a } else { a };
            // it's the first thing in there, that's how it looks when ghidra only knows it's an object
            let v = match &**a {
                X::Dot(v, f) if f == "klass" => v,
                X::Un("*", v) => v,
                _ => return None,
            };
            (no.is_empty() && yes.len() == 1 && stops(&yes[0]) && name(v).is_some()).then_some((&**v, id(name(k)?, "cls_")?))
        }
        for s in b {
            let S::If(X::Bin("==", v, z), yes, no) = &*s else { continue };
            // it asks a second time after, but what something is never changes
            let ([S::Do(X::Bin("=", a, null))], [first, S::Do(X::Bin("=", to, x)), more @ ..]) = (&yes[..], &no[..]) else { continue };
            let Some((who, k)) = asks(first) else { continue };
            if !zero(z) || !zero(null) || a != to || **if let X::Cast(c, x) = &**x { if *c == format!("T_{k}*") { x } else { continue } } else { x } != **v || *who != **v || **a == **v || !more.iter().all(|s| asks(s) == Some((who, k))) {
                continue;
            }
            all.push(((**v).clone(), k));
            *s = S::Do(X::Bin("=", a.clone(), Box::new(X::Cast(format!("T_{k}*"), v.clone()))));
        }
    }

    /// ghidra calls it that from the start, but it only is one after the cast
    fn before_cast(&mut self, b: &mut [S], v: &X, k: u32) {
        let mut set = 0;
        each(b, &mut |x| set += matches!(x, X::Bin(o, a, _) if power(o) == 1 && **a == *v) as u32 + 2 * matches!(x, X::Un("&", a) if **a == *v) as u32);
        let mut from = None;
        if set != 1 {
            return;
        }
        change(b, &mut |x| {
            let X::Bin("=", a, to) = x else { return };
            if let (true, X::Cast(c, inner)) = (**a == *v, &**to) {
                from = self.kind(inner).filter(|_| *c == format!("T_{k}*"));
                if from.is_some() {
                    *to = inner.clone();
                }
            }
        });
        if let (Some(k), Some(n)) = (from, name(v)) {
            self.kinds.insert(n.into(), k);
        }
    }

    /// ghidra doesn't always see that a few things on the stack are one struct. then one gets written and nobody ever reads it, but whoever got
    /// the address of the thing next to it does
    fn in_pieces(&mut self, b: &[S]) {
        let on_stack = |x: &X| name(x).is_some_and(|n| n.contains("Stack_"));
        let (mut asked, mut set) = (false, HashMap::<String, usize>::new());
        each(b, &mut |x| match x {
            X::Un("&", a) => asked |= on_stack(a) || matches!(&**a, X::Dot(a, _) | X::At(a, _) if on_stack(a)),
            X::Bin("=", a, _) if on_stack(a) => *set.entry(name(a).unwrap_or_default().into()).or_default() += 1,
            _ => {}
        });
        if asked && set.into_iter().any(|(v, n)| uses(b, &X::Name(v)) == n) {
            self.odd("a struct in pieces");
        }
    }

    /// a variable that's only another name for something that never changes
    fn copies(&mut self, b: &mut Vec<S>) {
        let mut set: HashMap<String, Vec<X>> = HashMap::new();
        let mut never = HashSet::new();
        each(b, &mut |x| match x {
            X::Bin("=", a, to) => {
                if let Some(n) = name(a) {
                    set.entry(n.into()).or_default().push((**to).clone());
                }
            }
            X::Un("&" | "++" | "--", a) | X::Post(a, _) => never.extend(name(a).map(String::from)),
            X::Bin(o, a, _) if power(o) == 1 => never.extend(name(a).map(String::from)),
            _ => {}
        });
        // n = list.Length never changes either, as long as list doesn't
        for (v, to) in &set {
            let [len @ X::Dot(list, l)] = &to[..] else { continue };
            let once = |n: &str| !never.contains(n) && set.get(n).map_or(0, |s| s.len()) == !self.given.contains(n) as usize;
            if l == "Length" && name(list).is_some_and(once) && once(v) && self.kinds.contains_key(v) {
                let me = X::Name(v.clone());
                lists(b, &mut |b| b.retain(|s| !matches!(s, S::Do(X::Bin("=", a, _)) if **a == me)));
                change(b, &mut |x| if *x == me { *x = len.clone() });
            }
        }
        for (v, to) in &set {
            let [first @ X::Name(of), rest @ ..] = &to[..] else { continue };
            // these are always the same thing, so it can also be set twice
            let one = ["cls_", "str_", "typ_", "gen_"].iter().any(|p| of.starts_with(p));
            if !rest.is_empty() && !(one && rest.iter().all(|x| x == first)) {
                continue;
            }
            let fixed = one || self.given.contains(of) && !set.contains_key(of) && !never.contains(of);
            if !fixed || never.contains(v) || !self.kinds.contains_key(v) || self.given.contains(v) {
                continue;
            }
            let (me, to) = (X::Name(v.clone()), X::Name(of.clone()));
            lists(b, &mut |b| b.retain(|s| !matches!(s, S::Do(X::Bin("=", a, x)) if **a == me && **x == to)));
            change(b, &mut |x| if *x == me { *x = to.clone() });
        }
    }

    /// room for a thing, and its constructor on it: `new Thing(..)`. nobody else runs a constructor on something this fresh
    fn news(&mut self, b: &mut Vec<S>) {
        let mut made = vec![];
        let mut filled_in = false;
        change(b, &mut |x| {
            // a list's class and how many
            let X::Call(f, args) = x else { return };
            if let ([X::Name(k), n, rest @ ..], true) = (&args[..], name(f).is_some_and(|f| !["m_", "same_", "generic_", "maker_"].iter().any(|p| f.starts_with(p)))) {
                if k.starts_with("arr_") && rest.iter().all(junk) && self.kind(n).is_none_or(|k| k == "int" || k == "uint") {
                    *x = X::Call(Box::new(X::Name(format!("new_{k}"))), vec![bare(n).clone()]);
                }
            }
        });
        change(b, &mut |x| if let X::Cast(k, a) = x {
            if matches!(&**a, X::Call(f, _) if name(f).and_then(|f| f.strip_prefix("new_arr_a")) == k.strip_prefix("A_").and_then(|k| k.strip_suffix('*'))) {
                *x = std::mem::replace(a, X::Num("0".into()));
            }
        });
        self.full_lists(b);
        self.new_structs(b);
        lists(b, &mut |b| {
            let mut i = 0;
            while i < b.len() {
                i += 1;
                let S::Do(X::Bin("=", v, room)) = &b[i - 1] else { continue };
                let room = if let X::Cast(_, a) = &**room { a } else { room };
                let X::Call(_, args) = &**room else { continue };
                let [X::Name(k), rest @ ..] = &args[..] else { continue };
                let filled = id(k, "typ_").and_then(|i| self.n.type_name(i));
                let (Some(k), true) = (id(k, "cls_").or(id(k, "typ_").filter(|_| filled.is_some())), helper(room) && rest.iter().all(junk) && name(v).is_some_and(|v| self.kinds.contains_key(v))) else { continue };
                let v = (**v).clone();
                // the first one who wants it
                let Some(at) = (i..b.len()).find(|j| uses(&b[*j..=*j], &v) > 0) else { continue };
                // its own constructor got copied in here, then its parent's is the one that gets called
                let up = |s: &S| matches!(s, S::Do(X::Call(f, args)) if args.first().is_some_and(|a| *as_it_is(a) == v) && who(self.n, f, args).is_some_and(|m| m.makes() && m.owner != k && args.len() == m.takes + 2));
                if let Some(mut now) = (at..b.len()).find(|j| up(&b[*j])).filter(|_| filled.is_none()) {
                    let mut new = b.clone();
                    if self.copied(&mut new, &mut now, &v, k) && uses(&new[i..now], &v) == 0 {
                        // that's all of what it does
                        let S::Do(X::Call(f, args)) = &new[now] else { continue };
                        let which = name(f).and_then(|f| id(f, "m_")).unwrap_or_default();
                        let whose = v.clone();
                        new[now] = S::Do(X::Bin("=", Box::new(v), Box::new(self.fresh(format!("new_in_{k}_{which}"), self.n.method(which).as_ref(), args[1..args.len() - 1].to_vec()))));
                        i -= 1;
                        new.remove(i);
                        *b = new;
                        // ghidra can still think it's just some object
                        made.extend(name(&whose).map(|v| (v.to_string(), k, true)));
                        continue;
                    }
                }
                let S::Do(X::Call(f, args)) = &b[at] else { continue };
                let Some(m) = who(self.n, f, args) else { continue };
                // a small constructor gets copied into whoever calls it, then only object's own one is left of it
                let copied = if filled.is_none() && m.owner != k && self.n.is_object(m.owner) { self.n.empty_new(k) } else { None };
                if !m.makes() || (if filled.is_some() { m.of != filled && !(m.of.is_none() && self.n.made_from(k, m.owner)) } else { m.of.is_some() || m.owner != k && copied.is_none() }) || args.len() != m.takes + 2 || (if let X::Cast(_, a) = &args[0] { a } else { &args[0] }) != &v || uses(&b[at..=at], &v) - args[1 + m.takes..].iter().filter(|x| **x == v).count() != 1 {
                    continue;
                }
                let new = self.fresh(if filled.is_some() { format!("new_typ_{k}") } else { format!("new_{k}") }, Some(&m), args[1..=m.takes].to_vec());
                filled_in |= filled.is_some();
                if let Some(empty) = copied {
                    made.extend(name(&v).map(|v| (v.to_string(), k, empty)));
                }
                b[at] = S::Do(X::Bin("=", Box::new(v), Box::new(new)));
                i -= 1;
                b.remove(i);
            }
        });
        // `x = new Thing(); throw x`, and the method it's in is only there for il2cpp
        let mut used: HashMap<String, usize> = HashMap::new();
        each(b, &mut |x| if let X::Name(n) = x { *used.entry(n.clone()).or_default() += 1 });
        lists(b, &mut |b| {
            let mut i = 0;
            while i < b.len() {
                let gone = match &b[i] {
                    S::Do(X::Call(_, args)) if stops(&b[i]) && args.len() == 2 => match (&args[1], i.checked_sub(1).map(|k| &b[k])) {
                        (X::Name(m), _) if m.starts_with("mth_") => Some(false),
                        (z, _) if zero(z) => Some(false),
                        (X::Name(v), Some(S::Do(X::Bin("=", to, m)))) if name(to) == Some(v) && name(bare_all(m)).is_some_and(|m| m.starts_with("mth_")) => Some(true),
                        _ => None,
                    },
                    _ => None,
                };
                if let (Some(_), S::Do(X::Call(_, args))) = (gone, &mut b[i]) {
                    args.truncate(1);
                }
                if gone == Some(true) {
                    i -= 1;
                    b.remove(i);
                }
                if let (true, Some(S::Do(X::Bin("=", v, new)))) = (stops(&b[i]), i.checked_sub(1).map(|k| &b[k])) {
                    let made = matches!(&**new, X::Call(f, _) if name(f).is_some_and(|f| f.starts_with("new_")));
                    let (v, new) = ((**v).clone(), (**new).clone());
                    if let (true, Some(2), S::Do(X::Call(_, args))) = (made, name(&v).and_then(|v| used.get(v)).copied(), &mut b[i]) {
                        if args.first().is_some_and(|a| *bare_all(a) == v) {
                            args[0] = new;
                            i -= 1;
                            b.remove(i);
                        }
                    }
                }
                i += 1;
            }
        });
        if filled_in {
            // now it's clear what those are
            self.better_kinds(b);
        }
        for (v, k, empty) in made {
            self.inside(b, &v, k);
            if !empty && !self.started(b, &v, k) {
                self.odd("a constructor that isn't where they go");
            }
        }
    }

    /// `new Thing(5)`
    fn fresh(&self, new: String, m: Option<&Method>, args: Vec<X>) -> X {
        if let Some(m) = m {
            let mut all = self.wants.borrow_mut();
            let old = all.entry((new.clone(), args.len())).or_insert_with(|| ways(m));
            for (i, old) in old.iter_mut().enumerate() {
                if m.kinds.get(i) != Some(&old.0) || m.ways.get(i).copied().flatten() != old.1 {
                    *old = Default::default();
                }
            }
        }
        X::Call(Box::new(X::Name(new)), args)
    }

    /// a struct's constructor gets told where to put it: `m(&v, 5)` is `v = new Thing(5)`
    fn new_structs(&self, b: &mut Vec<S>) {
        lists(b, &mut |b| {
            let mut i = 0;
            while i < b.len() {
                i += 1;
                let S::Do(X::Call(f, args)) = &b[i - 1] else { continue };
                let Some(X::Un("&", v)) = args.first() else { continue };
                let (v, k) = ((**v).clone(), name(v).and_then(|v| id(self.kinds.get(v)?, "T_")));
                let fits = |m: Method| m.makes() && m.of.is_none() && Some(m.owner) == k && self.n.is_struct(m.owner) && args.len() == m.takes + 2;
                if self.var(&v).is_none() || !who(self.n, f, args).is_some_and(fits) || uses(&b[i - 1..i], &v) != 1 {
                    continue;
                }
                let new = self.fresh(format!("new_{}", k.unwrap_or_default()), who(self.n, f, args).as_ref(), args[1..args.len() - 1].to_vec());
                b[i - 1] = S::Do(X::Bin("=", Box::new(v.clone()), Box::new(new)));
                // it's all 0 before that, nobody wrote that down
                while i > 1 && matches!(&b[i - 2], S::Do(X::Bin("=", to, x)) if zero(x) && matches!(&**to, X::Dot(a, _) if **a == v)) {
                    i -= 1;
                    b.remove(i - 1);
                }
            }
        });
    }

    /// `n = something(); m = this.b; v.a = n;`: nobody knows v yet, so what goes in there can go in before the m.
    /// and that n gets a name of its own when nobody reads it after that
    fn side_by_side(&mut self, b: &mut Vec<S>, me: &X) {
        let put = |s: &S| if let S::Do(X::Bin("=", to, x)) = s { matches!(&**to, X::Dot(a, _) if bare_all(a) == me).then(|| (**x).clone()) } else { None };
        // only from where it gets made
        let new = |s: &S| matches!(s, S::Do(X::Bin("=", a, x)) if **a == *me && matches!(&**x, X::Call(f, _) if name(f).is_some_and(|f| f.starts_with("new_"))));
        lists(b, &mut |b| {
            let Some(from) = b.iter().position(new) else { return };
            for i in from + 2..b.len() {
                let mut i = i;
                while let (Some(x), S::Do(X::Bin("=", w, e))) = (put(&b[i]).filter(|_| i > from + 1), &b[i - 1]) {
                    let past = self.var(w).is_some() && **w != *me && quiet(e) && uses(&b[i - 1..i], me) == 0 && uses(&[S::Do(x)], w) == 0;
                    if !past {
                        break;
                    }
                    b.swap(i - 1, i);
                    i -= 1;
                }
            }
        });
        for n in 0..16 {
            // the n-th `v = something(); me.a = v;`
            let mut find = |b: &mut Vec<S>, with: &mut dyn FnMut(&mut [S], &X)| {
                let mut at = 0;
                lists(b, &mut |b| {
                    for i in 1..b.len() {
                        let (S::Do(X::Bin("=", v, e)), Some(x)) = (&b[i - 1], put(&b[i])) else { continue };
                        if **v == x && !quiet(e) && self.var(v).is_some_and(|v| !self.given.contains(v)) && uses(&b[i - 1..i], v) == 1 {
                            if at == n {
                                with(&mut b[i - 1..=i], &x);
                            }
                            at += 1;
                        }
                    }
                });
                at > n
            };
            let gone = X::Text("nobody".into());
            let (mut other, mut v) = (b.clone(), None);
            if !find(&mut other, &mut |two, x| {
                v = name(x).map(String::from);
                two[0] = S::Do(X::Bin("=", Box::new(x.clone()), Box::new(gone.clone())));
                two[1] = S::Do(X::Num("0".into()));
            }) {
                break;
            }
            let Some(v) = v else { break };
            alive::forget(&mut other, &v, &|x| *x == gone);
            if uses(&other, &gone) > 0 || uses(b, &X::Name(v.clone())) == 2 {
                continue;
            }
            let own = (1..).map(|i| format!("{v}_own{i}")).find(|n| !self.kinds.contains_key(n)).unwrap_or_default();
            find(b, &mut |two, x| change(two, &mut |y| if y == x { *y = X::Name(own.clone()) }));
            if let Some(k) = self.kinds.get(&v).cloned() {
                self.kinds.insert(own, k);
            }
        }
    }

    /// `v = new Thing(); v.a = 5;` was `v = new Thing(5);` when that's what its constructor does
    fn started(&mut self, b: &mut Vec<S>, v: &str, k: u32) -> bool {
        let hows: Vec<&Starter> = self.n.starters(k).unwrap_or_default().iter().filter(|s| s.is_plain(self.n)).collect();
        let me = X::Name(v.into());
        let new = X::Call(Box::new(X::Name(format!("new_{k}"))), vec![]);
        let (mut good, mut all) = (0, 0);
        self.side_by_side(b, &me);
        let mut used: HashMap<String, usize> = HashMap::new();
        each(b, &mut |x| if let X::Name(n) = x { *used.entry(n.clone()).or_default() += 1 });
        lists(b, &mut |b| {
            let mut i = 0;
            while i < b.len() {
                i += 1;
                if !matches!(&b[i - 1], S::Do(X::Bin("=", a, x)) if **a == me && **x == new) {
                    continue;
                }
                all += 1;
                // what goes in which field, and where the lines for that end
                let (mut puts, mut at) = (vec![], i);
                while let Some(S::Do(X::Bin("=", to, x))) = b.get(at) {
                    let mut to = to;
                    at += 1;
                    // `n = something(); v.a = n;`
                    if name(to).is_some_and(|v| used.get(v) == Some(&2) && self.kinds.contains_key(v) && !self.given.contains(v)) {
                        match b.get(at) {
                            Some(S::Do(X::Bin("=", t, y))) if y == to => to = t,
                            _ => break,
                        }
                        at += 1;
                    }
                    match &**to {
                        X::Dot(a, g) if bare_all(a) == &me => puts.push((id(g, "f_"), (**x).clone(), at)),
                        _ => break,
                    }
                }
                let fits = |how: &&Starter| {
                    let puts = puts.get(..how.sets.len())?;
                    // it doesn't matter which field was first, as long as nothing gets called
                    let calm = how.sets.iter().all(|s| quiet(&s.1));
                    let (mut with, mut called) = (HashMap::new(), false);
                    for (i, (f, want)) in how.sets.iter().enumerate() {
                        let (_, x, _) = if calm { puts.iter().find(|p| p.0 == Some(*f))? } else { Some(&puts[i]).filter(|p| p.0 == Some(*f))? };
                        match how.takes.iter().find(|t| name(as_it_is(want)) == Some(t)) {
                            // now it gets worked out before that constructor calls anything
                            Some(_) if called && !matches!(bare_all(x), X::Num(_) | X::Name(_)) => return None,
                            Some(t) if quiet(x) && uses(&[S::Do(x.clone())], &me) == 0 => with.insert(t, x.clone()),
                            None if x == want => {
                                called |= !quiet(want);
                                None
                            }
                            _ => return None,
                        };
                    }
                    let args = how.takes.iter().map(|t| with.remove(t)).collect::<Option<Vec<X>>>()?;
                    Some((how.me, args, puts.last()?.2))
                };
                if let Some((m, args, at)) = hows.iter().filter_map(fits).max_by_key(|f| f.2) {
                    b[i - 1] = S::Do(X::Bin("=", Box::new(me.clone()), Box::new(self.fresh(format!("new_in_{k}_{m}"), self.n.method(m).as_ref(), args))));
                    b.drain(i..at);
                    good += 1;
                }
            }
        });
        all > 0 && good == all
    }

    /// ghidra thinks it's an object and says "8 bytes, 2 objects after this one". say which field that is
    fn inside(&mut self, b: &mut [S], v: &str, k: u32) {
        if !self.kinds.get(v).and_then(|k| id(k.strip_suffix('*')?, "T_")).is_some_and(|k| self.n.is_object(k)) {
            return;
        }
        let me = X::Name(v.into());
        // an object is 16 bytes
        let place = |x: &X| {
            let X::Dot(a, f) = x else { return None };
            let X::At(a, n) = &**a else { return None };
            let X::Num(n) = &**n else { return None };
            (**a == me).then_some(n.parse::<u32>().ok()?.checked_mul(16)? + match &f[..] {
                "klass" => 0,
                "monitor" => 8,
                _ => return None,
            })
        };
        let field = |at: u32, size: u32| self.n.field_at(k, at).filter(|f| f.1 == size).map(|f| X::Dot(Box::new(me.clone()), format!("f_{}", f.0)));
        change(b, &mut |x| {
            let new = match x {
                X::Dot(..) => place(x).and_then(|at| field(at, 8)),
                // *(undefined4 *)&v[1].klass  and  *(undefined4 *)((long)&v[1].klass + 4)
                X::Un("*", a) => match &**a {
                    X::Cast(to, a) => {
                        let size = match &to[..] {
                            "undefined1*" | "bool*" | "byte*" | "sbyte*" => 1,
                            "undefined2*" | "short*" | "ushort*" => 2,
                            "undefined4*" | "int*" | "uint*" | "float*" => 4,
                            "undefined8*" | "long*" | "ulong*" | "double*" => 8,
                            _ => return,
                        };
                        let (a, more) = match &**a {
                            X::Bin("+", a, n) => match (&**a, &**n) {
                                (X::Cast(_, a), X::Num(n)) => (a, n.parse::<u32>().ok()),
                                _ => return,
                            },
                            _ => (a, Some(0)),
                        };
                        let (X::Un("&", a), Some(more)) = (&**a, more) else { return };
                        place(a).and_then(|at| field(at.checked_add(more)?, size))
                    }
                    _ => None,
                },
                _ => None,
            };
            if let Some(new) = new {
                *x = new;
            }
        });
        let mut left = false;
        each(b, &mut |x| left |= matches!(x, X::At(a, _) if **a == me));
        if !left {
            self.kinds.insert(v.into(), format!("T_{k}*"));
        }
    }

    /// a constructor starts with another one: `: base(..)` or `: this(..)`. and with what its fields start with
    fn constructor(&mut self, b: &mut Vec<S>) -> (Option<(&'static str, Vec<X>, Ways)>, Vec<(u32, X)>) {
        let none = (None, vec![]);
        if !self.me.and_then(|m| self.n.method(m)).is_some_and(|m| m.makes()) {
            return none;
        }
        let other = |s: &S| {
            let S::Do(X::Call(f, args)) = s else { return None };
            let m = who(self.n, f, args).filter(|m| m.makes() && args.len() == m.takes + 2)?;
            let on = if let X::Cast(k, x) = &args[0] { (k.ends_with('*')).then_some(x)? } else { &args[0] };
            let mine = name(on) == Some("this") && (m.owner == self.class || self.n.comes_from(self.class, m.owner));
            mine.then(|| (m.owner, args[1..=m.takes].to_vec(), ways(&m)))
        };
        self.right_before(b, &|s| other(s).is_some());
        if let Some((mut at, (owner, ..))) = b.iter().enumerate().find_map(|(i, s)| Some((i, other(s)?))) {
            if let Some(up) = self.n.parent(self.class).filter(|_| owner != self.class) {
                if !self.uncopied(b, &mut at, &X::Name("this".into()), up) {
                    return none;
                }
            }
        }
        let Some((at, (owner, args, ways))) = b.iter().enumerate().find_map(|(i, s)| Some((i, other(s)?))) else { return none };
        let start = |s: &S| {
            let S::Do(X::Bin("=", to, x)) = s else { return None };
            let X::Dot(on, f) = &**to else { return None };
            // a part of a struct
            let (on, f, part) = match &**on {
                X::Dot(on, all) if name(on) == Some("this") => (on, all, Some(id(f, "f_")?)),
                _ => (on, f, None),
            };
            let f = id(f, "f_").filter(|f| name(on) == Some("this") && self.n.field(*f).is_some_and(|f| f.2 == self.class && !f.3))?;
            let mut own = false;
            each_x(x, &mut |x| own |= name(x).is_some_and(|n| self.kinds.contains_key(n)));
            let float = self.n.field(f).is_some_and(|f| f.1 == "f");
            (!own).then(|| (f, part, if float { half(x) } else { (**x).clone() }))
        };
        let mut all: Vec<(u32, X)> = vec![];
        let mut fine = true;
        for s in &b[..at] {
            let one = start(s);
            let fresh = one.as_ref().is_some_and(|o| all.iter().all(|a| a.0 != o.0));
            let same = one.as_ref().and_then(|o| all.iter_mut().find(|a| a.0 == o.0));
            match (one, same) {
                (Some((f, None, x)), _) if fresh => all.push((f, x)),
                // the rest of the same struct
                (Some((_, Some(p), x)), Some((_, X::Call(made, parts)))) if name(made) == Some(lists::MADE) && quiet(&x) => {
                    let p = X::Num(p.to_string());
                    fine &= !parts[1..].chunks(2).any(|c| c[0] == p);
                    parts.extend([p, x]);
                }
                (Some((f, Some(p), x)), _) if fresh => {
                    // everything that's not said is 0, it's a new thing
                    let kind = self.n.field(f).map(|f| f.1).filter(|k| k.starts_with('s'));
                    fine &= kind.is_some();
                    all.push((f, X::Call(Box::new(X::Name(lists::MADE.into())), vec![X::Text(kind.unwrap_or_default()), X::Num(p.to_string()), x])));
                }
                _ => fine = false,
            }
        }
        let starts = fine.then_some(all);
        match starts {
            Some(starts) if owner != self.class || at == 0 => {
                b.drain(..=at);
                let base = if owner == self.class { "this" } else { "base" };
                // everything does that one without being asked
                ((!args.is_empty() || base == "this").then_some((base, args, ways)), starts)
            }
            // what everything comes from does nothing in there, so it doesn't matter when
            _ if self.n.is_object(owner) => {
                b.remove(at);
                none
            }
            _ => none,
        }
    }

    /// line `at` should be `class`'s constructor on `me`. when it's the one of its parent (or the parent's parent..) then the ones
    /// in between got copied in here. true = now it is that one
    fn uncopied(&self, b: &mut Vec<S>, at: &mut usize, me: &X, class: u32) -> bool {
        loop {
            let owner = match &b[*at] {
                S::Do(X::Call(f, args)) if args.first().is_some_and(|a| as_it_is(a) == me) => who(self.n, f, args).filter(|m| m.makes() && args.len() == m.takes + 2),
                _ => None,
            };
            let Some(owner) = owner.map(|m| m.owner) else { return false };
            let mut ups = std::iter::successors(Some(class), |p| self.n.parent(*p)).take(32).take_while(|p| *p != owner).filter(|p| self.n.starters(*p).is_some()).peekable();
            if ups.peek().is_none() {
                return true;
            }
            if !ups.any(|p| self.copied(b, at, me, p)) {
                return false;
            }
        }
    }

    /// a constructor was so small that it got copied in here, line `at` is what it called. that turns into the call it was.
    /// false = there's none that does exactly this
    fn copied(&self, b: &mut Vec<S>, line: &mut usize, me: &X, class: u32) -> bool {
        let at = *line;
        let S::Do(X::Call(up, args)) = &b[at] else { return false };
        let mut found: Option<(&Starter, Vec<usize>, Vec<X>)> = None;
        'next: for how in self.n.starters(class).unwrap_or_default() {
            if how.up.1 != **up || how.up.2.len() + 2 != args.len() {
                continue;
            }
            let mut with: HashMap<&str, X> = HashMap::new();
            // one that calls something is fine too, when all that happens to it is that it gets handed on
            let is = |x: &X, t: &String| name(as_it_is(x)) == Some(t);
            let mut calls = how.up.2.iter().zip(&args[1..]).filter(|(_, x)| !quiet(x));
            let loud = match (calls.next(), calls.next()) {
                (Some((want, _)), None) => how.takes.iter().find(|t| is(want, t)).filter(|t| how.up.2.iter().filter(|x| is(x, t)).count() == 1 && how.sets.iter().all(|s| quiet(&s.1) && !is(&s.1, t))),
                _ => None,
            };
            let mut fits = |want: &X, x: &X| match how.takes.iter().find(|t| name(as_it_is(want)) == Some(t)) {
                Some(t) => (quiet(x) || loud == Some(t)) && as_it_is(with.entry(t).or_insert_with(|| x.clone())) == as_it_is(x),
                None => x == want,
            };
            if !how.up.2.iter().zip(&args[1..]).all(|(want, x)| fits(want, x)) {
                continue;
            }
            // what it does before and after that
            let mut gone = vec![];
            // simple values can be in between this one's own, the order of those doesn't matter
            let simple = |s: &S| matches!(s, S::Do(X::Bin("=", to, x)) if matches!(&**to, X::Dot(on, _) if as_it_is(on) == me) && matches!(as_it_is(x), X::Num(_) | X::Name(_) | X::Text(_)));
            let after = if how.sets.iter().all(|s| quiet(&s.1)) { b[at + 1..].iter().take_while(|s| simple(s)).count() } else { 0 }.max(how.sets.len() - how.first);
            for (i, (f, want)) in how.sets.iter().enumerate() {
                let is = |s: &S| if let S::Do(X::Bin("=", to, x)) = s { matches!(&**to, X::Dot(on, g) if as_it_is(on) == me && id(g, "f_") == Some(*f)).then(|| (**x).clone()) } else { None };
                // the ones after have to be right there, the ones before are in between what this one's own fields start with
                let all = if i < how.first { 0..at } else { at + 1..b.len().min(at + 1 + after) };
                let mut here = all.filter_map(|k| Some((k, is(&b[k])?)));
                let (Some((k, x)), None) = (here.next(), here.next()) else { continue 'next };
                if !fits(want, &x) {
                    continue 'next;
                }
                gone.push(k);
            }
            // nothing that calls something can trade places
            let loud = |k: &usize| !matches!(&b[*k], S::Do(X::Bin("=", _, x)) if quiet(x));
            let calls: Vec<usize> = gone.iter().copied().filter(loud).collect();
            if !calls.is_sorted() || calls.iter().any(|c| *c < at && (c + 1..at).any(|k| loud(&k) && !gone.contains(&k))) {
                continue;
            }
            let Some(new) = how.takes.iter().map(|t| with.get(&t[..]).cloned()).collect::<Option<Vec<X>>>() else { continue };
            // a few could do the same thing, then it's the one that does most of it
            if found.as_ref().is_none_or(|(old, ..)| (how.sets.len(), old.takes.len()) > (old.sets.len(), how.takes.len())) {
                found = Some((how, gone, new));
            }
        }
        let Some((how, mut gone, mut new)) = found else { return false };
        new.insert(0, me.clone());
        new.push(X::Num("0".into()));
        b[at] = S::Do(X::Call(Box::new(X::Name(format!("m_{}", how.me))), new));
        *line -= gone.iter().filter(|k| **k < at).count();
        gone.sort_unstable();
        for k in gone.into_iter().rev() {
            b.remove(k);
        }
        true
    }

    /// `v = new List(); this.a = v; v = new List(); this.b = v;` doesn't need the v. only looks at the first `at` lines
    fn handed_on(&self, b: &mut Vec<S>, at: &mut usize) {
        let mut i = 0;
        while i + 1 < *at {
            i += 1;
            let (S::Do(X::Bin("=", v, x)), S::Do(X::Bin("=", to, y))) = (&b[i - 1], &b[i]) else { continue };
            let next = b[i + 1..].iter().find(|s| uses(std::slice::from_ref(s), v) > 0);
            let gone = next.is_none_or(|s| matches!(s, S::Do(X::Bin("=", a, x)) if a == v && uses(&[S::Do((**x).clone())], v) == 0));
            if self.var(v).is_some_and(|v| !self.given.contains(v)) && matches!(&**to, X::Dot(a, _) if name(a) == Some("this") || matches!(&**a, X::Dot(a, _) if name(a) == Some("this"))) && uses(b, v) == 2 {
                let mut new = (to.clone(), y.clone());
                // `this.mask = something()`, for a struct with only one thing in it
                if let (X::Dot(all, f), X::Dot(from, g)) = (&**to, &**y) {
                    let one = self.var(v).and_then(|v| id(self.kinds.get(v)?, "T_")).and_then(|k| self.n.parts(k));
                    if f == g && from == v && one.is_some_and(|p| p.len() == 1 && id(f, "f_") == Some(p[0])) {
                        new = (all.clone(), v.clone());
                    }
                }
                if slip(&mut new.1, v, x) == Some(true) {
                    b[i] = S::Do(X::Bin("=", new.0, new.1));
                    b.remove(i - 1);
                    *at -= 1;
                    i = i.saturating_sub(2);
                    continue;
                }
            }
            if self.var(v).is_none_or(|v| self.given.contains(v)) || bare_all(y) != &**v || uses(&[S::Do((**to).clone())], v) > 0 || !gone || !b[..*at].iter().all(|s| matches!(s, S::Do(_))) {
                continue;
            }
            b[i] = S::Do(X::Bin("=", to.clone(), x.clone()));
            b.remove(i - 1);
            *at -= 1;
        }
    }

    /// `v = something; base(v);` is `base(something)`, nothing else can come before that one
    fn right_before(&self, b: &mut Vec<S>, is: &dyn Fn(&S) -> bool) {
        let Some(mut at) = b.iter().position(is) else { return };
        self.handed_on(b, &mut at);
        while at > 0 {
            if matches!(b[at - 1], S::If(..)) && !self.either(b, &mut at) {
                return;
            }
            let (v, x, once) = match &b[at - 1] {
                S::Do(X::Bin("=", v, x)) => ((**v).clone(), (**x).clone(), 0),
                // v += x, there it's only written down once
                S::Do(X::Bin(o, v, x)) if power(o) == 1 => {
                    let Some(o) = OPS.iter().find(|p| **p == &o[..o.len() - 1]) else { return };
                    ((**v).clone(), X::Bin(o, v.clone(), x.clone()), 1)
                }
                _ => return,
            };
            // what was in there before can be in the new one: `base(text ?? "nothing")`
            let old = uses(&b[..at - 1], &v) + uses(&[S::Do(x.clone())], &v);
            if self.var(&v).is_none() || uses(b, &v) + once != 2 + old {
                return;
            }
            let mut new = b[at].clone();
            let S::Do(X::Call(_, args)) = &mut new else { return };
            if in_order(args.iter_mut(), &v, &x) != Some(true) {
                return;
            }
            b[at] = new;
            b.remove(at - 1);
            at -= 1;
        }
    }

    /// `v = 1; if (c) { v = 2; }` is `v = c ? 2 : 1`. that's the line right before `at`
    fn either(&self, b: &mut Vec<S>, at: &mut usize) -> bool {
        let S::If(c, yes, no) = &b[*at - 1] else { return false };
        let one = |l: &[S]| {
            let mut l = l.to_vec();
            while l.len() > 1 {
                let (S::Do(X::Bin("=", v, x)), rest) = (l[l.len() - 2].clone(), l.len() - 1) else { return None };
                let S::Do(X::Bin("=", _, y)) = &mut l[rest] else { return None };
                if self.var(&v).is_none_or(|v| self.given.contains(v)) || uses(b, &v) != 2 || slip(y, &v, &x) != Some(true) {
                    return None;
                }
                l.remove(rest - 1);
            }
            match l.pop()? {
                S::Do(X::Bin("=", v, x)) if self.var(&v).is_some() => Some((*v, *x)),
                _ => None,
            }
        };
        let Some((v, x)) = one(yes) else { return false };
        let mut c = c.clone();
        let (mut x, mut other, mut from) = (x, v.clone(), *at - 1);
        if !no.is_empty() {
            match one(no) {
                Some((w, y)) if w == v => other = y,
                _ => return false,
            }
        } else if let Some(S::Do(X::Bin("=", w, y))) = from.checked_sub(1).map(|k| &b[k]).filter(|s| matches!(s, S::Do(X::Bin("=", w, _)) if **w == v)) {
            // what was in there before that
            if !matches!(bare_all(y), X::Num(_) | X::Text(_) | X::Name(_)) || uses(&[S::Do((**y).clone())], w) > 0 {
                return false;
            }
            other = (**y).clone();
            for x in [&mut c, &mut x] {
                change_x(x, &mut |x| if *x == v { *x = other.clone() });
            }
            from -= 1;
        } else if !self.var(&v).is_some_and(|v| self.given.contains(v)) {
            return false;
        }
        b.splice(from..*at, [S::Do(X::Bin("=", Box::new(v), Box::new(X::If(Box::new(c), Box::new(x), Box::new(other)))))]);
        *at = from + 1;
        true
    }

    /// `v = something; return v;` doesn't need the v
    fn once(&mut self, b: &mut Vec<S>) {
        let mut n: HashMap<String, usize> = HashMap::new();
        each(b, &mut |x| if let X::Name(v) = x { *n.entry(v.clone()).or_default() += 1 });
        lists(b, &mut |b| {
            let mut i = 0;
            while i + 1 < b.len() {
                let S::Do(X::Bin("=", v, val)) = &b[i] else {
                    i += 1;
                    continue;
                };
                let fits = name(v).is_some_and(|v| self.kinds.contains_key(v) && !self.given.contains(v) && n[v] == 2) && match &b[i + 1] {
                    S::Return(Some(x)) => x == &**v,
                    // the left side can't have anything in it that could change the value
                    S::Do(X::Bin("=", to, x)) => x == v && (matches!(&**to, X::Dot(a, _) if name(a).is_some()) || name(to).is_some()),
                    _ => false,
                };
                if !fits {
                    i += 1;
                    continue;
                }
                let val = (**val).clone();
                b.remove(i);
                match &mut b[i] {
                    S::Return(x) => *x = Some(val),
                    S::Do(X::Bin(_, _, x)) => **x = val,
                    _ => {}
                }
            }
        });
    }

    fn kind(&self, x: &X) -> Option<String> {
        Some(match x {
            X::Name(n) if n.starts_with("str_") => "STR*".into(),
            X::Name(n) => self.kinds.get(n)?.clone(),
            X::Cast(k, _) => k.clone(),
            X::Dot(a, f) => match id(f, "f_") {
                Some(i) => {
                    let of = self.kind(a);
                    let one = |p: &str| of.as_ref().and_then(|k| k.strip_prefix(p)?.strip_suffix('*')?.parse().ok());
                    let filled = one("G_").and_then(|at| self.n.field_in(at, i)).or_else(|| self.n.field_from(one("T_")? as u32, i));
                    c_kind(&filled.or_else(|| Some(self.n.field(i)?.1))?)?
                }
                None if f == "Length" || f == "Count" => "int".into(),
                None => return self.kind(a).filter(|_| false),
            },
            X::At(a, _) => {
                let X::Dot(a, items) = &**a else { return None };
                (items == "items").then_some(())?;
                c_kind(self.kind(a)?.strip_prefix("A_")?.strip_suffix('*')?)?
            }
            X::Call(f, args) => match name(f)? {
                "Math.Max" | "Math.Min" => args.iter().find_map(|a| self.kind(a).filter(|k| k == "float" || k == "double")).unwrap_or("int".into()),
                f if f.starts_with("box_") => c_kind("o")?,
                f if f.starts_with("isa_") => "bool".into(),
                f if f.starts_with("unbox_") => c_kind(&self.n.unboxed(id(f, "unbox_")?)?)?,
                f if f.starts_with("is_") => calls::wanted(args.get(1)?)?,
                f if f.starts_with("swap_") => if let X::Un("&", to) = args.first()? { self.kind(to)? } else { return None },
                f if f.starts_with("new_arr_a") => format!("A_{}*", &f[9..]),
                f if f.starts_with("full_arr_a") => format!("A_{}*", &f[10..]),
                "typeof" => c_kind(&who(self.n, args.get(1)?, &[])?.back)?,
                f if f.starts_with("new_typ_") => id(f, "new_typ_").and_then(|i| self.n.type_letter(i)).filter(|l| l.starts_with('g')).and_then(|l| c_kind(&l)).unwrap_or(format!("Y_{}*", &f[8..])),
                f if f.starts_with("new_") => format!("T_{}*", f[4..].trim_start_matches("in_")),
                _ => c_kind(&who(self.n, f, args)?.back)?,
            },
            X::Bin("+" | "-" | "*" | "&", a, b) => {
                let (a, b) = (self.kind(a), self.kind(b));
                match (a, b) {
                    (Some(a), Some(b)) if a == b => a,
                    (Some(a), None) | (None, Some(a)) => a,
                    _ => return None,
                }
            }
            X::Bin("==" | "!=" | "<" | ">" | "<=" | ">=" | "&&" | "||", ..) | X::Un("!", _) => "bool".into(),
            _ => return None,
        })
    }

    /// T_5 -> int, when that's what 5 is
    fn basic_name(&self, kind: &str) -> Option<String> {
        Some(match &self.short(id(kind, "T_")?)[..] {
            "Int32" => "int",
            "UInt32" => "uint",
            "Int64" => "long",
            "UInt64" => "ulong",
            "Int16" => "short",
            "UInt16" => "ushort",
            "Byte" => "byte",
            "SByte" => "sbyte",
            "Boolean" => "bool",
            "Char" => "char",
            "Single" => "float",
            "Double" => "double",
            _ => return None,
        }.into())
    }

    /// ghidra makes something a `long *` as soon as somebody looks at its class. when nobody does that anymore it's just what went in there
    fn longs(&mut self, b: &mut [S]) {
        let mut sets: HashMap<String, Vec<Option<String>>> = HashMap::new();
        let mut raw = HashSet::new();
        let (mut all, mut fine): (HashMap<String, usize>, HashMap<String, usize>) = Default::default();
        each(b, &mut |x| match x {
            X::Name(v) => *all.entry(v.clone()).or_default() += 1,
            X::Bin("=", a, to) if name(a).is_some() => {
                let v = name(a).unwrap().to_string();
                *fine.entry(v.clone()).or_default() += 1;
                let to = if let X::Cast(k, x) = &**to { if k == "long*" { x } else { to } } else { to };
                if !zero(to) {
                    sets.entry(v).or_default().push(self.kind(to));
                }
            }
            // is it null, or a different one? that's the same for every kind
            X::Bin("==" | "!=", a, z) => {
                for (a, z) in [(a, z), (z, a)] {
                    if zero(z) {
                        fine.extend(name(a).map(|v| (v.to_string(), fine.get(v).copied().unwrap_or(0) + 1)));
                    }
                }
            }
            X::Cast(k, a) if k.ends_with('*') && !["long*", "void*"].contains(&&k[..]) && !k.ends_with("**") && ["T_", "Y_", "G_", "A_", "STR*"].iter().any(|p| k.starts_with(p)) => {
                fine.extend(name(a).map(|v| (v.to_string(), fine.get(v).copied().unwrap_or(0) + 1)));
            }
            X::Un("&", a) => raw.extend(name(a).map(String::from)),
            _ => {}
        });
        let mut now = HashMap::new();
        for (v, k) in sets {
            let Some(Some(first)) = k.first() else { continue };
            let known = ["T_", "Y_", "G_", "A_", "STR*"].iter().any(|p| first.starts_with(p)) && first.ends_with('*') && !first.ends_with("**");
            if known && k.iter().all(|k| k.as_ref() == Some(first)) && self.kinds.get(&v).is_some_and(|k| k == "long*") && !self.given.contains(&v) && !raw.contains(&v) && all.get(&v) == fine.get(&v) {
                now.insert(v, first.clone());
            }
        }
        change(b, &mut |x| if let X::Bin("=", a, to) = x {
            if let (true, X::Cast(k, x)) = (name(a).is_some_and(|v| now.contains_key(v)), &mut **to) {
                if k == "long*" {
                    let x = std::mem::replace(&mut **x, X::Num("0".into()));
                    **to = x;
                }
            }
        });
        self.kinds.extend(now);
    }

    /// ghidra calls things uint or undefined8 when it can't tell. what goes in there says more
    fn better_kinds(&mut self, b: &[S]) {
        for _ in 0..3 {
            let mut set: HashMap<String, Vec<Option<String>>> = HashMap::new();
            let mut raw = HashSet::new();
            each(b, &mut |x| match x {
                X::Bin("=", a, to) => {
                    if let (Some(n), false) = (name(a), zero(to)) {
                        set.entry(n.into()).or_default().push(self.kind(to));
                    }
                }
                // these mean something else without a sign
                X::Cast(k, a) if k.contains("long") => raw.extend(name(a).map(String::from)),
                X::Bin("<" | ">" | "<=" | ">=" | "/" | "%" | ">>", a, b) => raw.extend([a, b].into_iter().filter_map(|x| name(x)).map(String::from)),
                _ => {}
            });
            for (v, all) in set {
                let Some(old) = self.kinds.get(&v) else { continue };
                let size = match &old[..] {
                    "uint" | "undefined4" => 4,
                    "undefined8" | "ulong" | "void*" => 8,
                    _ => continue,
                };
                let Some(Some(k)) = all.first() else { continue };
                let fits = match &k[..] {
                    "int" | "float" => size == 4,
                    "long" | "double" => size == 8,
                    k => size == 8 && k.ends_with('*') && k != "void*",
                };
                // its own old kind can be in there, from `x = x + 1`
                if fits && !raw.contains(&v) && all.iter().all(|x| x.as_ref() == Some(k)) {
                    self.kinds.insert(v, k.clone());
                }
            }
        }
    }

    /// iVar1 -> num. gives back what every one is called, and where it gets declared
    fn names(&mut self, b: &mut [S]) -> HashMap<String, String> {
        let mut seen = vec![];
        each(b, &mut |x| if let X::Name(n) = x {
            if self.kinds.contains_key(n) && !seen.contains(n) {
                seen.push(n.clone());
            }
        });
        let mut out = HashMap::new();
        if self.given.contains("this") {
            out.insert("this".into(), "this".into());
        }
        // all of them: one that's only in `base(x)` isn't in the lines anymore, and nothing else can have its name
        let mut given: Vec<&String> = self.given.iter().collect();
        given.sort_unstable();
        for v in given {
            if let Some((n, _)) = id(v, "p_").and_then(|i| self.n.param(i)) {
                self.taken.insert(n.clone());
                out.insert(v.clone(), n);
            }
        }
        // everybody calls these i, j and k
        let mut counts = HashSet::new();
        lists_ref(b, &mut |s| if let S::For(Some(X::Bin("=", v, _)), _, Some(_), _) = s {
            counts.extend(name(v).filter(|v| self.kinds.get(*v).is_some_and(|k| k == "int")).map(String::from));
        });
        for v in &seen {
            if out.contains_key(v) || odd_name(v) {
                continue;
            }
            if let Some(n) = ["i", "j", "k"].iter().find(|n| counts.contains(v) && !self.taken.contains(**n)) {
                self.taken.insert(n.to_string());
                out.insert(v.clone(), n.to_string());
                continue;
            }
            let start = match &self.kinds[v][..] {
                // it goes into some method, so that one's name for it fits
                _ if v.starts_with("p_") => id(v, "p_").and_then(|i| self.n.param(i)).map_or("num".into(), |p| p.0),
                _ if v.starts_with("walk_") && v.ends_with("Key") => "key".into(),
                _ if v.starts_with("walk_") && v.ends_with("Value") => "value".into(),
                "var" => "pair".into(),
                "bool" => "flag".into(),
                "float" | "double" => "value".into(),
                "wchar16" => "letter".into(),
                "STR*" => "text".into(),
                k if k.starts_with("A_") => "list".into(),
                k if k.starts_with("T_") => {
                    let n = id(k.trim_end_matches('*'), "T_").and_then(|i| self.n.class(i)).unwrap_or_default();
                    let n: String = n.chars().filter(|c| c.is_alphanumeric() || *c == '_').collect();
                    let mut c = n.chars();
                    c.next().map_or("thing".into(), |f| f.to_lowercase().collect::<String>() + c.as_str())
                }
                k if k.ends_with('*') => "thing".into(),
                _ => "num".to_string(),
            };
            let free = (1..).map(|i| if i == 1 { start.clone() } else { format!("{start}{i}") }).find(|n| !self.taken.contains(n) && !WORDS.contains(&&n[..])).unwrap();
            self.taken.insert(free.clone());
            out.insert(v.clone(), free);
        }
        out
    }

    fn odd(&mut self, why: &'static str) {
        self.odd.insert(why);
    }

    fn spell(&mut self, k: &str) -> String {
        let base = k.trim_end_matches('*');
        let s = match (base, k.len() - base.len()) {
            ("STR", 1) => Some("string".into()),
            ("var", 0) => Some("var".into()),
            ("void", 1) => Some("object".into()),
            ("longlong", 0) => Some("long".into()),
            ("ulonglong", 0) => Some("ulong".into()),
            ("wchar16", 0) => Some("char".into()),
            ("char", 0) => Some("sbyte".into()),
            ("uchar", 0) => Some("byte".into()),
            (_, 1) if base.starts_with("T_") => id(base, "T_").and_then(|i| self.n.class(i)),
            (_, 0) if base.starts_with("T_") => id(base, "T_").and_then(|i| self.n.class(i)),
            (_, 1) if base.starts_with("Y_") => id(base, "Y_").and_then(|i| self.n.type_name(i)),
            (_, 1) if base.starts_with("G_") => self.n.spell(&format!("g{}", &base[2..])),
            (_, 1) if base.starts_with("A_") => self.n.spell(&format!("a{}", &base[2..])),
            (_, 0) if BASE.contains(&base) && !base.starts_with("undefined") && !matches!(base, "code" | "void" | "STR") => Some(base.into()),
            _ => None,
        };
        s.unwrap_or_else(|| {
            self.odd("a type nobody knows");
            k.into()
        })
    }

    fn lines(&mut self, b: &[S], deep: usize, names: &HashMap<String, String>, out: &mut String) {
        let mut known = HashSet::new();
        self.block(b, deep, names, &mut known, out);
    }

    /// known = already declared
    fn block(&mut self, b: &[S], deep: usize, names: &HashMap<String, String>, known: &mut HashSet<String>, out: &mut String) {
        let pad = "    ".repeat(deep);
        // when a variable is only used in one line's inside, it can wait til then
        let mine: Vec<String> = names.keys().filter(|v| !self.given.contains(*v) && !known.contains(*v)).filter(|v| {
            let me = X::Name(v.to_string());
            let mut used = b.iter().filter(|s| uses(std::slice::from_ref(s), &me) > 0);
            match (used.next(), used.next()) {
                (Some(s), None) => !waits(s, &me),
                (Some(_), Some(_)) => true,
                _ => false,
            }
        }).cloned().collect();
        let mut first: Vec<(usize, String)> = mine.into_iter().map(|v| (b.iter().position(|s| uses(std::slice::from_ref(s), &X::Name(v.clone())) > 0).unwrap(), v)).collect();
        first.sort_by(|a, b| (a.0, &names[&a.1]).cmp(&(b.0, &names[&b.1])));
        let mut added = vec![];
        for (i, s) in b.iter().enumerate() {
            let mut lead = String::new();
            for (_, v) in first.iter().filter(|f| f.0 == i) {
                let kind = self.kinds[v].clone();
                let kind = self.spell(&kind);
                match s {
                    S::Do(X::Bin("=", a, to)) if name(a) == Some(v) && uses(&[S::Do((**to).clone())], a) == 0 => lead = kind + " ",
                    S::For(Some(X::Bin("=", a, _)), ..) if name(a) == Some(v) && b[i + 1..].iter().all(|s| uses(std::slice::from_ref(s), a) == 0) => lead = kind + " ",
                    _ => drop(writeln!(out, "{pad}{kind} {};", names[v])),
                }
                known.insert(v.clone());
                added.push(v.clone());
            }
            self.one(s, deep, &lead, names, known, out);
        }
        added.iter().for_each(|v| {
            known.remove(v);
        });
    }

    fn one(&mut self, s: &S, deep: usize, lead: &str, names: &HashMap<String, String>, known: &mut HashSet<String>, out: &mut String) {
        let pad = "    ".repeat(deep);
        let mut inside = |me: &mut Self, b: &[S], out: &mut String| me.block(b, deep + 1, names, known, out);
        match s {
            S::Do(X::Call(f, args)) if stops(s) => {
                let which = name(f).unwrap_or_default();
                let known = if which.starts_with("stop_null_") { Some("NullReferenceException") } else { which.starts_with("stop_range_").then_some("IndexOutOfRangeException") };
                if let Some(k) = known {
                    let _ = writeln!(out, "{pad}throw new {k}();");
                    return;
                }
                if let Some(x) = args.first().filter(|x| self.kind(x).and_then(|k| id(k.strip_suffix('*')?, "T_")).is_some_and(|k| self.n.is_error(k))) {
                    let x = self.x(x, 0, names);
                    let _ = writeln!(out, "{pad}throw {x};");
                    return;
                }
                self.odd("it stops with an error, no idea which one");
                let _ = writeln!(out, "{pad}throw new Exception();");
            }
            S::Do(x) => {
                let x = self.x(x, 0, names);
                let _ = writeln!(out, "{pad}{lead}{x};");
            }
            S::If(c, yes, no) => {
                let c = self.x(c, 0, names);
                let _ = writeln!(out, "{pad}if ({c}) {{");
                inside(self, yes, out);
                if let [S::If(..)] = &no[..] {
                    let mut rest = String::new();
                    self.one(&no[0], deep, "", names, known, &mut rest);
                    // a variable up there would need a line of its own, but those come from block()
                    let _ = write!(out, "{pad}}} else {}", rest.trim_start());
                    return;
                }
                if !no.is_empty() {
                    let _ = writeln!(out, "{pad}}} else {{");
                    inside(self, no, out);
                }
                let _ = writeln!(out, "{pad}}}");
            }
            S::While(c, b) => {
                let c = self.x(c, 0, names);
                let _ = writeln!(out, "{pad}while ({c}) {{");
                inside(self, b, out);
                let _ = writeln!(out, "{pad}}}");
            }
            S::Until(b, c) => {
                let _ = writeln!(out, "{pad}do {{");
                inside(self, b, out);
                let c = self.x(c, 0, names);
                let _ = writeln!(out, "{pad}}} while ({c});");
            }
            S::For(a, c, e, b) => {
                let mut part = |x: &Option<X>| x.as_ref().map_or(String::new(), |x| self.x(x, 0, names));
                let (a, c, e) = (part(a), part(c), part(e));
                let _ = writeln!(out, "{pad}for ({lead}{a}; {c}; {e}) {{");
                inside(self, b, out);
                let _ = writeln!(out, "{pad}}}");
            }
            S::Each(v, l, b) => {
                let me = name(v).unwrap_or("?").to_string();
                let kind = self.kinds.get(&me).cloned().unwrap_or_default();
                let l = walks::list(l);
                let (kind, l) = (self.spell(&kind), self.x(l, 13, names));
                let _ = writeln!(out, "{pad}foreach ({kind} {} in {l}) {{", names.get(&me).unwrap_or(&me));
                let mut known = known.clone();
                known.insert(me);
                self.block(b, deep + 1, names, &mut known, out);
                let _ = writeln!(out, "{pad}}}");
            }
            S::Switch(c, b) => {
                let c = self.x(c, 0, names);
                let _ = writeln!(out, "{pad}switch ({c}) {{");
                inside(self, b, out);
                let _ = writeln!(out, "{pad}}}");
            }
            S::Case(Some(c)) => {
                let c = self.x(c, 0, names);
                let _ = writeln!(out, "{pad}case {c}:");
            }
            S::Case(None) => drop(writeln!(out, "{pad}default:")),
            S::Return(None) => drop(writeln!(out, "{pad}return;")),
            S::Return(Some(x)) => {
                let float = self.me.and_then(|m| self.n.method(m)).is_some_and(|m| m.back == "f");
                let x = if float { self.x(&half(x), 0, names) } else { self.x(x, 0, names) };
                let _ = writeln!(out, "{pad}return {x};");
            }
            S::Goto(l) => {
                self.odd("jumps that were loops or ifs once");
                let _ = writeln!(out, "{pad}goto {l};");
            }
            S::Label(l) => drop(writeln!(out, "{}{l}:", "    ".repeat(deep.saturating_sub(1)))),
            S::Break => drop(writeln!(out, "{pad}break;")),
            S::Continue => drop(writeln!(out, "{pad}continue;")),
        }
    }

    fn list(&mut self, all: &[X], names: &HashMap<String, String>) -> String {
        all.iter().map(|x| self.x(x, 1, names)).collect::<Vec<_>>().join(", ")
    }

    /// Int32 is int
    fn basic(&self, class: u32) -> Option<&'static str> {
        if !self.n.is_plain(class) {
            return None;
        }
        Some(match &self.short(class)[..] {
            "Int32" => "int",
            "UInt32" => "uint",
            "Int64" => "long",
            "UInt64" => "ulong",
            "Int16" => "short",
            "UInt16" => "ushort",
            "Byte" => "byte",
            "SByte" => "sbyte",
            "Boolean" => "bool",
            "Single" => "float",
            "Double" => "double",
            // ghidra's own `char` is a byte
            "Char" => "wchar16",
            _ => return None,
        })
    }

    /// an int with something called on it is a struct with one field to il2cpp: `n.m_value = 5; n.ToString()`
    fn boxed_numbers(&mut self, b: &mut [S]) {
        let all: Vec<(String, &str)> = self.kinds.iter().filter_map(|(v, k)| Some((v.clone(), self.basic(id(k, "T_")?)?))).collect();
        for (v, k) in all {
            let me = X::Name(v.clone());
            let is = |x: &X| matches!(x, X::Dot(a, f) if **a == me && id(f, "f_").is_some());
            change(b, &mut |x| match x {
                X::Bin("=", a, to) if k == "wchar16" && is(a) => if let X::Num(n) = &**to {
                    if let Some(c) = count(n).and_then(|n| char::from_u32(n as u32)) {
                        **to = X::Text(match c {
                            '\'' | '\\' => format!("'\\{c}'"),
                            '\0' => "'\\0'".into(),
                            ' '..='~' => format!("'{c}'"),
                            c => format!("'\\u{:04x}'", c as u32),
                        });
                    }
                },
                _ => {}
            });
            change(b, &mut |x| if is(x) { *x = me.clone() });
            self.kinds.insert(v, k.into());
        }
    }

    /// a variable, a field or something in an array: what a ref can be to
    fn is_place(&self, x: &X) -> bool {
        match x {
            X::Name(n) => n != "this" && self.kinds.contains_key(n),
            X::Dot(_, f) => id(f, "f_").is_some_and(|f| !self.n.is_propertys(f)),
            X::At(..) => self.kind(x).is_some(),
            _ => false,
        }
    }

    fn find_refs(&mut self, b: &[S]) {
        let all: Vec<String> = self.given.iter().filter(|v| id(v, "p_").and_then(|p| self.n.way(p)).is_some_and(|w| w != "?")).cloned().collect();
        for v in all {
            let me = X::Name(v.clone());
            // what's in there, a part of it, or handing it on. anything else is about where it is, c# has no word for that
            let (mut good, mut set) = (0, false);
            each(b, &mut |x| match x {
                X::Dot(a, _) | X::Un("*", a) if **a == me => good += 1,
                X::Call(_, args) => good += args.iter().filter(|a| **a == me).count(),
                X::Bin(o, a, _) if power(o) == 1 && **a == me => set = true,
                _ => {}
            });
            if !set && good == uses(b, &me) {
                self.refs.insert(v);
            } else {
                self.odd("memory it reads without saying what's there");
            }
        }
    }

    /// (what kind, how), when it's one of the method's own refs
    fn given_as(&self, v: &str) -> Option<(String, &'static str)> {
        let p = id(v, "p_").filter(|_| self.refs.contains(v))?;
        // the compiler makes some without a name
        self.n.param(p).filter(|p| !p.0.is_empty()).and_then(|(_, k)| Some((k, self.n.way(p)?)))
    }

    /// `&x` is `ref x` when the method wants one, and x is exactly that kind
    fn as_ref(&mut self, x: &X, letter: &str, way: Option<&'static str>, names: &HashMap<String, String>) -> X {
        let of = letter.strip_prefix('p').unwrap_or("");
        let is = |me: &Self, x: &X, letter: &str| me.is_place(x) && me.kind(x).is_some_and(|k| {
            c_kind(letter).is_some_and(|c| c == k || id(&k, "T_").and_then(|k| me.basic(k)) == Some(&c))
        });
        match (x, way) {
            (X::Un("&", a), Some(way)) if way != "?" && is(self, a, of) => X::Text(format!("{way} {}", self.x(a, 13, names))),
            // a big struct goes by where it is, and it's a copy nobody looks at after
            (X::Un("&", a), None) if letter.starts_with('s') && matches!(&**a, X::Name(_)) && is(self, a, letter) => (**a).clone(),
            (X::Name(v), Some(way)) if self.given_as(v).is_some_and(|(k, had)| k == letter && (had != "in" || way == "in")) => X::Text(format!("{way} {}", self.x(x, 13, names))),
            (_, Some(_)) => {
                self.odd("memory it reads without saying what's there");
                x.clone()
            }
            _ => x.clone(),
        }
    }

    /// what goes into a method, the way c# writes that
    fn handed(&mut self, args: &[X], ways: &Ways, names: &HashMap<String, String>) -> Vec<X> {
        args.iter().enumerate().map(|(i, x)| match ways.get(i) {
            Some((k, None)) if k == "f" => half(x),
            Some((k, way)) => self.as_ref(x, k, *way, names),
            _ => x.clone(),
        }).collect()
    }

    /// `this.name` only when there's something else with that name around
    fn mine(&self, n: String) -> String {
        if self.taken.contains(&n) { format!("this.{n}") } else { n }
    }

    /// a method nobody calls yet
    fn method_name(&mut self, of: &X, m: &X, names: &HashMap<String, String>) -> Option<String> {
        let m = name(bare_all(m))?;
        let m = id(m, "mth_").and_then(|i| self.n.method(i)).or_else(|| Some(self.n.generic(id(m, "gen_")?)?.0))?;
        let to = match of {
            of if m.fixed => {
                zero(of).then_some(())?;
                if m.owner == self.class && m.of.is_none() { String::new() } else { m.of.clone().unwrap_or_else(|| self.short(m.owner)) + "." }
            }
            of if name(bare_all(of)) == Some("this") => String::new(),
            of if zero(of) => return None,
            of => self.x(of, 14, names) + ".",
        };
        Some(to + &m.name)
    }

    fn short(&self, class: u32) -> String {
        self.n.class(class).unwrap_or_else(|| "?".into())
    }

    /// outer = how strong what's around it is, so it knows if it needs ( )
    fn x(&mut self, x: &X, outer: u8, names: &HashMap<String, String>) -> String {
        const TOP: u8 = 14;
        let whole = x;
        match x {
            X::Name(n) => {
                if let Some(n) = names.get(n) {
                    return n.clone();
                }
                if let Some(t) = id(n, "str_").and_then(|i| self.n.text(i)) {
                    return quote(&t);
                }
                if let Some(t) = id(n, "typ_").and_then(|i| self.n.type_name(i)) {
                    self.odd("il2cpp's own calls");
                    return format!("typeof({t})");
                }
                if let Some(c) = id(n, "cls_") {
                    self.odd("il2cpp's own calls");
                    return format!("typeof({})", self.short(c));
                }
                match &n[..] {
                    "INFINITY" => return "float.PositiveInfinity".into(),
                    "NAN" => return "float.NaN".into(),
                    "default" => return n.clone(),
                    _ => {}
                }
                if !matches!(&n[..], "true" | "false" | "Math.Max" | "Math.Min" | "Mathf.Sqrt" | "Mathf.Abs") {
                    self.odd(if n.starts_with("func_0x") || n.starts_with("FUN_") || n == "method" { "il2cpp's own calls" } else { "leftovers from the machine code" });
                }
                n.clone()
            }
            X::Num(n) => number(n),
            X::Text(s) => s.clone(),
            // the whole thing the method is on, or got as a ref
            X::Un("*", a) if matches!(&**a, X::Name(n) if n == "this" && self.n.is_struct(self.class) || self.given_as(n).is_some()) => self.x(a, outer, names),
            X::Un(o, a) => {
                if matches!(*o, "*" | "&") {
                    self.odd("memory it reads without saying what's there");
                }
                let a = self.x(a, 13, names);
                let s = if a.starts_with(*o) { format!("{o}({a})") } else { format!("{o}{a}") };
                if outer > 13 { format!("({s})") } else { s }
            }
            X::Post(a, o) => format!("{}{o}", self.x(a, TOP, names)),
            X::Bin(o, a, b) => {
                let p = power(o);
                // null, not 0
                let null = |me: &Self, x: &X, other: &X| zero(x) && me.kind(other).is_some_and(|k| k.ends_with('*'));
                let (an, bn) = (null(self, a, b), null(self, b, a));
                // 1.5 is a double in c#
                let of = |me: &Self, x: &X, other: &X| if matches!(x, X::Num(_)) && me.kind(other).as_deref() == Some("float") { half(x) } else { x.clone() };
                let (a, b) = (&of(self, a, b), &of(self, b, a));
                let sa = if an { "null".into() } else { self.x(a, if p == 1 { 2 } else { p }, names) };
                let sb = if bn { "null".into() } else { self.x(b, if p == 1 { 1 } else { p + 1 }, names) };
                if *o == ",," {
                    self.odd("leftovers from the machine code");
                }
                let s = if o.starts_with(',') { format!("{sa}, {sb}") } else { format!("{sa} {o} {sb}") };
                if p < outer { format!("({s})") } else { s }
            }
            X::If(c, a, b) => {
                let s = format!("{} ? {} : {}", self.x(c, 3, names), self.x(a, 2, names), self.x(b, 2, names));
                if outer > 2 { format!("({s})") } else { s }
            }
            X::Cast(k, a) => {
                if zero(a) && k.ends_with('*') {
                    return "null".into();
                }
                if k.ends_with('*') && self.kind(a).is_none_or(|x| !x.ends_with('*')) {
                    self.odd("memory it reads without saying what's there");
                }
                let s = format!("({}){}", self.spell(k), self.x(a, 13, names));
                if outer > 13 { format!("({s})") } else { s }
            }
            X::At(a, i) => {
                let a = match &**a {
                    X::Dot(a, items) if items == "items" => a,
                    a => a,
                };
                // an index is an int, ghidra likes to say so
                let i = match &**i {
                    X::Cast(k, i) if matches!(&k[..], "int" | "long" | "ulong" | "uint") && !matches!(&**i, X::Bin(..)) => i,
                    i => i,
                };
                format!("{}[{}]", self.x(a, TOP, names), self.x(i, 0, names))
            }
            X::Dot(a, f) => {
                let Some((n, _, owner, fixed)) = id(f, "f_").and_then(|i| self.n.field(i)) else {
                    // the key and the value of a pair
                    let pair = self.kind(a).as_deref() == Some("var");
                    if f != "Length" && f != "Count" && !pair {
                        self.odd("leftovers from the machine code");
                    }
                    return format!("{}.{f}", self.x(a, TOP, names));
                };
                if fixed {
                    // cls_3->statics->f_7
                    if let X::Dot(k, s) = &**a {
                        if s == "statics" && name(k) == Some(&format!("cls_{owner}")) {
                            return if owner == self.class { n } else { format!("{}.{n}", self.short(owner)) };
                        }
                    }
                    self.odd("leftovers from the machine code");
                }
                // the number inside of an int is the int
                if !fixed && name(a) != Some("this") && self.basic(owner).is_some() && self.kind(a).is_some_and(|k| k == format!("T_{owner}")) {
                    return self.x(a, outer, names);
                }
                if self.n.list().is_some_and(|l| l.iter().any(|i| id(f, "f_") == Some(*i))) {
                    self.odd("the inside of a list");
                }
                if name(a) == Some("this") {
                    return self.mine(n);
                }
                format!("{}.{n}", self.x(a, TOP, names))
            }
            X::Call(f, args) => {
                match (name(f), &args[..]) {
                    (Some(lists::ADD), [l, v, ..]) => return format!("{}.Add({})", self.x(l, TOP, names), self.x(v, 0, names)),
                    (Some(lists::MADE), [X::Text(k), all @ ..]) => {
                        let k = self.n.spell(k).unwrap_or_else(|| {
                            self.odd("a type nobody knows");
                            "?".into()
                        });
                        let all: Vec<String> = all.chunks(2).map(|p| {
                            let id = if let X::Num(f) = &p[0] { f.parse().ok() } else { None };
                            let f = id.and_then(|f| self.n.field(f));
                            if !id.zip(f.as_ref()).is_some_and(|(id, f)| f.2 == self.class || self.n.is_public(id)) {
                                self.odd("a struct in pieces");
                            }
                            let v = if f.as_ref().is_some_and(|f| f.1 == "f") { half(&p[1]) } else { p[1].clone() };
                            format!("{} = {}", f.map_or("?".into(), |f| f.0), self.x(&v, 1, names))
                        }).collect();
                        return format!("new {k} {{ {} }}", all.join(", "));
                    }
                    (Some(of @ ("Math.Min" | "Math.Max")), [a, b]) if self.kind(whole).as_deref() == Some("float") => return format!("{of}({}, {})", self.x(&half(a), 0, names), self.x(&half(b), 0, names)),
                    (Some(lists::CLEAR), [l, ..]) => return format!("{}.Clear()", self.x(l, TOP, names)),
                    _ => {}
                }
                if let Some(s) = name(f).and_then(|f| f.strip_prefix("full_arr_a")).and_then(|of| self.full_list(of, args)) {
                    return s;
                }
                if let (Some("typeof"), Some(t)) = (name(f), args.first().and_then(|of| self.type_of(of))) {
                    return t;
                }
                if let Some(new) = name(f).and_then(|f| f.strip_prefix("new_in_").and_then(|f| Some(f.split_once('_')?.0)).or(f.strip_prefix("new_"))) {
                    let made;
                    let mut args = args;
                    // new Action(this, Method) is new Action(this.Method)
                    if let ([of, m], true) = (&args[..], self.n.is_delegate(new)) {
                        if let Some(m) = self.method_name(of, m, names) {
                            made = vec![X::Text(m)];
                            args = &made;
                        }
                    }
                    let handed;
                    let ways = name(f).and_then(|f| self.wants.borrow().get(&(f.to_string(), args.len())).cloned());
                    if let Some(ways) = ways {
                        handed = self.handed(args, &ways, names);
                        args = &handed;
                    }
                    if let Some(t) = id(new, "typ_").and_then(|i| self.n.type_name(i)) {
                        return format!("new {t}({})", self.list(args, names));
                    }
                    let Some(of) = new.strip_prefix("arr_a") else {
                        let class = new.parse().map_or("?".into(), |c| self.short(c));
                        return format!("new {class}({})", self.list(args, names));
                    };
                    // int[][] with 5 of them is int[5][]
                    let deep = of.len() - of.trim_start_matches('a').len();
                    let Some(kind) = self.n.spell(&of[deep..]) else {
                        self.odd("a type nobody knows");
                        return format!("{}({})", self.x(f, TOP, names), self.list(args, names));
                    };
                    return format!("new {kind}[{}]{}", self.list(args, names), "[]".repeat(deep));
                }
                if let (Some([x, k, ..]), Some(kind)) = (calls::own_call(whole, "is_"), args.get(1).and_then(calls::wanted)) {
                    let _ = k;
                    let s = format!("{} as {}", self.x(x, 9, names), self.spell(&kind));
                    return if outer > 8 { format!("({s})") } else { s };
                }
                if let (Some(k), [v]) = (name(f).and_then(|f| id(f, "isa_")), &args[..]) {
                    let kind = format!("T_{k}");
                    let s = format!("{} is {}", self.x(v, 9, names), self.basic_name(&kind).unwrap_or_else(|| self.spell(&kind)));
                    return if outer > 8 { format!("({s})") } else { s };
                }
                if let (Some(k), [v]) = (name(f).and_then(|f| id(f, "unbox_")), &args[..]) {
                    let kind = format!("T_{k}");
                    let v = self.x(v, 13, names);
                    let s = match self.basic_name(&kind) {
                        // it stays in something that's a ushort in here
                        Some(b) if b == "char" => format!("(char){v}"),
                        Some(b) => format!("({b}){v}"),
                        // what's in an enum is a number
                        None if self.n.is_plain(k) => format!("({})({}){v}", self.kind(whole).unwrap_or_default(), self.spell(&kind)),
                        None => format!("({}){v}", self.spell(&kind)),
                    };
                    return if outer > 13 { format!("({s})") } else { s };
                }
                if let Some([k, v]) = calls::own_call(whole, "box_") {
                    if !matches!(v, X::Un("&", _)) {
                        let kind = calls::wanted(k).unwrap_or_default().replace('*', "");
                        let kind = self.basic_name(&kind).unwrap_or(kind);
                        let v = if self.kind(v).as_ref() == Some(&kind) { self.x(v, 13, names) } else { format!("({}){}", self.spell(&kind), self.x(v, 13, names)) };
                        return if outer > 13 { format!("((object){v})") } else { format!("(object){v}") };
                    }
                }
                if let Some([X::Un("&", to), new, old]) = calls::own_call(whole, "swap_") {
                    if matches!(&**to, X::Dot(_, f) if id(f, "f_").is_some()) {
                        return format!("Interlocked.CompareExchange(ref {}, {}, {})", self.x(to, 0, names), self.x(new, 0, names), self.x(old, 0, names));
                    }
                }
                let m = who(self.n, f, args);
                let Some(m) = m else {
                    if name(f).is_some_and(|n| n.starts_with("same_")) {
                        self.odd("calls to code that a few methods share");
                    }
                    return format!("{}({})", self.x(f, TOP, names), self.list(args, names));
                };
                // the last one is always il2cpp's
                if m.makes() {
                    self.odd("a constructor that isn't where they go");
                }
                if args.len() != m.takes + !m.fixed as usize + 1 {
                    self.odd("calls where it can't tell what goes in");
                    return format!("{}.{}({})", m.of.clone().unwrap_or_else(|| self.short(m.owner)), m.name, self.list(args, names));
                }
                let args = &args[..args.len() - 1];
                let (of, args) = if m.fixed { (None, args) } else { (args.first(), &args[1.min(args.len())..]) };
                let args = &self.handed(args, &ways(&m), names)[..];
                let to = match of {
                    None if m.of.is_some() => m.of.clone().unwrap_or_default() + ".",
                    None if m.owner == self.class => String::new(),
                    None => self.short(m.owner) + ".",
                    Some(X::Name(n)) if n == "this" => String::new(),
                    // c# hands over where a struct is by itself
                    Some(X::Un("&", x)) if m.of.is_none() && self.is_place(x) && self.kind(x).is_some_and(|k| k == format!("T_{}", m.owner) || self.basic(m.owner) == Some(&k)) => self.x(x, TOP, names) + ".",
                    // il2cpp hands over where an int is
                    Some(X::Cast(k, a)) if m.of.is_none() && *k == format!("T_{}*", m.owner) && matches!(&**a, X::Un("&", x) if self.is_place(x) && self.kind(x).is_some() && self.kind(x).as_deref() == self.basic(m.owner)) => match &**a {
                        X::Un(_, x) => self.x(x, TOP, names) + ".",
                        _ => String::new(),
                    },
                    // everything its parents can do, it can do too
                    Some(X::Cast(k, x)) if id(k.trim_end_matches('*'), "T_") == Some(m.owner) && self.kind(x).and_then(|k| id(k.strip_suffix('*')?, "T_")).is_some_and(|k| self.n.comes_from(k, m.owner)) => match name(x) {
                        // it would run its own one otherwise
                        Some("this") => if m.open { "base.".into() } else { String::new() },
                        _ => self.x(x, TOP, names) + ".",
                    },
                    Some(x) => self.x(x, TOP, names) + ".",
                };
                if name(f).is_some_and(|f| f.starts_with("inv_")) {
                    return format!("{}({})", to.trim_end_matches('.'), self.list(args, names));
                }
                if let (Some((e, off)), [v]) = (&m.event, args) {
                    let e = if to.is_empty() { self.mine(e.clone()) } else { format!("{to}{e}") };
                    let s = format!("{e} {} {}", if *off { "-=" } else { "+=" }, self.x(v, 1, names));
                    return if outer > 0 { format!("({s})") } else { s };
                }
                match (&m.prop, args) {
                    (Some((p, false)), []) if to.is_empty() => self.mine(p.clone()),
                    (Some((p, false)), []) => format!("{to}{p}"),
                    (Some((p, true)), [v]) => {
                        let p = if to.is_empty() { self.mine(p.clone()) } else { format!("{to}{p}") };
                        let s = format!("{p} = {}", self.x(v, 1, names));
                        if outer > 0 { format!("({s})") } else { s }
                    }
                    // one that takes something is `this[..]`
                    (Some((_, false)), [_, ..]) => format!("{}[{}]", if to.is_empty() { "this" } else { to.trim_end_matches('.') }, self.list(args, names)),
                    (Some((_, true)), [i @ .., v]) => {
                        let s = format!("{}[{}] = {}", if to.is_empty() { "this" } else { to.trim_end_matches('.') }, self.list(i, names), self.x(v, 1, names));
                        if outer > 0 { format!("({s})") } else { s }
                    }
                    _ => format!("{to}{}({})", m.name, self.list(args, names)),
                }
            }
        }
    }
}

/// `if (x != null) { all of it } throw` is `if (x == null) throw; all of it; throw`, and that can have another one in it.
/// any = also when it could get out of `all of it` at the end
fn turned(b: &mut Vec<S>, any: bool) {
    // how long a list is, that's never half a number
    let long = |x: &X| matches!(bare(x), X::Dot(_, l) if l == "Length");
    let other = |c: &X| match c {
        X::Bin("!=", x, z) if zero(z) => Some(X::Bin("==", x.clone(), z.clone())),
        X::Bin("<", a, l) if long(l) => Some(X::Bin(">=", a.clone(), l.clone())),
        X::Bin(">", l, a) if long(l) => Some(X::Bin("<=", l.clone(), a.clone())),
        _ => None,
    };
    while let [.., S::If(c, yes, no), end] = &b[..] {
        let over = matches!(yes.last(), Some(S::Return(_) | S::Goto(_) | S::Break | S::Continue)) || yes.last().is_some_and(stops);
        let Some(c) = other(c) else { break };
        if !stops(end) || !no.is_empty() || !any && !matches!(yes.last(), Some(S::Return(_))) {
            break;
        }
        let (Some(end), Some(S::If(_, yes, _))) = (b.pop(), b.pop()) else { return };
        b.push(S::If(c, vec![end.clone()], vec![]));
        b.extend(yes);
        if over {
            break;
        }
        b.push(end);
    }
}

/// is this the error c# would stop with? `if (x == null) throw new Thing()` is one somebody wrote
fn by_itself(c: &X, s: &S) -> bool {
    let S::Do(X::Call(f, args)) = s else { return false };
    let Some(f) = name(f).and_then(|f| f.strip_prefix("stop_")) else { return false };
    let null = matches!(c, X::Bin("==", _, z) if zero(z)) && !matches!(c, X::Bin(_, n, _) if matches!(bare(n), X::Dot(_, l) if l == "Length"));
    if null { f.starts_with("null_") || !f.starts_with("range_") && args.is_empty() } else { f.starts_with("range_") || !f.starts_with("null_") && args.is_empty() }
}

/// c# checks these by itself, but only drop the check when what's behind it really uses the thing
fn unasked(n: &dyn Names, b: &mut Vec<S>) {
    let mut i = 0;
    while i < b.len() {
        let gone = match &b[i] {
            S::If(c, yes, no) if yes.len() == 1 && no.is_empty() && by_itself(c, &yes[0]) => implied(n, c, &b[i + 1..]),
            _ => false,
        };
        if gone { drop(b.remove(i)) } else { i += 1 }
    }
}

/// asking this changes nothing
fn quiet(x: &X) -> bool {
    let mut fine = true;
    each_x(x, &mut |x| fine &= !matches!(x, X::Call(..) | X::Un("++" | "--", _) | X::Post(..)) && !matches!(x, X::Bin(o, ..) if power(o) == 1));
    fine
}

/// puts `x` where `v` is. only when nothing that matters happens before that: Some(false) = v isn't in there, None = something does
fn slip(y: &mut X, v: &X, x: &X) -> Option<bool> {
    if y == v {
        *y = x.clone();
        return Some(true);
    }
    // a call could change what's in memory
    let look = |done: bool| if done || quiet(x) { Some(done) } else { None };
    match y {
        X::Num(_) | X::Text(_) | X::Name(_) => Some(false),
        X::Cast(_, a) | X::Un("-" | "!" | "~", a) => slip(a, v, x),
        X::Un("*", a) | X::Dot(a, _) => look(slip(a, v, x)?),
        X::At(a, b) => look(in_order([&mut **a, &mut **b].into_iter(), v, x)?),
        // the rest of those doesn't always happen
        X::Bin("&&" | "||", a, _) | X::If(a, ..) => slip(a, v, x)?.then_some(true),
        X::Bin(o, a, b) if power(o) != 1 => in_order([&mut **a, &mut **b].into_iter(), v, x),
        X::Call(_, args) => in_order(args.iter_mut(), v, x)?.then_some(true),
        _ => None,
    }
}

fn in_order<'a>(all: impl Iterator<Item = &'a mut X>, v: &X, x: &X) -> Option<bool> {
    for y in all {
        if slip(y, v, x)? {
            return Some(true);
        }
    }
    Some(false)
}

/// what the feed says is il2cpp's own. c# does all of these by itself
fn own(b: &mut Vec<S>) {
    let is = |x: &X, p: &str| matches!(x, X::Call(f, _) if name(f).is_some_and(|n| n.starts_with(p)));
    lists(b, &mut |b| b.retain(|s| !matches!(s, S::Do(x) if ["start_", "ready_", "barrier_"].iter().any(|p| is(x, p)))));
    // this one also gives back what's in there
    change(b, &mut |x| {
        if is(x, "ready_") {
            if let X::Call(_, args) = x {
                if let [X::Un("&", what)] = &args[..] {
                    *x = (**what).clone();
                }
            }
        }
    });
}

/// `if (!ready) { get everything this method needs; ready = true; }`, or `if (!Thing.started) start(Thing)`. c# does both by itself
fn set_up(s: &S) -> bool {
    let S::If(c, yes, no) = s else { return false };
    if !no.is_empty() || yes.is_empty() {
        return false;
    }
    // older ones ask if there's anything to set up first: `if ((Thing.bits & 2) != 0 && Thing.started == 0)`
    let (bits, c) = match c {
        X::Bin("&&", a, b) => match &**a {
            X::Bin("!=", bit, z) if zero(z) && matches!(&**bit, X::Bin("&", _, n) if matches!(**n, X::Num(_))) => (Some(bit), &**b),
            _ => return false,
        },
        c => (None, c),
    };
    let X::Bin("==", flag, z) = c else { return false };
    if !zero(z) {
        return false;
    }
    if let X::Dot(k, f) = &**flag {
        let of = |s: &S| matches!(s, S::Do(x) if helper(x) && matches!(x, X::Call(_, a) if a.first() == Some(k)));
        // nothing but the class itself in there
        let own = bits.is_none_or(|x| {
            let mut fine = true;
            each_x(x, &mut |x| fine &= !matches!(x, X::Call(..)) && name(x).is_none_or(|_| *x == **k));
            fine
        });
        return own && f.starts_with("started") && name(k).is_some_and(|n| n.starts_with("cls_") || n.starts_with("typ_")) && yes.len() == 1 && of(&yes[0]);
    }
    if bits.is_some() {
        return false;
    }
    let flag = match &**flag {
        X::Bin("&", a, one) if matches!(&**one, X::Num(n) if n == "1") => a,
        f => f,
    };
    let is_flag = name(flag).is_some_and(|n| !n.starts_with("p_") && !n.starts_with("this") && !local(n));
    let mut done = false;
    is_flag && yes.iter().all(|s| match s {
        S::Do(X::Bin("=", a, to)) if **a == *flag => {
            done = matches!(&**to, X::Num(n) if n == "1" || n == "0x1") || matches!(&**to, X::Text(t) if t == "'\\x01'") || **to == X::Name("true".into());
            done
        }
        S::Do(X::Bin("=", a, to)) => name(a) == Some("method") && name(to).is_some_and(|n| n.starts_with("extraout_")),
        S::Do(x) if helper(x) => matches!(x, X::Call(_, a) if a.first().is_none_or(|a| matches!(a, X::Un("&", _) | X::Num(_)))),
        _ => false,
    }) && done
}

/// what was in the register behind the last thing it takes. ghidra can't know how many there are
fn junk(x: &X) -> bool {
    match x {
        X::Name(n) => odd_name(n) || n == "this" || n.starts_with("p_"),
        X::Cast(_, a) => junk(a),
        X::Num(_) => true,
        _ => false,
    }
}

/// a variable ghidra made up: iVar1, pTVar12, extraout_x0
fn local(n: &str) -> bool {
    odd_name(n) || n.trim_end_matches(|c: char| c.is_ascii_digit()).ends_with("Var") || n.starts_with("local_")
}

/// what was in a register, and nobody said why
fn odd_name(n: &str) -> bool {
    n == "method" || ["extraout", "unaff_", "in_", "auVar"].iter().any(|p| n.starts_with(p))
}

fn count(n: &str) -> Option<u64> {
    n.strip_prefix("0x").map_or_else(|| n.parse().ok(), |h| u64::from_str_radix(h, 16).ok())
}

/// `if (c) throw` that c# does without being asked: x is null and x.something comes right after, or i is outside of list and there's list[i]
fn implied(n: &dyn Names, c: &X, rest: &[S]) -> bool {
    match c {
        X::Bin("==", x, z) if zero(z) => surely(rest, x, &|y| match y {
            X::Dot(a, _) => a == x,
            // (int)x
            X::Call(f, args) if name(f).is_some_and(|f| f.starts_with("unbox_")) => args.first().map(bare_all) == Some(bare_all(x)),
            // foreach asks for the first one right away
            X::Call(f, args) if name(f) == Some(walks::LIST) => args.first().map(bare_all) == Some(bare_all(x)),
            // x.Method(), a static one doesn't care
            X::Call(f, args) => who(n, f, args).is_some_and(|m| !m.fixed) && args.first().is_some_and(|a| *a == **x || matches!(a, X::Cast(k, a) if k.ends_with('*') && *a == *x)),
            _ => false,
        }) == Sure::Yes,
        // `length < 5` and then list[4]
        X::Bin(o @ ("<" | "=="), n, i) if matches!(bare(n), X::Dot(_, l) if l == "Length") => {
            let (X::Dot(list, _), X::Num(i)) = (bare(n), &**i) else { return false };
            let Some(last) = count(i).and_then(|i| if *o == "<" { i.checked_sub(1) } else { (i == 0).then_some(0) }) else { return false };
            surely(rest, c, &|y| matches!(y, X::At(a, k) if matches!(&**a, X::Dot(a, f) if a == list && f == "items") && matches!(bare(k), X::Num(k) if count(k) == Some(last)))) == Sure::Yes
        }
        // it's written both ways around
        X::Bin("<=", n, i) | X::Bin(">=", i, n) => {
            let X::Dot(list, l) = bare(n) else { return false };
            l == "Length" && surely(rest, c, &|y| matches!(y, X::At(a, k) if matches!(&**a, X::Dot(a, f) if a == list && f == "items") && bare(k) == bare(i))) == Sure::Yes
        }
        _ => false,
    }
}

#[derive(PartialEq, Clone, Copy)]
enum Sure {
    Yes,
    No,
    /// not in here, but it could come after
    Later,
}

/// does this happen on every way through, before anything else does something somebody could see?
fn surely(b: &[S], of: &X, is: &dyn Fn(&X) -> bool) -> Sure {
    // everything a call or a write needs comes before it
    fn in_x(x: &X, of: &X, is: &dyn Fn(&X) -> bool) -> Sure {
        let all = |all: &mut dyn Iterator<Item = &X>| {
            for x in all {
                let s = in_x(x, of, is);
                if s != Sure::Later {
                    return s;
                }
            }
            Sure::Later
        };
        let inside = match x {
            // the second half doesn't always run
            X::Bin("&&" | "||", a, _) | X::If(a, ..) => match in_x(a, of, is) {
                Sure::Later => {
                    let mut acts = false;
                    each_x(x, &mut |x| acts |= matches!(x, X::Call(..)));
                    return if acts { Sure::No } else { Sure::Later };
                }
                s => s,
            },
            X::Bin(o, a, b) if power(o) == 1 => all(&mut [&**b, &**a].into_iter()),
            X::Bin(_, a, b) | X::At(a, b) => all(&mut [&**a, &**b].into_iter()),
            // where a field is doesn't look into the thing yet
            X::Un("&", a) if matches!(&**a, X::Dot(..)) => {
                let X::Dot(a, _) = &**a else { unreachable!() };
                in_x(a, of, is)
            }
            X::Un(_, a) | X::Post(a, _) | X::Dot(a, _) | X::Cast(_, a) => in_x(a, of, is),
            X::Call(_, args) => all(&mut args.iter()),
            _ => Sure::Later,
        };
        if inside != Sure::Later {
            return inside;
        }
        // of = what it asks about. a new value in there is a new question
        let new = |a: &X| name(a).is_none() || uses(&[S::Do(of.clone())], a) > 0;
        let acts = match x {
            X::Call(f, _) => !name(f).is_some_and(|n| n.starts_with("Math") || n.starts_with("NEON_")),
            X::Bin(o, a, _) if power(o) == 1 => new(a),
            X::Un("++" | "--", a) | X::Post(a, _) => new(a),
            _ => false,
        };
        if is(x) { Sure::Yes } else if acts { Sure::No } else { Sure::Later }
    }
    for s in b {
        let got = match s {
            S::Do(x) => in_x(x, of, is),
            S::If(c, yes, no) => match in_x(c, of, is) {
                Sure::Later => match (surely(yes, of, is), surely(no, of, is)) {
                    (Sure::Yes, Sure::Yes) => Sure::Yes,
                    (Sure::No, _) | (_, Sure::No) => Sure::No,
                    // one way had it already, the other one has to find it after
                    _ => Sure::Later,
                },
                s => s,
            },
            S::While(c, _) | S::For(None, Some(c), ..) | S::Each(_, c, _) => match in_x(c, of, is) {
                // it's in there or it isn't, depends on if that runs
                Sure::Later if name(c) != Some("true") => Sure::No,
                Sure::Later => match s { S::While(_, b) => surely(b, of, is), _ => Sure::No },
                s => s,
            },
            S::For(Some(a), Some(c), ..) => match in_x(a, of, is) {
                Sure::Later => match in_x(c, of, is) { Sure::Later => Sure::No, s => s },
                s => s,
            },
            S::Until(b, _) => surely(b, of, is),
            S::Return(Some(x)) => match in_x(x, of, is) { Sure::Yes => Sure::Yes, _ => Sure::No },
            S::Label(_) => Sure::Later,
            _ => Sure::No,
        };
        if got != Sure::Later {
            return got;
        }
    }
    Sure::Later
}

fn bare_all(x: &X) -> &X {
    if let X::Cast(_, x) = x { bare_all(x) } else { x }
}

fn bare(x: &X) -> &X {
    match x {
        X::Cast(k, x) if !k.ends_with('*') => bare(x),
        x => x,
    }
}

/// same thing, but how a person says it
fn simpler(x: &mut X) {
    // -5 for 5, a * -2 for a * 2. the lowest number there is has no other side
    fn minus(x: &X) -> Option<X> {
        Some(match x {
            X::Num(n) => {
                let n = n.strip_prefix('-').map_or_else(|| Some(-(count(n)? as i64)), |n| Some(count(n)? as i64))?;
                (n != 0 && i32::try_from(n).is_ok() && n != i32::MIN as i64).then(|| X::Num(n.to_string()))?
            }
            X::Un("-", a) => (**a).clone(),
            X::Bin("*", a, n) => X::Bin("*", a.clone(), Box::new(minus(n)?)),
            X::Name(_) => X::Un("-", Box::new(x.clone())),
            _ => return None,
        })
    }
    let new = match x {
        X::Bin("&", a, m) if matches!(&**a, X::Dot(_, l) if l == "Length") && matches!(&**m, X::Num(n) if n == "0xffffffff") => (**a).clone(),
        // (list.Length & ~1) == 0 is list.Length <= 1
        X::Bin(o @ ("==" | "!="), a, z) if zero(z) && matches!(&**a, X::Bin("&", l, m) if matches!(&**l, X::Dot(_, l) if l == "Length") && top_bits(m).is_some()) => match &**a {
            X::Bin(_, l, m) => X::Bin(if *o == "==" { "<=" } else { ">" }, l.clone(), Box::new(X::Num(top_bits(m).unwrap_or(0).to_string()))),
            _ => return,
        },
        // x & ~(x >> 31) is what "not below 0" ends up as
        X::Bin("&", a, b) => match &**b {
            X::Bin("^", s, all) if matches!(&**all, X::Num(n) if n.eq_ignore_ascii_case("0xffffffffu") || n.eq_ignore_ascii_case("0xffffffff")) => match &**s {
                X::Bin(">>", s, n) if bare(s) == bare(a) && **n == X::Num("0x1f".into()) => X::Call(Box::new(X::Name("Math.Max".into())), vec![(**s).clone(), X::Num("0".into())]),
                _ => return,
            },
            _ => return,
        },
        // the chip asks "a - b isn't 0, and b isn't more than a". that's a > b
        // `a - b` is below 0, and that's wrong when it didn't fit: a < b
        X::Bin(o @ ("==" | "!="), x, y) => match (&**x, &**y) {
            (X::Bin("<", d, z), X::Call(f, args)) if zero(z) && args.len() == 2 => {
                let (a, b) = (&args[0], &args[1]);
                let b = match name(f) {
                    Some("SBORROW4") => b.clone(),
                    Some("SCARRY4") => match minus(b) { Some(b) => b, None => return },
                    _ => return,
                };
                let is = match &**d {
                    X::Bin("-", x, y) => **x == *a && **y == b,
                    X::Bin("+", x, y) => **x == *a && (minus(y).as_ref() == Some(&b) || minus(&b).as_ref() == Some(&**y)),
                    _ => false,
                };
                if !is {
                    return;
                }
                X::Bin(if *o == "!=" { "<" } else { ">=" }, Box::new(a.clone()), Box::new(b))
            }
            _ => return,
        },
        // a is 5 or less than 5
        X::Bin("||", x, y) => match (&**x, &**y) {
            (X::Bin("==", a, b), X::Bin(o @ ("<" | ">"), c, d)) if a == c && (b == d || minus(b).is_some_and(|b| minus(d) == Some(b))) && quiet(a) && quiet(b) => X::Bin(if *o == "<" { "<=" } else { ">=" }, a.clone(), b.clone()),
            _ => return,
        },
        X::Bin("&&", x, y) => match (&**x, &**y) {
            (X::Bin("!=", a, b), X::Bin(o @ ("<=" | ">="), c, d)) if a == c && b == d && quiet(a) && quiet(b) => X::Bin(if *o == "<=" { "<" } else { ">" }, a.clone(), b.clone()),
            (X::Bin("!=", d, z), X::Bin(o @ ("<=" | ">="), s, l)) if zero(z) => {
                let (s, l) = if *o == "<=" { (s, l) } else { (l, s) };
                match &**d {
                    X::Bin("-", big, small) if big == l && small == s => X::Bin(">", big.clone(), small.clone()),
                    _ => return,
                }
            }
            _ => return,
        },
        // how long a list is takes 8 bytes, but it's never that long
        X::Un("*", a) if matches!(&**a, X::Cast(k, p) if k == "ulong*" && matches!(&**p, X::Un("&", l) if matches!(&**l, X::Dot(_, l) if l == "Length"))) => match &**a {
            X::Cast(_, p) => match &**p { X::Un(_, l) => (**l).clone(), _ => return },
            _ => return,
        },
        // 0 < x
        X::Bin(o @ ("<" | ">" | "<=" | ">="), a, b) if matches!(**a, X::Num(_)) && !matches!(**b, X::Num(_)) => {
            X::Bin(match *o { "<" => ">", ">" => "<", "<=" => ">=", _ => "<=" }, b.clone(), a.clone())
        }
        X::Call(f, args) if args.len() == 3 => {
            let of = |x: &X| Box::new(float(x));
            let (a, b, c) = (of(&args[0]), of(&args[1]), of(&args[2]));
            match name(f) {
                Some("NEON_fmadd") => X::Bin("+", Box::new(X::Bin("*", a, b)), c),
                Some("NEON_fmsub") => X::Bin("-", c, Box::new(X::Bin("*", a, b))),
                Some("NEON_fnmsub") => X::Bin("-", Box::new(X::Bin("*", a, b)), c),
                _ => return,
            }
        }
        // these two do the same as c#'s when it's not a number
        X::Call(f, args) if args.len() == 2 && matches!(name(f), Some("NEON_fmin" | "NEON_fmax")) => {
            let of = if name(f) == Some("NEON_fmin") { "Math.Min" } else { "Math.Max" };
            X::Call(Box::new(X::Name(of.into())), args.iter().map(float).collect())
        }
        X::Call(f, args) if args.len() == 1 => match name(f) {
            Some("SQRT") => X::Call(Box::new(X::Name("Mathf.Sqrt".into())), args.clone()),
            Some("ABS") => X::Call(Box::new(X::Name("Mathf.Abs".into())), args.clone()),
            _ => return,
        },
        // people write * 8, the chip does << 3
        X::Bin("<<", a, n) if !matches!(**a, X::Num(_)) => match &**n {
            X::Num(n) if n.parse::<u32>().is_ok_and(|n| n <= 10) => X::Bin("*", a.clone(), Box::new(X::Num((1 << n.parse::<u32>().unwrap()).to_string()))),
            _ => return,
        },
        // a + -3
        X::Bin("+", a, b) => match &**b {
            X::Num(n) if n.starts_with('-') => X::Bin("-", a.clone(), Box::new(X::Num(n[1..].into()))),
            X::Un("-", b) => X::Bin("-", a.clone(), b.clone()),
            _ => return,
        },
        _ => return,
    };
    *x = new;
}


/// 0xfffffffe -> 1, 0xfffffffc -> 3: all bits but the last few
fn top_bits(m: &X) -> Option<u32> {
    let m = match m {
        X::Num(n) => u32::from_str_radix(n.trim_end_matches(['U', 'u']).strip_prefix("0x")?, 16).ok()?,
        X::Un("-", n) => match &**n { X::Num(n) => n.parse::<u32>().ok()?.wrapping_neg(), _ => return None },
        _ => return None,
    };
    (m != 0 && (!m).wrapping_add(1).is_power_of_two()).then_some(!m)
}

/// 1.5 is a double in c#, so a float says 1.5f
fn half(x: &X) -> X {
    match x {
        X::Num(n) if n.contains('.') => X::Text(format!("{n}f")),
        X::Un("-", a) if matches!(&**a, X::Num(n) if n.contains('.')) => X::Un("-", Box::new(half(a))),
        x => x.clone(),
    }
}

/// 0x3f000000 where only a float can be is 0.5
fn float(x: &X) -> X {
    match x {
        X::Num(n) => match n.strip_prefix("0x").and_then(|h| u32::from_str_radix(h, 16).ok()).map(f32::from_bits) {
            Some(f) if f.is_finite() => X::Text(format!("{f}f")),
            _ => x.clone(),
        },
        _ => x.clone(),
    }
}

/// `n = lowest; if (f != INFINITY) n = (int)f;` is `n = (int)f`. chips don't agree on what a number that big ends up as, so il2cpp says it
fn rounded(b: &mut Vec<S>) {
    let mut i = 1;
    while i < b.len() {
        let hit = match (&b[i - 1], &b[i]) {
            (S::Do(X::Bin("=", n, low)), S::If(X::Bin("!=", f, inf), yes, no)) if no.is_empty() && name(inf) == Some("INFINITY") => match &yes[..] {
                [S::Do(X::Bin("=", m, to))] if m == n && name(n).is_some() => {
                    let (mut to, mut kinds) = (&**to, vec![]);
                    while let X::Cast(k, x) = to {
                        if to == &**f {
                            break;
                        }
                        kinds.push(&k[..]);
                        to = x;
                    }
                    let low = match &**low {
                        X::Num(n) => n.trim_start_matches('-'),
                        X::Un("-", n) => if let X::Num(n) = &**n { n } else { "" },
                        _ => "",
                    };
                    to == &**f && match kinds.last() {
                        Some(&"int") => low == "0x80000000" || low == "0" && kinds.iter().any(|k| ["short", "ushort", "byte", "sbyte", "char"].contains(k)),
                        Some(&"long") => low == "0x8000000000000000",
                        _ => false,
                    }
                }
                _ => false,
            },
            _ => false,
        };
        if hit {
            if let S::If(_, yes, _) = b.remove(i) {
                b.splice(i - 1..i, yes);
            }
        }
        i += 1;
    }
}

/// `n = a - b; if (n != 0 && b <= a)` is how the chip says a > b
fn bigger(b: &mut Vec<S>) {
    for i in 1..b.len() {
        let (before, after) = b.split_at_mut(i);
        let (S::Do(X::Bin("=", n, d)), S::If(c, ..)) = (&before[i - 1], &mut after[0]) else { continue };
        let X::Bin("-", big, small) = &**d else { continue };
        let hit = match &*c {
            X::Bin("&&", x, y) => matches!((&**x, &**y), (X::Bin("!=", x, z), X::Bin("<=", s, l)) if x == n && zero(z) && s == small && l == big),
            _ => false,
        };
        if hit {
            *c = X::Bin(">", big.clone(), small.clone());
        }
    }
}

/// x = x + 1 is x++
fn shorter(s: &mut S) {
    if let S::For(_, _, Some(e), _) = s {
        let mut one = S::Do(e.clone());
        shorter(&mut one);
        if let S::Do(x) = one {
            *e = x;
        }
        return;
    }
    let S::Do(X::Bin("=", a, b)) = s else { return };
    let X::Bin(o, l, r) = &**b else { return };
    let mut effects = false;
    each_x(b, &mut |x| effects |= matches!(x, X::Call(..)));
    // y + x is x + y
    let (l, r) = if matches!(*o, "+" | "*") && r == a && l != a && !effects { (r, l) } else { (l, r) };
    // nothing in there that does something twice
    let mut calls = false;
    each_x(a, &mut |x| calls |= matches!(x, X::Call(..)));
    if calls || l != a {
        return;
    }
    let one = matches!(&**r, X::Num(n) if n == "1" || n == "0x1");
    *s = S::Do(match (*o, one) {
        ("+", true) => X::Post(a.clone(), "++"),
        ("-", true) => X::Post(a.clone(), "--"),
        ("+", _) => X::Bin("+=", a.clone(), r.clone()),
        ("-", _) => X::Bin("-=", a.clone(), r.clone()),
        ("*", _) => X::Bin("*=", a.clone(), r.clone()),
        ("/", _) => X::Bin("/=", a.clone(), r.clone()),
        _ => return,
    });
}

/// everything about this variable is inside of the line's { }, and it doesn't carry over from one round of a loop to the next
fn waits(s: &S, me: &X) -> bool {
    let fresh = |b: &[S]| {
        let first = b.iter().find(|s| uses(std::slice::from_ref(s), me) > 0);
        match first {
            Some(S::Do(X::Bin("=", a, to))) => **a == *me && uses(&[S::Do((**to).clone())], me) == 0,
            Some(S::For(Some(X::Bin("=", a, to)), ..)) => **a == *me && uses(&[S::Do((**to).clone())], me) == 0 && b.iter().filter(|s| uses(std::slice::from_ref(s), me) > 0).count() == 1,
            Some(S::Each(x, ..)) => x == me,
            _ => false,
        }
    };
    let in_x = |x: &X| uses(&[S::Do(x.clone())], me) > 0;
    match s {
        // `} else if (` has no room for it
        S::If(c, a, b) => !in_x(c) && (uses(a, me) == 0 || uses(b, me) == 0) && !matches!(&b[..], [S::If(..)] if uses(b, me) > 0),
        S::While(c, b) => !in_x(c) && fresh(b),
        S::Each(x, l, b) => x == me || !in_x(l) && fresh(b),
        S::For(a, c, e, b) => ![a, c, e].into_iter().flatten().any(in_x) && fresh(b),
        _ => false,
    }
}

fn number(n: &str) -> String {
    let (h, end) = match n.strip_prefix("0x") {
        Some(h) => (h.trim_end_matches(['U', 'u', 'L', 'l']), true),
        None => return n.trim_end_matches(['U', 'u']).into(),
    };
    match u64::from_str_radix(h, 16) {
        // big ones are flags or colors most of the time, those read better like this
        Ok(v) if end && v < 0x10000 => v.to_string(),
        Ok(v) if h.len() == 8 && v > 0xffff_0000 => (v as u32 as i32).to_string(),
        _ => format!("0x{h}"),
    }
}

/// what ghidra calls the type behind one of our letters
fn c_kind(l: &str) -> Option<String> {
    let (c, rest) = (l.chars().next()?, l.get(1..)?);
    Some(match c {
        'v' => "void".into(),
        'b' => "bool".into(),
        '1' => "sbyte".into(),
        '2' => "byte".into(),
        '3' => "short".into(),
        'h' | '4' => "ushort".into(),
        '5' => "int".into(),
        '6' => "uint".into(),
        '7' => "long".into(),
        '8' => "ulong".into(),
        'f' => "float".into(),
        'd' => "double".into(),
        't' => "STR*".into(),
        'o' => "void*".into(),
        'c' => format!("T_{rest}*"),
        's' => format!("T_{rest}"),
        'g' => format!("G_{rest}*"),
        'a' => format!("A_{rest}*"),
        _ => return None,
    })
}

pub fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') => drop(write!(out, "\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
