//! the files that came out, like a code editor: a tree on the left, open files in tabs on the right. only for reading
use crate::engine::size;
use crate::look::{mix, Look};
use crate::model::{Beside, Model};
use eframe::egui::{self, pos2, vec2, Align, Color32, CornerRadius, FontId, Layout, Rect, RichText, Sense, Ui};
use std::collections::{BTreeMap, HashSet};
use std::io::Read;
use std::path::PathBuf;

/// more than this of one file doesn't get loaded
const MOST: u64 = 64 << 20;
/// longer lines get cut into pieces this big. minified js is one line of a megabyte, drawing that takes forever
const CUT: usize = 300;
const TABS: usize = 12;
const LINE: f32 = 18.0;

pub struct Viewer {
    root: PathBuf,
    all: Vec<(String, u64)>,
    /// the ones that were locked
    got: HashSet<String>,
    tree: Dir,
    open: HashSet<String>,
    filter: String,
    rows: Vec<Row>,
    tabs: Vec<Doc>,
    on: usize,
    find: String,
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
    /// what's in the file instead of the model
    raw: bool,
    /// a match, and the row to scroll to because of it
    hit: Option<(usize, usize)>,
    jump: Option<usize>,
    missed: bool,
}

enum Kind {
    /// where every row starts and its line number, 0 = still the line from before. and how many letters the longest has
    Text(Vec<(usize, usize)>, usize),
    Hex,
    Image(egui::TextureHandle),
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
            if b[from].is_ascii_digit() { Ink::Number } else if WORDS.contains(&format!(" {} ", &s[from..i])) { Ink::Word } else { Ink::Plain }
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

impl Doc {
    fn new(name: &str, bytes: Vec<u8>, total: u64, ctx: &egui::Context, beside: Beside) -> Doc {
        // width and height come first in a png. a tiny file can claim to be huge
        let small = |at: usize| bytes.get(at..at + 4).is_some_and(|b| u32::from_be_bytes(b.try_into().unwrap()) <= 4096);
        let image = (bytes.starts_with(b"\x89PNG\r\n\x1a\n") && small(16) && small(20)).then(|| eframe::icon_data::from_png_bytes(&bytes).ok()).flatten();
        let kind = match (image, rows_of(&bytes)) {
            (Some(i), _) => Kind::Image(ctx.load_texture(name, egui::ColorImage::from_rgba_unmultiplied([i.width as usize, i.height as usize], &i.rgba), egui::TextureOptions::LINEAR)),
            (_, Some((rows, wide))) => Kind::Text(rows, wide),
            _ => Kind::Hex,
        };
        let model = Model::new(name, &bytes, bytes.len() as u64 == total, beside);
        Doc { name: name.into(), bytes, total, kind, model, raw: false, hit: None, jump: None, missed: false }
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

    fn show(&mut self, ui: &mut Ui, l: Look) {
        if let (Some(Ok(m)), false) = (&mut self.model, self.raw) {
            return m.show(ui, l);
        }
        if let Kind::Image(t) = &self.kind {
            ui.centered_and_justified(|ui| ui.add(egui::Image::new((t.id(), t.size_vec2())).shrink_to_fit()));
            return;
        }
        let font = FontId::monospace(13.0);
        let letter = ui.fonts(|f| f.glyph_width(&font, '0'));
        let (n, wide, lines) = match &self.kind {
            Kind::Text(rows, wide) => (rows.len(), *wide, rows.len()),
            _ => (self.bytes.len().div_ceil(16), 66, self.bytes.len()),
        };
        let digits = if matches!(self.kind, Kind::Hex) { 8 } else { lines.to_string().len().max(3) };
        let left = digits as f32 * letter + 26.0;
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        let mut area = egui::ScrollArea::both().id_salt(&self.name).auto_shrink([false, false]);
        if let Some(row) = self.jump.take() {
            area = area.vertical_scroll_offset((row as f32 * LINE - ui.available_height() / 2.0).max(0.0));
        }
        let ext = self.name.rsplit('.').next().unwrap_or("").to_lowercase();
        let color = |i: Ink| match i {
            Ink::Plain => l.ink,
            Ink::Word => l.accent_text(),
            Ink::Text => if l.dark { Color32::from_rgb(0x9c, 0xd0, 0x8f) } else { Color32::from_rgb(0x2b, 0x73, 0x2f) },
            Ink::Number => if l.dark { Color32::from_rgb(0xe8, 0xb0, 0x6c) } else { Color32::from_rgb(0x9a, 0x55, 0x00) },
            Ink::Note => l.dim,
        };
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
                            let p = paint(&s, &ext);
                            (if line == 0 { String::new() } else { line.to_string() }, at, s, p)
                        }
                        _ => {
                            let s = hex(&self.bytes, row);
                            let p = vec![(50, Ink::Plain), (s.len(), Ink::Note)];
                            (format!("{:08x}", row * 16), row * 16, s, p)
                        }
                    };
                    if self.hit.is_some_and(|h| self.row_at(h.0) == row) {
                        ui.painter().rect_filled(Rect::from_min_max(pos2(r.left(), r.top()), pos2(ui.clip_rect().right(), r.bottom())), 0.0, mix(l.card, l.accent, 0.22));
                    }
                    if let Kind::Text(rows, _) = &self.kind {
                        // an empty line goes with the next one that isn't, or there'd be holes in it. a cut one has no start to look at
                        let next = (row..rows.len().min(row + 20)).find_map(|k| indent(&self.bytes[rows[k].0..rows.get(k + 1).map_or(self.bytes.len(), |r| r.0)])).unwrap_or(0);
                        for k in 0..if rows[row].1 == 0 { 0 } else { next.min(CUT).div_ceil(4) } {
                            ui.painter().vline(r.right() + k as f32 * 4.0 * letter + 0.5, r.y_range(), egui::Stroke::new(1.0_f32, mix(l.card, l.ink, 0.12)));
                        }
                    }
                    ui.painter().text(pos2(r.right() - 16.0, r.center().y), egui::Align2::RIGHT_CENTER, number, font.clone(), mix(l.card, l.dim, 0.7));
                    let mut job = egui::text::LayoutJob::default();
                    let mut from = 0;
                    for (to, ink) in paint {
                        let mut f = egui::TextFormat::simple(font.clone(), color(ink));
                        // only when the letters are where the bytes are, a broken one takes more room than it did in the file
                        if let (Kind::Text(..), Some((a, b)), false) = (&self.kind, self.hit, text.contains('\u{fffd}')) {
                            let cut = |x: usize| x.saturating_sub(start).clamp(from, to);
                            let (a, b) = (cut(a), cut(b));
                            if a < b && text.is_char_boundary(a) && text.is_char_boundary(b) {
                                job.append(&text[from..a], 0.0, f.clone());
                                job.append(&text[a..b], 0.0, egui::TextFormat { background: mix(l.card, l.accent, 0.6), ..f.clone() });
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
    pub fn new(root: PathBuf, all: &[(String, u64)], got: &[String], ctx: &egui::Context) -> Viewer {
        // "global-metadata.dat v31" is just the file
        let got: HashSet<String> = got.iter().map(|g| if g.starts_with("global-metadata.dat v") { "global-metadata.dat".into() } else { g.clone() }).collect();
        let mut v = Viewer { root, all: all.to_vec(), got, tree: tree(all.iter().enumerate().map(|(i, f)| (i, &f.0[..]))), open: HashSet::new(), filter: String::new(), rows: vec![], tabs: vec![], on: 0, find: String::new() };
        // start with something worth looking at
        let first = v.all.iter().position(|f| f.0 == "dump.cs").or_else(|| v.all.iter().position(|f| v.unlocked(&f.0)));
        if let Some(i) = first {
            for (at, _) in v.all[i].0.match_indices('/') {
                v.open.insert(v.all[i].0[..at].into());
            }
            v.open(i, ctx);
        }
        v.refresh();
        v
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

    /// a file that another one talks about. only ones that came out of the app, whatever the name says
    fn beside(&self, from: &str, to: &str) -> Option<Vec<u8>> {
        let i = beside(&self.all, from, to)?;
        let mut b = vec![];
        std::fs::File::open(self.root.join(&self.all[i].0)).ok()?.take(MOST).read_to_end(&mut b).ok()?;
        (b.len() as u64 == self.all[i].1).then_some(b)
    }

    fn open(&mut self, i: usize, ctx: &egui::Context) {
        let (name, total) = &self.all[i];
        if let Some(on) = self.tabs.iter().position(|t| t.name == *name) {
            self.on = on;
            return;
        }
        let mut b = vec![];
        let read = std::fs::File::open(self.root.join(name)).and_then(|f| f.take(MOST).read_to_end(&mut b));
        let doc = match read {
            Ok(_) => Doc::new(name, b, *total, ctx, &|to| self.beside(name, to)),
            Err(e) => Doc::new(name, format!("couldn't open it: {e}").into_bytes(), 0, ctx, &|_| None),
        };
        self.add(doc);
    }

    fn add(&mut self, d: Doc) {
        if self.tabs.len() == TABS {
            self.tabs.remove(0);
        }
        self.tabs.push(d);
        self.on = self.tabs.len() - 1;
    }

    pub fn log(&mut self, log: &str, ctx: &egui::Context) {
        self.tabs.retain(|t| t.name != "unmeta.log");
        self.add(Doc::new("unmeta.log", log.as_bytes().to_vec(), log.len() as u64, ctx, &|_| None));
    }

    pub fn show(&mut self, ui: &mut Ui, l: Look) {
        let round = |c| egui::Frame::new().fill(c).corner_radius(20.0);
        let wide = ui.available_width();
        egui::SidePanel::left("tree").resizable(true).default_width(230.0).width_range(150.0..=(wide * 0.5).max(160.0)).show_separator_line(false).frame(round(l.card).inner_margin(egui::Margin::same(8))).show_inside(ui, |ui| self.list(ui, l));
        egui::CentralPanel::default().frame(round(l.card).outer_margin(egui::Margin { left: 8, ..Default::default() }).inner_margin(egui::Margin::same(8))).show_inside(ui, |ui| self.page(ui, l));
    }

    fn list(&mut self, ui: &mut Ui, l: Look) {
        let r = ui.add(field(&mut self.filter, "Find a file", l).desired_width(f32::INFINITY));
        if r.changed() {
            self.refresh();
        }
        ui.add_space(6.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        let (mut click, high) = (None, 26.0);
        let here = self.tabs.get(self.on).and_then(|t| self.rows.iter().position(|r| r.what.as_ref().is_ok_and(|f| self.all[*f].0 == t.name)));
        let here = here.and_then(|i| around(&self.rows, i));
        egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, high, self.rows.len(), |ui, range| {
            for i in range {
                let row = &self.rows[i];
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), high), Sense::click());
                let on = row.what.as_ref().is_ok_and(|f| self.tabs.get(self.on).is_some_and(|t| t.name == self.all[*f].0));
                // goes under everything else, but how wide it is depends on the name
                let back = ui.painter().add(egui::Shape::Noop);
                let x = r.left() + 8.0 + row.deep as f32 * 14.0;
                let mid = r.center().y;
                // a line down from the arrow of every folder it's in
                for k in 0..row.deep {
                    let mine = here.as_ref().is_some_and(|(rows, deep)| rows.contains(&i) && *deep == k);
                    ui.painter().vline(r.left() + 12.0 + k as f32 * 14.0, r.y_range(), egui::Stroke::new(1.0_f32, mix(l.card, l.ink, if mine { 0.45 } else { 0.16 })));
                }
                let mut right = r.right() - 8.0;
                let mut hint = row.name.clone();
                match &row.what {
                    Err(path) => {
                        // a small arrow, down when it's open
                        let open = !self.filter.trim().is_empty() || self.open.contains(path);
                        let p = if open { [vec2(-3.5, -2.0), vec2(0.0, 2.0), vec2(3.5, -2.0)] } else { [vec2(-2.0, -3.5), vec2(2.0, 0.0), vec2(-2.0, 3.5)] };
                        ui.painter().line(p.iter().map(|v| pos2(x + 4.0, mid) + *v).collect(), egui::Stroke::new(1.5_f32, l.dim));
                    }
                    Ok(f) => {
                        let (name, bytes) = &self.all[*f];
                        hint = format!("{name}\n{}", size(*bytes));
                        if self.unlocked(name) {
                            ui.painter().circle_filled(pos2(right - 3.0, mid), 3.5, l.accent_text());
                            hint += "\nthis one was locked";
                            right -= 14.0;
                        }
                    }
                }
                let mut job = egui::text::LayoutJob::simple_singleline(row.name.clone(), l.font(14.0), l.ink);
                job.wrap = egui::text::TextWrapping::truncate_at_width((right - x - 16.0).max(10.0));
                let g = ui.fonts(|f| f.layout_job(job));
                if on || resp.hovered() || resp.has_focus() {
                    // just around the name, a folder's arrow counts too
                    let from = if row.what.is_ok() { x + 8.0 } else { x - 5.0 };
                    let name = Rect::from_x_y_ranges(from..=x + 24.0 + g.size().x, r.y_range());
                    ui.painter().set(back, egui::Shape::rect_filled(name, CornerRadius::same(12), if on { mix(l.card, l.accent, 0.3) } else { l.high }));
                }
                ui.painter().galley(pos2(x + 16.0, mid - g.size().y / 2.0), g, l.ink);
                resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, &row.name));
                if resp.on_hover_text(hint).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    click = Some(i);
                }
            }
        });
        if self.rows.is_empty() {
            ui.label(l.text("Nothing with that name", 14.0).color(l.dim));
        }
        match click.map(|i| self.rows[i].what.clone()) {
            Some(Ok(f)) => self.open(f, ui.ctx()),
            Some(Err(path)) if self.filter.trim().is_empty() => {
                if !self.open.remove(&path) {
                    self.open.insert(path);
                }
                self.refresh();
            }
            _ => {}
        }
    }

    fn page(&mut self, ui: &mut Ui, l: Look) {
        if self.tabs.is_empty() {
            ui.centered_and_justified(|ui| ui.label(l.text("Pick a file on the left", 16.0).color(l.dim)));
            return;
        }
        let mut close = None;
        egui::ScrollArea::horizontal().id_salt("tabs").auto_shrink([false, true]).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (i, t) in self.tabs.iter().enumerate() {
                    let on = i == self.on;
                    let g = ui.painter().layout_no_wrap(t.name.rsplit('/').next().unwrap_or("").into(), l.font(14.0), if on { l.ink } else { l.dim });
                    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 44.0, 32.0), Sense::click());
                    let x = Rect::from_center_size(pos2(r.right() - 17.0, r.center().y), vec2(20.0, 20.0));
                    let shut = ui.interact(x, resp.id.with("close"), Sense::click()).on_hover_text("Close");
                    if on || resp.hovered() || resp.has_focus() {
                        ui.painter().rect_filled(r, CornerRadius::same(12), if on { l.high } else { mix(l.card, l.high, 0.5) });
                    }
                    if shut.hovered() || shut.has_focus() {
                        ui.painter().rect_filled(x, CornerRadius::same(8), mix(l.high, l.ink, 0.15));
                    }
                    ui.painter().galley(pos2(r.left() + 14.0, r.center().y - g.size().y / 2.0), g, l.ink);
                    for d in [vec2(3.5, 3.5), vec2(3.5, -3.5)] {
                        ui.painter().line_segment([x.center() - d, x.center() + d], egui::Stroke::new(1.4_f32, l.dim));
                    }
                    shut.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Close {}", t.name)));
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, &t.name));
                    if shut.clicked() || resp.middle_clicked() {
                        close = Some(i);
                    } else if resp.on_hover_text(&t.name).clicked() {
                        self.on = i;
                    }
                }
            });
        });
        if let Some(i) = close {
            self.tabs.remove(i);
            if self.on > i || self.on == self.tabs.len() {
                self.on = self.on.saturating_sub(1);
            }
        }
        let has = |n: String| self.all.iter().any(|f| f.0 == n);
        let Some(t) = self.tabs.get(self.on) else { return };
        // what it is, and why it's not readable if it isn't
        let mut about = if t.total > t.bytes.len() as u64 { format!("{}, this is the first {}", size(t.total), size(t.bytes.len() as u64)) } else { size(t.total) };
        let solid = matches!(t.model, Some(Ok(_)));
        match &t.model {
            Some(Ok(m)) => about += &format!(", {}", m.about()),
            Some(Err(e)) => about += &format!(", {e}"),
            _ => {}
        }
        if matches!(t.kind, Kind::Hex) && !solid {
            about += if !t.name.ends_with(".dex") { ", not text so it's raw bytes" } else if has(format!("{}.txt", t.name)) { ", the readable one is right next to it" } else { ", turn on readable code in settings to read this" };
        }
        let picture = matches!(t.kind, Kind::Image(_)) || solid && !t.raw;
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.set_height(30.0);
            ui.add_space(8.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if solid {
                    let t = &mut self.tabs[self.on];
                    if l.quiet(ui, if t.raw { "See it in 3d" } else { "See what's in the file" }).clicked() {
                        t.raw = !t.raw;
                    }
                }
                if !picture {
                    let ctrl = ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F));
                    let r = ui.add(field(&mut self.find, "Find in here", l).desired_width(150.0));
                    if ctrl {
                        r.request_focus();
                    }
                    let t = &mut self.tabs[self.on];
                    if r.changed() {
                        (t.hit, t.missed) = (None, false);
                    }
                    if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        t.find(&self.find);
                        r.request_focus(); // enter again = the next one
                    }
                    if t.missed {
                        ui.label(l.text("Not in here", 13.0).color(l.dim));
                    }
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(egui::Label::new(l.text(&about, 13.0).color(l.dim)).truncate()));
            });
        });
        ui.add_space(4.0);
        self.tabs[self.on].show(ui, l);
    }
}

fn field<'a>(s: &'a mut String, hint: &str, l: Look) -> egui::TextEdit<'a> {
    egui::TextEdit::singleline(s).hint_text(RichText::new(hint).color(l.dim)).font(l.font(14.0)).background_color(l.high).margin(egui::Margin::symmetric(12, 6)).frame(true)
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
