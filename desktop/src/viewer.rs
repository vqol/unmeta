//! the files that came out, like a code editor: a tree on the left, open files in tabs on the right. changing one is in `edit.rs`
use crate::edit::{self, Edit, Editor, LINE};
use crate::engine::{size, Code};
use crate::look::{icon, mix, Look};
use crate::model::{Beside, Model};
use crate::sound::Sound;
use eframe::egui::{self, pos2, vec2, Align, Color32, FontId, Layout, Rect, RichText, Sense, Ui};
use std::collections::{BTreeMap, HashSet};
use std::io::Read;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant, SystemTime};

/// more than this of one file doesn't get loaded
const MOST: u64 = 64 << 20;
/// longer lines get cut into pieces this big. minified js is one line of a megabyte, drawing that takes forever
const CUT: usize = 300;
const TABS: usize = 12;
const LOG: &str = "unmeta.log";
/// how much further in a folder's files are. java goes deep, so not much
const STEP: f32 = 12.0;
/// a file bigger than this only gets searched when enter gets pressed, or every letter typed would hang
const QUICK: usize = 4 << 20;
/// how long to wait for something before saying that it takes a bit
pub const BLINK: Duration = Duration::from_millis(40);

pub struct Viewer {
    root: PathBuf,
    all: Arc<Vec<(String, u64)>>,
    /// good places to start
    best: Vec<usize>,
    code: Code,
    /// the folder with the app's own code
    main: Option<String>,
    /// a folder to scroll the tree to
    go: Option<String>,
    /// which tab got scrolled to, counted from 1
    shown: usize,
    /// tabs that are still being read
    coming: Vec<(String, Receiver<Doc>)>,
    /// the ones that were locked
    got: HashSet<String>,
    tree: Dir,
    open: HashSet<String>,
    filter: String,
    rows: Vec<Row>,
    tabs: Vec<Doc>,
    on: usize,
    find: String,
    /// scroll the tree to the open file
    show_it: bool,
    /// put the cursor in the search for files
    search: bool,
    /// the code editors on this computer
    editors: Arc<OnceLock<Vec<Editor>>>,
    /// open this file in that one. whoever has the viewer does it, the folder has to be saved first
    pub wants: Option<(Editor, String)>,
    /// the folder's getting copied right now, so nothing in it can change
    pub held: bool,
    /// files can change because they're open somewhere else too
    pub outside: bool,
    looked: Instant,
}

#[derive(Default)]
struct Dir {
    dirs: BTreeMap<String, Dir>,
    files: BTreeMap<String, usize>,
}

#[derive(Debug, PartialEq)]
struct Row {
    deep: usize,
    name: String,
    /// a file is a number in the list, a folder its path
    what: Result<usize, String>,
}

struct Doc {
    name: String,
    bytes: Vec<u8>,
    total: u64,
    kind: Kind,
    /// a 3d file, or why it can't be shown
    model: Option<Result<Model, String>>,
    sound: Option<Sound>,
    /// what's in the file instead of the model
    raw: bool,
    /// a match, and the row to scroll to because of it
    hit: Option<(usize, usize)>,
    jump: Option<usize>,
    missed: bool,
    /// where all of the matches start
    hits: Vec<usize>,
    edit: Option<Edit>,
    /// when it got changed last, when it was read
    stamp: Option<SystemTime>,
}

enum Kind {
    /// where every row starts and its line number, 0 = still the line from before. and how many letters the longest has
    Text(Vec<(usize, usize)>, usize),
    Hex,
    Image(egui::TextureHandle),
    /// still reading it
    Coming,
}

fn fill(d: &Dir, path: &str, deep: usize, open: Option<&HashSet<String>>, out: &mut Vec<Row>) {
    for (name, sub) in &d.dirs {
        let mut path = if path.is_empty() { name.clone() } else { format!("{path}/{name}") };
        let (mut sub, mut name) = (sub, name.clone());
        // a folder with only a folder in it is one row
        while let (Some((n, d)), 1, true) = (sub.dirs.first_key_value(), sub.dirs.len(), sub.files.is_empty()) {
            (path, name, sub) = (format!("{path}/{n}"), format!("{name}/{n}"), d);
        }
        out.push(Row { deep, name, what: Err(path.clone()) });
        // no list = everything's open, that's for searching
        if open.is_none_or(|o| o.contains(&path)) {
            fill(sub, &path, deep + 1, open, out);
        }
    }
    out.extend(d.files.iter().map(|(name, i)| Row { deep, name: name.clone(), what: Ok(*i) }));
}

fn tree<'a>(files: impl Iterator<Item = (usize, &'a str)>) -> Dir {
    let mut all = Dir::default();
    for (i, f) in files {
        let mut at = &mut all;
        let mut parts: Vec<&str> = f.split('/').collect();
        let name = parts.pop().unwrap_or("");
        for p in parts {
            at = at.dirs.entry(p.into()).or_default();
        }
        at.files.insert(name.into(), i);
    }
    all
}

/// None = not text
fn rows_of(b: &[u8]) -> Option<(Vec<(usize, usize)>, usize)> {
    let start = &b[..b.len().min(1 << 16)];
    let bad = String::from_utf8_lossy(start).chars().filter(|c| *c == '\u{fffd}' || c.is_control() && !"\n\r\t".contains(*c)).count();
    if start.contains(&0) || bad * 50 > start.len() {
        return None;
    }
    let (mut rows, mut wide, mut at, mut line) = (vec![], 0, 0, 1);
    loop {
        let end = b[at..].iter().position(|c| *c == b'\n').map(|n| at + n);
        let stop = end.unwrap_or(b.len());
        let (mut from, mut n) = (at, line);
        loop {
            rows.push((from, n));
            let mut to = stop.min(from + CUT);
            // not in the middle of a letter
            while to < stop && to > from + CUT - 4 && b[to] & 0xc0 == 0x80 {
                to -= 1;
            }
            wide = wide.max(to - from);
            (from, n) = (to, 0);
            if to == stop {
                break;
            }
        }
        match end {
            Some(e) => at = e + 1,
            None => return Some((rows, wide)),
        }
        line += 1;
    }
}

/// the folder a row is in: its rows, and how deep the folder itself is
fn around(rows: &[Row], at: usize) -> Option<(std::ops::Range<usize>, usize)> {
    let deep = rows.get(at)?.deep.checked_sub(1)?;
    let top = rows[..at].iter().rposition(|r| r.deep == deep)?;
    let end = rows[top + 1..].iter().position(|r| r.deep <= deep).map_or(rows.len(), |n| top + 1 + n);
    Some((top + 1..end, deep))
}

/// how far in a line starts. None = there's nothing on it
fn indent(b: &[u8]) -> Option<usize> {
    let mut n = 0;
    for c in b {
        match c {
            b' ' => n += 1,
            b'\t' => n += 4,
            b'\n' | b'\r' => return None,
            _ => return Some(n),
        }
    }
    None
}

fn find(b: &[u8], what: &str, from: usize) -> Option<usize> {
    let w = what.as_bytes();
    let hit = |s: usize, e: usize| (s..e).find(|i| b.get(*i..*i + w.len()).is_some_and(|x| x.eq_ignore_ascii_case(w)));
    if w.is_empty() { None } else { hit(from, b.len()).or_else(|| hit(0, from.min(b.len()))) }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Ink {
    Plain,
    Word,
    Text,
    Number,
    Note,
    /// a class, by how it's written
    Name,
    /// a word with a ( after it
    Call,
}

const WORDS: &str = " abstract and as async await base bool boolean break byte case catch char class const continue def default do double elif else elseif end enum export extends \
    extern false final finally float for foreach from func function goto if implements import in instanceof int interface internal is let local long namespace native new nil not null \
    object operator or out override package private protected public readonly ref repeat return sbyte sealed self short signal static string struct super switch then this throw throws true try \
    typeof uint ulong until ushort using var virtual void volatile while with yield ";

/// good enough for any language: words, strings, numbers and comments. gives back where each piece ends
fn paint(s: &str, ext: &str) -> Vec<(usize, Ink)> {
    let note = match ext {
        "lua" => "--",
        "gd" | "py" | "sh" | "cfg" | "txt" | "yml" | "yaml" | "tres" | "tscn" => "#",
        "json" | "xml" | "html" => "\0",
        _ => "//",
    };
    // just words, a ' in there isn't the start of anything
    if matches!(ext, "log" | "md") {
        return vec![(s.len(), Ink::Plain)];
    }
    let b = s.as_bytes();
    let (mut out, mut i): (Vec<(usize, Ink)>, usize) = (vec![], 0);
    while i < b.len() {
        let from = i;
        // move-result-object is one word in a java listing
        let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c >= 0x80 || c == b'-' && ext == "txt";
        let ink = if b[i..].starts_with(note.as_bytes()) {
            i = b.len();
            Ink::Note
        } else if matches!(b[i], b'"' | b'\'' | b'`') {
            i += 1;
            while i < b.len() && b[i] != b[from] {
                i += if b[i] == b'\\' { 2 } else { 1 };
            }
            i = (i + 1).min(b.len());
            // a backslash right before a letter that's more than one byte
            while !s.is_char_boundary(i) {
                i += 1;
            }
            Ink::Text
        } else if word(b[i]) {
            while i < b.len() && (word(b[i]) || b[from].is_ascii_digit() && b[i] == b'.') {
                i += 1;
            }
            // in a java listing nothing's written like that
            let code = !matches!(ext, "txt" | "json" | "xml" | "html" | "cfg" | "yml" | "yaml");
            if b[from].is_ascii_digit() { Ink::Number } else if WORDS.contains(&format!(" {} ", &s[from..i])) { Ink::Word } else if code && b.get(i) == Some(&b'(') { Ink::Call } else if code && b[from].is_ascii_uppercase() && b[from..i].iter().any(|c| c.is_ascii_lowercase()) { Ink::Name } else { Ink::Plain }
        } else {
            i += 1;
            Ink::Plain
        };
        match out.last_mut() {
            Some(l) if l.1 == ink => l.0 = i,
            _ => out.push((i, ink)),
        }
    }
    out
}

fn own_name(c: Code) -> &'static str {
    if c == Code::Java { "App code" } else { "Game code" }
}

