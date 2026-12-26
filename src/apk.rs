//! pulls the two files out of an apk (or an xapk / apks, which is just apks in a zip).
//!
//! reads it as loosely as android does. protectors break the zip on purpose so normal tools give up on it

use crate::elf::u32at;
use crate::godot::Pack;
use std::borrow::Cow;

const SO: &str = "lib/arm64-v8a/libil2cpp.so";
const SO_32: &str = "lib/armeabi-v7a/libil2cpp.so";
pub const META: &str = "/global-metadata.dat";
/// way bigger than any real one. a tiny zip can claim to unpack to anything
const MAX: usize = 1 << 30;
/// for everything we read out of one apk, else it can list the same huge file 65535 times
const MAX_TOTAL: usize = 4 << 30;

pub struct Entry<'a> {
    pub name: &'a [u8],
    pub method: usize,
    pub crc: u32,
    /// packed bytes
    pub data: &'a [u8],
    pub size: usize,
}

fn u16at(b: &[u8], o: usize) -> usize {
    b.get(o..o + 2).map_or(0, |x| u16::from_le_bytes([x[0], x[1]]) as usize)
}

pub fn is_zip(b: &[u8]) -> bool {
    b.starts_with(b"PK\x03\x04") || b.starts_with(b"PK\x05\x06")
}

/// or a godot pack on its own, big games have those next to the apk
pub fn is_app(b: &[u8]) -> bool {
    is_zip(b) || b.starts_with(b"GDPC")
}

pub fn entries(b: &[u8]) -> Option<Vec<Entry<'_>>> {
    // the end record is last, but there can be a comment behind it, and that can hold a fake end record. the real one's
    // file list sits right where it says
    let end = (b.len().saturating_sub(22 + 0xffff)..=b.len().checked_sub(22)?).rev().find(|&i| {
        b[i..].starts_with(b"PK\x05\x06") && (u16at(b, i + 10) == 0 || b.get(u32at(b, i + 16) as usize..).is_some_and(|x| x.starts_with(b"PK\x01\x02")))
    })?;
    let mut at = u32at(b, end + 16) as usize;
    let mut v = vec![];
    for _ in 0..u16at(b, end + 10) {
        let h = b.get(at..at.checked_add(46)?)?;
        if !h.starts_with(b"PK\x01\x02") {
            return None;
        }
        // the "has a password" flag is a lie in an apk, android never looks at it. so neither do we
        let (packed, size, local) = (u32at(h, 20) as usize, u32at(h, 24) as usize, u32at(h, 42) as usize);
        let name = b.get(at + 46..at + 46 + u16at(h, 28))?;
        let l = b.get(local..local.checked_add(30)?)?;
        let data = local + 30 + u16at(l, 26) + u16at(l, 28);
        v.push(Entry { name, method: u16at(h, 10), crc: u32at(h, 16), data: b.get(data..data.checked_add(packed)?)?, size });
        at += 46 + u16at(h, 28) + u16at(h, 30) + u16at(h, 32);
    }
    Some(v)
}

pub fn crc32(b: &[u8]) -> u32 {
    let table: [u32; 256] = std::array::from_fn(|i| (0..8).fold(i as u32, |c, _| (c >> 1) ^ if c & 1 == 1 { 0xedb88320 } else { 0 }));
    !b.iter().fold(!0, |c, x| (c >> 8) ^ table[((c ^ *x as u32) & 0xff) as usize])
}

pub fn unpack<'a>(e: &Entry<'a>, total: &mut usize) -> Result<Cow<'a, [u8]>, String> {
    let name = String::from_utf8_lossy(e.name);
    *total += e.size;
    if *total > MAX_TOTAL {
        return Err("way too much stuff in that apk, not unpacking it all".into());
    }
    if e.method == 8 && e.size > MAX {
        return Err(format!("{name} says it unpacks to {} MB, not believing that", e.size >> 20));
    }
    let out = match e.method {
        8 => miniz_oxide::inflate::decompress_to_vec_with_limit(e.data, e.size).ok().map(Cow::Owned),
        // junk method but the size didn't change = it isn't packed at all
        _ => (e.data.len() == e.size).then_some(Cow::Borrowed(e.data)),
    };
    // an apk inside has its own checksums for everything we take out of it
    out.filter(|x| x.len() == e.size && (e.name.ends_with(b".apk") || crc32(x) == e.crc)).ok_or(format!("{name} is damaged inside the apk"))
}

