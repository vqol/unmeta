//! 3d files: .obj (what unity's models get saved as), .stl and .glb. drawn without the graphics card, so it looks the same everywhere.
//! the pictures on them come from inside the .glb, or from the files the .obj says. which picture is never a guess, except when one has the same name
//! the files come out of somebody's app, so nothing in them gets believed
use crate::look::{mix, Look};
use eframe::egui::{self, pos2, Color32, Rect, Sense, Ui};
use std::collections::{HashMap, HashSet};

/// more triangles than this don't get shown
const MOST: usize = 2_000_000;
/// how many pixels all triangles of one picture may touch. more = a smaller picture, never a slower one
const WORK: f64 = 60e6;
/// how far away the camera is. the model always fits in a ball of 1, so nothing's ever behind the camera
const AWAY: f32 = 4.0;

type V = [f32; 3];
type Uv = [f32; 2];
/// gets a file from where the model is: "../pictures/a.png"
pub type Beside<'a> = &'a dyn Fn(&str) -> Option<Vec<u8>>;
type Res<T> = Result<T, &'static str>;
const BROKEN: &str = "the file is broken";

fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: V, b: V) -> V {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// as long as 1. nothing when it doesn't point anywhere
fn unit(a: V) -> V {
    let big = a.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    if !(big > 0.0 && big.is_finite()) {
        return [0.0; 3];
    }
    let a = a.map(|x| x / big);
    let n = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    a.map(|x| x / n)
}

/// a triangle: its corners, which way the surface looks at each, where they are on the picture, and what it's made of
#[derive(Debug, Clone, PartialEq)]
struct Tri {
    p: [V; 3],
    n: [V; 3],
    t: [Uv; 3],
    of: Option<u32>,
}

/// what a surface is made of
#[derive(Debug, Clone, PartialEq)]
struct Stuff {
    color: V,
    pic: Option<usize>,
    /// parts of the picture that are more see-through than this are holes
    hole: Option<u8>,
}

/// a picture, and smaller and smaller ones of it for when it's far away. starts at the top
struct Pic(Vec<(usize, usize, Vec<[u8; 4]>)>);

#[derive(Default)]
struct Solid {
    tris: Vec<Tri>,
    stuff: Vec<Stuff>,
    pics: Vec<Pic>,
    /// pictures it wants that aren't there or can't be read
    missing: usize,
    /// the picture just has the same name
    guess: bool,
}

/// all pictures of one model together, in pixels
const ROOM: usize = 48 << 20;

impl Solid {
    fn pic(&mut self, b: Option<Vec<u8>>) -> Option<usize> {
        let pic = b.and_then(|b| Pic::read(&b)).filter(|p| self.pics.iter().map(Pic::pixels).sum::<usize>() + p.pixels() <= ROOM);
        match pic {
            Some(p) => self.pics.push(p),
            None => {
                self.missing += 1;
                return None;
            }
        }
        Some(self.pics.len() - 1)
    }
}

impl Pic {
    fn read(b: &[u8]) -> Option<Pic> {
        let mut r = image::ImageReader::new(std::io::Cursor::new(b)).with_guessed_format().ok()?;
        // a tiny file can claim to be huge
        let mut most = image::Limits::default();
        (most.max_image_width, most.max_image_height, most.max_alloc) = (Some(8192), Some(8192), Some(300 << 20));
        r.limits(most);
        let i = r.decode().ok()?;
        let i = if i.width().max(i.height()) > 2048 { i.thumbnail(2048, 2048) } else { i }.to_rgba8();
        Some(Pic::new(i.width() as usize, i.height() as usize, i.pixels().map(|p| p.0).collect()))
    }

    fn new(w: usize, h: usize, px: Vec<[u8; 4]>) -> Pic {
        let mut all = vec![(w, h, px)];
        while let Some((w, h, px)) = all.last().filter(|l| l.0.max(l.1) > 1) {
            let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
            let next = (0..nw * nh).map(|i| {
                let (x, y) = (i % nw * 2, i / nw * 2);
                let four = [(x, y), (x + 1, y), (x, y + 1), (x + 1, y + 1)].map(|(x, y)| px[y.min(h - 1) * w + x.min(w - 1)]);
                [0, 1, 2, 3].map(|c| (four.iter().map(|p| p[c] as u32).sum::<u32>() / 4) as u8)
            }).collect();
            all.push((nw, nh, next));
        }
        Pic(all)
    }

    fn pixels(&self) -> usize {
        self.0[0].2.len()
    }

    /// past the edge it starts over
    fn at(&self, level: usize, uv: Uv) -> [f32; 4] {
        let (w, h, px) = &self.0[level.min(self.0.len() - 1)];
        let (x, y) = ((uv[0] - uv[0].floor()) * *w as f32 - 0.5, (uv[1] - uv[1].floor()) * *h as f32 - 0.5);
        let (fx, fy) = (x - x.floor(), y - y.floor());
        let (x, y) = ((x.floor() + *w as f32) as usize, (y.floor() + *h as f32) as usize);
        let dot = |x: usize, y: usize| px[y % h * w + x % w];
        let (a, b, c, d) = (dot(x, y), dot(x + 1, y), dot(x, y + 1), dot(x + 1, y + 1));
        [0, 1, 2, 3].map(|i| (a[i] as f32 * (1.0 - fx) + b[i] as f32 * fx) * (1.0 - fy) + (c[i] as f32 * (1.0 - fx) + d[i] as f32 * fx) * fy)
    }
}

fn put(out: &mut Vec<Tri>, p: [V; 3], n: Option<[V; 3]>, t: [Uv; 3], of: Option<u32>) -> Res<()> {
    if out.len() == MOST {
        return Err("it has over 2 million triangles");
    }
    if p.iter().flatten().chain(t.iter().flatten()).any(|x| !x.is_finite()) {
        return Err(BROKEN);
    }
    let flat = unit(cross(sub(p[1], p[0]), sub(p[2], p[0])));
    let n = n.map_or([flat; 3], |n| n.map(unit)).map(|n| if n == [0.0; 3] { flat } else { n });
    out.push(Tri { p, n, t, of });
    Ok(())
}

/// nothing = not a kind of file that can be shown
fn read(name: &str, b: &[u8], beside: Beside) -> Option<Res<Solid>> {
    let t = match name.rsplit('.').next()?.to_ascii_lowercase().as_str() {
        "obj" => obj(b, name, beside),
        "stl" => stl(b).map(|tris| Solid { tris, ..Default::default() }),
        "glb" => glb(b, beside),
        _ => return None,
    };
    Some(t.and_then(|t| if t.tris.is_empty() { Err("there are no surfaces in it") } else { Ok(t) }))
}

/// the rest of a line after its first word. names can have spaces in them
fn rest(line: &str) -> &str {
    line.split_once(|c: char| c.is_ascii_whitespace()).map_or("", |x| x.1).trim()
}

fn three<'a>(mut w: impl Iterator<Item = &'a str>) -> Res<V> {
    let mut v = [0.0; 3];
    for x in &mut v {
        *x = w.next().and_then(|s| s.parse().ok()).ok_or(BROKEN)?;
    }
    Ok(v)
}

/// how much smaller and how far aside a picture is on it
type Fit = (Uv, Uv);

