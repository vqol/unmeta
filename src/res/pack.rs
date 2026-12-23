//! the way back: xml people changed into android's own formats. the table (resources.arsc) doesn't get written from nothing, only what
//! changed gets swapped in the old one. everything written here is read again and has to say what was asked for
use super::*;
use crate::{smali::Res, xml::{self, Node, Tag as XmlTag}};

/// where a lot is found by its name
pub struct Names<'a, 't> {
    t: &'t Table<'a>,
    own: HashMap<String, u32>,
}

fn theirs(name: &str) -> Option<u32> {
    static ALL: std::sync::OnceLock<HashMap<String, u32>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        let mut all: Vec<_> = android().names.iter().map(|(i, n)| (n.clone(), *i)).collect();
        // the lowest one wins, the others were only for trying it out
        all.sort_by_key(|x| std::cmp::Reverse(x.1));
        all.into_iter().collect()
    }).get(name).copied()
}

/// \n, \', \u0041 and so on. c = the letter behind the \
fn special(c: Option<char>, rest: &mut std::str::Chars) -> Res<u16> {
    Ok(match c {
        Some('n') => 10,
        Some('t') => 9,
        Some('u') => {
            let h: String = rest.by_ref().take(4).collect();
            u16::from_str_radix(&h, 16).ok().filter(|_| h.len() == 4).ok_or(format!("\\u{h} needs four digits, like \\u0041"))?
        }
        Some(c) if (c as u32) < 0x10000 => c as u16,
        Some(_) => return Err("there's a \\ in front of something that doesn't need one".into()),
        None => return Err("there's nothing behind the \\, one that's just a \\ has to be \\\\".into()),
    })
}

fn units(u: &[u16]) -> Res<String> {
    String::from_utf16(u).map_err(|_| "half of an emoji can't be saved".into())
}

/// a text in a layout or the manifest
fn attribute_text(s: &str) -> Res<String> {
    let (mut out, mut c) = (vec![], s.chars());
    while let Some(x) = c.next() {
        if x == '\\' { out.push(special(c.next(), &mut c)?) } else { out.extend_from_slice(x.encode_utf16(&mut [0; 2])) }
    }
    units(&out)
}

/// something in the table that isn't there yet, or not like that
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
enum New {
    /// kind, number
    Num(u8, u32),
    /// text, and what's bold and so on in it: (tag, first letter, last letter)
    Text(String, Vec<(String, u32, u32)>),
}

#[derive(Clone, PartialEq, Debug)]
enum Fact {
    One(New),
    Many(u32, Vec<(u32, New)>),
}

/// (its number, which phones it's for)
type Key = (u32, String);

/// everything between a tag and its end. the space between tags means nothing, except in texts
#[derive(Clone, PartialEq, Debug)]
struct Element {
    tag: String,
    attrs: BTreeMap<String, String>,
    /// for the ones with more in them
    items: Vec<Element>,
    /// for the ones with a text
    body: Vec<Node>,
    line: u32,
}

impl Element {
    /// at = the first one after the open tag. moves past the end
    fn read(t: &XmlTag, d: &xml::Doc, at: &mut usize, depth: usize) -> Res<Element> {
        let line = d.lines[*at - 1];
        let attrs = t.attrs.iter().filter(|a| a.0.is_empty()).map(|a| (a.1.clone(), a.2.clone())).collect();
        let mut e = Element { tag: t.name.clone(), attrs, items: vec![], body: vec![], line };
        let full = depth == 0 && matches!(&t.name[..], "style" | "array" | "string-array" | "integer-array" | "plurals" | "attr" | "declare-styleable");
        let mut open = 0;
        loop {
            let n = d.nodes.get(*at).ok_or("it's cut short")?;
            *at += 1;
            match n {
                Node::Close if open == 0 => return Ok(e),
                Node::Open(t) if full => e.items.push(Element::read(t, d, at, 1)?),
                Node::Text(t) if full => {
                    if !t.trim().is_empty() {
                        return Err(format!("line {line}: there's text between the tags in <{}>", e.tag));
                    }
                }
                n => {
                    open += matches!(n, Node::Open(_)) as usize;
                    open -= matches!(n, Node::Close) as usize;
                    e.body.push(n.clone());
                }
            }
        }
    }

    fn get(&self, k: &str) -> Res<&str> {
        self.attrs.get(k).map(|s| &s[..]).ok_or(format!("line {}: <{}> needs a {k}=\"..\"", self.line, self.tag))
    }

    /// only a text, no tags in it
    fn words(&self) -> &str {
        match &self.body[..] {
            [Node::Text(t)] => t.trim(),
            _ => "",
        }
    }

    /// what matters of it
    fn same(&self, o: &Element) -> bool {
        self.tag == o.tag && self.attrs == o.attrs && self.body == o.body && self.items.len() == o.items.len() && self.items.iter().zip(&o.items).all(|(a, b)| a.same(b))
    }
}

/// all the values in a folder: (type/name, which phones) -> what's there
type Values = BTreeMap<(String, String), Element>;

/// (the values, the ids in public.xml)
fn read_values(files: &[(String, String)]) -> Res<(Values, BTreeMap<String, u32>)> {
    let (mut all, mut public) = (Values::new(), BTreeMap::new());
    for (path, text) in files {
        let when = path.strip_prefix("res/values").and_then(|p| p.split('/').next()).unwrap_or("").trim_start_matches('-');
        let mut one = || -> Res<()> {
            let d = xml::read(text)?;
            if !matches!(d.nodes.first(), Some(Node::Open(t)) if t.name == "resources") {
                return Err("it has to start with <resources>".into());
            }
            let mut at = 1;
            while let Some(n) = d.nodes.get(at) {
                at += 1;
                let Node::Open(t) = n else {
                    if matches!(n, Node::Text(t) if !t.trim().is_empty()) {
                        return Err(format!("line {}: there's text between the tags", d.lines[at - 1]));
                    }
                    continue;
                };
                let e = Element::read(t, &d, &mut at, 0)?;
                let kind = match &e.tag[..] {
                    "item" | "public" => e.get("type")?,
                    "string-array" | "integer-array" => "array",
                    k @ ("string" | "bool" | "color" | "integer" | "dimen" | "fraction" | "attr" | "style" | "array" | "plurals" | "drawable") => k,
                    k => return Err(format!("line {}: unmeta can't pack <{k}>", e.line)),
                };
                let name = format!("{kind}/{}", e.get("name")?);
                if e.tag == "public" {
                    let id = e.get("id")?;
                    let id = id.strip_prefix("0x").and_then(|i| u32::from_str_radix(i, 16).ok()).ok_or(format!("line {}: {id} isn't a number like 0x7f010000", e.line))?;
                    public.insert(name, id);
                } else {
                    let line = e.line;
                    if all.insert((name.clone(), when.to_string()), e).is_some() {
                        return Err(format!("line {line}: {name} is in there twice"));
                    }
                }
            }
            Ok(())
        };
        one().map_err(|e| format!("{path}, {e}"))?;
    }
    Ok((all, public))
}

const FORMATS: [(&str, u32); 8] = [("reference", 1), ("string", 2), ("integer", 4), ("boolean", 8), ("color", 16), ("float", 32), ("dimension", 64), ("fraction", 128)];

impl<'a, 't> Names<'a, 't> {
    pub fn new(t: &'t Table<'a>) -> Self {
        let own = t.own.names.iter().filter(|n| !t.early.contains(n.0)).map(|(i, n)| (n.clone(), *i)).collect();
        Names { t, own }
    }

    /// @color/x, @android:color/x, @null, ?attr/x, ?0x7f010000. None = it isn't one of those
    fn reference(&self, s: &str) -> Res<Option<Val>> {
        let (kind, n) = match (s.strip_prefix('@'), s.strip_prefix('?')) {
            (Some(n), _) => (REF, n),
            (_, Some(n)) => (THEME, n),
            _ => return Ok(None),
        };
        let data = match n {
            "null" if kind == REF => return Ok(Some(Val { kind: REF, data: 0 })),
            "empty" if kind == REF => return Ok(Some(Val { kind: 0, data: 1 })),
            _ if n.starts_with("0x") => u32::from_str_radix(&n[2..], 16).map_err(|_| format!("{s} isn't a number"))?,
            _ => self.find(n.trim_start_matches(['+', '*']), if kind == THEME { "attr" } else { "" }).ok_or(format!("there's no {s}. a text that starts like that needs a \\ in front"))?,
        };
        Ok(Some(Val { kind, data }))
    }

