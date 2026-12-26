//! runs one game func with everything around it faked
//! can't touch the real system: we answer imports, syscalls kill the run
//! the only file that exists in here is the metadata
use crate::{dalvik::App, elf::{Elf, IMPORT_BASE, LOAD_BASE}, java::{self, Java}, threads};
use std::collections::{HashMap, HashSet};
use std::sync::{atomic::{AtomicUsize, Ordering::Relaxed}, Arc, Mutex};
use std::time::Instant;
use miniz_oxide::inflate::stream::{inflate, InflateState};
use miniz_oxide::{DataFormat, MZError, MZFlush, MZStatus};
use unicorn_engine::{Arch, Context, HookType, Mode, Prot, RegisterARM64 as R, Unicorn};

const STACK: u64 = 0x6000_0000_0000;
const STACK_SZ: u64 = 0x40_0000;
const TLS: u64 = 0x6100_0000_0000;
const ARGS: u64 = 0x6200_0000_0000;
/// what getters can write to. looks like a huge number when a func only takes the lower half, so it's never the 0th of something
const ROOM: u64 = 0x6200_7000_0000;
pub const META: u64 = 0x6300_0000_0000;
const HEAP: u64 = 0x6400_0000_0000;
const DONE: u64 = 0x6f00_0000_0000;
const MAX_HEAP: u64 = 512 << 20;
/// first fake fd. FILE* and AAsset* use the same numbers, nobody looks inside those
const FILES: u64 = 0x100;
const FAIL: u64 = u64::MAX;
/// what dlopen gives out, + 1 + which lib. on its own it's android's own libs
const LIBS: u64 = 0x5f00_0000_0000;
/// how many funcs a game can look up by name that it doesn't import
const LOOKED_UP: usize = 256;
/// our own import, funcs we call for the game return to it
const BACK: &str = "@back";
const SAVED: [R; 13] = [R::X19, R::X20, R::X21, R::X22, R::X23, R::X24, R::X25, R::X26, R::X27, R::X28, R::X29, R::LR, R::SP];

/// blocks a func gets to ask for the file before we move on
const LOADER_BLOCKS: u64 = 200_000;
/// and when we only want to know what it passes on
const KEY_BLOCKS: u64 = 3000;
/// and for a getter to touch the file, it might make its key first. every byte it reads gets it 1000 more
const GETTER_BLOCKS: u64 = 20_000;
/// same but shared by all constructors, big games have hundreds
/// microseconds one func gets to unpack something
const UNPACK: u64 = 20_000_000;
const INIT_BLOCKS: u64 = 20_000_000;

/// microseconds to let one decrypt attempt run. scales with file size (a bigger file takes longer to decrypt, and on a
/// slow phone the whole game's metadata can be tens of MB), triples when watching memory, and never runs past the time
/// left for the whole search. floored so a tiny file still gets a fair go
fn per_try_micros(meta_len: usize, watch: bool, remaining: u64) -> u64 {
    let mb = meta_len as u64 / (1 << 20);
    // 15s plus 3s a megabyte, then triple it for the ~3x slowdown of watching every write
    let budget = (15_000_000 + mb * 3_000_000) * if watch { 3 } else { 1 };
    budget.min(remaining.max(1)).max(2_000_000)
}

/// a buffer holding part of the file
#[derive(Clone)]
struct Copy {
    dst: u64,
    /// where in the file
    off: u64,
    len: u64,
    soft: bool,
    /// contents from right before the game reused the buffer
    old: Option<Vec<u8>>,
}

/// a run of bytes the game wrote right after reading the file, so probably decrypted output
struct Stream {
    dst: u64,
    off: u64,
    len: u64,
}

/// how many we follow at once. an sbox on the heap makes lots of tiny fake ones
const STREAMS: usize = 16;
/// shorter than this is noise
const MIN_STREAM: u64 = 64;

/// what one call to a getter opened. stricter than the streams above: a byte only counts when it was also read
struct Bits {
    /// which call read this byte of the file last
    seen: Vec<u32>,
    call: u32,
    /// when this call has to be done
    until: Instant,
    /// had to be stopped
    late: bool,
    /// how many different ones this call read
    fresh: u64,
    /// the last bytes it read in a row, from where to where in the file
    run: (u64, u64),
    /// nothing was read since the last write
    wrote: bool,
    outs: Vec<Stream>,
    /// what the loader opened already
    opened: Vec<Stream>,
}

impl Bits {
    /// what it just wrote counts too, for a second layer on top. and so does what the loader did, that can need one more
    fn origin(&self, at: u64) -> Option<(u64, u64)> {
        let o = self.outs.iter().chain(&self.opened).find(|o| (o.dst..o.dst + o.len).contains(&at))?;
        Some((o.off + at - o.dst, o.dst + o.len - at))
    }
}

/// longest name we look for the end of
const MAX_STRING: u64 = 0x4000;
/// how many of those we follow at once
const OUTS: usize = 64;

struct Unzip {
    z: Box<InflateState>,
    /// gzip has a few bytes in front (kept here til there's enough of them) and 8 behind it
    front: Option<Vec<u8>>,
    behind: usize,
    /// can be both, the first byte says which
    either: bool,
    done: bool,
}

/// (name, what it exports)
type Libs = Arc<[(String, HashMap<String, u64>)]>;

