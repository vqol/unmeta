//! android packs the manifest, layouts, texts, colors and styles into its own binary formats. this turns them back into the
//! xml people wrote. two formats: `resources.arsc` is one big table of names and values, and every .xml is packed by itself.
//! input is hostile, so nothing in here trusts a size, a count or an offset
pub mod pack;

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write;

fn u8at(b: &[u8], at: usize) -> Option<u8> {
    b.get(at).copied()
}
fn u16at(b: &[u8], at: usize) -> Option<usize> {
    b.get(at..at.checked_add(2)?).map(|x| u16::from_le_bytes([x[0], x[1]]) as usize)
}
fn u32at(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at.checked_add(4)?).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]))
}

const NONE: u32 = u32::MAX;
pub const TABLE: &str = "resources.arsc";

/// both formats are boxes in boxes: what it is, how long its header is, how long all of it is
#[derive(Clone, Copy)]
struct Chunk<'a> {
    kind: usize,
    head: usize,
    b: &'a [u8],
}

/// stops at the first one that makes no sense
fn chunks(b: &[u8]) -> impl Iterator<Item = Chunk<'_>> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let (kind, head, size) = (u16at(b, at)?, u16at(b, at + 2)?, u32at(b, at + 4)? as usize);
        let whole = b.get(at..at.checked_add(size)?).filter(|_| size >= 8 && head >= 8 && head <= size)?;
        at += size;
        Some(Chunk { kind, head, b: whole })
    })
}

/// a list of strings
#[derive(Clone, Copy)]
struct Pool<'a> {
    b: &'a [u8],
    count: usize,
    styles: usize,
    utf8: bool,
    text: usize,
    style: usize,
}

impl<'a> Pool<'a> {
    fn read(c: Chunk<'a>) -> Option<Pool<'a>> {
        let n = |at| u32at(c.b, at).map(|x| x as usize);
        let p = Pool { b: c.b, count: n(8)?, styles: n(12)?, utf8: n(16)? & 1 << 8 != 0, text: n(20)?, style: n(24)? };
        // a count that doesn't fit is a lie
        (c.kind == 1 && p.count.checked_add(p.styles)? <= c.b.len() / 4).then_some(p)
    }

    fn get(&self, i: u32) -> Option<Cow<'a, str>> {
        let i = i as usize;
        if i >= self.count {
            return None;
        }
        let mut at = self.text.checked_add(u32at(self.b, 28 + i * 4)? as usize)?;
        if self.utf8 {
            // the length in letters, then in bytes. the high bit says there's another byte of it
            let mut len = || {
                let a = u8at(self.b, at)? as usize;
                at += 1;
                if a & 0x80 == 0 {
                    return Some(a);
                }
                at += 1;
                Some((a & 0x7f) << 8 | u8at(self.b, at - 1)? as usize)
            };
            len()?;
            let n = len()?;
            let b = self.b.get(at..at.checked_add(n)?)?;
            return Some(match std::str::from_utf8(b) {
                Ok(s) => s.into(),
                Err(_) => old_utf8(b).into(),
            });
        }
        let mut n = u16at(self.b, at)?;
        at += 2;
        if n & 0x8000 != 0 {
            n = (n & 0x7fff) << 16 | u16at(self.b, at)?;
            at += 2;
        }
        let b = self.b.get(at..at.checked_add(n * 2)?)?;
        Some(char::decode_utf16(b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]]))).map(|c| c.unwrap_or('\u{fffd}')).collect::<String>().into())
    }

    /// the bold, links and so on in a text: (tag, first letter, last letter)
    fn spans(&self, i: u32) -> Vec<(u32, u32, u32)> {
        let i = i as usize;
        if i >= self.styles {
            return vec![];
        }
        let start = u32at(self.b, 28 + (self.count + i) * 4).and_then(|o| self.style.checked_add(o as usize));
        let one = |at: usize| Some((u32at(self.b, at)?, u32at(self.b, at + 4)?, u32at(self.b, at + 8)?));
        start.map_or(vec![], |s| (0..1000).map_while(|k| one(s + k * 12).filter(|x| x.0 != NONE)).collect())
    }
}

/// some old tools wrote emoji as two halves of three bytes each
fn old_utf8(b: &[u8]) -> String {
    let (mut out, mut at) = (vec![], 0);
    while at < b.len() {
        let c = |i: usize| b.get(at + i).map_or(0, |x| *x as u16 & 0x3f);
        let (v, n) = match b[at] {
            x @ 0..0x80 => (x as u16, 1),
            x @ 0xc0..0xe0 => ((x as u16 & 0x1f) << 6 | c(1), 2),
            x @ 0xe0..0xf0 => ((x as u16 & 0xf) << 12 | c(1) << 6 | c(2), 3),
            _ => (0xfffd, 1),
        };
        out.push(v);
        at += n;
    }
    String::from_utf16_lossy(&out)
}

/// one value. what the number means depends on the kind
#[derive(Clone, Copy, PartialEq)]
struct Val {
    kind: u8,
    data: u32,
}

const REF: u8 = 1;
const THEME: u8 = 2;
const TEXT: u8 = 3;

impl Val {
    fn read(b: &[u8], at: usize) -> Option<Val> {
        Some(Val { kind: u8at(b, at.checked_add(3)?)?, data: u32at(b, at + 4)? })
    }
}

/// names for the numbers an attribute can have, like match_parent for -1
#[derive(Default, Clone)]
struct Attr {
    /// what it can be, one bit each
    formats: u32,
    /// (name, number). flags get added up, enums don't
    names: Vec<(String, u32)>,
}

/// everything but names
static ANY: Attr = Attr { formats: 0xffff, names: vec![] };

const ENUM: u32 = 1 << 16;
const FLAGS: u32 = 1 << 17;

/// android's own names, from the sdk. `cargo test --release android_names -- --ignored` makes the file
fn android() -> &'static Names {
    static ALL: std::sync::OnceLock<Names> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        let b = miniz_oxide::inflate::decompress_to_vec_zlib(include_bytes!("../assets/android.z")).unwrap_or_default();
        let mut all = Names::default();
        // id type/name formats name=number..
        for l in String::from_utf8_lossy(&b).lines() {
            let mut w = l.split(' ');
            let (Some(id), Some(name)) = (w.next().and_then(|i| u32::from_str_radix(i, 16).ok()), w.next()) else { continue };
            all.names.insert(id, name.into());
            if let Some(formats) = w.next().and_then(|f| f.parse().ok()) {
                let names = w.filter_map(|x| x.split_once('=')).filter_map(|(n, v)| Some((n.to_string(), v.parse().ok()?))).collect();
                all.attrs.insert(id, Attr { formats, names });
            }
        }
        all
    })
}

