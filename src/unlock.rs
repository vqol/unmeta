//! apps that aren't unity: find what's locked, find the key the app has for it, hand back everything that opens.
//!
//! every app that can read its own files has the key somewhere. so try everything in there that could be one, and only
//! believe it when the whole file makes sense
use crate::code::{self, Folder};
use crate::dalvik::App;
use crate::apk::{as_named, each, ext, is_text, META};
use crate::godot::{self, Blob, Pack};
use crate::cipher::{Cipher, Mode, Sample, Starts};
use crate::keys::{self, unbase64};
use crate::proof::familiar;
use crate::threads::workers;
use crate::{elf::Elf, emu::Emu};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Write;
use std::ops::Deref;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// smallest locked files of each kind we try keys on. more than one cause the smallest can be the odd one out
const SAMPLES: usize = 3;

/// endings that only say "this is encrypted"
const HIDDEN: [&str; 6] = [".enc", ".aes", ".encrypted", ".crypt", ".des", ".cipher"];

/// something that opens files
#[derive(Clone, PartialEq, Debug)]
pub enum Key {
    /// what cocos uses. the tag is plain text in front, usually to tell encrypted files from normal ones
    Xxtea { key: [u8; 16], tag: Vec<u8> },
    Godot([u8; 32]),
    /// aes and so on. coded = it's base64 on the outside
    Plain { cipher: Cipher, coded: bool },
    /// one of the app's own libs opened it. what it was called, and what was in there
    Ran { name: String, files: Vec<Vec<u8>> },
}

impl Key {
    fn name(&self) -> String {
        let nice = |b: &[u8]| String::from_utf8_lossy(b).trim_end_matches('\0').escape_debug().to_string();
        match self {
            Key::Xxtea { key, tag } if tag.is_empty() => format!("xxtea, key \"{}\"", nice(key)),
            Key::Plain { cipher, coded } => format!("{}{}", cipher.name(), if *coded { ", base64 on top" } else { "" }),
            Key::Ran { name, files } => format!("the app's own lib unpacks {name}, {} in there", if files.len() == 1 { "1 file".into() } else { format!("{} files", files.len()) }),
            Key::Godot(key) => format!("godot, key {}", key.iter().map(|b| format!("{b:02x}")).collect::<String>()),
            Key::Xxtea { key, tag } => format!("xxtea, key \"{}\", files start with \"{}\"", nice(key), nice(tag)),
        }
    }

    /// (new name, contents), only if there's no doubt it's right
    fn open(&self, name: &str, b: &[u8]) -> Option<(String, Vec<u8>)> {
        match self {
            // a wrong key turns the whole file into noise, and its own length is hidden at the end. so if that's right
            // and it starts like it should, it's right
            Key::Xxtea { key, tag } => finish(name, xxtea(b.strip_prefix(&tag[..])?, key)?),
            Key::Plain { cipher, coded } => {
                let raw = if *coded { Cow::Owned(unbase64(b.trim_ascii())?) } else { Cow::Borrowed(b) };
                let b = cipher.open(name, &raw)?;
                let b = if b.starts_with(&[0x1f, 0x8b, 8]) && ext(name) != "gz" { gunzip(&b)? } else { b };
                let name = HIDDEN.iter().find_map(|e| name.strip_suffix(e)).unwrap_or(name);
                // or nobody who wants its code finds it
                Some((if b.starts_with(b"dex\n") { ran_name(name, &b, 0) } else { name.into() }, b))
            }
            Key::Ran { name: n, files } => files.first().filter(|_| n == name).map(|f| (ran_name(name, f, 0), f.clone())),
            // comes with an md5 of what's inside
            Key::Godot(key) => {
                let b = Blob::read(b, b.len())?.0.open(key)?;
                Some((name.strip_suffix(".gde").map_or(name.into(), |n| format!("{n}.gdc")), b))
            }
        }
    }
}

/// what's in there says what it is, the app only called it something like core.bin
fn ran_name(name: &str, b: &[u8], i: usize) -> String {
    let e = if b.starts_with(b"dex") { "dex" } else { "zip" };
    let name = if ext(name) == e { &name[..name.len() - e.len() - 1] } else { name };
    if i == 0 { format!("{name}.{e}") } else { format!("{name}.{}.{e}", i + 1) }
}

/// unzip it if it's squashed, then see if it's what the name says
fn finish(name: &str, mut b: Vec<u8>) -> Option<(String, Vec<u8>)> {
    if b.starts_with(&[0x1f, 0x8b, 8]) && ext(name) != "gz" {
        b = gunzip(&b)?;
    }
    let e = ext(name);
    let kind = if e == "jsc" { "js" } else { e };
    // text has no start to recognize it by, so all of it has to be text
    let ok = as_named(kind, &b)? && !b.is_empty();
    ok.then(|| (if e == "jsc" { name[..name.len() - 1].into() } else { name.into() }, b))
}

