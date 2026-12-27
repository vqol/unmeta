//! runs a bit of the app's own java code, for when a lib asks java for its key. only knows numbers, texts and arrays, and the
//! few things of java's own that keys get made with. anything else is an error, it never makes up an answer.
//! nothing in here can reach the real machine: there are no files, no network and no clock
use crate::{dex::{u16at, uleb, Dex}, elf::u32at, smali::units};
use md5::{Digest, Md5};
use sha1::Sha1;
use sha2::Sha256;
use std::rc::Rc;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::Instant;

/// what goes in and what comes out
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Val {
    Num(i64),
    Null,
    Text(Vec<u16>),
    /// what's in it ('B', 'C', 'I'..) and all of it
    Nums(u8, Vec<i64>),
}

/// a method, or a field without the brackets: class, name, what it takes and gives
type Who = (String, String, String);

/// all of the app's java code
#[derive(Default)]
pub struct App {
    dexes: Vec<Vec<u8>>,
    known: Mutex<HashMap<(Who, Vec<Val>), Result<Val, String>>>,
}

const STEPS: u64 = 2_000_000;
const DEPTH: usize = 64;
/// everything it makes together
const ROOM: usize = 32 << 20;
const NATIVE: u32 = 0x100;
const STATIC: u32 = 8;
const PRIVATE: u32 = 2;

/// how something gets called. only Virtual ones care what the thing really is
#[derive(Clone, Copy, PartialEq)]
enum How {
    Static,
    Direct,
    Virtual,
}

type Res<T> = Result<T, String>;

mod hidden;

/// what's in a register. null is 0, dalvik does that too
#[derive(Clone, Copy, Debug, PartialEq)]
enum V {
    N(i64),
    O(usize),
}
use V::{N, O};

enum Obj {
    Text(Vec<u16>),
    /// a StringBuilder
    Build(Vec<u16>),
    Array(u8, Vec<V>),
    /// md5 and friends, with what was put in so far
    Hash(&'static str, Vec<u8>),
    Of(String, HashMap<String, V>),
}

/// where a method's code is, 0 = it has none
#[derive(Clone, Copy)]
struct Code {
    dex: usize,
    at: usize,
    flags: u32,
    /// its number in there
    idx: usize,
}

struct Class {
    dex: usize,
    /// its class_def
    at: usize,
    parent: String,
    methods: HashMap<String, Code>,
    /// name:kind of its own ones, and if they're static
    fields: HashMap<String, bool>,
}

struct Vm<'a> {
    dexes: Vec<Dex<'a>>,
    /// class -> which dex, and where its class_def is
    list: HashMap<String, (usize, usize)>,
    classes: HashMap<String, Class>,
    heap: Vec<Obj>,
    room: usize,
    steps: u64,
    statics: HashMap<String, V>,
    /// static fields that start with something we can't read
    odd: HashSet<String>,
    /// true = it's all set, false = something in there didn't work
    ready: HashMap<String, bool>,
    /// classes that are in there more than once
    twice: HashSet<String>,
    /// for answers people read: what it looked at on the way. anything that isn't certain is an error then
    seen: Option<Seen>,
    /// classes that are getting ready right now, the last one started last
    busy: Vec<String>,
    /// texts out of the files, and how much room they take. some apps keep all of theirs in a few huge ones and need those every time
    words: (HashMap<(usize, usize), Rc<[u16]>>, usize),
}

/// what an answer depends on
#[derive(Default)]
struct Seen {
    statics: HashSet<String>,
    /// the ones nobody had put anything in
    blank: HashSet<String>,
    /// fields of things that were there before
    inner: HashSet<String>,
    /// those things, and arrays with the fields they came out of
    shared: HashSet<usize>,
    arrays: HashMap<usize, HashSet<String>>,
    /// static fields that got something new, other than from their own class getting ready
    wrote: HashSet<String>,
    /// texts that are in the code as they are
    texts: HashSet<(usize, usize)>,
    /// something in there can change without us seeing it
    lost: bool,
}

impl App {
    pub fn new(dexes: Vec<Vec<u8>>) -> App {
        App { dexes: dexes.into_iter().filter(|d| Dex::read(d).is_some()).collect(), known: Mutex::default() }
    }

    /// a static method. class like com/x/Y, sig like (I)[B
    pub fn call(&self, class: &str, name: &str, sig: &str, args: &[Val]) -> Res<Val> {
        self.ask(class, name, sig, args)
    }

    pub fn field(&self, class: &str, name: &str, kind: &str) -> Res<Val> {
        self.ask(class, name, kind, &[])
    }

    fn ask(&self, class: &str, name: &str, sig: &str, args: &[Val]) -> Res<Val> {
        if self.dexes.is_empty() {
            return Err("there's no java code here".into());
        }
        let key = ((class.to_string(), name.to_string(), sig.to_string()), args.to_vec());
        // same question, same answer. lots of emulators ask it
        if let Some(v) = self.known.lock().unwrap().get(&key) {
            return v.clone();
        }
        let mut vm = Vm::new(&self.dexes);
        let class = format!("L{class};");
        let v = (|| {
            let v = if sig.starts_with('(') {
                let args = args.iter().map(|a| vm.take(a)).collect::<Res<Vec<_>>>()?;
                vm.invoke(&class, name, sig, args, How::Static, 0)?
            } else {
                vm.get_static(&class, name, sig, 0)?
            };
            vm.give(v, sig.rsplit(')').next().unwrap_or(sig))
        })();
        self.known.lock().unwrap().insert(key, v.clone());
        v
    }

    /// native methods the app's java hands a text or bytes, with those. that's how a lib gets its key from java
    pub fn gives(&self) -> Vec<(Who, Vec<Val>)> {
        let mut vm = Vm::new(&self.dexes);
        let mut natives = HashSet::new();
        for (d, _, m) in vm.all() {
            if m.flags & NATIVE != 0 && hands_text(&d.proto(d.methods.get(m.idx).map_or(usize::MAX, |m| m.1))) {
                natives.insert(d.method(m.idx));
            }
        }
        vm.handed(&natives, (64, 256), STEPS, None)
    }

    /// every method whose code is in a lib
    pub fn natives(&self) -> Vec<Who> {
        let vm = Vm::new(&self.dexes);
        let mut out = vec![];
        for (d, at, m) in vm.all().into_iter().filter(|m| m.2.flags & NATIVE != 0) {
            if let Some(&(_, proto, name)) = d.methods.get(m.idx) {
                let class = d.type_name(u32at(d.b, at) as usize);
                out.push((class.trim_start_matches('L').trim_end_matches(';').to_string(), d.string(name).into(), d.proto(proto)));
            }
        }
        out
    }

    /// texts and bytes the app's code puts together. somebody who hides a key has to make it at some point
    pub fn makes(&self, stop: Instant) -> Vec<Vec<u8>> {
        const MOST: usize = 20_000;
        // lots of methods, so every one gets a bit less than when we know it's needed
        const EACH: u64 = 200_000;
        let mut vm = Vm::new(&self.dexes);
        let mut out = vec![];
        // the ones that take a key. most apps have one method around those that gets called with it
        let mut takers: HashSet<String> = HashSet::new();
        for d in &vm.dexes {
            takers.extend((0..d.methods.len()).map(|i| d.method(i)).filter(|m| TAKERS.iter().any(|t| m.starts_with(t))));
        }
        let mut around = HashSet::new();
        let all = vm.all();
        for (i, d) in vm.dexes.iter().enumerate() {
            let ids: HashSet<usize> = (0..d.methods.len()).filter(|m| takers.contains(&d.method(*m))).collect();
            if ids.is_empty() {
                continue;
            }
            for (_, _, m) in all.iter().filter(|m| m.2.dex == i && m.2.at != 0) {
                if hands_text(&d.proto(d.methods.get(m.idx).map_or(usize::MAX, |m| m.1))) && calls(d, m.at).iter().any(|c| ids.contains(c)) {
                    around.insert(d.method(m.idx));
                }
            }
        }
        drop(all);
        takers.extend(around);
        for ((class, _, _), vals) in vm.handed(&takers, (4096, MOST), EACH, Some(stop)) {
            if let ("javax/crypto/spec/PBEKeySpec", [pass, Val::Nums(b'B', salt), Val::Num(rounds), ..]) = (&class[..], &vals[..]) {
                let salt: Vec<u8> = salt.iter().map(|b| *b as u8).collect();
                if let (Some(pass), 1..=100_000) = (bytes(pass), *rounds) {
                    out.extend(stretch::<Sha1>(&pass, &salt, *rounds as u32));
                    out.extend(stretch::<Sha256>(&pass, &salt, *rounds as u32));
                }
            }
            if let [Val::Nums(b'B', b), Val::Num(from), Val::Num(n), ..] = &vals[..] {
                out.extend(usize::try_from(*from).ok().zip(usize::try_from(*n).ok()).and_then(|(f, n)| Some(b.get(f..f.checked_add(n)?)?.iter().map(|b| *b as u8).collect::<Vec<u8>>())));
            }
            out.extend(vals.iter().filter_map(bytes));
        }
        // then whatever gives one without asking for anything
        let mut asks: Vec<(bool, Who)> = vec![];
        for (d, at, m) in vm.all() {
            let Some(&(_, proto, name)) = d.methods.get(m.idx) else { continue };
            let sig = d.proto(proto);
            if m.at != 0 && m.flags & 8 != 0 && matches!(&sig[..], "()Ljava/lang/String;" | "()[B" | "()[C") {
                let class = d.type_name(u32at(d.b, at) as usize);
                asks.push((LIBS.iter().any(|l| class.starts_with(l)), (class, d.string(name).into(), sig)));
            }
        }
        for d in &vm.dexes {
            for at in d.class_defs() {
                let class = d.type_name(u32at(d.b, at) as usize);
                // one without code of its own has nothing that isn't in the file as it is
                let mut starts = false;
                d.members(at, &mut |m, idx, _, code| starts |= m && code != 0 && d.methods.get(idx).is_some_and(|m| d.string(m.2) == "<clinit>"));
                if starts {
                    d.members(at, &mut |m, idx, flags, _| if let (false, 8.., Some(f)) = (m, flags & 8, d.fields.get(idx)) {
                        let kind = d.type_name(f.1);
                        if matches!(&kind[..], "Ljava/lang/String;" | "[B" | "[C") {
                            asks.push((LIBS.iter().any(|l| class.starts_with(l)), (class.clone(), d.string(f.2).into(), kind)));
                        }
                    });
                }
            }
        }
        // google's own code last, nobody hides a key in there
        asks.sort_by_key(|a| a.0);
        for (_, (class, name, sig)) in asks.into_iter().take(MOST) {
            if Instant::now() > stop {
                break;
            }
            vm.fresh(EACH);
            let v = if sig.starts_with('(') { vm.invoke(&class, &name, &sig, vec![], How::Static, 0) } else { vm.get_static(&class, &name, &sig, 0) };
            out.extend(v.and_then(|v| vm.give(v, sig.rsplit(')').next().unwrap_or(&sig))).ok().as_ref().and_then(bytes));
        }
        out.retain(|k| (4..=256).contains(&k.len()));
        out.sort_unstable();
        out.dedup();
        out
    }
}

