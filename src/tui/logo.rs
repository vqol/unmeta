//! the logo as characters, and what happens around it. the installers have the same one (install.sh)
use super::grid::{mix, Color, Grid, Style};
use super::Theme;

/// assets/logo.svg, one letter for every half a character. . = nothing there
const MARK: [&str; 20] = [
    ".......auup.........",
    ".....mggqqgu........",
    ".....gqvkkvqqaap....",
    "...maqkddddkvvqgu...",
    ".fggvkddddddddkvga..",
    ".gqkdddddhwdddddvg..",
    "agkdddddeixdddddkgf.",
    "uqdwwwwwiiihwwwwkg..",
    "uvdwwwsxiiiiswwwma..",
    "pqdwwxrrrrrrriwwmuf.",
    ".umwworrrrrrrrwwwaa.",
    ".pmllljrbbbrjlllwmg.",
    ".gmlllllbbbslllllag.",
    ".gmlllllobrllllltua.",
    ".gancccccjccccntagf.",
    ".pgpnncccccccnpuuf..",
    "..agaptnccccnppf....",
    "...fpppatnntpg......",
    ".......puaaugf......",
    "........fpapf.......",
];
const COLORS: [(u8, u8, u8); 24] = [(174, 205, 246), (8, 28, 109), (69, 117, 246), (81, 202, 251), (26, 112, 150), (127, 159, 221), (209, 237, 253), (48, 153, 202), (8, 67, 111), (36, 86, 183), (120, 219, 251), (63, 141, 250), (131, 192, 250), (99, 136, 248), (23, 65, 152), (161, 187, 239), (180, 235, 252), (9, 47, 113), (39, 116, 191), (122, 157, 249), (192, 221, 249), (151, 229, 252), (64, 176, 251), (17, 86, 136)];
/// the word: which quarters of a character are filled in
const WORD: [&str; 5] = [
    "00000000000000000000000000000000000000ef000000000",
    "ef000fd0ffefffd0ffefffcefffd08ef3fd40ffff58e73bf4",
    "ff000ff0ff000ff0ff000ff000ff0ffcccff00ff000ccccff",
    "ff000ff0ff000ff0ff000ff000ff0ff0000000ff00ff000ff",
    "bfdc7ff0ff000ff0ff000ff000ff03fdcef100bfc4bfdc7ff",
];
const QUARTERS: [char; 16] = [' ', '▘', '▝', '▀', '▖', '▌', '▞', '▛', '▗', '▚', '▐', '▜', '▄', '▙', '▟', '█'];