/// (lib, start, end, r-xp or so)
pub type Spots = Arc<[(String, u64, u64, &'static str)]>;

pub struct State {
    imports: Vec<String>,
    /// which one of those is BACK
    back_at: u64,
    /// every lib in here
    pub libs: Libs,
    /// where they are, for a game that looks itself up
    pub spots: Spots,
    /// made-up text files that are open, and how far it read
    pub notes: Vec<(Vec<u8>, usize)>,
    funcs: HashSet<u64>,
    pub meta: Arc<[u8]>,
    /// not a game, `meta` is one of the app's own locked files and this is what it's called
    wants: Option<Arc<str>>,
    /// what the app's java half is up to
    pub java: Java,
    heap: u64,
    asked: Option<String>,
    /// the file was handed to a func that got its name, nobody opened anything
    early: bool,
    /// the file that counts is this buffer (where, how long), the real one was only what it came in
    inner: Option<(u64, u64)>,
    copies: Vec<Copy>,
    streams: Vec<Stream>,
    /// only while calling getters
    bits: Option<Bits>,
    /// lowest file offset read since the last write
    read_at: Option<u64>,
    wrote: bool,
    /// read position per open file, index = fd - FILES
    files: Vec<u64>,
    sizes: HashMap<u64, u64>,
    /// open zlib streams by where the game keeps its struct
    unzips: HashMap<u64, Unzip>,
    /// who to go back to once a func that android was asked to call is done: x19-x29, lr, sp
    back: Vec<Vec<u64>>,
    /// just checking who asks for the file, stop as soon as someone does
    scouting: bool,
    /// answer the first func that gets passed the name, not just the file api
    shortcut: bool,
    /// for collecting what the app's funcs hand each other, looking for keys
    passed: Option<HashSet<Vec<u8>>>,
    blocks: u64,
    /// same, but also counts what the constructors did. it's the clock
    pub ticks: u64,
    max_alloc: u64,
    note: String,
    /// running constructors, nobody gets the file yet
    booting: bool,
    /// pages changed since the snapshot
    dirty: HashSet<u64>,
    last_dirty: u64,
}

impl State {
    /// where in the file did the bytes at this address come from, and how many more follow
    fn origin(&self, at: u64) -> Option<(u64, u64)> {
        let (from, len) = self.file();
        if (from..from + len).contains(&at) {
            return Some((at - from, from + len - at));
        }
        if let Some(c) = self.copies.iter().rev().find(|c| c.old.is_none() && (c.dst..c.dst + c.len).contains(&at)) {
            return Some((c.off + at - c.dst, c.dst + c.len - at));
        }
        let c = self.streams.iter().find(|c| c.len >= MIN_STREAM && (c.dst..c.dst + c.len).contains(&at))?;
        Some((c.off + at - c.dst, c.dst + c.len - at))
    }

    fn file(&self) -> (u64, u64) {
        self.inner.unwrap_or((META, self.meta.len() as u64))
    }

    fn saw_read(&mut self, at: u64) {
        if let Some((off, _)) = self.origin(at) {
            self.read_at = Some(if self.wrote { off } else { self.read_at.map_or(off, |x| x.min(off)) });
            self.wrote = false;
        }
    }

    /// loops that decrypt into a new buffer never call memcpy, so match writes to the read before them
    fn saw_write(&mut self, at: u64, n: u64) {
        let Some(off) = self.read_at else { return };
        self.wrote = true;
        if at.checked_add(n).is_none() {
            return;
        }
        if let Some(i) = self.streams.iter().position(|s| at.wrapping_sub(s.dst) <= s.len) {
            let s = &mut self.streams[i];
            s.len = s.len.max(at + n - s.dst);
            // the busiest one goes first so the next lookup is instant
            if i > 0 {
                self.streams.swap(i, i - 1);
            }
            return;
        }
        // in place, already covered
        if self.origin(at).is_some() {
            return;
        }
        if self.streams.len() == STREAMS {
            let (i, small) = self.streams.iter().enumerate().min_by_key(|x| x.1.len).map(|(i, s)| (i, s.len)).unwrap();
            if small >= MIN_STREAM {
                return;
            }
            self.streams.swap_remove(i);
        }
        self.streams.push(Stream { dst: at, off, len: n });
    }

    fn bit_read(&mut self, at: u64, n: u64) {
        let origin = self.origin(at);
        let Some(b) = &mut self.bits else { return };
        let Some((off, left)) = origin.or_else(|| b.origin(at)) else { return };
        let end = off + n.min(left);
        for x in b.seen.get_mut(off as usize..end as usize).unwrap_or(&mut []) {
            b.fresh += (*x != b.call) as u64;
            *x = b.call;
        }
        b.run = if b.wrote || off != b.run.1 { (off, end) } else { (b.run.0, end) };
        b.wrote = false;
        // whoever reads the file gets more time
        self.asked.get_or_insert_default();
    }

    fn bit_write(&mut self, at: u64, n: u64) {
        let origin = self.origin(at);
        let Some(b) = &mut self.bits else { return };
        let new = !std::mem::replace(&mut b.wrote, true);
        let all = b.seen.len() as u64;
        // the last block can go over the end
        let read = |off: u64| b.seen.get(off as usize..(off + n).min(all) as usize).is_some_and(|s| !s.is_empty() && s.iter().all(|x| *x == b.call));
        // a buffer can get reused for another part of the file, then what was just read is from somewhere else
        let same = |off: u64| read(off) && (!new || (b.run.0..b.run.1).contains(&off));
        if let Some(i) = b.outs.iter().position(|o| at >= o.dst && at - o.dst <= o.len && same(o.off + at - o.dst)) {
            b.outs[i].len = b.outs[i].len.max(at + n - b.outs[i].dst);
            if i > 0 {
                b.outs.swap(i, i - 1);
            }
            return;
        }
        let place = origin.or_else(|| b.origin(at));
        let off = place.map_or(b.run.0, |o| o.0);
        // more than what was just read is something else, like a pointer to a buffer whose size came out of the header
        let fine = new && read(off) && (place.is_some() || (off + n).min(all) <= b.run.1);
        b.outs.retain(|o| !(o.dst..o.dst + o.len).contains(&at));
        if fine {
            if b.outs.len() == OUTS {
                let small = (0..OUTS).min_by_key(|i| b.outs[*i].len).unwrap();
                b.outs.swap_remove(small);
            }
            b.outs.push(Stream { dst: at, off, len: n });
        }
    }

    /// is it about the one file that exists in here?
    fn wanted(&self, name: &[u8]) -> bool {
        match &self.wants {
            Some(w) => name.rsplit(|c| *c == b'/').next() == w.rsplit('/').next().map(str::as_bytes),
            None => looks_like_metadata_name(name),
        }
    }

    pub fn open(&mut self, name: &[u8]) -> Option<u64> {
        if self.booting && self.wants.is_none() || !self.wanted(name) {
            return None;
        }
        self.asked.get_or_insert_with(|| String::from_utf8_lossy(name).into());
        self.files.push(0);
        Some(FILES + self.files.len() as u64 - 1)
    }

    pub fn pos(&mut self, fd: u64) -> Option<&mut u64> {
        self.files.get_mut((fd & 0xffff_ffff).checked_sub(FILES)? as usize)
    }

    fn seek(&mut self, fd: u64, by: u64, from: u64) -> Option<u64> {
        let len = self.meta.len() as u64;
        let p = self.pos(fd)?;
        let to = [0, *p, len].get(from as u32 as usize)?.wrapping_add(by);
        (to as i64 >= 0).then(|| *p = to)?;
        Some(to)
    }

    fn touch(&mut self, at: u64, n: u64) {
        for p in at >> 12..=at.saturating_add(n.max(1) - 1) >> 12 {
            if p != self.last_dirty {
                self.last_dirty = p;
                self.dirty.insert(p);
            }
        }
    }
}

pub struct Piece {
    /// offset in the file
    pub at: usize,
    /// contents after the run
    pub bytes: Vec<u8>,
    /// just how the game happened to read the file, says nothing about where sections start or end
    pub soft: bool,
    /// matched by watching reads and writes, can be some other table that just looked right
    pub guess: bool,
}

/// a buffer of the game, by where it is. that's the same every run
#[derive(Clone, Copy)]
pub struct Buffer(u64, u64);

pub struct Run {
    /// file the func asked for
    pub asked: String,
    pub early: bool,
    pub pieces: Vec<Piece>,
    /// buffers that start like a clean file, smallest first. there can be junk behind the end
    pub images: Vec<Vec<u8>>,
    /// the biggest buffers that aren't just the file again. if it was packed, what was in there is one of these
    pub unpacked: Vec<Buffer>,
    /// whole file after the run, for in-place decryptors
    pub in_place: Vec<u8>,
    pub stopped: String,
    /// biggest malloc it tried. a real loader never asks way more than the file
    pub max_alloc: u64,
}

fn page(n: u64) -> u64 {
    (n + 0xfff) & !0xfff
}

fn looks_like_metadata_name(s: &[u8]) -> bool {
    let s = s.to_ascii_lowercase();
    s.len() >= 5 && s.iter().all(|c| (32..127).contains(c)) && (s.ends_with(b".dat") || s.windows(8).any(|w| w == b"metadata"))
}

pub fn read_cstr(uc: &Unicorn<State>, a: u64) -> Vec<u8> {
    let mut out = vec![];
    let mut b = [0u8; 1];
    while out.len() < 512 && uc.mem_read(a + out.len() as u64, &mut b).is_ok() && b[0] != 0 {
        out.push(b[0]);
    }
    out
}

/// our own writes don't trigger the write hook, so note them here
pub fn put(uc: &mut Unicorn<State>, at: u64, b: &[u8]) {
    if !b.is_empty() && uc.mem_write(at, b).is_ok() {
        uc.get_data_mut().touch(at, b.len() as u64);
    }
}

fn ret(uc: &mut Unicorn<State>, v: u64) {
    let lr = uc.reg_read(R::LR).unwrap_or(DONE);
    let _ = uc.reg_write(R::X0, v);
    let _ = uc.reg_write(R::PC, lr);
}

pub fn alloc(uc: &mut Unicorn<State>, n: u64, align: u64) -> u64 {
    let s = uc.get_data_mut();
    s.max_alloc = s.max_alloc.max(n);
    let align = if align.is_power_of_two() { align.clamp(16, 1 << 16) } else { 16 };
    let p = (s.heap + align - 1) & !(align - 1);
    if n > MAX_HEAP || p + n + 32 > HEAP + MAX_HEAP {
        return 0;
    }
    s.heap = (p + n.max(1) + 31) & !15;
    s.sizes.insert(p, n);
    p
}

/// run a func the game handed to android. nothing runs side by side in here, a thread just runs right away
fn call(uc: &mut Unicorn<State>, f: u64, arg: u64) {
    let regs = SAVED.iter().map(|r| uc.reg_read(*r).unwrap_or(0)).collect();
    let s = uc.get_data_mut();
    s.back.push(regs);
    let at = IMPORT_BASE + s.back_at * 16;
    if s.back.len() > 64 {
        s.note = "too many threads inside threads".into();
        let _ = uc.emu_stop();
        return;
    }
    for (r, v) in [(R::X0, arg), (R::LR, at), (R::PC, f)] {
        let _ = uc.reg_write(r, v);
    }
}

fn back(uc: &mut Unicorn<State>) {
    if let Some(regs) = uc.get_data_mut().back.pop() {
        for (r, v) in SAVED.iter().zip(regs) {
            let _ = uc.reg_write(*r, v);
        }
    }
    ret(uc, 0);
}

pub fn read_int(uc: &Unicorn<State>, at: u64, n: usize) -> u64 {
    let mut b = [0u8; 8];
    let _ = uc.mem_read(at, &mut b[..n]);
    u64::from_le_bytes(b)
}

/// android's own libz. games squash the file with it before or after encrypting
fn zlib_import(uc: &mut Unicorn<State>, name: &str, [a, b, c, d]: [u64; 4]) -> Option<u64> {
    const DATA_ERROR: u64 = -3i32 as u32 as u64;
    const BUF_ERROR: u64 = -5i32 as u32 as u64;
    Some(match name {
        "uncompress" | "uncompress2" => {
            let (room, n) = (read_int(uc, b, 8), if name == "uncompress" { d } else { read_int(uc, d, 8) });
            let Some(v) = (n <= MAX_HEAP).then(|| uc.mem_read_as_vec(c, n as usize).ok()).flatten() else { return Some(DATA_ERROR) };
            match miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&v, room.min(MAX_HEAP) as usize) {
                Ok(x) => {
                    put(uc, a, &x);
                    put(uc, b, &(x.len() as u64).to_le_bytes());
                    0
                }
                Err(_) => DATA_ERROR,
            }
        }
        "inflateInit_" | "inflateInit2_" => {
            // negative = no header, 16 more = gzip, 32 more = gzip or zlib
            let bits = if name == "inflateInit_" { 15 } else { b as i32 };
            if bits > 47 {
                return Some(-2i32 as u32 as u64);
            }
            let format = if bits < 0 || bits >= 16 { DataFormat::Raw } else { DataFormat::Zlib };
            let s = uc.get_data_mut();
            if s.unzips.len() < 64 {
                s.unzips.insert(a, Unzip { z: InflateState::new_boxed(format), front: (bits >= 16).then(Vec::new), behind: if bits >= 16 { 8 } else { 0 }, either: bits >= 32, done: false });
            }
            put(uc, a + 16, &[0; 8]);
            put(uc, a + 40, &[0; 8]);
            0
        }
        "inflate" => {
            // z_stream: next_in, avail_in (4 bytes), total_in, next_out, avail_out (4 bytes), total_out
            let [src, n, total_in, dst, room, total_out] = [(0, 8), (8, 4), (16, 8), (24, 8), (32, 4), (40, 8)].map(|(o, n)| read_int(uc, a + o, n));
            let Some(mut z) = uc.get_data_mut().unzips.remove(&a) else { return Some(-2i32 as u32 as u64) };
            let v = if n <= MAX_HEAP { uc.mem_read_as_vec(src, n as usize).unwrap_or_default() } else { vec![] };
            // zlib can't grow anything more than ~1000x, so don't make room for more than that
            let mut out = vec![0; room.min(v.len() as u64 * 1032 + 0x10000) as usize];
            // miniz takes a break every 32 KB, real zlib only stops when it's out of input or room
            let (mut i, mut o) = (0, 0);
            if let Some(mut front) = z.front.take() {
                if z.either && front.is_empty() && v.first().is_some_and(|x| *x != 0x1f) {
                    (z.z, z.behind) = (InflateState::new_boxed(DataFormat::Zlib), 0);
                } else {
                    let mut whole = false;
                    while !whole && i < v.len() && front.len() < 4096 {
                        front.push(v[i]);
                        i += 1;
                        whole = crate::unlock::gzip_head(&front).is_some();
                    }
                    if !front.starts_with(&[0x1f, 0x8b, 8][..front.len().min(3)]) || front.len() >= 4096 {
                        return Some(DATA_ERROR);
                    }
                    if !whole {
                        z.front = Some(front);
                    }
                }
            }
            let status = if z.done || z.front.is_some() { Ok(MZStatus::Ok) } else { loop {
                let r = inflate(&mut z.z, &v[i..], &mut out[o..], MZFlush::None);
                i += r.bytes_consumed;
                o += r.bytes_written;
                match r.status {
                    Ok(MZStatus::Ok) if r.bytes_consumed + r.bytes_written > 0 && i < v.len() && o < out.len() => {}
                    // ran dry, but not on the first go
                    Err(MZError::Buf) if i + o > 0 => break Ok(MZStatus::Ok),
                    x => break x,
                }
            } };
            z.done |= status == Ok(MZStatus::StreamEnd);
            let status = match status {
                // a checksum and the size. nobody has to check those here, the metadata has to add up anyway
                Ok(_) if z.done => {
                    let n = z.behind.min(v.len() - i);
                    (i, z.behind) = (i + n, z.behind - n);
                    Ok(if z.behind == 0 { MZStatus::StreamEnd } else { MZStatus::Ok })
                }
                x => x,
            };
            uc.get_data_mut().unzips.insert(a, z);
            let (i, o) = (i as u64, o as u64);
            put(uc, dst, &out[..o as usize]);
            for (at, x) in [(0, src + i), (16, total_in + i), (24, dst + o), (40, total_out + o)] {
                put(uc, a + at, &x.to_le_bytes());
            }
            put(uc, a + 8, &((n - i) as u32).to_le_bytes());
            put(uc, a + 32, &((room - o) as u32).to_le_bytes());
            match status {
                Ok(MZStatus::StreamEnd) => 1,
                Ok(_) => 0,
                Err(MZError::Buf) => BUF_ERROR,
                Err(_) => DATA_ERROR,
            }
        }
        "inflateEnd" => {
            uc.get_data_mut().unzips.remove(&a);
            0
        }
        _ => return None,
    })
}

/// call before writing file bytes from off to dst
fn track(uc: &mut Unicorn<State>, dst: u64, off: u64, len: u64, soft: bool) {
    // a broken game copies to anywhere, also past the last address there is
    if dst.checked_add(len).is_none() || off.checked_add(len).is_none() {
        return;
    }
    let cs = &uc.get_data().copies;
    // temp buffers get reused, grab what's in there first
    let hit = |c: &Copy| c.old.is_none() && c.dst < dst + len && dst < c.dst + c.len;
    let same = |c: &Copy| dst.wrapping_sub(c.dst) == off.wrapping_sub(c.off);
    if cs.iter().any(|c| hit(c) && same(c) && dst >= c.dst && dst + len <= c.dst + c.len) {
        return; // putting a chunk back where it came from
    }
    let reused: Vec<(usize, u64, u64)> = cs.iter().enumerate().filter(|(_, c)| hit(c) && !same(c)).map(|(i, c)| (i, c.dst, c.len)).collect();
    for (i, d, n) in reused {
        let b = uc.mem_read_as_vec(d, n as usize).unwrap_or_default();
        uc.get_data_mut().copies[i].old = Some(b);
    }
    let cs = &mut uc.get_data_mut().copies;
    match cs.iter_mut().rev().find(|c| c.old.is_none() && c.dst + c.len == dst && c.off + c.len == off) {
        Some(c) => {
            c.len += len;
            c.soft = true;
        }
        None => cs.push(Copy { dst, off, len, soft, old: None }),
    }
}

pub fn copy(uc: &mut Unicorn<State>, dst: u64, src: u64, n: u64, soft: bool) {
    if n == 0 || n > MAX_HEAP {
        return;
    }
    if let Ok(v) = uc.mem_read_as_vec(src, n as usize) {
        if let Some((off, left)) = uc.get_data().origin(src) {
            track(uc, dst, off, n.min(left), soft);
        }
        put(uc, dst, &v);
    }
}

/// n bytes of the file at pos -> dst, returns how many there were
pub fn read_file(uc: &mut Unicorn<State>, dst: u64, pos: u64, n: u64) -> u64 {
    let meta = uc.get_data().meta.clone();
    let from = meta.get(pos as usize..).unwrap_or(&[]);
    let b = &from[..from.len().min(n as usize)];
    if !b.is_empty() {
        if uc.get_data().inner.is_none() {
            track(uc, dst, pos, b.len() as u64, true);
        }
        put(uc, dst, b);
    }
    b.len() as u64
}

fn import(uc: &mut Unicorn<State>, addr: u64) {
    let name = uc.get_data().imports.get(((addr - IMPORT_BASE) / 16) as usize).cloned().unwrap_or_default();
    let x = |uc: &Unicorn<State>, r: R| uc.reg_read(r).unwrap_or(0);
    let (a, b, c, d) = (x(uc, R::X0), x(uc, R::X1), x(uc, R::X2), x(uc, R::X3));
    let v = match name.as_str() {
        "malloc" | "_Znwm" | "_Znam" | "valloc" => alloc(uc, a, 16),
        "calloc" => alloc(uc, a.saturating_mul(b), 16),
        "memalign" | "aligned_alloc" => alloc(uc, b, a),
        "posix_memalign" => {
            let p = alloc(uc, c, b);
            put(uc, a, &p.to_le_bytes());
            if p == 0 { 12 } else { 0 }
        }
        "realloc" => {
            let p = alloc(uc, b, 16);
            let had = uc.get_data().sizes.get(&a).copied().unwrap_or(0);
            if p != 0 {
                copy(uc, p, a, b.min(had), true);
            }
            p
        }
        "memcpy" | "memmove" | "__memcpy_chk" | "__memmove_chk" => {
            copy(uc, a, b, c, false);
            a
        }
        "memset" | "__memset_chk" => {
            if c <= MAX_HEAP {
                put(uc, a, &vec![b as u8; c as usize]);
            }
            a
        }
        "strlen" | "__strlen_chk" => read_cstr(uc, a).len() as u64,
        "strcpy" | "__strcpy_chk" | "strcat" | "__strcat_chk" => {
            let at = if name.contains("cat") { a + read_cstr(uc, a).len() as u64 } else { a };
            let mut v = read_cstr(uc, b);
            v.push(0);
            put(uc, at, &v);
            a
        }
        "strncpy" | "__strncpy_chk" => {
            let mut v = read_cstr(uc, b);
            v.resize(c.min(1 << 16) as usize, 0);
            put(uc, a, &v);
            a
        }
        "strdup" => {
            let mut v = read_cstr(uc, a);
            v.push(0);
            let p = alloc(uc, v.len() as u64, 16);
            put(uc, p, &v);
            p
        }
        "strchr" | "strrchr" => {
            let mut v = read_cstr(uc, a);
            v.push(0);
            let hit = |x: &u8| *x == b as u8;
            let i = if name == "strchr" { v.iter().position(hit) } else { v.iter().rposition(hit) };
            i.map_or(0, |i| a + i as u64)
        }
        "strstr" => {
            let (v, w) = (read_cstr(uc, a), read_cstr(uc, b));
            if w.is_empty() { a } else { v.windows(w.len()).position(|x| x == w).map_or(0, |i| a + i as u64) }
        }
        "strcmp" | "strncmp" | "memcmp" | "bcmp" => {
            let (p, q) = if name.starts_with("str") {
                let lim = if name == "strncmp" { c.min(512) as usize } else { 512 };
                let (mut p, mut q) = (read_cstr(uc, a), read_cstr(uc, b));
                p.truncate(lim);
                q.truncate(lim);
                (p, q)
            } else {
                let n = c.min(1 << 20) as usize;
                (uc.mem_read_as_vec(a, n).unwrap_or_default(), uc.mem_read_as_vec(b, n).unwrap_or_default())
            };
            p.cmp(&q) as i64 as u64
        }
        "__stack_chk_fail" | "abort" => {
            uc.get_data_mut().note = format!("game called {name}");
            let _ = uc.emu_stop();
            return;
        }
        "pthread_create" => {
            put(uc, a, &1u64.to_le_bytes());
            return call(uc, c, d);
        }
        "pthread_once" => {
            if read_int(uc, a, 4) != 0 {
                return ret(uc, 0);
            }
            put(uc, a, &2u32.to_le_bytes());
            return call(uc, b, 0);
        }
        "dlopen" | "android_dlopen_ext" => {
            // 0 = everything that's loaded
            let n = if a == 0 { vec![] } else { read_cstr(uc, a) };
            let file = n.rsplit(|c| *c == b'/').next().unwrap_or(&[]);
            let i = uc.get_data().libs.iter().position(|l| l.0.as_bytes() == file && a != 0);
            LIBS + i.map_or(0, |i| i as u64 + 1)
        }
        "dlsym" | "dlvsym" => find_symbol(uc, a, &String::from_utf8_lossy(&read_cstr(uc, b))),
        // a thread can quit from anywhere
        BACK | "pthread_exit" => return back(uc),
        // calls it for every lib, but only the game's own has something in it
        "dl_iterate_phdr" => {
            let info = crate::phone::about_the_game(uc);
            let _ = uc.reg_write(R::X1, 64).and_then(|_| uc.reg_write(R::X2, b));
            return call(uc, a, info);
        }
        _ => crate::phone::notes(uc, &name, [a, b, c, d]).or_else(|| file_import(uc, &name, [a, b, c, d])).or_else(|| zlib_import(uc, &name, [a, b, c, d])).or_else(|| crate::phone::import(uc, &name, [a, b, c])).unwrap_or(0),
    };
    if uc.get_data().scouting && uc.get_data().asked.is_some() {
        let _ = uc.emu_stop();
        return;
    }
    ret(uc, v);
}

/// a func from one of the libs, or one of ours. games look up the normal ones like this too, so nobody sees them
fn find_symbol(uc: &mut Unicorn<State>, lib: u64, name: &str) -> u64 {
    let s = uc.get_data_mut();
    let one = lib.checked_sub(LIBS + 1).and_then(|i| s.libs.get(i as usize));
    let hit = match one {
        Some(l) => l.1.get(name),
        None => s.libs.iter().find_map(|l| l.1.get(name)),
    };
    if let Some(at) = hit {
        return LOAD_BASE.wrapping_add(*at);
    }
    let i = s.imports.iter().position(|n| n == name).or_else(|| {
        (one.is_none() && !name.is_empty() && s.imports.len() < s.back_at as usize + LOOKED_UP).then(|| {
            s.imports.push(name.into());
            s.imports.len() - 1
        })
    });
    i.filter(|i| *i as u64 != s.back_at && one.is_none()).map_or(0, |i| IMPORT_BASE + i as u64 * 16)
}

/// None = not a file func, or not one we know
fn file_import(uc: &mut Unicorn<State>, name: &str, [a, b, c, d]: [u64; 4]) -> Option<u64> {
    let len = uc.get_data().meta.len() as u64;
    Some(match name {
        "open" | "open64" | "__open_2" => {
            let n = read_cstr(uc, a);
            uc.get_data_mut().open(&n).unwrap_or(FAIL)
        }
        "openat" | "openat64" | "__openat_2" => {
            let n = read_cstr(uc, b);
            uc.get_data_mut().open(&n).unwrap_or(FAIL)
        }
        "fopen" | "fopen64" => {
            let n = read_cstr(uc, a);
            uc.get_data_mut().open(&n).unwrap_or(0)
        }
        // nobody looks inside that one
        "AAssetManager_fromJava" => (b != 0) as u64 * ARGS,
        "AAssetManager_open" => {
            let n = read_cstr(uc, b);
            uc.get_data_mut().open(&n).unwrap_or(0)
        }
        "read" | "__read_chk" | "AAsset_read" => {
            let Some(p) = uc.get_data_mut().pos(a).copied() else { return Some(FAIL) };
            let n = read_file(uc, b, p, c);
            *uc.get_data_mut().pos(a)? += n;
            n
        }
        "pread" | "pread64" | "__pread_chk" | "__pread64_chk" => {
            if uc.get_data_mut().pos(a).is_none() {
                return Some(FAIL);
            }
            read_file(uc, b, d, c)
        }
        "fread" | "__fread_chk" => {
            // the _chk one has the buffer size as last arg but the same first four
            let p = uc.get_data_mut().pos(d).copied()?;
            let n = read_file(uc, a, p, b.saturating_mul(c));
            *uc.get_data_mut().pos(d)? += n;
            n.checked_div(b)?
        }
        "lseek" | "lseek64" | "AAsset_seek" | "AAsset_seek64" => uc.get_data_mut().seek(a, b, c).unwrap_or(FAIL),
        "fseek" | "fseeko" | "fseeko64" => uc.get_data_mut().seek(a, b, c).map_or(FAIL, |_| 0),
        "rewind" => uc.get_data_mut().seek(a, 0, 0)?,
        "ftell" | "ftello" | "ftello64" => uc.get_data_mut().pos(a).copied().unwrap_or(FAIL),
        "feof" => (uc.get_data_mut().pos(a).copied()? >= len) as u64,
        "fileno" => a,
        "AAsset_getLength" | "AAsset_getLength64" => uc.get_data_mut().pos(a).map_or(0, |_| len),
        "AAsset_getRemainingLength" | "AAsset_getRemainingLength64" => uc.get_data_mut().pos(a).map_or(0, |p| len.saturating_sub(*p)),
        "AAsset_getBuffer" => uc.get_data_mut().pos(a).map_or(0, |_| META),
        "fstat" | "fstat64" => {
            if uc.get_data_mut().pos(a).is_none() {
                return Some(FAIL);
            }
            write_stat(uc, b, len)
        }
        "stat" | "stat64" | "lstat" | "access" => {
            let n = read_cstr(uc, a);
            if !uc.get_data().wanted(&n) {
                return Some(FAIL);
            }
            if name == "access" { 0 } else { write_stat(uc, b, len) }
        }
        "mmap" | "mmap64" => {
            let (fd, off) = (uc.reg_read(R::X4).unwrap_or(0), uc.reg_read(R::X5).unwrap_or(0));
            if d & 0x10 != 0 {
                return Some(FAIL); // wants a fixed address
            }
            if d & 0x20 == 0 {
                return Some(uc.get_data_mut().pos(fd).filter(|_| off < len).map_or(FAIL, |_| META + off));
            }
            match alloc(uc, b, 4096) {
                0 => FAIL,
                p => p,
            }
        }
        "__errno" => TLS + 0x800,
        _ => return None,
    })
}

/// only the size and "it's a regular file", rest stays 0
fn write_stat(uc: &mut Unicorn<State>, at: u64, len: u64) -> u64 {
    let mut b = [0u8; 128];
    b[16..20].copy_from_slice(&0o100644u32.to_le_bytes());
    b[48..56].copy_from_slice(&len.to_le_bytes());
    put(uc, at, &b);
    0
}

/// every lib in pieces: code, data, and the rest
fn spots(e: &Elf) -> Spots {
    let mut out = vec![];
    for l in &e.libs {
        let (mut at, end) = (l.spot.0, page(l.spot.1));
        let kind = |at: u64| {
            let is = |v: &[(u64, u64)]| v.iter().any(|p| (p.0 & !0xfff..page(p.1)).contains(&at));
            if is(&e.exec) { "r-xp" } else if is(&e.write) { "rw-p" } else { "r--p" }
        };
        while at < end {
            let (from, what) = (at, kind(at));
            while at < end && kind(at) == what {
                at += 4096;
            }
            out.push((l.name.clone(), LOAD_BASE + from, LOAD_BASE + at, what));
        }
    }
    out.into()
}

/// what to do differently on a run
#[derive(Clone, Copy)]
pub struct How {
    /// hand the file to the first func that gets passed its name. skips the game's own file wrapper,
    /// but if that func decrypts too it never gets to
    pub shortcut: bool,
    /// follow every read and write to catch output that never goes through memcpy. ~4x slower
    pub watch: bool,
}

/// one scout emulator tries every guess (setting one up is slow on big games, so it rewinds), and whoever asks
/// for the file gets a proper run in a new one
pub struct Emu<'a> {
    scout: Unicorn<'a, State>,
    regs: Context,
    start: Arc<Start<'a>>,
}

