//! smali back to .dex, the other half of `smali.rs`. reads everything into lists first, since where things go in a .dex
//! depends on all of it: texts, types and methods are sorted, and instructions get longer when a number doesn't fit
use crate::dex::{F, OPS};
use crate::smali::*;
use sha1::{Digest, Sha1};
use std::collections::{BTreeSet, HashMap};
use std::hash::Hash;

/// a list where everything is in there once
struct Pool<K> {
    at: HashMap<K, u32>,
    all: Vec<K>,
}

impl<K> Default for Pool<K> {
    fn default() -> Self {
        Pool { at: HashMap::new(), all: vec![] }
    }
}

impl<K: Hash + Eq + Clone> Pool<K> {
    fn add(&mut self, k: K) -> u32 {
        if let Some(i) = self.at.get(&k) {
            return *i;
        }
        let i = self.all.len() as u32;
        self.all.push(k.clone());
        self.at.insert(k, i);
        i
    }
}

struct Note {
    seen: u8,
    ty: u32,
    all: Vec<(u32, Enc)>,
}

struct Field {
    idx: u32,
    flags: u32,
    hidden: Option<u32>,
    value: Option<Enc>,
    notes: Vec<Note>,
}

struct Method {
    idx: u32,
    flags: u32,
    hidden: Option<u32>,
    notes: Vec<Note>,
    params: Vec<Vec<Note>>,
    code: Option<Code>,
}

struct Class {
    file: usize,
    ty: u32,
    flags: u32,
    parent: Option<u32>,
    interfaces: Vec<u32>,
    source: Option<u32>,
    notes: Vec<Note>,
    fields: [Vec<Field>; 2],
    methods: [Vec<Method>; 2],
}

enum Item {
    Op(Ins),
    /// jumps in here are labels
    Packed(i32, Vec<u32>),
    Sparse(Vec<(i32, u32)>),
    Array(usize, Vec<u8>),
}

enum Event {
    Line(u32),
    /// register, name, type, signature
    Local(u32, Option<u32>, u32, Option<u32>),
    End(u32),
    Restart(u32),
    Prologue,
    Epilogue,
    Source(u32),
}

/// (from label, to label, what, where that goes)
type Catch = (u32, u32, Option<u32>, u32);

#[derive(Default)]
struct Code {
    regs: u32,
    ins: u32,
    body: Vec<Item>,
    /// (which instruction it's in front of, what)
    events: Vec<(usize, Event)>,
    names: Vec<Option<u32>>,
    tries: Vec<Catch>,
    /// label -> the instruction behind it
    labels: Vec<Option<usize>>,
}

/// everything the text talks about. the numbers in here are "the 5th one we saw", they change at the end
#[derive(Default)]
struct All {
    /// the way java stores them
    texts: Pool<Vec<u8>>,
    types: Pool<u32>,
    /// what comes back, what goes in
    protos: Pool<(u32, Vec<u32>)>,
    /// class, type or proto, name
    fields: Pool<[u32; 3]>,
    methods: Pool<[u32; 3]>,
    handles: Pool<(u8, u32)>,
    /// (the number in its name, what's in it)
    sites: Pool<(u32, Vec<Enc>)>,
    classes: Vec<Class>,
    /// the oldest version of the format that has everything in it
    needs: u32,
}

/// goes through one file
struct Text<'a> {
    s: &'a str,
    at: usize,
}

const NAME: &str = "there should be a name here";

/// the way java stores a text
fn java(units: &[u16]) -> Vec<u8> {
    let mut b = Vec::with_capacity(units.len());
    for u in units {
        match *u {
            1..=0x7f => b.push(*u as u8),
            0 | 0x80..=0x7ff => b.extend([0xc0 | (u >> 6) as u8, 0x80 | (u & 0x3f) as u8]),
            _ => b.extend([0xe0 | (u >> 12) as u8, 0x80 | (u >> 6 & 0x3f) as u8, 0x80 | (u & 0x3f) as u8]),
        }
    }
    b
}

impl<'a> Text<'a> {
    fn rest(&self) -> &'a str {
        &self.s[self.at..]
    }

    fn peek(&self) -> u8 {
        self.s.as_bytes().get(self.at).copied().unwrap_or(0)
    }

    /// over spaces, empty lines and comments
    fn skip(&mut self) {
        let b = self.s.as_bytes();
        while let Some(c) = b.get(self.at) {
            match c {
                b' ' | b'\t' | b'\r' | b'\n' => self.at += 1,
                b'#' => self.at += b[self.at..].iter().position(|c| *c == b'\n').unwrap_or(b.len() - self.at),
                _ => break,
            }
        }
    }

    fn eat(&mut self, what: &str) -> bool {
        self.skip();
        let hit = self.rest().starts_with(what);
        if hit {
            self.at += what.len();
        }
        hit
    }

    fn want(&mut self, what: &str) -> Res<()> {
        if self.eat(what) { Ok(()) } else { Err(format!("there should be a {what} here")) }
    }

    /// letters, digits and what else is fine in a keyword
    fn word(&mut self) -> &'a str {
        self.skip();
        let r = self.rest();
        let n = r.bytes().position(|c| !(c.is_ascii_alphanumeric() || b"-_./$".contains(&c))).unwrap_or(r.len());
        self.at += n;
        &r[..n]
    }

    /// the next word, but only when it's this one
    fn eat_word(&mut self, what: &str) -> bool {
        let from = self.at;
        let hit = self.word() == what;
        if !hit {
            self.at = from;
        }
        hit
    }

    /// a name of a field, a method or a part of a type
    fn name(&mut self) -> Res<&'a str> {
        let r = self.rest();
        if let Some(q) = r.strip_prefix('`') {
            let n = q.find('`').filter(|n| *n > 0 && q[..*n].chars().all(|c| plain(c) || spacy(c))).ok_or(NAME)?;
            self.at += n + 2;
            return Ok(&q[..n]);
        }
        for n in ["<init>", "<clinit>"] {
            if r.starts_with(n) {
                self.at += n.len();
                return Ok(n);
            }
        }
        let n = r.find(|c| !plain(c)).unwrap_or(r.len());
        self.at += n;
        if n > 0 { Ok(&r[..n]) } else { Err(NAME.into()) }
    }

    /// the inside of "..", '.' too
    fn quoted(&mut self, end: char) -> Res<Vec<u16>> {
        const OPEN: &str = "a text that never ends";
        self.want(if end == '"' { "\"" } else { "'" })?;
        let mut out = vec![];
        let mut c = self.rest().char_indices();
        while let Some((i, x)) = c.next() {
            match x {
                x if x == end => {
                    self.at += i + 1;
                    return Ok(out);
                }
                '\n' => break,
                '\\' => {
                    let (i, x) = c.next().ok_or(OPEN)?;
                    out.push(match x {
                        'n' => 10,
                        'r' => 13,
                        't' => 9,
                        'b' => 8,
                        'f' => 12,
                        '"' | '\'' | '\\' => x as u16,
                        'u' => {
                            let hex = self.rest().get(i + 1..i + 5).filter(|h| h.bytes().all(|c| c.is_ascii_hexdigit())).ok_or("\\u needs 4 digits")?;
                            c.nth(3);
                            u16::from_str_radix(hex, 16).unwrap()
                        }
                        _ => return Err(format!("\\{x} doesn't mean anything")),
                    });
                }
                x => out.extend_from_slice(x.encode_utf16(&mut [0; 2])),
            }
        }
        Err(OPEN.into())
    }

    /// numbers, true, false, null
    fn literal(&mut self) -> Res<Enc> {
        let sign = if self.eat("-") { "-" } else { "" };
        let w = self.word();
        let odd = || format!("{sign}{w:?} isn't a value");
        match w {
            "true" | "false" if sign.is_empty() => return Ok(Enc::Bool(w == "true")),
            "null" if sign.is_empty() => return Ok(Enc::Null),
            _ => {}
        }
        // 1.0E-5 has another - in the middle, word() takes that too
        let low = w.to_ascii_lowercase();
        if let Some(name) = ["nan", "infinity"].into_iter().find(|n| low.starts_with(n)) {
            let v: f64 = format!("{sign}{name}").parse().unwrap();
            // that's how java writes it, sign or not
            let v = if v.is_nan() { f64::from_bits(0x7ff8 << 48) } else { v };
            return match &low[name.len()..] {
                "f" => Ok(Enc::Float((v as f32).to_bits())),
                "" | "d" => Ok(Enc::Double(v.to_bits())),
                _ => Err(odd()),
            };
        }
        if !low.starts_with("0x") && low.contains(['.', 'e', 'f', 'd']) {
            let short = low.strip_suffix('f');
            let digits = format!("{sign}{}", short.or(low.strip_suffix('d')).unwrap_or(&low));
            return Ok(match short {
                Some(_) => Enc::Float(digits.parse::<f32>().map_err(|_| odd())?.to_bits()),
                None => Enc::Double(digits.parse::<f64>().map_err(|_| odd())?.to_bits()),
            });
        }
        let end = low.trim_end_matches(['t', 's', 'l']);
        let v = match end.strip_prefix("0x") {
            Some(h) => u64::from_str_radix(h, 16),
            None if end.len() > 1 && end.starts_with('0') => u64::from_str_radix(end, 8),
            None => end.parse(),
        }.map_err(|_| odd())? as i128;
        let v = if sign.is_empty() { v } else { -v };
        // 0xff as a byte is fine, that's just the other way to say -1
        let fits = |bits: u32| if v >= -(1 << (bits - 1)) && v < 1 << bits { Ok(v) } else { Err(format!("{sign}{w} is too big here")) };
        match &low[end.len()..] {
            "t" => Ok(Enc::Byte(fits(8)? as i8)),
            "s" => Ok(Enc::Short(fits(16)? as i16)),
            "l" => Ok(Enc::Long(fits(64)? as i64)),
            "" => Ok(Enc::Int(fits(32)? as i32)),
            _ => Err(odd()),
        }
    }

    /// a number and nothing else
    fn number(&mut self) -> Res<i64> {
        Ok(match self.literal()? {
            Enc::Byte(v) => v as i64,
            Enc::Short(v) => v as i64,
            Enc::Int(v) => v as i64,
            Enc::Long(v) => v,
            Enc::Float(v) => v as i32 as i64,
            Enc::Double(v) => v as i64,
            Enc::Bool(v) => v as i64,
            _ => return Err("there should be a number here".into()),
        })
    }

    /// a number for something that has this many bits. '"a"' is one too
    fn bits(&mut self, bits: u32) -> Res<i64> {
        self.skip();
        let v = if self.peek() == b'\'' { self.char()? as i64 } else { self.number()? };
        if v >= -(1i128 << (bits - 1)) as i64 && (v as i128) < 1i128 << (bits - 1) { Ok(v) } else { Err(format!("{v:#x} doesn't fit in there")) }
    }

    fn char(&mut self) -> Res<u16> {
        match self.quoted('\'')?[..] {
            [c] => Ok(c),
            _ => Err("only one letter fits in ''".into()),
        }
    }
}

