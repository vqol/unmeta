//! everything in an app that could be a key: java strings, java byte arrays, strings in its libraries and resources
use crate::elf::u32at;
use md5::{Digest, Md5};
use sha1::Sha1;
use sha2::Sha256;
use std::collections::HashSet;

/// the string table of a dex
pub fn dex_strings(b: &[u8]) -> Vec<&[u8]> {
    let (n, at) = (u32at(b, 0x38) as usize, u32at(b, 0x3c) as usize);
    // the count can lie, the space it has can't
    (0..n.min(b.len() / 4)).filter_map(|i| {
        let mut p = u32at(b, at.checked_add(i * 4)?) as usize;
        // how long it is in java, that's not how many bytes. so skip it
        while b.get(p)? & 0x80 != 0 {
            p += 1;
        }
        let s = &b[p + 1..];
        Some(&s[..s.iter().take(1 << 16).position(|c| *c == 0)?])
    }).collect()
}

/// `new byte[] {1, 2, 3}` in java ends up in one piece in the dex
pub fn dex_arrays(b: &[u8]) -> Vec<&[u8]> {
    (0..b.len().saturating_sub(8)).step_by(4).filter(|i| b[*i..*i + 4] == [0, 3, 1, 0]).filter_map(|i| {
        let n = u32at(b, i + 4) as usize;
        matches!(n, 8 | 12 | 16 | 24 | 32).then(|| b.get(i + 8..i + 8 + n)).flatten()
    }).collect()
}

/// text with a zero behind it. resources put one or two length bytes in front, and those can look like text too
pub fn c_strings(b: &[u8]) -> Vec<&[u8]> {
    let mut out = vec![];
    for run in b.split(|c| !(32..127).contains(c)) {
        if run.len() >= 4 && run.len() <= 258 {
            out.extend([run, &run[1..], &run[2..]]);
        }
    }
    out
}

fn hex(b: &[u8], upper: bool) -> Vec<u8> {
    b.iter().flat_map(|x| if upper { format!("{x:02X}") } else { format!("{x:02x}") }.into_bytes()).collect()
}

fn unhex(s: &[u8]) -> Option<Vec<u8>> {
    let d = |c: u8| (c as char).to_digit(16).map(|x| x as u8);
    s.len().is_multiple_of(2).then(|| s.chunks_exact(2).map(|c| Some(d(c[0])? << 4 | d(c[1])?)).collect()).flatten()
}

/// None = it isn't base64. line breaks are fine
pub fn unbase64(s: &[u8]) -> Option<Vec<u8>> {
    let (mut out, mut v, mut n, mut end) = (Vec::with_capacity(s.len() * 3 / 4), 0u32, 0, 0);
    for c in s.iter().filter(|c| !b"\r\n".contains(c)) {
        let x = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => {
                end += 1;
                continue;
            }
            _ => return None,
        };
        if end > 0 {
            return None;
        }
        (v, n) = (v << 6 | x as u32, n + 1);
        if n % 4 == 0 {
            out.extend(&v.to_be_bytes()[1..]);
        }
    }
    match n % 4 {
        0 => {}
        2 => out.push((v >> 4) as u8),
        3 => out.extend([(v >> 10) as u8, (v >> 2) as u8]),
        _ => return None,
    }
    (end < 3).then_some(out)
}

/// what people make out of a password before they use it. raw = as it is, for ciphers that take any length
pub struct Keys {
    pub raw: Vec<Vec<u8>>,
    /// 8, 16, 24 or 32 bytes
    pub sized: Vec<Vec<u8>>,
    /// what a cipher can start with, for the ones that need that. all zeros isn't in there
    pub ivs: Vec<Vec<u8>>,
}

pub fn from_strings<'a>(strings: impl Iterator<Item = &'a [u8]>, arrays: &[&'a [u8]]) -> Keys {
    let raw: HashSet<&[u8]> = strings.filter(|s| (4..=256).contains(&s.len())).chain(arrays.iter().copied()).collect();
    let mut sized: HashSet<Vec<u8>> = HashSet::new();
    let mut ivs: HashSet<Vec<u8>> = HashSet::new();
    let mut add = |k: &[u8], start: bool| if matches!(k.len(), 8 | 16 | 24 | 32) {
        sized.insert(k.to_vec());
        if start && k.len() <= 16 && k.iter().any(|b| *b != 0) {
            ivs.insert(k.to_vec());
        }
    };
    for s in &raw {
        add(s, true);
        // java wants the whole start value, so a few odd bytes with zeros behind them never were one. they'd only look like
        // a second one that fits
        let text = s.iter().all(|b| (b' '..127).contains(b));
        for n in [8, 16, 24, 32] {
            // too short gets zeros, too long gets cut. nobody uses a whole paragraph though
            if s.len() < n || s.len() < 80 {
                let mut k = s[..s.len().min(n)].to_vec();
                k.resize(n, 0);
                add(&k, text || s.len() >= n);
            }
        }
        if s.len() > 128 {
            continue;
        }
        let md5 = Md5::digest(s);
        for h in [hex(&md5, false), hex(&md5, true)] {
            add(&h, true);
            add(&h[..16], true);
            add(&h[8..24], true);
        }
        add(&md5, true);
        add(&Sha1::digest(s)[..16], true);
        let sha = Sha256::digest(s);
        add(&sha, true);
        add(&sha[..16], true);
        if let Some(k) = unhex(s) {
            add(&k, true);
        }
        if let Some(k) = unbase64(s) {
            add(&k, true);
        }
    }
    let mut raw: Vec<Vec<u8>> = raw.into_iter().filter(|s| s.len() <= 64).map(|s| s.to_vec()).collect();
    let mut sized: Vec<Vec<u8>> = sized.into_iter().collect();
    // same order every run, or a problem only shows up sometimes
    raw.sort_unstable();
    sized.sort_unstable();
    let mut ivs: Vec<Vec<u8>> = ivs.into_iter().collect();
    ivs.sort_unstable();
    Keys { raw, sized, ivs }
}