#[derive(Default)]
struct Names {
    /// id -> type/name
    names: HashMap<u32, String>,
    attrs: HashMap<u32, Attr>,
}

enum Value {
    One(Val),
    /// styles, arrays and everything else with more than one thing in it
    Many(u32, Vec<(u32, Val)>),
}

struct Entry {
    id: u32,
    /// what comes behind "values-", or nothing
    when: String,
    value: Value,
    /// which list of strings it's from
    pool: usize,
}

/// everything out of one app's resources.arsc files, split apps have a few
#[derive(Default)]
pub struct Table<'a> {
    own: Names,
    pools: Vec<Pool<'a>>,
    entries: Vec<Entry>,
    /// numbers from before that android version was finished. same names as the real ones
    early: HashSet<u32>,
    /// the ones that couldn't be read
    pub broken: usize,
}

fn type_of(name: &str) -> &str {
    name.split('/').next().unwrap_or("")
}
fn short(name: &str) -> &str {
    name.split_once('/').map_or(name, |x| x.1)
}

/// could somebody have called it that? android is fine with anything, xml and other tools aren't
fn is_name(s: &str) -> bool {
    !s.is_empty() && s.len() < 200 && s.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '-' | '$')) && !s.starts_with(['.', '-'])
}

impl<'a> Table<'a> {
    pub fn read(files: &[&'a [u8]]) -> Table<'a> {
        let mut t = Table::default();
        for b in files {
            // every value is at least 8 bytes, so with more than that it's going in circles
            let mut left = b.len() / 8;
            for c in chunks(b).filter(|c| c.kind == 2) {
                let Some(pool) = chunks(&c.b[c.head..]).find_map(Pool::read) else { continue };
                t.pools.push(pool);
                for p in chunks(&c.b[c.head..]).filter(|p| p.kind == 0x200) {
                    t.package(p, &mut left);
                }
            }
        }
        t.fix_names();
        t.find_attrs();
        t
    }

    fn package(&mut self, p: Chunk<'a>, left: &mut usize) -> Option<()> {
        let id = u32at(p.b, 8)? << 24;
        let pool = |at: usize| u32at(p.b, at).and_then(|o| p.b.get(o as usize..)).and_then(|b| chunks(b).next()).and_then(Pool::read);
        let (types, keys) = (pool(268)?, pool(276)?);
        for c in chunks(&p.b[p.head..]).filter(|c| c.kind == 0x201) {
            let kind = u8at(c.b, 8)? as u32;
            let Some(name) = types.get(kind.wrapping_sub(1)).filter(|n| is_name(n)) else {
                self.broken += 1;
                continue;
            };
            // ^ in front = made by android's tools for private things
            self.kind(c, id | kind << 16, name.trim_start_matches('^'), keys, left);
        }
        for c in chunks(&p.b[p.head..]).filter(|c| c.kind == 0x206) {
            self.early.extend(c.b[c.head..].chunks_exact(8).filter_map(|x| u32at(x, 0)));
        }
        Some(())
    }

    /// all values of one type for one kind of phone
    fn kind(&mut self, c: Chunk<'a>, id: u32, name: &str, keys: Pool, left: &mut usize) -> Option<()> {
        let flags = u8at(c.b, 9)?;
        let (count, start) = (u32at(c.b, 12)? as usize, u32at(c.b, 16)? as usize);
        let when = qualifiers(c.b.get(20..c.head)?);
        let list = &c.b[c.head..];
        for i in 0..count.min(list.len() / 2) {
            // three ways to say where: number + offset, short offsets, normal ones
            let (n, o) = if flags & 1 != 0 {
                let (Some(n), Some(o)) = (u16at(list, i * 4), u16at(list, i * 4 + 2)) else { break };
                (n, o * 4)
            } else if flags & 2 != 0 {
                match u16at(list, i * 2)? {
                    0xffff => continue,
                    o => (i, o * 4),
                }
            } else {
                match u32at(list, i * 4) {
                    Some(NONE) => continue,
                    Some(o) => (i, o as usize),
                    None => break,
                }
            };
            if n > 0xffff || *left == 0 {
                self.broken += 1;
                break;
            }
            match entry(c.b, start.checked_add(o)?, left) {
                Some((key, value)) => {
                    let id = id | n as u32;
                    let key = keys.get(key).unwrap_or_default();
                    self.own.names.entry(id).or_insert_with(|| format!("{name}/{key}"));
                    self.entries.push(Entry { id, when: when.clone(), value, pool: self.pools.len() - 1 });
                }
                None => self.broken += 1,
            }
        }
        Some(())
    }

    /// some apps throw the names away or give everything the same one. then the number has to be in there
    fn fix_names(&mut self) {
        let mut seen = HashMap::<&str, usize>::new();
        self.own.names.iter().filter(|n| !self.early.contains(n.0)).for_each(|(_, n)| *seen.entry(n).or_default() += 1);
        let bad: Vec<u32> = self.own.names.iter().filter(|(_, n)| seen.get(&n[..]).is_some_and(|x| *x > 1) || !is_name(short(n))).map(|(i, _)| *i).collect();
        for id in bad {
            let n = self.own.names.get_mut(&id).unwrap();
            *n = format!("{0}/{0}_{id:08x}", type_of(n));
        }
    }

    fn find_attrs(&mut self) {
        for e in &self.entries {
            let Value::Many(_, items) = &e.value else { continue };
            if !matches!(self.own.names.get(&e.id).map(|n| type_of(n)), Some("attr" | "^attr-private")) {
                continue;
            }
            let mut a = Attr::default();
            for (k, v) in items {
                match k {
                    0x0100_0000 => a.formats = v.data,
                    k if k >> 24 == 1 && k >> 16 & 0xff == 0 => {}
                    k => a.names.push((self.name(*k).map_or_else(|| format!("0x{k:08x}"), |n| short(&n.1).to_string()), v.data)),
                }
            }
            self.own.attrs.insert(e.id, a);
        }
    }

    /// (is it android's, type/name)
    fn name(&self, id: u32) -> Option<(bool, Cow<'_, str>)> {
        match id >> 24 {
            // an app that has number 1 itself is android
            1 if !self.own.names.contains_key(&id) => android().names.get(&id).map(|n| (true, n[..].into())),
            _ => self.own.names.get(&id).map(|n| (false, n[..].into())),
        }
    }

    fn attr(&self, id: u32) -> Option<&Attr> {
        self.own.attrs.get(&id).or_else(|| android().attrs.get(&id))
    }

    fn text(&self, v: Val, attr: Option<&Attr>) -> String {
        let d = v.data;
        let mut out = String::new();
        let _ = match v.kind {
            0 => write!(out, "@{}", if d == 1 { "empty" } else { "null" }),
            // 7 and 8 = same thing, but in a library that only gets its number on the phone
            REF | 7 | THEME | 8 => {
                let sign = if matches!(v.kind, REF | 7) { '@' } else { '?' };
                match self.name(d) {
                    _ if d == 0 && sign == '@' => write!(out, "@null"),
                    Some((theirs, n)) => {
                        let n = if sign == '?' && !theirs { n.strip_prefix("attr/").unwrap_or(&n) } else { &n };
                        write!(out, "{sign}{}{n}", if theirs { "android:" } else { "" })
                    }
                    None => write!(out, "{sign}0x{d:08x}"),
                }
            }
            4 => write!(out, "{:?}", f32::from_bits(d)),
            5 => write!(out, "{}{}", complex(d), ["px", "dp", "sp", "pt", "in", "mm"].get(d as usize & 15).unwrap_or(&"?")),
            6 => write!(out, "{}{}", percent(d), ["%", "%p"].get(d as usize & 15).unwrap_or(&"?")),
            0x10 | 0x11 => match attr.and_then(|a| a.say(d)) {
                Some(s) => write!(out, "{s}"),
                None if v.kind == 0x10 => write!(out, "{}", d as i32),
                None => write!(out, "0x{d:x}"),
            },
            0x12 => write!(out, "{}", d != 0),
            0x1c => write!(out, "#{d:08x}"),
            0x1d => write!(out, "#{:06x}", d & 0xff_ffff),
            // one letter per color
            0x1e => write!(out, "#{:x}{:x}{:x}{:x}", d >> 28, d >> 20 & 15, d >> 12 & 15, d >> 4 & 15),
            0x1f => write!(out, "#{:x}{:x}{:x}", d >> 20 & 15, d >> 12 & 15, d >> 4 & 15),
            k => write!(out, "(0x{k:02x}) 0x{d:08x}"),
        };
        out
    }

    /// a value the way it goes into res/values. can_be = what else it could be if it wasn't a text. None = its text isn't there
    fn value(&self, v: Val, pool: usize, can_be: Option<&Attr>) -> Option<String> {
        if v.kind != TEXT {
            return Some(self.text(v, can_be));
        }
        let p = &self.pools[pool];
        let s = p.get(v.data)?;
        let mut spans = p.spans(v.data);
        if spans.is_empty() {
            return Some(if like_a_number(&s, can_be) { hide_first(&s, false) } else { quote(&s) });
        }
        // the ones on the outside first
        spans.sort_by_key(|x| (x.1, std::cmp::Reverse(x.2)));
        let units: Vec<u16> = s.encode_utf16().collect();
        let (mut out, mut open, mut done) = (String::new(), Vec::<(u32, String)>::new(), 0);
        let words = |out: &mut String, from: usize, to: usize| {
            let to = to.min(units.len());
            if from < to {
                let mut t = String::new();
                // spaces at the ends or two in a row would be gone. quotes can't go around a tag, so they're written as numbers
                for (i, c) in units[from..to].split_inclusive(|u| *u == 32).scan(from, |at, c| { *at += c.len(); Some((*at - 1, c)) }) {
                    let lost = units[i] == 32 && (i == 0 || i + 1 == units.len() || units[i - 1] == 32);
                    t.push_str(&plain(&String::from_utf16_lossy(&c[..c.len() - lost as usize]), i == 0 || from == 0 && t.is_empty()));
                    t.push_str(if lost { "\\u0020" } else { "" });
                }
                out.push_str(&t);
            }
            to.max(from)
        };
        for (tag, first, last) in spans {
            let tag = p.get(tag)?;
            // one with nothing in it ends before it starts
            let end = last.wrapping_add(1).max(first);
            while open.last().is_some_and(|o| o.0 <= first) {
                let (end, tag) = open.pop().unwrap();
                done = words(&mut out, done, end as usize);
                let _ = write!(out, "</{tag}>");
            }
            done = words(&mut out, done, first as usize);
            // "a;href=https://..;x=y"
            let mut w = tag.split(';');
            let name = w.next().filter(|n| is_name(n))?.to_string();
            let _ = write!(out, "<{name}");
            for (k, v) in w.filter_map(|x| x.split_once('=')).filter(|x| is_name(x.0)) {
                let _ = write!(out, " {k}=\"{}\"", escape(v, true));
            }
            out.push('>');
            // one that ends after the one it's in would break the xml
            open.push((open.last().map_or(end, |o| end.min(o.0)), name));
        }
        while let Some((end, tag)) = open.pop() {
            done = words(&mut out, done, end as usize);
            let _ = write!(out, "</{tag}>");
        }
        words(&mut out, done, units.len());
        Some(out)
    }

    /// packed file -> what it was called before. some apps get short names in the store
    pub fn files(&self, there: &HashSet<String>) -> HashMap<String, String> {
        let mut out = HashMap::new();
        for e in &self.entries {
            let Some((path, name)) = self.file(e).zip(self.own.names.get(&e.id)) else { continue };
            if !there.contains(&path[..]) {
                continue;
            }
            let file = path.rsplit('/').next().unwrap_or("");
            // .9.png is one ending
            let end = if file.ends_with(".9.png") { ".9.png" } else { file.rfind('.').map_or("", |i| &file[i..]) };
            let when = if e.when.is_empty() { String::new() } else { format!("-{}", e.when) };
            out.entry(path.to_string()).or_insert(format!("res/{}{when}/{}{end}", type_of(name), short(name)));
        }
        out
    }

    /// layouts, pictures and so on are only a path in here
    fn file(&self, e: &Entry) -> Option<Cow<'a, str>> {
        let Value::One(Val { kind: TEXT, data }) = e.value else { return None };
        let kind = type_of(self.own.names.get(&e.id)?);
        self.pools[e.pool].get(data).filter(|s| kind != "string" && s.contains('/') && !s.contains(['\n', ' ']))
    }

    /// (path, xml) for all of res/values. there = the files that are really in the app
    pub fn values(&mut self, there: &HashSet<String>) -> Vec<(String, String)> {
        let mut out = BTreeMap::<String, String>::new();
        let mut order: Vec<usize> = (0..self.entries.len()).collect();
        order.sort_by_key(|i| self.entries[*i].id);
        let (mut broken, mut seen, mut size) = (0, HashSet::new(), 0);
        let limit = most(self.pools.iter().map(|p| p.b.len()).sum::<usize>() + self.entries.len() * 16);
        for e in order.into_iter().map(|i| &self.entries[i]) {
            if self.file(e).is_some_and(|f| there.contains(&f[..])) || !seen.insert((e.id, &e.when)) {
                continue;
            }
            let name = &self.own.names[&e.id];
            let when = if e.when.is_empty() { String::new() } else { format!("-{}", e.when) };
            let Some(x) = self.element(e, type_of(name), short(name)) else {
                broken += 1;
                continue;
            };
            let all = out.entry(format!("res/values{when}/{}s.xml", type_of(name).trim_end_matches('s'))).or_insert_with(|| START.into());
            all.push_str(&x);
            size += x.len();
            if size > limit {
                broken += 1;
                break;
            }
        }
        let mut ids: Vec<_> = self.own.names.iter().collect();
        ids.sort();
        if !ids.is_empty() {
            let all = ids.iter().map(|(id, n)| format!("    <public type=\"{}\" name=\"{}\" id=\"0x{id:08x}\" />\n", type_of(n), short(n))).collect::<String>();
            out.insert("res/values/public.xml".into(), START.to_string() + &all);
        }
        self.broken += broken;
        out.into_iter().map(|(n, x)| (n, x + "</resources>\n")).collect()
    }

    fn element(&self, e: &Entry, kind: &str, name: &str) -> Option<String> {
        let mut out = String::new();
        let (parent, items) = match &e.value {
            Value::One(v) => {
                let v = self.value(*v, e.pool, if kind == "string" { None } else { Some(&ANY) })?;
                let _ = match kind {
                    "id" => writeln!(out, "    <item type=\"id\" name=\"{name}\" />"),
                    "string" => {
                        // more than one %d without a number needs this, or it won't pack again
                        let loose = v.replace("%%", "").split('%').skip(1).filter(|s| !s.trim_start_matches(|c: char| c.is_ascii_digit()).starts_with('$')).count();
                        writeln!(out, "    <string name=\"{name}\"{}>{v}</string>", if loose > 1 { " formatted=\"false\"" } else { "" })
                    }
                    "bool" | "color" | "integer" => writeln!(out, "    <{kind} name=\"{name}\">{v}</{kind}>"),
                    "dimen" | "fraction" if !v.ends_with(|c: char| c.is_ascii_digit()) => writeln!(out, "    <{kind} name=\"{name}\">{v}</{kind}>"),
                    _ => writeln!(out, "    <item type=\"{kind}\" name=\"{name}\">{v}</item>"),
                };
                return Some(out);
            }
            Value::Many(p, i) => (*p, i),
        };
        match kind {
            "attr" => {
                let a = self.own.attrs.get(&e.id)?;
                let formats: Vec<&str> = [(1, "reference"), (2, "string"), (4, "integer"), (8, "boolean"), (16, "color"), (32, "float"), (64, "dimension"), (128, "fraction")]
                    .iter().filter(|f| a.formats & f.0 != 0).map(|f| f.1).collect();
                let _ = write!(out, "    <attr name=\"{name}\"");
                if a.formats & 0xffff == 0xffff || formats.is_empty() {
                    // anything goes, or only the names below
                } else {
                    let _ = write!(out, " format=\"{}\"", formats.join("|"));
                }
                let limit = |k: u32| items.iter().find(|i| i.0 == k).map(|i| i.1.data as i32);
                for (k, n) in [(0x0100_0001, "min"), (0x0100_0002, "max")] {
                    if let Some(v) = limit(k) {
                        let _ = write!(out, " {n}=\"{v}\"");
                    }
                }
                if a.names.is_empty() {
                    out.push_str(" />\n");
                    return Some(out);
                }
                out.push_str(">\n");
                for (n, v) in &a.names {
                    let _ = if a.formats & FLAGS != 0 { writeln!(out, "        <flag name=\"{n}\" value=\"0x{v:x}\" />") } else { writeln!(out, "        <enum name=\"{n}\" value=\"{}\" />", *v as i32) };
                }
                out.push_str("    </attr>\n");
            }
            "style" => {
                let p = if parent == 0 { String::new() } else { self.text(Val { kind: REF, data: parent }, None) };
                // without a parent the part in front of the dot is the parent, so "none" has to be said
                let p = if p.is_empty() && !name.contains('.') { String::new() } else { format!(" parent=\"{p}\"") };
                let _ = write!(out, "    <style name=\"{name}\"{p}");
                if items.is_empty() {
                    out.push_str(" />\n");
                    return Some(out);
                }
                out.push_str(">\n");
                for (k, v) in items {
                    let n = self.name(*k).map_or_else(|| format!("0x{k:08x}"), |(theirs, n)| format!("{}{}", if theirs { "android:" } else { "" }, short(&n)));
                    let _ = writeln!(out, "        <item name=\"{n}\">{}</item>", self.value(*v, e.pool, self.attr(*k).or(Some(&ANY)))?);
                }
                out.push_str("    </style>\n");
            }
            "array" => {
                // one that points at a text is a text
                let all = |k: &[u8], to: &str| !items.is_empty() && items.iter().all(|(_, v)| k.contains(&v.kind) || v.kind == REF && self.name(v.data).is_some_and(|n| type_of(&n.1) == to));
                let tag = if all(&[TEXT], "string") { "string-array" } else if all(&[0x10, 0x11], "integer") { "integer-array" } else { "array" };
                let _ = writeln!(out, "    <{tag} name=\"{name}\">");
                for (_, v) in items {
                    let _ = writeln!(out, "        <item>{}</item>", self.value(*v, e.pool, if tag == "string-array" { None } else { Some(&ANY) })?);
                }
                let _ = writeln!(out, "    </{tag}>");
            }
            "plurals" => {
                let _ = writeln!(out, "    <plurals name=\"{name}\">");
                for (k, v) in items {
                    let n = ["other", "zero", "one", "two", "few", "many"].get(k.wrapping_sub(0x0100_0004) as usize)?;
                    let _ = writeln!(out, "        <item quantity=\"{n}\">{}</item>", self.value(*v, e.pool, None)?);
                }
                out.push_str("    </plurals>\n");
            }
            _ => return None,
        }
        Some(out)
    }

    /// one packed .xml file back to text
    pub fn xml(&self, b: &[u8]) -> Result<String, String> {
        let whole = chunks(b).next().filter(|c| is_xml(b) && c.kind == 3).ok_or("it's cut short")?;
        let inside = || chunks(&whole.b[whole.head..]);
        let pool = inside().find_map(Pool::read).ok_or("its list of strings is broken")?;
        let ids = inside().find(|c| c.kind == 0x180).map_or(&[][..], |c| &c.b[c.head..]);
        let s = |i: u32| if i == NONE { None } else { pool.get(i) };
        let nodes: Vec<Chunk> = inside().filter(|c| (0x100..0x105).contains(&c.kind)).collect();
        // what's short in the file can't be endless as text
        let limit = most(b.len());

        // (address, short name for it). the root says all of them
        let mut spaces: Vec<(String, String)> = vec![];
        let mut add = |uri: &str, want: Option<&str>| {
            if uri.is_empty() || spaces.iter().any(|x| x.0 == uri) {
                return;
            }
            let want = want.filter(|w| is_name(w)).unwrap_or(match uri { ANDROID => "android", "http://schemas.android.com/apk/res-auto" => "app", _ => "ns" });
            let name = (1..).map(|n| if n == 1 { want.to_string() } else { format!("{want}{n}") }).find(|n| !spaces.iter().any(|x| x.1 == *n)).unwrap();
            spaces.push((uri.into(), name));
        };
        for n in &nodes {
            let at = |i| u32at(n.b, n.head + i).unwrap_or(NONE);
            if n.kind == 0x100 {
                add(&s(at(4)).unwrap_or_default(), s(at(0)).as_deref());
            }
        }
        let tags = nodes.iter().filter(|n| n.kind == 0x102).map(|n| Tag::read(n).ok_or("a tag in it is broken")).collect::<Result<Vec<_>, _>>()?;
        for (i, a) in tags.iter().flat_map(|t| &t.attrs).enumerate() {
            if i > limit {
                return Err("it never ends".into());
            }
            // protected apps take the address away, the number still says whose it is
            let theirs = u32at(ids, a.name as usize * 4).is_some_and(|i| i >> 24 == 1);
            add(&if theirs { ANDROID.into() } else { s(a.space).unwrap_or_default() }, None);
        }
        let short_for = |uri: &str| spaces.iter().find(|x| x.0 == uri).map(|x| &x.1[..]);

        let mut out = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n");
        let mut open: Vec<String> = vec![];
        let mut tags = tags.iter();
        // is the last tag still missing its >, and did anything come after it?
        let (mut fresh, mut inline, mut roots) = (false, false, 0);
        for n in &nodes {
            if out.len() > limit {
                return Err("it never ends".into());
            }
            match n.kind {
                0x102 => {
                    let t = tags.next().unwrap();
                    let name = s(t.name).filter(|n| is_name(n)).ok_or("a tag in it has no name")?;
                    let name = match s(t.space).as_deref().and_then(short_for) {
                        Some(p) => format!("{p}:{name}"),
                        None => name.into(),
                    };
                    if fresh {
                        out.push_str(">\n");
                    }
                    roots += open.is_empty() as usize;
                    let pad = "    ".repeat(open.len().min(100));
                    let _ = write!(out, "{}<{name}", if inline { "" } else { &pad });
                    let mut all: Vec<String> = vec![];
                    if open.is_empty() {
                        all.extend(spaces.iter().map(|(u, n)| format!("xmlns:{n}=\"{}\"", escape(u, true))));
                    }
                    let (mut had, mut size) = (HashSet::new(), 0);
                    for a in &t.attrs {
                        if out.len() + size > limit {
                            return Err("it never ends".into());
                        }
                        let id = u32at(ids, a.name as usize * 4).filter(|i| *i != 0);
                        // the number is what counts on a phone, the text next to it can say anything
                        let known = id.and_then(|i| self.name(i)).map(|(theirs, n)| (theirs, short(&n).to_string()));
                        let theirs = id.is_some_and(|i| i >> 24 == 1);
                        let name = known.map(|k| k.1).or_else(|| s(a.name).filter(|n| is_name(n)).map(|n| n.into())).or(id.map(|i| format!("attr_{i:08x}"))).ok_or("something in it has no name")?;
                        let space = if theirs { short_for(ANDROID) } else { s(a.space).as_deref().and_then(short_for) };
                        let name = space.map_or(name.clone(), |p| format!("{p}:{name}"));
                        let v = match a.value.kind {
                            TEXT => {
                                let t = s(a.value.data).or_else(|| s(a.raw)).ok_or("a text in it is missing")?;
                                if like_a_number(&t, id.and_then(|i| self.attr(i)).or(Some(&ANY))) { hide_first(&t, true) } else { attribute(&t) }
                            }
                            _ => escape(&self.text(a.value, id.and_then(|i| self.attr(i))), true),
                        };
                        // twice the same would break the xml, and phones only look at the first
                        if had.insert(name.clone()) {
                            size += name.len() + v.len();
                            all.push(format!("{name}=\"{v}\""));
                        }
                    }
                    // one on its own fits behind the name
                    let between = if all.len() < 2 { " ".into() } else { format!("\n{pad}    ") };
                    all.iter().for_each(|a| { let _ = write!(out, "{between}{a}"); });
                    open.push(name);
                    (fresh, inline) = (true, false);
                }
                0x103 => {
                    let name = open.pop().ok_or("it closes more than it opens")?;
                    if fresh {
                        out.push_str(" />");
                    } else {
                        let _ = write!(out, "{}</{name}>", if inline { String::new() } else { "    ".repeat(open.len().min(100)) });
                    }
                    (fresh, inline) = (false, false);
                    out.push('\n');
                }
                0x104 => {
                    let t = u32at(n.b, n.head).and_then(s).ok_or("a text in it is missing")?;
                    if open.is_empty() {
                        return Err("there's text outside of everything".into());
                    }
                    if fresh {
                        out.push('>');
                    } else if !inline {
                        // the line break behind the last tag would be a part of it
                        out.pop();
                    }
                    out.push_str(&escape(&t, false));
                    (fresh, inline) = (false, true);
                }
                _ => {}
            }
        }
        if roots != 1 || !open.is_empty() {
            return Err("it's cut short".into());
        }
        Ok(out)
    }

    /// for the file with android's own names
    #[cfg(test)]
    fn list(&self) -> String {
        let mut ids: Vec<_> = self.own.names.iter().collect();
        ids.sort();
        ids.iter().map(|(id, n)| {
            let a = self.own.attrs.get(id).map_or(String::new(), |a| format!(" {}{}", a.formats, a.names.iter().map(|(n, v)| format!(" {n}={v}")).collect::<String>()));
            format!("{id:08x} {n}{a}\n")
        }).collect()
    }
}

/// how long the text of something this big can get. the same long string can be in there a million times
fn most(packed: usize) -> usize {
    packed.saturating_mul(50) + 1_000_000
}

const START: &str = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<resources>\n";
const ANDROID: &str = "http://schemas.android.com/apk/res/android";

struct Tag {
    space: u32,
    name: u32,
    attrs: Vec<TagAttr>,
}

struct TagAttr {
    space: u32,
    name: u32,
    raw: u32,
    value: Val,
}

impl Tag {
    fn read(n: &Chunk) -> Option<Tag> {
        let b = n.b.get(n.head..)?;
        let (start, size, count) = (u16at(b, 8)?, u16at(b, 10)?, u16at(b, 12)?);
        // smaller ones would lie on top of each other
        if size < 20 && count > 0 {
            return None;
        }
        let attrs = (0..count).map(|i| {
            let at = start + i * size;
            Some(TagAttr { space: u32at(b, at)?, name: u32at(b, at + 4)?, raw: u32at(b, at + 8)?, value: Val::read(b, at + 12)? })
        }).collect::<Option<_>>()?;
        Some(Tag { space: u32at(b, 0)?, name: u32at(b, 4)?, attrs })
    }
}

/// is it a packed one?
pub fn is_xml(b: &[u8]) -> bool {
    b.starts_with(&[3, 0, 8, 0])
}

/// (number of its name, value)
fn entry(b: &[u8], at: usize, left: &mut usize) -> Option<(u32, Value)> {
    let (size, flags) = (u16at(b, at)?, u16at(b, at.checked_add(2)?)?);
    *left = left.checked_sub(1)?;
    // everything in 8 bytes: name, kind, value
    if flags & 8 != 0 {
        return Some((size as u32, Value::One(Val { kind: (flags >> 8) as u8, data: u32at(b, at + 4)? })));
    }
    let key = u32at(b, at + 4)?;
    if flags & 1 == 0 {
        return Some((key, Value::One(Val::read(b, at + size)?)));
    }
    let (parent, count) = (u32at(b, at + 8)?, u32at(b, at + 12)? as usize);
    *left = left.checked_sub(count)?;
    let items = (0..count).map(|i| Some((u32at(b, at + size + i * 12)?, Val::read(b, at + size + i * 12 + 4)?))).collect::<Option<_>>()?;
    Some((key, Value::Many(parent, items)))
}

impl Attr {
    /// the name for a number, or a few with | between them
    fn say(&self, v: u32) -> Option<String> {
        if self.formats & (ENUM | FLAGS) == 0 {
            return None;
        }
        // the first one with that number, match_parent and fill_parent are the same
        let exact = self.names.iter().rfind(|n| n.1 == v).map(|n| n.0.clone());
        if exact.is_some() || self.formats & FLAGS == 0 || v == 0 {
            return exact;
        }
        // the one that adds the most goes first, and says the least that was there already
        let (mut have, mut out) = (0, vec![]);
        while let Some((n, x)) = self.names.iter().filter(|n| n.1 & v == n.1 && n.1 & !have != 0).min_by_key(|n| (32 - (n.1 & !have).count_ones(), n.1.count_ones())) {
            have |= x;
            out.push(&n[..]);
        }
        // some of it has no name = the number is the only thing that's right
        (have == v).then(|| out.join("|"))
    }
}

/// a number the way android packs it: 24 bits, and where the point is
fn unpack(d: u32) -> f64 {
    (d as i32 >> 8) as f64 / [1.0, (1 << 7) as f64, (1 << 15) as f64, (1 << 23) as f64][(d >> 4 & 3) as usize]
}

/// same as android's tools do it
fn pack(v: f64) -> u32 {
    let bits = (v.abs() * (1 << 23) as f64 + 0.5) as u64;
    let (point, shift) = match bits {
        b if b & 0x7f_ffff == 0 => (0, 23),
        b if b >> 23 == 0 => (3, 0),
        b if b >> 31 == 0 => (2, 8),
        b if b >> 39 == 0 => (1, 16),
        _ => (0, 23),
    };
    let n = (bits >> shift) as u32 & 0xff_ffff;
    (if v < 0.0 { n.wrapping_neg() & 0xff_ffff } else { n }) << 8 | point << 4
}

/// the shortest number that packs to the same thing. 0.1 gets packed as 0.10000002384185791
fn shortest(d: u32, times: f64) -> String {
    let v = unpack(d) * times;
    (0..12).map(|n| format!("{v:.n$}")).find(|s| s.parse::<f64>().is_ok_and(|x| pack((x / times) as f32 as f64) == d & !0xf)).unwrap_or(format!("{v}"))
}

fn complex(d: u32) -> String {
    shortest(d, 1.0)
}
fn percent(d: u32) -> String {
    shortest(d, 100.0)
}

/// the number, color or whatever somebody wrote there. None = it's only a text. what starts with @ or ? isn't for this
fn guess(t: &str, a: &Attr) -> Option<Val> {
    let can = |f: u32| a.formats & f != 0;
    let val = |kind, data| Some(Val { kind, data });
    if t.is_empty() {
        return None;
    }
    if can(ENUM) {
        if let Some(n) = a.names.iter().find(|n| n.0 == t) {
            return val(0x10, n.1);
        }
    }
    if can(FLAGS) {
        if let Some(all) = t.split('|').map(|t| a.names.iter().find(|n| n.0 == t).map(|n| n.1)).try_fold(0, |x, n| Some(x | n?)) {
            return val(0x11, all);
        }
    }
    if let Some(hex) = t.strip_prefix('#').filter(|h| can(16) && h.bytes().all(|c| c.is_ascii_hexdigit())) {
        let n = u32::from_str_radix(hex, 16).ok()?;
        // every digit twice
        let wide = (0..4).map(|i| (n >> (i * 4) & 15) * 0x11 << (i * 8)).sum::<u32>();
        return match hex.len() {
            3 => val(0x1f, wide | 0xff00_0000),
            4 => val(0x1e, wide),
            6 => val(0x1d, n | 0xff00_0000),
            8 => val(0x1c, n),
            _ => None,
        };
    }
    if can(8) && matches!(t, "true" | "false") {
        return val(0x12, if t == "true" { NONE } else { 0 });
    }
    // how something looks that nothing has a name for
    if let Some((k, d)) = t.strip_prefix("(0x").and_then(|t| t.split_once(") 0x")) {
        return val(u8::from_str_radix(k, 16).ok()?, u32::from_str_radix(d, 16).ok()?);
    }
    if !t.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '-' | '.')) {
        return None;
    }
    if can(4 | ENUM | FLAGS) {
        if let Some(d) = t.strip_prefix("0x").and_then(|h| u32::from_str_radix(h, 16).ok()) {
            return val(0x11, d);
        }
        if let Ok(d) = t.parse::<i32>() {
            return val(0x10, d as u32);
        }
    }
    let split = t.find(|c: char| c.is_ascii_lowercase() && c != 'e' || c == '%').unwrap_or(t.len());
    let (n, unit) = t.split_at(split);
    let n = n.parse::<f32>().ok().filter(|n| n.is_finite())?;
    let nth = |all: &[&str]| all.iter().position(|u| *u == unit).map(|i| i as u32);
    if unit.is_empty() {
        return if can(32) { val(4, n.to_bits()) } else { None };
    }
    if let Some(i) = nth(&["px", "dp", "sp", "pt", "in", "mm", "dip"]).filter(|_| can(64)) {
        return val(5, pack(n as f64) | if i == 6 { 1 } else { i });
    }
    nth(&["%", "%p"]).filter(|_| can(128)).and_then(|i| val(6, pack((n as f64 / 100.0) as f32 as f64) | i))
}

