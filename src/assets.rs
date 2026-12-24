//! --assets: the pictures, 3d models, sounds and texts of an app as normal files.
//! most apps just have them lying around, those get copied. unity packs them: a bundle (compressed, sometimes) has "serialized
//! files" in it, those have objects, and every kind of object has its own row of fields that's a bit different in every version.
//! an object only gets saved when that row ends exactly where the object ends and the sizes in it fit each other
use crate::{apk, code::Folder, threads};
use std::{borrow::Cow, cell::{Cell, RefCell}, collections::{BTreeMap, HashMap, HashSet}, fmt::Write, ops::Deref, rc::Rc, sync::atomic::{AtomicUsize, Ordering::Relaxed}};

/// (year, minor). unity 6 is 6000
type Version = (u32, u32);
type Why = &'static str;

const BROKEN: Why = "didn't add up";
const OTHER: Why = "are in a format it can't read yet";
const FAR: Why = "had their data in a file that isn't there";

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
    big: bool,
}

impl<'a> Reader<'a> {
    fn new(b: &'a [u8], big: bool) -> Self {
        Reader { b, at: 0, big }
    }
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let r = self.b.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(r)
    }
    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }
    fn u16(&mut self) -> Option<u16> {
        let b = self.take(2)?.try_into().unwrap();
        Some(if self.big { u16::from_be_bytes(b) } else { u16::from_le_bytes(b) })
    }
    fn u32(&mut self) -> Option<u32> {
        let b = self.take(4)?.try_into().unwrap();
        Some(if self.big { u32::from_be_bytes(b) } else { u32::from_le_bytes(b) })
    }
    fn u64(&mut self) -> Option<u64> {
        let b = self.take(8)?.try_into().unwrap();
        Some(if self.big { u64::from_be_bytes(b) } else { u64::from_le_bytes(b) })
    }
    fn align(&mut self, n: usize) -> Option<()> {
        let to = self.at.next_multiple_of(n);
        self.take(to - self.at).map(|_| ())
    }
    /// 0 at the end
    fn cstr(&mut self) -> Option<String> {
        let n = self.b.get(self.at..)?.iter().position(|c| *c == 0)?;
        let s = String::from_utf8_lossy(self.take(n)?).into_owned();
        self.at += 1;
        Some(s)
    }
    /// how many first, then that many things of that size
    fn list(&mut self, size: usize) -> Option<&'a [u8]> {
        let n = self.u32()? as usize;
        self.take(n.checked_mul(size)?)
    }
    /// bytes with their length in front, padded to 4 after
    fn bytes(&mut self) -> Option<&'a [u8]> {
        let b = self.list(1)?;
        self.align(4)?;
        Some(b)
    }
    fn string(&mut self) -> Option<String> {
        self.bytes().map(|b| String::from_utf8_lossy(b).into_owned())
    }
    fn done(&self) -> bool {
        self.at == self.b.len()
    }
}

// ---- bundles

struct Block {
    /// where it goes in the unpacked data
    at: u64,
    len: usize,
    from: usize,
    size: usize,
    how: u16,
}

struct Bundle {
    raw: Vec<u8>,
    blocks: Vec<Block>,
    version: String,
    /// name, where, how long
    files: Vec<(String, u64, u64)>,
    /// they can be gigabytes, so blocks only get unpacked when somebody needs them. this is the last one
    last: RefCell<(usize, Vec<u8>)>,
}

/// biggest block we'd believe. lz4 ones are 128 KB, but an lzma bundle is all one block
const MAX_BLOCK: usize = 1 << 30;

fn unpack(b: &[u8], len: usize, how: u16) -> Option<Vec<u8>> {
    let out = match how & 0x3f {
        0 => b.to_vec(),
        1 => {
            let mut out = vec![];
            let size = lzma_rs::decompress::UnpackedSize::UseProvided(Some(len as u64));
            let o = lzma_rs::decompress::Options { unpacked_size: size, memlimit: Some(MAX_BLOCK), allow_incomplete: false };
            lzma_rs::lzma_decompress_with_options(&mut std::io::Cursor::new(b), &mut out, &o).ok()?;
            out
        }
        2 | 3 => lz4(b, len)?,
        _ => return None,
    };
    (out.len() == len).then_some(out)
}

/// bits that are new, then a bit that was there before, over and over
fn lz4(b: &[u8], len: usize) -> Option<Vec<u8>> {
    // it can't grow more than 255 times, so a tiny block can't ask for a lot of memory
    let mut out = Vec::with_capacity(len.min(b.len().saturating_mul(255)));
    let mut r = Reader::new(b, false);
    let more = |r: &mut Reader, n: usize| -> Option<usize> {
        let mut n = n;
        if n == 15 {
            loop {
                let x = r.u8()?;
                n += x as usize;
                if x < 255 {
                    break;
                }
            }
        }
        Some(n)
    };
    loop {
        let t = r.u8()? as usize;
        let n = more(&mut r, t >> 4)?;
        out.extend_from_slice(r.take(n)?);
        if out.len() > len {
            return None;
        }
        if r.done() {
            return Some(out);
        }
        let back = r.u16()? as usize;
        let n = more(&mut r, t & 15)? + 4;
        let from = out.len().checked_sub(back).filter(|_| back > 0)?;
        if out.len() + n > len {
            return None;
        }
        for i in from..from + n {
            out.push(out[i]);
        }
    }
}

impl Bundle {
    fn read(raw: Vec<u8>) -> Result<Bundle, Why> {
        let mut r = Reader::new(&raw, true);
        if r.cstr().as_deref() != Some("UnityFS") {
            return Err("are in a very old kind of bundle");
        }
        let mut head = || {
            let n = r.u32()?;
            r.cstr()?;
            let version = r.cstr()?;
            r.u64()?;
            Some((n, version, r.u32()? as usize, r.u32()? as usize, r.u32()?))
        };
        let (n, version, size, len, flags) = head().ok_or(BROKEN)?;
        if flags & 0x1400 != 0 {
            return Err("are in an encrypted bundle");
        }
        let from = r.at;
        let rest = |gap: bool| {
            let mut r = Reader { b: &raw, at: from, big: true };
            if gap {
                r.align(16)?;
            }
            let list = if flags & 0x80 != 0 { raw.get(raw.len().checked_sub(size)?..)? } else { r.take(size)? };
            let list = unpack(list, (len <= 64 << 20).then_some(len)?, flags as u16)?;
            if flags & 0x200 != 0 {
                r.align(16)?;
            }
            let mut l = Reader::new(&list, true);
            l.take(16)?;
            let (mut at, mut from, mut blocks, mut files) = (0u64, r.at, vec![], vec![]);
            for _ in 0..l.u32()? {
                let (len, size, how) = (l.u32()? as usize, l.u32()? as usize, l.u16()?);
                raw.get(from..from.checked_add(size)?)?;
                blocks.push(Block { at, len: (len <= MAX_BLOCK).then_some(len)?, from, size, how });
                at += len as u64;
                from += size;
            }
            for _ in 0..l.u32()? {
                let (off, len) = (l.u64()?, l.u64()?);
                l.u32()?;
                (off.checked_add(len)? <= at).then_some(())?;
                files.push((l.cstr()?, off, len));
            }
            (!blocks.is_empty() && !files.is_empty()).then_some((blocks, files))
        };
        // some 2019.4 ones have the gap and still say 6. the wrong one doesn't add up
        let (blocks, files) = rest(n >= 7).or_else(|| rest(n < 7)).ok_or(BROKEN)?;
        Ok(Bundle { raw, blocks, version, files, last: RefCell::new((usize::MAX, vec![])) })
    }