/// the game right after its constructors ran. every emulator starts from here, so it doesn't matter which one runs what
#[derive(Clone)]
pub struct Start<'a> {
    e: &'a Elf,
    meta: Arc<[u8]>,
    wants: Option<Arc<str>>,
    /// pages the constructors changed, on top of image + metadata + zeros
    saved: HashMap<u64, Vec<u8>>,
    heap: u64,
    imports: Vec<String>,
    /// where the loader left the file, for calling getters after it
    copies: Vec<Copy>,
    files: Vec<u64>,
    libs: Libs,
    spots: Spots,
    sizes: HashMap<u64, u64>,
    ticks: u64,
    java: Java,
}

fn er(x: unicorn_engine::uc_error) -> String {
    format!("emulator: {x:?}")
}

/// everything mapped, args set, ready to jump somewhere
fn machine<'a>(e: &Elf, meta: Arc<[u8]>, java: Java) -> Result<Unicorn<'a, State>, String> {
    let st = State {
        imports: e.imports.iter().cloned().chain([BACK.to_string()]).collect(),
        back_at: e.imports.len() as u64,
        libs: Arc::new([]),
        spots: Arc::new([]),
        notes: vec![],
        funcs: e.funcs.iter().map(|f| f.0 + LOAD_BASE).collect(),
        meta: meta.clone(),
        wants: None,
        java,
        heap: HEAP,
        asked: None,
        early: false,
        inner: None,
        copies: vec![],
        files: vec![],
        streams: vec![],
        bits: None,
        read_at: None,
        wrote: false,
        sizes: HashMap::new(),
        unzips: HashMap::new(),
        back: vec![],
        scouting: false,
        shortcut: true,
        passed: None,
        blocks: 0,
        ticks: 0,
        max_alloc: 0,
        note: String::new(),
        booting: false,
        dirty: HashSet::new(),
        last_dirty: 0,
    };
    let mut uc = Unicorn::new_with_data(Arch::ARM64, Mode::LITTLE_ENDIAN, st).map_err(er)?;
    uc.mem_map(LOAD_BASE, e.image.len() as u64, Prot::ALL).map_err(er)?;
    uc.mem_write(LOAD_BASE, &e.image).map_err(er)?;
    let imp = page((e.imports.len() + 1 + LOOKED_UP) as u64 * 16);
    for (a, n) in [(STACK, STACK_SZ), (TLS, 0x1000), (ARGS, 0x10000), (META, page(meta.len() as u64) + 0x1000), (HEAP, MAX_HEAP), (IMPORT_BASE, imp), (DONE, 0x1000)] {
        uc.mem_map(a, n, Prot::ALL).map_err(er)?;
    }
    uc.mem_write(META, &meta).map_err(er)?;
    let ret_op = 0xd65f_03c0u32.to_le_bytes();
    uc.mem_write(IMPORT_BASE, &ret_op.repeat(imp as usize / 4)).map_err(er)?;
    uc.mem_write(DONE, &ret_op).map_err(er)?;
    java::map(&mut uc)?;
    hooks(&mut uc)?;

    uc.reg_write(R::SP, STACK + STACK_SZ - 0x10000).map_err(er)?;
    uc.reg_write(R::TPIDR_EL0, TLS + 0x100).map_err(er)?;
    uc.reg_write(R::CPACR_EL1, 3 << 20).map_err(er)?; // enable neon
    uc.reg_write(R::LR, DONE).map_err(er)?;
    for (i, r) in [R::X0, R::X1, R::X2, R::X3].into_iter().enumerate() {
        uc.reg_write(r, ARGS + 0x1000 * i as u64).map_err(er)?;
    }
    Ok(uc)
}

