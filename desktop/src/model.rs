//! 3d files: .obj (what unity's models get saved as), .stl and .glb. drawn without the graphics card, so it looks the same everywhere.
//! the files come out of somebody's app, so nothing in them gets believed
use crate::look::{mix, Look};
use eframe::egui::{self, pos2, Color32, Rect, Sense, Ui};
use std::collections::HashSet;

/// more triangles than this don't get shown
const MOST: usize = 2_000_000;
/// how many pixels all triangles of one picture may touch. more = a smaller picture, never a slower one
const WORK: f64 = 60e6;
/// how far away the camera is. the model always fits in a ball of 1, so nothing's ever behind the camera
const AWAY: f32 = 4.0;

type V = [f32; 3];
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

/// a triangle: its corners, and which way the surface looks at each
#[derive(Debug, Clone, PartialEq)]
struct Tri {
    p: [V; 3],
    n: [V; 3],
}

fn put(out: &mut Vec<Tri>, p: [V; 3], n: Option<[V; 3]>) -> Res<()> {
    if out.len() == MOST {
        return Err("it has over 2 million triangles");
    }
    if p.iter().flatten().any(|x| !x.is_finite()) {
        return Err(BROKEN);
    }
    let flat = unit(cross(sub(p[1], p[0]), sub(p[2], p[0])));
    let n = n.map_or([flat; 3], |n| n.map(unit)).map(|n| if n == [0.0; 3] { flat } else { n });
    out.push(Tri { p, n });
    Ok(())
}

/// nothing = not a kind of file that can be shown
fn read(name: &str, b: &[u8]) -> Option<Res<Vec<Tri>>> {
    let t = match name.rsplit('.').next()?.to_ascii_lowercase().as_str() {
        "obj" => obj(b),
        "stl" => stl(b),
        "glb" => glb(b),
        _ => return None,
    };
    Some(t.and_then(|t| if t.is_empty() { Err("there are no surfaces in it") } else { Ok(t) }))
}

fn obj(b: &[u8]) -> Res<Vec<Tri>> {
    let (mut at, mut look, mut out) = (vec![], vec![], vec![]);
    let mut face: Vec<(V, Option<V>)> = vec![];
    for line in b.split(|c| *c == b'\n') {
        let mut w = line.split(|c| c.is_ascii_whitespace()).filter(|w| !w.is_empty()).map(|w| std::str::from_utf8(w).unwrap_or(""));
        match w.next() {
            Some(k @ ("v" | "vn")) => {
                let mut v = [0.0; 3];
                for x in &mut v {
                    *x = w.next().and_then(|s| s.parse().ok()).ok_or(BROKEN)?;
                }
                if k == "v" { &mut at } else { &mut look }.push(v);
            }
            Some("f") => {
                face.clear();
                for c in w.take_while(|c| !c.starts_with('#')) {
                    // corner/texture/normal, counted from 1. less than 0 = from the end
                    let mut c = c.split('/');
                    let get = |s: &str, all: &[V]| {
                        let i: i64 = s.parse().ok()?;
                        all.get(usize::try_from(if i < 0 { all.len() as i64 + i } else { i - 1 }).ok()?).copied()
                    };
                    let p = c.next().and_then(|s| get(s, &at)).ok_or(BROKEN)?;
                    let n = match c.nth(1) {
                        None | Some("") => None,
                        Some(s) => Some(get(s, &look).ok_or(BROKEN)?),
                    };
                    face.push((p, n));
                }
                for i in 2..face.len() {
                    let t = [face[0], face[i - 1], face[i]];
                    put(&mut out, t.map(|c| c.0), t.iter().all(|c| c.1.is_some()).then(|| t.map(|c| c.1.unwrap())))?;
                }
            }
            _ => {}
        }
    }
    Ok(out)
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
            put(&mut out, [v(0), v(1), v(2)], None)?;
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
                let mut v = [0.0; 3];
                for x in &mut v {
                    *x = w.next().and_then(|s| s.parse().ok()).ok_or(BROKEN)?;
                }
                p.push(up(v));
            }
            Some("endfacet") => {
                put(&mut out, p[..].try_into().map_err(|_| BROKEN)?, None)?;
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
    Map(Vec<(String, J)>),
    /// true, false and null, nothing in here needs them
    Other,
}