fn like_a_number(t: &str, a: Option<&Attr>) -> bool {
    a.is_some_and(|a| guess(t, a).is_some())
}

/// it's a text, even if it looks like something else. the first letter as its number says so, android's tools get that too
fn hide_first(t: &str, in_quotes: bool) -> String {
    let c = t.chars().next().unwrap_or(' ');
    let rest = &t[c.len_utf8().min(t.len())..];
    format!("\\u{:04x}{}", c as u32, if in_quotes { attribute(rest) } else { plain(rest, false) })
}

/// for xml. in_quotes = it's an attribute
fn escape(s: &str, in_quotes: bool) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            // ]]> means something in xml, also outside of where it does
            '>' if out.ends_with("]]") => out.push_str("&gt;"),
            '"' if in_quotes => out.push_str("&quot;"),
            '\n' | '\t' if in_quotes => { let _ = write!(out, "&#{};", c as u32); }
            '\r' => out.push_str("&#13;"),
            // not allowed in xml at all, not even with a number
            '\0'..' ' if c != '\n' && c != '\t' => { let _ = write!(out, "\\u{:04x}", c as u32); }
            '\u{fffe}' | '\u{ffff}' => { let _ = write!(out, "\\u{:04x}", c as u32); }
            c => out.push(c),
        }
    }
    out
}