fn own_about(c: Code) -> &'static str {
    if c == Code::Java { "what the people who made this app wrote themselves. the rest is mostly from others" } else { "what the people who made this game wrote themselves" }
}

/// the folder with the code people came for. only when it's sure, nothing marked beats the wrong one marked.
/// read = the text of one of the files
fn own_code(all: &[(String, u64)], code: Code, read: &dyn Fn(usize) -> Option<String>) -> Option<String> {
    if code == Code::Unity {
        // one folder for every dll. unity puts everything in this one, unless somebody split it up themselves
        let dlls: HashSet<&str> = all.iter().filter(|f| f.0.ends_with(".cs")).filter_map(|f| Some(f.0.strip_prefix("source/csharp/")?.split_once('/')?.0)).collect();
        return match dlls.iter().next() {
            _ if dlls.contains("Assembly-CSharp") => Some("source/csharp/Assembly-CSharp".into()),
            Some(d) if dlls.len() == 1 => Some(format!("source/csharp/{d}")),
            Some(_) => Some("source/csharp".into()),
            None => None,
        };
    }
    if code != Code::Java {
        return None; // the java in a game or a flutter app only starts it
    }
    all.iter().enumerate().filter(|f| f.1.0.rsplit('/').next() == Some("AndroidManifest.xml")).find_map(|(i, _)| {
        let text = read(i)?;
        let head = text.split_once("<manifest")?.1.split_once('>')?.0;
        let package = head.split_once(" package=\"").or_else(|| head.split_once("\n    package=\""))?.1.split_once('"')?.0;
        // it goes into a path, and it's from the app
        if package.is_empty() || !package.split('.').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')) {
            return None;
        }
        // these two get made by a program
        let made = |n: &str| ["R.java", "BuildConfig.java"].contains(&n.rsplit('/').next().unwrap_or(n));
        let has = |dir: &str| all.iter().any(|f| f.0.strip_prefix(dir).is_some_and(|n| n.starts_with('/') && n.ends_with(".java") && !made(n)));
        let dir = format!("source/java/{}", package.replace('.', "/"));
        if has(&dir) {
            return Some(dir);
        }
        // the id can be made up. where the screen is that opens first can't
        let dir = format!("source/java/{}", first_screen(&text, package, &|class| all.iter().any(|f| f.0.strip_prefix("source/java/").and_then(|n| n.strip_suffix(".java")) == Some(class)))?);
        has(&dir).then_some(dir)
    })
}

/// the folder of the screen an app starts with, or the one above when more of the app is in there. none when that screen is somebody else's
fn first_screen(manifest: &str, package: &str, there: &dyn Fn(&str) -> bool) -> Option<String> {
    let value = |tag: &str, name: &str| tag.split_once(&format!("android:{name}=\"")).and_then(|t| t.1.split_once('"')).map(|t| t.0.to_owned());
    // ".Main" and "Main" are in the package, and that one was looked at already. a class in a class is in the same file
    let folder = |class: &str| class.split('$').next().unwrap_or("").rsplit_once('.').map(|c| c.0.split('.').map(str::to_owned).collect::<Vec<_>>());
    let (mut first, mut app): (Vec<String>, Option<String>) = (vec![], None);
    for part in manifest.split('<') {
        let (tag, _) = part.split_once('>').unwrap_or((part, ""));
        match tag.split_whitespace().next() {
            Some("application") => app = value(tag, "name"),
            Some("activity") => first.push(value(tag, "name").unwrap_or_default()),
            Some("activity-alias") => first.push(value(tag, "targetActivity").unwrap_or_default()),
            Some("category") if value(tag, "name").as_deref() == Some("android.intent.category.LAUNCHER") => {
                // marks the one it's in
                if let Some(l) = first.last_mut().filter(|l| !l.starts_with('!')) {
                    l.insert(0, '!');
                }
            }
            _ => {}
        }
    }
    let first: Vec<&str> = first.iter().filter_map(|f| f.strip_prefix('!')).collect();
    if first.is_empty() || !first.iter().all(|f| there(&f.split('$').next().unwrap_or("").replace('.', "/"))) {
        return None;
    }
    let mut dir = folder(first[0])?;
    let same = |a: &[String], b: &[String]| a.iter().zip(b).take_while(|(a, b)| a == b).count();
    let id: Vec<String> = package.split('.').map(str::to_owned).collect();
    let others = dir.first().is_some_and(|d| d == "android" || d == "androidx") || dir.first().is_some_and(|d| d == "com") && dir.get(1).is_some_and(|d| ["google", "facebook", "unity3d"].contains(&&d[..]));
    if dir.len() < 2 || others && same(&dir, &id) < 3 {
        return None;
    }
    // two starts have to agree
    for f in &first[1..] {
        let n = same(&dir, &folder(f)?);
        (n >= 3 || n == dir.len()).then_some(())?;
        dir.truncate(n);
    }
    // com.foo says nothing, everybody with a github page is in io.github
    for o in [Some(id), app.as_deref().and_then(folder)].into_iter().flatten() {
        let n = same(&dir, &o);
        if n >= 3 {
            dir.truncate(n);
        }
    }
    Some(dir.join("/"))
}

/// more than one folder can be in the same row of the tree. is this one of them?
fn is_row_of(path: &str, name: &str, folder: &str) -> bool {
    (path == folder || path.strip_prefix(folder).is_some_and(|r| r.starts_with('/'))) && path.len() - name.len() < folder.len()
}

/// when there's nothing in a folder but another folder, that one
fn only_folder(all: &Dir, path: &str) -> Option<String> {
    let d = path.split('/').try_fold(all, |d, p| d.dirs.get(p))?;
    (d.files.is_empty() && d.dirs.len() == 1).then(|| format!("{path}/{}", d.dirs.keys().next().unwrap()))
}

/// which file "../pictures/a.png" is when that's in from. often it's a path on somebody's computer, then the name has to do,
/// but only when just one file has it
fn beside(all: &[(String, u64)], from: &str, to: &str) -> Option<usize> {
    let to = to.replace('\\', "/");
    let mut path: Vec<&str> = from.split('/').collect();
    path.pop();
    for p in to.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                path.pop();
            }
            p => path.push(p),
        }
    }
    let path = path.join("/");
    if let Some(i) = all.iter().position(|f| f.0 == path) {
        return Some(i);
    }
    // same name = in the same folder, no need to look further
    let name = to.rsplit('/').next().filter(|n| !n.is_empty() && to.contains('/'))?;
    let mut same = all.iter().enumerate().filter(|f| f.1.0.rsplit('/').next().is_some_and(|n| n.eq_ignore_ascii_case(name)));
    let one = same.next()?.0;
    same.next().is_none().then_some(one)
}

fn hex(b: &[u8], row: usize) -> String {
    let at = row * 16;
    let b = &b[at..b.len().min(at + 16)];
    let h: String = (0..16).map(|i| b.get(i).map_or("   ".into(), |x| format!("{x:02x} ")) + if i == 7 { " " } else { "" }).collect();
    let t: String = b.iter().map(|c| if c.is_ascii_graphic() || *c == b' ' { *c as char } else { '.' }).collect();
    format!("{h} {t}")
}

fn color(i: Ink, l: Look) -> Color32 {
    match i {
        Ink::Plain => l.ink,
        Ink::Word => l.accent_text(),
        Ink::Text => if l.dark { Color32::from_rgb(0x9a, 0xd5, 0xa0) } else { Color32::from_rgb(0x2b, 0x73, 0x2f) },
        Ink::Number => if l.dark { Color32::from_rgb(0xe8, 0xb0, 0x6c) } else { Color32::from_rgb(0x9a, 0x55, 0x00) },
        Ink::Note => l.dim,
        Ink::Name => if l.dark { Color32::from_rgb(0x74, 0xd4, 0xe4) } else { Color32::from_rgb(0x00, 0x6d, 0x80) },
        Ink::Call => if l.dark { Color32::from_rgb(0xb5, 0xac, 0xff) } else { Color32::from_rgb(0x57, 0x42, 0xc4) },
    }
}

