//! what every page looks like. nothing in here changes anything, besides what's under the mouse
use super::grid::{clean, cut, cut_front, mix, wide, wrap, Color, Grid, Style};
use super::logo::{self, blue, Size};
use super::{Act, App, Go, Page, GO, LIMIT, MINUTES, OUT};
use super::grid::Depth;
use crate::progress::{size, State};
use crossterm::event::KeyCode;

const PLAIN: Style = Style::fg(Color::None);

/// they come as sentences, in here everything's lowercase
pub fn low(s: &str) -> String {
    let mut out = String::new();
    let mut start = true;
    for (i, c) in s.char_indices() {
        // Unity and Godot are names, they stay
        if start && !["Unity", "Godot"].iter().any(|n| s[i..].starts_with(n)) { out.extend(c.to_lowercase()) } else { out.push(c) }
        start = c == ' ' && out.ends_with(". ");
    }
    out.trim_end_matches('.').into()
}

/// how dark a square is that took this long. 0.05 seconds or less is the lightest, a minute the darkest
fn hard(secs: f32) -> f32 {
    ((secs.max(1e-3) / 0.05).ln() / (60.0f32 / 0.05).ln()).clamp(0.0, 1.0)
}

fn clock(secs: u64) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

/// for every kind of word in code. rough, but it's the same for every language
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ink {
    Note,
    Text,
    Number,
    Word,
    Plain,
}

const WORDS: &str = " abstract and as async await base bool boolean break byte case catch char class const continue def default do double elif else elseif end enum export extends extern false final \
    finally float for foreach from func function goto if implements import in instanceof int interface internal is let local long namespace native new nil not null object operator or out override \
    package private protected public readonly ref repeat return sbyte sealed self short signal static string struct super switch then this throw throws true try typeof uint ulong until ushort using \
    var virtual void volatile while with yield ";

pub fn paint(s: &str, ext: &str) -> Vec<(String, Ink)> {
    let note = match ext {
        "lua" => "--",
        "gd" | "py" | "sh" | "cfg" | "txt" | "yml" | "yaml" | "smali" | "tres" | "tscn" => "#",
        "json" | "xml" | "html" | "log" | "md" => "\0",
        _ => "//",
    };
    let (mut out, mut rest): (Vec<(String, Ink)>, _) = (vec![], s);
    while let Some(c) = rest.chars().next() {
        let word = |c: char| c.is_alphanumeric() || c == '_' || c == '-' && matches!(ext, "txt" | "smali");
        let to = |f: &dyn Fn(char) -> bool| rest.find(|c| !f(c)).unwrap_or(rest.len());
        let (n, ink) = if rest.starts_with(note) {
            (rest.len(), Ink::Note)
        } else if matches!(c, '"' | '\'' | '`') && !matches!(ext, "log" | "md") {
            let mut skip = false;
            let end = rest.char_indices().skip(1).find(|(_, x)| {
                let end = *x == c && !skip;
                skip = *x == '\\' && !skip;
                end
            });
            (end.map_or(rest.len(), |e| e.0 + 1), Ink::Text)
        } else if word(c) {
            let n = to(&|x| word(x) || c.is_ascii_digit() && x == '.');
            (n, if c.is_ascii_digit() { Ink::Number } else if !matches!(ext, "log" | "md") && WORDS.contains(&format!(" {} ", &rest[..n])) { Ink::Word } else { Ink::Plain })
        } else {
            (c.len_utf8(), Ink::Plain)
        };
        match out.last_mut() {
            Some(l) if l.1 == ink => l.0 += &rest[..n],
            _ => out.push((rest[..n].into(), ink)),
        }
        rest = &rest[n..];
    }
    out
}

impl App {
    pub fn frame(&mut self, w: usize, h: usize) -> Grid {
        let mut g = Grid::new(w, h);
        self.zones.clear();
        // too small for anything
        if w < 36 || h < 14 {
            g.put(0, 0, &cut("a bit bigger please", w), PLAIN);
            return g;
        }
        let logo = match self.page {
            Page::Home | Page::Phone if self.split && w >= 76 && h >= 20 => self.start_split(&mut g),
            Page::Home | Page::Phone => self.start_page(&mut g),
            Page::App => self.app_page(&mut g),
            Page::Work => self.work_page(&mut g),
            Page::Done => self.done_page(&mut g),
        };
        if logo.2 > 0 {
            self.zones.push((logo.0, logo.1, logo.2, logo.3, Act::Poke));
        }
        let mut b = std::mem::take(&mut self.bytes);
        b.draw(&mut g, &self.t, logo);
        self.bytes = b;
        // a new page is scrambled first and gets unlocked from the corner
        let at = self.frame.saturating_sub(self.came) as usize * 14;
        if at < w + h * 2 && !self.still {
            g.scramble(at, self.frame as u32, Style::fg(self.t.low));
        }
        g
    }

    /// the light that goes over the logo now and then
    fn glint(&self) -> Option<i32> {
        Some((self.frame % 90) as i32 * 3 - 20).filter(|g| *g < 90 && !self.still)
    }

    /// puts the logo in the middle, the biggest one that leaves enough rows for the rest. gives back where it is
    fn logo(&self, g: &mut Grid, y: usize, rest: usize) -> (usize, usize, usize, usize) {
        let fits = |s: &Size| s.area().0 + 4 <= g.w && s.area().1 + y + rest <= g.h;
        let s = [Size::Wide, Size::Tall, Size::Word].into_iter().find(fits).unwrap_or(Size::None);
        let (w, h) = s.area();
        let x = (g.w - w) / 2;
        logo::draw(g, x, y, s, self.glint(), self.depth == Depth::None);
        if s == Size::None {
            g.put((g.w - 6) / 2, y, "unmeta", PLAIN.bold());
            return (0, y, 0, 1);
        }
        (x, y, w, h)
    }

