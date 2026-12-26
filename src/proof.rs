//! is this really a file, or noise from a wrong key? only says yes when there's no doubt
use crate::apk::{crc32, ext, is_text};
use crate::elf::u32at;
use md5::Digest;
use sha1::Sha1;

/// starts of files everybody knows. enough to say "this isn't encrypted", not enough to prove a key
pub fn familiar(b: &[u8]) -> bool {
    const STARTS: [&[u8]; 49] = [
        b"\x89PNG", b"\xff\xd8\xff", b"GIF8", b"RIFF", b"OggS", b"ID3", b"fLaC", b"PK\x03\x04", b"PK\x05\x06", b"\x1f\x8b", b"\x78\x01", b"\x78\x5e", b"\x78\x9c", b"\x78\xda",
        b"\xfd7zXZ", b"BZh", b"7z\xbc\xaf", b"Rar!", b"\x28\xb5\x2f\xfd", b"\x04\x22\x4d\x18", b"\x5d\0\0", b"wOFF", b"wOF2", b"OTTO", b"ttcf", b"\0\x01\0\0", b"\x1a\x45\xdf\xa3", b"\xabKTX",
        b"PVR\x03", b"DDS ", b"\x7fELF", b"dex\n", b"\x03\0\x08\0", b"%PDF", b"SQLite", b"Unity", b"GDPC", b"\xff\xf3", b"\xff\xfb", b"\xff\xf1", b"BM", b"glTF", b"\xc6\x1f\xbc\x03",
        b"\0asm", b"\x1bL", b"MZ", b"\x02\0\x0c\0", b"MThd", b"OBB\0",
    ];
    STARTS.iter().any(|s| b.starts_with(s)) || matches!(b.get(4..8), Some(b"ftyp" | b"TFL3")) || is_text(b)
}

/// could these first bytes be the start of a normal file? quick, lets a few wrong ones through
pub fn starts_ok(b: &[u8]) -> bool {
    let n = b.len().min(4);
    matches!(&b[..n], b"PK\x03\x04" | b"\x89PNG" | b"dex\n" | b"\x7fELF" | b"SQLi" | b"RIFF" | b"OggS" | b"\0asm" | b"\x1bLua" | b"MZ\x90\0" | b"\xc6\x1f\xbc\x03") || b.starts_with(b"\xff\xd8\xff") || b.starts_with(b"\x1bLJ") || b.starts_with(&[0x1f, 0x8b, 8])
        || b.iter().all(|c| *c >= 32 && *c != 127 || b"\t\r\n".contains(c))
}

/// a .dex or .zip that starts here, with who knows what behind it. every checksum in there has to fit
pub fn whole(b: &[u8]) -> Option<&[u8]> {
    let f = match b.get(..4)? {
        b"dex\n" => b.get(..u32at(b, 32) as usize).filter(|f| f.len() >= 112)?,
        b"PK\x03\x04" => {
            let end = b.windows(4).position(|w| w == b"PK\x05\x06")?;
            let more = b.get(end + 20..end + 22)?;
            b.get(..end + 22 + u16::from_le_bytes([more[0], more[1]]) as usize).filter(|f| crate::apk::zip_all_whole(f))?
        }
        _ => return None,
    };
    (f.starts_with(b"PK") || checks_out(f)).then_some(f)
}

/// formats that carry their own proof, or as good as
fn checks_out(b: &[u8]) -> bool {
    let len = |at: usize| u32at(b, at) as usize;
    match b.get(..4) {
        // checksum and hash over the whole thing
        Some(b"dex\n") => len(32) == b.len() && u32at(b, 8) == adler32(&b[12..]) && b.get(12..32) == Some(&Sha1::digest(&b[32..])[..]),
        Some(b"PK\x03\x04") => crate::apk::zip_is_whole(b),
        Some(b"\x89PNG") => {
            let mut at = 8usize;
            while let Some(h) = b.get(at..at + 8) {
                let n = u32::from_be_bytes(h[..4].try_into().unwrap()) as usize;
                let Some(chunk) = b.get(at + 4..(at + 8).saturating_add(n)) else { return false };
                if b.get(at + 8 + n..at + 12 + n) != Some(&crc32(chunk).to_be_bytes()[..]) {
                    return false;
                }
                at += n + 12;
                if &h[4..] == b"IEND" {
                    return at == b.len();
                }
            }
            false
        }
        Some(b"RIFF") => len(4) + 8 == b.len() && matches!(b.get(8..12), Some(b"WEBP" | b"WAVE")),
        Some(b"SQLi") => {
            let page = b.get(16..18).map_or(0, |p| u16::from_be_bytes([p[0], p[1]]) as usize);
            let page = if page == 1 { 65536 } else { page };
            b.starts_with(b"SQLite format 3\0") && page >= 512 && b.len().is_multiple_of(page)
        }
        Some(b"\x7fELF") => b.get(4..7).is_some_and(|x| matches!(x, [1 | 2, 1, 1])) && b.get(8..16) == Some(&[0; 8]) && b.get(16..18) == Some(&[3, 0]),
        Some([0xff, 0xd8, 0xff, _]) => b.ends_with(&[0xff, 0xd9]) && matches!(b.get(6..10), Some(b"JFIF" | b"Exif")),
        Some(b"MZ\x90\0") => is_dll(b),
        // react native's compiled js: says how long it is, and ends with a hash of everything before
        Some(b"\xc6\x1f\xbc\x03") => b.len() > 56 && len(32) == b.len() && b[b.len() - 20..] == Sha1::digest(&b[..b.len() - 20])[..],
        Some([0x1f, 0x8b, 8, _]) => crate::unlock::gunzip(b).is_some(),
        _ => false,
    }
}