    /// "android:attr/x" or "x" when it's clear what kind it is
    fn find(&self, n: &str, kind: &str) -> Option<u32> {
        let (android, n) = n.strip_prefix("android:").map_or((false, n), |n| (true, n));
        // style/android:x is fine too
        let (k, n) = n.split_once('/').unwrap_or((kind, n));
        let (android, n) = n.strip_prefix("android:").map_or((android, n), |n| (true, n));
        let full = format!("{k}/{n}");
        if android { theirs(&full) } else { self.own.get(&full).copied() }
    }

    /// what's in res/values between a tag and its end. can_be = what it's allowed to be, None = only a text
    fn body(&self, e: &Element, can_be: Option<&Attr>, or_text: bool) -> Res<New> {
        let odd = |m: String| format!("line {}: {m}", e.line);
        let raw = e.words();
        if let Some(v) = self.reference(raw).map_err(odd)?.or_else(|| can_be.and_then(|a| guess(raw, a))) {
            return Ok(New::Num(v.kind, v.data));
        }
        if !or_text {
            return Err(odd(format!("{raw:?} isn't something <{}> can be", e.tag)));
        }
        let (mut out, mut spans, mut open) = (Vec::<u16>::new(), Vec::<(String, u32, u32)>::new(), vec![]);
        // spaces next to each other are one, and none at the ends. unless it's in quotes
        let (mut quoted, mut gap) = (false, true);
        for n in &e.body {
            match n {
                Node::Open(t) if !t.uri.is_empty() => open.push(None),
                Node::Open(t) => {
                    let tag = t.attrs.iter().fold(t.name.clone(), |s, a| format!("{s};{}={}", a.1, a.2));
                    open.push(Some(spans.len()));
                    spans.push((tag, out.len() as u32, 0));
                }
                Node::Close => if let Some(i) = open.pop().flatten() {
                    spans[i].2 = (out.len() as u32).wrapping_sub(1);
                },
                Node::Text(t) => {
                    let mut c = t.chars();
                    while let Some(x) = c.next() {
                        if x == '"' {
                            quoted = !quoted;
                        }
                        if !quoted && matches!(x, ' ' | '\n' | '\t' | '\r') {
                            if !std::mem::replace(&mut gap, true) {
                                out.push(32);
                            }
                            continue;
                        }
                        gap &= x == '"';
                        match x {
                            '"' => {}
                            '\\' => out.push(special(c.next(), &mut c).map_err(odd)?),
                            x => out.extend_from_slice(x.encode_utf16(&mut [0; 2])),
                        }
                    }
                }
            }
        }
        if gap && !out.is_empty() {
            out.pop();
            let end = out.len() as u32;
            spans.iter_mut().filter(|s| s.2 != NONE && s.2 >= end && s.1 <= s.2).for_each(|s| s.2 = end.wrapping_sub(1));
        }
        if quoted {
            return Err(odd("a \" is missing. one that's just a \" has to be \\\"".into()));
        }
        Ok(New::Text(units(&out).map_err(odd)?, spans))
    }

    /// old = the same one before somebody changed it, and what that was packed. what's still the same in there stays the same
    fn fact(&self, name: &str, e: &Element, old: Option<(&Element, &Fact)>) -> Res<Fact> {
        let odd = |m: String| format!("line {}: {m}", e.line);
        let (kind, short) = name.split_once('/').unwrap_or((name, ""));
        let only = |f: u32| Attr { formats: f, names: vec![] };
        let before = |i: &Element, id: Option<u32>| -> Option<New> {
            let (Element { items, .. }, Fact::Many(_, facts)) = old? else { return None };
            let at = items.iter().position(|o| o.same(i))?;
            match id {
                Some(id) => facts.iter().find(|f| f.0 == id).map(|f| f.1.clone()),
                // only when every row has its line
                None => facts.get(at).filter(|_| facts.len() == items.len()).map(|f| f.1.clone()),
            }
        };
        let one = match kind {
            "id" => New::Num(0x12, 0),
            "string" => self.body(e, None, true)?,
            _ if e.tag == "item" => self.body(e, Some(&ANY), true)?,
            "bool" => self.body(e, Some(&only(8)), false)?,
            "color" | "drawable" => self.body(e, Some(&only(16)), false)?,
            "integer" => self.body(e, Some(&only(4)), false)?,
            "dimen" => self.body(e, Some(&only(64 | 32 | 128)), false)?,
            "fraction" => self.body(e, Some(&only(128 | 32)), false)?,
            "array" => {
                let can_be = match &e.tag[..] { "string-array" => None, "integer-array" => Some(only(4)), _ => Some(only(0xffff)) };
                let rows = e.items.iter().enumerate().map(|(i, x)| {
                    let v = before(x, None).map_or_else(|| self.body(x, can_be.as_ref(), e.tag != "integer-array"), Ok)?;
                    Ok((0x0100_0001 + i as u32, v))
                }).collect::<Res<_>>()?;
                return Ok(Fact::Many(0, rows));
            }
            "plurals" => {
                let rows = e.items.iter().map(|x| {
                    let q = x.get("quantity")?;
                    let nth = ["other", "zero", "one", "two", "few", "many"].iter().position(|n| *n == q).ok_or(format!("line {}: quantity can't be {q}", x.line))?;
                    let id = 0x0100_0004 + nth as u32;
                    Ok((id, before(x, Some(id)).map_or_else(|| self.body(x, None, true), Ok)?))
                }).collect::<Res<Vec<_>>>()?;
                return Ok(Fact::Many(0, rows));
            }
            "style" => {
                let parent = match (e.attrs.get("parent").map(|p| &p[..]), short.rsplit_once('.')) {
                    (Some("" | "@null"), _) | (None, None) => 0,
                    (Some(p), _) if p.trim_start_matches(['@', '?']).starts_with("0x") => u32::from_str_radix(&p.trim_start_matches(['@', '?'])[2..], 16).map_err(|_| odd(format!("there's no {p}")))?,
                    (Some(p), _) => self.find(p.trim_start_matches(['@', '?']), "style").ok_or(odd(format!("there's no style {p}")))?,
                    (None, Some((p, _))) => self.find(p, "style").ok_or(odd(format!("there's no style {p}, and that's what comes in front of the dot. parent=\"\" says it has none")))?,
                };
                let mut rows = vec![];
                for x in &e.items {
                    let n = x.get("name")?;
                    let id = match n.strip_prefix("0x") {
                        Some(h) => u32::from_str_radix(h, 16).ok(),
                        None => self.find(n, "attr"),
                    }.ok_or(format!("line {}: there's no attribute {n}", x.line))?;
                    if rows.iter().any(|r: &(u32, New)| r.0 == id) {
                        return Err(format!("line {}: {n} is in there twice", x.line));
                    }
                    let a = self.t.attr(id).unwrap_or(&ANY);
                    let v = before(x, Some(id)).map_or_else(|| self.body(x, Some(a), a.formats & 2 != 0), Ok)?;
                    rows.push((id, v));
                }
                // phones look for them in that order
                rows.sort_by_key(|r| r.0);
                return Ok(Fact::Many(parent, rows));
            }
            "attr" => {
                let was: &[(u32, New)] = match old { Some((_, Fact::Many(_, f))) => f, _ => &[] };
                let mut formats = match (e.attrs.get("format"), was.iter().find(|r| r.0 == 0x0100_0000)) {
                    (Some(f), _) => f.split('|').map(|f| FORMATS.iter().find(|x| x.0 == f).map(|x| x.1).ok_or(odd(format!("format can't be {f}")))).sum::<Res<u32>>()?,
                    (None, Some((_, New::Num(_, d)))) if d & 0xffff == 0xffff || d & 0xffff == 0 => d & 0xffff,
                    _ if e.items.is_empty() => 0xffff,
                    _ => 0,
                };
                let mut rows = vec![];
                for x in &e.items {
                    let (n, v) = (x.get("name")?, x.get("value")?);
                    let (bit, kind) = match &x.tag[..] { "enum" => (ENUM, 0x10), "flag" => (FLAGS, 0x11), t => return Err(format!("line {}: <{t}> can't be in there", x.line)) };
                    formats |= bit;
                    let id = n.strip_prefix("0x").and_then(|h| u32::from_str_radix(h, 16).ok()).or_else(|| self.find(n, "id")).ok_or(format!("line {}: there's no id {n}", x.line))?;
                    let v = guess(v, &only(4)).ok_or(format!("line {}: {v} isn't a number", x.line))?.data;
                    rows.push((id, New::Num(kind, v)));
                }
                if formats & ENUM != 0 && formats & FLAGS != 0 {
                    return Err(odd("it can have enums or flags, not both".into()));
                }
                let mut all = vec![(0x0100_0000, New::Num(0x10, formats))];
                for (k, n) in [(0x0100_0001, "min"), (0x0100_0002, "max")] {
                    if let Some(v) = e.attrs.get(n) {
                        all.push((k, New::Num(0x10, guess(v, &only(4)).ok_or(odd(format!("{n} isn't a number")))?.data)));
                    }
                }
                // the rest of what tools say about it isn't in the xml
                all.extend(was.iter().filter(|r| r.0 >> 16 == 0x0100 && r.0 > 0x0100_0002).cloned());
                all.extend(rows);
                return Ok(Fact::Many(0, all));
            }
            k => return Err(odd(format!("unmeta can't pack a new {k} like this"))),
        };
        Ok(Fact::One(one))
    }
}