impl Doc {
    fn new(name: &str, bytes: Vec<u8>, total: u64, ctx: &egui::Context, beside: Beside) -> Doc {
        // width and height come first in a png. a tiny file can claim to be huge
        let small = |at: usize| bytes.get(at..at + 4).is_some_and(|b| u32::from_be_bytes(b.try_into().unwrap()) <= 4096);
        let image = (bytes.starts_with(b"\x89PNG\r\n\x1a\n") && small(16) && small(20)).then(|| eframe::icon_data::from_png_bytes(&bytes).ok()).flatten();
        let kind = match (image, rows_of(&bytes)) {
            (Some(i), _) => Kind::Image(ctx.load_texture(name, egui::ColorImage::from_rgba_unmultiplied([i.width as usize, i.height as usize], &i.rgba), if i.width.max(i.height) < 128 { egui::TextureOptions::NEAREST } else { egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear)) })),
            (_, Some((rows, wide))) => {
                crate::fonts::need(ctx, &bytes);
                Kind::Text(rows, wide)
            }
            _ => Kind::Hex,
        };
        let model = Model::new(name, &bytes, bytes.len() as u64 == total, beside);
        let sound = Sound::new(name, &bytes, bytes.len() as u64 == total, ctx);
        Doc { bytes, kind, model, sound, ..Doc::empty(name, total) }
    }

    /// for as long as it's still being read
    fn empty(name: &str, total: u64) -> Doc {
        Doc { name: name.into(), bytes: vec![], total, kind: Kind::Coming, model: None, sound: None, raw: false, hit: None, jump: None, missed: false, hits: vec![], edit: None, stamp: None }
    }

    fn row_at(&self, at: usize) -> usize {
        match &self.kind {
            Kind::Text(rows, _) => rows.partition_point(|r| r.0 <= at).saturating_sub(1),
            _ => at / 16,
        }
    }

    fn find(&mut self, what: &str) {
        let hit = find(&self.bytes, what, self.hit.map_or(0, |h| h.0 + 1));
        self.missed = hit.is_none() && !what.is_empty();
        self.hit = hit.map(|h| (h, h + what.len()));
        self.jump = hit.map(|h| self.row_at(h));
    }

    /// a small file gets searched while typing
    fn typed(&mut self, what: &str) {
        (self.hit, self.missed) = (None, false);
        self.hits.clear();
        if self.bytes.len() <= QUICK && !what.is_empty() {
            let mut at = 0;
            while let Some(h) = find(&self.bytes, what, at).filter(|h| *h >= at && self.hits.len() < 9999) {
                self.hits.push(h);
                at = h + what.len();
            }
            self.find(what);
        }
    }

    /// the match before this one, or the last one
    fn back(&mut self, what: &str) {
        let before = self.hits.iter().rev().find(|h| self.hit.is_some_and(|n| **h < n.0)).or(self.hits.last()).copied();
        if let Some(h) = before {
            self.hit = Some((h, h + what.len()));
            self.jump = Some(self.row_at(h));
        }
    }

    /// for the line at the bottom
    fn kind(&self) -> String {
        let ext = self.name.rsplit('.').next().unwrap_or("");
        if let (Some(Ok(m)), false) = (&self.model, self.raw) {
            return format!("3d  ·  {}", m.about());
        }
        if let (Some(s), false) = (&self.sound, self.raw) {
            return format!("Sound  ·  {}", s.about());
        }
        match &self.kind {
            Kind::Image(t) => format!("Picture  ·  {} × {}", t.size()[0], t.size()[1]),
            Kind::Coming => "Opening".into(),
            Kind::Hex => "Raw bytes".into(),
            Kind::Text(rows, _) => {
                let name = match ext {
                    "java" => "Java", "cs" => "C#", "lua" => "Lua", "js" => "JavaScript", "json" => "JSON", "xml" => "XML", "gd" => "GDScript", "kt" => "Kotlin", "html" => "HTML", _ => "Text",
                };
                let n = rows.iter().filter(|r| r.1 > 0).count();
                format!("{name}  ·  {n} line{}", if n == 1 { "" } else { "s" })
            }
        }
    }

    /// true = the file got changed
    fn show(&mut self, ui: &mut Ui, l: Look, at: &std::path::Path) -> bool {
        let ext = self.name.rsplit('.').next().unwrap_or("").to_lowercase();
        if let Some(e) = &mut self.edit {
            // the search goes by rows, a long line has more than one of those
            let line = |row: usize| match &self.kind {
                Kind::Text(rows, _) => rows[..=row.min(rows.len().saturating_sub(1))].iter().rev().find(|r| r.1 > 0).map_or(0, |r| r.1 - 1),
                _ => 0,
            };
            let hit = self.hit.map(|h| match &self.kind { Kind::Text(rows, _) => rows.partition_point(|r| r.0 <= h.0).saturating_sub(1), _ => 0 });
            return e.show(ui, l, at, self.jump.take().map(line), hit.map(line), &|s| paint(s, &ext).into_iter().map(|(to, i)| (to, color(i, l))).collect());
        }
        self.read(ui, l, &ext);
        false
    }

    fn read(&mut self, ui: &mut Ui, l: Look, ext: &str) {
        if let (Some(Ok(m)), false) = (&mut self.model, self.raw) {
            return m.show(ui, l);
        }
        if let (Some(s), false) = (&mut self.sound, self.raw) {
            return s.show(ui, l);
        }
        if let Kind::Image(t) = &self.kind {
            // never blurry: a small one gets whole steps bigger, a big one only gets smaller
            let (all, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
            let size = t.size_vec2() / ui.ctx().pixels_per_point();
            let fit = ((all.width() - 48.0) / size.x).min((all.height() - 48.0) / size.y);
            let by = if fit < 1.0 { fit } else if size.max_elem() < 128.0 { fit.min(4.0).floor() } else { 1.0 };
            let r = Rect::from_center_size(all.center(), size * by);
            // squares behind it, so white and see-through ones show up too
            let two = if l.dark { [Color32::from_gray(0x2c), Color32::from_gray(0x38)] } else { [Color32::from_gray(0xb4), Color32::from_gray(0xc2)] };
            let (p, box_) = (ui.painter().with_clip_rect(r.expand(16.0).intersect(ui.clip_rect())), r.expand(16.0));
            for y in 0..(box_.height() / 12.0).ceil() as usize {
                for x in 0..(box_.width() / 12.0).ceil() as usize {
                    p.rect_filled(Rect::from_min_size(box_.min + vec2(x as f32, y as f32) * 12.0, vec2(12.0, 12.0)), 0.0, two[(x + y) % 2]);
                }
            }
            ui.painter().image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            return;
        }
        if let Kind::Coming = self.kind {
            ui.centered_and_justified(|ui| ui.label(l.text("Opening it", 13.0).color(l.dim)));
            return;
        }
        let font = FontId::monospace(13.0);
        let letter = ui.fonts(|f| f.glyph_width(&font, '0'));
        let (n, wide, lines) = match &self.kind {
            Kind::Text(rows, wide) => (rows.len(), *wide, rows.len()),
            _ => (self.bytes.len().div_ceil(16), 67, self.bytes.len()),
        };
        let digits = if matches!(self.kind, Kind::Hex) { 8 } else { lines.to_string().len().max(3) };
        let left = digits as f32 * letter + 26.0;
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        let mut area = egui::ScrollArea::both().id_salt(&self.name).auto_shrink([false, false]);
        if let Some(row) = self.jump.take() {
            area = area.vertical_scroll_offset((row as f32 * LINE - ui.available_height() / 2.0).max(0.0));
        }
        area.show_rows(ui, LINE, n, |ui, range| {
            ui.set_min_width(left + wide as f32 * letter + 24.0);
            for row in range {
                ui.horizontal(|ui| {
                    ui.set_height(LINE);
                    let (r, _) = ui.allocate_exact_size(vec2(left, LINE), Sense::hover());
                    let (number, start, text, paint) = match &self.kind {
                        Kind::Text(rows, _) => {
                            let (at, line) = rows[row];
                            let end = rows.get(row + 1).map_or(self.bytes.len(), |r| r.0);
                            let s = String::from_utf8_lossy(&self.bytes[at..end]);
                            let s = s.trim_end_matches(['\n', '\r']).to_string();
                            let p = paint(&s, ext);
                            (if line == 0 { String::new() } else { line.to_string() }, at, s, p)
                        }
                        _ => {
                            let s = hex(&self.bytes, row);
                            let p = vec![(50, Ink::Plain), (s.len(), Ink::Note)];
                            (format!("{:08x}", row * 16), row * 16, s, p)
                        }
                    };
                    if self.hit.is_some_and(|h| self.row_at(h.0) == row) {
                        ui.painter().rect_filled(Rect::from_min_max(pos2(r.left(), r.top()), pos2(ui.clip_rect().right(), r.bottom())), 0.0, mix(l.code, l.accent, 0.22));
                    }
                    if let Kind::Text(rows, _) = &self.kind {
                        // an empty line goes with the next one that isn't, or there'd be holes in it. a cut one has no start to look at
                        let next = (row..rows.len().min(row + 20)).find_map(|k| indent(&self.bytes[rows[k].0..rows.get(k + 1).map_or(self.bytes.len(), |r| r.0)])).unwrap_or(0);
                        for k in 0..if rows[row].1 == 0 { 0 } else { next.min(CUT).div_ceil(4) } {
                            ui.painter().vline(r.right() + k as f32 * 4.0 * letter + 0.5, r.y_range(), egui::Stroke::new(1.0_f32, mix(l.code, l.ink, 0.12)));
                        }
                    }
                    ui.painter().text(pos2(r.right() - 16.0, r.center().y), egui::Align2::RIGHT_CENTER, number, font.clone(), mix(l.code, l.dim, 0.7));
                    let mut job = egui::text::LayoutJob::default();
                    let mut from = 0;
                    for (to, ink) in paint {
                        let mut f = egui::TextFormat::simple(font.clone(), color(ink, l));
                        // only when the letters are where the bytes are, a broken one takes more room than it did in the file
                        if let (Kind::Text(..), Some((a, b)), false) = (&self.kind, self.hit, text.contains('\u{fffd}')) {
                            let cut = |x: usize| x.saturating_sub(start).clamp(from, to);
                            let (a, b) = (cut(a), cut(b));
                            if a < b && text.is_char_boundary(a) && text.is_char_boundary(b) {
                                job.append(&text[from..a], 0.0, f.clone());
                                job.append(&text[a..b], 0.0, egui::TextFormat { background: mix(l.code, l.accent, 0.6), ..f.clone() });
                                from = b;
                            }
                        }
                        f.background = Color32::TRANSPARENT;
                        job.append(&text[from..to], 0.0, f);
                        from = to;
                    }
                    job.wrap.max_width = f32::INFINITY;
                    ui.add(egui::Label::new(job).selectable(true).extend());
                });
            }
        });
    }
}