/// how long the part in front of the squashed bytes is. None = that's not all of it yet
pub fn gzip_head(b: &[u8]) -> Option<usize> {
    let flags = *b.get(3)?;
    let mut at = 10;
    if flags & 4 != 0 {
        at += 2 + u16::from_le_bytes([*b.get(at)?, *b.get(at + 1)?]) as usize;
    }
    for _ in 0..(flags >> 3 & 1) + (flags >> 4 & 1) {
        at += b.get(at..)?.iter().position(|x| *x == 0)? + 1;
    }
    at += (flags & 2) as usize;
    (at <= b.len()).then_some(at)
}

pub fn gunzip(b: &[u8]) -> Option<Vec<u8>> {
    let at = gzip_head(b)?;
    let end = b.len().checked_sub(8)?;
    let size = u32::from_le_bytes(b[end + 4..].try_into().unwrap()) as usize;
    // deflate can't do better than ~1032x, so a bigger size is a lie
    let out = miniz_oxide::inflate::decompress_to_vec_with_limit(b.get(at..end)?, size.min(b.len() * 1040)).ok()?;
    (out.len() == size && crate::apk::crc32(&out) == u32::from_le_bytes(b[end..end + 4].try_into().unwrap())).then_some(out)
}

fn xxtea(b: &[u8], key: &[u8; 16]) -> Option<Vec<u8>> {
    if b.len() < 8 || b.len() % 4 != 0 {
        return None;
    }
    let word = |c: &[u8]| u32::from_le_bytes(c.try_into().unwrap());
    let mut v: Vec<u32> = b.chunks_exact(4).map(word).collect();
    let k: Vec<u32> = key.chunks_exact(4).map(word).collect();
    let n = v.len();
    let mut sum = (6 + 52 / n as u32).wrapping_mul(0x9e37_79b9);
    let mut y = v[0];
    while sum != 0 {
        let e = (sum >> 2 & 3) as usize;
        for p in (0..n).rev() {
            let z = v[if p == 0 { n - 1 } else { p - 1 }];
            v[p] = v[p].wrapping_sub(((z >> 5 ^ y << 2).wrapping_add(y >> 3 ^ z << 4)) ^ ((sum ^ y).wrapping_add(k[(p & 3) ^ e] ^ z)));
            y = v[p];
        }
        sum = sum.wrapping_sub(0x9e37_79b9);
    }
    // last word is how long it really is
    let (len, room) = (v[n - 1] as usize, (n - 1) * 4);
    (len <= room && len + 3 >= room).then(|| v.iter().flat_map(|x| x.to_le_bytes()).take(len).collect())
}

/// cut at the end of the text, zeros behind it. that's how short keys get filled up
pub fn text_key(b: &[u8; 16]) -> [u8; 16] {
    let n = b.iter().position(|c| !(32..127).contains(c)).unwrap_or(16);
    std::array::from_fn(|i| if i < n { b[i] } else { 0 })
}

/// tries every key til one opens a sample, on a few cores at once. more than one fits? then it's the first of them, no matter
/// who was quickest. part = where this is in the whole search, and how much of it
fn hunt<T: Sync>(keys: &[T], stop: Instant, part: (f32, f32), test: &(dyn Fn(&T) -> Option<Key> + Sync)) -> Option<Key> {
    let (next, done, hits) = (AtomicUsize::new(0), AtomicBool::new(false), Mutex::new(vec![]));
    std::thread::scope(|s| {
        for _ in 0..workers() {
            s.spawn(|| loop {
                let at = next.fetch_add(256, Relaxed);
                if at >= keys.len() || done.load(Relaxed) || Instant::now() > stop {
                    return;
                }
                crate::at(2, part.0 + part.1 * at as f32 / keys.len() as f32, format_args!("trying key {at} of {}", keys.len()));
                if let Some(k) = keys[at..keys.len().min(at + 256)].iter().find_map(test) {
                    // whoever has keys from before this one still goes through all of theirs
                    done.store(true, Relaxed);
                    hits.lock().unwrap().push((at, k));
                }
            });
        }
    });
    hits.into_inner().unwrap().into_iter().min_by_key(|x| x.0).map(|x| x.1)
}

/// a lib without its code. no sections (some protectors wipe them) = all of it
fn data_of(so: &[u8]) -> Vec<&[u8]> {
    let wide = so.get(4) == Some(&2);
    let int = |at: usize, n: usize| so.get(at..at.saturating_add(n)).map_or(0, |b| b.iter().rev().fold(0usize, |v, x| v << 8 | *x as usize));
    let (at, size, n) = if wide { (int(40, 8), int(58, 2), int(60, 2)) } else { (int(32, 4), int(46, 2), int(48, 2)) };
    let mut out = vec![];
    for h in (0..n).filter_map(|i| at.checked_add(i * size)) {
        let (kind, flags) = (int(h.saturating_add(4), 4), int(h.saturating_add(8), 4));
        let (off, len) = if wide { (int(h.saturating_add(24), 8), int(h.saturating_add(32), 8)) } else { (int(h.saturating_add(16), 4), int(h.saturating_add(20), 4)) };
        // 8 = takes no space in the file, 4 = it's code, 2 = it gets loaded
        if kind != 8 && flags & 4 == 0 && flags & 2 != 0 {
            out.extend(so.get(off..off.saturating_add(len)));
        }
    }
    if out.is_empty() { vec![so] } else { out }
}