impl Table<'_> {
    fn plain(&self, v: Val, pool: usize) -> New {
        match v.kind {
            TEXT => {
                let p = &self.pools[pool];
                New::Text(p.get(v.data).unwrap_or_default().into(), p.spans(v.data).into_iter().map(|(t, a, b)| (p.get(t).unwrap_or_default().into(), a, b)).collect())
            }
            _ => New::Num(v.kind, v.data),
        }
    }

    /// all of it, with nothing in it that depends on where it is in the file
    fn facts(&self) -> HashMap<Key, Vec<Fact>> {
        let mut out = HashMap::<Key, Vec<Fact>>::new();
        for e in &self.entries {
            let f = match &e.value {
                Value::One(v) => Fact::One(self.plain(*v, e.pool)),
                Value::Many(p, i) => Fact::Many(*p, i.iter().map(|(k, v)| (*k, self.plain(*v, e.pool))).collect()),
            };
            out.entry((e.id, e.when.clone())).or_default().push(f);
        }
        out
    }
}

/// res/drawable-xhdpi/icon.png -> drawable/icon, xhdpi
pub fn place(path: &str) -> Option<(String, String)> {
    let (dir, file) = path.strip_prefix("res/")?.split_once('/')?;
    let (kind, when) = dir.split_once('-').unwrap_or((dir, ""));
    let name = file.strip_suffix(".9.png").or(file.rsplit_once('.').map(|x| x.0)).unwrap_or(file);
    (is_name(kind) && is_name(name)).then(|| (format!("{kind}/{name}"), when.into()))
}

/// what's different about the files next to the table: (type/name, which phones, where it is in the apk)
#[derive(Default)]
pub struct Files {
    pub new: Vec<(String, String, String)>,
    /// where it was in the apk
    pub gone: HashSet<String>,
    /// @+id/x in layouts
    pub ids: BTreeSet<String>,
}

/// every id somebody wants to have in there
pub fn new_ids(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split("\"@+id/").skip(1).filter_map(|s| s.split('"').next()).filter(|n| is_name(n)).map(|n| format!("id/{n}"))
}

/// there = the names of all files that were in the app. was, now = everything in res/values, before and after
pub fn table(b: &[u8], there: &HashSet<String>, was: &[(String, String)], now: &[(String, String)], files: &Files) -> Res<Vec<u8>> {
    let mut t = Table::read(&[b]);
    if t.pools.len() != 1 {
        return Err("the app's list of texts and values (resources.arsc) is odd, so unmeta won't change it".into());
    }
    let ((old, old_ids), (new, ids)) = (read_values(was)?, read_values(now)?);
    let known: HashMap<String, u32> = Names::new(&t).own;

    // everything that's there now and wasn't gets a number
    let mut fresh = BTreeSet::new();
    fresh.extend(new.keys().map(|k| &k.0).chain(files.new.iter().map(|f| &f.0)).chain(&files.ids).filter(|n| !known.contains_key(*n)).cloned());
    for e in new.iter().filter(|(k, e)| k.0.starts_with("attr/") && !old.get(k).is_some_and(|o| o.same(e))).flat_map(|x| &x.1.items) {
        fresh.extend(e.attrs.get("name").filter(|n| is_name(n) && !n.starts_with("0x")).map(|n| format!("id/{n}")).filter(|n| !known.contains_key(n)));
    }
    let mut taken: HashSet<u32> = t.own.names.keys().copied().collect();
    let types: HashMap<&str, u32> = { let mut v: Vec<_> = known.iter().map(|(n, i)| (type_of(n), i >> 16)).collect(); v.sort_by_key(|x| std::cmp::Reverse(x.1)); v.into_iter().collect() };
    let mut added = BTreeMap::<u32, String>::new();
    for (n, id) in &ids {
        match old_ids.get(n) {
            Some(was) if was == id => {}
            Some(was) => return Err(format!("public.xml: {n} has to stay 0x{was:08x}, the code finds it by that")),
            None if types.get(type_of(n)) != Some(&(id >> 16)) || !taken.insert(*id) => return Err(format!("public.xml: {n} can't be 0x{id:08x}, that's taken or not where a {} goes", type_of(n))),
            None => { added.insert(*id, n.clone()); }
        }
    }
    let given: HashSet<String> = added.values().cloned().collect();
    for n in fresh.iter().filter(|n| !given.contains(*n)) {
        if !is_name(short(n)) {
            return Err(format!("{n:?} isn't a name that works"));
        }
        let kind = *types.get(type_of(n)).ok_or(format!("{n} can't go in, this app has no {} at all", type_of(n)))?;
        let id = (0..0x1_0000).map(|i| kind << 16 | i).rfind(|i| taken.contains(i)).map_or(kind << 16, |i| i + 1);
        if id >> 16 != kind {
            return Err(format!("there's no space for another {}", type_of(n)));
        }
        taken.insert(id);
        added.insert(id, n.clone());
    }
    for (id, n) in &added {
        t.own.names.insert(*id, n.clone());
    }

    let mut facts = t.facts();
    let mut ops = BTreeMap::<Key, Option<Fact>>::new();
    let changes = |t: &Table, facts: &HashMap<Key, Vec<Fact>>| -> Res<Vec<(Key, Fact)>> {
        let names = Names::new(t);
        let changed = new.iter().filter(|(k, e)| !old.get(k).is_some_and(|o| o.same(e)));
        changed.map(|((n, when), e)| {
            let key = (*names.own.get(n).ok_or(format!("{n} has no number"))?, when.clone());
            let was = old.get(&(n.clone(), when.clone())).zip(facts.get(&key).and_then(|f| f.first()));
            let f = names.fact(n, e, was).map_err(|m| format!("res/values{}{when}, {n}, {m}", if when.is_empty() { "" } else { "-" }))?;
            Ok((key, f))
        }).collect()
    };
    let id_of = |n: &String| known.get(n).copied().ok_or(format!("{n} has no number"));
    for k in old.keys().filter(|k| !new.contains_key(k)) {
        ops.insert((id_of(&k.0)?, k.1.clone()), None);
    }
    for e in &t.entries {
        if t.file(e).is_some_and(|f| files.gone.contains(&f[..])) {
            ops.insert((e.id, e.when.clone()), None);
        }
    }
    // the attributes first, what a style can have in it depends on them
    let own: HashMap<&String, u32> = t.own.names.iter().map(|(i, n)| (n, *i)).collect();
    for (n, when, path) in &files.new {
        let key = (own[n], when.clone());
        if facts.contains_key(&key) && ops.get(&key) != Some(&None) || matches!(ops.get(&key), Some(Some(_))) {
            return Err(format!("{path}: there's already a {n} for the same phones"));
        }
        ops.insert(key, Some(Fact::One(New::Text(path.clone(), vec![]))));
    }
    let attrs: Vec<(Key, Fact)> = {
        let names = Names::new(&t);
        let list = new.iter().filter(|(k, e)| k.0.starts_with("attr/") && !old.get(k).is_some_and(|o| o.same(e)));
        list.map(|((n, when), e)| {
            let key = (names.own[n], when.clone());
            let was = old.get(&(n.clone(), when.clone())).zip(facts.get(&key).and_then(|f| f.first()));
            Ok((key, names.fact(n, e, was).map_err(|m| format!("res/values, {n}, {m}"))?))
        }).collect::<Res<_>>()?
    };
    for ((id, _), f) in &attrs {
        let Fact::Many(_, rows) = f else { continue };
        let number = |n: &New| if let New::Num(_, d) = n { *d } else { 0 };
        let a = Attr {
            formats: rows.iter().find(|r| r.0 == 0x0100_0000).map_or(0, |r| number(&r.1)),
            names: rows.iter().filter(|r| r.0 >> 16 != 0x0100).filter_map(|r| Some((short(&t.name(r.0)?.1).to_string(), number(&r.1)))).collect(),
        };
        t.own.attrs.insert(*id, a);
    }
    ops.extend(changes(&t, &facts)?.into_iter().map(|(k, f)| (k, Some(f))));
    // an id is only a name, but it has to be somewhere
    for (id, n) in &added {
        if !ops.keys().any(|k| k.0 == *id) {
            if type_of(n) != "id" {
                return Err(format!("public.xml: there's a number for {n}, but nothing that's called that"));
            }
            ops.insert((*id, String::new()), Some(Fact::One(New::Num(0x12, 0))));
        }
    }
    if ops.is_empty() {
        return Ok(b.to_vec());
    }
    let out = patch(b, &ops, &added).ok_or("the app's list of texts and values (resources.arsc) is odd, so unmeta won't change it")??;

    // and now read it like nothing happened
    let odd = |n: &str| format!("the new resources.arsc doesn't say what it should about {n}, so nothing got saved");
    for (k, op) in &ops {
        let l = facts.entry(k.clone()).or_default();
        match op {
            Some(f) if l.is_empty() => l.push(f.clone()),
            Some(f) => l[0] = f.clone(),
            None => drop(l.drain(..l.len().min(1))),
        }
    }
    facts.retain(|_, l| !l.is_empty());
    let mut n = Table::read(&[&out]);
    let got = n.facts();
    if let Some((k, _)) = facts.iter().find(|(k, f)| got.get(k) != Some(f)).or_else(|| got.iter().find(|(k, _)| !facts.contains_key(k))) {
        return Err(odd(&format!("0x{:08x}", k.0)));
    }
    if let Some((_, name)) = n.own.names.iter().find(|(i, name)| t.own.names.get(i) != Some(name)) {
        return Err(odd(name));
    }
    if n.broken != Table::read(&[b]).broken {
        return Err(odd("everything"));
    }
    // it has to look right as text too: read that again and it's the same
    let mut there = there.clone();
    there.extend(files.new.iter().map(|f| f.2.clone()));
    let (text, _) = read_values(&n.values(&there))?;
    let again = Names::new(&n);
    for ((id, when), f) in ops.iter().filter_map(|(k, f)| Some((k, f.as_ref()?))) {
        let name = &t.own.names[id];
        if files.new.iter().any(|x| x.0 == *name && x.1 == *when) {
            continue;
        }
        let key = (name.clone(), when.clone());
        let e = text.get(&key).ok_or(odd(name))?;
        let was = new.get(&key).filter(|w| w.same(e)).map(|w| (w, f)).or(Some((e, f)));
        if again.fact(name, e, was)? != *f {
            return Err(odd(name));
        }
    }
    Ok(out)
}