impl Viewer {
    /// got = the names of the ones that were locked
    pub fn new(root: PathBuf, all: Vec<(String, u64)>, got: &[String], code: Code, ctx: &egui::Context) -> Viewer {
        // "global-metadata.dat v31" is just the file
        let got: HashSet<String> = got.iter().map(|g| if g.starts_with("global-metadata.dat v") { "global-metadata.dat".into() } else { g.clone() }).collect();
        let mut v = Viewer { root, got, tree: tree(all.iter().enumerate().map(|(i, f)| (i, &f.0[..]))), all: Arc::new(all), best: vec![], code, main: None, go: None, shown: 0, coming: vec![], open: HashSet::new(), filter: String::new(), rows: vec![], tabs: vec![], on: 0, find: String::new(), show_it: false, search: false, editors: Arc::default(), wants: None, held: false, outside: false, looked: Instant::now() };
        let editors = v.editors.clone();
        std::thread::spawn(move || editors.set(edit::known()));
        // start with something worth looking at
        v.main = own_code(&v.all, code, &|i| {
            let mut s = String::new();
            std::fs::File::open(v.root.join(&v.all[i].0)).ok()?.take(1 << 20).read_to_string(&mut s).ok()?;
            Some(s)
        });
        if let Some(m) = v.main.clone() {
            v.unfold(&m);
            v.go = Some(m);
        }
        let first = v.all.iter().position(|f| f.0 == "dump.cs").filter(|_| v.main.is_none()).or_else(|| v.all.iter().position(|f| v.unlocked(&f.0)).filter(|_| v.main.is_none()));
        if let Some(i) = first {
            v.open(i, ctx);
        }
        v.best = v.good();
        v.refresh();
        v
    }

    /// is there a file that starts and ends like that?
    pub fn has(&self, start: &str, end: &str) -> bool {
        self.all.iter().any(|f| f.0.starts_with(start) && f.0.ends_with(end))
    }

    /// where a file with that name is. an apk can have one for every kind of phone, the 64 bit one's the one that counts
    pub fn path_of(&self, name: &str) -> Option<PathBuf> {
        let mut all = self.all.iter().filter(|f| f.0.rsplit('/').next() == Some(name)).peekable();
        let first = *all.peek()?;
        Some(self.root.join(&all.find(|f| f.0.contains("arm64")).unwrap_or(first).0))
    }

    pub fn open_file(&mut self, name: &str, ctx: &egui::Context) {
        if let Some(i) = self.all.iter().position(|f| f.0 == name) {
            self.open(i, ctx);
            self.show_it = true;
            self.refresh();
        }
    }

    /// opens every folder on the way there, so it can be seen
    fn unfold(&mut self, path: &str) {
        for (at, _) in path.match_indices('/') {
            self.open.insert(path[..at].into());
        }
    }

    fn unlocked(&self, path: &str) -> bool {
        // from a split app they're in a folder for every apk
        self.got.contains(path) || path.match_indices('/').any(|(i, _)| self.got.contains(&path[i + 1..]))
    }

    fn refresh(&mut self) {
        self.rows.clear();
        let f = self.filter.trim().to_lowercase();
        if f.is_empty() {
            fill(&self.tree, "", 0, Some(&self.open), &mut self.rows);
        } else {
            fill(&tree(self.all.iter().enumerate().filter(|(_, x)| x.0.to_lowercase().contains(&f)).map(|(i, x)| (i, &x.0[..]))), "", 0, None, &mut self.rows);
        }
    }

    fn open(&mut self, i: usize, ctx: &egui::Context) {
        // its folders open too, so it's in the tree when the search is over
        let (name, total) = self.all[i].clone();
        self.unfold(&name);
        if let Some(on) = self.tabs.iter().position(|t| t.name == name) {
            self.on = on;
            return;
        }
        self.load(name.clone(), total, ctx, self.reader(name, total));
    }