/// everything in the app that can hold a key
struct Code {
    name: String,
    bytes: Vec<u8>,
}

/// keys as text: whole strings first, then the ends of strings too (linkers let "xkey" and "key" share)
fn text_keys(code: &[Code], whole: bool) -> Vec<[u8; 16]> {
    let printable = |c: &u8| (32..127).contains(c);
    let mut out = vec![];
    for part in code.iter().flat_map(|c| data_of(&c.bytes)) {
        for i in 0..part.len() {
            if !printable(&part[i]) || whole == (i > 0 && printable(&part[i - 1])) {
                continue;
            }
            let mut k = [0u8; 16];
            let n = part[i..].len().min(16);
            k[..n].copy_from_slice(&part[i..i + n]);
            let k = text_key(&k);
            if k[3] != 0 {
                out.push(k);
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// keys that are just bytes. a real one hardly ever repeats itself
fn byte_keys<const N: usize>(code: &[Code]) -> Vec<&[u8; N]> {
    code.iter().filter(|c| c.name.ends_with(".so")).flat_map(|c| data_of(&c.bytes)).flat_map(|p| p.windows(N)).filter(|w| {
        let mut seen = [0u64; 4];
        w.iter().for_each(|b| seen[*b as usize >> 6] |= 1 << (b & 63));
        seen.iter().map(|s| s.count_ones()).sum::<u32>() as usize >= N * 3 / 4
    }).map(|w| w.try_into().unwrap()).collect()
}

/// what kind of locked file it is. files of one kind usually share a key
pub fn locked_kind(name: &str, size: usize, head: &dyn Fn() -> Vec<u8>) -> Option<String> {
    let b = (size > 0).then(head)?;
    if godot::is_blob(&b, size) {
        return Some(GODOT.into());
    }
    let e = ext(name);
    let kind = if e.is_empty() { "unnamed" } else { e };
    let locked = match as_named(e, &b) {
        Some(false) => true,
        // text can be text on the outside only. one that's just named like that is fine
        Some(true) => is_text(&b) && coded(&b, size),
        None => who_knows(name, size, &b),
    };
    locked.then(|| kind.into())
}

/// is it for sure? otherwise it only looks like it, could be some squashed format nobody knows
fn sure(kind: &str) -> bool {
    kind == GODOT || as_named(kind, b"").is_some() || HIDDEN.iter().any(|h| &h[1..] == kind)
}

/// base64 with noise in it
fn coded(b: &[u8], size: usize) -> bool {
    let b = b.trim_ascii();
    // the start of a longer one has to be cut where a group of 4 ends. line breaks make that messy, so take those out
    let mut s: Vec<u8> = b.iter().copied().filter(|c| !b"\r\n".contains(c)).collect();
    if size > b.len() + 2 {
        s.truncate(s.len() / 4 * 4);
    }
    s.len() >= 40 && unbase64(&s).is_some_and(|x| noisy(&x))
}

/// every byte about as often as the next one. small files get a rougher check
fn noisy(b: &[u8]) -> bool {
    if b.len() >= 1024 {
        return crate::looks_random(b);
    }
    let mut seen = [false; 256];
    b.iter().for_each(|c| seen[*c as usize] = true);
    let expect = 256.0 * (1.0 - (-(b.len() as f32) / 256.0).exp());
    b.len() >= 24 && seen.iter().filter(|x| **x).count() as f32 > expect * 0.88
}

/// files with a name that says nothing. only in places where apps keep their own stuff
fn who_knows(name: &str, size: usize, b: &[u8]) -> bool {
    let own = ["assets/", "res/raw/"].iter().any(|d| name.starts_with(d) || name.contains(&format!("/{d}")));
    // squashed on their own, or full of numbers
    let dense = matches!(ext(name), "br" | "tflite" | "onnx" | "mp3" | "mp4" | "m4a" | "aac" | "ogg" | "opus" | "webm" | "3gp" | "ktx" | "astc" | "lz4" | "lzma" | "zst" | "prof" | "profm" | "model" | "ort" | "resS" | "resource" | "assets");
    own && !dense && size >= 64 && !(familiar(b) && !coded(b, size)) && (noisy(b) || coded(b, size))
}

const GODOT: &str = "godot";

/// everything in a unity game that's locked besides the metadata: (unlocked, still locked). its keys are usually c# strings,
/// and those are in the metadata
pub fn rest(apks: &[impl Deref<Target = [u8]>], s: &crate::layout::Solved, to: &mut Folder, stop: Instant, verbose: bool) -> Result<(usize, usize), String> {
    let mut sizes = BTreeMap::<String, Vec<usize>>::new();
    let locked = count(apks, &mut sizes, true, &mut |_| ())?;
    if locked == 0 {
        return Ok((0, 0));
    }
    println!("{locked} other file{} locked too", if locked == 1 { " is" } else { "s are" });
    // the game itself is huge and all c#, nothing in there that isn't in the metadata
    let (samples, mut code) = gather(apks, &sizes, &|n| !n.ends_with("/libil2cpp.so") && !n.ends_with("/libunity.so"), true)?;
    code.push(Code { name: "strings".into(), bytes: s.literals() });
    code.push(Code { name: "constants.so".into(), bytes: s.constants().to_vec() });
    // the metadata's done, don't keep anybody waiting for files that might not even be encrypted
    let stop = if samples.keys().any(|k| sure(k)) { stop } else { stop.min(Instant::now() + Duration::from_secs(30)) };
    let keys = find_keys(&samples, &code, vec![], stop, verbose);
    let n = if keys.is_empty() { 0 } else { write_all(apks, &[], &keys, &mut |n, b| to.add(n, b), locked)? };
    Ok((n, locked - n))
}

/// how many are locked, and the sizes of the smallest ones of each kind. packs gets godot's packs
fn count(apks: &[impl Deref<Target = [u8]>], sizes: &mut BTreeMap<String, Vec<usize>>, unity: bool, packs: &mut dyn FnMut(Vec<u8>)) -> Result<usize, String> {
    let mut locked = 0;
    each(apks, &mut |n, size, head| {
        if let Some(kind) = locked_kind(n, size, head).filter(|_| !(unity && n.ends_with(META))) {
            locked += 1;
            let v = sizes.entry(kind).or_default();
            v.push(size);
            v.sort_unstable();
            v.truncate(SAMPLES);
        }
        size > 100 && head().starts_with(b"GDPC")
    }, &mut |_, b| {
        packs(b);
        Ok(())
    })?;
    Ok(locked)
}

/// the smallest locked files, and everything that could have a key in it
fn gather(apks: &[impl Deref<Target = [u8]>], sizes: &BTreeMap<String, Vec<usize>>, want: &dyn Fn(&str) -> bool, unity: bool) -> Result<(Samples, Vec<Code>), String> {
    let (mut samples, mut code) = (Samples::new(), vec![]);
    each(apks, &mut |n, size, head| {
        let e = ext(n);
        want(n) && (e == "so" || e == "dex" && !n.contains('/') || n == "resources.arsc") || !(unity && n.ends_with(META)) && sizes.values().any(|v| v.contains(&size)) && locked_kind(n, size, head).is_some()
    }, &mut |n, b| {
        if let Some(kind) = locked_kind(n, b.len(), &|| b[..b.len().min(4096)].to_vec()) {
            let v = samples.entry(kind).or_default();
            if v.len() < SAMPLES {
                v.push((n.into(), b));
            }
        } else if matches!(ext(n), "so" | "dex" | "arsc") {
            code.push(Code { name: n.into(), bytes: b });
        }
        Ok(())
    })?;
    Ok((samples, code))
}

type Samples = BTreeMap<String, Vec<(String, Vec<u8>)>>;

/// (unlocked, still locked). writes nothing if it can't open anything, except when skip says that's fine
pub fn run(apks: &[impl Deref<Target = [u8]>], out: &Path, skip: bool, verbose: bool) -> Result<(usize, usize), String> {
    let mut samples = Samples::new();
    let mut packs: Vec<Vec<u8>> = vec![];
    let mut sizes = BTreeMap::<String, Vec<usize>>::new();
    let mut locked = count(apks, &mut sizes, false, &mut |b| packs.push(b))?;
    let packs: Vec<Pack> = packs.iter().filter_map(|b| Pack::read(b)).collect();
    for p in &packs {
        let mut blobs: Vec<Blob> = p.locked_list().into_iter().collect();
        locked += p.locked();
        if !p.sparse {
            let list = p.entries(None).unwrap_or_default();
            blobs.extend(list.iter().filter(|e| e.locked).filter_map(|e| p.blob(e)));
        }
        if let Some(b) = blobs.iter().min_by_key(|b| b.size()) {
            samples.entry(GODOT.into()).or_default().push(("the pack".into(), b.raw()));
        }
    }
    let folder = code::is_folder(out);
    if locked == 0 && !folder {
        return Err("nothing in this app looks locked, so there's nothing to unlock".into());
    }
    if locked == 0 || skip && folder {
        crate::stages("Read=the app's files", true, false);
        let mut to = Folder::new(out)?;
        plain_scripts(&packs, &mut to)?;
        code::copy(apks, &mut to, 2)?;
        to.finish()?;
        crate::tell(format_args!("left {locked}"));
        return Ok((0, locked));
    }
    let (more, code) = gather(apks, &sizes, &|_| true, false)?;
    for (kind, v) in more {
        let have = samples.entry(kind).or_default();
        have.extend(v);
        have.truncate(SAMPLES);
    }
    let stop = Instant::now() + Duration::from_secs(crate::max_time());
    let ran = run_libs(apks, &code, Instant::now() + Duration::from_secs(crate::max_time()) / 3)?;
    let keys = find_keys(&samples, &code, ran, stop, verbose);
    if keys.is_empty() && folder && !samples.keys().any(|k| sure(k)) {
        println!("{locked} file{} only {} encrypted, no key in the app opens {}", if locked == 1 { "" } else { "s" }, if locked == 1 { "looks" } else { "look" }, if locked == 1 { "it" } else { "them" });
        let mut to = Folder::new(out)?;
        code::copy(apks, &mut to, 4)?;
        to.finish()?;
        crate::tell(format_args!("left {locked}"));
        return Ok((0, locked));
    }
    if keys.is_empty() {
        let one = locked == 1;
        if crate::cipher::NO_START.load(Relaxed) {
            return Err(format!("{} locked. found the right key, but nothing proves how the file starts (the iv), so it's not getting saved", if one { "1 file is".into() } else { format!("{locked} files are") }));
        }
        return Err(format!("{} locked, and no key in the app opens {}", if one { "1 file is".into() } else { format!("{locked} files are") }, if one { "it" } else { "them" }));
    }
    if folder {
        let mut to = Folder::new(out)?;
        let n = write_all(apks, &packs, &keys, &mut |n, b| to.add(n, b), locked)?;
        if n == 0 {
            return Err("found a key, but it doesn't open the files after all".into());
        }
        plain_scripts(&packs, &mut to)?;
        code::copy(apks, &mut to, 4)?;
        to.finish()?;
        crate::tell(format_args!("left {}", locked - n));
        return Ok((n, locked - n));
    }
    let part = out.with_extension("part");
    let io = |e: std::io::Error| format!("{}: {e}", part.display());
    let mut z = Zip::new(std::io::BufWriter::new(std::fs::File::create(&part).map_err(io)?));
    let r = write_all(apks, &packs, &keys, &mut |n, b| z.add(n, b), locked).and_then(|n| z.finish().map_err(io).map(|_| n));
    match r {
        Ok(n) if n > 0 => {
            std::fs::rename(&part, out).map_err(|e| format!("{}: {e}", out.display()))?;
            crate::tell(format_args!("left {}", locked - n));
            Ok((n, locked - n))
        }
        r => {
            let _ = std::fs::remove_file(&part);
            r.and(Err("found a key, but it doesn't open the files after all".into()))
        }
    }
}

/// some apps hide most of their java code, and a lib unpacks it when they start. so let it
fn run_libs(apks: &[impl Deref<Target = [u8]>], code: &[Code], stop: Instant) -> Result<Vec<Key>, String> {
    const MOST: usize = 16;
    let libs: Vec<(&str, Elf)> = code.iter().filter(|c| ext(&c.name) == "so").filter_map(|c| Some((&c.name[..], Elf::load(&c.bytes).ok()?)))
        .filter(|l| l.1.libs.iter().any(|l| l.exports.keys().any(|k| k == "JNI_OnLoad" || k.starts_with("Java_")))).collect();
    if libs.is_empty() {
        return Ok(vec![]);
    }
    // the ones the app talks about first
    let named: HashSet<&[u8]> = code.iter().flat_map(|c| match ext(&c.name) {
        "dex" => keys::dex_strings(&c.bytes),
        "so" => keys::c_strings(&c.bytes),
        _ => vec![],
    }).filter_map(|s| s.rsplit(|c| *c == b'/').next()).collect();
    let mut list: Vec<(bool, std::cmp::Reverse<usize>, String)> = vec![];
    each(apks, &mut |n, size, head| {
        if locked_kind(n, size, head).is_some_and(|k| k != GODOT) {
            list.push((n.rsplit('/').next().is_none_or(|n| !named.contains(n.as_bytes())), std::cmp::Reverse(size), n.into()));
        }
        false
    }, &mut |_, _| Ok(()))?;
    // the name can be hidden too. then it's the biggest ones, all that code has to be somewhere
    list.sort_unstable();
    let most = list.iter().filter(|f| !f.0).count().clamp(4, MOST);
    let want: Vec<String> = list.into_iter().take(most).map(|f| f.2).collect();
    let mut files: Vec<(String, Vec<u8>)> = vec![];
    each(apks, &mut |n, _, _| want.iter().any(|w| w == n), &mut |n, b| {
        if !files.iter().any(|f| f.0 == n) {
            files.push((n.into(), b));
        }
        Ok(())
    })?;
    files.sort_by_key(|f| want.iter().position(|w| *w == f.0));
    if files.is_empty() {
        return Ok(vec![]);
    }
    let app = std::sync::Arc::new(App::new(code.iter().filter(|c| ext(&c.name) == "dex").map(|c| c.bytes.clone()).collect()));
    let mut found = vec![];
    for (i, (name, b)) in files.iter().enumerate() {
        for (k, (lib, e)) in libs.iter().enumerate() {
            crate::at(2, 0.0, format_args!("letting {} open {} of {}", lib.rsplit('/').next().unwrap_or(lib), i * libs.len() + k + 1, files.len() * libs.len()));
            if Instant::now() > stop {
                return Ok(found);
            }
            let got = Emu::unpack(e, b, name, app.clone(), stop).unwrap_or_default();
            if !got.is_empty() {
                let k = Key::Ran { name: name.clone(), files: got };
                println!("found it: {}", k.name());
                found.push(k);
                break;
            }
        }
    }
    Ok(found)
}

fn find_keys(samples: &Samples, code: &[Code], mut found: Vec<Key>, stop: Instant, verbose: bool) -> Vec<Key> {
    if let Some(v) = samples.get(GODOT) {
        let keys = byte_keys(code);
        println!("trying {} possible godot keys", keys.len());
        found.extend(v.iter().find_map(|(name, b)| hunt(&keys, stop, (0.0, 1.0), &|k| Some(Key::Godot(**k)).filter(|k| k.open(name, b).is_some()))));
        found.iter().for_each(|k| println!("found it: {}", k.name()));
    }
    // one kind of file usually has the same key as the rest
    let left = |found: &[Key]| -> Samples { samples.iter().filter(|(kind, v)| *kind != GODOT && !any_opens(found, v)).map(|(k, v)| (k.clone(), v.clone())).collect() };
    if left(&found).is_empty() {
        return found;
    }
    crate::at(2, 0.0, "collecting everything that could be a key");
    let arrays: Vec<&[u8]> = code.iter().filter(|c| ext(&c.name) == "dex").flat_map(|c| keys::dex_arrays(&c.bytes)).collect();
    let text = code.iter().flat_map(|c| match ext(&c.name) {
        "dex" => keys::dex_strings(&c.bytes),
        "so" => data_of(&c.bytes).into_iter().flat_map(keys::c_strings).collect(),
        _ => keys::c_strings(&c.bytes),
    });
    let mut strings = keys::from_strings(text, &arrays);
    // cheap ones first, and only made when needed. aes and so on before xxtea, that's what most apps use, and it's the
    // only thing that opens files with odd names
    #[derive(PartialEq)]
    enum Way { Java, Strings, Parts, Made, Bytes }
    use Way::*;
    let ways = [(Java, "what its java code makes"), (Strings, "strings in the app"), (Parts, "parts of strings"), (Made, "strings its libraries make"), (Bytes, "bytes in its libraries")];
    // most people just leave it all zeros
    let mut ivs = vec![vec![0; 16], vec![0; 8]];
    let count = ways.len() as f32;
    for (i, (way, what)) in ways.into_iter().enumerate() {
        let now = left(&found);
        if now.is_empty() || Instant::now() > stop {
            break;
        }
        let part = (i as f32 / count, 0.5 / count);
        crate::at(2, part.0, format_args!("looking for {what}"));
        let made = match way {
            // not many, and the likeliest ones there are. never more than a third of the time though
            Java => {
                let now = Instant::now();
                let app = App::new(code.iter().filter(|c| ext(&c.name) == "dex").map(|c| c.bytes.clone()).collect());
                app.makes(now + stop.saturating_duration_since(now) / 3)
            }
            Made => made_strings(code, stop),
            _ => vec![],
        };
        let (raw, sized) = match way {
            Java | Made => {
                let k = keys::from_strings(made.iter().map(|s| &s[..]), &[]);
                // the same start value twice would look like two that fit
                let old: HashSet<&Vec<u8>> = ivs.iter().collect();
                let more: Vec<_> = k.ivs.into_iter().filter(|k| !old.contains(k)).collect();
                ivs.extend(more);
                (k.raw, k.sized)
            }
            Strings => {
                let old: HashSet<Vec<u8>> = ivs.iter().cloned().collect();
                ivs.extend(std::mem::take(&mut strings.ivs).into_iter().filter(|k| !old.contains(k)));
                (std::mem::take(&mut strings.raw), std::mem::take(&mut strings.sized))
            }
            Bytes => (vec![], byte_keys::<16>(code).into_iter().map(|k| k.to_vec()).chain(byte_keys::<32>(code).into_iter().map(|k| k.to_vec())).collect()),
            Parts => (vec![], vec![]),
        };
        // rc4 and xor don't get tried with raw bytes, everything fits those
        let all = keys::Keys { raw, sized, ivs: std::mem::take(&mut ivs) };
        if !all.sized.is_empty() {
            println!("trying {} keys from {what} with aes, des, rc4 and xor", all.sized.len() + all.raw.len());
            found.extend(plain_keys(&now, &all, stop, part, verbose));
        }
        ivs = all.ivs;
        let now: Samples = left(&found).into_iter().filter(|(kind, _)| as_named(kind, b"").is_some()).collect();
        if !now.is_empty() {
            let keys: Vec<[u8; 16]> = match way {
                Strings | Parts => text_keys(code, way == Strings),
                Java | Made => {
                    let mut k: Vec<_> = made.iter().map(|s| text_key(&std::array::from_fn(|i| s.get(i).copied().unwrap_or(0)))).collect();
                    k.sort_unstable();
                    k.dedup();
                    k
                }
                Bytes => byte_keys(code).into_iter().copied().collect(),
            };
            println!("trying {} {what} with xxtea", keys.len());
            found.extend(xxtea_keys(&now, &keys, stop, (part.0 + part.1, part.1), verbose));
        }
    }
    found
}

fn xxtea_keys(samples: &Samples, keys: &[[u8; 16]], stop: Instant, part: (f32, f32), verbose: bool) -> Vec<Key> {
    let mut found = vec![];
    let each = part.1 / samples.values().map(|v| v.len()).sum::<usize>() as f32;
    let mut nth = 0.0;
    for v in samples.values() {
        for (name, b) in v {
            let part = (part.0 + nth * each, each);
            nth += 1.0;
            if any_opens(&found, v) {
                break;
            }
            let tags = tags(b);
            let test = |k: &[u8; 16]| tags.iter().find_map(|t| Some(Key::Xxtea { key: *k, tag: t.clone() }).filter(|k| k.open(name, b).is_some()));
            if let Some(k) = hunt(keys, stop, part, &test) {
                println!("found it: {}", k.name());
                if verbose {
                    println!("  opens {name}");
                }
                found.push(k);
            }
        }
    }
    found
}

fn any_opens(found: &[Key], v: &[(String, Vec<u8>)]) -> bool {
    v.iter().any(|(n, b)| found.iter().any(|k| k.open(n, b).is_some()))
}

/// tries keys with every normal cipher on every kind of file
fn plain_keys(samples: &Samples, all: &keys::Keys, stop: Instant, part: (f32, f32), verbose: bool) -> Vec<Key> {
    let starts = Starts::new(&all.ivs);
    let mut found: Vec<Key> = vec![];
    for (name, b) in samples.iter().filter(|(k, _)| *k != GODOT).flat_map(|x| x.1) {
        if any_opens(&found, &[(name.clone(), b.clone())]) || Instant::now() > stop {
            continue;
        }
        let raw = is_text(b).then(|| unbase64(b.trim_ascii())).flatten();
        let coded = raw.is_some();
        let s = Sample { name, b: raw.as_deref().unwrap_or(b) };
        let done = |cipher| Key::Plain { cipher, coded };
        // one byte for the whole file is a classic too
        let single: Vec<Vec<u8>> = (1..=255u8).map(|x| vec![x]).collect();
        let hit = hunt(&single, stop, (part.0, 0.0), &|k| s.try_raw(k).filter(|c| c.mode == Mode::Xor).map(done))
            .or_else(|| hunt(&all.raw, stop, (part.0, part.1 * 0.2), &|k| s.try_raw(k).map(done)))
            .or_else(|| hunt(&all.sized, stop, (part.0 + part.1 * 0.2, part.1 * 0.8), &|k| s.try_sized(k, &starts).map(done)));
        if let Some(k) = hit {
            println!("found it: {}", k.name());
            if verbose {
                println!("  opens {name}");
            }
            found.push(k);
        }
    }
    found
}

/// what could be a tag in front of xxtea data: nothing, or some text that leaves whole words behind it
fn tags(b: &[u8]) -> Vec<Vec<u8>> {
    let text = b.iter().take(32).take_while(|c| (33..127).contains(*c)).count();
    (0..=text).filter(|n| b.len() > n + 8 && (b.len() - n) % 4 == 0).map(|n| b[..n].to_vec()).collect()
}

fn made_strings(code: &[Code], stop: Instant) -> Vec<Vec<u8>> {
    let mut out = vec![];
    for c in code {
        // only arm64 ones run in here
        let Ok(e) = Elf::load(&c.bytes) else { continue };
        if let Ok(k) = Emu::new(&e, &[], Default::default()).and_then(|mut m| m.strings(stop)) {
            out.extend(k);
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// scripts that sit in a pack but aren't locked
fn plain_scripts(packs: &[Pack], to: &mut Folder) -> Result<(), String> {
    for p in packs.iter().filter(|p| !p.sparse && !p.list_locked) {
        for e in p.entries(None).unwrap_or_default().iter().filter(|e| !e.locked && code::is_code(&e.name, &Vec::new)) {
            if let Some(b) = p.plain(e) {
                to.add(&e.name, b).map_err(|x| format!("{:?}: {x}", e.name))?;
            }
        }
    }
    Ok(())
}

/// how many it could open
fn write_all(apks: &[impl Deref<Target = [u8]>], packs: &[Pack], keys: &[Key], put: &mut dyn FnMut(&str, &[u8]) -> std::io::Result<()>, locked: usize) -> Result<usize, String> {
    let mut n = 0;
    let put = std::cell::RefCell::new(put);
    let more = |name: &str, b: &[u8]| (put.borrow_mut())(name, b).map_err(|e| format!("{name:?}: {e}"));
    let mut put = |name: &str, b: &[u8]| {
        crate::at(3, n as f32 / locked as f32, format_args!("file {} of {locked}", (n + 1).min(locked)));
        crate::tell(format_args!("got {} {}", b.len(), name.escape_debug()));
        n += 1;
        more(name, b)
    };
    let mut real = HashMap::new();
    let godot = keys.iter().find_map(|k| if let Key::Godot(k) = k { Some(k) } else { None });
    for p in packs {
        if let (true, Some(k)) = (p.sparse, godot) {
            real.extend(godot::real_names(p, k));
        }
        for e in p.entries(godot).unwrap_or_default().iter().filter(|_| !p.sparse) {
            // when the list is locked nobody could get at the others either
            let b = match (e.locked, godot) {
                (true, Some(k)) => p.blob(e).and_then(|b| b.open(k)),
                (false, _) if p.list_locked => p.plain(e).map(|b| b.to_vec()),
                _ => None,
            };
            if let Some(b) = b {
                put(&e.name, &b)?;
            }
        }
    }
    each(apks, &mut |n, size, head| locked_kind(n, size, head).is_some(), &mut |n, b| match keys.iter().find_map(|k| k.open(n, &b)) {
        Some((n, b)) => put(n.rsplit('/').next().and_then(|f| real.get(f)).or(n.strip_prefix("assets/").and_then(|f| real.get(f))).unwrap_or(&n), &b),
        None => Ok(()),
    })?;
    // one locked file can have more than one in it
    for k in keys {
        if let Key::Ran { name, files } = k {
            for (i, b) in files.iter().enumerate().skip(1) {
                more(&ran_name(name, b, i), b)?;
            }
        }
    }
    Ok(n)
}

/// just enough zip to put files in
struct Zip<W: Write> {
    w: W,
    at: u32,
    list: Vec<Vec<u8>>,
}

impl<W: Write> Zip<W> {
    fn new(w: W) -> Self {
        Zip { w, at: 0, list: vec![] }
    }

    fn put(&mut self, b: &[u8]) -> std::io::Result<()> {
        self.at = u32::try_from(b.len()).ok().and_then(|n| self.at.checked_add(n)).ok_or(std::io::Error::other("over 4 GB of unlocked files, that doesn't fit in a zip"))?;
        self.w.write_all(b)
    }

    fn add(&mut self, name: &str, b: &[u8]) -> std::io::Result<()> {
        // whoever unpacks it shouldn't get files outside the folder
        let name = code::safe_name(name);
        let packed = miniz_oxide::deflate::compress_to_vec(b, 6);
        let mut h = vec![20, 0, 0, 8, 8, 0, 0, 0, 0x21, 0]; // names are utf8, deflate, 1980
        h.extend(crate::apk::crc32(b).to_le_bytes());
        h.extend((packed.len() as u32).to_le_bytes());
        h.extend((b.len() as u32).to_le_bytes());
        h.extend((name.len() as u16).to_le_bytes());
        h.extend([0, 0]);
        let mut row = [b"PK\x01\x02\x14\0", &h[..], &[0; 10]].concat();
        row.extend(self.at.to_le_bytes());
        row.extend(name.as_bytes());
        self.list.push(row);
        self.put(&[b"PK\x03\x04", &h[..], name.as_bytes()].concat())?;
        self.put(&packed)
    }

    fn finish(mut self) -> std::io::Result<()> {
        let (start, n) = (self.at, u16::try_from(self.list.len()).map_err(|_| std::io::Error::other("over 65535 unlocked files, that doesn't fit in a zip"))?);
        let rows = self.list.concat();
        self.put(&rows)?;
        let mut end = b"PK\x05\x06\0\0\0\0".to_vec();
        end.extend([n.to_le_bytes(), n.to_le_bytes()].concat());
        end.extend((rows.len() as u32).to_le_bytes());
        end.extend(start.to_le_bytes());
        end.extend([0, 0]);
        self.put(&end)?;
        self.w.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// two keys that both open it: always the first one, also when the other one's found way sooner
    #[test]
    fn first_key_wins() {
        let keys: Vec<u32> = (0..2000).collect();
        let key = |n: u32| Key::Xxtea { key: u128::from(n).to_le_bytes(), tag: vec![] };
        let test = |k: &u32| match k {
            // time enough for every other core to get to the second one
            10 => {
                std::thread::sleep(Duration::from_millis(30));
                Some(key(10))
            }
            300 => Some(key(300)),
            _ => None,
        };
        for _ in 0..5 {
            assert_eq!(hunt(&keys, Instant::now() + Duration::from_secs(60), (0.0, 1.0), &test), Some(key(10)));
        }
    }
}
