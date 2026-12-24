//! a screen in memory. pages get drawn into one of these, and only what's different from the last one goes to the terminal
use std::fmt::Write;
use unicode_width::UnicodeWidthChar;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Color {
    /// whatever the terminal uses
    #[default]
    None,
    Rgb(u8, u8, u8),
}

/// how many colors the terminal can do
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Depth {
    None,
    Few,
    Many,
    True,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Style {
    pub fg: Color,
    pub bg: Color,
    pub bold: bool,
    /// letter and background swapped
    pub flip: bool,
}

impl Style {
    pub const fn fg(c: Color) -> Style {
        Style { fg: c, bg: Color::None, bold: false, flip: false }
    }
    pub const fn on(mut self, c: Color) -> Style {
        self.bg = c;
        self
    }
    pub const fn bold(mut self) -> Style {
        self.bold = true;
        self
    }
    pub const fn flip(mut self) -> Style {
        self.flip = true;
        self
    }
}

pub fn mix(a: Color, b: Color, t: f32) -> Color {
    match (a, b) {
        (Color::Rgb(a, b, c), Color::Rgb(d, e, f)) => {
            let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t.clamp(0.0, 1.0)).round() as u8;
            Color::Rgb(m(a, d), m(b, e), m(c, f))
        }
        _ => a,
    }
}

const FEW: [(u8, u8, u8); 16] = [(0, 0, 0), (170, 0, 0), (0, 150, 0), (150, 120, 0), (40, 70, 200), (150, 0, 150), (0, 140, 170), (170, 170, 170),
    (95, 95, 95), (240, 80, 80), (80, 220, 80), (230, 210, 80), (75, 140, 250), (230, 100, 230), (90, 215, 245), (255, 255, 255)];

/// the closest of the 256 or 16 colors
fn closest(d: Depth, r: u8, g: u8, b: u8) -> u8 {
    let far = |x: (u8, u8, u8)| [(x.0, r), (x.1, g), (x.2, b)].iter().map(|(a, b)| (*a as i32 - *b as i32).pow(2)).sum::<i32>();
    if d == Depth::Few {
        // a grey with a hint of color is still a grey
        let grey = r.max(g).max(b) - r.min(g).min(b) < 24;
        return (0..16).filter(|i| !grey || matches!(i, 0 | 7 | 8 | 15)).min_by_key(|i| far(FEW[*i])).unwrap() as u8;
    }
    let step = [0u8, 95, 135, 175, 215, 255];
    let near = |v: u8| (0..6).min_by_key(|i| (step[*i] as i32 - v as i32).abs()).unwrap();
    let (x, y, z) = (near(r), near(g), near(b));
    let grey = (((r as u32 + g as u32 + b as u32) / 3).saturating_sub(3) / 10).min(23) as u8;
    let v = 8 + grey * 10;
    if far((v, v, v)) < far((step[x], step[y], step[z])) { 232 + grey } else { (16 + 36 * x + 6 * y + z) as u8 }
}