/// the file next to an .obj that says what's made of what. one that's broken only costs the colors
fn mtl(b: &[u8], s: &mut Solid, names: &mut HashMap<String, (u32, Fit)>, beside: Beside) {
    let mut had: HashMap<String, Option<usize>> = HashMap::new();
    let same = ([1.0, 1.0], [0.0, 0.0]);
    let mut on: Option<String> = None;
    for line in String::from_utf8_lossy(b).lines().map(str::trim) {
        let word = line.split_ascii_whitespace().next().unwrap_or("");
        if word == "newmtl" {
            let name = rest(line).to_string();
            names.insert(name.clone(), (s.stuff.len() as u32, same));
            s.stuff.push(Stuff { color: [1.0; 3], pic: None, hole: None });
            on = Some(name);
        }
        let Some((i, fit)) = on.as_ref().and_then(|n| names.get_mut(n)) else { continue };
        match word {
            "Kd" => {
                if let Ok(c) = three(rest(line).split_ascii_whitespace()) {
                    s.stuff[*i as usize].color = c.map(|x| x.clamp(0.0, 1.0));
                }
            }
            "map_Kd" => {
                let mut left = rest(line);
                while left.starts_with('-') {
                    let what = left.split_ascii_whitespace().next().unwrap_or("");
                    left = rest(left);
                    let mut n = vec![];
                    while let (Some(x), true) = (left.split_ascii_whitespace().next(), n.len() < 3 && !rest(left).is_empty()) {
                        // -s and -o have up to 3 numbers, -mm has 2, the others have one word
                        match (what, x.parse::<f32>()) {
                            ("-s" | "-o" | "-t", Ok(x)) if x.is_finite() => n.push(x),
                            ("-mm", Ok(_)) if n.len() < 2 => n.push(0.0),
                            ("-s" | "-o" | "-t" | "-mm", _) => break,
                            _ if n.is_empty() => n.push(0.0),
                            _ => break,
                        }
                        left = rest(left);
                    }
                    let two = |or: f32| [n.first().copied().unwrap_or(or), n.get(1).copied().unwrap_or(or)];
                    match what {
                        "-s" => fit.0 = two(1.0),
                        "-o" => fit.1 = two(0.0),
                        _ => {}
                    }
                }
                if !had.contains_key(left) {
                    let pic = s.pic(beside(left));
                    had.insert(left.into(), pic);
                }
                s.stuff[*i as usize].pic = had[left];
            }
            _ => {}
        }
    }
    // black times a picture is black. some programs write that when there's a picture
    for s in s.stuff.iter_mut().filter(|s| s.pic.is_some() && s.color == [0.0; 3]) {
        s.color = [1.0; 3];
    }
}

fn obj(b: &[u8], name: &str, beside: Beside) -> Res<Solid> {
    let (mut at, mut look, mut spot) = (vec![], vec![], vec![]);
    let mut face: Vec<(V, Option<V>, Option<Uv>)> = vec![];
    let (mut s, mut names, mut on, mut says) = (Solid::default(), HashMap::new(), None, false);
    let mut out = vec![];
    for line in b.split(|c| *c == b'\n') {
        let line = std::str::from_utf8(line).unwrap_or("");
        let mut w = line.split_ascii_whitespace();
        match w.next() {
            Some("v") => at.push(three(w)?),
            Some("vn") => look.push(three(w)?),
            Some("vt") => {
                let mut get = || w.next().and_then(|s| s.parse().ok());
                spot.push([get().ok_or(BROKEN)?, get().unwrap_or(0.0)]);
            }
            // every one of them costs time, and a real one has one
            Some("mtllib") if !says => {
                says = true;
                match beside(rest(line)) {
                    Some(m) => mtl(&m, &mut s, &mut names, beside),
                    None => s.missing += 1,
                }
            }
            Some("usemtl") => on = names.get(rest(line)).copied(),
            Some("f") => {
                face.clear();
                for c in w.take_while(|c| !c.starts_with('#')) {
                    // corner/picture/normal, counted from 1. less than 0 = from the end
                    fn get<T: Copy>(s: Option<&str>, all: &[T]) -> Res<Option<T>> {
                        let Some(s) = s.filter(|s| !s.is_empty()) else { return Ok(None) };
                        let i: i64 = s.parse().map_err(|_| BROKEN)?;
                        let i = usize::try_from(if i < 0 { all.len() as i64 + i } else { i - 1 }).map_err(|_| BROKEN)?;
                        all.get(i).copied().ok_or(BROKEN).map(Some)
                    }
                    let mut c = c.split('/');
                    let p = get(c.next(), &at)?.ok_or(BROKEN)?;
                    // a wrong spot on the picture doesn't change the shape
                    let t = get(c.next(), &spot).unwrap_or(None);
                    face.push((p, get(c.next(), &look)?, t));
                }
                let (of, fit) = on.map_or((None, ([1.0; 2], [0.0; 2])), |(i, f)| (Some(i), f));
                for i in 2..face.len() {
                    let t = [face[0], face[i - 1], face[i]];
                    // 0 is at the bottom of the picture in these
                    let uv = |t: Uv| [t[0] * fit.0[0] + fit.1[0], 1.0 - (t[1] * fit.0[1] + fit.1[1])];
                    let on = t.iter().all(|c| c.2.is_some());
                    put(&mut out, t.map(|c| c.0), t.iter().all(|c| c.1.is_some()).then(|| t.map(|c| c.1.unwrap())), t.map(|c| if on { uv(c.2.unwrap()) } else { [0.0; 2] }), of)?;
                }
            }
            _ => {}
        }
    }
    // it doesn't say anything, but there's a picture with its name
    if !says && !spot.is_empty() {
        let stem = name.rsplit('/').next().unwrap_or("").rsplit_once('.').map_or("", |x| x.0);
        let all: Vec<Vec<u8>> = ["png", "jpg", "jpeg", "webp", "tga", "bmp"].iter().filter_map(|e| beside(&format!("{stem}.{e}"))).collect();
        if let ([one], 0) = (&all[..], s.stuff.len()) {
            let pic = s.pic(Some(one.clone()));
            s.guess = pic.is_some();
            s.stuff.push(Stuff { color: [1.0; 3], pic, hole: None });
            out.iter_mut().for_each(|t: &mut Tri| t.of = Some(0));
        }
    }
    s.tris = out;
    Ok(s)
}

fn stl(b: &[u8]) -> Res<Vec<Tri>> {
    // up is z in these
    let up = |v: V| [v[0], v[2], -v[1]];
    let mut out = vec![];
    let n = b.get(80..84).map_or(0, |n| u32::from_le_bytes(n.try_into().unwrap()) as usize);
    // the ones that aren't text can start with "solid" too, but only they have exactly this size
    if n.checked_mul(50).and_then(|n| n.checked_add(84)) == Some(b.len()) {
        for t in b[84..].chunks_exact(50) {
            let v = |i: usize| up([0, 4, 8].map(|k| f32::from_le_bytes(t[12 + i * 12 + k..][..4].try_into().unwrap())));
            put(&mut out, [v(0), v(1), v(2)], None, [[0.0; 2]; 3], None)?;
        }
        return Ok(out);
    }
    if !b.trim_ascii_start().starts_with(b"solid") {
        return Err(BROKEN);
    }
    let mut p = vec![];
    for line in b.split(|c| *c == b'\n') {
        let Ok(line) = std::str::from_utf8(line) else { continue };
        let mut w = line.split_ascii_whitespace();
        match w.next() {
            Some("vertex") => {
                p.push(up(three(w)?));
            }
            Some("endfacet") => {
                put(&mut out, p[..].try_into().map_err(|_| BROKEN)?, None, [[0.0; 2]; 3], None)?;
                p.clear();
            }
            _ => {}
        }
    }
    Ok(out)
}

// ---- glb: a json that says what's in the block of numbers after it

#[derive(Debug, PartialEq)]
enum J {
    Num(f64),
    Str(String),
    List(Vec<J>),
    Map(HashMap<String, J>),
    /// true, false and null, nothing in here needs them
    Other,
}

impl J {
    fn get(&self, k: &str) -> Option<&J> {
        match self {
            J::Map(m) => m.get(k),
            _ => None,
        }
    }

    fn list(&self, k: &str) -> &[J] {
        match self.get(k) {
            Some(J::List(l)) => l,
            _ => &[],
        }
    }