    fn reader(&self, name: String, total: u64) -> impl FnOnce(&egui::Context) -> Doc + Send + 'static {
        let (root, all) = (self.root.clone(), self.all.clone());
        move |ctx| {
            let stamp = changed(&root.join(&name));
            let read = |name: &str| {
                let mut b = vec![];
                std::fs::File::open(root.join(name)).and_then(|f| f.take(MOST).read_to_end(&mut b)).map(|_| b)
            };
            // a file that another one talks about. only ones that came out of the app, whatever the name says
            let near = |to: &str| {
                let (name, total) = &all[beside(&all, &name, to)?];
                read(name).ok().filter(|b| b.len() as u64 == *total)
            };
            match read(&name) {
                Ok(b) => Doc { stamp, ..Doc::new(&name, b, total, ctx, &near) },
                Err(e) => Doc::new(&name, format!("couldn't open it: {e}").into_bytes(), 0, ctx, &|_| None),
            }
        }
    }

    /// what's in this tab isn't what's in the file anymore. the old one stays til the new one's there
    fn again(&mut self, i: usize, ctx: &egui::Context) {
        let name = self.tabs[i].name.clone();
        let Ok(m) = std::fs::metadata(self.root.join(&name)) else { return };
        if let Some(f) = Arc::make_mut(&mut self.all).iter_mut().find(|f| f.0 == name) {
            f.1 = m.len();
        }
        let ((tx, rx), read, ctx) = (channel(), self.reader(name.clone(), m.len()), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(read(&ctx));
            ctx.request_repaint();
        });
        self.coming.retain(|c| c.0 != name);
        self.coming.push((name, rx));
    }

    /// writes down everything that got typed. false = something couldn't be
    pub fn save(&mut self, ctx: &egui::Context) -> bool {
        if !self.held {
            for i in 0..self.tabs.len() {
                let at = self.root.join(&self.tabs[i].name);
                if self.tabs[i].edit.as_mut().is_some_and(|e| e.save(&at)) {
                    self.again(i, ctx);
                }
            }
        }
        self.saved()
    }

    pub fn saved(&self) -> bool {
        !self.tabs.iter().any(|t| t.edit.as_ref().is_some_and(Edit::changed))
    }

    /// there's a copy of everything over there now, and from here on that's the one that counts
    pub fn moved(&mut self, to: PathBuf) {
        self.root = to;
        for t in &mut self.tabs {
            t.stamp = changed(&self.root.join(&t.name));
        }
    }

    /// did another program change what's open? only looks once a second
    fn follow(&mut self, ctx: &egui::Context) {
        if !self.outside || self.looked.elapsed() < Duration::from_secs(1) {
            return;
        }
        self.looked = Instant::now();
        ctx.request_repaint_after(Duration::from_secs(1));
        for i in 0..self.tabs.len() {
            let t = &self.tabs[i];
            if t.stamp.is_some() && t.edit.as_ref().is_none_or(|e| !e.changed()) && !self.coming.iter().any(|c| c.0 == t.name) {
                let now = changed(&self.root.join(&t.name));
                if now.is_some() && now != t.stamp {
                    self.again(i, ctx);
                }
            }
        }
    }

    /// in a new tab. a big one takes seconds, so that's on a thread
    fn load(&mut self, name: String, total: u64, ctx: &egui::Context, read: impl FnOnce(&egui::Context) -> Doc + Send + 'static) {
        if self.tabs.len() >= TABS {
            self.save(ctx);
            // never one that couldn't be saved
            if let Some(i) = self.tabs.iter().position(|t| !t.edit.as_ref().is_some_and(Edit::changed)) {
                self.tabs.remove(i);
            }
        }
        self.tabs.push(Doc::empty(&name, total));
        self.on = self.tabs.len() - 1;
        let ((tx, rx), ctx) = (channel(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(read(&ctx));
            ctx.request_repaint();
        });
        self.coming.retain(|c| c.0 != name); // closed and opened again
        self.coming.push((name, rx));
        self.arrived(BLINK);
    }

    /// puts what's done reading where it belongs. nobody waits for one that got closed
    fn arrived(&mut self, wait: Duration) {
        let mut left = wait;
        for (name, rx) in std::mem::take(&mut self.coming).into_iter().rev() {
            let Some(t) = self.tabs.iter_mut().find(|t| t.name == name) else { continue };
            match rx.recv_timeout(std::mem::take(&mut left)) {
                Ok(mut d) => {
                    // still the same tab, so it stays where it was
                    d.raw = t.raw;
                    d.edit = t.edit.take();
                    if let Some(e) = &mut d.edit {
                        e.follow(&d.bytes);
                    }
                    *t = d;
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => self.coming.push((name, rx)),
                // the thread's gone without an answer
                Err(_) => (t.kind, t.model) = (Kind::Hex, Some(Err("something in it broke the viewer".into()))),
            }
        }
        self.coming.reverse();
    }

    pub fn log(&mut self, log: String, ctx: &egui::Context) {
        self.tabs.retain(|t| t.name != LOG);
        let n = log.len() as u64;
        self.load(LOG.into(), n, ctx, move |ctx| Doc::new(LOG, log.into_bytes(), n, ctx, &|_| None));
    }

    pub fn show(&mut self, ui: &mut Ui, l: Look) {
        self.arrived(Duration::ZERO);
        self.follow(ui.ctx());
        for i in 0..if self.held { 0 } else { self.tabs.len() } {
            let at = self.root.join(&self.tabs[i].name);
            if self.tabs[i].edit.as_mut().is_some_and(|e| e.tick(&at, ui.ctx())) {
                self.again(i, ui.ctx());
            }
        }
        let ctrl = |ui: &Ui, k| ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, k));
        if ctrl(ui, egui::Key::P) {
            self.search = true;
        }
        if ctrl(ui, egui::Key::S) {
            self.save(ui.ctx());
        }
        if ctrl(ui, egui::Key::W) && !self.tabs.is_empty() {
            self.shut(self.on, ui.ctx());
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::Tab)) && !self.tabs.is_empty() {
            self.on = (self.on + 1) % self.tabs.len();
        }
        let pane = |c| egui::Frame::new().fill(c).corner_radius(l.round(15));
        let wide = ui.available_width();
        egui::TopBottomPanel::bottom("about").exact_height(26.0).show_separator_line(false).frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(14, 0))).show_inside(ui, |ui| self.about(ui, l));
        egui::SidePanel::left("tree").resizable(true).default_width(290.0).width_range(170.0..=(wide * 0.5).max(180.0)).show_separator_line(false).frame(pane(l.card).inner_margin(egui::Margin { left: 8, right: 8, top: 8, bottom: 0 })).show_inside(ui, |ui| self.list(ui, l));
        egui::CentralPanel::default().frame(pane(l.code).outer_margin(egui::Margin { left: 8, ..Default::default() })).show_inside(ui, |ui| self.page(ui, l));
    }

    /// saves it first. it stays open when that doesn't work
    fn shut(&mut self, i: usize, ctx: &egui::Context) {
        self.save(ctx);
        if self.tabs[i].edit.as_ref().is_some_and(Edit::changed) {
            self.on = i;
        } else {
            self.close(i);
        }
    }

    fn close(&mut self, i: usize) {
        self.tabs.remove(i);
        if self.on > i || self.on == self.tabs.len() {
            self.on = self.on.saturating_sub(1);
        }
    }

    /// what's open, in one line at the bottom
    fn about(&mut self, ui: &mut Ui, l: Look) {
        let Some(t) = self.tabs.get(self.on) else {
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.label(l.text(&format!("{} file{}", self.all.len(), if self.all.len() == 1 { "" } else { "s" }), 12.0).color(l.dim)));
            return;
        };
        let has = |n: String| self.all.iter().any(|f| f.0 == n);
        let big = if t.total > t.bytes.len() as u64 && !matches!(t.kind, Kind::Coming) { format!("{}, this is the first {}", size(t.total), size(t.bytes.len() as u64)) } else { size(t.total) };
        let why = if let Some(Err(e)) = &t.model { e } else if !matches!(t.kind, Kind::Hex) || matches!((&t.model, t.raw), (Some(Ok(_)), false)) || t.sound.is_some() && !t.raw { "" } else if !t.name.ends_with(".dex") { "This isn't text, so these are its raw bytes" } else if has(format!("{}.txt", t.name)) { "The readable one is right next to it" } else { "Turn on readable code in settings to read this" };
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(l.text(&format!("{}  ·  {big}", t.kind()), 12.0).color(l.dim));
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                if self.unlocked(&t.name) && t.edit.is_none() {
                    let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                    l.icon(ui, r.center(), icon::UNLOCKED, 13.0, l.good);
                    ui.label(l.text("Was locked, opened and checked", 12.0).color(l.good));
                }
                ui.add(egui::Label::new(l.text(why, 12.0).color(l.dim)).truncate());
            });
        });
    }

    fn list(&mut self, ui: &mut Ui, l: Look) {
        let hint = format!("Find a file  {}", ui.ctx().format_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::P)));
        let r = search(ui, "file", &mut self.filter, &hint, l, ui.available_width());
        if std::mem::take(&mut self.search) {
            r.request_focus();
        }
        if r.changed() {
            self.refresh();
        }
        if r.lost_focus() && !self.filter.is_empty() {
            let (enter, esc) = ui.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
            if let (true, Some(f)) = (enter, self.rows.iter().find_map(|r| r.what.as_ref().ok().copied())) {
                self.open(f, ui.ctx());
            }
            if enter || esc {
                self.filter.clear();
                self.show_it = true;
                self.refresh();
            }
        }
        ui.add_space(6.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        if self.rows.is_empty() {
            ui.add_space(24.0);
            ui.vertical_centered(|ui| ui.label(l.text("No file with that name", 13.0).color(l.dim)));
            return;
        }
        let (mut click, high) = (None, 25.0);
        let row_of = self.tabs.get(self.on).and_then(|t| self.rows.iter().position(|r| r.what.as_ref().is_ok_and(|f| self.all[*f].0 == t.name)));
        let here = row_of.and_then(|i| around(&self.rows, i));
        let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]);
        if let Some(i) = self.go.take().and_then(|g| self.rows.iter().position(|r| r.what.as_ref().is_err_and(|p| is_row_of(p, &r.name, &g)))) {
            area = area.vertical_scroll_offset((i as f32 * high - ui.available_height() / 2.0).max(0.0));
        }
        if let (true, Some(i)) = (std::mem::take(&mut self.show_it), row_of) {
            area = area.vertical_scroll_offset((i as f32 * high - ui.available_height() / 2.0).max(0.0));
        }
        area.show_rows(ui, high, self.rows.len(), |ui, range| {
            for i in range {
                let row = &self.rows[i];
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), high), Sense::click());
                let on = row.what.as_ref().is_ok_and(|f| self.tabs.get(self.on).is_some_and(|t| t.name == self.all[*f].0));
                // goes under everything else, but how wide it is depends on the name
                let back = ui.painter().add(egui::Shape::Noop);
                let x = r.left() + 6.0 + row.deep as f32 * STEP;
                let mid = r.center().y;
                // a line down from the arrow of every folder it's in
                for k in 0..row.deep {
                    let mine = here.as_ref().is_some_and(|(rows, deep)| rows.contains(&i) && *deep == k);
                    ui.painter().vline(r.left() + 11.5 + k as f32 * STEP, r.y_range(), egui::Stroke::new(1.0_f32, mix(l.card, l.ink, if mine { 0.4 } else { 0.13 })));
                }
                let mut right = r.right() - 8.0;
                let mut hint = row.name.clone();
                let own = self.main.as_ref().filter(|m| row.what.as_ref().is_err_and(|p| is_row_of(p, &row.name, m)));
                let (pic, tint) = match &row.what {
                    Err(path) => {
                        let open = !self.filter.trim().is_empty() || self.open.contains(path);
                        l.icon(ui, pos2(x + 5.5, mid), if open { icon::DOWN } else { icon::RIGHT }, 11.0, l.dim);
                        if let Some(m) = own {
                            hint = format!("{m}\n{}", own_about(self.code));
                            let g = ui.painter().layout_no_wrap(own_name(self.code).into(), l.bold_font(11.0), l.accent_text());
                            let tag = Rect::from_min_max(pos2(right - g.size().x - 14.0, mid - 9.0), pos2(right, mid + 9.0));
                            ui.painter().rect_filled(tag, l.round(9), mix(l.card, l.accent, if l.dark { 0.3 } else { 0.12 }));
                            ui.painter().galley(tag.center() - g.size() / 2.0, g, l.ink);
                            right = tag.left() - 4.0;
                        }
                        (if open { icon::FOLDER_OPEN } else { icon::FOLDER }, if own.is_some() { l.accent_text() } else { l.dim })
                    }
                    Ok(f) => {
                        let (name, bytes) = &self.all[*f];
                        hint = format!("{name}\n{}", size(*bytes));
                        if self.unlocked(name) {
                            l.icon(ui, pos2(right - 6.0, mid), icon::UNLOCKED, 14.0, l.good);
                            hint += "\nthis one was locked";
                            right -= 20.0;
                        }
                        badge(name, l)
                    }
                };
                l.icon(ui, pos2(x + 21.0, mid), pic, 16.0, tint);
                let mut job = egui::text::LayoutJob::simple_singleline(row.name.clone(), l.font(13.5), l.ink);
                job.wrap = egui::text::TextWrapping::truncate_at_width((right - x - 38.0).max(10.0));
                let g = ui.fonts(|f| f.layout_job(job));
                if on || resp.hovered() || resp.has_focus() {
                    // just around the name
                    let name = Rect::from_x_y_ranges(x + 31.0..=x + 41.0 + g.size().x, r.shrink2(vec2(0.0, 1.5)).y_range());
                    ui.painter().set(back, egui::Shape::rect_filled(name, l.round(9), if on { mix(l.card, l.accent, if l.dark { 0.38 } else { 0.2 }) } else { l.high }));
                    l.ring(ui, name, &resp, l.round(9));
                }
                ui.painter().galley(pos2(x + 36.0, mid - g.size().y / 2.0), g, l.ink);
                resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, &row.name));
                if resp.on_hover_text(hint).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    click = Some(i);
                }
            }
        });
        match click.map(|i| self.rows[i].what.clone()) {
            Some(Ok(f)) => {
                self.open(f, ui.ctx());
                self.refresh();
            }
            Some(Err(path)) if self.filter.trim().is_empty() => {
                if !self.open.remove(&path) {
                    self.open.insert(path);
                }
                self.refresh();
            }
            _ => {}
        }
    }

    /// files most people came for
    fn good(&self) -> Vec<usize> {
        let good = |n: &str| {
            let last = n.rsplit('/').next().unwrap_or(n);
            match last {
                "dump.cs" => 0,
                _ if self.unlocked(n) => 1,
                // none of that is the game's
                _ if matches!(self.code, Code::Locked | Code::Unity) && (last.ends_with(".java") || last.ends_with(".dex.txt")) => 9,
                "AndroidManifest.xml" => 2,
                "MainActivity.java" | "MainApplication.java" => 3,
                "classes.dex.txt" => 4,
                _ if last.ends_with("Activity.java") && !last.contains('_') && !["/androidx/", "/android/", "/com/google/"].iter().any(|p| n.contains(p)) => 5,
                _ => 9,
            }
        };
        let mut best: Vec<(usize, usize, usize)> = self.all.iter().enumerate().map(|(i, f)| (good(&f.0), f.0.len(), i)).filter(|x| x.0 < 9).collect();
        best.sort();
        best.into_iter().take(5).map(|b| b.2).collect()
    }

    /// nothing's open yet
    fn start(&mut self, ui: &mut Ui, l: Look) {
        let (all, wide) = (ui.available_rect_before_wrap(), 420.0f32.min(ui.available_width() - 32.0));
        let high = (self.best.len() + self.main.is_some() as usize) as f32 * 44.0 + 120.0;
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_center_size(all.center(), vec2(wide, high))));
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.label(l.bold(if self.best.is_empty() && self.main.is_none() { "Pick a file on the left" } else { "Good places to start" }, 16.0));
        if self.code == Code::Locked {
            ui.label(l.text("The game's own code isn't in here, it's still locked", 13.0).color(l.dim));
        }
        ui.add_space(8.0);
        let mut click = None;
        for i in self.main.iter().map(|_| None).chain(self.best.iter().map(|i| Some(*i))) {
            // the folder comes first, with what it is as its name
            let name = i.map_or_else(|| self.main.as_ref().unwrap(), |i| &self.all[i].0);
            let (dir, last) = if i.is_none() { (&name[..], own_name(self.code)) } else { name.rsplit_once('/').unwrap_or(("", name)) };
            let (r, resp) = ui.allocate_exact_size(vec2(wide, 42.0), Sense::click());
            if resp.hovered() || resp.has_focus() {
                ui.painter().rect_filled(r, l.round(12), l.high);
            }
            l.ring(&ui, r, &resp, l.round(12));
            let (pic, c) = if i.is_none() { (icon::FOLDER_OPEN, l.accent_text()) } else { badge(name, l) };
            l.icon(&ui, pos2(r.left() + 20.0, r.center().y), pic, 20.0, c);
            let y = if dir.is_empty() { r.center().y } else { r.top() + 14.0 };
            ui.painter().text(pos2(r.left() + 40.0, y), egui::Align2::LEFT_CENTER, last, l.font(14.0), l.ink);
            let mut job = egui::text::LayoutJob::simple_singleline(dir.into(), l.font(12.0), l.dim);
            job.wrap = egui::text::TextWrapping::truncate_at_width(wide - 50.0);
            let g = ui.fonts(|f| f.layout_job(job));
            ui.painter().galley(pos2(r.left() + 40.0, r.top() + 23.0), g, l.dim);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                click = Some(i);
            }
        }
        ui.add_space(10.0);
        let key = |k| ui.ctx().format_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, k));
        let say = format!("{}  find a file     {}  find in a file     {}  close a tab", key(egui::Key::P), key(egui::Key::F), key(egui::Key::W));
        ui.label(l.text(&say, 12.5).color(l.dim));
        match click {
            Some(Some(i)) => {
                self.open(i, ui.ctx());
                self.show_it = true;
                self.refresh();
            }
            Some(None) => {
                let m = self.main.clone().unwrap();
                self.unfold(&m);
                // a folder with only one folder in it is the same row
                let mut at = m;
                while let Some(one) = only_folder(&self.tree, &at) {
                    at = one;
                }
                self.open.insert(at.clone());
                self.filter.clear();
                self.go = Some(at);
                self.refresh();
            }
            None => {}
        }
    }

    fn page(&mut self, ui: &mut Ui, l: Look) {
        if self.tabs.is_empty() {
            return self.start(ui, l);
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        let (mut close, high) = (None, 36.0);
        // a lot of them get smaller first, like in a browser. after that it scrolls, always to the one that's open
        let most = ((ui.available_width() - 6.0) / self.tabs.len() as f32 - 4.0).clamp(160.0, 260.0);
        let go = self.shown != self.on + 1;
        self.shown = self.on + 1;
        ui.style_mut().always_scroll_the_only_direction = true;
        egui::ScrollArea::horizontal().id_salt("tabs").auto_shrink([false, true]).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.add_space(6.0);
                for (i, t) in self.tabs.iter().enumerate() {
                    let on = i == self.on;
                    let mut job = egui::text::LayoutJob::simple_singleline(t.name.rsplit('/').next().unwrap_or("").into(), l.font(13.0), if on { l.ink } else { l.dim });
                    job.wrap = egui::text::TextWrapping::truncate_at_width(most - 70.0);
                    let g = ui.fonts(|f| f.layout_job(job));
                    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 70.0, high), Sense::click());
                    if on && go {
                        ui.scroll_to_rect(r, None);
                    }
                    let x = Rect::from_center_size(pos2(r.right() - 18.0, r.center().y), vec2(20.0, 20.0));
                    let shut = ui.interact(x, resp.id.with("close"), Sense::click()).on_hover_text("Close");
                    let over = resp.hovered() || resp.has_focus() || shut.hovered() || shut.has_focus();
                    if on || over {
                        ui.painter().rect_filled(r.shrink2(vec2(0.0, 4.0)).translate(vec2(0.0, 2.0)), l.round(9), if on { l.high } else { mix(l.code, l.high, 0.5) });
                    }
                    l.ring(ui, r.shrink(2.0), &resp, l.round(9));
                    let (pic, c) = badge(&t.name, l);
                    l.icon(ui, pos2(r.left() + 20.0, r.center().y), pic, 15.0, if on { c } else { l.dim });
                    ui.painter().galley(pos2(r.left() + 33.0, r.center().y - g.size().y / 2.0), g, l.ink);
                    if on || over {
                        if shut.hovered() || shut.has_focus() {
                            ui.painter().rect_filled(x, l.round(6), mix(l.high, l.ink, 0.15));
                        }
                        l.icon(ui, x.center(), icon::CLOSE, 12.0, l.dim);
                    }
                    shut.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Close {}", t.name)));
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, &t.name));
                    if shut.clicked() || resp.middle_clicked() {
                        close = Some(i);
                    } else if resp.on_hover_text(&t.name).clicked() {
                        self.on = i;
                        self.show_it = true;
                    }
                }
            });
        });
        if let Some(i) = close {
            self.shut(i, ui.ctx());
        }
        // only the one that's open makes noise
        for (_, t) in self.tabs.iter().enumerate().filter(|(i, _)| *i != self.on) {
            t.sound.iter().for_each(Sound::pause);
        }
        let Some(t) = self.tabs.get_mut(self.on) else { return };
        // broken ones only have their bytes to look at
        if let Some(why) = t.sound.as_mut().and_then(Sound::broken) {
            (t.sound, t.model) = (None, Some(Err(why)));
        }
        let song = t.sound.is_some();
        let solid = matches!(t.model, Some(Ok(_)));
        let editing = t.edit.is_some();
        let (picture, name) = (!editing && (matches!(t.kind, Kind::Image(_)) || (solid || song) && !t.raw), t.name.clone());
        egui::Frame::new().inner_margin(egui::Margin::symmetric(12, 0)).show(ui, |ui| ui.horizontal(|ui| {
            ui.set_height(38.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if editing {
                    if l.quiet(ui, "Done").clicked() && (self.save(ui.ctx()) || !self.tabs[self.on].edit.as_ref().unwrap().changed()) {
                        self.tabs[self.on].edit = None;
                    }
                    if let Some(e) = &self.tabs[self.on].edit {
                        let (say, ok) = e.say(self.held);
                        ui.add(egui::Label::new(l.text(&say, 12.5).color(if ok { l.good } else { l.bad })).truncate()).on_hover_text(&say);
                    }
                } else if name != LOG && !matches!(self.tabs[self.on].kind, Kind::Coming) {
                    self.edit(ui, l);
                }
                if (solid || song) && !editing {
                    let t = &mut self.tabs[self.on];
                    if l.quiet(ui, if t.raw && song { "Listen to it" } else if t.raw { "See it in 3d" } else { "See what's in the file" }).clicked() {
                        t.raw = !t.raw;
                    }
                }
                if name == LOG && l.quiet(ui, "Copy all").clicked() {
                    ui.ctx().copy_text(String::from_utf8_lossy(&self.tabs[self.on].bytes).into());
                }
                if !picture {
                    let ctrl = ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F));
                    let t = &mut self.tabs[self.on];
                    if !t.hits.is_empty() {
                        if l.small(ui, icon::DOWN, "The next one, enter does the same").clicked() {
                            t.find(&self.find);
                        }
                        if l.small(ui, icon::UP, "The one before, shift + enter does the same").clicked() {
                            t.back(&self.find);
                        }
                        let at = t.hits.partition_point(|h| t.hit.is_some_and(|x| *h <= x.0));
                        ui.label(l.text(&format!("{at} of {}", t.hits.len()), 12.5).color(l.dim));
                    } else if t.missed {
                        ui.label(l.text("Not in here", 12.5).color(l.bad));
                    }
                    let hint = format!("Find  {}", ui.ctx().format_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::F)));
                    let wide = 190.0f32.min(ui.available_width() - 8.0).max(80.0);
                    let r = search(ui, "text", &mut self.find, &hint, l, wide);
                    if ctrl {
                        r.request_focus();
                    }
                    if r.changed() {
                        t.typed(&self.find);
                    }
                    if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        if ui.input(|i| i.modifiers.shift) { t.back(&self.find) } else { t.find(&self.find) }
                        r.request_focus(); // enter again = the next one
                    }
                }
                // where it is. the front of a long one goes, the end says more. no room at all, then the tab has to do
                if ui.available_width() < 90.0 {
                    return;
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let mut parts: Vec<&str> = name.split('/').collect();
                    let long = |p: &[&str]| p.iter().map(|x| ui.painter().layout_no_wrap(x.to_string(), l.font(12.5), l.dim).size().x + 16.0).sum::<f32>();
                    let mut cut = false;
                    while parts.len() > 1 && long(&parts) + 24.0 > ui.available_width() {
                        parts.remove(0);
                        cut = true;
                    }
                    if cut {
                        parts.insert(0, "…");
                    }
                    let n = parts.len();
                    for (i, p) in parts.iter().enumerate() {
                        ui.add(egui::Label::new(l.text(p, 12.5).color(if i + 1 == n { l.ink } else { l.dim })).truncate());
                        if i + 1 < n {
                            let (r, _) = ui.allocate_exact_size(vec2(8.0, 12.0), Sense::hover());
                            l.icon(ui, r.center(), icon::RIGHT, 9.0, l.dim);
                        }
                    }
                });
            });
        }));
        let at = self.root.join(&name);
        if self.tabs[self.on].show(ui, l, &at) {
            self.again(self.on, ui.ctx());
        }
    }

    /// the button, and what it can be opened with
    fn edit(&mut self, ui: &mut Ui, l: Look) {
        let b = l.quiet(ui, "Edit");
        let t = &mut self.tabs[self.on];
        let can = edit::can(&t.bytes, t.bytes.len() as u64 == t.total && t.stamp.is_some());
        egui::Popup::menu(&b).show(|ui| {
            ui.set_width(250.0);
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.add_enabled_ui(can.is_ok(), |ui| if l.row(ui, "Built-in", false).clicked() {
                (t.edit, t.raw) = (Some(Edit::new(&t.bytes)), true);
                ui.close();
            });
            let note = |ui: &mut Ui, s: &str| ui.horizontal_wrapped(|ui| {
                ui.add_space(12.0);
                ui.label(l.text(s, 12.0).color(l.dim));
            });
            note(ui, can.err().unwrap_or("Right here, saves by itself"));
            let known = self.editors.get().map_or(&[][..], |e| e);
            if !known.is_empty() {
                ui.add_space(4.0);
                ui.separator();
                for e in known {
                    if l.row(ui, e.name, false).clicked() {
                        self.wants = Some((e.clone(), t.name.clone()));
                        ui.close();
                    }
                }
            }
            note(ui, if known.is_empty() { "Found no code editors on this computer" } else { "They open the folder where you saved it" });
        });
    }
}