    fn get(&self, at: u64, len: usize) -> Option<Vec<u8>> {
        let end = at.checked_add(len as u64)?;
        let mut out = vec![];
        for i in self.blocks.partition_point(|b| b.at + b.len as u64 <= at)..self.blocks.len() {
            let b = &self.blocks[i];
            if b.at >= end {
                break;
            }
            let mut last = self.last.borrow_mut();
            if last.0 != i {
                *last = (i, unpack(&self.raw[b.from..b.from + b.size], b.len, b.how)?);
            }
            out.extend_from_slice(&last.1[(at.max(b.at) - b.at) as usize..(end - b.at).min(b.len as u64) as usize]);
        }
        (out.len() == len).then_some(out)
    }
}

/// a file, loose or in a bundle
#[derive(Clone)]
enum Src {
    Whole(Rc<Vec<u8>>),
    In(Rc<Bundle>, u64, u64),
}

impl Src {
    fn len(&self) -> u64 {
        match self {
            Src::Whole(b) => b.len() as u64,
            Src::In(_, _, n) => *n,
        }
    }
    fn get(&self, at: u64, len: usize) -> Option<Cow<'_, [u8]>> {
        (at.checked_add(len as u64)? <= self.len()).then_some(())?;
        match self {
            Src::Whole(b) => Some(Cow::Borrowed(&b[at as usize..at as usize + len])),
            Src::In(b, from, _) => b.get(from + at, len).map(Cow::Owned),
        }
    }
}

type Files = HashMap<String, Src>;

// ---- serialized files

struct Object {
    id: i64,
    kind: i32,
    at: u64,
    len: usize,
}

struct Serialized {
    version: Version,
    big: bool,
    objects: Vec<Object>,
    /// other files it talks about. in here they're numbers, starting at 1
    others: Vec<String>,
}

/// "2022.3.10f1"
fn version(s: &str) -> Option<Version> {
    let mut p = s.split('.').map(|x| x.parse().ok());
    Some((p.next()??, p.next()??))
}

/// None = it's something else. fallback = what the bundle says, some files have their version removed
fn serialized(f: &Src, fallback: &str) -> Option<Serialized> {
    let head = f.get(0, (f.len() as usize).min(48))?;
    let mut r = Reader::new(&head, true);
    let (mut size, mut whole, n, mut data) = (r.u32()? as u64, r.u32()? as u64, r.u32()?, r.u32()? as u64);
    if !(17..=30).contains(&n) {
        return None;
    }
    let big = r.u8()? != 0;
    r.take(3)?;
    if n >= 22 {
        (size, whole, data) = (r.u32()? as u64, r.u64()?, r.u64()?);
        r.u64()?;
    }
    let from = r.at;
    if whole != f.len() || size == 0 || data > whole {
        return None;
    }
    let meta = f.get(from as u64, usize::try_from(size).ok()?)?;
    let mut r = Reader::new(&meta, big);
    let said = r.cstr()?;
    let version = version(&said).filter(|v| v.0 > 0).or_else(|| version(fallback))?;
    r.u32()?; // which system
    let tree = r.u8()? != 0;
    let mut kinds = vec![];
    for _ in 0..r.u32()? {
        let kind = r.u32()? as i32;
        r.take(3)?;
        r.take(if kind == 114 { 32 } else { 16 })?;
        if tree {
            let there = n < 23 || {
                r.take(16)?;
                r.u32()? != 0
            };
            if there {
                let (nodes, text) = (r.u32()? as usize, r.u32()? as usize);
                r.take(nodes.checked_mul(if n >= 19 { 32 } else { 24 })?)?;
                r.take(text)?;
            }
            if n >= 21 {
                r.list(4)?;
            }
        }
        kinds.push(kind);
    }
    let mut objects = vec![];
    for _ in 0..r.u32()? {
        // counted from the start of the file
        let pad = (from + r.at).next_multiple_of(4) - (from + r.at);
        r.take(pad)?;
        let id = r.u64()? as i64;
        let at = if n >= 22 { r.u64()? } else { r.u32()? as u64 };
        let (len, kind) = (r.u32()? as usize, *kinds.get(r.u32()? as usize)?);
        objects.push(Object { id, kind, at: data.checked_add(at)?, len });
    }
    let mut others = || {
        // scripts first, nobody needs those
        r.list(12)?;
        (0..r.u32()?).map(|_| {
            r.cstr()?;
            r.take(16 + 4)?;
            r.cstr().map(|n| n.rsplit('/').next().unwrap().to_string())
        }).collect::<Option<Vec<_>>>()
    };
    let others = others().unwrap_or_default();
    Some(Serialized { version, big, objects, others })
}

/// data that's in the file next to it. name = "archive:/x/x.resS" or just "x.resS"
fn far<'a>(files: &'a Files, name: &str, at: u64, len: u64) -> Result<Cow<'a, [u8]>, Why> {
    let f = files.get(name.rsplit('/').next().unwrap()).ok_or(FAR)?;
    f.get(at, usize::try_from(len).map_err(|_| BROKEN)?).ok_or(BROKEN)
}

/// where and how much, and in what file
fn stream(r: &mut Reader, v: Version) -> Option<(u64, u64, String)> {
    let at = if v >= (2020, 1) { r.u64()? } else { r.u32()? as u64 };
    Some((at, r.u32()? as u64, r.string()?))
}

// ---- pictures

/// what comes before a picture's data, and where that is
struct Row<'a> {
    name: String,
    w: usize,
    h: usize,
    size: usize,
    format: u32,
    mips: u32,
    /// unity's word for what it's for
    tag: u32,
    data: &'a [u8],
    far: (u64, u64, String),
}

struct Texture<'a> {
    w: usize,
    h: usize,
    format: u32,
    mips: u32,
    data: Cow<'a, [u8]>,
}

fn row(b: &[u8], v: Version, big: bool) -> Option<Row<'_>> {
    let mut r = Reader::new(b, big);
    let name = r.string()?;
    if v >= (2017, 3) {
        if v < (2023, 2) {
            r.u32()?;
        }
        // one or two yes/no
        if v < (2023, 2) || v >= (2020, 2) {
            r.take(4)?;
        }
    }
    let (w, h, size) = (r.u32()? as usize, r.u32()? as usize, r.u32()? as usize);
    if v >= (2020, 1) {
        r.u32()?; // how many small versions of it got left out
    }
    let (format, mips) = (r.u32()?, r.u32()?);
    r.take(4)?; // up to 4 yes/no
    if v >= (2022, 2) {
        r.string()?;
        r.take(4)?;
    }
    if v >= (2018, 2) {
        r.u32()?;
    }
    let (count, shape) = (r.u32()?, r.u32()?);
    r.take(24)?; // how to blur it
    let tag = r.u32()?;
    r.take(4)?; // what colors mean
    if v >= (2020, 2) {
        r.bytes()?;
    }
    let data = r.bytes()?;
    let far = stream(&mut r, v)?;
    (r.done() && count == 1 && shape == 2).then_some(Row { name, w, h, size, format, mips, tag, data, far })
}