    fn whole(&self) -> Option<usize> {
        match self {
            J::Num(n) if *n >= 0.0 && *n < 4e9 && n.fract() == 0.0 => Some(*n as usize),
            _ => None,
        }
    }

    /// a number that may be missing, but not wrong
    fn num(&self, k: &str, or: usize) -> Res<usize> {
        self.get(k).map_or(Ok(or), |n| n.whole().ok_or(BROKEN))
    }

    fn floats<const N: usize>(&self, k: &str, or: [f32; N]) -> Res<[f32; N]> {
        if self.get(k).is_none() {
            return Ok(or);
        }
        let l: Vec<f32> = self.list(k).iter().filter_map(|n| if let J::Num(n) = n { Some(*n as f32) } else { None }).collect();
        l.try_into().map_err(|_| BROKEN)
    }
}

fn json(b: &[u8], at: &mut usize, deep: usize) -> Option<J> {
    fn skip(b: &[u8], at: &mut usize) -> Option<u8> {
        while b.get(*at)?.is_ascii_whitespace() {
            *at += 1;
        }
        Some(b[*at])
    }
    fn text(b: &[u8], at: &mut usize) -> Option<String> {
        *at += 1;
        let from = *at;
        while *b.get(*at)? != b'"' {
            *at += if b[*at] == b'\\' { 2 } else { 1 };
        }
        *at += 1;
        // names with a \ in them stay like that, nothing gets looked up by those
        Some(String::from_utf8_lossy(&b[from..*at - 1]).into_owned())
    }
    if deep == 0 {
        return None;
    }
    let first = skip(b, at)?;
    match first {
        b'"' => text(b, at).map(J::Str),
        b'[' | b'{' => {
            let (end, mut list, mut map) = (first + 2, vec![], HashMap::new());
            *at += 1;
            if skip(b, at)? == end {
                *at += 1;
            } else {
                loop {
                    if first == b'{' {
                        if skip(b, at)? != b'"' {
                            return None;
                        }
                        let k = text(b, at)?;
                        if skip(b, at)? != b':' {
                            return None;
                        }
                        *at += 1;
                        let v = json(b, at, deep - 1)?;
                        map.entry(k).or_insert(v);
                    } else {
                        list.push(json(b, at, deep - 1)?);
                    }
                    let c = skip(b, at)?;
                    *at += 1;
                    if c == end {
                        break;
                    }
                    if c != b',' {
                        return None;
                    }
                }
            }
            Some(if first == b'{' { J::Map(map) } else { J::List(list) })
        }
        _ => {
            let from = *at;
            while b.get(*at).is_some_and(|c| c.is_ascii_alphanumeric() || b"+-.".contains(c)) {
                *at += 1;
            }
            match std::str::from_utf8(&b[from..*at]).ok()? {
                "true" | "false" | "null" => Some(J::Other),
                n => n.parse().ok().map(J::Num),
            }
        }
    }
}

/// 4 columns: where x, y and z go, and how far it moves
type M = [V; 4];

fn turn(m: &M, v: V) -> V {
    [0, 1, 2].map(|i| m[0][i] * v[0] + m[1][i] * v[1] + m[2][i] * v[2])
}

fn place(m: &M, v: V) -> V {
    let t = turn(m, v);
    [0, 1, 2].map(|i| t[i] + m[3][i])
}

fn matrix(n: &J) -> Res<M> {
    if n.get("matrix").is_some() {
        let m = n.floats("matrix", [0.0; 16])?;
        return Ok([0, 4, 8, 12].map(|i| [m[i], m[i + 1], m[i + 2]]));
    }
    let [x, y, z, w] = n.floats("rotation", [0.0, 0.0, 0.0, 1.0])?;
    let s = n.floats("scale", [1.0; 3])?;
    let r = [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + z * w), 2.0 * (x * z - y * w)],
        [2.0 * (x * y - z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z + x * w)],
        [2.0 * (x * z + y * w), 2.0 * (y * z - x * w), 1.0 - 2.0 * (x * x + y * y)],
    ];
    Ok([r[0].map(|v| v * s[0]), r[1].map(|v| v * s[1]), r[2].map(|v| v * s[2]), n.floats("translation", [0.0; 3])?])
}

struct Glb<'a> {
    j: J,
    bin: &'a [u8],
    /// pieces it went through so far. the same ones can be in there a million times, with nothing to draw in them
    pieces: std::cell::Cell<usize>,
}