/// java's own things that take a key or how a cipher starts
const TAKERS: [&str; 6] = ["Ljavax/crypto/spec/SecretKeySpec;.<init>", "Ljavax/crypto/spec/IvParameterSpec;.<init>", "Ljavax/crypto/spec/GCMParameterSpec;.<init>", "Ljavax/crypto/spec/DESKeySpec;.<init>", "Ljavax/crypto/spec/DESedeKeySpec;.<init>", "Ljavax/crypto/spec/PBEKeySpec;.<init>"];
const LIBS: [&str; 6] = ["Landroid", "Lkotlin", "Ljava", "Lcom/google/", "Lorg/apache/", "Lcom/unity3d/"];

fn hands_text(sig: &str) -> bool {
    let takes = sig.split(')').next().unwrap_or("");
    ["Ljava/lang/String;", "[B", "[C"].iter().any(|k| takes.contains(k))
}

fn bytes(v: &Val) -> Option<Vec<u8>> {
    match v {
        Val::Text(t) => Some(String::from_utf16_lossy(t).into_bytes()),
        Val::Nums(b'B', b) => Some(b.iter().map(|b| *b as u8).collect()),
        Val::Nums(b'C', b) => Some(String::from_utf16_lossy(&b.iter().map(|b| *b as u16).collect::<Vec<_>>()).into_bytes()),
        _ => None,
    }
}

/// pbkdf2: a password goes through the same hash over and over. 16, 24 and 32 bytes of it
fn stretch<H: Digest + Clone>(pass: &[u8], salt: &[u8], rounds: u32) -> Vec<Vec<u8>> {
    let mut key = if pass.len() > 64 { H::digest(pass).to_vec() } else { pass.to_vec() };
    key.resize(64, 0);
    let pad = |x: u8| H::new().chain_update(key.iter().map(|b| b ^ x).collect::<Vec<_>>());
    let (inner, outer) = (pad(0x36), pad(0x5c));
    let hmac = |b: &[u8]| outer.clone().chain_update(inner.clone().chain_update(b).finalize()).finalize();
    let mut all = vec![];
    for n in 1..=2u32 {
        let mut u = hmac(&[salt, &n.to_be_bytes()].concat());
        let mut t = u.to_vec();
        for _ in 1..rounds {
            u = hmac(&u);
            t.iter_mut().zip(u.iter()).for_each(|(a, b)| *a ^= b);
        }
        all.extend(t);
    }
    [16, 24, 32].map(|n| all[..n].to_vec()).into()
}

/// where the instructions are, and how many registers they use
fn body<'a>(d: &Dex<'a>, at: usize) -> Option<(&'a [u8], usize, usize)> {
    let units = u32at(d.b, at.checked_add(12)?) as usize;
    let b = d.b.get(at + 16..(at + 16).checked_add(units.checked_mul(2)?)?)?;
    Some((b, u16at(d.b, at), u16at(d.b, at + 2)))
}

/// how many units an instruction takes
fn size(b: &[u8], pc: usize) -> usize {
    let unit = |i: usize| u16at(b, (pc + i) * 2);
    let w = unit(0);
    match (w & 0xff, w >> 8) {
        (0, 1) => 4 + unit(1) * 2,
        (0, 2) => 2 + unit(1) * 4,
        (0, 3) => 4 + ((unit(2) | unit(3) << 16).saturating_mul(unit(1))).div_ceil(2),
        (op, _) => match op {
            0x18 => 5,
            0xfa | 0xfb => 4,
            0x03 | 0x06 | 0x09 | 0x14 | 0x17 | 0x1b | 0x24..=0x26 | 0x2a..=0x2c | 0x6e..=0x72 | 0x74..=0x78 | 0xfc | 0xfd => 3,
            0x02 | 0x05 | 0x08 | 0x13 | 0x15 | 0x16 | 0x19 | 0x1a | 0x1c | 0x1f | 0x20 | 0x22 | 0x23 | 0x29 | 0x2d..=0x3d | 0x44..=0x6d | 0x90..=0xaf | 0xd0..=0xe2 | 0xfe | 0xff => 2,
            _ => 1,
        },
    }
}

/// which methods get called in there
fn calls(d: &Dex, at: usize) -> Vec<usize> {
    let Some((b, ..)) = body(d, at) else { return vec![] };
    let (mut pc, mut out) = (0, vec![]);
    while pc * 2 < b.len() {
        if matches!(b[pc * 2], 0x6e..=0x72 | 0x74..=0x78) {
            out.push(u16at(b, pc * 2 + 2));
        }
        pc += size(b, pc);
    }
    out
}

/// what a method takes, one by one: "(I[BJ)V" -> I, [B, J
pub fn takes(sig: &str) -> Vec<&str> {
    let mut s = sig.strip_prefix('(').and_then(|s| s.split(')').next()).unwrap_or("");
    let mut out = vec![];
    while !s.is_empty() {
        let dims = s.bytes().take_while(|c| *c == b'[').count();
        let n = if s[dims..].starts_with('L') { s.find(';').map_or(s.len(), |i| i + 1) } else { (dims + 1).min(s.len()) };
        // not ascii = nonsense
        let (Some(a), Some(b)) = (s.get(..n), s.get(n..)) else { break };
        out.push(a);
        s = b;
    }
    out
}

/// what goes on in one method
struct Frame {
    dex: usize,
    /// the method's number in there
    idx: usize,
    regs: Vec<Option<V>>,
    /// what the last call gave back
    last: Option<V>,
    pc: usize,
}

impl Frame {
    fn get(&self, r: usize) -> Res<V> {
        self.regs.get(r).copied().flatten().ok_or_else(|| "a register nobody filled".into())
    }
    fn num(&self, r: usize) -> Res<i64> {
        match self.get(r)? {
            N(n) => Ok(n),
            O(_) => Err("that's not a number".into()),
        }
    }
    fn set(&mut self, r: usize, v: V) -> Res<()> {
        *self.regs.get_mut(r).ok_or("no such register")? = Some(v);
        Ok(())
    }
}

/// what to do after an instruction
enum Then {
    Next,
    Jump(usize),
    Back(V),
}

fn int(op: usize, a: i64, b: i64) -> Res<i64> {
    let (x, y) = (a as i32, b as i32);
    Ok(match op {
        0 => x.wrapping_add(y),
        1 => x.wrapping_sub(y),
        2 => x.wrapping_mul(y),
        3 | 4 if y == 0 => return Err("divided by 0".into()),
        3 => x.wrapping_div(y),
        4 => x.wrapping_rem(y),
        5 => x & y,
        6 => x | y,
        7 => x ^ y,
        8 => x.wrapping_shl(y as u32),
        9 => x.wrapping_shr(y as u32),
        _ => (x as u32).wrapping_shr(y as u32) as i32,
    } as i64)
}

fn long(op: usize, x: i64, y: i64) -> Res<i64> {
    Ok(match op {
        0 => x.wrapping_add(y),
        1 => x.wrapping_sub(y),
        2 => x.wrapping_mul(y),
        3 | 4 if y == 0 => return Err("divided by 0".into()),
        3 => x.wrapping_div(y),
        4 => x.wrapping_rem(y),
        5 => x & y,
        6 => x | y,
        7 => x ^ y,
        8 => x.wrapping_shl(y as u32),
        9 => x.wrapping_shr(y as u32),
        _ => (x as u64).wrapping_shr(y as u32) as i64,
    })
}

/// what fits in one of an array or a field of that kind
fn fit(kind: u8, n: i64) -> i64 {
    match kind {
        b'B' => n as i8 as i64,
        b'S' => n as i16 as i64,
        b'C' => n as u16 as i64,
        b'Z' => n & 1,
        b'I' => n as i32 as i64,
        _ => n,
    }
}

