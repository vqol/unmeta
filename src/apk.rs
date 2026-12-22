//! pulls the two files out of an apk (or an xapk / apks, which is just apks in a zip).
//!
//! reads it as loosely as android does. protectors break the zip on purpose so normal tools give up on it

use crate::elf::u32at;
use std::borrow::Cow;

const SO: &str = "lib/arm64-v8a/libil2cpp.so";
const SO_32: &str = "lib/armeabi-v7a/libil2cpp.so";
const META: &str = "/global-metadata.dat";
/// way bigger than any real one. a tiny zip can claim to unpack to anything
const MAX: usize = 1 << 30;
/// for everything we read out of one apk, else it can list the same huge file 65535 times
const MAX_TOTAL: usize = 4 << 30;

struct Entry<'a> {
    name: &'a [u8],
    method: usize,
    crc: u32,
    /// packed bytes
    data: &'a [u8],
    size: usize,
}

fn u16at(b: &[u8], o: usize) -> usize {
    b.get(o..o + 2).map_or(0, |x| u16::from_le_bytes([x[0], x[1]]) as usize)
}

pub fn is_zip(b: &[u8]) -> bool {
    b.starts_with(b"PK\x03\x04") || b.starts_with(b"PK\x05\x06")
}

fn entries(b: &[u8]) -> Option<Vec<Entry<'_>>> {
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

fn crc32(b: &[u8]) -> u32 {
    let table: [u32; 256] = std::array::from_fn(|i| (0..8).fold(i as u32, |c, _| (c >> 1) ^ if c & 1 == 1 { 0xedb88320 } else { 0 }));
    !b.iter().fold(!0, |c, x| (c >> 8) ^ table[((c ^ *x as u32) & 0xff) as usize])
}

fn unpack<'a>(e: &Entry<'a>, total: &mut usize) -> Result<Cow<'a, [u8]>, String> {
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
    total: usize,
}

fn search(b: &[u8], nested: bool, f: &mut Found) -> Result<(), String> {
    for e in entries(b).ok_or("that apk is damaged or cut short")? {
        let slot = if e.name == SO.as_bytes() {
            &mut f.so
        } else if e.name.ends_with(META.as_bytes()) {
            &mut f.meta
        } else {
            f.only_32 |= e.name == SO_32.as_bytes();
            if !nested && e.name.ends_with(b".apk") {
                search(&unpack(&e, &mut f.total)?, true, f)?;
            }
            continue;
        };
        let new = unpack(&e, &mut f.total)?;
        if slot.as_ref().is_some_and(|old| *old != *new) {
            return Err(format!("there's more than one {} in there and they're different, unzip the right one yourself", String::from_utf8_lossy(e.name)));
        }
        *slot = Some(new.into_owned());
    }
    Ok(())
}

/// (libil2cpp.so, global-metadata.dat), from one apk or all the split ones of a game
pub fn open(apks: &[impl std::ops::Deref<Target = [u8]>]) -> Result<(Vec<u8>, Vec<u8>), String> {
    let mut f = Found::default();
    for b in apks {
        search(b, false, &mut f)?;
    }
    match (f.so, f.meta) {
        (Some(so), Some(meta)) => Ok((so, meta)),
        (None, _) if f.only_32 => Err("this apk only has the 32-bit version of the game, unmeta needs arm64".into()),
        (None, _) => Err("no libil2cpp.so in there. not a unity il2cpp game, or the code is in another split apk".into()),
        (_, None) => Err("no global-metadata.dat in there. it's in another split apk, or the game hides it under another name".into()),
    }
}