impl Glb<'_> {
    /// where a list of numbers starts, how far apart they are, how many, and what kind
    fn numbers(&self, i: usize, what: &str) -> Res<(&[u8], usize, usize, usize)> {
        let a = self.j.list("accessors").get(i).ok_or(BROKEN)?;
        if a.get("sparse").is_some() {
            return Err("it's packed in a way unmeta can't read yet");
        }
        let (n, kind) = (a.num("count", 0)?, a.num("componentType", 0)?);
        let one = match kind {
            5121 => 1,
            5123 => 2,
            5125 | 5126 => 4,
            _ => return Err(BROKEN),
        } * match what {
            "VEC3" => 3,
            "VEC2" => 2,
            _ => 1,
        };
        if a.get("type") != Some(&J::Str(what.into())) {
            return Err(BROKEN);
        }
        let v = self.j.list("bufferViews").get(a.get("bufferView").and_then(J::whole).ok_or(BROKEN)?).ok_or(BROKEN)?;
        if v.num("buffer", 0)? != 0 {
            return Err("part of it is in another file");
        }
        let from = v.num("byteOffset", 0)?;
        let b = self.bin.get(from..from + v.num("byteLength", 0)?).ok_or(BROKEN)?;
        let b = b.get(a.num("byteOffset", 0)?..).ok_or(BROKEN)?;
        let step = v.num("byteStride", one)?;
        if step < one || step > 255 || n > 0 && (n - 1).checked_mul(step).and_then(|x| x.checked_add(one)).is_none_or(|x| x > b.len()) {
            return Err(BROKEN);
        }
        Ok((b, step, n, kind))
    }

    /// how many, and a way to get each. a thousand pieces can share one big list, so nobody copies it
    fn points(&self, i: usize) -> Res<(usize, impl Fn(usize) -> V + '_)> {
        let (b, step, n, kind) = self.numbers(i, "VEC3")?;
        if kind != 5126 {
            return Err("it's packed in a way unmeta can't read yet");
        }
        Ok((n, move |i| [0, 4, 8].map(|k| f32::from_le_bytes(b[i * step + k..][..4].try_into().unwrap()))))
    }

    /// where every corner is on the picture
    fn spots(&self, i: usize) -> Res<(usize, impl Fn(usize) -> Uv + '_)> {
        let (b, step, n, kind) = self.numbers(i, "VEC2")?;
        Ok((n, move |i| [0, 1].map(|k| {
            let b = &b[i * step..];
            match kind {
                5121 => b[k] as f32 / 255.0,
                5123 => u16::from_le_bytes([b[k * 2], b[k * 2 + 1]]) as f32 / 65535.0,
                5125 => f32::NAN, // not allowed, gets refused later
                _ => f32::from_le_bytes(b[k * 4..][..4].try_into().unwrap()),
            }
        })))
    }

    /// what's in the picture of this texture
    fn picture(&self, i: usize, beside: Beside) -> Option<Vec<u8>> {
        let t = self.j.list("textures").get(i)?;
        let webp = t.get("extensions").and_then(|e| e.get("EXT_texture_webp")).and_then(|e| e.get("source"));
        let p = self.j.list("images").get(webp.or(t.get("source"))?.whole()?)?;
        if let Some(J::Str(s)) = p.get("uri") {
            return if s.starts_with("data:") { None } else { beside(s) };
        }
        let v = self.j.list("bufferViews").get(p.get("bufferView")?.whole()?)?;
        let (from, len) = (v.num("byteOffset", 0).ok()?, v.num("byteLength", 0).ok()?);
        (v.num("buffer", 0) == Ok(0)).then(|| self.bin.get(from..from + len).map(<[u8]>::to_vec))?
    }

    /// colors and pictures, and for each which list of spots it uses and how those get moved
    fn stuff(&self, s: &mut Solid, beside: Beside) -> Vec<(usize, [f32; 6])> {
        let mut had: HashMap<usize, Option<usize>> = HashMap::new();
        let mut out = vec![];
        for m in self.j.list("materials") {
            let pbr = m.get("pbrMetallicRoughness").unwrap_or(&J::Other);
            let c = pbr.floats("baseColorFactor", [1.0f32; 4]).unwrap_or([1.0; 4]);
            let t = pbr.get("baseColorTexture");
            let i = t.and_then(|t| t.get("index")).and_then(J::whole);
            let pic = i.and_then(|i| *had.entry(i).or_insert_with(|| s.pic(self.picture(i, beside))));
            let hole = match m.get("alphaMode") {
                Some(J::Str(a)) if a == "MASK" => Some((m.floats("alphaCutoff", [0.5]).ok().or(if let Some(J::Num(n)) = m.get("alphaCutoff") { Some([*n as f32]) } else { None }).unwrap_or([0.5])[0] * 255.0) as u8),
                Some(J::Str(a)) if a == "BLEND" => Some(127),
                _ => None,
            };
            let to = t.and_then(|t| t.get("extensions")).and_then(|e| e.get("KHR_texture_transform"));
            let (mut set, mut fit) = (t.and_then(|t| t.num("texCoord", 0).ok()).unwrap_or(0), [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
            if let Some(to) = to {
                let (o, k) = (to.floats("offset", [0.0; 2]).unwrap_or([0.0; 2]), to.floats("scale", [1.0; 2]).unwrap_or([1.0; 2]));
                let (sin, cos) = if let Some(J::Num(n)) = to.get("rotation") { (*n as f32).sin_cos() } else { (0.0, 1.0) };
                fit = [cos * k[0], sin * k[1], -sin * k[0], cos * k[1], o[0], o[1]];
                set = to.num("texCoord", set).unwrap_or(set);
            }
            // colors are written down as light, not as what a screen shows
            s.stuff.push(Stuff { color: [c[0], c[1], c[2]].map(|x| x.clamp(0.0, 1.0).powf(1.0 / 2.2)), pic, hole });
            out.push((set, fit));
        }
        out
    }

    fn mesh(&self, i: usize, m: &M, stuff: &[(usize, [f32; 6])], out: &mut Vec<Tri>) -> Res<()> {
        // normals of something that got stretched need this one instead
        let side = [cross(m[1], m[2]), cross(m[2], m[0]), cross(m[0], m[1]), [0.0; 3]];
        for p in self.j.list("meshes").get(i).ok_or(BROKEN)?.list("primitives") {
            self.pieces.set(self.pieces.get() + 1);
            if self.pieces.get() > MOST {
                return Err("it's too big");
            }
            let mode = p.num("mode", 4)?;
            // lines and points
            if mode < 4 {
                continue;
            }
            let a = p.get("attributes").ok_or(BROKEN)?;
            let (count, at) = self.points(a.get("POSITION").and_then(J::whole).ok_or(BROKEN)?)?;
            let look = a.get("NORMAL").map(|n| self.points(n.whole().ok_or(BROKEN)?)).transpose()?;
            if look.as_ref().is_some_and(|l| l.0 != count) {
                return Err(BROKEN);
            }
            let of = p.get("material").and_then(J::whole).filter(|i| *i < stuff.len());
            let spot = match of.and_then(|i| Some((a.get(&format!("TEXCOORD_{}", stuff[i].0))?, stuff[i].1))) {
                Some((t, f)) => Some((self.spots(t.whole().ok_or(BROKEN)?)?, f)),
                None => None,
            };
            if spot.as_ref().is_some_and(|s| s.0.0 != count) {
                return Err(BROKEN);
            }
            let spot = |k: usize| spot.as_ref().map_or([0.0; 2], |((_, t), f)| {
                let [u, v] = t(k);
                [f[0] * u + f[1] * v + f[4], f[2] * u + f[3] * v + f[5]]
            });
            let order = p.get("indices").map(|i| self.numbers(i.whole().ok_or(BROKEN)?, "SCALAR")).transpose()?;
            let many = order.map_or(count, |o| o.2);
            let order = |i: usize| order.map_or(i, |(b, step, _, kind)| {
                let b = &b[i * step..];
                match kind {
                    5121 => b[0] as usize,
                    5123 => u16::from_le_bytes([b[0], b[1]]) as usize,
                    _ => u32::from_le_bytes(b[..4].try_into().unwrap()) as usize,
                }
            });
            for i in 0..if mode == 4 { many / 3 } else { many.saturating_sub(2) } {
                let t = match mode {
                    4 => [i * 3, i * 3 + 1, i * 3 + 2],
                    // a strip: every second one is the other way around
                    5 => [i + i % 2, i + 1 - i % 2, i + 2],
                    6 => [0, i + 1, i + 2],
                    _ => return Err(BROKEN),
                }.map(order);
                if t.iter().any(|k| *k >= count) {
                    return Err(BROKEN);
                }
                put(out, t.map(|k| place(m, at(k))), look.as_ref().map(|l| t.map(|k| turn(&side, l.1(k)))), t.map(spot), of.map(|i| i as u32))?;
            }
        }
        Ok(())
    }
}

fn glb(b: &[u8], beside: Beside) -> Res<Solid> {
    let word = |i: usize| b.get(i..i + 4).map(|w| u32::from_le_bytes(w.try_into().unwrap()) as usize).ok_or(BROKEN);
    if !b.starts_with(b"glTF") || word(4)? != 2 || word(16)? != 0x4e4f_534a {
        return Err(BROKEN);
    }
    let n = word(12)?;
    let head = b.get(20..20 + n).ok_or(BROKEN)?;
    if n > 16 << 20 {
        return Err("it's too big");
    }
    let bin = if b.len() > 28 + n && word(24 + n)? == 0x004e_4942 { b.get(28 + n..28 + n + word(20 + n)?).ok_or(BROKEN)? } else { &[] };
    let g = Glb { j: json(head, &mut 0, 64).ok_or(BROKEN)?, bin, pieces: Default::default() };
    // what it can't be read without. these only change colors
    let fine = |e: &J| matches!(e, J::Str(s) if s.starts_with("KHR_materials_") || s.starts_with("KHR_texture_") || s == "EXT_texture_webp");
    if !g.j.list("extensionsRequired").iter().all(fine) {
        return Err("it's packed in a way unmeta can't read yet");
    }
    let (mut s, mut out) = (Solid::default(), vec![]);
    let stuff = g.stuff(&mut s, beside);
    let nodes = g.j.list("nodes");
    let start: Vec<usize> = match g.j.list("scenes").get(g.j.num("scene", 0)?) {
        Some(s) => s.list("nodes").iter().filter_map(J::whole).collect(),
        None => {
            let kids: HashSet<usize> = nodes.iter().flat_map(|n| n.list("children")).filter_map(J::whole).collect();
            (0..nodes.len()).filter(|i| !kids.contains(i)).collect()
        }
    };
    let same: M = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0; 3]];
    let mut todo: Vec<(usize, M)> = start.into_iter().map(|i| (i, same)).collect();
    let mut seen = HashSet::new();
    while let Some((i, up)) = todo.pop() {
        // everything's only allowed to be in one place, so this also can't go in circles
        if !seen.insert(i) {
            return Err(BROKEN);
        }
        let n = nodes.get(i).ok_or(BROKEN)?;
        let m = matrix(n)?;
        let m = [turn(&up, m[0]), turn(&up, m[1]), turn(&up, m[2]), place(&up, m[3])];
        if let Some(k) = n.get("mesh") {
            g.mesh(k.whole().ok_or(BROKEN)?, &m, &stuff, &mut out)?;
        }
        todo.extend(n.list("children").iter().filter_map(J::whole).map(|k| (k, m)));
    }
    s.tris = out;
    Ok(s)
}