/// android's tools read \n, @ and ? in a text as something special, so those need a \ to come out the same again
fn plain(s: &str, start: bool) -> String {
    let mut t = String::with_capacity(s.len());
    for (i, c) in s.chars().enumerate() {
        match c {
            '\\' => t.push_str("\\\\"),
            '\n' => t.push_str("\\n"),
            '\t' => t.push_str("\\t"),
            '\'' => t.push_str("\\'"),
            '"' => t.push_str("\\\""),
            '@' | '?' if start && i == 0 => { t.push('\\'); t.push(c) }
            c => t.push(c),
        }
    }
    escape(&t, false)
}

/// a text in res/values. spaces at the ends or two in a row only stay when it's in quotes
fn quote(s: &str) -> String {
    let t = plain(s, true);
    let spaces = s.starts_with(' ') || s.ends_with(' ') || s.contains("  ");
    if spaces { format!("\"{t}\"") } else { t }
}

/// a text in a layout or the manifest
fn attribute(s: &str) -> String {
    let t = s.replace('\\', "\\\\").replace('\n', "\\n").replace('\t', "\\t");
    escape(&if s.starts_with(['@', '?']) { format!("\\{t}") } else { t }, true)
}

/// which phones a value is for: "de-rAT", "night-v29". b = the settings, their length first
fn qualifiers(b: &[u8]) -> String {
    let size = u32at(b, 0).unwrap_or(0) as usize;
    // older ones are shorter, what's missing is "doesn't matter"
    let b = &b[..size.min(b.len())];
    let (byte, two) = (|at| u8at(b, at).unwrap_or(0), |at| u16at(b, at).unwrap_or(0));
    let mut out: Vec<String> = vec![];
    let mut add = |s: String| out.push(s);
    let pick = |v: u8, names: &[&str]| names.get((v as usize).wrapping_sub(1)).map(|s| s.to_string());
    if two(4) != 0 {
        add(format!("mcc{:03}", two(4)));
    }
    match two(6) {
        0 => {}
        0xffff => add("mnc00".into()),
        n => add(format!("mnc{n:02}")),
    }
    // two letters, or three squeezed into two bytes
    let letters = |at: usize, base: u8| match (byte(at), byte(at + 1)) {
        (0, _) => String::new(),
        (a, b) if a & 0x80 != 0 => [b & 0x1f, (b >> 5) | (a & 3) << 3, a >> 2 & 0x1f].iter().map(|c| (c + base) as char).collect(),
        (a, b) => [a, b].iter().map(|c| *c as char).collect(),
    };
    let ascii = |from: usize, to: usize| b.get(from..to).unwrap_or(&[]).iter().take_while(|c| c.is_ascii_alphanumeric()).map(|c| *c as char).collect::<String>();
    let (lang, land, script, variant) = (letters(8, b'a'), letters(10, b'0'), ascii(36, 40), ascii(40, 48));
    if !lang.is_empty() && lang.chars().all(|c| c.is_ascii_alphanumeric()) && land.chars().all(|c| c.is_ascii_alphanumeric()) {
        // the phone works the script out itself most of the time, then it only got filled in by the tools
        let script = if byte(52) != 0 { String::new() } else { script };
        if script.is_empty() && variant.is_empty() && land.len() < 3 {
            add(lang + &if land.is_empty() { String::new() } else { format!("-r{land}") });
        } else {
            add(format!("b+{}", [lang, script, land, variant].iter().filter(|x| !x.is_empty()).cloned().collect::<Vec<_>>().join("+")));
        }
    }
    let (screen, ui, screen2, colors) = (byte(28), byte(29), byte(48), byte(49));
    let all = [
        pick(byte(19) & 3, &["neuter", "feminine", "masculine"]),
        pick(screen >> 6 & 3, &["ldltr", "ldrtl"]),
        Some(two(30)).filter(|x| *x != 0).map(|x| format!("sw{x}dp")),
        Some(two(32)).filter(|x| *x != 0).map(|x| format!("w{x}dp")),
        Some(two(34)).filter(|x| *x != 0).map(|x| format!("h{x}dp")),
        pick(screen & 15, &["small", "normal", "large", "xlarge"]),
        pick(screen >> 4 & 3, &["notlong", "long"]),
        pick(screen2 & 3, &["notround", "round"]),
        pick(colors & 3, &["nowidecg", "widecg"]),
        pick(colors >> 2 & 3, &["lowdr", "highdr"]),
        pick(byte(12), &["port", "land", "square"]),
        // 1 = a normal phone, nobody says that
        pick(ui & 15, &["", "desk", "car", "television", "appliance", "watch", "vrheadset"]).filter(|s| !s.is_empty()),
        pick(ui >> 4 & 3, &["notnight", "night"]),
        match two(14) {
            0 => None,
            120 => Some("ldpi".into()),
            160 => Some("mdpi".into()),
            213 => Some("tvdpi".into()),
            240 => Some("hdpi".into()),
            320 => Some("xhdpi".into()),
            480 => Some("xxhdpi".into()),
            640 => Some("xxxhdpi".into()),
            0xfffe => Some("anydpi".into()),
            0xffff => Some("nodpi".into()),
            n => Some(format!("{n}dpi")),
        },
        pick(byte(13), &["notouch", "stylus", "finger"]),
        pick(byte(18) & 3, &["keysexposed", "keyshidden", "keyssoft"]),
        pick(byte(16), &["nokeys", "qwerty", "12key"]),
        pick(byte(18) >> 2 & 3, &["navexposed", "navhidden"]),
        pick(byte(17), &["nonav", "dpad", "trackball", "wheel"]),
        Some((two(20), two(22))).filter(|x| *x != (0, 0)).map(|(w, h)| format!("{}x{}", w.max(h), w.min(h))),
        Some(two(24)).filter(|x| *x != 0).map(|v| if two(26) == 0 { format!("v{v}") } else { format!("v{v}.{}", two(26)) }),
    ];
    all.into_iter().flatten().for_each(add);
    out.join("-")
}