fn texture<'a>(r: Row<'a>, files: &'a Files) -> Result<(String, Texture<'a>), Why> {
    let Row { name, w, h, size, format, mips, data, far: (at, len, path), .. } = r;
    let data = if path.is_empty() { Cow::Borrowed(data) } else { far(files, &path, at, len)? };
    if data.is_empty() || w == 0 || h == 0 {
        return Err("were empty");
    }
    if data.len() != size || w > 1 << 14 || h > 1 << 14 || mips == 0 || mips > 15 {
        return Err(BROKEN);
    }
    Ok((name, Texture { w, h, format, mips, data }))
}

/// how wide and tall one block of it is, and how many bytes that takes
fn block(format: u32) -> Option<(usize, usize, usize)> {
    Some(match format {
        1 | 63 => (1, 1, 1),
        2 | 7 | 9 | 13 | 62 => (1, 1, 2),
        3 => (1, 1, 3),
        4 | 5 | 14 => (1, 1, 4),
        10 | 26 | 34 | 45 | 46 => (4, 4, 8),
        12 | 25 | 27 | 47 => (4, 4, 16),
        48 | 54 => (4, 4, 16),
        49 | 55 => (5, 5, 16),
        50 | 56 => (6, 6, 16),
        51 | 57 => (8, 8, 16),
        52 | 58 => (10, 10, 16),
        53 | 59 => (12, 12, 16),
        _ => return None,
    })
}

thread_local! {
    /// a panic on this thread is fine right now, nobody has to hear about it
    static HUSH: Cell<bool> = const { Cell::new(false) };
}

impl Texture<'_> {
    /// how much memory it takes to make a png out of it, about
    fn cost(&self) -> usize {
        self.data.len() + self.w * self.h * 8
    }

    fn png(&self) -> Result<Vec<u8>, Why> {
        let (w, h, d) = (self.w, self.h, &self.data[..]);
        if matches!(self.format, 28 | 29 | 64 | 65) {
            return Err("are crunched, it can't read those yet");
        }
        let (bw, bh, n) = block(self.format).ok_or(OTHER)?;
        let of = |i: u32| (w >> i).max(1).div_ceil(bw) * (h >> i).max(1).div_ceil(bh) * n;
        if (0..self.mips).map(of).sum::<usize>() != d.len() {
            return Err(BROKEN);
        }
        // blue, green, red, see-through
        let mut px = vec![0u32; w * h];
        let plain = |px: &mut [u32], n: usize, f: &dyn Fn(&[u8]) -> [u8; 4]| {
            for (p, b) in px.iter_mut().zip(d.chunks_exact(n)) {
                let [r, g, b, a] = f(b);
                *p = u32::from_le_bytes([b, g, r, a]);
            }
            Ok(())
        };
        let short = |b: &[u8]| u16::from_le_bytes([b[0], b[1]]);
        // 4, 5 or 6 bits to 8
        let four = |x: u16, at: u32| ((x >> at & 15) * 17) as u8;
        let wide = |x: u16, bits: u32| ((x & ((1 << bits) - 1)) as u32 * 255 / ((1 << bits) - 1)) as u8;
        use texture2ddecoder as t;
        let mut go = || match self.format {
            1 => plain(&mut px, 1, &|b| [255, 255, 255, b[0]]),
            63 => plain(&mut px, 1, &|b| [b[0], 0, 0, 255]),
            2 => plain(&mut px, 2, &|b| { let x = short(b); [four(x, 8), four(x, 4), four(x, 0), four(x, 12)] }),
            13 => plain(&mut px, 2, &|b| { let x = short(b); [four(x, 12), four(x, 8), four(x, 4), four(x, 0)] }),
            7 => plain(&mut px, 2, &|b| { let x = short(b); [wide(x >> 11, 5), wide(x >> 5, 6), wide(x, 5), 255] }),
            9 => plain(&mut px, 2, &|b| [b[1], 0, 0, 255]),
            62 => plain(&mut px, 2, &|b| [b[0], b[1], 0, 255]),
            3 => plain(&mut px, 3, &|b| [b[0], b[1], b[2], 255]),
            4 => plain(&mut px, 4, &|b| [b[0], b[1], b[2], b[3]]),
            5 => plain(&mut px, 4, &|b| [b[1], b[2], b[3], b[0]]),
            14 => plain(&mut px, 4, &|b| [b[2], b[1], b[0], b[3]]),
            10 => t::decode_bc1(d, w, h, &mut px),
            12 => t::decode_bc3(&ordered(d), w, h, &mut px),
            25 => t::decode_bc7(d, w, h, &mut px),
            26 => t::decode_bc4(d, w, h, &mut px),
            27 => t::decode_bc5(d, w, h, &mut px),
            34 => t::decode_etc1(d, w, h, &mut px),
            45 => t::decode_etc2_rgb(d, w, h, &mut px),
            46 => t::decode_etc2_rgba1(d, w, h, &mut px),
            47 => t::decode_etc2_rgba8(d, w, h, &mut px),
            48..=59 => t::decode_astc(d, w, h, bw, bh, &mut px),
            _ => Err(OTHER),
        };
        // that crate wasn't made for files somebody broke on purpose, and one bad picture shouldn't end everything
        HUSH.set(true);
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(&mut go));
        HUSH.set(false);
        r.map_err(|_| BROKEN)?.map_err(|_| BROKEN)?;
        Ok(png(&px, w, h))
    }
}

/// every block has two colors, and which one's bigger means something in dxt1 but not in dxt5. the decoder thinks it does in
/// both, so put the bigger one first. then the numbers that pick from them have to swap too
fn ordered(d: &[u8]) -> Vec<u8> {
    let mut d = d.to_vec();
    for b in d.chunks_exact_mut(16) {
        let (one, two) = (u16::from_le_bytes([b[8], b[9]]), u16::from_le_bytes([b[10], b[11]]));
        if one < two {
            b[8..12].rotate_left(2);
            b[12..].iter_mut().for_each(|x| *x ^= 0x55);
        } else if one == two {
            b[12..].fill(0);
        }
    }
    d
}

/// unity starts at the bottom, png at the top
fn png(px: &[u32], w: usize, h: usize) -> Vec<u8> {
    let clear = px.iter().any(|p| p >> 24 != 255);
    let mut raw = Vec::with_capacity((w * 4 + 1) * h);
    for y in (0..h).rev() {
        raw.push(2); // only the difference to the line above, that packs a lot better
        for x in 0..w {
            let [b, g, r, a] = px[y * w + x].to_le_bytes();
            let [ub, ug, ur, ua] = if y + 1 < h { px[(y + 1) * w + x].to_le_bytes() } else { [0; 4] };
            raw.extend([r.wrapping_sub(ur), g.wrapping_sub(ug), b.wrapping_sub(ub)]);
            if clear {
                raw.push(a.wrapping_sub(ua));
            }
        }
    }
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut part = |kind: &[u8], b: &[u8]| {
        out.extend((b.len() as u32).to_be_bytes());
        let from = out.len();
        out.extend(kind);
        out.extend(b);
        out.extend(apk::crc32(&out[from..]).to_be_bytes());
    };
    let mut head = [(w as u32).to_be_bytes(), (h as u32).to_be_bytes()].concat();
    head.extend([8, if clear { 6 } else { 2 }, 0, 0, 0]);
    part(b"IHDR", &head);
    part(b"IDAT", &miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6));
    part(b"IEND", &[]);
    out
}