// ---- drawing

#[derive(Clone, Copy, PartialEq, Debug)]
struct Cam {
    yaw: f32,
    pitch: f32,
    zoom: f32,
    /// how far it got pushed aside, 1 = half of the picture
    x: f32,
    y: f32,
}

const START: Cam = Cam { yaw: 0.6, pitch: 0.4, zoom: 1.0, x: 0.0, y: 0.0 };

/// see-through where nothing is. plain = the color of what doesn't say any. can be smaller than asked for
fn draw(s: &Solid, cam: Cam, w: usize, h: usize, plain: Color32) -> (Vec<Color32>, usize, usize) {
    let tris = &s.tris;
    let ((sy, cy), (sp, cp)) = (cam.yaw.sin_cos(), cam.pitch.sin_cos());
    let spin = |v: V| {
        let (x, z) = (v[0] * cy + v[2] * sy, v[2] * cy - v[0] * sy);
        [x, v[1] * cp - z * sp, v[1] * sp + z * cp]
    };
    // on a picture that's 2 high, nearer = bigger last number
    let flat = |v: V| {
        let v = spin(v);
        let by = cam.zoom * (AWAY * AWAY - 1.0).sqrt() * 0.92 / (AWAY - v[2]);
        [v[0] * by + cam.x, -v[1] * by + cam.y, 1.0 / (AWAY - v[2])]
    };
    let dots: Vec<[V; 3]> = tris.iter().map(|t| t.p.map(flat)).collect();
    let span = |t: &[V; 3], k: usize, side: f32| {
        let (a, b) = (t[0][k].min(t[1][k]).min(t[2][k]).max(-side), t[0][k].max(t[1][k]).max(t[2][k]).min(side));
        (b >= a).then_some((a, b))
    };
    let shape = |w: usize, h: usize| (w.min(h) as f32 / 2.0, w as f32 / 2.0, h as f32 / 2.0);
    let (r, hw, hh) = shape(w, h);
    let work: f64 = dots.iter().filter_map(|t| {
        let ((a, b), (c, d)) = (span(t, 0, hw / r)?, span(t, 1, hh / r)?);
        Some(((b - a) * r + 1.0) as f64 * ((d - c) * r + 1.0) as f64)
    }).sum();
    let less = (WORK / work.max(1.0)).sqrt().min(1.0);
    let (w, h) = (((w as f64 * less) as usize).max(1), ((h as f64 * less) as usize).max(1));
    let (r, hw, hh) = shape(w, h);
    let (mut out, mut near) = (vec![Color32::TRANSPARENT; w * h], vec![0.0f32; w * h]);
    for (t, d) in tris.iter().zip(&dots) {
        let (Some((x0, x1)), Some((y0, y1))) = (span(d, 0, hw / r), span(d, 1, hh / r)) else { continue };
        let q = d.map(|v| [v[0] * r + hw, v[1] * r + hh, v[2]]);
        let area = (q[1][0] - q[0][0]) * (q[2][1] - q[0][1]) - (q[1][1] - q[0][1]) * (q[2][0] - q[0][0]);
        if area == 0.0 || !area.is_finite() {
            continue;
        }
        // the light comes from the left, above the camera. both sides of a surface get it
        let lit = t.n.map(|n| {
            let n = spin(n);
            let n = if n[2] < 0.0 { n.map(|x| -x) } else { n };
            0.25 + 0.75 * (n[0] * -0.35 + n[1] * 0.5 + n[2] * 0.79).max(0.0)
        });
        let stuff = t.of.and_then(|i| s.stuff.get(i as usize));
        let color = stuff.map_or([plain.r(), plain.g(), plain.b()].map(|c| c as f32), |s| s.color.map(|c| c * 255.0));
        let pic = stuff.and_then(|m| Some((s.pics.get(m.pic?)?, m.hole)));
        // how many of the picture's pixels go into one on the screen. every level has a quarter of them
        let level = pic.map_or(0, |(p, _)| {
            let (u, v) = (|a: usize, b: usize| t.t[a][0] - t.t[b][0], |a: usize, b: usize| t.t[a][1] - t.t[b][1]);
            let dots = (u(1, 0) * v(2, 0) - v(1, 0) * u(2, 0)).abs() * p.pixels() as f32;
            ((dots / area.abs()).max(1.0).log2() / 2.0).round() as usize
        });
        // over z they change in a straight line, that's what makes it look right on something that goes away from you
        let spot = [0, 1, 2].map(|i| t.t[i].map(|x| x * q[i][2]));
        let (from, to) = ((x0 * r + hw) as usize, ((x1 * r + hw) as usize).min(w - 1));
        // how much of each corner is in a pixel only depends on x and y in a straight line
        let edge = |a: V, b: V| (-(b[1] - a[1]) / area, (b[0] - a[0]) / area, a);
        let (ea, eb) = (edge(q[1], q[2]), edge(q[2], q[0]));
        for y in (y0 * r + hh) as usize..=((y1 * r + hh) as usize).min(h - 1) {
            let py = y as f32 + 0.5;
            let (ay, by) = (ea.1 * (py - ea.2[1]), eb.1 * (py - eb.2[1]));
            for x in from..=to {
                let px = x as f32 + 0.5;
                let (a, b) = (ay + ea.0 * (px - ea.2[0]), by + eb.0 * (px - eb.2[0]));
                let c = 1.0 - a - b;
                if a < 0.0 || b < 0.0 || c < 0.0 {
                    continue;
                }
                let z = a * q[0][2] + b * q[1][2] + c * q[2][2];
                if z > near[y * w + x] {
                    let mut to = color;
                    if let Some((p, hole)) = pic {
                        let px = p.at(level, [0, 1].map(|k| (a * spot[0][k] + b * spot[1][k] + c * spot[2][k]) / z));
                        if hole.is_some_and(|h| px[3] < h as f32) {
                            continue;
                        }
                        to = [0, 1, 2].map(|i| to[i] * px[i] / 255.0);
                    }
                    near[y * w + x] = z;
                    let v = (a * lit[0] + b * lit[1] + c * lit[2]).clamp(0.0, 1.0);
                    let [r, g, b] = [0, 1, 2].map(|i| (to[i] * v + [16.0, 20.0, 32.0][i] * (1.0 - v)) as u8);
                    out[y * w + x] = Color32::from_rgb(r, g, b);
                }
            }
        }
    }
    (out, w, h)
}

/// the picture, with smooth edges when there's time for that
fn paint(s: &Solid, cam: Cam, w: usize, h: usize, fine: bool, plain: Color32) -> egui::ColorImage {
    let k = if fine { 2 } else { 1 };
    let (dots, mut w, mut h) = draw(s, cam, w * k, h * k, plain);
    // too much work, so it's smaller already
    let k = if w > 1 && h > 1 { k } else { 1 };
    let row = w;
    (w, h) = (w / k, h / k);
    let mut out = vec![Color32::TRANSPARENT; w * h];
    for (i, o) in out.iter_mut().enumerate() {
        let (mut n, mut sum) = (0u32, [0u32; 3]);
        for j in 0..k * k {
            let v = dots[(i / w * k + j / k) * row + i % w * k + j % k];
            if v.a() > 0 {
                n += 1;
                sum = [sum[0] + v.r() as u32, sum[1] + v.g() as u32, sum[2] + v.b() as u32];
            }
        }
        if n > 0 {
            let [r, g, b] = sum.map(|c| (c / n) as u8);
            *o = Color32::from_rgb(r, g, b).gamma_multiply(n as f32 / (k * k) as f32);
        }
    }
    egui::ColorImage { size: [w, h], source_size: egui::vec2(w as f32, h as f32), pixels: out }
}