impl All {
    fn text(&mut self, units: &[u16]) -> u32 {
        self.texts.add(java(units))
    }

    fn name(&mut self, t: &mut Text) -> Res<u32> {
        let n = t.name()?;
        if n.contains(spacy) {
            self.needs = 40;
        }
        Ok(self.text(&n.encode_utf16().collect::<Vec<_>>()))
    }

    fn ty(&mut self, t: &mut Text) -> Res<u32> {
        t.skip();
        let mut s = String::new();
        while t.peek() == b'[' {
            s.push('[');
            t.at += 1;
        }
        if s.len() > 255 {
            return Err("nobody needs an array that deep".into());
        }
        match t.peek() {
            b'L' => {
                s.push('L');
                t.at += 1;
                loop {
                    let n = t.name()?;
                    if n.contains(spacy) {
                        self.needs = 40;
                    }
                    s += n;
                    let c = t.peek() as char;
                    if !matches!(c, '/' | ';') {
                        return Err("there should be a ; here".into());
                    }
                    s.push(c);
                    t.at += 1;
                    if c == ';' {
                        break;
                    }
                }
            }
            c if b"ZBSCIJFD".contains(&c) || c == b'V' && s.is_empty() => {
                s.push(c as char);
                t.at += 1;
            }
            _ => return Err("there should be a type here".into()),
        }
        let i = self.text(&s.encode_utf16().collect::<Vec<_>>());
        Ok(self.types.add(i))
    }

    /// (I[Ljava/lang/String;)V
    fn proto(&mut self, t: &mut Text) -> Res<u32> {
        t.want("(")?;
        let mut all = vec![];
        while !t.eat(")") {
            all.push(self.ty(t)?);
        }
        let ret = self.ty(t)?;
        Ok(self.protos.add((ret, all)))
    }

    /// what comes behind La/b;->. true = it's a method
    fn member(&mut self, cls: u32, t: &mut Text) -> Res<(bool, u32)> {
        let name = self.name(t)?;
        match t.peek() {
            b'(' => {
                let p = self.proto(t)?;
                Ok((true, self.methods.add([cls, p, name])))
            }
            b':' => {
                t.at += 1;
                let ty = self.ty(t)?;
                Ok((false, self.fields.add([cls, ty, name])))
            }
            _ => Err("there should be a : or ( here".into()),
        }
    }

    fn whole_member(&mut self, method: bool, t: &mut Text) -> Res<u32> {
        let cls = self.ty(t)?;
        t.want("->")?;
        match self.member(cls, t)? {
            (m, i) if m == method => Ok(i),
            _ => Err(format!("there should be a {} here", if method { "method" } else { "field" })),
        }
    }

    fn handle(&mut self, t: &mut Text) -> Res<u32> {
        let w = t.word();
        let kind = HANDLES.iter().position(|h| *h == w).ok_or(format!("{w:?} isn't a kind of method handle"))?;
        t.want("@")?;
        let i = self.whole_member(kind > 3, t)?;
        self.needs = self.needs.max(38);
        Ok(self.handles.add((kind as u8, i)))
    }

    /// call_site_3("name", (I)V, more..)@La/b/C;->who_decides(..)..
    fn site(&mut self, t: &mut Text) -> Res<u32> {
        let w = t.word();
        let hint = w.rsplit('_').next().and_then(|n| n.parse().ok()).unwrap_or(u32::MAX);
        t.want("(")?;
        let mut all = vec![Enc::Null];
        loop {
            all.push(self.value(t, 0)?);
            if t.eat(")") {
                break;
            }
            t.want(",")?;
        }
        t.want("@")?;
        let who = self.whole_member(true, t)?;
        all[0] = Enc::Idx(0x16, self.handles.add((4, who)));
        if !matches!(all[..], [_, Enc::Idx(0x17, _), Enc::Idx(0x15, _), ..]) {
            return Err("a call site starts with a name and a proto".into());
        }
        self.needs = self.needs.max(38);
        Ok(self.sites.add((hint, all)))
    }

    /// anything that can be in an annotation or behind a static field
    fn value(&mut self, t: &mut Text, deep: usize) -> Res<Enc> {
        if deep > 50 {
            return Err("that's too much inside of each other".into());
        }
        t.skip();
        let r = t.rest();
        Ok(match t.peek() {
            b'"' => {
                let u = t.quoted('"')?;
                Enc::Idx(0x17, self.text(&u))
            }
            b'\'' => Enc::Char(t.char()?),
            b'(' => Enc::Idx(0x15, self.proto(t)?),
            b'{' => {
                t.at += 1;
                let mut all = vec![];
                while !t.eat("}") {
                    if !all.is_empty() {
                        t.want(",")?;
                    }
                    all.push(self.value(t, deep + 1)?);
                }
                Enc::Array(all)
            }
            b'.' if r.starts_with(".enum") => {
                t.at += 5;
                Enc::Idx(0x1b, self.whole_member(false, t)?)
            }
            b'.' if r.starts_with(".subannotation") => {
                t.at += 14;
                let ty = self.ty(t)?;
                Enc::Sub(ty, self.pairs(t, "subannotation", deep + 1)?)
            }
            _ if r.starts_with("static-") || r.starts_with("instance-") || r.starts_with("invoke-") => Enc::Idx(0x16, self.handle(t)?),
            b'-' | b'.' | b'0'..=b'9' => t.literal()?,
            _ if ["true", "false", "null", "NaN", "Infinity"].iter().any(|w| r.starts_with(w)) => t.literal()?,
            _ => {
                let ty = self.ty(t)?;
                if !t.eat("->") {
                    return Ok(Enc::Idx(0x18, ty));
                }
                let (method, i) = self.member(ty, t)?;
                Enc::Idx(if method { 0x1a } else { 0x19 }, i)
            }
        })
    }

    /// name = value, up to .end something
    fn pairs(&mut self, t: &mut Text, end: &str, deep: usize) -> Res<Vec<(u32, Enc)>> {
        let mut all = vec![];
        while !t.eat_word(".end") {
            t.skip();
            let n = self.name(t)?;
            t.want("=")?;
            all.push((n, self.value(t, deep)?));
        }
        if !t.eat_word(end) {
            return Err(format!("there should be a .end {end} here"));
        }
        Ok(all)
    }

    /// behind the word .annotation
    fn note(&mut self, t: &mut Text) -> Res<Note> {
        let w = t.word();
        let seen = ["build", "runtime", "system"].iter().position(|x| *x == w).ok_or(format!("{w:?} isn't who can see an annotation"))? as u8;
        let ty = self.ty(t)?;
        Ok(Note { seen, ty, all: self.pairs(t, "annotation", 0)? })
    }

    /// public static .. up to the name. (flags, hidden)
    fn flags(&mut self, t: &mut Text, whose: u8) -> Res<(u32, Option<u32>)> {
        let (mut flags, mut hidden) = (0, None::<u32>);
        loop {
            t.skip();
            let from = t.at;
            let w = t.word();
            // a field can be called "final" too
            let last = matches!(t.peek(), b':' | b'(') || w.is_empty() || whose == CLASS && t.peek() == b';';
            if let Some(f) = flag(w, whose).filter(|_| !last) {
                flags |= f;
            } else if let Some(h) = HIDDEN.iter().position(|h| *h == w).filter(|_| !last && whose != CLASS) {
                hidden = Some(hidden.unwrap_or(0) | h as u32);
            } else if let Some(h) = HIDDEN_MORE.iter().find(|h| h.1 == w).filter(|_| !last && whose != CLASS) {
                hidden = Some(hidden.unwrap_or(0) | h.0);
            } else {
                t.at = from;
                return Ok((flags, hidden));
            }
        }
    }