// ---- 3d models

/// bytes in one number of a vertex. they renumbered these in 2019
fn number_size(format: u8, v: Version) -> Option<usize> {
    let new: &[usize] = &[4, 2, 1, 1, 2, 2, 1, 1, 2, 2, 4, 4];
    let old: &[usize] = &[4, 2, 1, 1, 1, 2, 2, 1, 1, 2, 2, 4, 4];
    (if v >= (2019, 1) { new } else { old }).get(format as usize).copied()
}

fn half(x: u16) -> f32 {
    let (sign, e, m) = (if x >> 15 == 1 { -1.0 } else { 1.0 }, (x >> 10 & 31) as i32, (x & 1023) as f32);
    sign * match e {
        0 => m * 2f32.powi(-24),
        31 => if m == 0.0 { f32::INFINITY } else { f32::NAN },
        _ => (1.0 + m / 1024.0) * 2f32.powi(e - 15),
    }
}

/// as an .obj, that's plain text and everything opens it
fn mesh(b: &[u8], v: Version, big: bool, files: &Files, stuff: &[Option<Rc<Stuff>>]) -> Result<(String, String), Why> {
    struct Part {
        first: usize,
        count: usize,
        shape: u32,
        base: u32,
    }
    let mut r = Reader::new(b, big);
    let mut read = || {
        let name = r.string()?;
        let mut parts = vec![];
        for _ in 0..r.u32()? {
            let (first, count, shape) = (r.u32()? as usize, r.u32()? as usize, r.u32()?);
            let base = if v >= (2017, 3) { r.u32()? } else { 0 };
            r.take(8 + 24)?;
            parts.push(Part { first, count, shape, base });
        }
        // shapes it can morph into
        r.list(40)?;
        for _ in 0..r.u32()? {
            r.take(8 + 4)?;
        }
        for _ in 0..r.u32()? {
            r.string()?;
            r.take(12)?;
        }
        r.list(4)?;
        // bones
        r.list(64)?;
        r.list(4)?;
        r.u32()?;
        if v >= (2019, 1) {
            r.list(24)?;
            r.list(4)?;
        }
        let packed = r.u8()?;
        r.take(3)?;
        let long = v >= (2017, 3) && r.u32()? == 1;
        let index = r.bytes()?;
        if v < (2018, 2) {
            r.list(32)?;
        }
        if v < (2018, 1) {
            r.u32()?;
        }
        let count = r.u32()? as usize;
        let channels = r.list(4)?;
        let data = r.bytes()?;
        for i in 0..10 {
            r.u32()?;
            if matches!(i, 0..=3 | 7) {
                r.take(8)?;
            }
            r.bytes()?;
            r.take(4)?;
        }
        r.take(4 + 24)?;
        if v < (6000, 6) {
            r.u32()?;
        }
        if v >= (2022, 1) {
            r.u32()?;
        }
        if v >= (6000, 6) {
            r.take(4)?;
        }
        r.bytes()?;
        r.bytes()?;
        if v >= (2018, 2) {
            r.take(8)?;
        }
        let s = if v >= (2018, 3) { stream(&mut r, v)? } else { Default::default() };
        if v >= (6000, 2) {
            r.take(12)?;
            for _ in 0..r.u32()? {
                r.list(8)?;
            }
        }
        r.done().then_some((name, parts, packed, long, index, count, channels, data, s))
    };
    let (name, parts, packed, long, index, count, channels, data, (at, len, path)) = read().ok_or(BROKEN)?;
    let data = if path.is_empty() { Cow::Borrowed(data) } else { far(files, &path, at, len)? };
    if count == 0 && data.is_empty() {
        return Err(if packed > 0 { "are packed in a way it can't read yet" } else { "were empty" });
    }
    if big {
        return Err(OTHER);
    }

    // every kind of number about a vertex is in one of a few streams
    let ch: Vec<[u8; 4]> = channels.chunks_exact(4).map(|c| [c[0], c[1], c[2], c[3] & 15]).collect();
    let mut streams = vec![];
    let mut end = 0usize;
    for s in 0..=ch.iter().filter(|c| c[3] > 0).map(|c| c[0]).max().ok_or(BROKEN)? {
        let from = end.next_multiple_of(16);
        let mut wide = 0;
        for c in ch.iter().filter(|c| c[0] == s && c[3] > 0) {
            wide += c[3] as usize * number_size(c[2], v).ok_or(BROKEN)?;
        }
        end = count.checked_mul(wide).and_then(|n| n.checked_add(from)).ok_or(BROKEN)?;
        streams.push((from, wide));
    }
    if data.len() != end && data.len() != end.next_multiple_of(16) {
        return Err(BROKEN);
    }
    // None = it doesn't have that
    let get = |c: Option<&[u8; 4]>, want: usize| -> Result<Option<Vec<f32>>, Why> {
        let Some([s, off, format, dim]) = c.copied().filter(|c| c[3] > 0) else { return Ok(None) };
        let size = number_size(format, v).unwrap();
        let ((from, wide), dim) = (streams[s as usize], dim as usize);
        if dim < want || off as usize + dim * size > wide {
            return Err(BROKEN);
        }
        let mut out = Vec::with_capacity(count * want);
        for i in 0..count {
            for k in 0..want {
                let b = &data[from + i * wide + off as usize + k * size..][..size];
                // same numbering for both once the extra one in the old list is out
                let format = if v < (2019, 1) && format > 1 { format - 1 } else { format };
                let whole = |x: i32, max: f32| (x as f32 / max).max(-1.0);
                out.push(match format {
                    0 => f32::from_le_bytes(b.try_into().unwrap()),
                    1 => half(u16::from_le_bytes([b[0], b[1]])),
                    2 => whole(b[0] as i32, 255.0),
                    3 => whole(b[0] as i8 as i32, 127.0),
                    4 => whole(u16::from_le_bytes([b[0], b[1]]) as i32, 65535.0),
                    5 => whole(i16::from_le_bytes([b[0], b[1]]) as i32, 32767.0),
                    _ => return Err(OTHER),
                });
            }
        }
        // a real model doesn't have a corner at infinity
        if out.iter().any(|x| !x.is_finite()) { Err(BROKEN) } else { Ok(Some(out)) }
    };
    let pos = get(ch.first(), 3)?.ok_or(BROKEN)?;
    let normal = get(ch.get(1), 3)?;
    let uv = get(ch.get(if v >= (2018, 1) { 4 } else { 3 }), 2)?;

    let mut o = String::new();
    // unity and .obj disagree about which way x goes. turn that around and the faces have to turn too
    for p in pos.chunks_exact(3) {
        let _ = writeln!(o, "v {} {} {}", -p[0], p[1], p[2]);
    }
    for p in uv.iter().flat_map(|u| u.chunks_exact(2)) {
        let _ = writeln!(o, "vt {} {}", p[0], p[1]);
    }
    for p in normal.iter().flat_map(|n| n.chunks_exact(3)) {
        let _ = writeln!(o, "vn {} {} {}", -p[0], p[1], p[2]);
    }
    let size = if long { 4 } else { 2 };
    for (i, p) in parts.iter().enumerate() {
        let corners = match p.shape {
            0 => 3,
            2 => 4,
            _ => return Err("are made of something else than faces"),
        };
        let list = p.count.checked_mul(size).and_then(|n| index.get(p.first..p.first.checked_add(n)?)).ok_or(BROKEN)?;
        if p.count % corners != 0 {
            return Err(BROKEN);
        }
        let _ = writeln!(o, "g part{i}");
        if !stuff.is_empty() {
            let _ = writeln!(o, "usemtl {}", stuff.get(i).and_then(|s| s.as_ref()).map_or("nothing", |s| &s.name));
        }
        for f in list.chunks_exact(corners * size) {
            o.push('f');
            for c in f.chunks_exact(size).rev() {
                let n = if long { u32::from_le_bytes(c.try_into().unwrap()) } else { u16::from_le_bytes([c[0], c[1]]) as u32 };
                let n = n.checked_add(p.base).filter(|n| (*n as usize) < count).ok_or(BROKEN)? + 1;
                let _ = match (&uv, &normal) {
                    (Some(_), Some(_)) => write!(o, " {n}/{n}/{n}"),
                    (Some(_), None) => write!(o, " {n}/{n}"),
                    (None, Some(_)) => write!(o, " {n}//{n}"),
                    _ => write!(o, " {n}"),
                };
            }
            o.push('\n');
        }
    }
    Ok((name, o))
}