fn put(b: &mut [u8], at: usize, v: usize) -> Res<()> {
    b[at..at + 4].copy_from_slice(&u32::try_from(v).map_err(|_| "resources.arsc gets too big")?.to_le_bytes());
    Ok(())
}

fn words(all: impl IntoIterator<Item = u32>) -> Vec<u8> {
    all.into_iter().flat_map(u32::to_le_bytes).collect()
}

/// the length in front, a zero behind
fn packed(s: &str, utf8: bool) -> Res<Vec<u8>> {
    let u: Vec<u16> = s.encode_utf16().collect();
    let mut out = vec![];
    if utf8 {
        for n in [u.len(), s.len()] {
            match n {
                0..=0x7f => out.push(n as u8),
                0x80..=0x7fff => out.extend([(n >> 8) as u8 | 0x80, n as u8]),
                _ => return Err(format!("the text that starts with {:?} is too long for this app", s.chars().take(30).collect::<String>())),
            }
        }
        out.extend(s.as_bytes());
        out.push(0);
    } else {
        if u.len() > 0x7fff {
            out.extend(((u.len() >> 16) as u16 | 0x8000).to_le_bytes());
        }
        out.extend((u.len() as u16).to_le_bytes());
        out.extend(u.iter().flat_map(|x| x.to_le_bytes()));
        out.extend([0, 0]);
    }
    Ok(out)
}

/// more strings at the end of a list, the ones that are there keep their numbers
fn longer(c: Chunk, add: &[(String, Vec<(u32, u32, u32)>)]) -> Option<Res<Vec<u8>>> {
    let p = Pool::read(c)?;
    let n = |at| u32at(c.b, at).map(|x| x as usize);
    let size = c.b.len();
    let styled = p.styles > 0;
    let text = if p.count > 0 { c.b.get(p.text..if styled { p.style } else { size })? } else { &[] };
    let style = if styled { c.b.get(p.style..)? } else { &[] };
    let offsets = |from: usize, count: usize| (0..count).map(|i| u32at(c.b, c.head + (from + i) * 4)).collect::<Option<Vec<u32>>>();
    let (mut at, mut spans) = (offsets(0, p.count)?, offsets(p.count, p.styles)?);
    let (mut text, mut style) = (text.to_vec(), style.to_vec());
    let last = add.iter().rposition(|a| !a.1.is_empty()).map_or(0, |i| p.count + i + 1);
    // the first ones are the ones with bold and so on in them, so everything in front gets an empty list
    let none = style.len() as u32;
    if last > 0 {
        style.extend(words([NONE; 3]));
        spans.resize(last.max(spans.len()), none);
    }
    for (i, (s, tags)) in add.iter().enumerate() {
        at.push(u32::try_from(text.len()).ok()?);
        match packed(s, p.utf8) {
            Ok(b) => text.extend(b),
            Err(e) => return Some(Err(e)),
        }
        if !tags.is_empty() {
            spans[p.count + i] = style.len() as u32;
            style.extend(words(tags.iter().flat_map(|t| [t.0, t.1, t.2]).chain([NONE; 3])));
        }
    }
    text.resize(text.len().next_multiple_of(4), 0);
    let start = c.head + (at.len() + spans.len()) * 4;
    let mut out = c.b.get(..c.head)?.to_vec();
    let flags = n(16)? & !1;
    for (o, v) in [(4, start + text.len() + style.len()), (8, at.len()), (12, spans.len()), (16, flags), (20, start), (24, if spans.is_empty() { 0 } else { start + text.len() })] {
        if let Err(e) = put(&mut out, o, v) {
            return Some(Err(e));
        }
    }
    out.extend(words(at.into_iter().chain(spans)));
    out.extend(text);
    out.extend(style);
    Some(Ok(out))
}

/// (which one, where its value is) of everything in a list of values
fn slots(c: Chunk) -> Option<Vec<(usize, usize)>> {
    let (flags, count, list) = (u8at(c.b, 9)?, u32at(c.b, 12)? as usize, &c.b[c.head..]);
    let mut out = vec![];
    for i in 0..count {
        match flags {
            f if f & 1 != 0 => out.push((u16at(list, i * 4)?, u16at(list, i * 4 + 2)? * 4)),
            f if f & 2 != 0 => out.extend(Some(u16at(list, i * 2)?).filter(|o| *o != 0xffff).map(|o| (i, o * 4))),
            _ => out.extend(Some(u32at(list, i * 4)?).filter(|o| *o != NONE).map(|o| (i, o as usize))),
        }
    }
    Some(out)
}

/// what's different between two kinds of phones, as android wants to know it
fn differs(a: &[u8], b: &[u8]) -> u32 {
    let not = |from: usize, to: usize, mask: u8| (from..to).any(|i| (a.get(i).unwrap_or(&0) ^ b.get(i).unwrap_or(&0)) & mask != 0);
    [(4, 6, 255, 1), (6, 8, 255, 2), (8, 12, 255, 4), (36, 48, 255, 4), (13, 14, 255, 8), (16, 17, 255, 0x10), (18, 19, 255, 0x20), (17, 18, 255, 0x40), (12, 13, 255, 0x80), (14, 16, 255, 0x100), (20, 24, 255, 0x200),
        (32, 36, 255, 0x200), (24, 28, 255, 0x400), (28, 29, 0x3f, 0x800), (29, 30, 255, 0x1000), (30, 32, 255, 0x2000), (28, 29, 0xc0, 0x4000), (48, 49, 255, 0x8000), (49, 50, 255, 0x1_0000)]
        .iter().filter(|(f, t, m, _)| not(*f, *t, *m)).fold(0, |x, r| x | r.3)
}