    fn class(&mut self, t: &mut Text, file: usize) -> Res<()> {
        if !t.eat_word(".class") {
            return Err("it doesn't start with .class".into());
        }
        let (flags, _) = self.flags(t, CLASS)?;
        let mut c = Class { file, ty: self.ty(t)?, flags, parent: None, interfaces: vec![], source: None, notes: vec![], fields: Default::default(), methods: Default::default() };
        loop {
            t.skip();
            if t.rest().is_empty() {
                break;
            }
            match t.word() {
                ".super" => c.parent = Some(self.ty(t)?),
                ".source" => {
                    let u = t.quoted('"')?;
                    c.source = Some(self.text(&u));
                }
                ".implements" => c.interfaces.push(self.ty(t)?),
                ".annotation" => c.notes.push(self.note(t)?),
                ".field" => {
                    let f = self.field(t, c.ty)?;
                    c.fields[(f.flags & 8 == 0) as usize].push(f);
                }
                ".method" => {
                    let m = self.method(t, &c)?;
                    // static, private and constructors
                    c.methods[(m.flags & 0x1000a == 0) as usize].push(m);
                }
                w => return Err(format!("{w:?} doesn't mean anything here")),
            }
        }
        self.classes.push(c);
        Ok(())
    }

    fn field(&mut self, t: &mut Text, me: u32) -> Res<Field> {
        let (flags, hidden) = self.flags(t, FIELD)?;
        let (false, idx) = self.member(me, t)? else { return Err("that's not a field".into()) };
        let mut f = Field { idx, flags, hidden, value: None, notes: vec![] };
        if t.eat("=") {
            if flags & 8 == 0 {
                return Err("only static fields can start with a value".into());
            }
            let v = self.value(t, 0)?;
            f.value = Some(self.fitting(v, self.fields.all[idx as usize][1])?);
        }
        // annotations of the field, or of the class when there's no .end field behind them
        let from = t.at;
        while t.eat_word(".annotation") {
            f.notes.push(self.note(t)?);
        }
        if t.eat_word(".end") {
            if !t.eat_word("field") {
                return Err("there should be a .end field here".into());
            }
        } else if !f.notes.is_empty() {
            f.notes.clear();
            t.at = from;
        }
        Ok(f)
    }

    fn descriptor(&self, ty: u32) -> &[u8] {
        &self.texts.all[self.types.all[ty as usize] as usize]
    }

    /// `x:J = 0x5` is missing an L, but there's only one thing that can mean
    fn fitting(&self, v: Enc, ty: u32) -> Res<Enc> {
        let whole = match v {
            Enc::Byte(x) => x as i64,
            Enc::Short(x) => x as i64,
            Enc::Char(x) => x as i64,
            Enc::Int(x) => x as i64,
            Enc::Long(x) => x,
            Enc::Double(x) if self.descriptor(ty) == b"F" => return Ok(Enc::Float((f64::from_bits(x) as f32).to_bits())),
            v => return Ok(v),
        };
        let no = |_| "that value doesn't fit in there".to_string();
        Ok(match self.descriptor(ty) {
            // 0xff is just the other way to say -1
            b"B" => Enc::Byte(whole.try_into().or(u8::try_from(whole).map(|x| x as i8)).map_err(no)?),
            b"S" => Enc::Short(whole.try_into().or(u16::try_from(whole).map(|x| x as i16)).map_err(no)?),
            b"C" => Enc::Char(whole.try_into().map_err(no)?),
            b"I" => Enc::Int(whole.try_into().map_err(no)?),
            b"J" => Enc::Long(whole),
            b"Z" if matches!(whole, 0 | 1) => Enc::Bool(whole == 1),
            _ => return Err("a number doesn't fit in there".into()),
        })
    }