impl<'a> Vm<'a> {
    fn new(dexes: &'a [Vec<u8>]) -> Vm<'a> {
        let dexes: Vec<Dex> = dexes.iter().filter_map(|d| Dex::read(d)).collect();
        let (mut list, mut twice) = (HashMap::new(), HashSet::new());
        for (i, d) in dexes.iter().enumerate() {
            for at in d.class_defs() {
                // android takes the first one too
                let name = d.type_name(u32at(d.b, at) as usize);
                if list.contains_key(&name) {
                    twice.insert(name);
                } else {
                    list.insert(name, (i, at));
                }
            }
        }
        Vm { dexes, list, classes: HashMap::new(), heap: vec![], room: 0, steps: 0, statics: HashMap::new(), odd: HashSet::new(), ready: HashMap::new(), twice, seen: None, busy: vec![], words: Default::default() }
    }

    /// a text in a file, by its number
    fn word(&mut self, dex: usize, i: usize) -> Option<Rc<[u16]>> {
        if let Some(t) = self.words.0.get(&(dex, i)) {
            return Some(t.clone());
        }
        let t: Rc<[u16]> = units(self.dexes[dex].strings.get(i)?)?.into();
        // a broken file can have the same huge one a thousand times
        if self.words.1 + t.len() < 1 << 25 {
            self.words.1 += t.len();
            self.words.0.insert((dex, i), t.clone());
        }
        Some(t)
    }

    /// every method there is: its dex, where its class is, the method
    fn all(&self) -> Vec<(&Dex<'a>, usize, Code)> {
        let mut out = vec![];
        for (dex, d) in self.dexes.iter().enumerate() {
            for at in d.class_defs() {
                d.members(at, &mut |m, idx, flags, code| if m { out.push((d, at, Code { dex, at: code, flags, idx })) });
            }
        }
        out
    }

    /// forget what the last one did, and give this one so many steps
    fn fresh(&mut self, steps: u64) {
        (self.steps, self.room) = (STEPS - steps, 0);
        self.heap.clear();
        self.statics.clear();
        self.odd.clear();
        self.ready.clear();
        self.busy.clear();
    }

    /// who hands what to those. most = (answers, methods to look through)
    fn handed(&mut self, who: &HashSet<String>, most: (usize, usize), steps: u64, stop: Option<Instant>) -> Vec<(Who, Vec<Val>)> {
        let (mut out, mut tried) = (vec![], 0);
        let all: Vec<Code> = if who.is_empty() { vec![] } else { self.all().into_iter().map(|m| m.2).filter(|m| m.at != 0).collect() };
        for i in (0..self.dexes.len()).filter(|_| !who.is_empty()) {
            let ids: HashSet<usize> = (0..self.dexes[i].methods.len()).filter(|m| who.contains(&self.dexes[i].method(*m))).collect();
            if ids.is_empty() {
                continue;
            }
            for code in all.iter().copied().filter(|m| m.dex == i) {
                if out.len() >= most.0 || tried >= most.1 || stop.is_some_and(|s| Instant::now() > s) {
                    return out;
                }
                if calls(&self.dexes[i], code.at).iter().any(|m| ids.contains(m)) {
                    tried += 1;
                    self.fresh(steps);
                    self.sweep(code, &ids, &mut out);
                }
            }
        }
        out
    }

    /// something that came out of a field, or out of an array that did
    fn share(&mut self, v: V, from: &str) {
        let (Some(s), O(i)) = (&mut self.seen, v) else { return };
        match &self.heap[i] {
            Obj::Text(_) => {}
            Obj::Of(..) => drop(s.shared.insert(i)),
            Obj::Array(..) => { s.shared.insert(i); s.arrays.entry(i).or_default().insert(from.into()); }
            Obj::Build(_) | Obj::Hash(..) => s.lost = true,
        }
    }

    /// is there only one thing that can be called that?
    fn clear(&self, names: &[&str]) -> Res<()> {
        let odd = |n: &&&str| self.twice.contains(**n) || n.contains('\u{fffd}') || (n.starts_with("Ljava/") || n.starts_with("Landroid/util/")) && self.list.contains_key(**n);
        match names.iter().find(odd) {
            Some(n) if self.seen.is_some() => Err(format!("{n} could be more than one thing")),
            _ => Ok(()),
        }
    }

    /// can a thing be used as that? only says no when it's sure
    fn is_a(&mut self, v: V, kind: &str) -> bool {
        let O(i) = v else { return true };
        match &self.heap[i] {
            Obj::Text(_) => matches!(kind, "Ljava/lang/String;" | "Ljava/lang/CharSequence;" | "Ljava/lang/Object;" | "Ljava/lang/Comparable;" | "Ljava/io/Serializable;"),
            Obj::Array(k, _) => kind == "Ljava/lang/Object;" || kind.strip_prefix('[').is_some_and(|x| if *k == b'L' { x.starts_with(['L', '[']) } else { x.as_bytes() == [*k] }),
            Obj::Build(_) => !kind.starts_with('[') && kind != "Ljava/lang/String;" && !self.list.contains_key(kind),
            Obj::Hash(..) => !kind.starts_with('[') && kind != "Ljava/lang/String;",
            Obj::Of(c, _) => {
                let mut at = c.clone();
                for _ in 0..DEPTH {
                    if at == kind {
                        return true;
                    }
                    let Some(c) = self.class(&at) else { break };
                    let (dex, def) = (c.dex, c.at);
                    at = c.parent.clone();
                    // an interface, or something that isn't ours: could be
                    let d = &self.dexes[dex];
                    if u32at(d.b, def + 12) != 0 && self.list.get(kind).is_none_or(|(x, k)| u32at(self.dexes[*x].b, k + 4) & 0x200 != 0) {
                        return true;
                    }
                }
                false
            }
        }
    }

    fn make(&mut self, o: Obj) -> Res<V> {
        self.room += 64 + match &o {
            Obj::Text(t) | Obj::Build(t) => t.len() * 2,
            Obj::Array(_, a) => a.len() * 16,
            Obj::Hash(_, b) => b.len(),
            Obj::Of(..) => 64,
        };
        if self.room > ROOM {
            return Err("needs too much memory".into());
        }
        self.heap.push(o);
        Ok(O(self.heap.len() - 1))
    }

    fn take(&mut self, v: &Val) -> Res<V> {
        match v {
            Val::Num(n) => Ok(N(*n)),
            Val::Null => Ok(N(0)),
            Val::Text(t) => self.make(Obj::Text(t.clone())),
            Val::Nums(k, a) => self.make(Obj::Array(*k, a.iter().map(|n| N(*n)).collect())),
        }
    }

    fn give(&self, v: V, kind: &str) -> Res<Val> {
        match v {
            N(n) if !kind.starts_with(['L', '[']) => Ok(Val::Num(n)),
            N(_) => Ok(Val::Null),
            O(i) => match &self.heap[i] {
                Obj::Text(t) => Ok(Val::Text(t.clone())),
                Obj::Array(k, a) if *k != b'L' => a.iter().map(|v| if let N(n) = v { Ok(*n) } else { Err("a list of something else".into()) }).collect::<Res<_>>().map(|a| Val::Nums(*k, a)),
                _ => Err("it gives back something that isn't text or numbers".into()),
            },
        }
    }

    fn text(&self, v: V) -> Res<&[u16]> {
        match v {
            O(i) => if let Obj::Text(t) | Obj::Build(t) = &self.heap[i] { Ok(t) } else { Err("that's not a text".into()) },
            _ => Err("null isn't a text".into()),
        }
    }

    fn array(&mut self, v: V) -> Res<(u8, &mut Vec<V>)> {
        match v {
            O(i) => if let Obj::Array(k, a) = &mut self.heap[i] { Ok((*k, a)) } else { Err("that's not an array".into()) },
            _ => Err("null isn't an array".into()),
        }
    }

    fn bytes(&mut self, v: V) -> Res<Vec<u8>> {
        self.array(v)?.1.iter().map(|v| if let N(n) = v { Ok(*n as u8) } else { Err("those aren't bytes".into()) }).collect()
    }

    fn from_bytes(&mut self, b: &[u8]) -> Res<V> {
        self.make(Obj::Array(b'B', b.iter().map(|b| N(*b as i8 as i64)).collect()))
    }

    fn class(&mut self, name: &str) -> Option<&Class> {
        if !self.classes.contains_key(name) {
            let &(dex, at) = self.list.get(name)?;
            let d = &self.dexes[dex];
            let (mut methods, mut fields) = (HashMap::new(), HashMap::new());
            d.members(at, &mut |m, idx, flags, code| if m {
                if let Some(m) = d.methods.get(idx) {
                    methods.insert(d.string(m.2) + &d.proto(m.1), Code { dex, at: code, flags, idx });
                }
            } else if let Some(f) = d.fields.get(idx) {
                fields.insert(format!("{}:{}", d.string(f.2), d.type_name(f.1)), flags & STATIC != 0);
            });
            let parent = d.type_name(u32at(d.b, at + 8) as usize);
            self.classes.insert(name.into(), Class { dex, at, parent, methods, fields });
        }
        self.classes.get(name)
    }

    /// which class a field really belongs to. a class can use its parent's under its own name, and have one that's called the same
    fn owner(&mut self, class: &str, field: &str, fixed: bool) -> Res<String> {
        let mut at = class.to_string();
        for _ in 0..DEPTH {
            self.clear(&[&at, field])?;
            let Some(c) = self.class(&at) else { break };
            match c.fields.get(field) {
                Some(f) if *f == fixed => return Ok(at),
                Some(_) => break,
                None => at = c.parent.clone(),
            }
        }
        Err(format!("don't know {class}.{field}"))
    }

    /// the numbers and texts its static fields start with, then whatever it does when it's used for the first time
    fn start(&mut self, name: &str, deep: usize) -> Res<()> {
        // one that isn't done yet needs this one, and this one needs that one. what's in there depends on who was first
        if let Some(s) = self.seen.as_mut().filter(|_| self.busy.last().is_some_and(|b| b != name) && self.busy.iter().any(|b| b == name)) {
            s.lost = true;
        }
        if let Some(fine) = self.ready.get(name) {
            return if *fine || self.seen.is_none() { Ok(()) } else { Err(format!("couldn't start {name}")) };
        }
        self.clear(&[name])?;
        if deep > DEPTH {
            return Err("calls itself too often".into());
        }
        let Some(c) = self.class(name) else { return Ok(()) };
        let (dex, at, init, parent) = (c.dex, c.at, c.methods.get("<clinit>()V").copied(), c.parent.clone());
        // its parent goes first
        if parent != name {
            self.start(&parent, deep + 1)?;
            // the parent already needed this one
            if self.ready.contains_key(name) {
                if let Some(s) = &mut self.seen {
                    s.lost = true;
                }
                return Ok(());
            }
        }
        self.ready.insert(name.into(), true);
        let (mut fields, d) = (vec![], &self.dexes[dex]);
        d.members(at, &mut |m, idx, flags, _| if !m && flags & STATIC != 0 { fields.push(d.field(idx)) });
        let mut at = u32at(d.b, at + 28) as usize;
        let n = if at == 0 { 0 } else { uleb(d.b, &mut at) as usize };
        let (mut texts, mut odd, mut lost) = (vec![], vec![], false);
        for f in fields.into_iter().take(n) {
            // one we can't step over = no idea where the ones after it are
            let Some(&head) = d.b.get(at).filter(|_| !lost) else { odd.push(f); lost = true; continue };
            let (kind, len) = (head & 31, (head >> 5) as usize + 1);
            at += 1;
            if matches!(kind, 0x1e | 0x1f) {
                self.statics.insert(f, N(if kind == 0x1f { (head >> 5) as i64 & 1 } else { 0 }));
                continue;
            }
            let Some(b) = d.b.get(at..at + len).filter(|_| kind < 0x1c) else { odd.push(f); lost = true; continue };
            at += len;
            let raw = b.iter().rev().fold(0u64, |a, b| a << 8 | *b as u64);
            let signed = ((raw << (64 - 8 * len)) as i64) >> (64 - 8 * len);
            match kind {
                0 | 2 | 4 | 6 => drop(self.statics.insert(f, N(signed))),
                3 => drop(self.statics.insert(f, N(raw as i64))),
                0x17 => texts.push((f, raw as usize)),
                _ => odd.push(f),
            }
        }
        self.odd.extend(odd);
        for (f, i) in texts {
            let Some(t) = self.word(dex, i) else { self.odd.insert(f); continue };
            if let Some(s) = &mut self.seen {
                s.texts.insert((dex, i));
            }
            let v = self.make(Obj::Text(t.to_vec()))?;
            self.statics.insert(f, v);
        }
        if let Some(c) = init {
            self.busy.push(name.into());
            let done = self.run(c, vec![], deep + 1);
            self.busy.pop();
            self.ready.insert(name.into(), done.is_ok());
            if self.seen.is_some() {
                done?;
            }
        }
        Ok(())
    }

    /// d.field() says class.name:kind
    fn get_static(&mut self, class: &str, name: &str, kind: &str, deep: usize) -> Res<V> {
        self.steps += 10;
        let at = match self.owner(class, &format!("{name}:{kind}"), true) {
            Ok(at) => at,
            Err(_) if class.starts_with("Ljava/nio/charset/") => return self.make(Obj::Of(name.into(), HashMap::new())),
            Err(e) => return Err(e),
        };
        self.start(&at, deep)?;
        let f = format!("{at}.{name}:{kind}");
        if let Some(s) = &mut self.seen {
            s.statics.insert(f.clone());
        }
        match self.statics.get(&f).copied() {
            Some(v) => { self.share(v, &f); Ok(v) }
            None if self.odd.contains(&f) => Err(format!("can't read what {f} starts with")),
            // nobody put anything in = it's 0. but only when we saw everything that could have
            None if self.ready.get(&at) == Some(&true) => {
                if let Some(s) = &mut self.seen {
                    s.blank.insert(f);
                }
                Ok(N(0))
            }
            None => Err(format!("couldn't start {at}")),
        }
    }

    fn invoke(&mut self, class: &str, name: &str, sig: &str, args: Vec<V>, how: How, deep: usize) -> Res<V> {
        let fixed = how == How::Static;
        if deep > DEPTH {
            return Err("calls itself too often".into());
        }
        // the thing itself knows best what it is
        let mut at = match args.first() {
            Some(O(i)) if how == How::Virtual => if let Obj::Of(c, _) = &self.heap[*i] { c.clone() } else { class.into() },
            _ => class.into(),
        };
        let me = format!("{name}{sig}");
        self.clear(&[&at, class, &me])?;
        // a private one can't be replaced, and it doesn't replace anybody's either
        if how == How::Virtual && self.class(class).and_then(|c| c.methods.get(&me)).is_some_and(|m| m.flags & PRIVATE != 0) {
            at = class.into();
        }
        for _ in 0..DEPTH {
            self.clear(&[&at])?;
            let Some(c) = self.class(&at) else { break };
            if let Some(m) = c.methods.get(&me).copied().filter(|m| how != How::Virtual || m.flags & PRIVATE == 0 || at == class) {
                if fixed {
                    self.start(&at, deep)?;
                }
                if m.at == 0 {
                    return Err(format!("{at}.{name} is native"));
                }
                if fixed != (m.flags & STATIC != 0) {
                    return Err(format!("{at}.{name} gets called the wrong way"));
                }
                return self.run(m, args, deep + 1);
            }
            if name == "<init>" {
                return Err(format!("don't know {at}.{me}"));
            }
            at = c.parent.clone();
        }
        self.own(&at, name, sig, &args).map_err(|e| if e.is_empty() { format!("don't know {at}.{name}{sig}") } else { e })
    }

    /// java's own. "" = no idea what that is
    fn own(&mut self, class: &str, name: &str, sig: &str, args: &[V]) -> Res<V> {
        // going through something long takes as long as lots of small steps
        self.steps += args.iter().map(|v| match v {
            O(i) => match &self.heap[*i] { Obj::Text(t) | Obj::Build(t) => t.len() as u64 / 16, Obj::Array(_, a) => a.len() as u64 / 4, Obj::Hash(_, b) => b.len() as u64 / 4, _ => 0 },
            N(_) => 0,
        }).sum::<u64>();
        if self.steps > STEPS {
            return Err("takes too long".into());
        }
        let a = |i: usize| args.get(i).copied().ok_or_else(String::new);
        let num = |i: usize| match a(i)? { N(n) => Ok(n), _ => Err(String::new()) };
        let words = |s: String| Obj::Text(s.encode_utf16().collect());
        let strict = self.seen.is_some();
        // utf-8 is what you get without asking
        let charset = |vm: &Vm, v: V| -> Res<&'static str> {
            let n = match v {
                O(i) => match &vm.heap[i] { Obj::Of(n, _) => n.clone(), _ => String::from_utf16_lossy(vm.text(v)?) },
                _ => return Err("no charset".into()),
            };
            match &n.to_uppercase().replace(['-', '_'], "")[..] {
                "UTF8" => Ok("utf8"),
                "USASCII" | "ASCII" => Ok("ascii"),
                "ISO88591" | "LATIN1" => Ok("latin1"),
                _ => Err(format!("don't know the charset {n}")),
            }
        };
        let read = |b: &[u8], how: &str| -> Res<Vec<u16>> {
            match how {
                "latin1" => Ok(b.iter().map(|b| *b as u16).collect()),
                "utf8" if strict => Ok(std::str::from_utf8(b).map_err(|_| "those bytes aren't text")?.encode_utf16().collect()),
                _ if how == "utf8" || b.is_ascii() => Ok(String::from_utf8_lossy(b).encode_utf16().collect()),
                _ => Err("those bytes aren't ascii".into()),
            }
        };
        let write = |t: &[u16], how: &str| -> Res<Vec<u8>> {
            if strict && String::from_utf16(t).map_or(true, |s| how != "utf8" && s.len() != t.len() && s.chars().any(|c| c > '\u{ffff}')) {
                return Err("half of a letter".into());
            }
            Ok(match how {
                "utf8" => String::from_utf16_lossy(t).into_bytes(),
                _ => t.iter().map(|c| if *c < if how == "ascii" { 128 } else { 256 } { *c as u8 } else { b'?' }).collect(),
            })
        };
        let part = |from: i64, to: i64, len: usize| -> Res<std::ops::Range<usize>> {
            if 0 <= from && from <= to && to <= len as i64 { Ok(from as usize..to as usize) } else { Err("past the end".into()) }
        };
        match (class, name) {
            ("Ljava/lang/Object;", "<init>") => Ok(N(0)),
            ("Ljava/lang/String;" | "Ljava/lang/StringBuilder;" | "Ljava/lang/StringBuffer;" | "Ljava/lang/CharSequence;" | "Ljava/lang/Object;", _) => {
                if name == "valueOf" || name == "copyValueOf" {
                    let t = self.shown(a(0)?, takes(sig).first().copied().unwrap_or(""))?;
                    return self.make(Obj::Text(t));
                }
                let O(me) = a(0)? else { return Err("null has no methods".into()) };
                if name == "<init>" {
                    let t = match &takes(sig)[..] {
                        [] | ["I"] => vec![],
                        ["Ljava/lang/String;" | "Ljava/lang/CharSequence;"] => self.text(a(1)?)?.to_vec(),
                        ["[B"] => read(&self.bytes(a(1)?)?, "utf8")?,
                        ["[B", "Ljava/lang/String;" | "Ljava/nio/charset/Charset;"] => { let how = charset(self, a(2)?)?; read(&self.bytes(a(1)?)?, how)? }
                        ["[B", "I", "I"] => { let b = self.bytes(a(1)?)?; read(&b[part(num(2)?, num(2)? + num(3)?, b.len())?], "utf8")? }
                        ["[C"] => self.shown(a(1)?, "[C")?,
                        _ => return Err(String::new()),
                    };
                    self.heap[me] = if class == "Ljava/lang/String;" { Obj::Text(t) } else { Obj::Build(t) };
                    return Ok(N(0));
                }
                if let ("append" | "reverse" | "setLength" | "setCharAt" | "insert" | "deleteCharAt", Obj::Build(_)) = (name, &self.heap[me]) {
                    let mut t = self.text(O(me))?.to_vec();
                    match name {
                        "append" if takes(sig).len() == 1 => t.extend(self.shown(a(1)?, takes(sig)[0])?),
                        "reverse" => {
                            if t.iter().any(|c| (0xd800..0xe000).contains(c)) {
                                return Err(String::new());
                            }
                            t.reverse();
                        }
                        "setLength" => { let n = part(0, num(1)?, 1 << 20)?.end; t.resize(n, 0) }
                        "setCharAt" => *t.get_mut(num(1)? as usize).ok_or("past the end")? = num(2)? as u16,
                        "deleteCharAt" => { let i = part(num(1)?, num(1)?.wrapping_add(1), t.len())?.start; t.remove(i); }
                        "insert" => { let (i, x) = (part(0, num(1)?, t.len())?.end, self.shown(a(2)?, takes(sig)[1])?); t.splice(i..i, x); }
                        _ => return Err(String::new()),
                    }
                    self.room += 16 + t.len() / 8;
                    self.steps += t.len() as u64 / 16;
                    // one that keeps getting added to itself
                    if self.room > ROOM || t.len() > ROOM / 16 {
                        return Err("needs too much memory".into());
                    }
                    self.heap[me] = Obj::Build(t);
                    return Ok(O(me));
                }
                let t = self.text(O(me)).map_err(|_| String::new())?.to_vec();
                match (name, &takes(sig)[..]) {
                    ("toString" | "intern" | "trim", []) => {
                        let t = if name == "trim" { let from = t.iter().position(|c| *c > 32).unwrap_or(t.len()); t[from..t.iter().rposition(|c| *c > 32).map_or(from, |i| i + 1)].to_vec() } else { t };
                        self.make(Obj::Text(t))
                    }
                    ("length", []) => Ok(N(t.len() as i64)),
                    ("isEmpty", []) => Ok(N(t.is_empty() as i64)),
                    ("charAt", _) => usize::try_from(num(1)?).ok().and_then(|i| t.get(i)).map(|c| N(*c as i64)).ok_or_else(|| "past the end".into()),
                    ("hashCode", []) => Ok(N(t.iter().fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(*c as i32)) as i64)),
                    // a StringBuilder is only the same as itself
                    ("equals", _) => Ok(N(match (a(1)?, &self.heap[me]) { (O(i), Obj::Text(t)) => matches!(&self.heap[i], Obj::Text(x) if x == t), (x, _) => x == O(me) } as i64)),
                    ("getBytes", []) => self.from_bytes(&write(&t, "utf8")?),
                    ("getBytes", [_]) => { let how = charset(self, a(1)?)?; self.from_bytes(&write(&t, how)?) }
                    ("toCharArray", []) => self.make(Obj::Array(b'C', t.iter().map(|c| N(*c as i64)).collect())),
                    ("concat", _) => { let x = self.text(a(1)?)?.to_vec(); self.make(Obj::Text([t, x].concat())) }
                    ("substring", ["I"]) => { let r = part(num(1)?, t.len() as i64, t.len())?; self.make(Obj::Text(t[r].to_vec())) }
                    ("substring", ["I", "I"]) => { let r = part(num(1)?, num(2)?, t.len())?; self.make(Obj::Text(t[r].to_vec())) }
                    ("replace", ["C", "C"]) => { let (x, y) = (num(1)? as u16, num(2)? as u16); self.make(Obj::Text(t.iter().map(|c| if *c == x { y } else { *c }).collect())) }
                    ("toUpperCase" | "toLowerCase", _) => {
                        // other alphabets have their own rules
                        let s = String::from_utf16(&t).ok().filter(|s| s.is_ascii()).ok_or("only knows that for ascii")?;
                        // a turkish phone has an i of its own
                        if self.seen.is_some() && s.contains(if name == "toUpperCase" { 'i' } else { 'I' }) {
                            return Err("not the same in every language".into());
                        }
                        self.make(words(if name == "toUpperCase" { s.to_ascii_uppercase() } else { s.to_ascii_lowercase() }))
                    }
                    _ => Err(String::new()),
                }
            }
            ("Ljava/lang/Integer;" | "Ljava/lang/Long;" | "Ljava/lang/Byte;", "parseInt" | "parseLong" | "parseByte") => {
                let base = if args.len() > 1 { num(1)? } else { 10 };
                let s = String::from_utf16_lossy(self.text(a(0)?)?);
                if !(2..=36).contains(&base) {
                    return Err("odd base".into());
                }
                let n = i64::from_str_radix(&s, base as u32).map_err(|_| format!("{s:?} isn't a number"))?;
                let kind = match name { "parseInt" => b'I', "parseByte" => b'B', _ => b'J' };
                if fit(kind, n) == n { Ok(N(n)) } else { Err("too big a number".into()) }
            }
            ("Ljava/lang/Integer;", "toHexString") => { let n = num(0)? as i32; self.make(words(format!("{n:x}"))) }
            ("Ljava/lang/Integer;" | "Ljava/lang/Long;", "toString") if args.len() == 1 && sig.starts_with(['(']) && !takes(sig).is_empty() => { let n = num(0)?; self.make(words(n.to_string())) }
            // other alphabets have digits too
            ("Ljava/lang/Character;", "digit") if num(0)? > 127 => Err("only knows that for ascii".into()),
            ("Ljava/lang/Character;", "digit") => Ok(N(u32::try_from(num(0)?).ok().and_then(char::from_u32).filter(|c| c.is_ascii()).zip(u32::try_from(num(1)?).ok().filter(|b| (2..=36).contains(b))).and_then(|(c, b)| c.to_digit(b)).map_or(-1, |d| d as i64))),
            ("Ljava/lang/System;", "arraycopy") => {
                if self.array(a(0)?)?.0 != self.array(a(2)?)?.0 {
                    return Err("not the same kind of array".into());
                }
                let (from, n) = (self.array(a(0)?)?.1.clone(), num(4)?);
                let r = part(num(1)?, num(1)?.saturating_add(n), from.len())?;
                let to = self.array(a(2)?)?.1;
                let w = part(num(3)?, num(3)?.saturating_add(n), to.len())?;
                to[w].copy_from_slice(&from[r]);
                if let Some(s) = &mut self.seen {
                    s.lost |= from.iter().any(|v| matches!(v, O(i) if !matches!(self.heap[*i], Obj::Text(_))));
                }
                Ok(N(0))
            }
            ("Ljava/util/Arrays;", "copyOf" | "copyOfRange") => {
                let (k, x) = { let (k, x) = self.array(a(0)?)?; (k, x.clone()) };
                let (from, to) = if name == "copyOf" { (0, num(1)?) } else { (num(1)?, num(2)?) };
                if from < 0 || from > x.len() as i64 || to < from || to - from > ROOM as i64 / 16 {
                    return Err("past the end".into());
                }
                if let (Some(s), true) = (&mut self.seen, k == b'L') {
                    s.lost |= x.iter().any(|v| matches!(v, O(i) if !matches!(self.heap[*i], Obj::Text(_))));
                }
                let new = (from..to).map(|i| x.get(i as usize).copied().unwrap_or(N(0))).collect();
                self.make(Obj::Array(k, new))
            }
            // both throw away what's not base64. flags only matter for making it
            ("Landroid/util/Base64;", "decode") => {
                if args.len() != 2 {
                    return Err(String::new());
                }
                let other = if num(1)? & 8 != 0 { b"+/" } else { b"-_" };
                let b = if sig.starts_with("([B") { self.bytes(a(0)?)? } else { String::from_utf16_lossy(self.text(a(0)?)?).into_bytes() };
                let b: Vec<u8> = b.into_iter().filter(|c| !c.is_ascii_whitespace()).collect();
                // android skips the letters of the other kind, and doesn't like half of an ending
                let end = b.iter().filter(|c| **c == b'=').count();
                let out = crate::keys::unbase64(&b).filter(|_| !b.iter().any(|c| other.contains(c)) && (end == 0 || b.len() % 4 == 0)).ok_or("that's not base64")?;
                self.from_bytes(&out)
            }
            ("Ljava/security/MessageDigest;", "getInstance") if args.len() == 1 => {
                let how = match &String::from_utf16_lossy(self.text(a(0)?)?).to_uppercase()[..] {
                    "MD5" => "md5",
                    "SHA-1" | "SHA1" | "SHA" => "sha1",
                    "SHA-256" | "SHA256" => "sha256",
                    x => return Err(format!("don't know the hash {x}")),
                };
                self.make(Obj::Hash(how, vec![]))
            }
            ("Ljava/security/MessageDigest;", "update" | "digest" | "reset") if sig.starts_with("()") || sig.starts_with("([B)") => {
                let more = if args.len() > 1 { self.bytes(a(1)?)? } else { vec![] };
                let O(me) = a(0)? else { return Err("null has no methods".into()) };
                self.room += more.len();
                if self.room > ROOM {
                    return Err("needs too much memory".into());
                }
                let Obj::Hash(how, b) = &mut self.heap[me] else { return Err(String::new()) };
                b.extend(more);
                match name {
                    "update" => Ok(N(0)),
                    "reset" => { b.clear(); Ok(N(0)) }
                    _ => {
                        let b = std::mem::take(b);
                        let h = match *how { "md5" => Md5::digest(b).to_vec(), "sha1" => sha1::Sha1::digest(b).to_vec(), _ => sha2::Sha256::digest(b).to_vec() };
                        self.from_bytes(&h)
                    }
                }
            }
            _ => Err(String::new()),
        }
    }

    /// how something looks as text
    fn shown(&mut self, v: V, kind: &str) -> Res<Vec<u16>> {
        Ok(match (v, kind) {
            (N(n), "C") => vec![n as u16],
            (N(n), "Z") => if n == 0 { "false" } else { "true" }.encode_utf16().collect(),
            (N(n), "I" | "J" | "B" | "S") => n.to_string().encode_utf16().collect(),
            (N(0), k) if k.starts_with('L') => "null".encode_utf16().collect(),
            (O(_), "[C") => self.array(v)?.1.iter().map(|v| if let N(n) = v { *n as u16 } else { 0 }).collect(),
            (O(_), _) => self.text(v)?.to_vec(),
            _ => return Err(String::new()),
        })
    }

    fn run(&mut self, c: Code, args: Vec<V>, deep: usize) -> Res<V> {
        let (b, regs, ins) = body(&self.dexes[c.dex], c.at).ok_or("its code is broken")?;
        self.steps += 20 + regs as u64 / 4;
        let mut f = Frame { dex: c.dex, idx: c.idx, regs: vec![None; regs], last: None, pc: 0 };
        // the last ones are what it got. a long takes two
        let kinds = self.kinds(c);
        let mut at = regs.checked_sub(ins).ok_or("its code is broken")?;
        for (i, v) in args.into_iter().enumerate() {
            f.set(at, v)?;
            at += if kinds.get(i).is_some_and(|w| *w) { 2 } else { 1 };
        }
        loop {
            match self.step(&mut f, b, deep)? {
                Then::Next => f.pc += size(b, f.pc),
                Then::Jump(to) => f.pc = to,
                Then::Back(v) => return Ok(v),
            }
        }
    }

    /// which of the things a method takes are two registers wide
    fn kinds(&self, c: Code) -> Vec<bool> {
        let d = &self.dexes[c.dex];
        let sig = d.methods.get(c.idx).map(|m| d.proto(m.1)).unwrap_or_default();
        let me = if c.flags & STATIC == 0 { vec![false] } else { vec![] };
        me.into_iter().chain(takes(&sig).iter().map(|k| matches!(*k, "J" | "D"))).collect()
    }

    /// what's handed over in a call
    fn args(&self, f: &Frame, b: &[u8]) -> (String, String, String, Vec<usize>) {
        let unit = |i: usize| u16at(b, (f.pc + i) * 2);
        let (op, idx) = (unit(0) & 0xff, unit(1));
        let mut regs: Vec<usize> = if op >= 0x74 {
            (0..unit(0) >> 8).map(|i| unit(2) + i).collect()
        } else {
            let (w, n) = (unit(2), (unit(0) >> 12).min(5));
            [w & 15, w >> 4 & 15, w >> 8 & 15, w >> 12, unit(0) >> 8 & 15][..n].to_vec()
        };
        let d = &self.dexes[f.dex];
        let Some(&(class, proto, name)) = d.methods.get(idx) else { return Default::default() };
        let sig = d.proto(proto);
        // the second half of a long says nothing
        let mut at = !matches!(op, 0x71 | 0x77) as usize;
        for k in takes(&sig) {
            at += 1;
            if matches!(k, "J" | "D") && at < regs.len() {
                regs.remove(at);
            }
        }
        (d.type_name(class), d.string(name), sig, regs)
    }

    fn step(&mut self, f: &mut Frame, b: &[u8], deep: usize) -> Res<Then> {
        self.steps += 1;
        if self.steps > STEPS {
            return Err("takes too long".into());
        }
        let pc = f.pc;
        if pc * 2 + 2 > b.len() {
            return Err("ran out of code".into());
        }
        let unit = |i: usize| u16at(b, (pc + i) * 2);
        let (op, aa) = (unit(0) & 0xff, unit(0) >> 8);
        let (a, bb) = (aa & 15, aa >> 4);
        let short = |i: usize| unit(i) as u16 as i16 as i64;
        let word = |i: usize| (unit(i) | unit(i + 1) << 16) as u32 as i32 as i64;
        let to = |by: i64| usize::try_from(pc as i64 + by).map(Then::Jump).map_err(|_| String::from("jumps to nowhere"));
        let kind = |k: String| k.trim_start_matches('[').bytes().next().unwrap_or(b'L');
        let of = |k: &str| { let k = k.strip_prefix('[').unwrap_or("L"); if k.starts_with(['L', '[']) { b'L' } else { k.as_bytes().first().copied().unwrap_or(b'L') } };
        match op {
            0 if aa == 0 => {}
            0x01 | 0x04 | 0x07 => f.set(a, f.get(bb)?)?,
            0x02 | 0x05 | 0x08 => f.set(aa, f.get(unit(1))?)?,
            0x03 | 0x06 | 0x09 => f.set(unit(1), f.get(unit(2))?)?,
            0x0a..=0x0c => {
                let v = f.last.ok_or("a call that gave nothing back")?;
                f.set(aa, v)?;
            }
            0x0e => return Ok(Then::Back(N(0))),
            0x0f..=0x11 => return Ok(Then::Back(f.get(aa)?)),
            0x12 => f.set(a, N((bb as i64) << 60 >> 60))?,
            0x13 | 0x16 => f.set(aa, N(short(1)))?,
            0x14 | 0x17 => f.set(aa, N(word(1)))?,
            0x15 => f.set(aa, N(short(1) << 16))?,
            0x18 => f.set(aa, N((0..4).fold(0u64, |v, i| v | (unit(i + 1) as u64) << (16 * i)) as i64))?,
            0x19 => f.set(aa, N(short(1) << 48))?,
            0x1a | 0x1b => {
                let i = if op == 0x1a { unit(1) } else { word(1) as u32 as usize };
                let t = self.word(f.dex, i).ok_or("a broken text")?;
                if let Some(s) = &mut self.seen {
                    s.texts.insert((f.dex, i));
                }
                let v = self.make(Obj::Text(t.to_vec()))?;
                f.set(aa, v)?;
            }
            0x1f if self.seen.is_some() => {
                let k = self.dexes[f.dex].type_name(unit(1));
                if !self.is_a(f.get(aa)?, &k) {
                    return Err(format!("that's not a {k}"));
                }
            }
            0x1d..=0x1f => {}
            0x21 => {
                let n = self.array(f.get(bb)?)?.1.len();
                f.set(a, N(n as i64))?;
            }
            0x22 => {
                let k = self.dexes[f.dex].type_name(unit(1));
                self.start(&k, deep)?;
                let v = self.make(Obj::Of(k, HashMap::new()))?;
                f.set(aa, v)?;
            }
            0x23 => {
                let n = f.num(bb)?;
                if !(0..=(ROOM / 16) as i64).contains(&n) {
                    return Err("odd size for an array".into());
                }
                let k = of(&self.dexes[f.dex].type_name(unit(1)));
                let v = self.make(Obj::Array(k, vec![N(0); n as usize]))?;
                f.set(a, v)?;
            }
            0x24 | 0x25 => {
                let regs: Vec<usize> = if op == 0x25 { (0..aa).map(|i| unit(2) + i).collect() } else { let w = unit(2); [w & 15, w >> 4 & 15, w >> 8 & 15, w >> 12, a][..bb.min(5)].to_vec() };
                let k = of(&self.dexes[f.dex].type_name(unit(1)));
                let all = regs.into_iter().map(|r| f.get(r)).collect::<Res<_>>()?;
                f.last = Some(self.make(Obj::Array(k, all))?);
            }
            0x26 => {
                let at = usize::try_from(pc as i64 + word(1)).map_err(|_| "data nowhere")?;
                let w = |i: usize| u16at(b, at.saturating_add(i).saturating_mul(2));
                let (size, n) = (w(1), w(2) | w(3) << 16);
                let raw = at.checked_mul(2).and_then(|s| b.get(s + 8..)).filter(|r| w(0) == 0x300 && matches!(size, 1 | 2 | 4 | 8) && n <= r.len() / size).ok_or("broken data")?;
                self.steps += n as u64;
                let (k, to) = self.array(f.get(aa)?)?;
                if n > to.len() {
                    return Err("more data than fits".into());
                }
                for (t, r) in to.iter_mut().zip(raw.chunks_exact(size).take(n)) {
                    let v = r.iter().rev().fold(0u64, |a, b| a << 8 | *b as u64);
                    *t = N(fit(k, ((v << (64 - 8 * size)) as i64) >> (64 - 8 * size)));
                }
            }
            0x28 => return to(aa as u8 as i8 as i64),
            0x29 => return to(short(1)),
            0x2a => return to(word(1)),
            0x2b | 0x2c => {
                let (v, at) = (f.num(aa)?, usize::try_from(pc as i64 + word(1)).map_err(|_| "a switch nowhere")?);
                let w = |i: usize| u16at(b, at.saturating_add(i).saturating_mul(2));
                let dword = |i: usize| (w(i) | w(i + 1) << 16) as u32 as i32 as i64;
                let n = w(1);
                if w(0) != if op == 0x2b { 0x100 } else { 0x200 } {
                    return Err("a broken switch".into());
                }
                let hit = if op == 0x2b { usize::try_from(v - dword(2)).ok().filter(|i| *i < n).map(|i| 4 + i * 2) } else { (0..n).find(|i| dword(2 + i * 2) == v).map(|i| 2 + n * 2 + i * 2) };
                if let Some(i) = hit {
                    return to(dword(i));
                }
            }
            0x31 => { let v = f.num(unit(1) & 255)?.cmp(&f.num(unit(1) >> 8)?) as i64; f.set(aa, N(v))? }
            0x32..=0x3d => {
                let (x, y, by) = if op < 0x38 { (f.get(a)?, f.get(bb)?, short(1)) } else { (f.get(aa)?, N(0), short(1)) };
                // the same text can be the same thing or two of them, that's up to java
                if let (O(i), O(j)) = (x, y) {
                    if i != j && matches!((&self.heap[i], &self.heap[j]), (Obj::Text(a), Obj::Text(b)) if a == b) {
                        return Err("are those two the same text or only look like it?".into());
                    }
                }
                let yes = match ((op - 0x32) % 6, x, y) {
                    (0, ..) => x == y,
                    (1, ..) => x != y,
                    (2, N(x), N(y)) => x < y,
                    (3, N(x), N(y)) => x >= y,
                    (4, N(x), N(y)) => x > y,
                    (5, N(x), N(y)) => x <= y,
                    _ => return Err("compares things that aren't numbers".into()),
                };
                if yes {
                    return to(by);
                }
            }
            0x44..=0x51 => {
                let i = usize::try_from(f.num(unit(1) >> 8)?).map_err(|_| "past the end")?;
                let new = if op > 0x4a { Some(f.get(aa)?) } else { None };
                let from = f.get(unit(1) & 255)?;
                let (k, x) = self.array(from)?;
                let x = x.get_mut(i).ok_or("past the end")?;
                match new {
                    Some(N(n)) => *x = N(fit(k, n)),
                    Some(v) => *x = v,
                    None => {
                        let v = *x;
                        f.set(aa, v)?;
                        if let (O(_), O(a), Some(s)) = (v, from, &self.seen) {
                            for from in s.arrays.get(&a).cloned().unwrap_or_default() {
                                self.share(v, &from);
                            }
                        }
                    }
                }
            }
            0x52..=0x5f => {
                let d = &self.dexes[f.dex];
                let &(c, k, n) = d.fields.get(unit(1)).ok_or("no such field")?;
                let (c, k, n) = (d.type_name(c), d.type_name(k), d.string(n));
                let name = format!("{n}:{k}");
                let name = self.owner(&c, &name, false)? + "." + &name;
                let k = if k.starts_with('[') { b'L' } else { kind(k) };
                let new = if op > 0x58 { Some(f.get(a)?) } else { None };
                let O(o) = f.get(bb)? else { return Err("null has no fields".into()) };
                let Obj::Of(_, all) = &mut self.heap[o] else { return Err("no such field".into()) };
                match new {
                    Some(v) => drop(all.insert(name, if let N(n) = v { N(fit(k, n)) } else { v })),
                    None => {
                        let v = all.get(&name).copied().unwrap_or(N(0));
                        f.set(a, v)?;
                        if let Some(s) = self.seen.as_mut().filter(|s| s.shared.contains(&o)) {
                            s.inner.insert(name.clone());
                            self.share(v, &name);
                        }
                    }
                }
            }
            0x60..=0x6d => {
                let d = &self.dexes[f.dex];
                let &(c, k, n) = d.fields.get(unit(1)).ok_or("no such field")?;
                let (c, k, n) = (d.type_name(c), d.type_name(k), d.string(n));
                if op < 0x67 {
                    let v = self.get_static(&c, &n, &k, deep)?;
                    f.set(aa, v)?;
                } else {
                    let v = f.get(aa)?;
                    let c = self.owner(&c, &format!("{n}:{k}"), true)?;
                    self.start(&c, deep)?;
                    let d = &self.dexes[f.dex];
                    let own = d.methods.get(f.idx).is_some_and(|m| d.type_name(m.0) == c && d.string(m.2) == "<clinit>");
                    if let Some(s) = self.seen.as_mut().filter(|_| !own) {
                        s.wrote.insert(format!("{c}.{n}:{k}"));
                    }
                    self.statics.insert(format!("{c}.{n}:{k}"), if let N(x) = v { N(fit(if k.starts_with('[') { b'L' } else { kind(k) }, x)) } else { v });
                }
            }
            0x6e..=0x72 | 0x74..=0x78 => {
                let (c, name, sig, regs) = self.args(f, b);
                let args = regs.into_iter().map(|r| f.get(r)).collect::<Res<Vec<_>>>()?;
                f.last = None;
                let v = match op {
                    // the parent's one, not its own again
                    0x6f | 0x75 => return Err(format!("super.{name}")),
                    _ => self.invoke(&c, &name, &sig, args, match op { 0x71 | 0x77 => How::Static, 0x70 | 0x76 => How::Direct, _ => How::Virtual }, deep)?,
                };
                f.last = Some(v);
            }
            0x7b => f.set(a, N((f.num(bb)? as i32).wrapping_neg() as i64))?,
            0x7c | 0x7e => f.set(a, N(!f.num(bb)?))?,
            0x7d => f.set(a, N(f.num(bb)?.wrapping_neg()))?,
            0x81 => f.set(a, f.get(bb)?)?,
            0x84 => f.set(a, N(fit(b'I', f.num(bb)?)))?,
            0x8d..=0x8f => f.set(a, N(fit(b"BCS"[op - 0x8d], f.num(bb)?)))?,
            0x90..=0x9a => f.set(aa, N(int(op - 0x90, f.num(unit(1) & 255)?, f.num(unit(1) >> 8)?)?))?,
            0x9b..=0xa5 => f.set(aa, N(long(op - 0x9b, f.num(unit(1) & 255)?, f.num(unit(1) >> 8)?)?))?,
            0xb0..=0xba => f.set(a, N(int(op - 0xb0, f.num(a)?, f.num(bb)?)?))?,
            0xbb..=0xc5 => f.set(a, N(long(op - 0xbb, f.num(a)?, f.num(bb)?)?))?,
            // this one is the other way around: number - register
            0xd1 => f.set(a, N(int(1, short(1), f.num(bb)?)?))?,
            0xd9 => f.set(aa, N(int(1, short(1) >> 8, f.num(unit(1) & 255)?)?))?,
            0xd0..=0xd7 => f.set(a, N(int(op - 0xd0, f.num(bb)?, short(1))?))?,
            0xd8..=0xe2 => f.set(aa, N(int(op - 0xd8, f.num(unit(1) & 255)?, short(1) >> 8)?))?,
            _ => return Err(format!("can't do {op:#x}")),
        }
        Ok(Then::Next)
    }

    /// once from top to bottom, whatever isn't clear stays unknown. only to see what somebody hands to the native ones:
    /// when that's wrong the file doesn't open, so it can't do harm
    fn sweep(&mut self, c: Code, ids: &HashSet<usize>, out: &mut Vec<(Who, Vec<Val>)>) {
        let Some((b, regs, _)) = body(&self.dexes[c.dex], c.at) else { return };
        let mut f = Frame { dex: c.dex, idx: c.idx, regs: vec![None; regs], last: None, pc: 0 };
        while f.pc * 2 < b.len() {
            let w = u16at(b, f.pc * 2);
            let (op, aa) = (w & 0xff, w >> 8);
            let call = matches!(op, 0x6e..=0x72 | 0x74..=0x78);
            if call && ids.contains(&u16at(b, f.pc * 2 + 2)) {
                let (class, name, sig, mut regs) = self.args(&f, b);
                if !matches!(op, 0x71 | 0x77) && !regs.is_empty() {
                    regs.remove(0);
                }
                let vals: Res<Vec<Val>> = regs.iter().zip(takes(&sig)).map(|(r, k)| self.give(f.get(*r)?, k)).collect();
                if let Ok(vals) = vals {
                    let one = ((class.trim_start_matches('L').trim_end_matches(';').to_string(), name, sig), vals);
                    if !out.contains(&one) {
                        out.push(one);
                    }
                }
                f.last = None;
            } else if !matches!(op, 0x27..=0x2c | 0x32..=0x3d | 0x0e..=0x11) && !(op == 0 && aa != 0) && self.step(&mut f, b, 1).is_err() {
                if self.steps > STEPS {
                    return;
                }
                let mut lose = |r: usize| if let Some(r) = f.regs.get_mut(r) { *r = None };
                match op {
                    _ if call => {
                        // it could have changed what it got
                        let regs = self.args(&f, b).3;
                        for r in regs {
                            if let Some(Some(O(_))) = f.regs.get(r) {
                                f.regs[r] = None;
                            }
                        }
                        f.last = None;
                    }
                    0x4b..=0x51 => lose(u16at(b, f.pc * 2 + 2) & 255),
                    0x59..=0x5f => lose(aa >> 4),
                    0x67..=0x6d => {}
                    0x03 | 0x06 | 0x09 => lose(u16at(b, f.pc * 2 + 2)),
                    0x01 | 0x04 | 0x07 | 0x12 | 0x20 | 0x21 | 0x23 | 0x52..=0x58 | 0x7b..=0x8f | 0xb0..=0xd7 => lose(aa & 15),
                    0x24 | 0x25 => f.last = None,
                    _ => lose(aa),
                }
            }
            f.pc += size(b, f.pc);
        }
    }
}