#[derive(Default)]
struct Found {
    so: Option<Vec<u8>>,
    meta: Option<Vec<u8>>,
    only_32: bool,
}

type Visit<'v> = dyn FnMut(&Entry, &mut usize) -> Result<(), String> + 'v;

/// every file in there, and in the apks inside it
fn walk(b: &[u8], nested: bool, total: &mut usize, visit: &mut Visit) -> Result<(), String> {
    if b.starts_with(b"GDPC") {
        return visit(&Entry { name: b"game.pck", method: 0, crc: crc32(b), data: b, size: b.len() }, total);
    }
    for e in entries(b).ok_or("that apk is damaged or cut short")? {
        if !nested && e.name.ends_with(b".apk") {
            walk(&unpack(&e, total)?, true, total, visit)?;
        } else {
            visit(&e, total)?;
        }
    }
    Ok(())
}

fn take(e: &Entry, total: &mut usize, f: &mut Found) -> Result<(), String> {
    let slot = if e.name == SO.as_bytes() {
        &mut f.so
    } else if e.name.ends_with(META.as_bytes()) {
        &mut f.meta
    } else {
        f.only_32 |= e.name == SO_32.as_bytes();
        return Ok(());
    };
    let new = unpack(e, total)?;
    if slot.as_ref().is_some_and(|old| *old != *new) {
        return Err(format!("there's more than one {} in there and they're different, unzip the right one yourself", String::from_utf8_lossy(e.name)));
    }
    *slot = Some(new.into_owned());
    Ok(())
}

/// file that gives it away -> what the app is made with. first one wins
const MADE_WITH: [(&str, &str); 14] = [
    ("libil2cpp.so", "unity (il2cpp)"),
    ("global-metadata.dat", "unity (il2cpp)"),
    ("Assembly-CSharp.dll", "unity (mono)"),
    ("libunity.so", "unity"),
    ("libUE4.so", "unreal"),
    ("libUnreal.so", "unreal"),
    ("libgodot_android.so", "godot"),
    ("libcocos2dcpp.so", "cocos"),
    ("libcocos2djs.so", "cocos"),
    ("libcocos2dlua.so", "cocos"),
    ("libflutter.so", "flutter"),
    ("libreactnativejni.so", "react native"),
    ("libmonodroid.so", ".net"),
    ("classes.dex", "plain java / kotlin"),
];

/// does a file start like its name says it should? None = no idea what it should look like
pub fn as_named(ext: &str, b: &[u8]) -> Option<bool> {
    let any = |m: &[&[u8]]| m.iter().any(|m| b.starts_with(m));
    Some(match ext {
        "dex" => any(&[b"dex\n", b"cdex"]),
        "so" => any(&[b"\x7fELF"]),
        "dll" => any(&[b"MZ"]),
        // lots of apps have webp files called .png
        "png" | "jpg" | "webp" => any(&[b"\x89PNG", b"\xff\xd8", b"RIFF", b"GIF8"]),
        // unity's asset packs and react native's code are both called .bundle
        "bundle" if any(&[b"UnityFS\0", b"UnityWeb\0", b"UnityRaw\0"]) => true,
        // these can be compiled too: lua, luajit, react native's hermes
        "lua" | "luac" | "js" | "json" | "bundle" => any(&[b"\x1bLua", b"\x1bLJ", b"\xc6\x1f\xbc\x03"]) || is_text(b),
        // compiled, or text in whatever encoding
        "xml" | "html" | "svg" => b.get(2..4) == Some(&[8, 0]) || any(&[b"\xff\xfe", b"\xfe\xff", b"\xef\xbb\xbf"]) || b.trim_ascii_start().first().is_none_or(|c| *c == b'<') || is_text(b),
        // cocos calls it that when it's encrypted, but also when it's just compiled
        "jsc" => is_text(b) || b.len() > 64 && !crate::looks_random(b),
        _ => return None,
    })
}