    fn method<'a>(&mut self, t: &mut Text<'a>, c: &Class) -> Res<Method> {
        let (flags, hidden) = self.flags(t, METHOD)?;
        let (true, idx) = self.member(c.ty, t)? else { return Err("that's not a method".into()) };
        let proto = self.methods.all[idx as usize][1] as usize;
        let sizes: Vec<u32> = self.protos.all[proto].1.iter().map(|p| 1 + matches!(self.descriptor(*p), b"J" | b"D") as u32).collect();
        // p0 is "this" when there is one
        let mut at = (flags & 8 == 0) as u32;
        let params: Vec<u32> = sizes.iter().map(|s| { at += s; at - s }).collect();
        if c.flags & 0x200 != 0 && flags & 0x400 == 0 && !matches!(&self.texts.all[self.methods.all[idx as usize][2] as usize][..], b"<clinit>") {
            // code in an interface
            self.needs = self.needs.max(37);
        }
        let mut m = Method { idx, flags, hidden, notes: vec![], params: params.iter().map(|_| vec![]).collect(), code: None };
        let mut code = Code { ins: at, names: vec![None; params.len()], ..Default::default() };
        let mut names = HashMap::<&'a str, u32>::new();
        let mut has_regs = false;
        loop {
            t.skip();
            if t.eat(":") {
                let l = label(&mut names, &mut code, t)?;
                if code.labels[l as usize].replace(code.body.len()).is_some() {
                    return Err("that label is there twice".into());
                }
                continue;
            }
            let here = code.body.len();
            let start = t.at;
            match t.word() {
                "" => return Err("there should be an instruction or a .end method here".into()),
                ".end" if t.eat_word("method") => break,
                ".end" if t.eat_word("local") => {
                    let e = Event::End(reg(t, &code)?);
                    code.events.push((here, e));
                }
                w @ (".locals" | ".registers") => {
                    let n = t.number()?;
                    let n = u32::try_from(n).ok().filter(|n| *n < 1 << 16).ok_or("that's too many registers")?;
                    code.regs = if w == ".locals" { n + code.ins } else { n };
                    if code.regs < code.ins || code.regs > 0xffff {
                        return Err("that doesn't work with the parameters it has".into());
                    }
                    has_regs = true;
                }
                w @ (".param" | ".parameter") => {
                    t.want("p")?;
                    let r = t.number()? as u32;
                    if w == ".parameter" {
                        return Err(".parameter is from very old versions of smali, it's .param now".into());
                    }
                    let i = params.iter().position(|p| *p == r).ok_or(format!("p{r} isn't where a parameter starts"))?;
                    if t.eat(",") {
                        let u = t.quoted('"')?;
                        code.names[i] = Some(self.text(&u));
                    }
                    let from = t.at;
                    let mut notes = vec![];
                    while t.eat_word(".annotation") {
                        notes.push(self.note(t)?);
                    }
                    if t.eat_word(".end") && (t.eat_word("param") || t.eat_word("parameter")) {
                        m.params[i] = notes;
                    } else {
                        // those are the method's
                        t.at = from;
                    }
                }
                ".annotation" => m.notes.push(self.note(t)?),
                ".prologue" => code.events.push((here, Event::Prologue)),
                ".epilogue" => code.events.push((here, Event::Epilogue)),
                ".line" => {
                    let n = t.number()? as u32;
                    code.events.push((here, Event::Line(n)));
                }
                ".source" => {
                    let u = t.quoted('"')?;
                    let e = Event::Source(self.text(&u));
                    code.events.push((here, e));
                }
                ".restart" if t.eat_word("local") => {
                    let e = Event::Restart(reg(t, &code)?);
                    code.events.push((here, e));
                }
                ".local" => {
                    let r = reg(t, &code)?;
                    t.want(",")?;
                    let maybe = |me: &mut All, t: &mut Text| Ok::<_, String>(if t.eat_word("null") { None } else { let u = t.quoted('"')?; Some(me.text(&u)) });
                    let name = maybe(self, t)?;
                    t.want(":")?;
                    let ty = self.ty(t)?;
                    let sig = if t.eat(",") { maybe(self, t)? } else { None };
                    code.events.push((here, Event::Local(r, name, ty, sig)));
                }
                w @ (".catch" | ".catchall") => {
                    let what = if w == ".catch" { Some(self.ty(t)?) } else { None };
                    let mut l = |t: &mut Text<'a>| {
                        t.want(":")?;
                        label(&mut names, &mut code, t)
                    };
                    t.want("{")?;
                    let from = l(t)?;
                    t.want("..")?;
                    let to = l(t)?;
                    t.want("}")?;
                    let go = l(t)?;
                    code.tries.push((from, to, what, go));
                }
                ".packed-switch" => {
                    let first = t.bits(32)? as i32;
                    let mut to = vec![];
                    while t.eat(":") {
                        to.push(label(&mut names, &mut code, t)?);
                    }
                    end(t, "packed-switch")?;
                    code.body.push(Item::Packed(first, to));
                }
                ".sparse-switch" => {
                    let mut to = vec![];
                    loop {
                        t.skip();
                        if t.peek() == b'.' {
                            break;
                        }
                        let k = t.bits(32)? as i32;
                        t.want("->")?;
                        t.want(":")?;
                        to.push((k, label(&mut names, &mut code, t)?));
                    }
                    end(t, "sparse-switch")?;
                    // phones look for them the quick way
                    to.sort_by_key(|x| x.0);
                    code.body.push(Item::Sparse(to));
                }
                ".array-data" => {
                    let width = t.number()? as usize;
                    if !matches!(width, 1 | 2 | 4 | 8) {
                        return Err("an array has 1, 2, 4 or 8 bytes for each".into());
                    }
                    let mut b = vec![];
                    loop {
                        t.skip();
                        if t.rest().starts_with(".end") {
                            break;
                        }
                        let v = if t.peek() == b'\'' { t.char()? as i64 } else { t.number()? };
                        // letters go up to 65535, so both ways to see it are fine
                        if width < 8 && (v < -(1 << (width * 8 - 1)) || v >= 1 << (width * 8)) {
                            return Err(format!("{v:#x} doesn't fit in there"));
                        }
                        b.extend_from_slice(&v.to_le_bytes()[..width]);
                    }
                    end(t, "array-data")?;
                    code.body.push(Item::Array(width, b));
                }
                w if !w.starts_with('.') => {
                    if !has_regs {
                        return Err("there has to be a .locals before the first instruction".into());
                    }
                    let x = self.op(w, t, &mut code, &mut names).map_err(|e| format!("{w}: {e}"))?;
                    code.body.push(Item::Op(x));
                }
                w => {
                    t.at = start;
                    return Err(format!("{w:?} doesn't mean anything here"));
                }
            }
        }
        if let Some((n, _)) = names.iter().find(|(_, i)| code.labels[**i as usize].is_none()) {
            return Err(format!("it goes to :{n}, but that isn't there"));
        }
        if has_regs || !code.body.is_empty() {
            if flags & 0x500 != 0 {
                return Err("something abstract or native can't have code".into());
            }
            if !code.body.iter().any(|x| matches!(x, Item::Op(_))) {
                return Err("there's no code in it".into());
            }
            m.code = Some(code);
        } else if flags & 0x500 == 0 {
            return Err("there's no code in it".into());
        }
        Ok(m)
    }

    fn op<'a>(&mut self, w: &str, t: &mut Text<'a>, code: &mut Code, names: &mut HashMap<&'a str, u32>) -> Res<Ins> {
        let op = op_code(w).ok_or("that's not an instruction")?;
        let f = OPS[op as usize].1;
        let mut x = Ins { op, ..Default::default() };
        let first = std::cell::Cell::new(true);
        let comma = |t: &mut Text| if first.take() { Ok(()) } else { t.want(",") };
        for (i, bits) in reg_bits(f).iter().enumerate() {
            comma(t)?;
            let r = reg(t, code)?;
            if r >> bits != 0 {
                return Err(format!("register {r} is too high for this one, it goes up to {}", (1 << bits) - 1));
            }
            x.regs[i] = r as u16;
        }
        match f {
            F::F35c(_) | F::F45cc => {
                t.want("{")?;
                while !t.eat("}") {
                    if x.n > 0 {
                        t.want(",")?;
                    }
                    let r = reg(t, code)?;
                    if x.n == 5 || r > 15 {
                        return Err("it can only hand over 5 registers up to v15, there's a /range one for more".into());
                    }
                    x.regs[x.n as usize] = r as u16;
                    x.n += 1;
                }
                first.set(false);
            }
            F::F3rc(_) | F::F4rcc => {
                t.want("{")?;
                if !t.eat("}") {
                    let from = reg(t, code)?;
                    let to = if t.eat("..") { reg(t, code)? } else { from };
                    t.want("}")?;
                    x.regs[0] = from as u16;
                    x.n = to.checked_sub(from).and_then(|n| u8::try_from(n + 1).ok()).ok_or("that range doesn't work")?;
                }
                first.set(false);
            }
            F::F11n | F::F21s | F::F22b | F::F22s | F::F31i | F::F51l => {
                comma(t)?;
                x.lit = t.bits(match f { F::F11n => 4, F::F22b => 8, F::F21s | F::F22s => 16, F::F31i => 32, _ => 64 })?;
            }
            F::F21h => {
                comma(t)?;
                x.lit = t.number()?;
                let (bits, all) = if op == 0x15 { (16, 32) } else { (48, 64) };
                if x.lit & ((1 << bits) - 1) != 0 || all == 32 && x.lit != x.lit as i32 as i64 {
                    return Err("only the highest 16 bits can be something else than 0".into());
                }
            }
            F::F10t | F::F20t | F::F30t | F::F21t | F::F22t | F::F31t => {
                comma(t)?;
                t.want(":")?;
                x.to = label(names, code, t)?;
            }
            _ => {}
        }
        if let Some(k) = kind(op) {
            comma(t)?;
            x.idx = match k {
                Kind::Str => {
                    let u = t.quoted('"')?;
                    self.text(&u)
                }
                Kind::Type => self.ty(t)?,
                Kind::Field => self.whole_member(false, t)?,
                Kind::Method => self.whole_member(true, t)?,
                Kind::Site => self.site(t)?,
                Kind::Handle => self.handle(t)?,
                Kind::Proto => self.proto(t)?,
            };
        }
        if matches!(f, F::F45cc | F::F4rcc) {
            comma(t)?;
            x.idx2 = self.proto(t)?;
        }
        self.needs = self.needs.max(match op { 0xfe | 0xff => 39, 0xfa | 0xfb => 38, _ => 0 });
        Ok(x)
    }
}

fn op_code(w: &str) -> Option<u8> {
    static ALL: std::sync::OnceLock<HashMap<&str, u8>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| (0..=255).map(|i| (op_name(i), i)).filter(|x| x.0 != "unknown").collect()).get(w).copied()
}

fn end(t: &mut Text, what: &str) -> Res<()> {
    if t.eat_word(".end") && t.eat_word(what) { Ok(()) } else { Err(format!("there should be a .end {what} here")) }
}

fn label<'a>(names: &mut HashMap<&'a str, u32>, code: &mut Code, t: &mut Text<'a>) -> Res<u32> {
    let n = t.name()?;
    Ok(*names.entry(n).or_insert_with(|| {
        code.labels.push(None);
        code.labels.len() as u32 - 1
    }))
}

/// v3, or p1 = the second one of the parameters
fn reg(t: &mut Text, code: &Code) -> Res<u32> {
    let param = t.eat("p");
    if !param && !t.eat("v") {
        return Err("there should be a register here".into());
    }
    let w = t.word();
    // v0..v3 without spaces
    let w = w.split("..").next().map(|x| { t.at -= w.len() - x.len(); x }).unwrap();
    let n: u32 = w.parse().map_err(|_| format!("{w:?} isn't the number of a register"))?;
    let r = if param { n.checked_add(code.regs - code.ins.min(code.regs)) } else { Some(n) };
    r.filter(|r| *r < code.regs).ok_or(format!("there's no register {}{n}, .locals is too small", if param { "p" } else { "v" }))
}

/// (name for errors, text) of every file to one .dex. version = 35 to 40, it gets a newer one when something in there needs it
pub fn read(files: &[(String, String)], version: u32) -> Res<Vec<u8>> {
    let mut all = All { needs: version.max(35), ..Default::default() };
    for (i, (n, s)) in files.iter().enumerate() {
        if i % 64 == 0 {
            crate::also(format_args!("reading {n}"));
        }
        let mut t = Text { s, at: 0 };
        all.class(&mut t, i).map_err(|e| format!("{n}:{}: {e}", s.as_bytes()[..t.at.min(s.len())].iter().filter(|c| **c == b'\n').count() + 1))?;
    }
    if all.classes.is_empty() {
        return Err("there's no smali in there".into());
    }
    all.write(files)
}

fn uleb(mut v: u32, b: &mut Vec<u8>) {
    while v > 0x7f {
        b.push(v as u8 | 0x80);
        v >>= 7;
    }
    b.push(v as u8);
}

fn sleb(mut v: i32, b: &mut Vec<u8>) {
    loop {
        let x = v as u8 & 0x7f;
        v >>= 7;
        if v == 0 && x & 0x40 == 0 || v == -1 && x & 0x40 != 0 {
            return b.push(x);
        }
        b.push(x | 0x80);
    }
}

/// old number -> new number, and the old numbers in their new order
fn sorted<T: Ord>(n: usize, key: impl Fn(usize) -> T) -> (Vec<u32>, Vec<usize>) {
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_cached_key(|i| key(*i));
    let mut new = vec![0; n];
    order.iter().enumerate().for_each(|(i, o)| new[*o] = i as u32);
    (new, order)
}

/// the new numbers
struct Ranks {
    texts: Vec<u32>,
    types: Vec<u32>,
    protos: Vec<u32>,
    fields: Vec<u32>,
    methods: Vec<u32>,
    sites: Vec<u32>,
    handles: Vec<u32>,
}

/// one kind of thing in the second half of the file: where the first one is, and how many
struct Part {
    kind: u16,
    n: u32,
    at: usize,
}

struct Out {
    /// what comes behind the lists at the start
    b: Vec<u8>,
    /// where that is in the file
    base: usize,
    parts: Vec<Part>,
    had: HashMap<(u16, Vec<u8>), u32>,
}