impl J {
    fn get(&self, k: &str) -> Option<&J> {
        match self {
            J::Map(m) => m.iter().find(|x| x.0 == k).map(|x| &x.1),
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
            let (end, mut list, mut map) = (first + 2, vec![], vec![]);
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
                        map.push((k, json(b, at, deep - 1)?));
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
        } * if what == "VEC3" { 3 } else { 1 };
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

    fn points(&self, i: usize) -> Res<Vec<V>> {
        let (b, step, n, kind) = self.numbers(i, "VEC3")?;
        if kind != 5126 {
            return Err("it's packed in a way unmeta can't read yet");
        }
        Ok((0..n).map(|i| [0, 4, 8].map(|k| f32::from_le_bytes(b[i * step + k..][..4].try_into().unwrap()))).collect())
    }

    fn mesh(&self, i: usize, m: &M, out: &mut Vec<Tri>) -> Res<()> {
        // normals of something that got stretched need this one instead
        let side = [cross(m[1], m[2]), cross(m[2], m[0]), cross(m[0], m[1]), [0.0; 3]];
        for p in self.j.list("meshes").get(i).ok_or(BROKEN)?.list("primitives") {
            let mode = p.num("mode", 4)?;
            // lines and points
            if mode < 4 {
                continue;
            }
            let a = p.get("attributes").ok_or(BROKEN)?;
            let at = self.points(a.get("POSITION").and_then(J::whole).ok_or(BROKEN)?)?;
            let look = a.get("NORMAL").map(|n| self.points(n.whole().ok_or(BROKEN)?)).transpose()?;
            if look.as_ref().is_some_and(|l| l.len() != at.len()) {
                return Err(BROKEN);
            }
            let order: Vec<usize> = match p.get("indices") {
                None => (0..at.len()).collect(),
                Some(i) => {
                    let (b, step, n, kind) = self.numbers(i.whole().ok_or(BROKEN)?, "SCALAR")?;
                    (0..n).map(|i| &b[i * step..]).map(|b| match kind {
                        5121 => b[0] as usize,
                        5123 => u16::from_le_bytes([b[0], b[1]]) as usize,
                        _ => u32::from_le_bytes(b[..4].try_into().unwrap()) as usize,
                    }).collect()
                }
            };
            for i in 0..if mode == 4 { order.len() / 3 } else { order.len().saturating_sub(2) } {
                let t = match mode {
                    4 => [i * 3, i * 3 + 1, i * 3 + 2],
                    // a strip: every second one is the other way around
                    5 => [i + i % 2, i + 1 - i % 2, i + 2],
                    6 => [0, i + 1, i + 2],
                    _ => return Err(BROKEN),
                }.map(|k| order[k]);
                if t.iter().any(|k| *k >= at.len()) {
                    return Err(BROKEN);
                }
                put(out, t.map(|k| place(m, at[k])), look.as_ref().map(|l| t.map(|k| turn(&side, l[k]))))?;
            }
        }
        Ok(())
    }
}

fn glb(b: &[u8]) -> Res<Vec<Tri>> {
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
    let g = Glb { j: json(head, &mut 0, 64).ok_or(BROKEN)?, bin };
    // what it can't be read without. these only change colors
    let fine = |e: &J| matches!(e, J::Str(s) if s.starts_with("KHR_materials_") || s.starts_with("KHR_texture_") || s == "EXT_texture_webp");
    if !g.j.list("extensionsRequired").iter().all(fine) {
        return Err("it's packed in a way unmeta can't read yet");
    }
    let mut out = vec![];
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
            g.mesh(k.whole().ok_or(BROKEN)?, &m, &mut out)?;
        }
        todo.extend(n.list("children").iter().filter_map(J::whole).map(|k| (k, m)));
    }
    Ok(out)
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

/// how bright every pixel is, 0 = nothing there. can be smaller than asked for
fn draw(tris: &[Tri], cam: Cam, w: usize, h: usize) -> (Vec<f32>, usize, usize) {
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
    let (mut out, mut near) = (vec![0.0f32; w * h], vec![0.0f32; w * h]);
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
                    near[y * w + x] = z;
                    out[y * w + x] = (a * lit[0] + b * lit[1] + c * lit[2]).clamp(0.01, 1.0);
                }
            }
        }
    }
    (out, w, h)
}

/// the picture, with smooth edges when there's time for that
fn paint(tris: &[Tri], cam: Cam, w: usize, h: usize, fine: bool, color: impl Fn(f32) -> Color32) -> egui::ColorImage {
    let k = if fine { 2 } else { 1 };
    let (dots, mut w, mut h) = draw(tris, cam, w * k, h * k);
    // too much work, so it's smaller already
    let k = if w > 1 && h > 1 { k } else { 1 };
    let row = w;
    (w, h) = (w / k, h / k);
    let mut out = vec![Color32::TRANSPARENT; w * h];
    for (i, o) in out.iter_mut().enumerate() {
        let (mut n, mut sum) = (0, 0.0);
        for j in 0..k * k {
            let v = dots[(i / w * k + j / k) * row + i % w * k + j % k];
            if v > 0.0 {
                n += 1;
                sum += v;
            }
        }
        if n > 0 {
            *o = color(sum / n as f32).gamma_multiply(n as f32 / (k * k) as f32);
        }
    }
    egui::ColorImage { size: [w, h], source_size: egui::vec2(w as f32, h as f32), pixels: out }
}

pub struct Model {
    tris: Vec<Tri>,
    cam: Cam,
    drawn: Option<(egui::TextureHandle, Want)>,
    /// how coarse it is while moving, 1 = not at all. depends on how fast the computer is
    coarse: f32,
}

/// from where, how big, with smooth edges or not, and which color
type Want = (Cam, [usize; 2], bool, Color32);

impl Model {
    /// nothing = not a 3d file, or none that can be shown
    pub fn new(name: &str, b: &[u8], whole: bool) -> Option<Result<Model, String>> {
        let t = read(name, b)?;
        Some(if !whole { Err("it's too big") } else { t }.map(Model::from).map_err(|e| format!("can't show this one in 3d, {e}")))
    }