/// what a String does with that. the text itself comes first, `<init>` gives back a new one
pub fn text_method(name: &str, sig: &str, args: &[Val]) -> Res<Val> {
    let mut vm = Vm::new(&[]);
    let mut all = args.iter().map(|a| vm.take(a)).collect::<Res<Vec<_>>>()?;
    let me = if name == "<init>" { vm.make(Obj::Text(vec![]))? } else { N(0) };
    if name == "<init>" {
        all.insert(0, me);
    }
    let v = vm.own("Ljava/lang/String;", name, sig, &all).map_err(|e| if e.is_empty() { format!("don't know String.{name}{sig}") } else { e })?;
    if name == "<init>" { vm.give(me, "L") } else { vm.give(v, sig.rsplit(')').next().unwrap_or("")) }
}

#[cfg(test)]
mod tests {
    use super::*;
    const DEX: &[u8] = include_bytes!("../tests/fake/java/classes.dex");
    const HIDDEN: &[u8] = include_bytes!("../tests/fake/java/hidden.dex");
    const KEYS: &str = "com/fake/my_app/Keys";
    fn text(s: &str) -> Val {
        Val::Text(s.encode_utf16().collect())
    }

    #[test]
    fn runs_the_apps_code() {
        let a = App::new(vec![DEX.to_vec()]);
        assert_eq!(a.call(KEYS, "get", "()Ljava/lang/String;", &[]), Ok(text("this one gets asked for")));
        assert_eq!(a.field(KEYS, "PLAIN", "Ljava/lang/String;"), Ok(text("a key in plain sight")));
        // what the phone's clock says is nobody's business
        assert!(a.call(KEYS, "secret", "()Ljava/lang/String;", &[]).unwrap_err().contains("nanoTime"));
        assert!(a.call(KEYS, "nope", "()I", &[]).is_err());
        assert!(a.call(KEYS, "init", "(Ljava/lang/String;)V", &[text("x")]).unwrap_err().contains("native"));
        let hidden: Vec<i64> = b"hidden in base64".iter().map(|b| (b ^ 0x5a) as i64).collect();
        let me = |n: &str, s: &str| (KEYS.to_string(), n.to_string(), s.to_string());
        assert_eq!(a.gives(), [(me("init", "(Ljava/lang/String;)V"), vec![text("java hands this over")]), (me("setKey", "([BJ)I"), vec![Val::Nums(b'B', hidden), Val::Num(1234567890123)])]);
    }