impl Out {
    fn begin(&mut self, kind: u16, align: usize) {
        while (self.base + self.b.len()) % align != 0 {
            self.b.push(0);
        }
        self.parts.push(Part { kind, n: 0, at: self.base + self.b.len() });
    }

    /// where it went. kinds that only have bytes in them share the ones that are the same
    fn add(&mut self, x: Vec<u8>, align: usize) -> u32 {
        let p = self.parts.last_mut().unwrap();
        let share = !matches!(p.kind, 0x2000 | 0x2001 | 0x2006);
        if let Some(at) = share.then(|| self.had.get(&(p.kind, x.clone()))).flatten() {
            return *at;
        }
        p.n += 1;
        while (self.base + self.b.len()) % align != 0 {
            self.b.push(0);
        }
        let at = (self.base + self.b.len()) as u32;
        self.b.extend_from_slice(&x);
        if share {
            self.had.insert((p.kind, x), at);
        }
        at
    }
}

fn words(all: impl IntoIterator<Item = u32>) -> Vec<u8> {
    all.into_iter().flat_map(|x| x.to_le_bytes()).collect()
}
fn shorts(all: impl IntoIterator<Item = u32>) -> Vec<u8> {
    all.into_iter().flat_map(|x| (x as u16).to_le_bytes()).collect()
}

impl Ranks {
    fn enc(&self, v: &Enc, b: &mut Vec<u8>) {
        // as short as it goes
        let whole = |kind: u8, v: i64, b: &mut Vec<u8>| {
            let n = (1..8).find(|n| v << (64 - n * 8) >> (64 - n * 8) == v).unwrap_or(8);
            b.push(kind | (n as u8 - 1) << 5);
            b.extend_from_slice(&v.to_le_bytes()[..n]);
        };
        let plain = |kind: u8, v: u32, b: &mut Vec<u8>| {
            let n = (1..4).find(|n| v >> (n * 8) == 0).unwrap_or(4);
            b.push(kind | (n as u8 - 1) << 5);
            b.extend_from_slice(&v.to_le_bytes()[..n]);
        };
        // these lose the zeros at the start
        let float = |kind: u8, x: &[u8], b: &mut Vec<u8>| {
            let x = &x[x.iter().position(|x| *x != 0).unwrap_or(x.len() - 1)..];
            b.push(kind | (x.len() as u8 - 1) << 5);
            b.extend_from_slice(x);
        };
        match v {
            Enc::Byte(v) => whole(0, *v as i64, b),
            Enc::Short(v) => whole(2, *v as i64, b),
            Enc::Char(v) => plain(3, *v as u32, b),
            Enc::Int(v) => whole(4, *v as i64, b),
            Enc::Long(v) => whole(6, *v, b),
            Enc::Float(v) => float(0x10, &v.to_le_bytes(), b),
            Enc::Double(v) => float(0x11, &v.to_le_bytes(), b),
            Enc::Idx(k, i) => {
                let i = *i as usize;
                plain(*k, match k { 0x15 => self.protos[i], 0x16 => self.handles[i], 0x17 => self.texts[i], 0x18 => self.types[i], 0x1a => self.methods[i], _ => self.fields[i] }, b)
            }
            Enc::Array(all) => {
                b.push(0x1c);
                self.array(all, b);
            }
            Enc::Sub(ty, all) => {
                b.push(0x1d);
                self.pairs(*ty, all, b);
            }
            Enc::Null => b.push(0x1e),
            Enc::Bool(v) => b.push(0x1f | (*v as u8) << 5),
        }
    }

    fn array(&self, all: &[Enc], b: &mut Vec<u8>) {
        uleb(all.len() as u32, b);
        all.iter().for_each(|v| self.enc(v, b));
    }

    fn pairs(&self, ty: u32, all: &[(u32, Enc)], b: &mut Vec<u8>) {
        uleb(self.types[ty as usize], b);
        uleb(all.len() as u32, b);
        let mut all: Vec<_> = all.iter().map(|(n, v)| (self.texts[*n as usize], v)).collect();
        all.sort_by_key(|x| x.0);
        for (n, v) in all {
            uleb(n, b);
            self.enc(v, b);
        }
    }

    /// the register, method and so on of one instruction, as units
    fn op(&self, x: &Ins, to: i64, u: &mut Vec<u16>) -> Res<()> {
        let f = OPS[x.op as usize].1;
        let [a, b, c, d, e] = x.regs;
        let i = x.idx as usize;
        let idx = match kind(x.op) {
            None => 0,
            Some(Kind::Str) => self.texts[i],
            Some(Kind::Type) => self.types[i],
            Some(Kind::Field) => self.fields[i],
            Some(Kind::Method) => self.methods[i],
            Some(Kind::Site) => self.sites[i],
            Some(Kind::Handle) => self.handles[i],
            Some(Kind::Proto) => self.protos[i],
        };
        if !matches!(f, F::F31c) && idx > 0xffff {
            return Err("there's too much in here for one .dex".into());
        }
        let far = "it's too far away for that kind of jump";
        let to16 = || i16::try_from(to).map(|x| x as u16).map_err(|_| far.to_string());
        let (op, lit, to32, idx32) = (x.op as u16, x.lit as u64, to as i32 as u32, idx);
        let idx = idx as u16;
        let n = x.n as u16;
        match f {
            F::Unknown | F::F10x => u.push(op),
            F::F12x => u.push(op | a << 8 | b << 12),
            F::F11n => u.push(op | a << 8 | (lit as u16 & 15) << 12),
            F::F11x => u.push(op | a << 8),
            F::F10t => u.push(op | (i8::try_from(to).map_err(|_| far)? as u8 as u16) << 8),
            F::F20t => u.extend([op, to16()?]),
            F::F30t => u.extend([op, to32 as u16, (to32 >> 16) as u16]),
            F::F22x => u.extend([op | a << 8, b]),
            F::F21t => u.extend([op | a << 8, to16()?]),
            F::F21s => u.extend([op | a << 8, lit as u16]),
            F::F21h => u.extend([op | a << 8, (lit >> if x.op == 0x15 { 16 } else { 48 }) as u16]),
            F::F21c(_) => u.extend([op | a << 8, idx]),
            F::F23x => u.extend([op | a << 8, b | c << 8]),
            F::F22b => u.extend([op | a << 8, b | (lit as u8 as u16) << 8]),
            F::F22t => u.extend([op | a << 8 | b << 12, to16()?]),
            F::F22s => u.extend([op | a << 8 | b << 12, lit as u16]),
            F::F22c(_) => u.extend([op | a << 8 | b << 12, idx]),
            F::F31t => u.extend([op | a << 8, to32 as u16, (to32 >> 16) as u16]),
            F::F31i => u.extend([op | a << 8, lit as u16, (lit >> 16) as u16]),
            F::F31c => u.extend([op | a << 8, idx32 as u16, (idx32 >> 16) as u16]),
            F::F32x => u.extend([op, a, b]),
            F::F35c(_) | F::F45cc => u.extend([op | e << 8 | n << 12, idx, a | b << 4 | c << 8 | d << 12]),
            F::F3rc(_) | F::F4rcc => u.extend([op | n << 8, idx, a]),
            F::F51l => u.extend([op | a << 8, lit as u16, (lit >> 16) as u16, (lit >> 32) as u16, (lit >> 48) as u16]),
        }
        if matches!(f, F::F45cc | F::F4rcc) {
            u.push(self.protos[x.idx2 as usize] as u16);
        }
        Ok(())
    }

    fn debug(&self, c: &Code, at: &[u32]) -> Option<Vec<u8>> {
        if c.events.is_empty() && c.names.iter().all(|n| n.is_none()) {
            return None;
        }
        let mut b = vec![];
        let mut line = c.events.iter().find_map(|e| if let Event::Line(n) = e.1 { Some(n) } else { None }).unwrap_or(0);
        let maybe = |i: Option<u32>, b: &mut Vec<u8>| uleb(i.map_or(0, |i| self.texts[i as usize] + 1), b);
        uleb(line, &mut b);
        uleb(c.names.len() as u32, &mut b);
        c.names.iter().for_each(|n| maybe(*n, &mut b));
        let mut pc = 0;
        for (i, e) in &c.events {
            let mut by = at[*i] - pc;
            pc = at[*i];
            if let Event::Line(n) = e {
                // both in one byte when they're small
                let mut up = n.wrapping_sub(line) as i32;
                line = *n;
                if !(-4..=10).contains(&up) {
                    b.push(2);
                    sleb(up, &mut b);
                    up = 0;
                }
                if by as i64 * 15 + up as i64 + 14 > 255 {
                    b.push(1);
                    uleb(by, &mut b);
                    by = 0;
                }
                b.push((by * 15) as u8 + (up + 14) as u8);
                continue;
            }
            if by > 0 {
                b.push(1);
                uleb(by, &mut b);
            }
            match e {
                Event::Local(r, name, ty, sig) => {
                    b.push(3 + sig.is_some() as u8);
                    uleb(*r, &mut b);
                    maybe(*name, &mut b);
                    uleb(self.types[*ty as usize] + 1, &mut b);
                    if sig.is_some() {
                        maybe(*sig, &mut b);
                    }
                }
                Event::End(r) | Event::Restart(r) => {
                    b.push(if matches!(e, Event::End(_)) { 5 } else { 6 });
                    uleb(*r, &mut b);
                }
                Event::Prologue => b.push(7),
                Event::Epilogue => b.push(8),
                Event::Source(s) => {
                    b.push(9);
                    maybe(Some(*s), &mut b);
                }
                Event::Line(_) => unreachable!(),
            }
        }
        b.push(0);
        Some(b)
    }