impl Style {
    /// always from nothing, so it doesn't matter what was on before
    fn code(&self, d: Depth, out: &mut String) {
        out.push_str("\x1b[0");
        if self.bold {
            out.push_str(";1");
        }
        if self.flip {
            out.push_str(";7");
        }
        for (c, bg) in [(self.fg, false), (self.bg, true)] {
            let Color::Rgb(r, g, b) = c else { continue };
            let _ = match d {
                Depth::None => match (bg, r.max(g).max(b) - r.min(g).min(b) < 24) {
                    // greys get faint, and what has a background is what's picked
                    (true, _) if !self.flip => write!(out, ";7"),
                    (false, true) => write!(out, ";2"),
                    _ => Ok(()),
                },
                Depth::Few => {
                    let n = closest(d, r, g, b);
                    write!(out, ";{}", if n < 8 { 30 + n } else { 82 + n } + if bg { 10 } else { 0 })
                }
                Depth::Many => write!(out, ";{};5;{}", if bg { 48 } else { 38 }, closest(d, r, g, b)),
                Depth::True => write!(out, ";{};2;{r};{g};{b}", if bg { 48 } else { 38 }),
            };
        }
        out.push('m');
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Cell {
    /// \0 = the second half of a wide one
    pub c: char,
    /// an accent on top of it. macs write é as two letters
    pub mark: Option<char>,
    pub s: Style,
}

const EMPTY: Cell = Cell { c: ' ', mark: None, s: Style { fg: Color::None, bg: Color::None, bold: false, flip: false } };

fn is_mark(c: char) -> bool {
    matches!(c, '\u{300}'..='\u{36f}' | '\u{1ab0}'..='\u{1aff}' | '\u{1dc0}'..='\u{1dff}' | '\u{20d0}'..='\u{20ff}' | '\u{3099}' | '\u{309a}' | '\u{fe20}'..='\u{fe2f}')
}

/// makes text out of an app harmless: everything that could tell the terminal something becomes a dot, and letters nobody can see
/// (some turn the direction of the rest around) are gone
pub fn clean(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\t' => out.push_str("    "),
            c if c.is_control() => out.push('·'),
            c if is_mark(c) || c.width().unwrap_or(0) > 0 => out.push(c),
            _ => {}
        }
    }
    out
}

/// how many columns it takes
pub fn wide(s: &str) -> usize {
    s.chars().map(|c| if is_mark(c) { 0 } else { c.width().unwrap_or(0) }).sum()
}

/// cut at the end, with a … when something's missing
pub fn cut(s: &str, w: usize) -> String {
    if wide(s) <= w {
        return s.into();
    }
    let (mut out, mut n) = (String::new(), 1);
    for c in s.chars() {
        n += if is_mark(c) { 0 } else { c.width().unwrap_or(0) };
        if n > w {
            break;
        }
        out.push(c);
    }
    if w > 0 { out + "…" } else { String::new() }
}

/// same, but the end of a path says more than the start
pub fn cut_front(s: &str, w: usize) -> String {
    if wide(s) <= w {
        return s.into();
    }
    let (mut from, mut n) = (s.len(), 1);
    for (i, c) in s.char_indices().rev() {
        n += if is_mark(c) { 0 } else { c.width().unwrap_or(0) };
        if n > w {
            break;
        }
        // an accent can't stand alone
        if !is_mark(c) {
            from = i;
        }
    }
    if w > 0 { format!("…{}", &s[from..]) } else { String::new() }
}