/// compilers all put the same 120 bytes in front, that's longer than any key we try. behind it a list of parts that has to
/// end where the file does
fn is_dll(b: &[u8]) -> bool {
    const FRONT: [u8; 32] = *b"MZ\x90\0\x03\0\0\0\x04\0\0\0\xff\xff\0\0\xb8\0\0\0\0\0\0\0\x40\0\0\0\0\0\0\0";
    const STUB: &[u8] = b"\x0e\x1f\xba\x0e\0\xb4\x09\xcd\x21\xb8\x01\x4c\xcd\x21This program cannot be run in DOS mode.\r\r\n$\0\0\0\0\0\0\0";
    let at = u32at(b, 60) as usize;
    if !b.starts_with(&FRONT) || b.get(32..60) != Some(&[0; 28]) || b.get(64..128) != Some(STUB) || b.get(at..at.saturating_add(4)) != Some(b"PE\0\0") {
        return false;
    }
    let word = |o: usize| u32at(b, o) as usize & 0xffff;
    let (n, first) = (word(at + 6), at + 24 + word(at + 20));
    let end = (0..n).map(|i| (u32at(b, first + i * 40 + 16) as usize).saturating_add(u32at(b, first + i * 40 + 20) as usize)).max();
    // a signature can go behind the last one
    end.is_some_and(|e| e <= b.len() && b.len() - e < 1 << 16)
}

/// compiled lua starts with a dozen bytes that are always the same. says nothing about the rest, so only good enough when
/// one wrong bit in the key would've broken those too
fn is_lua(b: &[u8]) -> bool {
    if let Some(mut r) = b.strip_prefix(b"\x1bLJ") {
        // luajit: what's in it, maybe a name, then parts with their length in front. a zero ends it
        let next = |r: &mut &[u8]| {
            let mut v = 0usize;
            for i in 0..5 {
                let (x, rest) = r.split_first()?;
                *r = rest;
                v |= (*x as usize & 127) << (7 * i);
                if x & 128 == 0 {
                    return Some(v);
                }
            }
            None
        };
        let skip = |r: &mut &[u8]| {
            let n = next(r)?;
            *r = r.get(n..)?;
            Some(n)
        };
        if !matches!(r.first(), Some(1 | 2)) {
            return false;
        }
        r = &r[1..];
        let Some(flags) = next(&mut r).filter(|f| *f < 16) else { return false };
        if flags & 2 == 0 && skip(&mut r).is_none() {
            return false;
        }
        return loop {
            match skip(&mut r) {
                Some(0) => break r.is_empty(),
                Some(_) => {}
                None => break false,
            }
        };
    }
    let size = |b: Option<&u8>| matches!(b, Some(4 | 8));
    match b.get(4..6) {
        Some([0x51, 0]) => b.get(6..8) == Some(&[1, 4]) && size(b.get(8)) && b.get(9..12) == Some(&[4, 8, 0]),
        Some([0x52, 0]) => b.get(6..8) == Some(&[1, 4]) && size(b.get(8)) && b.get(9..18) == Some(b"\x04\x08\0\x19\x93\r\n\x1a\n"),
        Some([0x53, 0]) => b.get(6..13) == Some(b"\x19\x93\r\n\x1a\n\x04") && size(b.get(13)) && b.get(14..17) == Some(&[4, 8, 8]),
        Some([0x54, 0]) => b.get(6..15) == Some(b"\x19\x93\r\n\x1a\n\x04\x08\x08"),
        _ => false,
    }
}

pub fn adler32(b: &[u8]) -> u32 {
    let (mut x, mut y) = (1u32, 0u32);
    for c in b.chunks(5552) {
        c.iter().for_each(|v| {
            x += *v as u32;
            y += x;
        });
        (x, y) = (x % 65521, y % 65521);
    }
    y << 16 | x
}