pub struct Model {
    s: Solid,
    cam: Cam,
    drawn: Option<(egui::TextureHandle, Want)>,
    /// how coarse it is while moving, 1 = not at all. depends on how fast the computer is
    coarse: f32,
}

/// from where, how big, with smooth edges or not, and which color
type Want = (Cam, [usize; 2], bool, Color32);

impl Model {
    /// nothing = not a 3d file, or none that can be shown
    pub fn new(name: &str, b: &[u8], whole: bool, beside: Beside) -> Option<Result<Model, String>> {
        let t = if whole { read(name, b, beside)? } else { read(name, &[], &|_| None).map(|_| Err("it's too big"))? };
        Some(t.map(Model::from).map_err(|e| format!("can't show this one in 3d, {e}")))
    }

    /// moved to the middle, and everything fits in a ball of 1
    fn from(mut s: Solid) -> Model {
        let all = || s.tris.iter().flat_map(|t| t.p);
        let (lo, hi) = all().fold(([f32::MAX; 3], [f32::MIN; 3]), |(a, b), v| ([0, 1, 2].map(|i| a[i].min(v[i])), [0, 1, 2].map(|i| b[i].max(v[i]))));
        // halves first, both together can be too big for a number
        let mid = [0, 1, 2].map(|i| lo[i] / 2.0 + hi[i] / 2.0);
        let half = [0, 1, 2].map(|i| (hi[i] / 2.0 - lo[i] / 2.0) as f64);
        let size = half.iter().map(|x| x * x).sum::<f64>().sqrt();
        for p in s.tris.iter_mut().flat_map(|t| &mut t.p) {
            *p = [0, 1, 2].map(|i| if size > 0.0 { ((p[i] as f64 - mid[i] as f64) / size) as f32 } else { 0.0 });
        }
        Model { s, cam: START, drawn: None, coarse: 1.0 }
    }

    pub fn about(&self) -> String {
        let (n, mut s) = (self.s.tris.len().to_string(), String::new());
        for (i, c) in n.chars().enumerate() {
            if i > 0 && (n.len() - i) % 3 == 0 {
                s.push(',');
            }
            s.push(c);
        }
        let many = |n: usize| format!("{n} picture{}", if n == 1 { "" } else { "s" });
        s += if n == "1" { " triangle" } else { " triangles" };
        match self.s.pics.len() {
            0 => {}
            _ if self.s.guess => s += ", the picture's just the one with the same name",
            n => s += &format!(", {}", many(n)),
        }
        if self.s.missing > 0 {
            s += &format!(", {} missing", many(self.s.missing));
        }
        s
    }