    /// everything but where the debug info is
    fn code(&self, c: &mut Code) -> Res<(Vec<u8>, Option<Vec<u8>>)> {
        for x in &mut c.body {
            if let Item::Op(x) = x {
                // more texts than fit in 16 bits
                if x.op == 0x1a && self.texts[x.idx as usize] > 0xffff {
                    x.op = 0x1b;
                }
            }
        }
        // where everything is. a goto that doesn't reach gets longer, and that moves everything behind it
        let mut at = vec![0u32; c.body.len() + 1];
        let target = |c: &Code, at: &[u32], l: u32| {
            let i = c.labels[l as usize].unwrap();
            // a list can have one empty unit in front of it
            at[i] + matches!(c.body.get(i), Some(Item::Packed(..) | Item::Sparse(_) | Item::Array(..))) as u32 * (at[i] & 1)
        };
        loop {
            for i in 0..c.body.len() {
                at[i + 1] = at[i] + match &c.body[i] {
                    Item::Op(x) => size(OPS[x.op as usize].1) as u32,
                    Item::Packed(_, to) => 4 + to.len() as u32 * 2 + (at[i] & 1),
                    Item::Sparse(to) => 2 + to.len() as u32 * 4 + (at[i] & 1),
                    Item::Array(_, b) => 4 + b.len().div_ceil(2) as u32 + (at[i] & 1),
                };
            }
            let mut longer = vec![];
            for (i, x) in c.body.iter().enumerate() {
                if let Item::Op(x @ Ins { op: 0x28 | 0x29, .. }) = x {
                    let by = target(c, &at, x.to) as i64 - at[i] as i64;
                    if x.op == 0x28 && i8::try_from(by).is_err() || i16::try_from(by).is_err() {
                        longer.push(i);
                    }
                }
            }
            if longer.is_empty() {
                break;
            }
            for i in longer {
                if let Item::Op(x) = &mut c.body[i] {
                    x.op += 1;
                }
            }
        }
        // jumps in a list start at the switch, not at the list
        let mut from = HashMap::new();
        for (i, x) in c.body.iter().enumerate() {
            if let Item::Op(x) = x {
                let list = c.labels.get(x.to as usize).copied().flatten().and_then(|i| c.body.get(i));
                let fits = match x.op {
                    0x26 => matches!(list, Some(Item::Array(..))),
                    0x2b => matches!(list, Some(Item::Packed(..))),
                    0x2c => matches!(list, Some(Item::Sparse(_))),
                    _ => true,
                };
                if !fits {
                    return Err(format!("{} goes to something that isn't its list", op_name(x.op)));
                }
                if matches!(x.op, 0x2b | 0x2c) && from.insert(c.labels[x.to as usize].unwrap(), at[i]).is_some() {
                    return Err("two switches can't share a list, make a copy of it".into());
                }
            }
        }
        let (mut u, mut outs) = (Vec::<u16>::with_capacity(*at.last().unwrap() as usize), 0);
        for (i, x) in c.body.iter().enumerate() {
            if !matches!(x, Item::Op(_)) && at[i] & 1 == 1 {
                u.push(0);
            }
            let long = |v: i32| [v as u16, (v >> 16) as u16];
            let by = |l: &u32| Ok::<_, String>(target(c, &at, *l).wrapping_sub(*from.get(&i).ok_or("a list that belongs to no switch")?) as i32);
            match x {
                Item::Op(x) => {
                    let jumps = matches!(OPS[x.op as usize].1, F::F10t | F::F20t | F::F30t | F::F21t | F::F22t | F::F31t);
                    let to = if jumps { target(c, &at, x.to) as i64 - at[i] as i64 } else { 0 };
                    self.op(x, to, &mut u).map_err(|e| format!("{}: {e}", op_name(x.op)))?;
                    if matches!(x.op, 0x24 | 0x25 | 0x6e..=0x78 | 0xfa..=0xfd) {
                        outs = outs.max(x.n as u32);
                    }
                }
                Item::Packed(first, to) => {
                    u.extend([0x100, u16::try_from(to.len()).map_err(|_| "a switch can only have 65535 of them")?]);
                    u.extend(long(*first));
                    for l in to {
                        u.extend(long(by(l)?));
                    }
                }
                Item::Sparse(to) => {
                    u.extend([0x200, u16::try_from(to.len()).map_err(|_| "a switch can only have 65535 of them")?]);
                    to.iter().for_each(|x| u.extend(long(x.0)));
                    for x in to {
                        u.extend(long(by(&x.1)?));
                    }
                }
                Item::Array(width, b) => {
                    u.extend([0x300, *width as u16]);
                    u.extend(long((b.len() / width) as i32));
                    u.extend(b.chunks(2).map(|x| x[0] as u16 | (x.get(1).copied().unwrap_or(0) as u16) << 8));
                }
            }
        }
        let (tries, handlers) = self.tries(c, &at)?;
        let mut b = shorts([c.regs, c.ins, outs, tries.len() as u32]);
        // the debug info goes in there later
        b.extend(words([0, u.len() as u32]));
        b.extend(u.iter().flat_map(|x| x.to_le_bytes()));
        if !tries.is_empty() {
            b.resize(b.len().next_multiple_of(4), 0);
            for (from, n, h) in tries {
                b.extend(from.to_le_bytes());
                b.extend(shorts([n, h]));
            }
            b.extend(handlers);
        }
        Ok((b, self.debug(c, &at)))
    }

    /// (from, how long, where its handlers are) and all handlers. they can lie on top of each other in the text, but not in a .dex
    #[allow(clippy::type_complexity)]
    fn tries(&self, c: &Code, at: &[u32]) -> Res<(Vec<(u32, u32, u32)>, Vec<u8>)> {
        let place = |l: u32| at[c.labels[l as usize].unwrap()];
        // same from and to = one try
        let mut all: Vec<(u32, u32, Vec<(Option<u32>, u32)>)> = vec![];
        for (from, to, what, go) in &c.tries {
            let (from, to, x) = (place(*from), place(*to), (what.map(|t| self.types[t as usize]), place(*go)));
            if from >= to {
                return Err("a .catch that ends before it starts".into());
            }
            if x.1 == *at.last().unwrap() {
                return Err("a .catch that goes to the end of everything".into());
            }
            match all.last_mut().filter(|l| (l.0, l.1) == (from, to)) {
                Some(l) => l.2.push(x),
                None => all.push((from, to, vec![x])),
            }
        }
        let mut order: Vec<usize> = (0..all.len()).collect();
        order.sort_by_key(|i| all[*i].0);
        if order.windows(2).any(|w| all[w[0]].1 > all[w[1]].0) {
            let edges: Vec<u32> = all.iter().flat_map(|x| [x.0, x.1]).collect::<BTreeSet<_>>().into_iter().collect();
            if edges.len() * all.len() > 50_000_000 {
                return Err("too many .catch on top of each other".into());
            }
            // whose it is, so the same ones next to each other stay one
            let mut cut: Vec<(u32, u32, Vec<usize>)> = vec![];
            for w in edges.windows(2) {
                let who: Vec<usize> = (0..all.len()).filter(|i| all[*i].0 <= w[0] && w[1] <= all[*i].1).collect();
                match cut.last_mut().filter(|l| l.1 == w[0] && l.2 == who) {
                    Some(l) => l.1 = w[1],
                    None if who.is_empty() => {}
                    None => cut.push((w[0], w[1], who)),
                }
            }
            all = cut.into_iter().map(|(a, b, who)| (a, b, who.into_iter().flat_map(|i| all[i].2.clone()).collect())).collect();
        } else {
            all = order.iter().map(|i| all[*i].clone()).collect();
        }
        let (mut tries, mut lists) = (vec![], Pool::<Vec<u8>>::default());
        for (from, to, handlers) in all {
            let mut b = vec![];
            // the first one that fits gets it, so nothing behind "everything" counts
            let every = handlers.iter().position(|h| h.0.is_none());
            let typed = &handlers[..every.unwrap_or(handlers.len())];
            sleb(if every.is_some() { -(typed.len() as i32) } else { typed.len() as i32 }, &mut b);
            for (ty, go) in typed {
                uleb(ty.unwrap(), &mut b);
                uleb(*go, &mut b);
            }
            if let Some(i) = every {
                uleb(handlers[i].1, &mut b);
            }
            let list = lists.add(b);
            let mut from = from;
            while from < to {
                let n = (to - from).min(0xffff);
                tries.push((from, n, list));
                from += n;
            }
        }
        if tries.len() > 0xffff {
            return Err("too many .catch for one method".into());
        }
        let (mut b, mut places) = (vec![], vec![]);
        uleb(lists.all.len() as u32, &mut b);
        for l in lists.all {
            places.push(b.len() as u32);
            b.extend(l);
        }
        if places.last().is_some_and(|p| *p > 0xffff) {
            return Err("too many .catch for one method".into());
        }
        Ok((tries.into_iter().map(|(a, n, l)| (a, n, places[l as usize])).collect(), b))
    }