    /// moved to the middle, and everything fits in a ball of 1
    fn from(mut tris: Vec<Tri>) -> Model {
        let all = || tris.iter().flat_map(|t| t.p);
        let (lo, hi) = all().fold(([f32::MAX; 3], [f32::MIN; 3]), |(a, b), v| ([0, 1, 2].map(|i| a[i].min(v[i])), [0, 1, 2].map(|i| b[i].max(v[i]))));
        // halves first, both together can be too big for a number
        let mid = [0, 1, 2].map(|i| lo[i] / 2.0 + hi[i] / 2.0);
        let half = [0, 1, 2].map(|i| (hi[i] / 2.0 - lo[i] / 2.0) as f64);
        let size = half.iter().map(|x| x * x).sum::<f64>().sqrt();
        for p in tris.iter_mut().flat_map(|t| &mut t.p) {
            *p = [0, 1, 2].map(|i| if size > 0.0 { ((p[i] as f64 - mid[i] as f64) / size) as f32 } else { 0.0 });
        }
        Model { tris, cam: START, drawn: None, coarse: 1.0 }
    }

    pub fn about(&self) -> String {
        let (n, mut s) = (self.tris.len().to_string(), String::new());
        for (i, c) in n.chars().enumerate() {
            if i > 0 && (n.len() - i) % 3 == 0 {
                s.push(',');
            }
            s.push(c);
        }
        format!("{s} triangle{}", if n == "1" { "" } else { "s" })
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
            let img = paint(&self.tris, self.cam, size[0], size[1], !moving, |v| mix(Color32::from_rgb(0x10, 0x14, 0x20), base, v));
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

    fn square() -> Vec<Tri> {
        let (a, b, c, d) = ([-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [1.0, 1.0, 0.0], [-1.0, 1.0, 0.0]);
        [[a, b, c], [a, c, d]].map(|p| Tri { p, n: [[0.0, 0.0, 1.0]; 3] }).to_vec()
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
        for (name, good) in [("a.obj", SQUARE.as_bytes().to_vec()), ("a.stl", square_stl()), ("a.glb", square_glb())] {
            for i in 0..good.len() {
                let _ = read(name, &good[..i]).unwrap();
            }
            for _ in 0..20_000 {
                let mut b = good.clone();
                for _ in 0..1 + next(4) {
                    let i = next(b.len());
                    b[i] = if next(2) == 0 { next(256) as u8 } else { b"0123456789-/ e."[next(15)] };
                }
                if let Ok(t) = read(name, &b).unwrap() {
                    let m = Model::from(t);
                    assert!(m.tris.iter().flat_map(|t| t.p).flatten().all(|x| x.abs() < 1.001), "{:?}", String::from_utf8_lossy(&b));
                    draw(&m.tris, Cam { yaw: next(7) as f32, pitch: 1.0, zoom: 1.0 + next(40) as f32, x: next(40) as f32 - 20.0, y: 0.5 }, 16, 9);
                }
            }
        }
    }

    #[test]
    fn draws_what_is_in_front() {
        let front = Cam { yaw: 0.0, pitch: 0.0, zoom: 1.0, x: 0.0, y: 0.0 };
        let m = Model::from(square());
        let (p, w, h) = draw(&m.tris, front, 40, 20);
        assert_eq!((w, h), (40, 20));
        let full = |x: usize, y: usize| p[y * w + x] > 0.0;
        // in the middle, nothing around it, no hole where the two triangles meet
        assert!((6..14).all(|i| full(i + 10, i) && full(33 - i - 10 + 6, i)));
        assert!(!full(0, 10) && !full(39, 10) && !full(20, 0) && !full(20, 19));
        // one that's lit from the front and one behind it that looks away from the light: only the front one's there, whatever the order
        let mut two = square();
        two.extend(square().into_iter().map(|t| Tri { p: t.p.map(|p| [p[0], p[1], -1.0]), n: [[1.0, 0.0, 0.01]; 3] }));
        let there = draw(&Model::from(two.clone()).tris, front, 20, 20).0[10 * 20 + 10];
        two.reverse();
        assert_eq!(there, draw(&Model::from(two).tris, front, 20, 20).0[10 * 20 + 10]);
        assert!(there > 0.8, "{there}");
        let img = paint(&m.tris, front, 20, 20, true, |_| Color32::RED);
        assert_eq!((img.size, img.pixels[10 * 20 + 10], img.pixels[0]), ([20, 20], Color32::RED, Color32::TRANSPARENT));
    }

    /// so many big ones that it'd take minutes: gets smaller instead
    #[test]
    fn never_takes_forever() {
        let m = Model::from((0..300_000).flat_map(|_| square()).collect());
        let t = std::time::Instant::now();
        let (_, w, h) = draw(&m.tris, Cam { zoom: 40.0, ..START }, 1800, 1200);
        assert!(w < 40 && h < 40, "{w} {h}");
        assert!(t.elapsed().as_secs() < 20);
    }
}