fn changed(f: &std::path::Path) -> Option<SystemTime> {
    std::fs::metadata(f).ok()?.modified().ok()
}

/// a picture for what kind of file it is
fn badge(name: &str, l: Look) -> (char, Color32) {
    let (blue, cyan, violet, amber) = if l.dark {
        (Color32::from_rgb(0x7d, 0xb4, 0xff), Color32::from_rgb(0x6c, 0xcf, 0xe0), Color32::from_rgb(0xb0, 0xa6, 0xff), Color32::from_rgb(0xe3, 0xb0, 0x70))
    } else {
        (Color32::from_rgb(0x1a, 0x66, 0xd6), Color32::from_rgb(0x00, 0x7c, 0x91), Color32::from_rgb(0x5f, 0x4a, 0xd0), Color32::from_rgb(0xa0, 0x5f, 0x05))
    };
    match name.rsplit('.').next().unwrap_or("").to_lowercase().as_str() {
        "java" | "cs" | "kt" | "lua" | "js" | "gd" | "py" | "c" | "h" | "smali" => (icon::CODE, blue),
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg" | "ktx" => (icon::IMAGE, cyan),
        "ogg" | "mp3" | "wav" | "fsb" | "m4a" => (icon::SOUND, cyan),
        "so" | "dex" | "dll" => (icon::CHIP, violet),
        "obj" | "fbx" | "glb" | "gltf" | "stl" => (icon::CUBE, cyan),
        "dat" | "db" | "bin" | "pck" | "arsc" => (icon::DATA, amber),
        "json" | "xml" | "txt" | "md" | "log" | "html" | "cfg" | "yml" | "yaml" | "properties" => (icon::TEXT, l.dim),
        _ => (icon::FILE, l.dim),
    }
}