/// what java calls gets what java would hand it
fn enter(uc: &mut Unicorn<State>, entry: u64) {
    let args = java::called_by_java(uc, LOAD_BASE.wrapping_add(entry), LOAD_BASE).unwrap_or_default();
    set_args(uc, &args);
}

fn set_args(uc: &mut Unicorn<State>, args: &[u64]) {
    for (r, v) in [R::X0, R::X1, R::X2, R::X3, R::X4, R::X5, R::X6, R::X7].into_iter().zip(args) {
        let _ = uc.reg_write(r, *v);
    }
}

impl<'a> Emu<'a> {
    pub fn new(e: &'a Elf, meta: &[u8], app: Arc<App>) -> Result<Emu<'a>, String> {
        Self::with(e, meta, app, None)
    }

    fn with(e: &'a Elf, meta: &[u8], app: Arc<App>, wants: Option<Arc<str>>) -> Result<Emu<'a>, String> {
        let libs = e.libs.iter().map(|l| (l.name.clone(), l.exports.clone())).collect();
        let spots = spots(e);
        let mut start = Start { e, wants, spots, meta: meta.into(), saved: HashMap::new(), heap: HEAP, imports: vec![], libs, sizes: HashMap::new(), ticks: 0, copies: vec![], files: vec![], java: Java::new(app) };
        let (mut scout, regs) = start.scout()?;
        scout.get_data_mut().booting = true;
        start.boot(&mut scout, &regs)?;
        scout.get_data_mut().booting = false;
        let mut m = Emu { scout, regs, start: Arc::new(start) };
        m.rewind()?;
        Ok(m)
    }

    /// lets one of the app's libs open one of the app's own files, and gives back every whole .dex, .jar or .zip that's in
    /// memory after. those carry checksums, so nobody has to know how it was locked
    pub fn unpack(e: &'a Elf, file: &[u8], name: &str, app: Arc<App>, stop: Instant) -> Result<Vec<Vec<u8>>, String> {
        let mut m = Self::with(e, file, app, Some(name.into()))?;
        let mut got = m.whole_files();
        // most do it right when they get loaded. the others wait til java calls them, and some need more than one call
        for fresh in [true, false] {
            m.rewind()?;
            let all = java::natives(&mut m.scout, LOAD_BASE);
            for (at, class, sig) in all.into_iter().take(64) {
                if !got.is_empty() || Instant::now() > stop {
                    return Ok(got);
                }
                if fresh {
                    m.rewind()?;
                } else {
                    m.scout.context_restore(&m.regs).map_err(er)?;
                }
                let args = java::with_the_file(&mut m.scout, &class, &sig, name);
                set_args(&mut m.scout, &args);
                let left = stop.saturating_duration_since(Instant::now()).as_micros() as u64;
                m.scout.get_data_mut().blocks = 0;
                let _ = m.scout.emu_start(at, DONE, UNPACK.min(left.max(1)), 0);
                got = m.whole_files();
            }
        }
        Ok(got)
    }

    fn whole_files(&self) -> Vec<Vec<u8>> {
        let (uc, e, file) = (&self.scout, self.start.e, &self.start.meta);
        let mut out: Vec<Vec<u8>> = vec![];
        for (at, n) in [(HEAP, uc.get_data().heap - HEAP), (META, file.len() as u64), (LOAD_BASE, e.image.len() as u64)] {
            let Ok(b) = uc.mem_read_as_vec(at, n as usize) else { continue };
            let (mut i, mut tries) = (0, 0);
            while i + 64 < b.len() && tries < 256 {
                i += 1;
                if !matches!(&b[i - 1..i + 3], b"dex\n" | b"PK\x03\x04") {
                    continue;
                }
                tries += 1;
                let Some(f) = crate::proof::whole(&b[i - 1..]) else { continue };
                i += f.len() - 1;
                // it was lying around like that before anything ran
                let known = |b: &[u8]| b.windows(64).any(|w| w == &f[..64]);
                if out.len() < 256 && !out.iter().any(|o| o == f) && !known(&e.image) && !known(file) {
                    out.push(f.to_vec());
                }
            }
        }
        out
    }

    /// what other emulators need to do the same as this one
    pub fn start(&self) -> Arc<Start<'a>> {
        self.start.clone()
    }

    /// another one of the same game, without running its constructors again
    pub fn again(start: Arc<Start<'a>>) -> Result<Emu<'a>, String> {
        let (mut scout, regs) = start.scout()?;
        start.fill(&mut scout)?;
        let mut m = Emu { scout, regs, start };
        m.rewind()?;
        Ok(m)
    }

    fn rewind(&mut self) -> Result<(), String> {
        let dirty = std::mem::take(&mut self.scout.get_data_mut().dirty);
        for p in dirty {
            let at = p << 12;
            let mut b = vec![0u8; 4096];
            if let Some(x) = self.start.saved.get(&p) {
                b.copy_from_slice(x);
            } else {
                for (base, src) in [(LOAD_BASE, &self.start.e.image[..]), (META, &self.start.meta[..])] {
                    if let Some(x) = at.checked_sub(base).and_then(|o| src.get(o as usize..)) {
                        let n = x.len().min(4096);
                        b[..n].copy_from_slice(&x[..n]);
                    }
                }
            }
            let _ = self.scout.mem_write(at, &b); // only fails for unmapped, nothing to undo there
        }
        self.scout.context_restore(&self.regs).map_err(er)?;
        let s = self.scout.get_data_mut();
        s.heap = self.start.heap;
        s.imports.truncate(self.start.imports.len());
        s.asked = None;
        s.early = false;
        s.copies.clone_from(&self.start.copies);
        s.unzips.clear();
        s.back.clear();
        s.files.clone_from(&self.start.files);
        s.notes.clear();
        let heap = s.heap;
        s.sizes.retain(|at, _| *at < heap); // constructors' buffers are still there
        s.blocks = 0;
        // else what a func sees on its clock depends on who went before it
        s.ticks = self.start.ticks;
        s.java.rewind(&self.start.java);
        s.max_alloc = 0;
        s.note.clear();
        s.last_dirty = 0;
        Ok(())
    }

    /// the game's lib after its constructors ran
    pub fn image(&mut self) -> Result<Vec<u8>, String> {
        self.rewind()?;
        self.scout.mem_read_as_vec(LOAD_BASE, self.start.e.image.len()).map_err(er)
    }

    /// does this func ever ask for the metadata file?
    pub fn asks(&mut self, entry: u64) -> Result<bool, String> {
        self.rewind()?;
        enter(&mut self.scout, entry);
        let _ = self.scout.emu_start(LOAD_BASE + entry, DONE, 10_000_000, 0);
        Ok(self.scout.get_data().asked.is_some())
    }

    /// runs every func for a moment and notes the strings they pass on. keys often only exist in code, never as a
    /// string in the file
    pub fn strings(&mut self, stop: Instant) -> Result<HashSet<Vec<u8>>, String> {
        let (start, next, out) = (self.start(), AtomicUsize::new(0), Mutex::new(HashSet::new()));
        let funcs = &start.e.funcs;
        let work = |m: &mut Emu| -> Result<(), String> {
            m.scout.get_data_mut().passed = Some(HashSet::new());
            while let Some((i, &(f, _))) = Some(next.fetch_add(1, Relaxed)).and_then(|i| Some((i, funcs.get(i)?))).filter(|_| Instant::now() <= stop) {
                crate::also(format_args!("looking for strings in function {} of {}", i + 1, funcs.len()));
                m.rewind()?;
                let _ = m.scout.emu_start(LOAD_BASE + f, DONE, 200_000, 0);
            }
            out.lock().unwrap().extend(m.scout.get_data_mut().passed.take().unwrap_or_default());
            Ok(())
        };
        // small ones are done before another emulator is even ready
        let more = (threads::workers() - 1).min(start.fitting() - 1).min(funcs.len() / 500);
        std::thread::scope(|s| {
            let others: Vec<_> = (0..more).map(|_| s.spawn(|| match Emu::again(start.clone()) {
                Ok(mut m) => work(&mut m),
                // no memory for another one = the rest can do it
                Err(_) => Ok(()),
            })).collect();
            work(self)?;
            others.into_iter().try_for_each(|t| t.join().unwrap())
        })?;
        Ok(out.into_inner().unwrap())
    }

    /// runs the loader and stays there, so its getters can be called. gives back what it already opened, as (where in the file, bytes)
    pub fn stay(&mut self, entry: u64, shortcut: bool, deadline: Instant) -> Result<Vec<(usize, Vec<u8>)>, String> {
        self.rewind()?;
        let s = self.scout.get_data_mut();
        (s.scouting, s.shortcut) = (false, shortcut);
        s.bits = Some(Bits { seen: vec![0; self.start.meta.len()], call: 1, until: deadline, late: false, fresh: 0, run: (0, 0), wrote: true, outs: vec![], opened: vec![] });
        self.scout.add_mem_hook(HookType::MEM_WRITE, 1, 0, |uc, _, at, n, _| {
            if !(STACK..STACK + STACK_SZ).contains(&at) {
                uc.get_data_mut().bit_write(at, n as u64);
            }
            true
        }).map_err(er)?;
        // the file, the heap, and the game's own memory. it can keep things in there too
        for (from, to) in [(META, HEAP + MAX_HEAP), (LOAD_BASE, LOAD_BASE + self.start.e.image.len() as u64)] {
            self.scout.add_mem_hook(HookType::MEM_READ, from, to, |uc, _, at, n, _| {
                uc.get_data_mut().bit_read(at, n as u64);
                true
            }).map_err(er)?;
        }
        self.scout.mem_map(ROOM, 1 << 20, Prot::ALL).map_err(er)?;
        let left = deadline.saturating_duration_since(Instant::now()).as_micros() as u64;
        enter(&mut self.scout, entry);
        let _ = self.scout.emu_start(LOAD_BASE + entry, DONE, per_try_micros(self.start.meta.len(), true, left), 0);
        let s = self.scout.get_data_mut();
        s.shortcut = false;
        let (copies, files) = (s.copies.iter().filter(|c| c.old.is_none()).cloned().collect(), s.files.clone());
        if let Some(b) = &mut s.bits {
            b.opened = std::mem::take(&mut b.outs);
        }
        let opened = self.scout.get_data().bits.iter().flat_map(|b| &b.opened).filter_map(|o| self.part(o.dst, o.off, o.len)).collect();
        // from now on every rewind goes back to right here
        let mut here = Start { copies, files, ..(*self.start).clone() };
        here.save(&self.scout);
        self.start = Arc::new(here);
        self.rewind()?;
        Ok(opened)
    }

    /// calls a func with a number, the other arg is room to write to. gives back what part of the file it opened, but only if that's
    /// what it returns or what it put in that room. anything else could be half done
    pub fn get(&mut self, entry: u64, i: u64, room_first: bool) -> Result<Option<(usize, Vec<u8>)>, String> {
        self.rewind()?;
        if let Some(b) = &mut self.scout.get_data_mut().bits {
            b.call += 1;
            b.late = false;
            b.until = Instant::now() + std::time::Duration::from_micros(2_000_000 + self.start.meta.len() as u64);
            (b.fresh, b.run, b.wrote) = (0, (0, 0), true);
            b.outs.clear();
        }
        let (at, room) = if room_first { (R::X1, R::X0) } else { (R::X0, R::X1) };
        self.scout.reg_write(at, i).map_err(er)?;
        self.scout.reg_write(room, ROOM).map_err(er)?;
        // no time limit from unicorn, that one sleeps for longer than most of these run
        let end = self.scout.emu_start(LOAD_BASE + entry, DONE, 0, 0);
        if end.is_err() || self.scout.reg_read(R::PC) != Ok(DONE) {
            return Ok(None);
        }
        let back = self.scout.reg_read(R::X0).map_err(er)?;
        let s = self.scout.get_data();
        let Some(bits) = &s.bits else { return Ok(None) };
        let hit = [back, ROOM].into_iter().find_map(|p| {
            let copies = s.copies.iter().skip(self.start.copies.len()).filter(|c| c.old.is_none());
            bits.outs.iter().map(|o| (o.dst, o.off, o.len)).chain(copies.map(|c| (c.dst, c.off, c.len))).find(|o| (o.0..o.0 + o.2).contains(&p))
        });
        let old = |at: u64| bits.opened.iter().find(|o| (o.dst..o.dst + o.len).contains(&at)).map(|o| (o.off + at - o.dst, o.dst + o.len - at));
        let zero = |at: u64| self.scout.mem_read_as_vec(at, 1).is_ok_and(|b| b == [0]);
        Ok(match hit {
            // in place, and it stopped at a 0. nobody writes that one again
            Some((dst, off, len)) if old(dst + len).is_some_and(|o| o.0 == off + len) && zero(dst + len) => self.part(dst, off, len + 1),
            Some((dst, off, len)) => self.part(dst, off, len),
            // the loader asked for this string before us, or there's nothing in it. then the game only says where it is
            // where a buffer starts it's all of that
            None => bits.opened.iter().find(|o| o.dst == back).and_then(|o| self.part(o.dst, o.off, o.len)).or_else(|| old(back).and_then(|(off, left)| {
                let (off, mut b) = self.part(back, off, left.min(MAX_STRING))?;
                b.truncate(b.iter().position(|x| *x == 0)? + 1);
                Some((off, b))
            })),
        })
    }

    /// did the last get() never come back?
    pub fn late(&self) -> bool {
        self.scout.get_data().bits.as_ref().is_some_and(|b| b.late)
    }

    /// reads one opened part, never more of it than the file has
    fn part(&self, dst: u64, off: u64, len: u64) -> Option<(usize, Vec<u8>)> {
        let n = len.min((self.start.meta.len() as u64).saturating_sub(off)) as usize;
        Some((off as usize, self.scout.mem_read_as_vec(dst, n).ok()?)).filter(|_| n > 0)
    }
}

impl<'a> Start<'a> {
    /// how many emulators there's memory for. each one is a copy of the whole game
    pub fn fitting(&self) -> usize {
        threads::fitting(self.e.image.len() + self.meta.len() + (64 << 20))
    }

    /// everything's mapped and nothing ran yet
    fn scout(&self) -> Result<(Unicorn<'a, State>, Context), String> {
        let mut uc = machine(self.e, self.meta.clone(), self.java.clone())?;
        uc.add_mem_hook(HookType::MEM_WRITE, 1, 0, |uc, _, at, n, _| {
            uc.get_data_mut().touch(at, n as u64);
            true
        })
        .map_err(er)?;
        uc.get_data_mut().wants = self.wants.clone();
        uc.get_data_mut().libs = self.libs.clone();
        uc.get_data_mut().spots = self.spots.clone();
        // for a game it's enough to know who asks. here it has to go on til it's unpacked
        uc.get_data_mut().scouting = self.wants.is_none();
        let regs = uc.context_init().map_err(er)?;
        Ok((uc, regs))
    }

    /// constructors unscramble strings and fill tables the loader needs later. one crashing is fine
    fn boot(&mut self, uc: &mut Unicorn<State>, regs: &Context) -> Result<(), String> {
        let t0 = Instant::now();
        for (i, &f) in self.e.init.iter().enumerate() {
            crate::also(format_args!("starting the game's library, part {} of {}", i + 1, self.e.init.len()));
            let _ = uc.emu_start(f, DONE, 5_000_000, 0);
            uc.context_restore(regs).map_err(er)?;
            if uc.get_data().blocks > INIT_BLOCKS || t0.elapsed().as_secs() > 20 {
                break;
            }
        }
        // on a phone java loaded the lib, so it's java's turn now
        for part in [java::starts, java::told] {
            for (at, args) in part(uc, LOAD_BASE) {
                if uc.get_data().blocks > INIT_BLOCKS || t0.elapsed().as_secs() > 20 {
                    break;
                }
                set_args(uc, &args);
                let _ = uc.emu_start(at, DONE, if self.wants.is_some() { UNPACK } else { 5_000_000 }, 0);
                uc.context_restore(regs).map_err(er)?;
            }
        }
        self.save(uc);
        Ok(())
    }

    fn save(&mut self, uc: &Unicorn<State>) {
        let pages: Vec<u64> = uc.get_data().dirty.iter().copied().filter(|p| !(STACK..STACK + STACK_SZ).contains(&(p << 12))).collect();
        for p in pages {
            // wild writes to unmapped memory end up in here too, skip those
            if let Ok(b) = uc.mem_read_as_vec(p << 12, 4096) {
                self.saved.insert(p, b);
            }
        }
        let s = uc.get_data();
        self.heap = s.heap;
        self.imports = s.imports.clone();
        self.sizes = s.sizes.iter().filter(|x| *x.0 < s.heap).map(|(a, n)| (*a, *n)).collect();
        self.ticks = s.ticks;
        self.java = s.java.clone();
    }

    /// puts everything the constructors did into a new one
    fn fill(&self, uc: &mut Unicorn<State>) -> Result<(), String> {
        for (p, b) in &self.saved {
            uc.mem_write(p << 12, b).map_err(er)?;
        }
        let s = uc.get_data_mut();
        s.heap = self.heap;
        // constructors can hold on to addresses they looked up
        s.libs = self.libs.clone();
        s.spots = self.spots.clone();
        s.imports = self.imports.clone();
        s.ticks = self.ticks;
        s.sizes = self.sizes.clone();
        s.java = self.java.clone();
        Ok(())
    }

    /// inner = what came out of the file on an earlier run, treat that like it's the file
    pub fn run(&self, entry: u64, how: How, inner: Option<Buffer>, deadline: Instant) -> Result<Option<Run>, String> {
        let mut uc = machine(self.e, self.meta.clone(), self.java.clone())?;
        self.fill(&mut uc)?;
        let s = uc.get_data_mut();
        s.shortcut = how.shortcut;
        s.inner = inner.map(|b| (b.0, b.1));
        if how.watch {
            watch(&mut uc)?;
        }
        // null deref after the decrypt is fine, rest of il2cpp isn't set up.
        // only funcs that already asked for the file reach here, so a generous budget is safe: a big file takes longer to
        // decrypt than a small one, and watching memory is ~3x slower again. bounded by the time left for the whole search
        let remaining = deadline.saturating_duration_since(Instant::now()).as_micros() as u64;
        let micros = per_try_micros(self.meta.len(), how.watch, remaining);
        // for tests: a computer that's this slow
        let micros = std::env::var("UNMETA_TRY").ok().and_then(|n| n.parse::<u64>().ok()).map_or(micros, |ms| ms.saturating_mul(1000).clamp(1, micros));
        enter(&mut uc, entry);
        let mut begin = Instant::now();
        let mut end = uc.emu_start(LOAD_BASE + entry, DONE, micros, 0);
        // a slow computer isn't the game's fault: as long as more of the file keeps getting unlocked it can go on
        let mut part = micros;
        let mut done = 0.0;
        while end.is_ok() && begin.elapsed().as_micros() as u64 >= part && uc.get_data().note.is_empty() && Instant::now() < deadline {
            let (pc, now) = (uc.reg_read(R::PC).unwrap_or(DONE), unlocked(&uc));
            if pc == DONE || now <= done || now >= 1.0 {
                break;
            }
            done = now;
            part = (micros / 3).min(deadline.saturating_duration_since(Instant::now()).as_micros() as u64).max(1);
            begin = Instant::now();
            end = uc.emu_start(pc, DONE, part, 0);
        }
        crate::at(3, unlocked(&uc), "the game's own loader is done");
        let raw_pc = uc.reg_read(R::PC).unwrap_or(0);
        let pc = if raw_pc >= LOAD_BASE && raw_pc < LOAD_BASE + self.e.image.len() as u64 { raw_pc - LOAD_BASE } else { raw_pc };
        let s = uc.get_data();
        let Some(asked) = s.asked.clone() else { return Ok(None) };
        let stopped = match (&end, s.note.is_empty()) {
            (_, false) => format!("{} at {pc:#x}", s.note),
            (Ok(_), _) if pc == DONE => "returned normally".into(),
            (Ok(_), _) => format!("stopped at {pc:#x}"),
            (Err(x), _) => format!("{x:?} at {pc:#x}"),
        };
        let stopped = stopped + &s.java.unknown.as_ref().map_or(String::new(), |u| format!(", and it asked java for {u}"));
        let (file, len) = s.file();
        let pieces = s
            .copies
            .iter()
            .filter_map(|c| {
                let bytes = c.old.clone().or_else(|| uc.mem_read_as_vec(c.dst, c.len as usize).ok())?;
                Some(Piece { at: c.off as usize, bytes, soft: c.soft, guess: false })
            })
            .chain(s.streams.iter().filter(|x| x.len >= MIN_STREAM && x.off < len).filter_map(|x| {
                let n = x.len.min(len - x.off);
                Some(Piece { at: x.off as usize, bytes: uc.mem_read_as_vec(x.dst, n as usize).ok()?, soft: false, guess: true })
            }))
            .collect();
        let in_place = uc.mem_read_as_vec(file, len as usize).map_err(er)?;
        // pieces go back where they came from in the file. that's wrong if it got unpacked, reordered or had something in
        // front, so also grab every buffer that simply looks like a clean file now
        let clean = |b: &[u8]| b.starts_with(&crate::layout::MAGIC.to_le_bytes());
        let mut images: Vec<Vec<u8>> = s.sizes.iter().filter(|(at, n)| **n >= 256 && uc.mem_read_as_vec(**at, 4).is_ok_and(|b| clean(&b)))
            .filter_map(|(at, n)| uc.mem_read_as_vec(*at, *n as usize).ok()).take(8).collect();
        images.extend((4..in_place.len().min(4096)).find(|i| clean(&in_place[*i..])).map(|i| in_place[i..].to_vec()));
        images.sort_by_key(|b| b.len());
        // the start is enough to tell, anything that small isn't metadata
        let raw = &self.meta[..self.meta.len().min(64)];
        let mut unpacked: Vec<Buffer> = s.sizes.iter().filter(|(at, n)| **at >= self.heap && **n >= 4096 && **n <= MAX_HEAP && uc.mem_read_as_vec(**at, 64).is_ok_and(|b| !b.starts_with(raw) && b.iter().any(|x| *x != 0)))
            .map(|(at, n)| Buffer(*at, *n)).collect();
        unpacked.sort_by_key(|b| (std::cmp::Reverse(b.1), b.0));
        // a box in a box in a box: the file is smaller than all of them, but it's one of the last things the game made
        let mut rest = unpacked.split_off(unpacked.len().min(3));
        rest.sort_by_key(|b| std::cmp::Reverse(b.0));
        unpacked.extend(rest.into_iter().take(9));
        let max_alloc = s.max_alloc;
        Ok(Some(Run { asked, unpacked, early: uc.get_data().early, images, pieces, in_place, stopped, max_alloc }))
    }
}

/// how much of the file isn't what it was anymore, going by a few bytes from all over it. only for the progress squares
fn unlocked(uc: &Unicorn<State>) -> f32 {
    const SPOTS: usize = 240;
    const N: usize = 8;
    let s = uc.get_data();
    if s.meta.len() < SPOTS * N {
        return 0.0;
    }
    let at = |i: usize| (s.meta.len() - N) * i / (SPOTS - 1);
    let new = |i: usize, p: u64| {
        let mut b = [0; N];
        uc.mem_read(p, &mut b).is_ok() && b != s.meta[at(i)..at(i) + N]
    };
    let mut done = [false; SPOTS];
    // unpacked files don't line up with the one in the apk
    if s.inner.is_none() {
        done.iter_mut().enumerate().for_each(|(i, d)| *d = new(i, META + at(i) as u64));
    }
    let copies = s.copies.iter().rev().take(2000).filter(|c| c.old.is_none()).map(|c| (c.dst, c.off, c.len));
    for (dst, off, len) in copies.chain(s.streams.iter().map(|c| (c.dst, c.off, c.len))) {
        for i in 0..SPOTS {
            let p = at(i) as u64;
            if !done[i] && p >= off && p + N as u64 <= off.saturating_add(len) {
                done[i] = s.inner.is_some() || new(i, dst + (p - off));
            }
        }
    }
    done.iter().filter(|d| **d).count() as f32 / SPOTS as f32
}

/// a call is about to happen. could any of the args be a key?
fn note_strings(uc: &mut Unicorn<State>) {
    /// nobody's key is longer
    const LONGEST: usize = 64;
    let text = |uc: &Unicorn<State>, p: u64| {
        let mut b = [0u8; LONGEST];
        // the memory can end right behind it
        let n = [LONGEST, 16].into_iter().find(|n| uc.mem_read(p, &mut b[..*n]).is_ok())?;
        let n = b[..n].iter().position(|c| !(32..127).contains(c)).unwrap_or(n);
        (n >= 4).then(|| b[..n].to_vec())
    };
    for r in [R::X0, R::X1, R::X2, R::X3] {
        let p = uc.reg_read(r).unwrap_or(0);
        if p < 0x1000 {
            continue;
        }
        // char *, or a std::string: short ones sit inside it behind a length byte, long ones behind a pointer
        let far = read_int(uc, p.wrapping_add(16), 8);
        let all = [text(uc, p), text(uc, p.wrapping_add(1)), if far > 0x1000 { text(uc, far) } else { None }];
        uc.get_data_mut().passed.as_mut().unwrap().extend(all.into_iter().flatten());
    }
}

fn hooks(uc: &mut Unicorn<State>) -> Result<(), String> {
    uc.add_block_hook(1, 0, |uc, pc, _| {
        if uc.get_data().passed.is_some() && (pc >= IMPORT_BASE || uc.get_data().funcs.contains(&pc)) {
            note_strings(uc);
        }
        if pc >= IMPORT_BASE {
            return import(uc, pc);
        }
        if (java::JAVA..java::JAVA + java::SIZE).contains(&pc) {
            let v = java::call(uc, pc);
            if v.is_none() && uc.get_data().note.is_empty() {
                uc.get_data_mut().note = "the game told java to give up".into();
                let _ = uc.emu_stop();
                return;
            }
            if uc.get_data().scouting && !uc.get_data().booting && uc.get_data().asked.is_some() {
                let _ = uc.emu_stop();
                return;
            }
            return ret(uc, v.unwrap_or(0));
        }
        let s = uc.get_data_mut();
        s.blocks += 1;
        s.ticks += 1;
        if s.blocks % (1 << 14) == 0 && s.asked.is_some() && !s.scouting && s.bits.as_ref().is_none_or(|b| b.call == 1) && crate::due() == Some(3) {
            let n = s.blocks as f32 / 1e6;
            crate::at(3, unlocked(uc), format_args!("running the game's own loader, {n:.1} million steps so far"));
        }
        let s = uc.get_data_mut();
        if s.passed.is_some() && s.blocks > KEY_BLOCKS {
            let _ = uc.emu_stop();
            return;
        }
        // never asked for the file = not the loader, bail
        if s.asked.is_none() && s.blocks > if s.booting { INIT_BLOCKS } else { LOADER_BLOCKS } {
            let _ = uc.emu_stop();
            return;
        }
        // a getter that goes on forever
        if s.bits.as_ref().is_some_and(|b| b.call > 1 && (s.blocks > GETTER_BLOCKS + b.fresh * 1000 || s.blocks % 1024 == 0 && Instant::now() > b.until)) {
            s.bits.as_mut().unwrap().late = true;
            let _ = uc.emu_stop();
            return;
        }
        if s.shortcut && s.asked.is_none() && !s.booting && s.funcs.contains(&pc) {
            for r in [R::X0, R::X1] {
                let p = uc.reg_read(r).unwrap_or(0);
                let n = read_cstr(uc, p);
                // unity's own code joins the folder "Metadata" into the path first, that func isn't after the file
                let folder = n.rsplit(|c| *c == b'/').next().is_some_and(|x| x.eq_ignore_ascii_case(b"metadata"));
                if p > 0x1000 && !folder && looks_like_metadata_name(&n) {
                    uc.get_data_mut().early = true;
                    uc.get_data_mut().asked = Some(String::from_utf8_lossy(&n).into());
                    if uc.get_data().scouting {
                        let _ = uc.emu_stop();
                        return;
                    }
                    // some loaders pass the size back through a later arg
                    return ret(uc, META);
                }
            }
        }
    })
    .map_err(er)?;
    uc.add_intr_hook(|uc, n| {
        uc.get_data_mut().note = format!("syscall/exception {n}");
        let _ = uc.emu_stop();
    })
    .map_err(er)?;
    Ok(())
}

fn watch(uc: &mut Unicorn<State>) -> Result<(), String> {
    uc.add_mem_hook(HookType::MEM_WRITE, 1, 0, |uc, _, at, n, _| {
        let s = uc.get_data_mut();
        // spilled registers aren't output
        if s.read_at.is_some() && !(STACK..STACK + STACK_SZ).contains(&at) {
            s.saw_write(at, n as u64);
        }
        true
    })
    .map_err(er)?;
    uc.add_mem_hook(HookType::MEM_READ, META, HEAP + MAX_HEAP, |uc, _, at, _, _| {
        let s = uc.get_data_mut();
        if s.asked.is_some() {
            s.saw_read(at);
        }
        true
    })
    .map_err(er)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::per_try_micros;

    #[test]
    fn budget_scales_but_stays_in_bounds() {
        let lots = u64::MAX;
        // a small file: 15s base, tripled when watching
        assert_eq!(per_try_micros(100 << 10, false, lots), 15_000_000);
        assert_eq!(per_try_micros(100 << 10, true, lots), 45_000_000);
        // a big file gets more time, and watching more again
        assert!(per_try_micros(16 << 20, false, lots) > per_try_micros(1 << 20, false, lots));
        assert_eq!(per_try_micros(16 << 20, false, lots), 15_000_000 + 16 * 3_000_000);
        assert!(per_try_micros(16 << 20, true, lots) > per_try_micros(16 << 20, false, lots));
        // never past the time left for the whole search, but always a fair floor
        assert_eq!(per_try_micros(16 << 20, true, 5_000_000), 5_000_000);
        assert_eq!(per_try_micros(16 << 20, true, 0), 2_000_000);
    }
}