    #[test]
    fn makes_what_the_app_makes() {
        let all = App::new(vec![DEX.to_vec()]).makes(Instant::now() + std::time::Duration::from_secs(60));
        let has = |k: &[u8]| all.iter().any(|a| a == k);
        assert!(has(b"ninaepbestke_13") && has(b"hidden in base64".map(|b| b ^ 0x5a).as_slice()) && has(b"this one gets asked for"), "{all:?}");
        // one of the tests in rfc 6070
        assert_eq!(stretch::<Sha1>(b"password", b"salt", 2)[0], [0xea, 0x6c, 0x01, 0x4d, 0xc7, 0x2d, 0x6f, 0x8c, 0xcd, 0x1e, 0xd9, 0x2a, 0xce, 0x1d, 0x41, 0xf0]);
    }

    #[test]
    fn takes_things_apart() {
        assert_eq!(takes("(I[BJ[[Ljava/lang/String;Z)V"), ["I", "[B", "J", "[[Ljava/lang/String;", "Z"]);
        assert_eq!(takes("([[[)V"), ["[[["]);
        assert!(takes("nonsense").is_empty() && takes("()V").is_empty());
    }

    /// one class per piece of smali. only for what javac wouldn't make
    fn smali(classes: &[&str]) -> App {
        let files: Vec<(String, String)> = classes.iter().enumerate().map(|(i, c)| (format!("{i}.smali"), c.to_string())).collect();
        App::new(vec![crate::asm::read(&files, 35).unwrap()])
    }