/// None = something's odd about the old one
fn patch(b: &[u8], ops: &BTreeMap<Key, Option<Fact>>, added: &BTreeMap<u32, String>) -> Option<Res<Vec<u8>>> {
    let all = chunks(b).next().filter(|c| c.kind == 2 && c.b.len() == b.len())?;
    let strings = chunks(&all.b[all.head..]).find(|c| c.kind == 1)?;
    let count = Pool::read(strings)?.count as u32;
    // the texts first, then the tags in them
    let (mut add, mut ids) = (Vec::<(String, Vec<(u32, u32, u32)>)>::new(), HashMap::<New, u32>::new());
    let texts = ops.values().flatten().flat_map(|f| match f { Fact::One(n) => vec![n], Fact::Many(_, r) => r.iter().map(|r| &r.1).collect() }).filter(|n| matches!(n, New::Text(..)));
    let mut texts: Vec<&New> = texts.collect();
    texts.sort_by_key(|n| !matches!(n, New::Text(_, s) if !s.is_empty()));
    for n in &texts {
        let New::Text(s, _) = n else { continue };
        ids.entry((*n).clone()).or_insert_with(|| { add.push((s.clone(), vec![])); count + add.len() as u32 - 1 });
    }
    let mut tags = HashMap::<&str, u32>::new();
    for n in &texts {
        let New::Text(_, spans) = n else { continue };
        let i = (ids[*n] - count) as usize;
        if !add[i].1.is_empty() {
            continue;
        }
        for (t, a, z) in spans {
            let t = *tags.entry(t).or_insert_with(|| { add.push((t.clone(), vec![])); count + add.len() as u32 - 1 });
            add[i].1.push((t, *a, *z));
        }
    }
    let val = |n: &New| match n {
        New::Num(k, d) => words([(*k as u32) << 24 | 8, *d]),
        n => words([(TEXT as u32) << 24 | 8, ids[n]]),
    };
    let mut out = all.b[..all.head].to_vec();
    for c in chunks(&all.b[all.head..]) {
        if c.b.as_ptr() == strings.b.as_ptr() {
            match longer(c, &add)? {
                Ok(b) => out.extend(b),
                Err(e) => return Some(Err(e)),
            }
        } else if c.kind == 0x200 {
            match package(c, ops, added, &val)? {
                Ok(b) => out.extend(b),
                Err(e) => return Some(Err(e)),
            }
        } else {
            out.extend(c.b);
        }
    }
    let size = out.len();
    Some(put(&mut out, 4, size).map(|_| out))
}

fn package(p: Chunk, ops: &BTreeMap<Key, Option<Fact>>, added: &BTreeMap<u32, String>, val: &dyn Fn(&New) -> Vec<u8>) -> Option<Res<Vec<u8>>> {
    let id = u32at(p.b, 8)? << 24;
    let mine = |i: u32| i & 0xff00_0000 == id;
    if !ops.keys().any(|k| mine(k.0)) {
        return Some(Ok(p.b.to_vec()));
    }
    let (types_at, keys_at) = (u32at(p.b, 268)? as usize, u32at(p.b, 276)? as usize);
    let keys = chunks(p.b.get(keys_at..)?).next()?;
    let had = Pool::read(keys)?.count as u32;
    let mut out = p.b[..p.head].to_vec();
    let mut at = p.head;
    // who's new gets a number for its name
    let names: Vec<(&u32, &String)> = added.iter().filter(|a| mine(*a.0)).collect();
    let name = |i: u32| names.iter().position(|n| *n.0 == i).map(|n| had + n as u32);
    let mut ready = HashSet::new();
    let list = || chunks(&p.b[p.head..]).filter(|c| c.kind == 0x201);
    let mut done = HashSet::<Key>::new();
    for c in chunks(&p.b[p.head..]) {
        let here = out.len();
        if at == keys_at {
            put(&mut out, 276, here).ok()?;
            match longer(c, &names.iter().map(|n| (short(n.1).to_string(), vec![])).collect::<Vec<_>>())? {
                Ok(b) => out.extend(b),
                Err(e) => return Some(Err(e)),
            }
        } else if at == types_at {
            put(&mut out, 268, here).ok()?;
            out.extend(c.b);
        } else if matches!(c.kind, 0x201 | 0x202) {
            let kind = id | (u8at(c.b, 8)? as u32) << 16;
            let here: Vec<(&Key, &Option<Fact>)> = ops.iter().filter(|o| o.0.0 >> 16 == kind >> 16).collect();
            if here.is_empty() {
                out.extend(c.b);
                at += c.b.len();
                continue;
            }
            let all: Vec<Chunk> = list().filter(|t| u8at(t.b, 8) == u8at(c.b, 8)).collect();
            let spec = chunks(&p.b[p.head..]).find(|s| s.kind == 0x202 && u8at(s.b, 8) == u8at(c.b, 8))?;
            let old = u32at(spec.b, 12)? as usize;
            let count = here.iter().map(|o| (o.0.0 & 0xffff) as usize + 1).max()?.max(old);
            // the name and flags of the one that was there, for any phone
            let before = |i: u32| all.iter().find_map(|t| {
                let s = slots(*t)?.into_iter().find(|s| s.0 == (i & 0xffff) as usize)?;
                let e = u32at(t.b, 16)? as usize + s.1;
                let flags = u16at(t.b, e + 2)? as u32;
                Some((if flags & 8 != 0 { u16at(t.b, e)? as u32 } else { u32at(t.b, e + 4)? }, flags & 6))
            });
            let entry = |i: u32, f: &Fact| -> Option<Vec<u8>> {
                let (key, flags) = before(i).or_else(|| Some((name(i)?, 0)))?;
                Some(match f {
                    Fact::One(n) => [words([8 | flags << 16, key]), val(n)].concat(),
                    Fact::Many(parent, rows) => {
                        let mut b = words([16 | (flags | 1) << 16, key, *parent, rows.len() as u32]);
                        rows.iter().for_each(|(k, n)| { b.extend(k.to_le_bytes()); b.extend(val(n)) });
                        b
                    }
                })
            };
            // the list of one kind of phone, with what's new at the end
            let write = |config: &[u8], reserved: &[u8], slots: Vec<(usize, usize)>, values: &[u8], mine: &[(u32, &Option<Fact>)]| -> Option<Vec<u8>> {
                let mut to = vec![NONE; count];
                for (i, o) in slots {
                    *to.get_mut(i)? = o as u32;
                }
                let mut values = values.to_vec();
                values.resize(values.len().next_multiple_of(4), 0);
                for (i, op) in mine {
                    to[(i & 0xffff) as usize] = match op {
                        Some(f) => { let at = values.len() as u32; values.extend(entry(*i, f)?); at }
                        None => NONE,
                    };
                }
                let head = 20 + config.len();
                let start = head + count * 4;
                let mut b = words([0x201 | (head as u32) << 16, u32::try_from(start + values.len()).ok()?]);
                b.extend([u8at(c.b, 8)?, 0]);
                b.extend(reserved);
                b.extend(words([count as u32, start as u32]));
                b.extend(config);
                b.extend(words(to));
                b.extend(values);
                Some(b)
            };
            let config = |t: &Chunk| t.b.get(20..t.head).map(|c| c.to_vec());
            if c.kind == 0x202 {
                if !ready.insert(kind) {
                    return None;
                }
                let mut flags: Vec<u32> = (0..old).map(|i| u32at(c.b, c.head + i * 4)).collect::<Option<_>>()?;
                flags.resize(count, 0);
                // phones this type had nothing for until now
                let mut fresh = BTreeMap::<&str, Vec<(u32, &Option<Fact>)>>::new();
                let there: Vec<String> = all.iter().map(|t| config(t).map(|c| qualifiers(&c))).collect::<Option<_>>()?;
                here.iter().filter(|(k, _)| !there.contains(&k.1)).for_each(|(k, f)| fresh.entry(&k.1).or_default().push((k.0, f)));
                let mut more = vec![];
                for (when, ops) in &fresh {
                    // somebody else in the app may have the same, then it's exactly that
                    let config = match list().filter_map(|t| config(&t)).find(|c| qualifiers(c) == *when).or_else(|| phones(when)) {
                        Some(c) => c,
                        None => return Some(Err(format!("\"{when}\" isn't a kind of phone unmeta knows"))),
                    };
                    more.push((write(&config, &[0, 0], vec![], &[], ops)?, config));
                    done.extend(ops.iter().map(|o| (o.0, when.to_string())));
                }
                for (k, _) in &here {
                    let has = |t: &&Chunk| slots(**t).is_some_and(|s| s.iter().any(|s| s.0 == (k.0 & 0xffff) as usize)) || config(t).is_some_and(|c| ops.get(&(k.0, qualifiers(&c))).is_some_and(|o| o.is_some()));
                    let mut all: Vec<Vec<u8>> = all.iter().filter(has).filter_map(config).collect();
                    all.extend(more.iter().filter(|m| ops.get(&(k.0, qualifiers(&m.1))).is_some_and(|o| o.is_some())).map(|m| m.1.clone()));
                    if let Some(first) = all.first() {
                        flags[(k.0 & 0xffff) as usize] |= all.iter().fold(0, |x, c| x | differs(first, c));
                    }
                }
                let start = out.len();
                out.extend(c.b.get(..c.head)?);
                put(&mut out, start + 4, c.head + count * 4).ok()?;
                put(&mut out, start + 12, count).ok()?;
                let types = u16at(c.b, 10)?;
                if types > 0 {
                    out[start + 10..start + 12].copy_from_slice(&u16::try_from(types + more.len()).ok()?.to_le_bytes());
                }
                out.extend(words(flags));
                more.into_iter().for_each(|m| out.extend(m.0));
            } else {
                if !ready.contains(&kind) {
                    return None;
                }
                let (when, slots) = (qualifiers(&config(&c)?), slots(c)?);
                // the first list that has it is the one that counts. new ones go in the first that fits
                let holds = |t: &Chunk, i: u32| self::slots(*t).is_some_and(|s| s.iter().any(|s| s.0 == (i & 0xffff) as usize));
                let same: Vec<&Chunk> = all.iter().filter(|t| config(t).is_some_and(|c| qualifiers(&c) == when)).collect();
                let mine: Vec<(u32, &Option<Fact>)> = here.iter().filter(|(k, _)| k.1 == when).filter(|(k, _)| {
                    let to = same.iter().find(|t| holds(t, k.0)).or(same.first());
                    to.is_some_and(|t| t.b.as_ptr() == c.b.as_ptr())
                }).map(|(k, f)| (k.0, *f)).collect();
                done.extend(mine.iter().map(|m| (m.0, when.clone())));
                let values = c.b.get(u32at(c.b, 16)? as usize..)?;
                out.extend(write(&config(&c)?, c.b.get(10..12)?, slots, values, &mine)?);
            }
        } else {
            out.extend(c.b);
        }
        at += c.b.len();
    }
    if ops.keys().any(|k| mine(k.0) && !done.contains(k)) {
        return None;
    }
    let size = out.len();
    Some(put(&mut out, 4, size).map(|_| out))
}