/// the logo's blue, from 0 at the left to 1 at the right
pub fn blue(t: f32) -> Color {
    let (a, b, c) = (Color::Rgb(94, 231, 247), Color::Rgb(54, 166, 255), Color::Rgb(74, 85, 242));
    if t < 0.5 { mix(a, b, t * 2.0) } else { mix(b, c, t * 2.0 - 1.0) }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Size {
    /// both next to each other
    Wide,
    /// the word under the picture
    Tall,
    Word,
    Mark,
    None,
}

impl Size {
    pub fn area(self) -> (usize, usize) {
        match self {
            Size::Wide => (73, 10),
            Size::Tall => (49, 16),
            Size::Word => (49, 5),
            Size::Mark => (20, 10),
            Size::None => (0, 0),
        }
    }
}

/// plain = no colors, so only the shape. glint = where the light is that goes over it, None = there's none right now
pub fn draw(g: &mut Grid, x0: usize, y0: usize, size: Size, glint: Option<i32>, plain: bool) {
    let lit = |x: usize, y: usize| glint.is_some_and(|g| (g..g + 3).contains(&(x as i32 + y as i32)));
    let (mark, word) = match size {
        Size::Wide => (Some(0), Some((24, 3))),
        Size::Tall => (Some(14), Some((0, 11))),
        Size::Word => (None, Some((0, 0))),
        Size::Mark => (Some(0), None),
        Size::None => (None, None),
    };
    if let Some(mx) = mark {
        for y in 0..10 {
            for x in 0..20 {
                let color = |row: usize| match MARK[row].as_bytes()[x] {
                    b'.' => None,
                    c => {
                        let (r, g, b) = COLORS[(c - b'a') as usize];
                        // the star in the middle is what's darkest
                        if plain && r as u32 + (g as u32) + (b as u32) < 300 {
                            return None;
                        }
                        let c = Color::Rgb(r, g, b);
                        Some(if lit(x + mx, y) { mix(c, Color::Rgb(255, 255, 255), 0.85) } else { c })
                    }
                };
                // filled in = the background, not a block: those have gaps between them when the terminal puts space between its lines
                let s = match (color(y * 2), color(y * 2 + 1)) {
                    (None, None) => continue,
                    (None, Some(b)) => Style::fg(b),
                    (Some(a), None) => Style::fg(a).flip(),
                    (Some(a), Some(b)) => Style::fg(b).on(a),
                };
                match (plain, color(y * 2).is_some(), color(y * 2 + 1).is_some()) {
                    (false, ..) => g.put(x0 + mx + x, y0 + y, "▄", s),
                    (_, false, false) => 0,
                    (_, true, true) => g.put(x0 + mx + x, y0 + y, " ", Style::default().flip()),
                    (_, up, _) => g.put(x0 + mx + x, y0 + y, if up { "▀" } else { "▄" }, Style::default()),
                };
            }
        }
    }
    if let Some((wx, wy)) = word {
        for (y, row) in WORD.iter().enumerate() {
            for (x, c) in row.chars().enumerate() {
                let q = c.to_digit(16).unwrap() as usize;
                let mut s = if lit(x + wx, y + wy) { Style::fg(blue(0.0)) } else { Style::default() }.bold();
                if q == 0 {
                    continue;
                }
                let c = if q & 3 == 3 {
                    s = s.flip();
                    QUARTERS[15 - q]
                } else {
                    QUARTERS[q]
                };
                g.put(x0 + wx + x, y0 + wy + y, c.encode_utf8(&mut [0; 4]), s);
            }
        }
    }
}

/// scrambled bytes that show up where you touch it. only ever where nothing is, so they go under everything
#[derive(Default)]
pub struct Bytes {
    w: usize,
    /// how many frames each one's still there
    hot: Vec<u8>,
    /// rings that get bigger: from where, and how far
    rings: Vec<(i32, i32, i32)>,
    seed: u32,
    /// everything's red after it went wrong
    pub red: bool,
}

impl Bytes {
    fn random(&mut self, n: u32) -> u32 {
        // xorshift
        let mut s = self.seed.max(1);
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        self.seed = s;
        (s >> 8) % n
    }

    pub fn busy(&self) -> bool {
        !self.rings.is_empty() || self.hot.iter().any(|h| *h > 0)
    }

    pub fn ring(&mut self, x: usize, y: usize) {
        if self.rings.len() < 4 {
            self.rings.push((x as i32, y as i32, 0));
        }
    }

    /// the mouse went over it
    pub fn touch(&mut self, x: usize, y: usize) {
        for y in y.saturating_sub(1)..y + 2 {
            for x in x.saturating_sub(3)..x + 4 {
                let n = 3 + self.random(9) as u8;
                if x < self.w {
                    if let Some(h) = self.hot.get_mut(y * self.w + x) {
                        *h = n;
                    }
                }
            }
        }
    }

    /// one frame further, and into every spot that's free
    pub fn draw(&mut self, g: &mut Grid, t: &Theme, logo: (usize, usize, usize, usize)) {
        if self.hot.len() != g.w * g.h || self.w != g.w {
            (self.w, self.hot) = (g.w, vec![0; g.w * g.h]);
        }
        for i in 0..self.rings.len() {
            let (rx, ry, at) = self.rings[i];
            for y in 0..g.h {
                for x in 0..g.w {
                    let (a, b) = ((x as i32 - rx).abs(), (y as i32 - ry).abs() * 2);
                    let d = a.max(b) + a.min(b) / 2;
                    if d <= at && d > at - 4 {
                        self.hot[y * g.w + x] = 1 + self.random(5) as u8;
                    }
                }
            }
            self.rings[i].2 += 4;
        }
        let far = (g.w + g.h * 2) as i32;
        self.rings.retain(|r| r.2 < far);
        let was = g.clone();
        for y in 0..g.h {
            for x in 0..g.w {
                let h = &mut self.hot[y * g.w + x];
                if *h == 0 {
                    continue;
                }
                *h -= 1;
                let strong = *h > 2;
                // words keep some space around them, the logo doesn't need any
                let on = (logo.0..logo.0 + logo.2).contains(&x) && (logo.1..logo.1 + logo.3).contains(&y);
                let free = if on { was.empty(x, y) } else { (x.saturating_sub(2)..x + 3).all(|x| x >= was.w || was.empty(x, y)) };
                if free {
                    let c = b"0123456789abcdef"[self.random(16) as usize] as char;
                    let color = if self.red { t.red } else if strong { blue(x as f32 / g.w as f32) } else if on { t.dim } else { t.low };
                    g.put(x, y, c.encode_utf8(&mut [0; 4]), Style::fg(color));
                }
            }
        }
    }
}