    /// where a list of annotations went, 0 = there are none
    fn notes(&self, all: &[Note], items: &HashMap<*const Note, u32>, o: &mut Out) -> u32 {
        if all.is_empty() {
            return 0;
        }
        let mut list: Vec<(u32, u32)> = all.iter().map(|n| (self.types[n.ty as usize], items[&(n as *const Note)])).collect();
        list.sort();
        o.add(words([list.len() as u32].into_iter().chain(list.iter().map(|x| x.1))), 4)
    }
}

impl Class {
    fn all_notes(&self) -> impl Iterator<Item = &Vec<Note>> {
        let m = self.methods.iter().flatten();
        std::iter::once(&self.notes).chain(self.fields.iter().flatten().map(|f| &f.notes)).chain(m.flat_map(|m| std::iter::once(&m.notes).chain(&m.params)))
    }
}

impl All {
    fn write(mut self, files: &[(String, String)]) -> Res<Vec<u8>> {
        // "VIL": a proto also has a short version of itself
        let short: Vec<u32> = (0..self.protos.all.len()).map(|i| {
            let (ret, params) = &self.protos.all[i];
            let s = [ret].into_iter().chain(params).map(|t| match self.descriptor(*t)[0] { b'[' => b'L', c => c }).collect();
            self.texts.add(s)
        }).collect();
        crate::also("sorting everything");
        let (texts, text_order) = sorted(self.texts.all.len(), |i| units(&self.texts.all[i]).unwrap());
        let (types, type_order) = sorted(self.types.all.len(), |i| texts[self.types.all[i] as usize]);
        let (protos, proto_order) = sorted(self.protos.all.len(), |i| {
            let (ret, params) = &self.protos.all[i];
            (types[*ret as usize], params.iter().map(|p| types[*p as usize]).collect::<Vec<_>>())
        });
        let (fields, field_order) = sorted(self.fields.all.len(), |i| {
            let [c, t, n] = self.fields.all[i].map(|x| x as usize);
            (types[c], texts[n], types[t])
        });
        let (methods, method_order) = sorted(self.methods.all.len(), |i| {
            let [c, p, n] = self.methods.all[i].map(|x| x as usize);
            (types[c], texts[n], protos[p])
        });
        // these can be in any order, so they keep the one they had
        let (sites, site_order) = sorted(self.sites.all.len(), |i| (self.sites.all[i].0, i));
        for (what, n) in [("types", types.len()), ("protos", protos.len()), ("fields", fields.len()), ("methods", methods.len()), ("method handles", self.handles.all.len()), ("call sites", sites.len())] {
            if n > 1 << 16 {
                return Err(format!("that's {n} {what}, one .dex can only have 65536. move some classes to another folder"));
            }
        }
        let (handles, handle_order) = sorted(self.handles.all.len(), |i| {
            let (kind, i) = self.handles.all[i];
            (kind, if kind < 4 { fields[i as usize] } else { methods[i as usize] })
        });
        let r = Ranks { texts, types, protos, fields, methods, sites, handles };

        // a class has to come after the ones it's made from
        let mut by_type: HashMap<u32, usize> = HashMap::new();
        for (i, c) in self.classes.iter().enumerate() {
            if let Some(other) = by_type.insert(c.ty, i) {
                return Err(format!("{} and {} have the same class in them", files[self.classes[other].file].0, files[c.file].0));
            }
        }
        let (_, start) = sorted(self.classes.len(), |i| r.types[self.classes[i].ty as usize]);
        let (mut order, mut seen) = (vec![], vec![false; self.classes.len()]);
        for i in start {
            // (class, its parents were done already)
            let mut todo = vec![(i, false)];
            while let Some((i, done)) = todo.pop() {
                if done {
                    order.push(i);
                } else if !std::mem::replace(&mut seen[i], true) {
                    todo.push((i, true));
                    let c = &self.classes[i];
                    todo.extend(c.interfaces.iter().rev().chain(&c.parent).filter_map(|t| by_type.get(t)).map(|i| (*i, false)));
                }
            }
        }
        for c in &mut self.classes {
            let name = &files[c.file].0;
            c.fields.iter_mut().for_each(|f| f.sort_by_key(|f| r.fields[f.idx as usize]));
            c.methods.iter_mut().for_each(|m| m.sort_by_key(|m| r.methods[m.idx as usize]));
            if c.fields.iter().any(|f| f.windows(2).any(|w| w[0].idx == w[1].idx)) || c.methods.iter().any(|m| m.windows(2).any(|w| w[0].idx == w[1].idx)) {
                return Err(format!("{name}: something is in there twice"));
            }
        }

        let sizes = [(self.texts.all.len(), 4), (self.types.all.len(), 4), (self.protos.all.len(), 12), (self.fields.all.len(), 8), (self.methods.all.len(), 8), (order.len(), 32), (self.sites.all.len(), 4), (self.handles.all.len(), 8)];
        let mut lists = vec![];
        let mut at = 0x70;
        for (n, size) in sizes {
            lists.push((n as u32, at as u32));
            at += n * size;
        }
        let base = at;
        let mut o = Out { b: vec![], base, parts: vec![], had: HashMap::new() };

        o.begin(0x1001, 4);
        let type_list = |all: &[u32], o: &mut Out| {
            if all.is_empty() {
                return 0;
            }
            let mut b = words([all.len() as u32]);
            b.extend(shorts(all.iter().map(|t| r.types[*t as usize])));
            o.add(b, 4)
        };
        let params: Vec<u32> = proto_order.iter().map(|i| type_list(&self.protos.all[*i].1, &mut o)).collect();
        let interfaces: Vec<u32> = order.iter().map(|i| type_list(&self.classes[*i].interfaces, &mut o)).collect();

        // the code says where its debug info is, so that one goes first
        let mut codes: HashMap<u32, (Vec<u8>, Option<Vec<u8>>)> = HashMap::new();
        for i in &order {
            crate::also("writing the code");
            let c = &mut self.classes[*i];
            for m in c.methods.iter_mut().flatten() {
                if let Some(code) = &mut m.code {
                    let name = String::from_utf8_lossy(&self.texts.all[self.methods.all[m.idx as usize][2] as usize]);
                    codes.insert(m.idx, r.code(code).map_err(|e| format!("{}: {name}: {e}", files[c.file].0))?);
                }
            }
        }
        let each_method = || order.iter().flat_map(|i| self.classes[*i].methods.iter().flatten().map(|m| m.idx));
        o.begin(0x2003, 1);
        for m in each_method() {
            if let Some((b, Some(d))) = codes.get_mut(&m) {
                let at = o.add(std::mem::take(d), 1);
                b[8..12].copy_from_slice(&at.to_le_bytes());
            }
        }
        o.begin(0x2001, 4);
        let code_at: HashMap<u32, u32> = each_method().filter_map(|m| Some((m, o.add(codes.remove(&m)?.0, 4)))).collect();

        o.begin(0x2004, 1);
        let mut items = HashMap::new();
        for c in order.iter().map(|i| &self.classes[*i]) {
            for list in c.all_notes() {
                let mut had = BTreeSet::new();
                for n in list {
                    if !had.insert(n.ty) {
                        return Err(format!("{}: the same annotation twice on one thing", files[c.file].0));
                    }
                    let mut b = vec![n.seen];
                    r.pairs(n.ty, &n.all, &mut b);
                    items.insert(n as *const Note, o.add(b, 1));
                }
            }
        }
        o.begin(0x1003, 4);
        let mut sets: HashMap<*const Vec<Note>, u32> = HashMap::new();
        for c in order.iter().map(|i| &self.classes[*i]) {
            sets.extend(c.all_notes().map(|n| (n as *const _, r.notes(n, &items, &mut o))));
        }
        o.begin(0x1002, 4);
        let mut refs = HashMap::new();
        for m in order.iter().flat_map(|i| self.classes[*i].methods.iter().flatten()) {
            if m.params.iter().any(|p| !p.is_empty()) {
                let b = words([m.params.len() as u32].into_iter().chain(m.params.iter().map(|p| sets[&(p as *const _)])));
                refs.insert(m.idx, o.add(b, 4));
            }
        }
        o.begin(0x2006, 4);
        let notes: Vec<u32> = order.iter().map(|i| {
            let c = &self.classes[*i];
            let on = |all: Vec<(u32, u32)>| all.into_iter().filter(|x| x.1 != 0).collect::<Vec<_>>();
            let mut f = on(c.fields.iter().flatten().map(|f| (r.fields[f.idx as usize], sets[&(&f.notes as *const _)])).collect());
            let mut m = on(c.methods.iter().flatten().map(|m| (r.methods[m.idx as usize], sets[&(&m.notes as *const _)])).collect());
            let mut p = on(c.methods.iter().flatten().map(|m| (r.methods[m.idx as usize], refs.get(&m.idx).copied().unwrap_or(0))).collect());
            [&mut f, &mut m, &mut p].into_iter().for_each(|x| x.sort());
            let own = sets[&(&c.notes as *const _)];
            if own == 0 && f.is_empty() && m.is_empty() && p.is_empty() {
                return 0;
            }
            let head = [own, f.len() as u32, m.len() as u32, p.len() as u32];
            o.add(words(head.into_iter().chain(f.into_iter().chain(m).chain(p).flat_map(|x| [x.0, x.1]))), 4)
        }).collect();

        o.begin(0x2002, 1);
        let text_at: Vec<u32> = text_order.iter().map(|i| {
            let t = &self.texts.all[*i];
            let mut b = vec![];
            uleb(units(t).unwrap().len() as u32, &mut b);
            b.extend(t);
            b.push(0);
            o.add(b, 1)
        }).collect();

        o.begin(0x2005, 1);
        let values: Vec<u32> = order.iter().map(|i| {
            let f = &self.classes[*i].fields[0];
            let n = f.iter().rposition(|f| f.value.is_some()).map_or(0, |i| i + 1);
            if n == 0 {
                return 0;
            }
            let all: Vec<Enc> = f[..n].iter().map(|f| f.value.clone().unwrap_or_else(|| match self.descriptor(self.fields.all[f.idx as usize][1]) {
                b"Z" => Enc::Bool(false),
                b"B" => Enc::Byte(0),
                b"S" => Enc::Short(0),
                b"C" => Enc::Char(0),
                b"I" => Enc::Int(0),
                b"J" => Enc::Long(0),
                b"F" => Enc::Float(0),
                b"D" => Enc::Double(0),
                _ => Enc::Null,
            })).collect();
            let mut b = vec![];
            r.array(&all, &mut b);
            o.add(b, 1)
        }).collect();
        let site_at: Vec<u32> = site_order.iter().map(|i| {
            let mut b = vec![];
            r.array(&self.sites.all[*i].1, &mut b);
            o.add(b, 1)
        }).collect();

        o.begin(0x2000, 1);
        let data: Vec<u32> = order.iter().map(|i| {
            let c = &self.classes[*i];
            if c.fields.iter().all(|f| f.is_empty()) && c.methods.iter().all(|m| m.is_empty()) {
                return 0;
            }
            let mut b = vec![];
            c.fields.iter().map(|f| f.len()).chain(c.methods.iter().map(|m| m.len())).for_each(|n| uleb(n as u32, &mut b));
            for list in &c.fields {
                let mut last = 0;
                for f in list {
                    let i = r.fields[f.idx as usize];
                    uleb(i - last, &mut b);
                    uleb(f.flags, &mut b);
                    last = i;
                }
            }
            for list in &c.methods {
                let mut last = 0;
                for m in list {
                    let i = r.methods[m.idx as usize];
                    uleb(i - last, &mut b);
                    uleb(m.flags, &mut b);
                    uleb(code_at.get(&m.idx).copied().unwrap_or(0), &mut b);
                    last = i;
                }
            }
            o.add(b, 1)
        }).collect();

        let hidden: Vec<Vec<Option<u32>>> = order.iter().map(|i| {
            let c = &self.classes[*i];
            c.fields.iter().flatten().map(|f| f.hidden).chain(c.methods.iter().flatten().map(|m| m.hidden)).collect()
        }).collect();
        if hidden.iter().flatten().any(|h| h.is_some()) {
            o.begin(0xf000, 4);
            let (mut offs, mut b) = (vec![0], vec![]);
            for h in &hidden {
                if h.iter().all(|h| h.is_none()) {
                    offs.push(0);
                    continue;
                }
                offs.push((4 + hidden.len() * 4 + b.len()) as u32);
                h.iter().for_each(|h| uleb(h.unwrap_or(0), &mut b));
            }
            offs[0] = (offs.len() * 4 + b.len()) as u32;
            o.add([words(offs), b].concat(), 4);
        }

        o.begin(0x1000, 4);
        let map_at = o.parts.last().unwrap().at;
        let mut map: Vec<(u32, u32, u32)> = vec![(0, 1, 0)];
        map.extend(lists.iter().enumerate().filter(|(_, l)| l.0 > 0).map(|(i, l)| (i as u32 + 1, l.0, l.1)));
        map.extend(o.parts.iter().filter(|p| p.n > 0).map(|p| (p.kind as u32, p.n, p.at as u32)));
        map.push((0x1000, 1, map_at as u32));
        o.b.extend(words([map.len() as u32].into_iter().chain(map.into_iter().flat_map(|x| [x.0, x.1, x.2]))));

        let mut b = format!("dex\n{:03}\0", self.needs).into_bytes();
        b.resize(0x20, 0);
        let all = base + o.b.len();
        if u32::try_from(all).is_err() {
            return Err("that's too big for a .dex".into());
        }
        let at = |l: (u32, u32)| if l.0 == 0 { [0, 0] } else { [l.0, l.1] };
        b.extend(words([all as u32, 0x70, 0x12345678, 0, 0, map_at as u32]));
        b.extend(words(lists[..6].iter().flat_map(|l| at(*l))));
        b.extend(words([o.b.len() as u32, base as u32]));
        b.extend(words(text_at));
        b.extend(words(type_order.iter().map(|i| r.texts[self.types.all[*i] as usize])));
        for (i, params) in proto_order.iter().zip(params) {
            b.extend(words([r.texts[short[*i] as usize], r.types[self.protos.all[*i].0 as usize], params]));
        }
        for i in &field_order {
            let [c, t, n] = self.fields.all[*i].map(|x| x as usize);
            b.extend(shorts([r.types[c], r.types[t]]));
            b.extend(words([r.texts[n]]));
        }
        for i in &method_order {
            let [c, p, n] = self.methods.all[*i].map(|x| x as usize);
            b.extend(shorts([r.types[c], r.protos[p]]));
            b.extend(words([r.texts[n]]));
        }
        for (k, i) in order.iter().enumerate() {
            let c = &self.classes[*i];
            b.extend(words([r.types[c.ty as usize], c.flags, c.parent.map_or(u32::MAX, |p| r.types[p as usize]), interfaces[k], c.source.map_or(u32::MAX, |s| r.texts[s as usize]), notes[k], data[k], values[k]]));
        }
        b.extend(words(site_at));
        for (kind, i) in handle_order.iter().map(|i| self.handles.all[*i]) {
            let i = i as usize;
            b.extend(shorts([kind as u32, 0, if kind < 4 { r.fields[i] } else { r.methods[i] }, 0]));
        }
        debug_assert_eq!(b.len(), base);
        b.extend(o.b);
        let sha = Sha1::digest(&b[32..]);
        b[12..32].copy_from_slice(&sha);
        let sum = crate::proof::adler32(&b[12..]);
        b[8..12].copy_from_slice(&sum.to_le_bytes());
        Ok(b)
    }
}