pub fn is_text(b: &[u8]) -> bool {
    let ok = match std::str::from_utf8(b) {
        Ok(_) => true,
        // we only read the start, that can cut a letter in half
        Err(e) => e.error_len().is_none() && b.len() - e.valid_up_to() < 4,
    };
    ok && !b.iter().any(|c| *c < 32 && !b"\t\n\r\x0c".contains(c))
}

/// the first few KB. that's enough to tell what it is, and nobody should wait for a whole game to unpack
fn head(e: &Entry, total: &mut usize) -> Vec<u8> {
    const HEAD: usize = 4096;
    *total += HEAD;
    match e.method {
        8 => match miniz_oxide::inflate::decompress_to_vec_with_limit(e.data, HEAD) {
            Ok(x) => x,
            Err(x) => x.output,
        },
        _ => e.data[..e.data.len().min(HEAD)].to_vec(),
    }
}

pub fn ext(name: &str) -> &str {
    name.rsplit('/').next().and_then(|f| f.rsplit_once('.')).map_or("", |x| x.1)
}

/// goes through every file: want(name, size, start of it) picks, take(name, whole file) gets it
pub fn each(apks: &[impl std::ops::Deref<Target = [u8]>], want: &mut dyn FnMut(&str, usize, &dyn Fn() -> Vec<u8>) -> bool, take: &mut dyn FnMut(&str, Vec<u8>) -> Result<(), String>) -> Result<(), String> {
    let mut total = 0;
    for b in apks {
        walk(b, false, &mut total, &mut |e, total| {
            let name = String::from_utf8_lossy(e.name);
            if want(&name, e.size, &|| head(e, &mut 0)) {
                take(&name, unpack(e, total)?.into_owned())?;
            }
            Ok(())
        })?;
    }
    Ok(())
}

/// (name, contents) of every other arm64 lib. unity's own engine is huge and never has anything to do with it
pub fn other_libs(apks: &[impl std::ops::Deref<Target = [u8]>]) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut out: Vec<(String, Vec<u8>)> = vec![];
    each(apks, &mut |n, _, _| n.starts_with("lib/arm64-v8a/") && n.ends_with(".so") && n != SO && !n.ends_with("/libunity.so"), &mut |n, b| {
        let n = n.rsplit('/').next().unwrap_or(n);
        if !out.iter().any(|x| x.0 == n) {
            out.push((n.into(), b));
        }
        Ok(())
    })?;
    Ok(out)
}

/// its java code. one that's locked isn't a .dex, whoever reads them skips it
pub fn java(apks: &[impl std::ops::Deref<Target = [u8]>]) -> Vec<Vec<u8>> {
    let mut out = vec![];
    let most = |out: &Vec<Vec<u8>>| out.len() < 100;
    let _ = each(apks, &mut |n, _, _| n.starts_with("classes") && n.ends_with(".dex"), &mut |_, b| {
        if most(&out) {
            out.push(b);
        }
        Ok(())
    });
    out
}

/// where the game keeps it, so it can go back in the same place
pub fn metadata_name(apks: &[impl std::ops::Deref<Target = [u8]>]) -> String {
    let mut name = "global-metadata.dat".to_string();
    let _ = each(apks, &mut |n, _, _| {
        if n.ends_with(META) {
            name = n.into();
        }
        false
    }, &mut |_, _| Ok(()));
    name
}

/// opens, and the smallest file in it comes out right
pub fn zip_is_whole(b: &[u8]) -> bool {
    let list = entries(b).unwrap_or_default();
    list.iter().filter(|e| e.size > 0).min_by_key(|e| e.size).is_some_and(|e| unpack(e, &mut 0).is_ok_and(|x| crc32(&x) == e.crc))
}

/// same, but every file in it
pub fn zip_all_whole(b: &[u8]) -> bool {
    let (list, mut total) = (entries(b).unwrap_or_default(), 0);
    !list.is_empty() && list.iter().all(|e| unpack(e, &mut total).is_ok_and(|x| crc32(&x) == e.crc))
}