/// "de-rAT" to what a phone compares itself with. the other way around has to say the same, so it can't be wrong
fn phones(when: &str) -> Option<Vec<u8>> {
    let mut c = vec![0u8; 64];
    c[0] = 64;
    let two = |c: &mut Vec<u8>, at: usize, v: u16| c[at..at + 2].copy_from_slice(&v.to_le_bytes());
    let letters = |s: &str, base: u8| -> [u8; 2] {
        match s.as_bytes() {
            [a, b] => [*a, *b],
            [a, b, d] => { let (a, b, d) = (a - base, b - base, d - base); [0x80 | d << 2 | b >> 3, b << 5 | a] }
            _ => [0, 0],
        }
    };
    let lang = |s: &str| (2..=3).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_lowercase());
    let mut parts = when.split('-').skip(when.is_empty() as usize).peekable();
    while let Some(p) = parts.next() {
        let number = |from: &str, to: &str| p.strip_prefix(from)?.strip_suffix(to)?.parse::<u16>().ok();
        // (where, which bits, names from 1 on)
        let named: [(usize, u8, &[&str]); 16] = [
            (19, 0, &["neuter", "feminine", "masculine"]), (28, 6, &["ldltr", "ldrtl"]), (28, 0, &["small", "normal", "large", "xlarge"]), (28, 4, &["notlong", "long"]),
            (48, 0, &["notround", "round"]), (49, 0, &["nowidecg", "widecg"]), (49, 2, &["lowdr", "highdr"]), (12, 0, &["port", "land", "square"]),
            (29, 0, &["-", "desk", "car", "television", "appliance", "watch", "vrheadset"]), (29, 4, &["notnight", "night"]), (13, 0, &["notouch", "stylus", "finger"]),
            (18, 0, &["keysexposed", "keyshidden", "keyssoft"]), (16, 0, &["nokeys", "qwerty", "12key"]), (18, 2, &["navexposed", "navhidden"]), (17, 0, &["nonav", "dpad", "trackball", "wheel"]), (0, 0, &[]),
        ];
        let density = [("ldpi", 120), ("mdpi", 160), ("tvdpi", 213), ("hdpi", 240), ("xhdpi", 320), ("xxhdpi", 480), ("xxxhdpi", 640), ("anydpi", 0xfffe), ("nodpi", 0xffff)];
        if let Some((at, shift, i)) = named.iter().find_map(|(at, s, n)| n.iter().position(|n| *n == p).map(|i| (*at, *s, i as u8 + 1))) {
            c[at] |= i << shift;
        } else if let Some(d) = density.iter().find(|d| d.0 == p).map(|d| d.1).or_else(|| number("", "dpi")) {
            two(&mut c, 14, d);
        } else if let Some(n) = number("mcc", "") {
            two(&mut c, 4, n);
        } else if let Some(n) = number("mnc", "") {
            two(&mut c, 6, if n == 0 { 0xffff } else { n });
        } else if let Some(n) = number("sw", "dp") {
            two(&mut c, 30, n);
        } else if let Some(n) = number("w", "dp") {
            two(&mut c, 32, n);
        } else if let Some(n) = number("h", "dp") {
            two(&mut c, 34, n);
        } else if let Some(n) = number("v", "") {
            two(&mut c, 24, n);
        } else if let Some((w, h)) = p.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))) {
            two(&mut c, 20, w);
            two(&mut c, 22, h);
        } else if let Some(b) = p.strip_prefix("b+") {
            for (i, s) in b.split('+').enumerate() {
                match s.len() {
                    _ if !s.is_ascii() => return None,
                    2 | 3 if i == 0 => c[8..10].copy_from_slice(&letters(s, b'a')),
                    4 if s.starts_with(|c: char| c.is_ascii_alphabetic()) => c[36..40].copy_from_slice(s.as_bytes()),
                    2 => c[10..12].copy_from_slice(s.as_bytes()),
                    3 if s.bytes().all(|c| c.is_ascii_digit()) => c[10..12].copy_from_slice(&letters(s, b'0')),
                    5..=8 => c[40..40 + s.len()].copy_from_slice(s.as_bytes()),
                    _ => return None,
                }
            }
        } else if lang(p) {
            c[8..10].copy_from_slice(&letters(p, b'a'));
            if let Some(r) = parts.next_if(|r| r.len() == 3 && r.starts_with('r')) {
                c[10..12].copy_from_slice(&r.as_bytes()[1..]);
            }
        } else {
            return None;
        }
    }
    (qualifiers(&c) == when).then_some(c)
}

/// what an attribute was before: number, value, and the text next to it
type Was = (Option<u32>, Val, Option<String>, Option<String>);

/// one attribute the way it goes in the file. text is for the ones that are a text, raw for what was written next to a number
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Row {
    uri: String,
    name: String,
    id: Option<u32>,
    kind: u8,
    data: u32,
    text: Option<String>,
}

enum Part {
    Open(String, String, Vec<Row>, u32),
    Text(String, u32),
    Close(String, String, u32),
}

/// the rows of an old file, tag by tag. nothing gets skipped, so it can be compared
fn rows(b: &[u8]) -> Option<Vec<(String, Vec<Row>)>> {
    let whole = chunks(b).next()?;
    let inside = || chunks(&whole.b[whole.head..]);
    let pool = inside().find_map(Pool::read)?;
    let ids = inside().find(|c| c.kind == 0x180).map_or(&[][..], |c| &c.b[c.head..]);
    let s = |i: u32| if i == NONE { None } else { pool.get(i).map(|s| s.to_string()) };
    inside().filter(|c| matches!(c.kind, 0x102 | 0x104)).map(|n| {
        if n.kind == 0x104 {
            return Some((s(u32at(n.b, n.head)?)?, vec![]));
        }
        let t = Tag::read(&n)?;
        let attrs = t.attrs.iter().map(|a| Some(Row {
            uri: s(a.space).unwrap_or_default(),
            name: s(a.name).unwrap_or_default(),
            id: u32at(ids, a.name as usize * 4).filter(|i| *i != 0),
            kind: a.value.kind,
            data: if a.value.kind == TEXT { 0 } else { a.value.data },
            text: if a.value.kind == TEXT { Some(s(a.value.data).or_else(|| s(a.raw))?) } else { s(a.raw) },
        })).collect::<Option<_>>()?;
        Some((format!("{}<{}", s(t.space).unwrap_or_default(), s(t.name)?), attrs))
    }).collect()
}