    pub fn show(&mut self, ui: &mut Ui, l: Look) {
        let (r, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Image, true, "3d model"));
        let half = (r.width().min(r.height()) / 2.0).max(1.0);
        let c = &mut self.cam;
        let d = resp.drag_delta();
        if resp.dragged_by(egui::PointerButton::Primary) && !ui.input(|i| i.modifiers.shift) {
            c.yaw = (c.yaw + d.x / half * 1.6) % std::f32::consts::TAU;
            c.pitch = (c.pitch + d.y / half * 1.6).clamp(-1.57, 1.57);
        } else if resp.dragged() {
            (c.x, c.y) = (c.x + d.x / half, c.y + d.y / half);
        }
        let mut moving = resp.dragged();
        if resp.hovered() {
            let by = ui.input(|i| (i.smooth_scroll_delta.y / 300.0).exp() * i.zoom_delta());
            if by != 1.0 && by.is_finite() {
                let to = (c.zoom * by).clamp(0.2, 40.0);
                // what's under the mouse stays there
                if let Some(m) = resp.hover_pos() {
                    let (m, k) = ((m - r.center()) / half, to / c.zoom);
                    (c.x, c.y) = (m.x - (m.x - c.x) * k, m.y - (m.y - c.y) * k);
                }
                c.zoom = to;
                moving = true;
            }
        }
        (c.x, c.y) = (c.x.clamp(-40.0, 40.0), c.y.clamp(-40.0, 40.0));
        if resp.double_clicked() {
            *c = START;
        }
        let by = ui.ctx().pixels_per_point();
        // a screen that's bigger than this gets it stretched a bit
        let less = (1800.0 / (r.width().max(r.height()) * by)).min(1.0) * by * if moving { self.coarse } else { 1.0 };
        let size = [((r.width() * less) as usize).max(1), ((r.height() * less) as usize).max(1)];
        let base = mix(Color32::from_gray(0xd8), l.accent, 0.3);
        let want = (self.cam, size, !moving, base);
        if self.drawn.as_ref().is_none_or(|d| d.1 != want) {
            let start = std::time::Instant::now();
            let img = paint(&self.s, self.cam, size[0], size[1], !moving, base);
            if moving {
                // 60 pictures a second would be 16
                let took = start.elapsed().as_secs_f32() * 1000.0;
                self.coarse = (self.coarse * (14.0 / took.max(1.0)).sqrt().clamp(0.7, 1.1)).clamp(0.3, 1.0);
            }
            let t = ui.ctx().load_texture("model", img, egui::TextureOptions::LINEAR);
            self.drawn = Some((t, want));
        }
        if moving && !resp.dragged() {
            // once more when it stopped, that one gets the smooth edges
            ui.ctx().request_repaint();
        }
        if let Some((t, _)) = &self.drawn {
            ui.painter().with_clip_rect(r).image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        if self.cam == START {
            ui.painter().text(r.center_bottom() - egui::vec2(0.0, 10.0), egui::Align2::CENTER_BOTTOM, "Drag to turn, scroll to zoom, shift + drag to move, double click to start over", l.font(12.0), l.dim);
        }
        resp.on_hover_cursor(if moving { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SQUARE: &str = "# hi\nv -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nvn 0 0 1\nf 1//1 2//1 3//1 4//1\n";

    fn read(name: &str, b: &[u8]) -> Option<Res<Vec<Tri>>> {
        super::read(name, b, &|_| None).map(|r| r.map(|s| s.tris))
    }

    fn model(tris: Vec<Tri>) -> Model {
        Model::from(Solid { tris, ..Default::default() })
    }

    fn square() -> Vec<Tri> {
        let (a, b, c, d) = ([-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [1.0, 1.0, 0.0], [-1.0, 1.0, 0.0]);
        [[a, b, c], [a, c, d]].map(|p| Tri { p, n: [[0.0, 0.0, 1.0]; 3], t: [[0.0; 2]; 3], of: None }).to_vec()
    }

    fn make_glb(json: &str, bin: &[u8]) -> Vec<u8> {
        let mut j = json.as_bytes().to_vec();
        j.resize(j.len().next_multiple_of(4), b' ');
        let mut o = b"glTF\x02\0\0\0".to_vec();
        for (b, k) in [(&j[..], b"JSON"), (bin, b"BIN\0")] {
            if k == b"JSON" {
                o.extend(((28 + j.len() + bin.len()) as u32).to_le_bytes());
            }
            o.extend((b.len() as u32).to_le_bytes());
            o.extend(k);
            o.extend(b);
        }
        o
    }

    /// the square, half as big, standing on its side in a node in a node
    fn square_glb() -> Vec<u8> {
        let mut bin: Vec<u8> = [0u16, 1, 2, 0, 2, 3].iter().flat_map(|n| n.to_le_bytes()).collect();
        bin.extend([[-1.0f32, -1.0, 0.0], [1.0, -1.0, 0.0], [1.0, 1.0, 0.0], [-1.0, 1.0, 0.0]].iter().flatten().flat_map(|n| n.to_le_bytes()));
        make_glb(r#"{"asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0]}],"nodes":[{"translation":[5,0,0],"children":[1]},{"mesh":0,"scale":[0.5,0.5,0.5],"name":"a \" b"}],
            "meshes":[{"primitives":[{"attributes":{"POSITION":1},"indices":0}]}],"accessors":[{"bufferView":0,"componentType":5123,"count":6,"type":"SCALAR"},{"bufferView":1,"componentType":5126,"count":4,"type":"VEC3"}],
            "bufferViews":[{"buffer":0,"byteLength":12},{"buffer":0,"byteOffset":12,"byteLength":48}],"buffers":[{"byteLength":60}]}"#, &bin)
    }

    fn square_stl() -> Vec<u8> {
        let mut b = b"solid but not text".to_vec();
        b.resize(80, 0);
        b.extend(2u32.to_le_bytes());
        for t in square() {
            b.extend([0; 12]);
            // z is up in there
            b.extend(t.p.iter().flat_map(|p| [p[0], -p[2], p[1]]).flat_map(|x| x.to_le_bytes()));
            b.extend([0; 2]);
        }
        b
    }

    #[test]
    fn reads_all_kinds() {
        let get = |n: &str, b: &[u8]| read(n, b).unwrap().unwrap();
        assert_eq!(get("a/b.OBJ", SQUARE.as_bytes()), square());
        assert_eq!(get("a.obj", b"v -1 -1 0 1\nv 1 -1 0\r\nv 1 1 0\nv -1 1 0\nf -4/7 -3/7 -2/7 -1/7 # x\n"), square());
        assert_eq!(get("a.stl", &square_stl()), square());
        let text: String = square().iter().map(|t| format!("facet normal 0 0 0\nouter loop\n{}endloop\nendfacet\n", t.p.map(|p| format!("  vertex {} {} {}\n", p[0], -p[2], p[1])).concat())).collect();
        assert_eq!(get("a.stl", format!("solid x\n{text}endsolid x\n").as_bytes()), square());
        let moved: Vec<Tri> = square().into_iter().map(|t| Tri { p: t.p.map(|p| [p[0] / 2.0 + 5.0, p[1] / 2.0, 0.0]), ..t }).collect();
        assert_eq!(get("a.glb", &square_glb()), moved);
        assert!(read("a.txt", b"").is_none());
    }

    #[test]
    fn a_quarter_turn_in_a_glb() {
        let mut at = 0;
        let j = json(br#"{"rotation":[0,0,0.70710678,0.70710678],"translation":[1,2,3]}"#, &mut at, 9).unwrap();
        let p = place(&matrix(&j).unwrap(), [1.0, 0.0, 0.0]);
        assert!(sub(p, [1.0, 3.0, 3.0]).iter().all(|x| x.abs() < 1e-5), "{p:?}");
    }

    #[test]
    fn broken_ones_say_so() {
        let bad = |n: &str, b: &[u8]| read(n, b).unwrap().unwrap_err();
        for b in ["v 1 2\n", "f 1 2 3\n", "v 0 0 0\nf 1 1 0\n", "v 0 0 nan\nf 1 1 1\n", "v 0 0 0\nf 1//1 1//1 1//1\n", "v 0 0 0\nf -9223372036854775808 1 1\n"] {
            assert_eq!(bad("a.obj", b.as_bytes()), BROKEN, "{b}");
        }
        assert_eq!(bad("a.obj", b"v 0 0 0\n"), "there are no surfaces in it");
        assert_eq!(bad("a.obj", format!("v 0 0 0\nf{}", " 1".repeat(MOST + 3)).as_bytes()), "it has over 2 million triangles");
        assert!(json(&vec![b'['; 1 << 20], &mut 0, 64).is_none());
        // goes in circles
        let s = String::from_utf8_lossy(&square_glb()).replace("\"mesh\":0,", "\"children\":[0],").into_bytes();
        assert!(read("a.glb", &s).unwrap().is_err());
        assert!(read("a.glb", &make_glb(r#"{"nodes":[{"children":[1]},{"children":[1]}],"scenes":[{"nodes":[0]}]}"#, &[])).unwrap().is_err());
    }

    /// red green
    /// blue white, and that last one's see-through
    fn four() -> Vec<u8> {
        let mut b = vec![];
        let px = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [255, 255, 255, 0]];
        image::RgbaImage::from_fn(16, 16, |x, y| image::Rgba(px[(y / 8 * 2 + x / 8) as usize])).write_to(&mut std::io::Cursor::new(&mut b), image::ImageFormat::Png).unwrap();
        b
    }

    /// what's in the four corners from the front: up left, up right, down left, down right
    fn corners(s: Solid) -> [&'static str; 4] {
        let m = Model::from(s);
        let i = paint(&m.s, Cam { yaw: 0.0, pitch: 0.0, zoom: 1.0, x: 0.0, y: 0.0 }, 40, 40, true, Color32::BLACK);
        [(12, 12), (27, 12), (12, 27), (27, 27)].map(|(x, y)| {
            let p = i.pixels[y * 40 + x];
            match [p.r(), p.g(), p.b()].map(|c| c > 150) {
                _ if p.a() == 0 => "nothing",
                [true, false, false] => "red",
                [false, true, false] => "green",
                [false, false, true] => "blue",
                [true, true, true] => "white",
                _ => "dark",
            }
        })
    }

    const SPOTS: &str = "mtllib my things.mtl\nv -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nusemtl the wall\nf 1/1 2/2 3/3 4/4\n";

    #[test]
    fn pictures_on_an_obj() {
        let get = |mtl: &'static str, obj: &str| super::read("m/a.obj", obj.as_bytes(), &|n| match n {
            "my things.mtl" => Some(mtl.into()),
            "../p/b c.png" | "a.png" => Some(four()),
            _ => None,
        }).unwrap().unwrap();
        let all = ["red", "green", "blue", "white"];
        assert_eq!(corners(get("newmtl x\nKd 1 0 0\nnewmtl the wall\nKd 0 0 0\nmap_Kd ../p/b c.png\n", SPOTS)), all);
        // moved by half a picture, and options nobody needs
        assert_eq!(corners(get("newmtl the wall\r\nmap_Kd -clamp off -bm 1 -mm 0 1 -o 0.5 0 ../p/b c.png\r\n", SPOTS)), ["green", "red", "white", "blue"]);
        // twice as many of them, so every corner has all four
        let s = get("newmtl the wall\nmap_Kd -s 2 2 2 ../p/b c.png\n", SPOTS);
        assert_eq!(s.tris[0].t, [[0.0, 1.0], [2.0, 1.0], [2.0, -1.0]]);
        assert_eq!(corners(get("newmtl the wall\nKd 0 1 0\n", SPOTS)), ["green"; 4]);
        // one that isn't there: no color for it, and it says so
        let s = get("newmtl the wall\nmap_Kd nope.png\n", SPOTS);
        assert_eq!((s.missing, s.pics.len()), (1, 0));
        assert!(Model::from(s).about().ends_with("2 triangles, 1 picture missing"));
        assert_eq!(get("", &SPOTS.replace("my things", "other")).missing, 1);
        // says nothing at all, but there's one with the same name
        let s = get("", &SPOTS.replace("mtllib", "#"));
        assert!(s.guess);
        assert_eq!(corners(s), all);
        assert!(!get("", SQUARE).guess);
    }

    fn glb_with(material: &str, uv: [Uv; 4]) -> Vec<u8> {
        let mut bin: Vec<u8> = [0u16, 1, 2, 0, 2, 3].iter().flat_map(|n| n.to_le_bytes()).collect();
        bin.extend([[-1.0f32, -1.0, 0.0], [1.0, -1.0, 0.0], [1.0, 1.0, 0.0], [-1.0, 1.0, 0.0]].iter().flatten().flat_map(|n| n.to_le_bytes()));
        bin.extend(uv.iter().flatten().flat_map(|n| n.to_le_bytes()));
        let p = four();
        bin.extend(&p);
        bin.resize(bin.len().next_multiple_of(4), 0);
        make_glb(&format!(r#"{{"nodes":[{{"mesh":0}}],"materials":[{{"name":"no"}},{{{material}}}],"textures":[{{"source":0}}],"images":[{{"bufferView":3,"mimeType":"image/png"}}],
            "meshes":[{{"primitives":[{{"attributes":{{"POSITION":1,"TEXCOORD_0":2}},"indices":0,"material":1}}]}}],"accessors":[{{"bufferView":0,"componentType":5123,"count":6,"type":"SCALAR"}},
            {{"bufferView":1,"componentType":5126,"count":4,"type":"VEC3"}},{{"bufferView":2,"componentType":5126,"count":4,"type":"VEC2"}}],
            "bufferViews":[{{"byteLength":12}},{{"byteOffset":12,"byteLength":48}},{{"byteOffset":60,"byteLength":32}},{{"byteOffset":92,"byteLength":{}}}]}}"#, p.len()), &bin)
    }

    #[test]
    fn pictures_in_a_glb() {
        let uv = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
        let get = |m: &str| super::read("a.glb", &glb_with(m, uv), &|_| None).unwrap().unwrap();
        assert_eq!(corners(get(r#""pbrMetallicRoughness":{"baseColorTexture":{"index":0}}"#)), ["red", "green", "blue", "white"]);
        // only red gets through, and the see-through part is a hole
        assert_eq!(corners(get(r#""alphaMode":"MASK","alphaCutoff":0.3,"pbrMetallicRoughness":{"baseColorTexture":{"index":0},"baseColorFactor":[1,0,0,1]}"#)), ["red", "dark", "dark", "nothing"]);
        assert_eq!(corners(get(r#""pbrMetallicRoughness":{"baseColorTexture":{"index":0,"extensions":{"KHR_texture_transform":{"offset":[0.5,0]}}}}"#)), ["green", "red", "white", "blue"]);
        assert_eq!(corners(get(r#""pbrMetallicRoughness":{"baseColorFactor":[0,0,1,1]}"#)), ["blue"; 4]);
        let s = get(r#""pbrMetallicRoughness":{"baseColorTexture":{"index":7}}"#);
        assert_eq!((s.missing, s.tris.len()), (1, 2));
    }

    /// change, cut and mix up good files. none of it may panic or hang
    #[test]
    fn broken_in_every_way() {
        let mut seed = 1u64;
        let mut next = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        for (name, good) in [("a.obj", SQUARE.as_bytes().to_vec()), ("a.stl", square_stl()), ("a.glb", square_glb()), ("a.glb", glb_with(r#""pbrMetallicRoughness":{"baseColorTexture":{"index":0}}"#, [[0.0; 2]; 4]))] {
            for i in 0..good.len() {
                let _ = read(name, &good[..i]).unwrap();
            }
            for _ in 0..20_000 {
                let mut b = good.clone();
                for _ in 0..1 + next(4) {
                    let i = next(b.len());
                    b[i] = if next(2) == 0 { next(256) as u8 } else { b"0123456789-/ e."[next(15)] };
                }
                if let Ok(t) = super::read(name, &b, &|_| None).unwrap() {
                    let m = Model::from(t);
                    assert!(m.s.tris.iter().flat_map(|t| t.p).flatten().all(|x| x.abs() < 1.001), "{:?}", String::from_utf8_lossy(&b));
                    draw(&m.s, Cam { yaw: next(7) as f32, pitch: 1.0, zoom: 1.0 + next(40) as f32, x: next(40) as f32 - 20.0, y: 0.5 }, 16, 9, Color32::WHITE);
                }
            }
        }
    }

    #[test]
    fn draws_what_is_in_front() {
        let front = Cam { yaw: 0.0, pitch: 0.0, zoom: 1.0, x: 0.0, y: 0.0 };
        let m = model(square());
        let (p, w, h) = draw(&m.s, front, 40, 20, Color32::WHITE);
        assert_eq!((w, h), (40, 20));
        let full = |x: usize, y: usize| p[y * w + x].a() > 0;
        // in the middle, nothing around it, no hole where the two triangles meet
        assert!((6..14).all(|i| full(i + 10, i) && full(33 - i - 10 + 6, i)));
        assert!(!full(0, 10) && !full(39, 10) && !full(20, 0) && !full(20, 19));
        // one that's lit from the front and one behind it that looks away from the light: only the front one's there, whatever the order
        let mut two = square();
        two.extend(square().into_iter().map(|t| Tri { p: t.p.map(|p| [p[0], p[1], -1.0]), n: [[1.0, 0.0, 0.01]; 3], ..t }));
        let there = draw(&model(two.clone()).s, front, 20, 20, Color32::WHITE).0[10 * 20 + 10];
        two.reverse();
        assert_eq!(there, draw(&model(two).s, front, 20, 20, Color32::WHITE).0[10 * 20 + 10]);
        assert!(there.r() > 200, "{there:?}");
        let img = paint(&m.s, front, 20, 20, true, Color32::RED);
        let mid = img.pixels[10 * 20 + 10];
        assert_eq!((img.size, mid.r() > 200 && mid.g() < 20, img.pixels[0]), ([20, 20], true, Color32::TRANSPARENT));
    }

    /// so many big ones that it'd take minutes: gets smaller instead
    #[test]
    fn never_takes_forever() {
        let m = model((0..300_000).flat_map(|_| square()).collect());
        let t = std::time::Instant::now();
        let (_, w, h) = draw(&m.s, Cam { zoom: 40.0, ..START }, 1800, 1200, Color32::WHITE);
        assert!(w < 40 && h < 40, "{w} {h}");
        assert!(t.elapsed().as_secs() < 20);
    }

    /// lots of pieces that share one big list of corners, and lots of things in there twice
    #[test]
    fn a_few_bytes_cant_keep_it_busy() {
        let corners = 200_000;
        let mut bin: Vec<u8> = [0u16, 1, 2, 0].iter().flat_map(|n| n.to_le_bytes()).collect();
        bin.extend((0..corners * 3).flat_map(|n| ((n % 7) as f32).to_le_bytes()));
        let make = |pieces: usize, nodes: usize, index: usize| {
            let piece = format!(r#"{{"attributes":{{"POSITION":1,"NORMAL":1}},"indices":{index}}}"#);
            make_glb(&format!(r#"{{"nodes":[{}],"meshes":[{{"primitives":[{}]}}],"accessors":[{{"bufferView":0,"componentType":5123,"count":3,"type":"SCALAR"}},
                {{"bufferView":1,"componentType":5126,"count":{corners},"type":"VEC3"}},{{"bufferView":0,"componentType":5123,"count":0,"type":"SCALAR"}}],
                "bufferViews":[{{"byteLength":8}},{{"byteOffset":8,"byteLength":{}}}]}}"#, vec![r#"{"mesh":0}"#; nodes].join(","), vec![&piece[..]; pieces].join(","), corners * 12), &bin)
        };
        let t = std::time::Instant::now();
        assert_eq!(super::read("a.glb", &make(20_000, 1, 0), &|_| None).unwrap().unwrap().tris.len(), 20_000);
        assert!(super::read("a.glb", &make(20_000, 20_000, 2), &|_| None).unwrap().is_err());
        assert!(t.elapsed().as_secs() < 10, "{:?}", t.elapsed());
    }
}