// ---- what's on the models

/// a material: its name for the .mtl, and its color and picture when there's no doubt about them
#[derive(Debug, PartialEq)]
struct Stuff {
    name: String,
    color: Option<[f32; 3]>,
    /// which one, how often it's on there and how far it's moved
    picture: Option<(Id, [f32; 4])>,
}

/// which file and which object in there
type Id = (usize, usize);

/// an object can point at one in another file. everything that's needed to follow that
struct Links<'a> {
    all: &'a [(&'a Src, Serialized)],
    ids: Vec<HashMap<i64, usize>>,
    /// for every file, where the ones it talks about are
    others: Vec<Vec<Option<usize>>>,
}

impl<'a> Links<'a> {
    fn new(names: &[&String], all: &'a [(&'a Src, Serialized)]) -> Self {
        let at: HashMap<String, usize> = names.iter().enumerate().map(|(i, n)| (n.to_lowercase(), i)).collect();
        Links {
            all,
            ids: all.iter().map(|(_, s)| s.objects.iter().enumerate().map(|(i, o)| (o.id, i)).collect()).collect(),
            others: all.iter().map(|(_, s)| s.others.iter().map(|o| at.get(&o.to_lowercase()).copied()).collect()).collect(),
        }
    }

    /// which object 12 bytes point at, if it's there and the right kind
    fn to(&self, from: usize, b: &[u8], kind: i32) -> Option<Id> {
        let mut r = Reader::new(b, self.all[from].1.big);
        let (file, id) = (r.u32()? as usize, r.u64()? as i64);
        let file = if file == 0 { from } else { (*self.others[from].get(file - 1)?)? };
        let i = *self.ids[file].get(&id)?;
        (self.all[file].1.objects[i].kind == kind).then_some((file, i))
    }

    fn read(&self, (f, i): Id) -> Option<Cow<'a, [u8]>> {
        let (src, s) = &self.all[f];
        src.get(s.objects[i].at, s.objects[i].len)
    }

    /// what's on every part of every model. a game says it like this: an object has something that knows the model and something
    /// that knows the materials. the second one's row is different in every version, but a list of things that are all
    /// materials can only be in there once
    fn stuff(&self) -> HashMap<Id, Vec<Option<Rc<Stuff>>>> {
        let (mut model, mut on) = (HashMap::new(), vec![]);
        for (f, (_, s)) in self.all.iter().enumerate().filter(|a| a.1.1.version >= (2017, 1)) {
            for (i, o) in s.objects.iter().enumerate().filter(|o| matches!(o.1.kind, 23 | 33 | 137)) {
                // a real one's a few hundred bytes, with lots of bones a few thousand
                if o.len > 1 << 20 {
                    continue;
                }
                let Some(b) = self.read((f, i)) else { continue };
                let Some(owner) = b.get(..12).and_then(|b| self.to(f, b, 1)) else { continue };
                if o.kind == 33 {
                    if let (24, Some(m)) = (b.len(), self.to(f, &b[12..], 43)) {
                        model.insert(owner, m);
                    }
                    continue;
                }
                let Some((list, first)) = self.materials(f, &b) else { continue };
                // its bones come right after the model: a list, how much it morphs, and the first bone. small numbers look
                // like they point at something too, but not with all of that behind them
                let own = || one((12..b.len()).step_by(4).filter_map(|at| {
                    let mut r = Reader { b: &b, at, big: s.big };
                    let m = self.to(f, r.take(12)?, 43)?;
                    let bone = |p: &[u8]| p == [0; 12] || self.to(f, p, 4).is_some();
                    let all = r.list(12)?.chunks_exact(12).all(bone);
                    r.list(4)?;
                    (all && bone(r.take(12)?)).then_some(m)
                }));
                if o.kind == 23 {
                    on.push((owner, None, list, first));
                } else if let Some(m) = own() {
                    on.push((owner, Some(m), list, first));
                }
            }
        }
        // the same model can look different on different objects. the look most of them have wins, then the first one
        let mut votes: BTreeMap<(Id, usize), Vec<(Id, usize)>> = BTreeMap::new();
        for (owner, m, list, first) in on {
            let Some(m) = m.or_else(|| model.get(&owner).copied()) else { continue };
            for (k, l) in list.into_iter().enumerate() {
                let Some(l) = l else { continue };
                let v = votes.entry((m, first + k)).or_default();
                match v.iter_mut().find(|x| x.0 == l) {
                    Some(x) => x.1 += 1,
                    None => v.push((l, 1)),
                }
            }
        }
        let mut made: HashMap<Id, Option<Rc<Stuff>>> = HashMap::new();
        let mut names = HashSet::new();
        let mut out: HashMap<Id, Vec<Option<Rc<Stuff>>>> = HashMap::new();
        for ((m, part), v) in votes {
            let most = v.iter().map(|x| x.1).max().unwrap();
            let id = v.iter().find(|x| x.1 == most).unwrap().0;
            let stuff = made.entry(id).or_insert_with(|| self.material(id, &mut names).map(Rc::new)).clone();
            let l = out.entry(m).or_default();
            l.resize(part, None);
            l.push(stuff);
        }
        out.retain(|_, l| l.iter().flatten().any(|s| s.color.is_some() || s.picture.is_some()));
        out
    }

    /// the list of materials in something that draws, and the first part of the model they're for
    fn materials(&self, f: usize, b: &[u8]) -> Option<(Vec<Option<Id>>, usize)> {
        let big = self.all[f].1.big;
        one((12..b.len()).step_by(4).filter_map(|at| {
            let mut r = Reader { b, at, big };
            let l = r.list(12)?;
            let l: Vec<_> = l.chunks_exact(12).map(|p| if p == [0; 12] { Some(None) } else { self.to(f, p, 21).map(Some) }).collect::<Option<_>>()?;
            l.iter().any(|x| x.is_some()).then_some(())?;
            // lots of models in one: only some parts of it are this object
            let (first, count) = (r.u16()? as usize, r.u16()? as usize);
            if count > 0 && first < 1 << 16 { Some((l.into_iter().take(count).collect(), first)) } else { Some((l, 0)) }
        }))
    }

    fn material(&self, id: Id, names: &mut HashSet<String>) -> Option<Stuff> {
        let b = self.read(id)?;
        let big = self.all[id.0].1.big;
        let name = Reader::new(&b, big).string()?;
        // these have a name in front of every value, so there's no need to know the whole row
        let after = |what: &str| {
            let mut key = if big { (what.len() as u32).to_be_bytes() } else { (what.len() as u32).to_le_bytes() }.to_vec();
            key.extend(what.bytes());
            key.resize(key.len().next_multiple_of(4), 0);
            one((0..b.len().saturating_sub(key.len())).step_by(4).filter(|i| b[*i..].starts_with(&key))).map(|i| Reader { b: &b, at: i + key.len(), big })
        };
        let four = |r: &mut Reader| {
            let mut v = [0.0; 4];
            for x in &mut v {
                *x = f32::from_bits(r.u32()?);
            }
            v.iter().all(|x| x.is_finite()).then_some(v)
        };
        // a game's own effects can call them anything. more than one answer = none
        let same = |v: Vec<(Id, [f32; 4])>| v.iter().all(|x| *x == v[0]).then(|| v.first().copied()).flatten();
        let picture = same(["_BaseMap", "_BaseColorMap", "_MainTex"].iter().filter_map(|n| {
            let mut r = after(n)?;
            Some((self.to(id.0, r.take(12)?, 28)?, four(&mut r)?))
        }).collect());
        let colors: Vec<[f32; 4]> = ["_BaseColor", "_Color"].iter().filter_map(|n| four(&mut after(n)?)).filter(|c| c.iter().all(|x| (0.0..=1.0).contains(x))).collect();
        let color = colors.first().filter(|c| colors.iter().all(|x| x == *c)).map(|c| [c[0], c[1], c[2]]);
        let name = name.trim().replace(|c: char| c.is_control(), "_");
        let name = if name.is_empty() { "no name".into() } else { name };
        let name = (1..).map(|k| if k == 1 { name.clone() } else { format!("{name} ({k})") }).find(|n| n != "nothing" && names.insert(n.clone())).unwrap();
        Some(Stuff { name, color, picture })
    }
}