/// all of it: (where it goes, text), and what couldn't be done. files = every packed .xml, tables = every resources.arsc,
/// there = the names of all files in the app. also says what every file was called before.
/// out = (where it goes, text, what it came out of)
#[allow(clippy::type_complexity)]
pub fn unpack_all(files: &[(String, Vec<u8>)], tables: &[&[u8]], there: &HashSet<String>) -> (Vec<(String, String, String)>, Vec<String>, HashMap<String, String>) {
    let mut t = Table::read(tables);
    let names = t.files(there);
    let (mut out, mut bad) = (vec![], vec![]);
    let done = crate::threads::each(files, |(n, b)| {
        crate::also(format_args!("unpacking {n}"));
        t.xml(b).map_err(|e| format!("{n}: {e}"))
    });
    let mut had = BTreeSet::new();
    for ((n, _), x) in files.iter().zip(done) {
        match x {
            Ok(x) => {
                let mut to = names.get(n).unwrap_or(n).clone();
                // a file doesn't always say that it's xml
                if !to.ends_with(".xml") {
                    to += ".xml";
                }
                // every piece of a split app has a manifest. the real one doesn't say split="..."
                if n == "AndroidManifest.xml" {
                    if let Some(s) = x.lines().find_map(|l| l.trim().strip_prefix("split=\"")?.split('"').next().filter(|s| is_name(s)).map(|s| s.to_string())) {
                        to = format!("AndroidManifest.{s}.xml");
                    }
                }
                if !had.insert(to.clone()) {
                    to = n.clone();
                }
                out.push((to, x, n.clone()));
            }
            Err(e) => bad.push(e),
        }
    }
    out.extend(t.values(there).into_iter().map(|(to, x)| (to, x, TABLE.into())));
    if t.broken > 0 {
        bad.push(format!("{} values in resources.arsc", t.broken));
    }
    (out, bad, names)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_come_out_the_way_people_wrote_them() {
        for s in ["16", "0.5", "0.1", "13.37", "-4.5", "4000", "0.001", "0", "255.99", "-1", "8388607"] {
            assert_eq!(complex(pack(s.parse().unwrap())), s);
        }
    }

    #[test]
    fn phones() {
        let mut b = [0u8; 64];
        b[0] = 64;
        b[8..10].copy_from_slice(b"de");
        b[10..12].copy_from_slice(b"AT");
        assert_eq!(qualifiers(&b), "de-rAT");
        // fil, three letters in two bytes
        (b[8], b[9], b[10], b[11]) = (0xad, 0x05, 0, 0);
        assert_eq!(qualifiers(&b), "fil");
        b[8..10].copy_from_slice(b"sr");
        b[36..40].copy_from_slice(b"Latn");
        assert_eq!(qualifiers(&b), "b+sr+Latn");
        assert_eq!(qualifiers(&b[..10]), "sr");
        assert_eq!(qualifiers(&[]), "");
    }

    /// one byte wrong, cut short, or a number that's way too big: never a panic, a hang or a huge file
    #[test]
    fn broken_on_purpose() {
        let apk = include_bytes!("../tests/fake/res/short.apk");
        let (mut files, mut table) = (vec![], vec![]);
        crate::apk::each(&[&apk[..]], &mut |n, _, head| n == "resources.arsc" || is_xml(&head()), &mut |n, b| {
            if n == "resources.arsc" { table = b } else { files.push((n.to_string(), b)) }
            Ok(())
        }).unwrap();
        assert!(!table.is_empty() && files.len() > 3);
        let there: HashSet<String> = files.iter().map(|f| f.0.clone()).collect();
        let good = Table::read(&[&table]);
        let mut n = 7u32;
        let mut random = move || {
            n ^= n << 13;
            n ^= n >> 17;
            n ^= n << 5;
            n as usize
        };
        let mut hurt = |b: &[u8]| {
            let mut b = b.to_vec();
            let at = random() % (b.len() - 4);
            match random() % 4 {
                0 => b.truncate(at),
                1 => b[at] = random() as u8,
                2 => b[at..at + 4].fill(0xff),
                _ => b[at / 4 * 4..at / 4 * 4 + 4].copy_from_slice(&(random() as u32 % 70000).to_le_bytes()),
            }
            b
        };
        for _ in 0..3000 {
            let b = hurt(&table);
            let mut t = Table::read(&[&b]);
            let out: usize = t.values(&there).iter().map(|x| x.1.len()).sum();
            assert!(out < 3 * most(b.len()));
            for (_, b) in &files {
                let b = hurt(b);
                if let Ok(x) = good.xml(&b) {
                    assert!(x.len() < 2 * most(b.len()));
                }
            }
        }
    }

    /// makes assets/android.z again, for a newer sdk: ANDROID_JAR=.../android.jar cargo test --release android_names -- --ignored
    #[test]
    #[ignore]
    fn android_names() {
        let jar = std::fs::read(std::env::var("ANDROID_JAR").unwrap()).unwrap();
        crate::apk::each(&[&jar[..]], &mut |n, _, _| n == "resources.arsc", &mut |_, b| {
            let list = Table::read(&[&b]).list();
            println!("{} names", list.lines().count());
            std::fs::write("assets/android.z", miniz_oxide::deflate::compress_to_vec_zlib(list.as_bytes(), 10)).map_err(|e| e.to_string())
        }).unwrap();
    }
}