    fn middle(&self, g: &mut Grid, y: usize, s: &str, st: Style) {
        let s = cut(s, g.w - 2);
        g.put((g.w - wide(&s)) / 2, y, &s, st);
    }

    /// the line of keys at the bottom. drops some when there's no room
    fn keys(&mut self, g: &mut Grid, keys: &[(&str, &str, KeyCode)]) {
        let long = |k: &[(&str, &str, KeyCode)]| k.iter().map(|k| wide(k.0) + wide(k.1) + 1).sum::<usize>() + k.len().saturating_sub(1) * 3;
        let mut keys = keys.to_vec();
        // the last one is how to get out of here, that one stays
        while keys.len() > 2 && long(&keys) + 2 > g.w {
            keys.remove(keys.len() - 2);
        }
        let (y, mut x) = (g.h - 1, g.w.saturating_sub(long(&keys)) / 2);
        for (k, what, code) in &keys {
            let from = x;
            x = g.put(x, y, k, Style::fg(self.t.accent));
            x = g.put(x + 1, y, what, Style::fg(self.t.dim));
            self.zones.push((from, y, x - from, 1, Act::Press(*code)));
            x += 3;
        }
        if !self.note.is_empty() && g.h > 8 {
            self.middle(g, g.h - 2, &self.note.clone(), Style::fg(self.t.good));
        }
    }

    /// a line with a light going through it
    fn rail(&self, g: &mut Grid, x: usize, y: usize, w: usize, bright: bool) {
        let span = w + 30;
        let on = (self.frame as usize * 2) % span;
        for i in 0..w {
            let far = on.abs_diff(i) as f32;
            let base = if bright { blue(i as f32 / w as f32) } else { self.t.low };
            let light = if self.t.dark { Color::Rgb(255, 255, 255) } else { Color::Rgb(0, 40, 120) };
            g.put(x + i, y, "━", Style::fg(mix(base, light, if far < 6.0 && !self.still { 0.75 * (1.0 - far / 6.0) } else { 0.0 })));
        }
    }

    /// what's typed so far, or what could be
    fn typing(&self, g: &mut Grid, x: usize, y: usize, w: usize, s: &str, empty: &str) {
        let at = if empty.is_empty() { x } else { g.put(x, y, "❯ ", Style::fg(self.t.accent).bold()) };
        let room = (x + w).saturating_sub(at + 1);
        let end = if s.is_empty() {
            g.put(at + 1, y, &cut(empty, room), Style::fg(self.t.dim));
            at
        } else {
            g.put(at, y, &cut_front(&clean(s), room), PLAIN)
        };
        if self.still || self.frame % 24 < 14 {
            g.put(end, y, "▏", Style::fg(self.t.accent));
        }
    }