/// the only one, or nothing
fn one<T>(mut i: impl Iterator<Item = T>) -> Option<T> {
    let x = i.next()?;
    i.next().is_none().then_some(x)
}

/// how to get from the folder of one file to another one
fn way(from: &str, to: &str) -> String {
    let (mut a, mut b): (Vec<&str>, Vec<&str>) = (from.split('/').collect(), to.split('/').collect());
    a.pop();
    while b.len() > 1 && a.first() == b.first() {
        a.remove(0);
        b.remove(0);
    }
    "../".repeat(a.len()) + &b.join("/")
}

// ---- sounds and texts

/// .ogg or .wav. a kind we can't open stays the way unity's sound engine wants it
fn sound(b: &[u8], v: Version, big: bool, files: &Files) -> Result<(String, &'static str, Vec<u8>), Why> {
    let mut r = Reader::new(b, big);
    let _ = v; // the same since 2017
    let mut read = || {
        let name = r.string()?;
        r.take(5 * 4 + 4 + 4 + 4)?;
        let (path, at, len) = (r.string()?, r.u64()?, r.u64()?);
        r.take(4)?;
        r.done().then_some((name, path, at, len))
    };
    let (name, path, at, len) = read().ok_or(BROKEN)?;
    let b = far(files, &path, at, len)?;
    match crate::sound::open(&b) {
        Some((ext, b)) => Ok((name, ext, b)),
        None if b.starts_with(b"FSB5") => Ok((name, ".fsb", b.into_owned())),
        None => Err(OTHER),
    }
}

fn text(b: &[u8], big: bool) -> Result<(String, &[u8]), Why> {
    let mut r = Reader::new(b, big);
    let mut read = || {
        let (name, b) = (r.string()?, r.bytes()?);
        r.done().then_some((name, b))
    };
    let (name, b) = read().ok_or(BROKEN)?;
    if b.is_empty() { Err("were empty") } else { Ok((name, b)) }
}

// ---- what's in every game

/// unity's own two files. nothing in there is from the people who made the game
fn is_unitys(file: &str) -> bool {
    matches!(file, "unity default resources" | "unity_builtin_extra")
}

/// the light and shadows of a level, baked into a picture by unity. it says so in there
fn is_light(r: &Row) -> bool {
    matches!(r.tag, 1 | 2 | 8 | 9)
}

/// the directions and shadows that go with a light map don't say what they are. but they're called the same, and just as big
fn light_of(r: &Row) -> Option<(String, usize, usize)> {
    Some((r.name.rsplit_once('_')?.0.into(), r.w, r.h))
}

/// copies unity puts into a game that uses them. not packed, that's how unity ships them. a game can have its own "Background", so the size has to fit too
const COPIES: [(&str, usize); 9] = [("UISprite", 32), ("Background", 32), ("InputFieldBackground", 32), ("UIMask", 32), ("Knob", 64), ("Checkmark", 64), ("DropdownArrow", 64), ("Default-Particle", 64), ("Default-ParticleSystem", 64)];

/// what comes with unity's own text add-on and its examples, the logo at the start, and what its test tool leaves in there. nobody else calls anything that
const COMMON: [&str; 21] = ["Splash Screen Unity Logo", "LiberationSans SDF Atlas", "EmojiOne", "LineBreaking Following Characters", "LineBreaking Leading Characters", "PerformanceTestRunInfo", "PerformanceTestRunSettings",
    "Default Sprites", "DropCap Numbers", "Fruit Jelly (B&W)", "Gradient Diagonal (Color)", "Gradient Horizontal (Color)", "Gradient Vertical (Color)", "Sunny Days - Seamless", "Wipe Pattern - Circle", "Wipe Pattern - Diagonal",
    "Floor Cement", "Floor Tiles 1 - diffuse", "Brushed Metal 3", "Crate - Surface Bump", "Small Crate_diffuse"];

/// android's own buttons and so on, they're in half of all apps
fn is_androids(name: &str) -> bool {
    let last = name.rsplit('/').next().unwrap_or(name);
    name.contains("res/drawable") && (["abc_", "notification_bg", "notify_panel_"].iter().any(|s| last.starts_with(s)))
}

/// is it something every game has? 0 = a light map, 1 = comes with unity
fn common(kind: usize, b: &[u8], v: Version, big: bool, unitys: bool, lights: &HashSet<(String, usize, usize)>) -> Option<(usize, String)> {
    let name = Reader::new(b, big).string().unwrap_or_default();
    if unitys || COMMON.contains(&&name[..]) {
        return Some((1, name));
    }
    let r = row(b, v, big).filter(|_| kind == 0)?;
    if is_light(&r) || ["_dir", "_shadowmask", "_mask"].iter().any(|e| name.ends_with(e)) && light_of(&r).is_some_and(|l| lights.contains(&l)) {
        return Some((0, name));
    }
    // 4 = not packed at all
    (r.format == 4 && COPIES.contains(&(&name, r.w)) && r.w == r.h).then_some((1, name))
}

// ---- all of it

const KINDS: [&str; 4] = ["pictures", "models", "sounds", "texts"];