#[cfg(test)]
mod tests {
    use crate::smali::write;

    const DEX: &[u8] = include_bytes!("../tests/fake/smali/app.dex");

    fn random() -> impl FnMut() -> usize {
        let mut n = 7u32;
        move || {
            n ^= n << 13;
            n ^= n >> 17;
            n ^= n << 5;
            n as usize
        }
    }

    /// a few bytes wrong: never a panic or something endless, and what can be written down means the same after going back
    #[test]
    fn broken_dex() {
        let mut random = random();
        let mut fine = 0;
        for i in 0..1500 {
            let mut b = DEX.to_vec();
            for _ in 0..random() % 3 + 1 {
                // the lists at the start more often, there's more to break
                let at = random() % if i % 2 == 0 { b.len() - 4 } else { 5000 };
                match random() % 4 {
                    0 => b[at..at + 4].fill(0xff),
                    1 => b[at / 4 * 4..at / 4 * 4 + 4].copy_from_slice(&(random() as u32 % 12000).to_le_bytes()),
                    2 => b.truncate(at.max(200)),
                    _ => b[at] = random() as u8,
                }
                b.resize(DEX.len(), 0);
            }
            let Ok(text) = write(&b) else { continue };
            assert!(text.iter().map(|t| t.1.len()).sum::<usize>() < 60 * b.len() + (1 << 25));
            if let Ok(again) = super::read(&text, 35) {
                fine += 1;
                let new = write(&again).unwrap();
                assert_eq!(super::read(&new, 35).unwrap(), again);
            }
        }
        assert!(fine > 100, "{fine}");
    }

    #[test]
    fn broken_text() {
        let good = write(DEX).unwrap();
        let mut random = random();
        for _ in 0..1500 {
            let mut t = good[random() % good.len()].clone();
            let mut b = std::mem::take(&mut t.1).into_bytes();
            for _ in 0..random() % 3 + 1 {
                let at = random() % b.len();
                match random() % 4 {
                    0 => b.truncate(at + 1),
                    1 => b[at] = b" \n.:;,{}(\"'-0x9vpL[`#"[random() % 21],
                    2 => drop(b.remove(at.min(b.len() - 1))),
                    _ => {
                        let part = b[at..(at + random() % 60).min(b.len())].to_vec();
                        let to = random() % b.len();
                        b.splice(to..to, part);
                    }
                }
                if b.is_empty() {
                    b.push(b'.');
                }
            }
            t.1 = String::from_utf8_lossy(&b).into_owned();
            if let Ok(b) = super::read(&[t], 35) {
                write(&b).unwrap();
            }
        }
    }
}