/// a text box to search in, with the icon that says so
fn search(ui: &mut Ui, id: &str, s: &mut String, hint: &str, l: Look, wide: f32) -> egui::Response {
    // buttons show up next to it while typing, without a name it'd be another box then and lose the cursor
    let r = ui.add(egui::TextEdit::singleline(s).id_salt(id).hint_text(RichText::new(hint).color(l.dim)).font(l.font(13.0)).background_color(l.high).margin(egui::Margin { left: 28, right: 8, top: 6, bottom: 6 }).desired_width(wide - 36.0));
    l.icon(ui, pos2(r.rect.left() + 15.0, r.rect.center().y), icon::FIND, 14.0, l.dim);
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tree_opens_and_closes() {
        let t = tree(["b.txt", "a/x.js", "a/deep/y.js"].into_iter().enumerate());
        let show = |open: Option<&HashSet<String>>| {
            let mut r = vec![];
            fill(&t, "", 0, open, &mut r);
            r.iter().map(|r| format!("{}{}", " ".repeat(r.deep), r.name)).collect::<Vec<_>>()
        };
        assert_eq!(show(Some(&HashSet::new())), ["a", "b.txt"]);
        assert_eq!(show(Some(&HashSet::from(["a".to_string()]))), ["a", " deep", " x.js", "b.txt"]);
        assert_eq!(show(None), ["a", " deep", "  y.js", " x.js", "b.txt"]);
        let mut r = vec![];
        fill(&tree(["bin/Data/Metadata/m.dat", "bin/Data/Metadata/n"].into_iter().enumerate()), "", 0, Some(&HashSet::from(["bin/Data/Metadata".to_string()])), &mut r);
        assert_eq!(r.iter().map(|r| &r.name[..]).collect::<Vec<_>>(), ["bin/Data/Metadata", "m.dat", "n"]);
        // a, deep, y.js, x.js, b.txt
        let mut r = vec![];
        fill(&t, "", 0, None, &mut r);
        assert_eq!((0..6).map(|i| around(&r, i)).collect::<Vec<_>>(), [None, Some((1..4, 0)), Some((2..3, 1)), Some((1..4, 0)), None, None]);
        assert_eq!([&b"  \tx"[..], b"  \n", b"", b"x"].map(indent), [Some(6), None, None, Some(0)]);
    }

    #[test]
    fn java_isnt_the_code_of_a_locked_game() {
        let all = ["source/java/com/unity3d/player/UnityPlayerActivity.java", "source/java/a/MainActivity.java", "AndroidManifest.xml", "classes.dex.txt", "assets/open.json"];
        let best = |code| {
            let v = Viewer::new("nowhere".into(), all.map(|n| (n.into(), 1)).into(), &["assets/open.json".into()], code, &egui::Context::default());
            v.best.iter().map(|i| all[*i]).collect::<Vec<_>>()
        };
        assert_eq!(best(Code::Unity).len(), 2);
        assert_eq!(best(Code::Locked), ["assets/open.json", "AndroidManifest.xml"]);
        assert_eq!(best(Code::Java).len(), 5);
    }

    #[test]
    fn finds_the_apps_own_code() {
        let own = |names: &[&str], code, manifest: &str| own_code(&names.iter().map(|n| (n.to_string(), 1)).collect::<Vec<_>>(), code, &|_| Some(manifest.into()));
        let java = ["AndroidManifest.xml", "source/java/a/b/c/R.java", "source/java/a/b/c/BuildConfig.java", "source/java/a/b/cd/X.java", "source/java/a/b/c/ui/Main.java"];
        let m = "<?xml?>\n<manifest xmlns:android=\"x\"\n    package=\"a.b.c\">\n<application package=\"no\"/>";
        assert_eq!(own(&java, Code::Java, m).as_deref(), Some("source/java/a/b/c"));
        assert_eq!(own(&java[..4], Code::Java, m), None);
        for m in ["", "<manifest >", "<manifest package=\"a..b\">", "<manifest package=\"../a\">", "<manifest package=\"\">", "<manifest a=\"1\"> package=\"a.b.c\""] {
            assert_eq!(own(&java, Code::Java, m), None, "{m}");
        }
        // the id of an app can be something else than where its code is. then the screen that opens first says it
        let app = |id: &str, rest: &str| format!("<manifest package=\"{id}\">\n<application\n    android:icon=\"@x\"\n    android:name=\"com.foo.app.App\">\n<activity android:name=\"com.lib.Ad\">\n<meta-data android:name=\"x\" /></activity>{rest}</application>");
        let first = |name: &str| format!("<activity\n    android:name=\"{name}\">\n<intent-filter><category android:name=\"android.intent.category.LAUNCHER\" /></intent-filter></activity>");
        let java = ["AndroidManifest.xml", "source/java/a/b/c/R.java", "source/java/a/b/c/BuildConfig.java", "source/java/com/foo/app/ui/Main.java", "source/java/com/foo/app/App.java", "source/java/com/lib/Ad.java", "source/java/com/google/x/Main.java", "source/java/a/a.java", "source/java/a/b/c/ui/R.java"];
        assert_eq!(own(&java, Code::Java, &app("a.b.c", &first("com.foo.app.ui.Main"))).as_deref(), Some("source/java/com/foo/app"));
        assert_eq!(own(&java, Code::Java, &app("a.b.c", &first("com.foo.app.ui.Main").replace("com.foo.app.App", "x.App"))).as_deref(), Some("source/java/com/foo/app"));
        assert_eq!(own(&java, Code::Java, &app("com.foo.app.debug", &first("com.foo.app.ui.Main$In"))).as_deref(), Some("source/java/com/foo/app"));
        // only the icon has another name
        let alias = "<activity-alias android:name=\"a.b.c.Icon\" android:targetActivity=\"com.foo.app.ui.Main\"><category android:name=\"android.intent.category.LAUNCHER\"/></activity-alias>";
        assert_eq!(own(&java, Code::Java, &app("a.b.c", alias)).as_deref(), Some("source/java/com/foo/app"));
        // somebody else's screen, one that isn't there, two that don't agree, no screen at all
        for rest in [first("com.google.x.Main"), first("com.foo.app.ui.Gone"), first(".Main"), first("a.a"), first("..a"), first("com.foo.app.ui.Main") + &first("com.lib.Ad"), String::new()] {
            assert_eq!(own(&java, Code::Java, &app("a.b.c", &rest)), None, "{rest}");
        }
        // java is never the code of a game
        for c in [Code::Unity, Code::Locked, Code::Other] {
            assert_eq!(own(&java, c, m), None);
        }
        let cs = ["source/csharp/Assembly-CSharp/Player.cs", "source/csharp/Plugins/A/B.cs", "source/java/a/b/c/ui/Main.java"];
        assert_eq!(own(&cs, Code::Unity, m).as_deref(), Some("source/csharp/Assembly-CSharp"));
        assert_eq!(own(&cs[1..], Code::Unity, m).as_deref(), Some("source/csharp/Plugins"));
        assert_eq!(own(&["source/csharp/A/1.cs", "source/csharp/B/1.cs"], Code::Unity, m).as_deref(), Some("source/csharp"));
        // which row that is, when some folders are in one
        assert!(is_row_of("source/csharp/A", "source/csharp/A", "source/csharp") && is_row_of("source/csharp/A", "A", "source/csharp/A") && is_row_of("s/A/B", "A/B", "s/A"));
        assert!(!is_row_of("s/A/B", "B", "s/A") && !is_row_of("s/A", "A", "s/A/B") && !is_row_of("s/AB", "AB", "s/A"));
    }

    #[test]
    fn a_slow_file_gets_its_tab_later() {
        let d = std::env::temp_dir().join(format!("unmeta-test-{}-viewer", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("a.txt"), "hello").unwrap();
        let ctx = egui::Context::default();
        let mut v = Viewer::new(d.clone(), vec![("a.txt".into(), 5), ("gone.txt".into(), 5)], &[], Code::Other, &ctx);
        v.open(0, &ctx);
        v.open(1, &ctx);
        let (tx, rx) = channel::<()>();
        v.load("slow".into(), 9, &ctx, move |ctx| {
            let _ = rx.recv();
            Doc::new("slow", b"done".to_vec(), 4, ctx, &|_| None)
        });
        assert!(matches!(v.tabs[2].kind, Kind::Coming) && v.on == 2);
        v.load("bad".into(), 9, &ctx, |_| panic!("this one's on purpose"));
        while v.coming.len() > 1 {
            v.arrived(Duration::from_millis(20));
        }
        assert_eq!(v.tabs[0].bytes, b"hello");
        assert!(v.tabs[1].bytes.starts_with(b"couldn't open it"));
        assert!(matches!(v.tabs[2].kind, Kind::Coming));
        assert!(matches!(v.tabs[3].model, Some(Err(_))));
        // the ones around it can move or go away in the meantime
        v.close(0);
        drop(tx);
        v.arrived(Duration::from_secs(5));
        assert_eq!(v.tabs[1].bytes, b"done");
        assert!(v.coming.is_empty() && v.tabs.len() == 3);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn what_got_typed_ends_up_in_the_right_folder() {
        let d = std::env::temp_dir().join(format!("unmeta-test-{}-typed", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let (ours, theirs) = (d.join("ours"), d.join("theirs"));
        let names: Vec<String> = (0..TABS + 1).map(|i| format!("{i}.txt")).collect();
        for at in [&ours, &theirs] {
            std::fs::create_dir_all(at).unwrap();
            names.iter().for_each(|n| std::fs::write(at.join(n), "old").unwrap());
        }
        let ctx = egui::Context::default();
        let mut v = Viewer::new(ours.clone(), names.iter().map(|n| (n.clone(), 3)).collect(), &[], Code::Other, &ctx);
        let wait = |v: &mut Viewer| while !v.coming.is_empty() { v.arrived(Duration::from_millis(20)) };
        let start = |v: &mut Viewer, i: usize, s: &str| {
            let mut e = Edit::new(&v.tabs[i].bytes);
            edit::typed(&mut e, s);
            v.tabs[i].edit = Some(e);
        };
        let says = |at: &PathBuf, n: &str| std::fs::read_to_string(at.join(n)).unwrap();
        v.open(0, &ctx);
        wait(&mut v);
        start(&mut v, 0, "longer");
        assert!(!v.saved() && v.save(&ctx) && v.saved() && says(&ours, "0.txt") == "longer");
        wait(&mut v);
        // the rest of the viewer knows too: how big it is, and it's still being edited
        assert!(v.tabs[0].bytes == b"longer" && v.all[0].1 == 6 && v.tabs[0].edit.is_some());
        std::fs::write(theirs.join("0.txt"), "longer").unwrap(); // what the copying did
        v.held = true;
        start(&mut v, 0, "while it copied");
        assert!(!v.save(&ctx) && says(&ours, "0.txt") == "longer");
        v.held = false;
        v.moved(theirs.clone());
        assert!(v.save(&ctx) && says(&theirs, "0.txt") == "while it copied" && says(&ours, "0.txt") == "longer");
        wait(&mut v);
        // one more than fit: the oldest goes, but what was typed in it is in the file
        start(&mut v, 0, "the last words");
        (1..=TABS).for_each(|i| v.open(i, &ctx));
        assert!(v.tabs.len() == TABS && v.tabs[0].name == "1.txt" && says(&theirs, "0.txt") == "the last words");
        wait(&mut v);
        // one that can't be saved never goes
        start(&mut v, 0, "mine");
        std::fs::write(theirs.join("1.txt"), "somebody else").unwrap();
        v.shut(0, &ctx);
        v.open(0, &ctx);
        assert!(v.tabs.len() == TABS && v.tabs[0].name == "1.txt" && !v.saved() && says(&theirs, "1.txt") == "somebody else");
        // another program changed one that's only open
        wait(&mut v);
        v.outside = true;
        let i = v.tabs.iter().position(|t| t.name == "3.txt").unwrap();
        std::thread::sleep(Duration::from_millis(1100));
        std::fs::write(theirs.join("3.txt"), "from outside").unwrap();
        v.follow(&ctx);
        wait(&mut v);
        assert_eq!(v.tabs[i].bytes, b"from outside");
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn long_lines_get_cut_between_letters() {
        assert_eq!(rows_of(b"ab\n\nc").unwrap().0, [(0, 1), (3, 2), (4, 3)]);
        assert_eq!(rows_of(b"").unwrap().0, [(0, 1)]);
        assert!(rows_of(b"dex\n035\0").is_none());
        let s = "x".to_string() + &"é".repeat(1000) + "\nend";
        let rows = rows_of(s.as_bytes()).unwrap().0;
        assert!(rows.iter().all(|r| s.is_char_boundary(r.0)));
        assert_eq!(rows.iter().filter(|r| r.1 > 0).map(|r| r.1).collect::<Vec<_>>(), [1, 2]);
        // broken text that never has a good place to cut still ends
        let mut b = vec![b'a'; 70000];
        b.extend([0x80; 5000]);
        assert_eq!(rows_of(&b).unwrap().0.last().unwrap().0 / CUT, 75000 / CUT - 1);
    }

    #[test]
    fn colors() {
        let p = |s: &str, e: &str| {
            let mut from = 0;
            paint(s, e).into_iter().map(|(to, i)| (s[std::mem::replace(&mut from, to)..to].to_string(), i)).filter(|x| x.1 != Ink::Plain).collect::<Vec<_>>()
        };
        let is = |s: &str, i: Ink| (s.to_string(), i);
        assert_eq!(p("public x = \"a // b\"; // 0x10", "cs"), [is("public", Ink::Word), is("\"a // b\"", Ink::Text), is("// 0x10", Ink::Note)]);
        assert_eq!(p("local n = 0x1f -- hi", "lua"), [is("local", Ink::Word), is("0x1f", Ink::Number), is("-- hi", Ink::Note)]);
        assert_eq!(p("filled-new-array v0", "txt"), []);
        // never ends in the middle of a letter
        for s in ["\"\\é", "'é", "é\"", "\"\\", "`\\ü`x"] {
            assert_eq!(paint(s, "js").last().unwrap().0, s.len());
        }
    }

    #[test]
    fn finds_the_next_one_and_starts_over() {
        let b = b"Foo bar foo";
        assert_eq!(find(b, "foo", 0), Some(0));
        assert_eq!(find(b, "foo", 1), Some(8));
        assert_eq!(find(b, "foo", 9), Some(0));
        assert_eq!((find(b, "nope", 0), find(b, "", 0), find(b"", "a", 1)), (None, None, None));
    }

    #[test]
    fn files_that_belong_to_another_one() {
        let all: Vec<(String, u64)> = ["u/models/a.obj", "u/models/a.mtl", "u/pictures/b c.png", "u/pictures/x.png", "v/x.png"].map(|n| (n.into(), 1)).to_vec();
        let get = |to: &str| beside(&all, "u/models/a.obj", to);
        assert_eq!([get("a.mtl"), get("../pictures/b c.png"), get("../pictures/x.png"), get("..\\pictures\\x.png")], [Some(1), Some(2), Some(3), Some(3)]);
        assert_eq!([get("C:\\art\\B C.PNG"), get("/art/x.png"), get("x.png"), get("../../../../etc/passwd"), get(""), get("..")], [Some(2), None, None, None, None, None]);
    }

    #[test]
    fn hex_rows() {
        assert_eq!(hex(b"0123456789abcdefXY\0", 1), format!("58 59 00 {}  XY.", "   ".repeat(13)));
    }
}