#[derive(Default)]
struct Out {
    /// found but not saved yet, in order. pictures take the longest, so those wait til there's a few to do at once
    todo: Vec<Todo>,
    /// what making those takes
    cost: usize,
    pictures: usize,
    names: HashSet<String>,
    got: BTreeMap<&'static str, usize>,
    /// where the pictures went, for the models that need them. every bundle counts from 0, so there's a number for which one
    put: HashMap<(usize, Id), String>,
    round: usize,
    /// what, and why not
    missed: BTreeMap<(&'static str, Why), usize>,
    /// left out, because it's in every game: light maps, and what comes with unity or android
    left: [Vec<String>; 2],
}

type Made = Result<(String, &'static str, Vec<u8>), Why>;

enum Todo {
    /// nothing. which of the two reasons, and its name
    Left(usize, String),
    Done(usize, Made),
    Picture(String, Texture<'static>, (usize, Id)),
    /// with something on it
    Model(String, String, Vec<Option<Rc<Stuff>>>, usize),
}

/// they're all in memory at once, and a big one alone is over 100 MB
const MAX_COST: usize = if cfg!(target_os = "android") { 128 << 20 } else { 512 << 20 };

impl Out {
    fn later(&mut self, x: Todo, to: &mut Folder) -> Result<(), String> {
        let cost = match &x {
            Todo::Left(..) => 0,
            Todo::Done(_, r) => r.as_ref().map_or(0, |r| r.2.len()),
            Todo::Picture(_, t, _) => t.cost(),
            Todo::Model(_, o, ..) => o.len(),
        };
        if self.cost + cost > MAX_COST {
            self.flush(to)?;
        }
        self.cost += cost;
        self.todo.push(x);
        // more at once isn't any faster
        if self.todo.len() >= threads::workers() * 8 { self.flush(to) } else { Ok(()) }
    }

    /// makes all the pictures that waited, then saves everything in the order it was found
    fn flush(&mut self, to: &mut Folder) -> Result<(), String> {
        let todo = std::mem::take(&mut self.todo);
        self.cost = 0;
        let pictures: Vec<&Texture> = todo.iter().filter_map(|x| if let Todo::Picture(_, t, _) = x { Some(t) } else { None }).collect();
        let nth = AtomicUsize::new(self.pictures);
        let mut made = threads::each(&pictures, |t| {
            crate::also(format_args!("assets, making picture {}", nth.fetch_add(1, Relaxed) + 1));
            t.png()
        }).into_iter();
        self.pictures = nth.into_inner();
        for x in todo {
            let (kind, r, id) = match x {
                Todo::Left(..) => continue,
                Todo::Done(kind, r) => (kind, r, None),
                Todo::Picture(name, _, id) => (0, made.next().unwrap().map(|b| (name, ".png", b)), Some(id)),
                Todo::Model(name, o, stuff, round) => {
                    self.model(to, &name, &o, &stuff, round)?;
                    continue;
                }
            };
            match r {
                Ok((name, ext, b)) => {
                    let n = self.save(to, KINDS[kind], &name, ext, &b)?;
                    if let Some(id) = id {
                        self.put.insert(id, n);
                    }
                }
                Err(why) => *self.missed.entry((KINDS[kind], why)).or_default() += 1,
            }
        }
        Ok(())
    }

    fn free(&mut self, kind: &str, name: &str, ext: &str) -> String {
        let name = if name.trim().is_empty() { "no name" } else { name }.replace(['/', '\\'], "_");
        // half the things in a game have the same name
        (1..).map(|k| if k == 1 { format!("unity assets/{kind}/{name}{ext}") } else { format!("unity assets/{kind}/{name} ({k}){ext}") }).find(|n| self.names.insert(n.to_lowercase())).unwrap()
    }

    fn save(&mut self, to: &mut Folder, kind: &'static str, name: &str, ext: &str, b: &[u8]) -> Result<String, String> {
        let free = self.free(kind, name, ext);
        *self.got.entry(kind).or_default() += 1;
        to.put(&free, b).map_err(|e| format!("{free}: {e}"))
    }

    /// an .obj, and the .mtl next to it that says what's on it
    fn model(&mut self, to: &mut Folder, name: &str, o: &str, stuff: &[Option<Rc<Stuff>>], round: usize) -> Result<(), String> {
        let free = self.free(KINDS[1], name, ".obj");
        let (mut m, mut had) = (String::new(), HashSet::new());
        for s in stuff.iter().flatten().filter(|s| had.insert(&s.name)) {
            let _ = writeln!(m, "newmtl {}", s.name);
            let [r, g, b] = s.color.unwrap_or([1.0; 3]);
            let _ = writeln!(m, "Kd {r} {g} {b}");
            match s.picture.map(|(id, fit)| (self.put.get(&(round, id)), fit)) {
                Some((Some(n), [x, y, dx, dy])) => {
                    m += "map_Kd ";
                    if [x, y] != [1.0; 2] {
                        let _ = write!(m, "-s {x} {y} 1 ");
                    }
                    if [dx, dy] != [0.0; 2] {
                        let _ = write!(m, "-o {dx} {dy} 0 ");
                    }
                    m += &way(&free, n);
                    m.push('\n');
                }
                Some((None, _)) => m += "# there's a picture on this, but it isn't saved\n",
                None => {}
            }
        }
        let next = format!("{}.mtl", &free[..free.len() - 4]);
        let next = to.put(&next, m.as_bytes()).map_err(|e| format!("{next}: {e}"))?;
        to.add(&free, format!("mtllib {}\n{o}", way(&free, &next)).as_bytes()).map_err(|e| format!("{free}: {e}"))?;
        *self.got.entry(KINDS[1]).or_default() += 1;
        Ok(())
    }

    /// everything in files that has objects in it
    fn unity(&mut self, files: &Files, fallback: &str, to: &mut Folder) -> Result<(), String> {
        let mut names: Vec<_> = files.keys().collect();
        names.sort();
        let (names, all): (Vec<&String>, Vec<_>) = names.into_iter().filter_map(|n| Some((n, (&files[n], serialized(&files[n], fallback)?)))).unzip();
        let links = Links::new(&names, &all);
        let stuff = links.stuff();
        // the ones with something on them have to wait til all the pictures have a name
        let mut last = vec![];
        self.round += 1;
        let round = self.round;
        for (nth, (f, s)) in all.iter().enumerate() {
            let (v, big) = (s.version, s.big);
            // the ones that belong to a light map can come before it
            let lights: HashSet<_> = s.objects.iter().filter(|o| o.kind == 28 && v >= (2017, 1)).filter_map(|o| light_of(&row(&f.get(o.at, o.len)?, v, big).filter(is_light)?)).collect();
            for (i, o) in s.objects.iter().enumerate() {
                let kind = match o.kind {
                    28 => 0,
                    43 => 1,
                    83 => 2,
                    49 => 3,
                    _ => continue,
                };
                let read = || {
                    if v < (2017, 1) {
                        return Err("are from a unity that's too old");
                    }
                    let b = f.get(o.at, o.len).ok_or(BROKEN)?;
                    if let Some((what, name)) = common(kind, &b, v, big, is_unitys(names[nth]), &lights) {
                        return Ok(Todo::Left(what, name));
                    }
                    let (name, ext, b) = match kind {
                        0 => {
                            let (name, t) = texture(row(&b, v, big).ok_or(BROKEN)?, files)?;
                            return Ok(Todo::Picture(name, Texture { data: Cow::Owned(t.data.into_owned()), ..t }, (round, (nth, i))));
                        }
                        1 => {
                            let on = stuff.get(&(nth, i)).map_or(&[][..], |s| s);
                            let (n, o) = mesh(&b, v, big, files, on)?;
                            if !on.is_empty() {
                                return Ok(Todo::Model(n, o, on.to_vec(), round));
                            }
                            (n, ".obj", o.into_bytes())
                        }
                        2 => sound(&b, v, big, files)?,
                        _ => text(&b, big).map(|(n, b)| {
                            // lots of them have an ending in the name already
                            let e = if !apk::ext(&n).is_empty() { "" } else if apk::is_text(b) { ".txt" } else { ".bytes" };
                            (n, e, b.to_vec())
                        })?,
                    };
                    Ok(Todo::Done(kind, Ok((name, ext, b))))
                };
                match read().unwrap_or_else(|why| Todo::Done(kind, Err(why))) {
                    Todo::Left(what, name) => self.left[what].push(name),
                    x @ Todo::Model(..) => last.push(x),
                    x => self.later(x, to)?,
                }
            }
        }
        if !last.is_empty() {
            for x in last {
                self.later(x, to)?;
            }
            self.flush(to)?;
        }
        self.put.clear();
        Ok(())
    }

    /// near = what's next to it in the apk
    fn bundle(&mut self, b: Vec<u8>, near: &Files, to: &mut Folder) -> Result<(), String> {
        match Bundle::read(b) {
            Ok(b) => {
                let b = Rc::new(b);
                // only the kinds with nothing but data in them, the rest gets its own turn. its own ones win
                let mut files: Files = near.iter().filter(|(n, _)| matches!(apk::ext(n), "resource" | "resS")).map(|(n, f)| (n.clone(), f.clone())).collect();
                files.extend(b.files.iter().map(|(n, at, len)| (n.rsplit('/').next().unwrap().to_string(), Src::In(b.clone(), *at, *len))));
                self.unity(&files, &b.version, to)
            }
            Err(why) => {
                *self.missed.entry(("bundles", why)).or_default() += 1;
                Ok(())
            }
        }
    }
}

/// normal files that people would call an asset
fn is_asset(name: &str) -> bool {
    matches!(apk::ext(&name.to_lowercase()), "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "tga" | "svg" | "ktx" | "ktx2" | "dds" | "pvr" | "astc" | "basis" | "hdr" | "exr"
        | "ogg" | "mp3" | "wav" | "m4a" | "aac" | "opus" | "flac" | "mid" | "bank" | "wem" | "bnk" | "mp4" | "webm" | "ttf" | "otf"
        | "glb" | "gltf" | "obj" | "mtl" | "fbx" | "dae" | "stl" | "ply" | "3ds" | "blend" | "vrm" | "usdz")
}

fn is_bundle(head: &[u8]) -> bool {
    [&b"UnityFS\0"[..], b"UnityWeb\0", b"UnityRaw\0"].iter().any(|m| head.starts_with(m))
}

/// "level0.split12" is part 12 of level0
fn split(name: &str) -> Option<(&str, usize)> {
    let (a, b) = name.rsplit_once(".split")?;
    Some((a, b.parse().ok()?))
}

/// step = which one saving is, for the progress squares
pub fn save(apks: &[impl Deref<Target = [u8]>], to: &mut Folder, step: usize) -> Result<(), String> {
    let mut out = Out::default();
    let loud = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| if !HUSH.get() { loud(p) }));
    let data = |n: &str| n.contains("assets/bin/Data/") && !n.contains("/Managed/");
    // locked ones went through the unlocking already
    let plain = |n: &str, size: usize, head: &dyn Fn() -> Vec<u8>| is_asset(n) && crate::unlock::locked_kind(n, size, head).is_none();
    let pick = |n: &str, size: usize, head: &dyn Fn() -> Vec<u8>| size > 0 && (data(n) || plain(n, size, head) || is_bundle(&head()));
    // the app's own list of what's in res/ knows more than an ending does. the .xml ones are done already
    let before = std::mem::take(&mut to.before);
    let pick = |n: &str, size: usize, head: &dyn Fn() -> Vec<u8>| pick(n, size, head) || size > 0 && before.contains_key(n) && !crate::res::is_xml(&head()) && crate::unlock::locked_kind(n, size, head).is_none();
    let mut total = 0;
    apk::each(apks, &mut |n, size, head| {
        total += pick(n, size, head) as usize;
        false
    }, &mut |_, _| Ok(()))?;
    let (mut nth, mut copied) = (0, 0);
    // the game's main one. its sounds are often next to it, so it has to wait til those are here
    let mut packed = vec![];
    let (mut files, mut parts) = (Files::new(), BTreeMap::<String, BTreeMap<usize, Vec<u8>>>::new());
    let r = apk::each(apks, &mut |n, size, head| pick(n, size, head), &mut |n, b| {
        crate::at(step, nth as f32 / total as f32, format_args!("assets, file {} of {total}", nth + 1));
        nth += 1;
        if is_bundle(&b) {
            if data(n) {
                packed.push(b);
                return Ok(());
            }
            return out.bundle(b, &Files::new(), to);
        }
        if !data(n) || is_asset(n) {
            let nice = before.get(n).map_or(n, |n| n);
            if is_androids(nice) {
                out.left[1].push(nice.rsplit('/').next().unwrap_or(nice).into());
                return Ok(());
            }
            copied += 1;
            return to.add(nice, &b).map_err(|e| format!("{n:?}: {e}"));
        }
        let short = n.rsplit('/').next().unwrap();
        match split(short) {
            Some((whole, k)) => {
                parts.entry(whole.into()).or_default().insert(k, b);
            }
            None => {
                files.insert(short.into(), Src::Whole(b.into()));
            }
        }
        Ok(())
    });
    if r.is_err() {
        // something in there is damaged, but what it found before that is fine
        out.flush(to)?;
    }
    r?;
    for (name, p) in parts {
        // one missing in the middle = everything after it would be in the wrong place
        if p.keys().copied().eq(0..p.len()) {
            let whole: Vec<u8> = p.into_values().flatten().collect();
            if is_bundle(&whole) { packed.push(whole) } else { files.insert(name, Src::Whole(whole.into())); }
        }
    }
    for b in packed {
        out.bundle(b, &files, to)?;
    }
    out.unity(&files, "", to)?;
    out.flush(to)?;
    let mut said: Vec<_> = out.got.iter().map(|(k, n)| format!("{n} {}", if *n == 1 { &k[..k.len() - 1] } else { k })).collect();
    if copied > 0 {
        said.push(format!("{copied} normal file{}", if copied == 1 { "" } else { "s" }));
    }
    println!("assets: {}", if said.is_empty() { "none found".into() } else { said.join(", ") });
    let [light, own] = &out.left;
    let left: Vec<_> = [(light, if light.len() == 1 { "light map" } else { "light maps" }), (own, "that come with unity or android")].iter().filter(|x| !x.0.is_empty()).map(|(x, what)| format!("{} {what}", x.len())).collect();
    if !left.is_empty() {
        println!("  left out: {}", left.join(", "));
        if crate::VERBOSE.load(Relaxed) {
            println!("  that's {}", light.iter().chain(own).map(|s| &s[..]).collect::<Vec<_>>().join(", "));
        }
    }
    for ((what, why), n) in &out.missed {
        println!("  not saved: {n} {what} that {why}");
    }
    Ok(())
}