/// a layout, the manifest and so on. old = the same file before, everything that's still the same in there gets packed the same way
pub fn file(names: &Names, old: Option<&[u8]>, text: &str) -> Res<Vec<u8>> {
    let mut was = HashMap::<(String, String), Vec<(String, Was)>>::new();
    if let Some(b) = old {
        let odd = || "there's something in it that unmeta can't write again".to_string();
        let shown = names.t.xml(b)?;
        let before = rows(b).ok_or_else(odd)?;
        let doc = xml::read(&shown).map_err(|_| odd())?;
        let tags: Vec<&XmlTag> = doc.nodes.iter().filter_map(|n| if let Node::Open(t) = n { Some(t) } else { None }).collect();
        let opened: Vec<&(String, Vec<Row>)> = {
            // texts can look like anything, so go by what kind of box it was
            let whole = chunks(b).next().ok_or_else(odd)?;
            let kinds: Vec<bool> = chunks(&whole.b[whole.head..]).filter(|c| matches!(c.kind, 0x102 | 0x104)).map(|c| c.kind == 0x102).collect();
            before.iter().zip(kinds).filter(|x| x.1).map(|x| x.0).collect()
        };
        if opened.len() != tags.len() || opened.iter().zip(&tags).any(|(r, t)| r.1.len() != t.attrs.len()) || shown.contains('\u{fffd}') {
            return Err(odd());
        }
        for (r, a) in opened.iter().zip(&tags).flat_map(|(r, t)| r.1.iter().zip(&t.attrs)) {
            let (text, raw) = if r.kind == TEXT { (r.text.clone(), None) } else { (None, r.text.clone()) };
            let all = was.entry((a.0.clone(), a.1.clone())).or_default();
            if !all.iter().any(|x| x.0 == a.2) {
                all.push((a.2.clone(), (r.id, Val { kind: r.kind, data: r.data }, text, raw)));
            }
        }
        // the proof that this file can go both ways: the old one comes out with the same in it
        let same = |a: &Row, b: &Row| (a.kind, a.data, a.id) == (b.kind, b.data, b.id) && a.text == b.text && (a.id.is_some() || (&a.uri, &a.name) == (&b.uri, &b.name));
        let again = write(names, &was, &shown)?;
        let after = rows(&again).ok_or_else(odd)?;
        let fits = |a: &(String, Vec<Row>), b: &(String, Vec<Row>)| a.0 == b.0 && a.1.len() == b.1.len() && a.1.iter().all(|x| b.1.iter().any(|y| same(x, y)));
        if after.len() != before.len() || !before.iter().zip(&after).all(|(a, b)| fits(a, b)) {
            return Err(odd());
        }
    }
    let out = write(names, &was, text)?;
    // reading it and packing it again can't change anything
    let shown = names.t.xml(&out)?;
    if write(names, &was, &shown).ok().and_then(|b| rows(&b)) != rows(&out) || rows(&out).is_none() {
        return Err("what came out doesn't say the same, so nothing got saved".into());
    }
    Ok(out)
}

fn write(names: &Names, was: &HashMap<(String, String), Vec<(String, Was)>>, text: &str) -> Res<Vec<u8>> {
    let doc = xml::read(text)?;
    let (mut parts, mut open) = (vec![], vec![]);
    for (n, line) in doc.nodes.iter().zip(&doc.lines) {
        match n {
            Node::Open(t) => {
                let mut all = vec![];
                for a in &t.attrs {
                    all.extend(row(names, was, a).map_err(|e| format!("line {line}: {e}"))?);
                }
                // phones look for them in that order. the ones without a number come last
                all.sort_by_key(|r| r.id.unwrap_or(NONE));
                open.push((t.uri.clone(), t.name.clone()));
                parts.push(Part::Open(t.uri.clone(), t.name.clone(), all, *line));
            }
            Node::Text(t) if !t.trim().is_empty() => parts.push(Part::Text(t.clone(), *line)),
            Node::Text(_) => {}
            Node::Close => {
                let (u, n) = open.pop().ok_or("it closes more than it opens")?;
                parts.push(Part::Close(u, n, *line));
            }
        }
    }
    // names of attributes that have a number come first, in the order of the numbers
    let ids: BTreeMap<u32, &str> = parts.iter().filter_map(|p| if let Part::Open(_, _, r, _) = p { Some(r) } else { None }).flatten().filter_map(|r| Some((r.id?, &r.name[..]))).collect();
    let (mut list, mut index): (Vec<&str>, HashMap<&str, u32>) = (ids.values().copied().collect(), HashMap::new());
    let nth: HashMap<u32, u32> = ids.keys().zip(0..).map(|(i, n)| (*i, n)).collect();
    fn at<'s>(s: &'s str, list: &mut Vec<&'s str>, index: &mut HashMap<&'s str, u32>) -> u32 {
        *index.entry(s).or_insert_with(|| { list.push(s); list.len() as u32 - 1 })
    }
    let used: HashSet<&str> = parts.iter().flat_map(|p| match p {
        Part::Open(u, _, r, _) => std::iter::once(&u[..]).chain(r.iter().map(|r| &r.uri[..])).collect::<Vec<_>>(),
        _ => vec![],
    }).collect();
    let spaces: Vec<&(String, String)> = doc.spaces.iter().filter(|s| used.contains(&s.1[..])).collect();
    let node = |kind: u32, line: u32, rest: Vec<u8>| [words([16 << 16 | kind, 16 + rest.len() as u32, line, NONE]), rest].concat();
    let mut body = vec![];
    for (p, u) in &spaces {
        let (p, u) = (at(p, &mut list, &mut index), at(u, &mut list, &mut index));
        body.extend(node(0x100, 1, words([p, u])));
    }
    let mut last = 1;
    for p in &parts {
        match p {
            Part::Open(u, n, rows, line) => {
                let u = if u.is_empty() { NONE } else { at(u, &mut list, &mut index) };
                // ids, classes and styles are easier to find for a phone
                let find = |f: &dyn Fn(&Row) -> bool| rows.iter().position(f).map_or(0, |i| i as u32 + 1);
                let (id, class, style) = (find(&|r| r.id == Some(0x0101_00d0)), find(&|r| r.uri.is_empty() && r.name == "class"), find(&|r| r.uri.is_empty() && r.name == "style"));
                if rows.len() > 0xffff {
                    return Err(format!("line {line}: there's too much in <{n}>"));
                }
                let mut b = words([u, at(n, &mut list, &mut index), 20 | 20 << 16, rows.len() as u32 | id << 16, class | style << 16]);
                for r in rows {
                    let u = if r.uri.is_empty() { NONE } else { at(&r.uri, &mut list, &mut index) };
                    let name = r.id.map_or_else(|| at(&r.name, &mut list, &mut index), |i| nth[&i]);
                    let raw = r.text.as_ref().map_or(NONE, |t| at(t, &mut list, &mut index));
                    b.extend(words([u, name, raw, (r.kind as u32) << 24 | 8, if r.kind == TEXT { raw } else { r.data }]));
                }
                body.extend(node(0x102, *line, b));
                last = *line;
            }
            Part::Text(t, line) => body.extend(node(0x104, *line, words([at(t, &mut list, &mut index), 8, 0]))),
            Part::Close(u, n, line) => {
                let u = if u.is_empty() { NONE } else { at(u, &mut list, &mut index) };
                body.extend(node(0x103, *line, words([u, at(n, &mut list, &mut index)])));
            }
        }
    }
    for (p, u) in spaces.iter().rev() {
        let (p, u) = (at(p, &mut list, &mut index), at(u, &mut list, &mut index));
        body.extend(node(0x101, last, words([p, u])));
    }
    let (mut offsets, mut strings) = (vec![], vec![]);
    for s in &list {
        offsets.push(strings.len() as u32);
        strings.extend(packed(s, false)?);
    }
    strings.resize(strings.len().next_multiple_of(4), 0);
    let start = 28 + offsets.len() as u32 * 4;
    let mut out = words([8 << 16 | 3, 0, 28 << 16 | 1, start + strings.len() as u32, offsets.len() as u32, 0, 0, start, 0]);
    out.extend(words(offsets));
    out.extend(strings);
    if !ids.is_empty() {
        out.extend(words([8 << 16 | 0x180, 8 + ids.len() as u32 * 4]));
        out.extend(words(ids.keys().copied()));
    }
    out.extend(body);
    let size = out.len();
    put(&mut out, 4, size)?;
    Ok(out)
}