    #[test]
    fn texts_stay_as_they_are() {
        // a zero, half of an emoji and a whole one. utf-8 has no way to write the second one
        let a = smali(&[r#".class LA;
.super Ljava/lang/Object;
.field static s:Ljava/lang/String; = "a\u0000\ud83d-\ud83c\udfae"
.method static code()Ljava/lang/String;
    .registers 1
    const-string v0, " a\u0000\ud83d-\ud83c\udfae"
    invoke-virtual {v0}, Ljava/lang/String;->trim()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#]);
        let want = Val::Text(vec![97, 0, 0xd83d, 45, 0xd83c, 0xdfae]);
        assert_eq!(a.field("A", "s", "Ljava/lang/String;"), Ok(want.clone()));
        assert_eq!(a.call("A", "code", "()Ljava/lang/String;", &[]), Ok(want));
    }

    #[test]
    fn says_so_when_it_cant_read_a_start_value() {
        let a = App::new(vec![HIDDEN.to_vec()]);
        assert!(a.field("com/fake/my_app/Odd", "f", "F").is_err());
        // whatever comes after one it doesn't know still counts
        let a = smali(&[".class LA;\n.super Ljava/lang/Object;\n.field static a:D = 1.5\n.field static b:I = 7\n.field static c:I\n"]);
        assert!(a.field("A", "a", "D").is_err());
        assert_eq!((a.field("A", "b", "I"), a.field("A", "c", "I")), (Ok(Val::Num(7)), Ok(Val::Num(0))));
    }

    const PARENT: &str = r#".class LP;
.super Ljava/lang/Object;
.field private a:I
.field static n:I = 5
.method constructor <init>()V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    const/4 v0, 3
    iput v0, p0, LP;->a:I
    return-void
.end method
.method private who()I
    .registers 2
    iget v0, p0, LP;->a:I
    return v0
.end method
.method ask()I
    .registers 2
    invoke-direct {p0}, LP;->who()I
    move-result v0
    return v0
.end method
"#;
    const CHILD: &str = r#".class LC;
.super LP;
.field private a:I
.method constructor <init>()V
    .registers 2
    invoke-direct {p0}, LP;-><init>()V
    const/4 v0, 4
    iput v0, p0, LC;->a:I
    return-void
.end method
.method private who()I
    .registers 2
    const/16 v0, 99
    return v0
.end method
.method static parents()I
    .registers 1
    new-instance v0, LC;
    invoke-direct {v0}, LC;-><init>()V
    invoke-virtual {v0}, LC;->ask()I
    move-result v0
    return v0
.end method
.method static shared()I
    .registers 1
    const/4 v0, 6
    sput v0, LC;->n:I
    sget v0, LP;->n:I
    return v0
.end method
"#;

    #[test]
    fn a_parent_keeps_its_own_things() {
        // both have a private field `a` and a private method `who`. 99 = the child's method, 4 = the child's field
        let a = smali(&[PARENT, CHILD]);
        assert_eq!(a.call("C", "parents", "()I", &[]), Ok(Val::Num(3)));
        // a static one is the same one, whichever name somebody uses for it
        assert_eq!(a.call("C", "shared", "()I", &[]), Ok(Val::Num(6)));
    }

    #[test]
    fn same_as_a_phone() {
        let run = |name: &str, sig: &str, args: &[Val]| text_method(name, sig, args);
        assert_eq!(run("trim", "()Ljava/lang/String;", &[Val::Text(vec![32, 0xd800, 1])]), Ok(Val::Text(vec![0xd800])));
        let a = smali(&[r#".class LA;
.super Ljava/lang/Object;
.method static builder()Z
    .registers 3
    const-string v0, "abc"
    new-instance v1, Ljava/lang/StringBuilder;
    invoke-direct {v1, v0}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V
    invoke-virtual {v0, v1}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z
    move-result v0
    return v0
.end method
.method static same()Z
    .registers 2
    const-string v0, "abc"
    const-string v1, "abc"
    if-ne v0, v1, :no
    const/4 v0, 1
    return v0
    :no
    const/4 v0, 0
    return v0
.end method
.method static digit(I)I
    .registers 2
    const/16 v0, 10
    invoke-static {p0, v0}, Ljava/lang/Character;->digit(CI)I
    move-result p0
    return p0
.end method
.method static decode(Ljava/lang/String;I)[B
    .registers 2
    invoke-static {p0, p1}, Landroid/util/Base64;->decode(Ljava/lang/String;I)[B
    move-result-object p0
    return-object p0
.end method
.method static copy()V
    .registers 4
    const/4 v0, 1
    new-array v1, v0, [I
    new-array v2, v0, [B
    const/4 v3, 0
    invoke-static {v1, v3, v2, v3, v0}, Ljava/lang/System;->arraycopy(Ljava/lang/Object;ILjava/lang/Object;II)V
    return-void
.end method
"#]);
        assert_eq!(a.call("A", "builder", "()Z", &[]), Ok(Val::Num(0)));
        // java keeps one of each text in the code, others can be the same one or not. so: no idea
        assert!(a.call("A", "same", "()Z", &[]).is_err());
        assert_eq!(a.call("A", "digit", "(I)I", &[Val::Num(0x37)]), Ok(Val::Num(7)));
        assert!(a.call("A", "digit", "(I)I", &[Val::Num(0x663)]).is_err());
        assert!(a.call("A", "copy", "()V", &[]).unwrap_err().contains("kind"));
        let decode = |s: &str, flags: i64| a.call("A", "decode", "(Ljava/lang/String;I)[B", &[text(s), Val::Num(flags)]);
        assert_eq!(decode("-_8=", 8), Ok(Val::Nums(b'B', vec![-5, -1])));
        assert_eq!(decode("+/8", 0), Ok(Val::Nums(b'B', vec![-5, -1])));
        // the normal one skips those two, that's not the same as knowing them
        assert!(decode("-_8=", 0).is_err() && decode("+/8=", 8).is_err() && decode("+/8==", 0).is_err());
    }

    #[test]
    fn survives_broken_code() {
        let mut rng = 7u64;
        let mut next = |n: usize| { rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (rng >> 33) as usize % n };
        let (begin, mut worst) = (std::time::Instant::now(), 0);
        for i in 0..1500 {
            let one = std::time::Instant::now();
            let mut b = DEX.to_vec();
            for _ in 0..1 + i % 6 {
                // mostly in the code
                let at = if next(4) == 0 { next(b.len()) } else { 0x100 + next(b.len() / 2) };
                b[at] = next(256) as u8;
            }
            let a = App::new(vec![b]);
            let _ = (a.gives(), a.makes(begin + std::time::Duration::from_secs(60)));
            for (n, s) in [("get", "()Ljava/lang/String;"), ("hidden", "()[B"), ("made", "[B")] {
                let _ = a.call(KEYS, n, s, &[]);
            }
            let _ = a.call(KEYS, "mixed", "(Ljava/lang/String;I)[B", &[text("salt"), Val::Num(11)]);
            worst = worst.max(one.elapsed().as_millis());
            assert!(worst < 30_000, "number {i} takes forever");
            if begin.elapsed().as_secs() > 15 {
                break;
            }
        }
        println!("{worst} ms for the slowest one, {:?} for all", begin.elapsed());
    }
}