/// lines that fit, broken between words when there's a chance
pub fn wrap(s: &str, w: usize) -> Vec<String> {
    let (mut out, mut line) = (vec![], String::new());
    for word in s.split(' ').filter(|x| !x.is_empty()) {
        if !line.is_empty() && wide(&line) + 1 + wide(word) > w {
            out.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        for c in word.chars() {
            if wide(&line) + c.width().unwrap_or(0) > w.max(2) {
                out.push(std::mem::take(&mut line));
            }
            line.push(c);
        }
    }
    if !line.is_empty() {
        out.push(line);
    }
    out
}

#[derive(Clone, PartialEq)]
pub struct Grid {
    pub w: usize,
    pub h: usize,
    cells: Vec<Cell>,
}

impl Grid {
    pub fn new(w: usize, h: usize) -> Grid {
        Grid { w, h, cells: vec![EMPTY; w * h] }
    }

    pub fn at(&self, x: usize, y: usize) -> Cell {
        if x < self.w && y < self.h { self.cells[y * self.w + x] } else { EMPTY }
    }

    pub fn empty(&self, x: usize, y: usize) -> bool {
        x < self.w && y < self.h && self.cells[y * self.w + x] == EMPTY
    }

    /// one letter, gives back how wide it was. never leaves half of a wide one behind
    fn set(&mut self, x: usize, y: usize, c: char, s: Style) -> usize {
        let n = match c.width() {
            Some(n @ 1..) if !c.is_control() => n,
            _ => return 0,
        };
        if y >= self.h || x >= self.w {
            return n;
        }
        // half of it would be over the edge
        let (c, k) = if x + n > self.w { (' ', 1) } else { (c, n) };
        let row = y * self.w;
        for i in x..x + k {
            if self.cells[row + i].c == '\0' && i > 0 {
                self.cells[row + i - 1].c = ' ';
            }
            if i + 1 < self.w && self.cells[row + i + 1].c == '\0' {
                self.cells[row + i + 1].c = ' ';
            }
            self.cells[row + i] = Cell { c: if i == x { c } else { '\0' }, mark: None, s };
        }
        n
    }

    /// cleans it too, so there's no way around that. gives back where it ends
    pub fn put(&mut self, x: usize, y: usize, s: &str, style: Style) -> usize {
        let mut at = x;
        for c in clean(s).chars() {
            if is_mark(c) {
                let mut i = at;
                while i > x {
                    i -= 1;
                    if self.at(i, y).c != '\0' {
                        break;
                    }
                }
                if at > x && i < self.w && y < self.h {
                    self.cells[y * self.w + i].mark = Some(c);
                }
                continue;
            }
            at += self.set(at, y, c, style);
        }
        at
    }

    /// ends right before x
    pub fn put_right(&mut self, x: usize, y: usize, s: &str, style: Style) {
        self.put(x.saturating_sub(wide(&clean(s))), y, s, style);
    }

    /// what's there already gets a new background
    pub fn back(&mut self, x: usize, y: usize, w: usize, c: Color) {
        for x in x..(x + w).min(self.w) {
            if y < self.h {
                self.cells[y * self.w + x].s.bg = c;
            }
        }
    }

    /// everything further than that from the upper left corner is a random digit instead
    pub fn scramble(&mut self, at: usize, seed: u32, s: Style) {
        for y in 0..self.h {
            for x in 0..self.w {
                let c = self.at(x, y);
                // blocks and lines are the logo and such, those only wait for their turn
                if x + y * 2 > at && c.c != ' ' && c.c != '\0' && self.at(x + 1, y).c != '\0' {
                    let n = ((x as u32 * 31 + y as u32 * 17) ^ seed).wrapping_mul(0x9e37_79b1) >> 28;
                    let digit = char::from_digit(n, 16).unwrap();
                    self.cells[y * self.w + x] = if c.c.is_alphanumeric() { Cell { c: digit, mark: None, s } } else { EMPTY };
                }
            }
        }
    }

    /// a smaller one into the left of this one
    pub fn paste(&mut self, g: &Grid) {
        for y in 0..self.h.min(g.h) {
            let n = self.w.min(g.w);
            self.cells[y * self.w..][..n].copy_from_slice(&g.cells[y * g.w..][..n]);
        }
    }

    /// what's different from was, as the terminal wants it. None = all of it
    pub fn write(&self, was: Option<&Grid>, d: Depth) -> String {
        let was = was.filter(|w| (w.w, w.h) == (self.w, self.h));
        let mut out = String::new();
        if was.is_none() {
            out.push_str("\x1b[0m\x1b[2J");
        }
        let (mut on, mut pen) = (None, None);
        for y in 0..self.h {
            for x in 0..self.w {
                let c = self.cells[y * self.w + x];
                if c.c == '\0' || was.map_or(EMPTY, |w| w.cells[y * w.w + x]) == c {
                    continue;
                }
                if on != Some((x, y)) {
                    let _ = write!(out, "\x1b[{};{}H", y + 1, x + 1);
                }
                if pen != Some(c.s) {
                    c.s.code(d, &mut out);
                    pen = Some(c.s);
                }
                out.push(c.c);
                out.extend(c.mark);
                // terminals don't agree on how wide some letters are, so after those it says where to go on
                on = (c.c.is_ascii() || matches!(c.c, '\u{2500}'..='\u{259f}')).then_some((x + 1, y));
            }
        }
        if pen.is_some() {
            out.push_str("\x1b[0m");
        }
        out
    }

    /// only the letters, one line per row
    #[cfg(test)]
    pub fn text(&self) -> String {
        (0..self.h).map(|y| {
            let l: String = (0..self.w).flat_map(|x| { let c = self.at(x, y); [Some(c.c).filter(|c| *c != '\0'), c.mark] }).flatten().collect();
            l.trim_end().to_string() + "\n"
        }).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Style = Style::fg(Color::Rgb(255, 0, 0));

    #[test]
    fn nothing_from_an_app_gets_to_the_terminal() {
        let bad = "a\x1b[2J\x1b]52;c;aGk=\x07b\u{9b}31mc\r\n\x08\x7f\u{202e}gpj.exe\u{200b}\u{2066}";
        assert_eq!(clean(bad), "a·[2J·]52;c;aGk=·b·31mc····gpj.exe");
        let mut g = Grid::new(60, 1);
        g.put(0, 0, bad, Style::default());
        let out = g.write(Some(&Grid::new(60, 1)), Depth::True);
        // only our own codes: where to go and the color
        for (i, _) in out.match_indices('\x1b') {
            assert!(out[i..].starts_with("\x1b[0m") || out[i + 2..].split_once('H').is_some_and(|x| x.0.chars().all(|c| c.is_ascii_digit() || c == ';')), "{out:?}");
        }
        assert!(out.chars().all(|c| c == '\x1b' || !c.is_control()));
    }

    #[test]
    fn wide_letters() {
        let mut g = Grid::new(8, 1);
        assert_eq!(g.put(0, 0, "日本🎮e\u{301}x", Style::default()), 8);
        assert_eq!(g.text(), "日本🎮e\u{301}x\n");
        // over half of one: the other half goes too
        g.put(1, 0, "ab", RED);
        assert_eq!(g.text(), " ab 🎮e\u{301}x\n");
        // half of it doesn't fit
        g.put(7, 0, "🎮", RED);
        assert_eq!(g.text(), " ab 🎮e\u{301}\n");
        assert_eq!((wide("日本🎮e\u{301}"), cut("日本語", 5), cut("日本語", 4), cut_front("a/日本語", 5), cut("abc", 3), cut("abcd", 0)), (7, "日本…".into(), "日…".into(), "…本語".into(), "abc".into(), "".into()));
        assert_eq!(clean("👨\u{200d}👩\u{fe0f}"), "👨👩");
    }

    #[test]
    fn only_what_changed() {
        let mut a = Grid::new(20, 3);
        a.put(2, 1, "hello", Style::default());
        let mut b = a.clone();
        assert_eq!(b.write(Some(&a), Depth::True), "");
        b.put(3, 1, "a", RED);
        assert_eq!(b.write(Some(&a), Depth::True), "\x1b[2;4H\x1b[0;38;2;255;0;0ma\x1b[0m");
        assert_eq!(b.write(Some(&a), Depth::Many), "\x1b[2;4H\x1b[0;38;5;196ma\x1b[0m");
        assert_eq!(b.write(Some(&a), Depth::Few), "\x1b[2;4H\x1b[0;31ma\x1b[0m");
        assert_eq!(b.write(Some(&a), Depth::None), "\x1b[2;4H\x1b[0ma\x1b[0m");
        // another size = all of it
        assert!(b.write(Some(&Grid::new(9, 3)), Depth::None).starts_with("\x1b[0m\x1b[2J"));
    }

    #[test]
    fn fewer_colors() {
        assert_eq!([closest(Depth::Many, 8, 28, 109), closest(Depth::Many, 130, 130, 130), closest(Depth::Many, 94, 231, 247), closest(Depth::Few, 138, 143, 150), closest(Depth::Few, 63, 141, 250)], [17, 244, 81, 7, 12]);
    }

    #[test]
    fn breaks_lines_between_words() {
        assert_eq!(wrap("one two  three", 7), ["one two", "three"]);
        assert_eq!(wrap("abcdefgh ij", 4), ["abcd", "efgh", "ij"]);
        assert!(wrap("", 4).is_empty());
    }
}