pub fn is_il2cpp(apks: &[impl std::ops::Deref<Target = [u8]>]) -> Result<bool, String> {
    let mut hit = false;
    each(apks, &mut |n, _, _| { hit |= n.ends_with("/libil2cpp.so") || n.ends_with(META); false }, &mut |_, _| Ok(()))?;
    Ok(hit)
}

/// what any apk is made with and which files in it look encrypted. works for everything, not just unity
pub fn look(apks: &[impl std::ops::Deref<Target = [u8]>]) -> Result<Vec<String>, String> {
    let (mut made, mut total) = (MADE_WITH.len(), 0);
    let mut locked = std::collections::BTreeMap::<String, (usize, String)>::new();
    for b in apks {
        walk(b, false, &mut total, &mut |e, total| {
            let name = String::from_utf8_lossy(e.name);
            let file = name.rsplit('/').next().unwrap_or("");
            made = made.min(MADE_WITH.iter().position(|(n, _)| *n == file).unwrap_or(made));
            let ext = ext(&name);
            if ext == "pck" && head(e, total).starts_with(b"GDPC") {
                let n = Pack::read(&unpack(e, total)?).map_or(0, |p| p.locked());
                if n > 0 {
                    locked.entry("godot".into()).or_insert((0, file.escape_debug().to_string())).0 += n;
                }
                return Ok(());
            }
            if e.name.ends_with(META.as_bytes()) {
                if u32at(&head(e, total), 0) != crate::layout::MAGIC {
                    locked.entry("global-metadata.dat".into()).or_insert((0, String::new())).0 += 1;
                }
                return Ok(());
            }
            if e.size > 0 && crate::godot::is_blob(&head(e, total), e.size) {
                locked.entry("godot".into()).or_insert((0, name.escape_debug().to_string())).0 += 1;
                return Ok(());
            }
            if let Some(kind) = crate::unlock::locked_kind(&name, e.size, &|| head(e, &mut 0)) {
                locked.entry(kind).or_insert((0, name.escape_debug().to_string())).0 += 1;
            }
            Ok(())
        })?;
    }
    let made = MADE_WITH.get(made).map_or("no idea", |m| m.1);
    crate::tell(format_args!("made {made}"));
    locked.iter().for_each(|(ext, (n, _))| crate::tell(format_args!("locked {n} {ext}")));
    let mut out = vec![format!("made with: {made}")];
    out.extend(locked.into_iter().map(|(ext, (n, first))| match n {
        _ if ext == "global-metadata.dat" => "global-metadata.dat is encrypted".into(),
        _ if ext == "godot" => format!("{n} file{} locked with godot's own encryption: {first}{}", if n == 1 { " is" } else { "s are" }, if n == 1 { "" } else { " ..." }),
        _ if as_named(&ext, b"").is_none() => format!("{n} .{ext} file{} encrypted: {first}{}", if n == 1 { " looks" } else { "s look" }, if n == 1 { "" } else { " ..." }),
        1 => format!("1 .{ext} file isn't really .{ext} inside, probably encrypted: {first}"),
        _ => format!("{n} .{ext} files aren't really .{ext} inside, probably encrypted: {first} ..."),
    }));
    Ok(out)
}

/// (libil2cpp.so, global-metadata.dat), from one apk or all the split ones of a game
pub fn open(apks: &[impl std::ops::Deref<Target = [u8]>]) -> Result<(Vec<u8>, Vec<u8>), String> {
    let (mut f, mut total) = (Found::default(), 0);
    for b in apks {
        walk(b, false, &mut total, &mut |e, total| take(e, total, &mut f))?;
    }
    match (f.so, f.meta) {
        (Some(so), Some(meta)) => Ok((so, meta)),
        (None, _) if f.only_32 => Err("this apk only has the 32-bit version of the game, unmeta needs arm64".into()),
        (None, Some(_)) => Err("no libil2cpp.so in there. the code is probably in another split apk, give it all of them".into()),
        (None, None) => Err("unmeta only unlocks unity il2cpp games so far, and there's no libil2cpp.so or global-metadata.dat in there".into()),
        (_, None) => Err("no global-metadata.dat in there. it's in another split apk, or the game hides it under another name".into()),
    }
}