/// the whole thing has to be json, one letter off in the wrong place and it isn't
pub fn is_json(b: &[u8]) -> bool {
    let space = |mut i: usize| {
        while b.get(i).is_some_and(|c| b" \t\r\n".contains(c)) {
            i += 1;
        }
        i
    };
    let string = |mut i: usize| -> Option<usize> {
        loop {
            match b.get(i)? {
                b'"' => return Some(i + 1),
                b'\\' if b"\"\\/bfnrtu".contains(b.get(i + 1)?) => i += 2,
                32.. => i += 1,
                _ => return None,
            }
        }
    };
    // what we're inside of. a list so a million brackets can't run us out of stack
    let mut open: Vec<u8> = vec![];
    let mut i = space(0);
    if !matches!(b.get(i), Some(b'{' | b'[')) || std::str::from_utf8(b).is_err() {
        return false;
    }
    loop {
        // a value starts here
        i = space(i);
        let next = match b.get(i) {
            Some(b'{') => {
                open.push(b'{');
                i = space(i + 1);
                if b.get(i) == Some(&b'}') { Some(i) } else { key(b, i, &space, &string).map(|x| { i = x; 0 }) }
            }
            Some(b'[') => {
                open.push(b'[');
                i = space(i + 1);
                Some(if b.get(i) == Some(&b']') { i } else { 0 })
            }
            Some(b'"') => string(i + 1),
            Some(b't') if b[i..].starts_with(b"true") => Some(i + 4),
            Some(b'n') if b[i..].starts_with(b"null") => Some(i + 4),
            Some(b'f') if b[i..].starts_with(b"false") => Some(i + 5),
            Some(b'-' | b'0'..=b'9') => {
                let n = b[i..].iter().take_while(|c| b"+-.eE0123456789".contains(c)).count();
                std::str::from_utf8(&b[i..i + n]).unwrap().parse::<f64>().is_ok().then_some(i + n)
            }
            _ => None,
        };
        match next {
            None => return false,
            Some(0) => continue,
            Some(x) => i = x,
        }
        // and ends here, maybe with everything around it
        loop {
            i = space(i);
            match (b.get(i), open.last()) {
                (None, None) => return true,
                (Some(b'}'), Some(b'{')) | (Some(b']'), Some(b'[')) => {
                    open.pop();
                    i += 1;
                }
                (Some(b','), Some(b'[')) => {
                    i += 1;
                    break;
                }
                (Some(b','), Some(b'{')) => match key(b, space(i + 1), &space, &string) {
                    Some(x) => {
                        i = x;
                        break;
                    }
                    None => return false,
                },
                _ => return false,
            }
        }
    }
}

/// `"name":`, gives back where the value starts
fn key(b: &[u8], i: usize, space: &dyn Fn(usize) -> usize, string: &dyn Fn(usize) -> Option<usize>) -> Option<usize> {
    let i = space((b.get(i)? == &b'"').then(|| string(i + 1)).flatten()?);
    (b.get(i)? == &b':').then_some(i + 1)
}

/// every tag that opens closes again
fn is_xml(b: &[u8]) -> bool {
    let Ok(s) = std::str::from_utf8(b) else { return false };
    let s = s.trim_start_matches('\u{feff}').trim();
    if !s.starts_with("<?xml ") {
        return false;
    }
    let mut open = vec![];
    let mut some = false;
    for part in s.split('<').skip(1) {
        let Some((tag, _)) = part.split_once('>') else { return part.starts_with("!--") };
        let name = tag.trim_start_matches('/').split([' ', '\t', '\r', '\n', '/']).next().unwrap_or("");
        match tag.as_bytes().first() {
            Some(b'?' | b'!') => {}
            Some(b'/') => if open.pop() != Some(name) { return false },
            Some(c) if c.is_ascii_alphabetic() || *c == b'_' => {
                some = true;
                if !tag.ends_with('/') {
                    open.push(name);
                }
            }
            _ => return false,
        }
    }
    some && open.is_empty()
}

/// strict = something in it could be a few letters off (wrong start value, xor), so just being text isn't enough
pub fn proven(name: &str, b: &[u8], strict: bool) -> bool {
    if b.len() < 16 {
        return false;
    }
    // json has to be json, whatever else it could pass as
    if checks_out(b) || is_json(b) || is_xml(b) {
        return true;
    }
    if !strict && (b.starts_with(b"\x1bLua") || b.starts_with(b"\x1bLJ")) {
        return is_lua(b);
    }
    // random bytes are text about 1 in 3 times each, so 40 in a row never happens
    !strict && b.len() >= 40 && is_text(b) && ext(name) != "json"
}