/// None = it's only for the people who made the app, phones never see it
fn row(names: &Names, was: &HashMap<(String, String), Vec<(String, Was)>>, a: &(String, String, String)) -> Res<Option<Row>> {
    let (uri, name, value) = a;
    let old = was.get(&(uri.clone(), name.clone()));
    let row = |id, kind, data, text| Some(Row { uri: uri.clone(), name: name.clone(), id, kind, data, text });
    if let Some((_, (id, v, text, raw))) = old.and_then(|o| o.iter().find(|o| o.0 == *value)) {
        return Ok(row(*id, v.kind, v.data, if v.kind == TEXT { text.clone() } else { raw.clone() }));
    }
    let id = match old {
        Some(o) => o[0].1.0,
        None if uri == "http://schemas.android.com/tools" => return Ok(None),
        None if uri == ANDROID => Some(theirs(&format!("attr/{name}")).ok_or(format!("android has no attribute called {name}"))?),
        None if uri.starts_with("http://schemas.android.com/apk/") => Some(*names.own.get(&format!("attr/{name}")).ok_or(format!("the app has no attribute called {name}"))?),
        None => None,
    };
    if let Some(v) = names.reference(value)? {
        return Ok(row(id, v.kind, v.data, None));
    }
    // without a number nothing says what it can be, android's own tools take anything then
    let a = id.and_then(|i| names.t.attr(i)).unwrap_or(&ANY);
    if let Some(v) = guess(value, a) {
        return Ok(row(id, v.kind, v.data, None));
    }
    if a.formats & 2 == 0 {
        let can: Vec<&str> = FORMATS.iter().filter(|f| a.formats & f.1 != 0).map(|f| f.0).chain(a.names.iter().map(|n| &n.0[..])).take(12).collect();
        return Err(format!("{name} can't be {value:?}, only {}", can.join(", ")));
    }
    Ok(row(id, TEXT, 0, Some(attribute_text(value)?)))
}

/// the oldest android it runs on, out of the packed manifest. 1 = it doesn't say, or says it with a name
pub fn oldest(manifest: &[u8]) -> u32 {
    rows(manifest).into_iter().flatten().flat_map(|r| r.1).find(|r| r.id == Some(0x0101_020c)).filter(|r| matches!(r.kind, 0x10 | 0x11)).map_or(1, |r| r.data)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct App {
        table: Vec<u8>,
        files: Vec<(String, Vec<u8>)>,
        there: HashSet<String>,
    }

    fn app(b: &[u8]) -> App {
        let mut a = App { table: vec![], files: vec![], there: HashSet::new() };
        crate::apk::each(&[b], &mut |n, _, head| { a.there.insert(n.into()); n == TABLE || is_xml(&head()) }, &mut |n, b| {
            if n == TABLE { a.table = b } else { a.files.push((n.into(), b)) }
            Ok(())
        }).unwrap();
        a
    }

    /// (how many, how many came out different) when everything gets packed from the text alone
    fn all_again(a: &App) -> (usize, Vec<String>) {
        let mut t = Table::read(&[&a.table]);
        let (values, _) = read_values(&t.values(&a.there)).unwrap();
        let (names, facts) = (Names::new(&t), t.facts());
        let (mut n, mut bad) = (0, vec![]);
        for ((name, when), e) in &values {
            n += 1;
            let want = &facts[&(names.own[name], when.clone())][0];
            // 0x10 and 0x11 are the same number, old tools mix them in attrs
            let plain = |f: &Fact| match f {
                Fact::Many(p, r) if name.starts_with("attr/") => Fact::Many(*p, r.iter().map(|r| (r.0, if let New::Num(0x11, d) = r.1 { New::Num(0x10, d) } else { r.1.clone() })).collect()),
                f => f.clone(),
            };
            match names.fact(name, e, None) {
                Ok(f) if plain(&f) == plain(want) => {}
                f => bad.push(format!("{name} {when}: {f:?}, not {want:?}")),
            }
        }
        for (f, b) in &a.files {
            n += 1;
            let shown = t.xml(b).unwrap();
            if let Err(e) = file(&names, Some(b), &shown) {
                bad.push(format!("{f}: {e}"));
            }
            match file(&names, None, &shown) {
                Ok(new) => {
                    let short = |b: &[u8]| rows(b).unwrap().into_iter().map(|r| (r.0, r.1.into_iter().map(|mut r| { if r.kind != TEXT { r.text = None; } r }).collect::<HashSet<_>>())).collect::<Vec<_>>();
                    if let Some((x, y)) = short(&new).into_iter().zip(short(b)).find(|(x, y)| x != y) {
                        bad.push(format!("{f}: {} {:?}, not {} {:?}", x.0, x.1.difference(&y.1), y.0, y.1.difference(&x.1)));
                    }
                }
                Err(e) => bad.push(format!("{f}: {e}")),
            }
        }
        (n, bad)
    }

    #[test]
    fn the_made_up_app() {
        for b in [&include_bytes!("../../tests/fake/res/app.apk")[..], include_bytes!("../../tests/fake/res/short.apk")] {
            let (n, bad) = all_again(&app(b));
            assert!(n > 50 && bad.is_empty(), "{n} {bad:#?}");
        }
    }

    /// real ones: UNMETA_APKS=/a/folder cargo test --release real_apks -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_apks() {
        for f in std::fs::read_dir(std::env::var("UNMETA_APKS").unwrap()).unwrap().map(|f| f.unwrap().path()) {
            let (n, bad) = all_again(&app(&std::fs::read(&f).unwrap()));
            println!("{}: {n}, {} different", f.file_name().unwrap().to_string_lossy(), bad.len());
            bad.iter().take(12).for_each(|b| println!("   {}", b.chars().take(400).collect::<String>()));
        }
    }

    #[test]
    fn kinds_of_phones() {
        for s in ["", "de", "de-rAT", "fil", "b+sr+Latn", "b+es+419", "mcc310-mnc04-en-rUS-ldrtl-sw600dp-w720dp-h1024dp-xlarge-long-round-widecg-highdr-land-car-night-xxhdpi-notouch-keysexposed-nokeys-navexposed-nonav-1024x768-v26", "420dpi", "v4", "night-v31"] {
            assert_eq!(qualifiers(&phones(s).expect(s)), s);
        }
        for s in ["doggy", "v26-de", "de-de", "-", "rAT", "0dp"] {
            assert!(phones(s).is_none(), "{s}");
        }
    }

    /// a broken app never makes it panic or hang, and what comes out can always be read
    #[test]
    fn broken_on_purpose() {
        let a = app(include_bytes!("../../tests/fake/res/short.apk"));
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
        let good = Table::read(&[&a.table]);
        let names = Names::new(&good);
        let mut worked = 0;
        for _ in 0..1500 {
            let b = hurt(&a.table);
            let was = Table::read(&[&b]).values(&a.there);
            let mut now = was.clone();
            now.push(("res/values-xx/a.xml".into(), "<resources><string name='zz'>a<b>b</b></string><color name='zz'>#123</color><style name='zz' parent=''><item name='android:text'>a</item></style></resources>".into()));
            if let Ok(out) = table(&b, &a.there, &was, &now, &Files { gone: a.there.clone(), ..Files::default() }) {
                worked += 1;
                assert!(Table::read(&[&out]).own.names.values().any(|n| n == "string/zz"));
            }
            for (_, f) in &a.files {
                let f = hurt(f);
                if let Ok(x) = names.t.xml(&f) {
                    let _ = file(&names, Some(&f), &x.replacen("=\"", " z=\"1\" y=\"", 1));
                }
            }
            let text = hurt(was.first().map_or(b"<resources/>    ", |w| w.1.as_bytes()));
            let _ = table(&a.table, &a.there, &was, &[("res/values/a.xml".into(), String::from_utf8_lossy(&text).into())], &Files::default());
        }
        assert!(worked > 100, "{worked}");
    }
}