    fn placeholder(&self) -> &'static str {
        match (self.page, &self.phones.on) {
            (Page::Home, _) => "drop an app in here, or type where it is",
            (_, None) => "wifi? the address it shows, and the code the first time",
            _ => "which app? type a part of its name",
        }
    }

    /// the line right above the list, when there's something to say about it
    fn hint(&self) -> (String, Color) {
        let p = &self.phones;
        let calm = |s: &str| (s.to_string(), self.t.dim);
        if let Some((app, now, all)) = &p.copying {
            return (if *all > 0 { format!("copying {app}, {} of {}", size(*now), size(*all)) } else { format!("copying {app}, {}", size(*now)) }, self.t.accent);
        }
        match (self.page, &p.on) {
            (Page::Home, _) if self.found.is_none() => calm("looking for apps"),
            (Page::Home, _) => match self.picks.len() {
                0 => calm("nothing called that"),
                _ => calm(""),
            },
            (_, Some(on)) => match &p.apps {
                None => calm(&format!("asking {} what's on it", on.name)),
                Some(Err(e)) => (low(e), self.t.red),
                Some(Ok(a)) if a.is_empty() => calm("there's nothing on it that didn't come with the phone"),
                Some(Ok(a)) => calm(&format!("{} apps on {}", a.len(), on.name)),
            },
            _ => match &p.asked {
                None => calm("looking for phones"),
                Some(Err(e)) => (low(e), self.t.red),
                // says what to do about the one that's picked
                Some(Ok(())) => match self.picks.get(self.at) {
                    Some(super::Pick { go: Go::Say(s), .. }) => (s.clone(), self.t.accent),
                    Some(_) => calm(""),
                    None => calm("no phone here. plug one in with usb debugging turned on"),
                },
            },
        }
    }

    fn hinted(&self, g: &mut Grid, x: usize, y: usize, w: usize) {
        let (s, c) = self.hint();
        g.put(x, y, &cut(&clean(&s), w), Style::fg(c));
    }

    /// the line under the input. while something gets copied it's how far that is
    fn under(&self, g: &mut Grid, x: usize, y: usize, w: usize) {
        self.rail(g, x, y, w, true);
        if let Some((_, now, all @ 1..)) = &self.phones.copying {
            let n = (w as u64 * now.min(all) / all) as usize;
            g.put(x + n, y, &"━".repeat(w - n), Style::fg(self.t.low));
        }
    }

    fn start_keys(&mut self, g: &mut Grid) {
        let keys: &[_] = match (self.page, self.phones.on.is_some()) {
            (Page::Home, _) => &[("enter", "open", KeyCode::Enter), ("↑↓", "pick", KeyCode::Down), ("tab", "finish the path", KeyCode::Tab), ("esc", "quit", KeyCode::Esc)],
            _ if self.phones.copying.is_some() => &[("esc", "stop", KeyCode::Esc)],
            (_, false) => &[("enter", "use it", KeyCode::Enter), ("↑↓", "pick", KeyCode::Down), ("esc", "back", KeyCode::Esc)],
            (_, true) => &[("enter", "get it", KeyCode::Enter), ("↑↓", "pick", KeyCode::Down), ("esc", "back", KeyCode::Esc)],
        };
        self.keys(g, keys);
    }

    /// which rows to show so the picked one's in there
    fn window(at: usize, all: usize, room: usize) -> usize {
        at.saturating_sub(room / 2).min(all.saturating_sub(room))
    }

    fn pick_row(&mut self, g: &mut Grid, i: usize, x: usize, y: usize, w: usize, about: bool) {
        let p = &self.picks[i];
        let on = i == self.at;
        let (name, about_it) = (clean(&p.name), clean(&p.about));
        // when, size, where: only what fits
        let mut right = x + w - 1;
        if w > 44 {
            if !p.when.is_empty() {
                g.put_right(right, y, &p.when, Style::fg(self.t.dim));
                right -= 13;
            }
            if !p.size.is_empty() {
                g.put_right(right, y, &p.size, Style::fg(self.t.dim));
                right -= 10;
            }
        }
        if about && w > 64 && !p.about.is_empty() {
            let s = cut_front(&about_it, 18);
            g.put(right - 18, y, &s, Style::fg(self.t.dim));
            right -= 20;
        }
        let st = if on { PLAIN.bold() } else { PLAIN };
        g.put(x + 3, y, &cut(&name, right.saturating_sub(x + 4)), st);
        if on {
            g.back(x, y, w, self.t.pick);
            g.put(x + 1, y, "▸", Style::fg(self.t.accent).on(self.t.pick));
        }
        self.zones.push((x, y, w, 1, Act::Row(i)));
    }

    /// everything in the middle, like the installer
    fn start_page(&mut self, g: &mut Grid) -> (usize, usize, usize, usize) {
        let w = (g.w - 4).min(73);
        let x = (g.w - w) / 2;
        let want = self.picks.len().clamp(3, 12);
        // the logo gets smaller before the list does
        let top = g.h.saturating_sub(10 + want + 8) / 2;
        let l = self.logo(g, top, 11);
        let y = l.1 + l.3 + 1;
        self.typing(g, x, y, w, &self.input, self.placeholder());
        self.under(g, x, y + 1, w);
        self.hinted(g, x, y + 2, w);
        let room = (g.h - 2).saturating_sub(y + 3);
        let from = Self::window(self.at, self.picks.len(), room);
        for i in from..self.picks.len().min(from + room) {
            self.pick_row(g, i, x, y + 3 + i - from, w, true);
        }
        self.start_keys(g);
        l
    }

    /// the logo on the left, and the list gets all of the height
    fn start_split(&mut self, g: &mut Grid) -> (usize, usize, usize, usize) {
        let l = (3, 2, 20, 10);
        logo::draw(g, l.0, l.1, Size::Mark, self.glint(), self.depth == Depth::None);
        g.put(l.0 + 7, l.1 + 11, "unmeta", PLAIN.bold());
        g.put(l.0 + 7, l.1 + 12, env!("CARGO_PKG_VERSION"), Style::fg(self.t.dim));
        for y in 1..g.h - 2 {
            g.put(26, y, "│", Style::fg(self.t.low));
        }
        let (x, w) = (29, g.w - 32);
        self.typing(g, x, 2, w, &self.input, self.placeholder());
        self.under(g, x, 3, w);
        self.hinted(g, x, 4, w);
        let mut lines: Vec<Option<usize>> = vec![];
        let (mut heads, mut last) = (vec![], "");
        for (i, p) in self.picks.iter().enumerate() {
            if p.from != last {
                if !lines.is_empty() {
                    lines.push(None);
                }
                heads.push((lines.len(), p.from));
                lines.push(None);
                last = p.from;
            }
            lines.push(Some(i));
        }
        let room = (g.h - 2).saturating_sub(5);
        let on = lines.iter().position(|l| *l == Some(self.at)).unwrap_or(0);
        let from = Self::window(on, lines.len(), room);
        for (k, l) in lines.iter().enumerate().skip(from).take(room) {
            match l {
                Some(i) => self.pick_row(g, *i, x, 5 + k - from, w, false),
                None => {
                    if let Some(h) = heads.iter().find(|h| h.0 == k) {
                        g.put(x + 1, 5 + k - from, h.1, Style::fg(self.t.accent));
                    }
                }
            }
        }
        self.start_keys(g);
        l
    }

    const SWITCHES: [(&'static str, &'static str); 4] = [
        ("readable code", "a listing next to the code"),
        ("source", "real .java and .cs, can take a while"),
        ("pictures, models, sounds", "everything it shows and plays"),
        ("smali", "java code you can change and pack again"),
    ];

    /// what it is, and what to get out of it
    fn app_page(&mut self, g: &mut Grid) -> (usize, usize, usize, usize) {
        let w = (g.w - 4).min(76);
        let x = (g.w - w) / 2;
        let l = self.logo(g, g.h.saturating_sub(24) / 2 + (g.h > 20) as usize, 16);
        let mut y = l.1 + l.3 + 1;
        g.put(x, y, &cut(&self.name(), w), PLAIN.bold());
        let state = self.looked.state(false);
        let (made, locked, c) = match state {
            _ if self.loose() => (format!("and {} next to it", self.files.iter().skip(1).filter_map(|f| f.file_name()).map(|f| f.to_string_lossy()).collect::<Vec<_>>().join(", ")), String::new(), self.t.accent),
            State::Looking => ("looking inside".into(), String::new(), self.t.accent),
            State::Broken => (String::new(), low(&self.looked.words(state, false, 0).1), self.t.red),
            _ => (format!("made with {}", low(&self.looked.made())), low(&self.looked.words(state, false, 0).1), self.t.accent),
        };
        g.put(x, y + 1, &cut(&clean(&made), w), Style::fg(self.t.dim));
        g.put(x, y + 2, &cut(&clean(&locked), w), Style::fg(c));
        y += 4;
        if state == State::Broken {
            self.keys(g, &[("esc", "back", KeyCode::Esc)]);
            return l;
        }
        let gap = 26;
        // switches only mean something for a folder, and the loose files don't make one
        if !self.loose() {
            for (i, (name, what)) in Self::SWITCHES.iter().enumerate() {
                let on = self.set.on[i];
                self.line(g, i, x, y + i, w, name);
                let at = g.put(x + gap + 3, y + i, if on { "━━" } else { "●" }, Style::fg(if on { self.t.accent } else { self.t.dim }));
                g.put(at, y + i, if on { "●" } else { "━━" }, Style::fg(if on { self.t.accent } else { self.t.low }));
                // all of it or nothing, half a sentence doesn't help
                if gap + 8 + what.len() < w {
                    g.put(x + gap + 8, y + i, what, Style::fg(self.t.dim));
                }
            }
        }
        self.line(g, LIMIT, x, y + LIMIT, w, "give up after");
        let mut at = x + gap + 3;
        for (i, m) in MINUTES.iter().enumerate() {
            let s = if w > 50 || i + 1 == MINUTES.len() { format!("{m} min") } else { m.to_string() };
            at = g.put(at, y + LIMIT, &s, if i == self.set.limit { Style::fg(self.t.accent).bold() } else { Style::fg(self.t.dim) }) + if w > 50 { 3 } else { 2 };
        }
        self.line(g, OUT, x, y + OUT, w, "save it to");
        if self.row == OUT {
            self.typing(g, x + gap + 3, y + OUT, w.saturating_sub(gap + 4), &self.out, "");
        } else {
            g.put(x + gap + 3, y + OUT, &cut_front(&clean(&self.out), w.saturating_sub(gap + 4)), PLAIN);
        }
        // the one that's picked, always
        if self.row < GO {
            g.back(x, y + self.row, w, self.t.pick);
        }
        let go = "   go   ";
        let gx = (g.w - go.len()) / 2;
        let gy = (y + 7).min(g.h - 2);
        let ready = self.loose() || state == State::Looked;
        for (i, c) in go.chars().enumerate() {
            let lit = ready && self.row == GO;
            let st = if lit { Style::fg(Color::Rgb(6, 16, 40)).on(blue(i as f32 / 8.0)).bold() } else { Style::fg(if ready { self.t.accent } else { self.t.low }).on(self.t.pick) };
            g.put(gx + i, gy, c.encode_utf8(&mut [0; 4]), st);
        }
        if self.row == GO {
            g.put(gx - 2, gy, "▸", Style::fg(self.t.accent));
            g.put(gx + go.len() + 1, gy, "◂", Style::fg(self.t.accent));
        }
        self.zones.push((gx, gy, go.len(), 1, Act::Switch(GO)));
        self.keys(g, &[("enter", "go", KeyCode::Enter), ("space", "switch", KeyCode::Char(' ')), ("↑↓", "pick", KeyCode::Down), ("esc", "back", KeyCode::Esc)]);
        l
    }

    fn line(&mut self, g: &mut Grid, i: usize, x: usize, y: usize, w: usize, name: &str) {
        g.put(x + 2, y, name, if self.row == i { PLAIN.bold() } else { PLAIN });
        if self.row == i {
            g.put(x, y, "▸", Style::fg(self.t.accent));
        }
        self.zones.push((x, y, w, 1, Act::Switch(i)));
    }

    /// a block of squares for every step. one square = an equal share of it, and the longer it took the darker it is
    fn squares(&mut self, g: &mut Grid, x: usize, y: usize, w: usize, rows: usize) {
        let r = &self.run;
        if r.steps.is_empty() {
            return;
        }
        let n = r.steps.len();
        let cols = ((w + 3) / n).saturating_sub(2) / 3;
        let cols = cols.clamp(1, 8);
        let block = cols * 3 - 1;
        let gap = 4.min((w.saturating_sub(block * n)) / n.max(2));
        let x = x + (w - (block * n + gap * (n - 1)).min(w)) / 2;
        let now = self.frame as f32 / 30.0;
        let state = r.state(true);
        // no room for all the names? then only the one that matters
        let names = r.steps.iter().all(|s| wide(&s.name) < block + gap);
        for (k, s) in r.steps.iter().enumerate() {
            let left = x + k * (block + gap);
            let here = k == r.step && state == State::Working;
            let all = cols * rows;
            let full = s.part * all as f32;
            let current = (full as usize).min(all - 1);
            for i in 0..all {
                // from the bottom up, like something that fills
                let (cx, cy) = (i % cols, rows - 1 - i / cols);
                let lit = (full - i as f32).clamp(0.0, 1.0);
                let took = hard(s.took(i, all));
                let base = if self.t.dark { Color::Rgb(38, 42, 50) } else { Color::Rgb(222, 226, 232) };
                let done = self.shade(took);
                let mut c = mix(base, done, lit);
                let mut glyph = "▇▇";
                if k == r.step && state == State::Failed {
                    c = mix(base, self.t.red, 0.4 + 0.6 * lit);
                } else if here && i == current {
                    // blinks slowly, and gets darker the longer it takes
                    c = mix(base, done, 0.65 + 0.35 * (now * 5.0).sin());
                } else if here && lit < 1.0 {
                    // the rest breathes, so you can tell it's alive when the numbers don't move
                    c = mix(c, self.t.accent, ((now * 3.1 - cy as f32 * 0.7 - cx as f32 * 0.4).sin() + 1.0) * 0.14);
                }
                if self.depth == Depth::None {
                    glyph = if lit < 1.0 { "··" } else { ["░░", "▒▒", "▓▓", "██"][(took * 3.99) as usize] };
                }
                g.put(left + cx * 3, y + cy, glyph, Style::fg(c));
            }
            let name = cut(&clean(&low(&s.name)), g.w / 2);
            if names || here {
                let st = if here { PLAIN.bold() } else { Style::fg(self.t.dim) };
                g.put((left + block / 2).saturating_sub(wide(&name) / 2).min(g.w - wide(&name)), y + rows + 1, &name, st);
            }
            let t = s.total();
            let t = if t < 1.0 { String::new() } else { clock(t as u64) };
            g.put(left + block.saturating_sub(t.len()) / 2, y + rows + 2, &t, Style::fg(if here { self.t.accent } else { self.t.low }));
        }
    }

    fn shade(&self, hard: f32) -> Color {
        let (easy, mid, dark) = (Color::Rgb(158, 214, 255), Color::Rgb(54, 140, 255), Color::Rgb(38, 52, 150));
        if hard < 0.5 { mix(easy, mid, hard * 2.0) } else { mix(mid, dark, hard * 2.0 - 1.0) }
    }

    /// everything it said, newest at the bottom
    fn log(&self, g: &mut Grid, x: usize, y: usize, w: usize, h: usize) {
        let end = self.log.len().saturating_sub(self.log_up);
        let from = end.saturating_sub(h);
        for (i, l) in self.log[from..end].iter().enumerate() {
            let last = from + i + 1 == self.log.len();
            g.put(x, y + i, &cut(&clean(l), w), if last { PLAIN } else { Style::fg(self.t.dim) });
        }
        // where that is in all of it
        if self.log.len() > h && h > 2 {
            let at = from * (h - 1) / (self.log.len() - h);
            for i in 0..h {
                g.put(x + w, y + i, if i == at { "┃" } else { "│" }, Style::fg(if i == at { self.t.accent } else { self.t.low }));
            }
        }
    }

    fn work_page(&mut self, g: &mut Grid) -> (usize, usize, usize, usize) {
        let all = g.w;
        let beside = self.log_open && all >= 110;
        // next to the log it's like the terminal is smaller
        let mut part = Grid::new(if beside { all / 2 } else { all }, g.h);
        std::mem::swap(g, &mut part);
        let under = self.log_open && !beside;
        let need = if under { 18 } else { 16 };
        let l = if under && g.h < 30 { self.logo(g, 0, 99) } else { self.logo(g, g.h.saturating_sub(26) / 2 + 1, need) };
        let mut y = l.1 + l.3 + 1;
        let (head, about) = self.run.words(State::Working, !self.looked.locked.is_empty() || self.loose(), 0);
        self.middle(g, y, &format!("{} {}", low(&head), clean(&self.name())), PLAIN.bold());
        for (i, l) in wrap(&clean(&low(&about)), g.w - 2).iter().take(2).enumerate() {
            self.middle(g, y + 1 + i, l, Style::fg(self.t.dim));
        }
        y += 3;
        let rows = if under { 3 } else { (g.h.saturating_sub(y + 7)).clamp(1, 6) };
        let w = g.w - 4;
        self.squares(g, 2, y, w, rows);
        y += rows + 4;
        if under {
            let h = (g.h - 2).saturating_sub(y);
            self.log(g, 2, y, w - 1, h);
        } else if !beside && y + 2 < g.h {
            // the newest line, so there's always something to read
            if let Some(s) = self.log.last() {
                self.middle(g, y, clean(s).trim(), Style::fg(self.t.low));
            }
        }
        std::mem::swap(g, &mut part);
        g.paste(&part);
        if beside {
            let x = all / 2;
            for y in 1..g.h - 2 {
                g.put(x, y, "│", Style::fg(self.t.low));
            }
            self.log(g, x + 3, 2, all - x - 6, g.h - 5);
        }
        g.put_right(g.w - 2, 0, &clock(self.secs), Style::fg(self.t.dim));
        self.keys(g, &[("l", if self.log_open { "hide the log" } else { "log" }, KeyCode::Char('l')), ("c", "copy the log", KeyCode::Char('c')), ("s", "save the log", KeyCode::Char('s')), ("esc", "stop", KeyCode::Esc)]);
        l
    }

    /// (how it went, what that means) for the page at the end. what's bad comes first
    fn outcome(&self) -> (String, Vec<(String, bool)>) {
        let state = self.run.state(true);
        let (head, about) = self.run.words(state, true, self.folder);
        let (head, about) = (low(&head), low(&about));
        if state != State::Done {
            return (head, vec![(about, false)]);
        }
        let folder = format!("the folder has {} files, {}", self.run.files, size(self.folder));
        if let Some(why) = self.log.iter().find_map(|l| l.strip_prefix("global-metadata.dat stays locked: ")) {
            return ("the game's own code is still locked".into(), vec![
                (format!("global-metadata.dat didn't open: {why}"), true),
                ("that file says what everything in the game is called, so without it there's no c#".into(), false),
                (format!("everything that wasn't locked is saved. {folder}"), false),
            ]);
        }
        let mut more = vec![(about, false)];
        if self.run.left > 0 {
            more.extend(self.log.iter().filter(|l| l.contains("no key in the app opens")).take(1).map(|l| (l.clone(), true)));
            if self.run.got.is_empty() {
                return ("got the code, but what's locked is still locked".into(), more);
            }
        }
        (head, more)
    }

    /// what came out
    fn done_page(&mut self, g: &mut Grid) -> (usize, usize, usize, usize) {
        let state = self.run.state(true);
        let (head, about) = self.outcome();
        let bad = state == State::Failed;
        let (icon, c) = match state {
            State::Done if self.run.left == 0 => ("✓ ", self.t.good),
            State::Done => ("! ", self.t.code[2]),
            State::Which => ("? ", self.t.accent),
            _ => ("✗ ", self.t.red),
        };
        let x = g.put(3, 1, icon, Style::fg(c).bold());
        let x = g.put(x, 1, &cut(&head, g.w.saturating_sub(x + 9)), PLAIN.bold());
        g.put(x + 2, 1, &cut(&clean(&self.name()), g.w.saturating_sub(x + 12)), Style::fg(self.t.dim));
        g.put_right(g.w - 3, 1, &clock(self.secs), Style::fg(self.t.dim));
        let mut y = 2;
        for (l, red) in about {
            for l in wrap(&clean(&l), g.w - 8).iter().take(if g.h < 30 { 2 } else { 3 }) {
                g.put(5, y, l, Style::fg(if red { self.t.red } else { self.t.dim }));
                y += 1;
            }
        }
        self.rail(g, 3, y, g.w - 6, !bad);
        y += 2;
        let h = (g.h - 2).saturating_sub(y);
        self.half = usize::MAX;
        if self.log_open || bad {
            self.log(g, 3, y, g.w - 7, h);
        } else if state == State::Which {
            for i in 0..self.picks.len().min(h) {
                self.pick_row(g, i, 3, y + i, (g.w - 6).min(30), false);
            }
        } else {
            let two = g.w >= 70;
            let left = if two { (g.w / 3).clamp(28, 44) } else { g.w - 6 };
            if two || !self.in_preview {
                self.tree(g, 3, y, left, h);
            }
            if two || self.in_preview {
                let x = if two { 3 + left + 3 } else { 3 };
                self.half = x;
                for i in 0..if two { h } else { 0 } {
                    g.put(x - 2, y + i, "│", Style::fg(if self.in_preview { self.t.accent } else { self.t.low }));
                }
                self.file(g, x, y, g.w - x - 3, h);
            }
        }
        if state == State::Which {
            self.keys(g, &[("enter", "it's that one", KeyCode::Enter), ("↑↓", "pick", KeyCode::Down), ("c", "copy the log", KeyCode::Char('c')), ("s", "save the log", KeyCode::Char('s')), ("esc", "back", KeyCode::Esc)]);
            return (0, 0, 0, 0);
        }
        if bad {
            self.keys(g, &[("c", "copy the log", KeyCode::Char('c')), ("s", "save the log", KeyCode::Char('s')), ("r", "try again", KeyCode::Char('r')), ("n", "another one", KeyCode::Char('n')), ("q", "quit", KeyCode::Char('q'))]);
            return (0, 0, 0, 0);
        }
        let log = if self.log_open { "hide the log" } else { "log" };
        self.keys(g, &[("o", "open the folder", KeyCode::Char('o')), ("c", "copy the log", KeyCode::Char('c')), ("s", "save the log", KeyCode::Char('s')), ("l", log, KeyCode::Char('l')), ("n", "another one", KeyCode::Char('n')), ("q", "quit", KeyCode::Char('q'))]);
        (0, 0, 0, 0)
    }

    fn tree(&mut self, g: &mut Grid, x: usize, y: usize, w: usize, h: usize) {
        let from = Self::window(self.row_at, self.rows.len(), h);
        for i in from..self.rows.len().min(from + h) {
            let (r, y) = (&self.rows[i], y + i - from);
            let at = x + 1 + r.deep * 2;
            let on = i == self.row_at;
            let end = x + w - 1;
            let mut right = end;
            if r.open.is_none() {
                let s = size(r.size);
                g.put_right(end, y, &s, Style::fg(self.t.low));
                right -= s.len() + 1;
            }
            let (icon, c) = match r.open {
                Some(true) => ("▾", self.t.accent),
                Some(false) => ("▸", self.t.accent),
                None if r.got => ("●", self.t.good),
                None => ("·", self.t.low),
            };
            g.put(at, y, icon, Style::fg(c));
            let st = if on { PLAIN.bold() } else if r.got { Style::fg(self.t.good) } else { PLAIN };
            g.put(at + 2, y, &cut(&clean(&r.name), right.saturating_sub(at + 2)), st);
            if on {
                g.back(x, y, w, self.t.pick);
            }
            self.zones.push((x, y, w, 1, Act::Row(i)));
        }
    }

    fn file(&self, g: &mut Grid, x: usize, y: usize, w: usize, h: usize) {
        let p = &self.preview;
        g.put(x, y, &cut_front(&clean(&p.name), w.saturating_sub(wide(&p.about) + 2)), PLAIN.bold());
        g.put_right(x + w, y, &p.about, Style::fg(self.t.dim));
        let ext = p.name.rsplit('.').next().unwrap_or("").to_lowercase();
        let digits = if p.raw { 0 } else { p.lines.len().to_string().len().max(2) };
        for (i, l) in p.lines.iter().enumerate().skip(p.at).take(h.saturating_sub(2)) {
            let y = y + 2 + i - p.at;
            let mut at = x;
            if !p.raw {
                g.put_right(x + digits, y, &(i + 1).to_string(), Style::fg(self.t.low));
                at += digits + 2;
            }
            let l = cut(&clean(l), (x + w).saturating_sub(at));
            if p.raw {
                g.put(at, y, &l, Style::fg(self.t.dim));
                continue;
            }
            for (s, ink) in paint(&l, &ext) {
                let c = match ink {
                    Ink::Note => self.t.code[0],
                    Ink::Text => self.t.code[1],
                    Ink::Number => self.t.code[2],
                    Ink::Word => self.t.code[3],
                    Ink::Plain => Color::None,
                };
                at = g.put(at, y, &s, Style::fg(c));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;

    fn pick(from: &'static str, name: &str, about: &str, size: &str, when: &str) -> Pick {
        Pick { name: name.into(), from, about: about.into(), size: size.into(), when: when.into(), go: Go::Nothing }
    }

    /// everything in here is made up
    fn app(dark: bool) -> App {
        let mut a = App::new(Theme::new(dark));
        a.picks = vec![
            pick("opened before", "made-up-game.apk", "~/Downloads", "148.2 MB", "just now"),
            pick("opened before", "example-notes.apk", "~/apps", "12.4 MB", "2 days ago"),
            pick("in this folder", "test-one.xapk", ".", "88.0 MB", "yesterday"),
            pick("in this folder", "fake-puzzle.apk", ".", "31.7 MB", "3 weeks ago"),
            pick("in downloads", "sample-chat.apk", "~/Downloads", "54.9 MB", "5 days ago"),
            pick("somewhere else", "from a phone", "", "", "usb or wifi"),
        ];
        a.files = vec!["/x/made-up-game.apk".into()];
        a.out = "~/made-up-game".into();
        let mut l = Run::default();
        for s in ["@made Unity (il2cpp)", "@locked 1 global-metadata.dat"] {
            l.line(s);
        }
        l.ok = Some(true);
        a.looked = l;
        a.found = Some(vec![]);
        a.came = 0;
        a.frame = 1000 * 90 + 12;
        a
    }

    fn working(a: &mut App) {
        a.page = Page::Work;
        a.run.line("@stages Read=a|Find=b|Decrypt=c|Rebuild=d|Save=e|Assets=f");
        for (s, from, to, secs) in [(0, 0.0, 1.0, 0.8), (1, 0.0, 0.3, 1.0), (1, 0.3, 0.45, 9.0), (1, 0.45, 0.9, 2.0), (1, 0.9, 1.0, 30.0), (2, 0.0, 0.2, 2.0), (2, 0.2, 0.55, 14.0)] {
            a.run.moved(s, from, 0.0);
            a.run.moved(s, to, secs);
        }
        a.run.line("@at 3 550 running the game's own loader");
        a.secs = 59;
        a.log = ["made with: Unity (il2cpp)", "global-metadata.dat is encrypted", "metadata is 8421376 bytes, starts with [5e, 11, 90, a2, 7c], 99% looks encrypted", "61240 functions, 38 could be the loader",
            "loader at 0x1a2b3c (guess #7), it opened \"global-metadata.dat\"", "  file handed over early", "  piece 0x1000 len 0x20000, 130561 bytes changed", "  piece 0x21000 len 0x4000, 16320 bytes changed"].map(String::from).to_vec();
    }

    fn done(a: &mut App) {
        a.page = Page::Done;
        for l in ["@got 100 global-metadata.dat v31", "@got 100 assets/config.bin", "@files 214", "@left 2"] {
            a.run.line(l);
        }
        a.run.ok = Some(true);
        a.folder = 48_300_000;
        a.secs = 74;
        a.log.push("2 files only look encrypted, no key in the app opens them".into());
        let row = |deep, name: &str, open, got, size| Row { deep, name: name.into(), path: name.into(), open, got, size };
        a.rows = vec![row(0, "assets", Some(true), false, 0), row(1, "bin/Data/Managed", Some(true), false, 0), row(2, "global-metadata.dat", None, true, 8_421_376), row(1, "config.bin", None, true, 4210), row(1, "levels.json", None, false, 18_200), row(0, "lib", Some(false), false, 0), row(0, "res", Some(false), false, 0), row(0, "classes.dex", None, false, 6_100_000), row(0, "dump.cs", None, false, 2_400_000), row(0, "script.json", None, false, 5_900_000)];
        a.row_at = 8;
        a.preview = Preview { name: "dump.cs".into(), about: "2.4 MB".into(), raw: false, at: 0, lines: "// MadeUp.dll\nnamespace MadeUp.Example\n{\n    public class Player : MonoBehaviour\n    {\n        // fields\n        private int health; // 0x18\n        public string title = \"made up\"; // 0x20\n        private float speed = 4.5f; // 0x28\n\n        // methods\n        public void Hit(int by) { } // 0x1a2b3c\n        private void Update() { } // 0x1a2c10\n        public static bool Ready() { } // 0x1a2d44\n    }\n\n    public enum Mode\n    {\n        Easy = 0,\n        Normal = 1,\n        Hard = 2,\n    }\n}".lines().map(String::from).collect() };
    }

    /// what the page says, without what moves
    fn screen(a: &mut App, w: usize, h: usize) -> String {
        a.still = true;
        let g = a.frame(w, h);
        a.still = false;
        g.text()
    }

    fn stuck(a: &mut App) {
        done(a);
        a.run.got.clear();
        a.run.version = None;
        a.run.left = 1;
        a.rows.retain(|r| !matches!(&r.name[..], "dump.cs" | "script.json" | "global-metadata.dat"));
        a.rows.iter_mut().for_each(|r| r.got = false);
        a.row_at = a.rows.iter().position(|r| r.name == "levels.json").unwrap();
        a.preview = Preview { name: "levels.json".into(), about: "18 KB".into(), lines: vec!["{".into(), "  \"made up\": true,".into(), "  \"levels\": [1, 2, 3]".into(), "}".into()], ..Default::default() };
        a.log.push("global-metadata.dat stays locked: couldn't place every section, got as far as string (2 of 41)".into());
    }

    /// every page at every size, against what it looked like when somebody looked at it. UNMETA_NEW=1 writes them again
    #[test]
    fn exact_screens() {
        let mut bad = vec![];
        for (w, h) in [(110, 32), (80, 24), (44, 14)] {
            let mut check = |name: &str, a: &mut App| {
                let f = PathBuf::from(format!("{}/tests/fake/tui/{name}-{w}x{h}.txt", env!("CARGO_MANIFEST_DIR")));
                let s = screen(a, w, h);
                if std::env::var_os("UNMETA_NEW").is_some() {
                    std::fs::write(&f, &s).unwrap();
                }
                if std::fs::read_to_string(&f).unwrap_or_default().replace('\r', "") != s {
                    bad.push(format!("{}:\n{s}", f.display()));
                }
            };
            let mut a = app(true);
            check("start", &mut a);
            a.split = true;
            check("start-b", &mut a);
            a.page = Page::App;
            a.row = 1;
            check("options", &mut a);
            working(&mut a);
            check("working", &mut a);
            a.log_open = true;
            check("working-log", &mut a);
            a.log_open = false;
            done(&mut a);
            check("done", &mut a);
            stuck(&mut a);
            check("still-locked", &mut a);
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    /// names and logs that try things, at every size there is. nothing gets out, nothing falls over
    #[test]
    fn hostile_names_at_every_size() {
        let evil = "\x1b]0;x\x07\u{202e}\u{9b}2J\r\n日本🎮e\u{301}\u{200d}".repeat(9);
        let mut a = app(true);
        a.picks.iter_mut().for_each(|p| (p.name, p.about) = (evil.clone(), evil.clone()));
        a.files = vec![evil.clone().into()];
        (a.input, a.out) = (evil.clone(), evil.clone());
        a.looked.line(&format!("@made {evil}"));
        let pages: [fn(&mut App); 5] = [|_| {}, |a| a.page = Page::App, |a| { working(a); a.log_open = true }, |a| { a.log_open = false; done(a) }, stuck];
        for page in pages {
            page(&mut a);
            a.log.push(evil.clone());
            a.run.line(&format!("@at 3 550 {evil}"));
            a.rows.iter_mut().for_each(|r| r.name = evil.clone());
            (a.preview.name, a.preview.lines) = (evil.clone(), vec![evil.clone(); 9]);
            a.note = evil.clone();
            for (w, h) in (0..=130).step_by(3).flat_map(|w| [0, 1, 5, 6, 7, 9, 13, 24, 40].map(|h| (w, h))) {
                a.row = h % 7;
                a.split = w % 2 == 0;
                a.in_preview = h % 2 == 0;
                let out = a.frame(w, h).write(None, Depth::True);
                assert!(out.chars().all(|c| c == '\x1b' || !c.is_control() && c != '\u{202e}'), "{w}x{h}");
                // a color, a place to go, or the clearing at the start
                for (i, _) in out.match_indices('\x1b') {
                    let end = out[i + 2..].find(|c: char| !c.is_ascii_digit() && c != ';').map(|e| &out[i + 2 + e..][..1]);
                    assert!(out[i + 1..].starts_with('[') && matches!(end, Some("m" | "H" | "J")), "{w}x{h}");
                }
            }
        }
    }

    #[test]
    fn code_that_stays_locked_comes_first() {
        let mut a = app(true);
        working(&mut a);
        stuck(&mut a);
        let s = screen(&mut a, 110, 32);
        let first = s.lines().nth(1).unwrap();
        assert!(first.contains("! the game's own code is still locked") && !s.contains('✓'), "{s}");
        assert!(s.contains("so without it there's no c#"));
    }

    #[test]
    fn words_get_colors() {
        let p = |s: &str, e: &str| paint(s, e).into_iter().map(|x| (x.0, x.1)).collect::<Vec<_>>();
        let w = |s: &str, i| (s.to_string(), i);
        assert_eq!(p("int a = 0x1f; // \"é\"", "cs"), [w("int", Ink::Word), w(" a = ", Ink::Plain), w("0x1f", Ink::Number), w("; ", Ink::Plain), w("// \"é\"", Ink::Note)]);
        assert_eq!(p("\"a\\\"b\" \"open", "json"), [w("\"a\\\"b\"", Ink::Text), w(" ", Ink::Plain), w("\"open", Ink::Text)]);
    }

    /// pictures to look at: `UNMETA_SHOTS=folder cargo test shots`, then `tests/screen.py` makes them png
    #[test]
    fn shots() {
        let Some(to) = std::env::var_os("UNMETA_SHOTS").map(PathBuf::from) else { return };
        let save = |name: &str, a: &mut App, w, h| {
            (0..3).for_each(|_| drop(a.frame(w, h)));
            std::fs::write(to.join(format!("{name}.{w}x{h}")), a.frame(w, h).write(None, Depth::True)).unwrap();
        };
        for (dark, end) in [(true, ""), (false, "-light")] {
            for (w, h, small) in [(110, 32, ""), (80, 24, "-80x24")] {
                let end = format!("{end}{small}");
                let mut a = app(dark);
                save(&format!("1-start-a{end}"), &mut a, w, h);
                a.split = true;
                save(&format!("1-start-b{end}"), &mut a, w, h);
                a.page = Page::App;
                a.set.on = [true, false, true, false];
                a.row = 1;
                save(&format!("2-options{end}"), &mut a, w, h);
                working(&mut a);
                save(&format!("3-working{end}"), &mut a, w, h);
                a.log_open = true;
                save(&format!("3-working-log{end}"), &mut a, w, h);
                a.log_open = false;
                done(&mut a);
                save(&format!("4-done{end}"), &mut a, w, h);
                stuck(&mut a);
                save(&format!("4-still-locked{end}"), &mut a, w, h);
            }
        }
        let mut a = app(true);
        drop(a.frame(110, 32));
        a.bytes.ring(40, 8);
        (0..6).for_each(|_| drop(a.frame(110, 32)));
        save("1-start-a-poked", &mut a, 110, 32);
    }
}
