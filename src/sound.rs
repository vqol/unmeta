//! unity's sounds (.fsb, the way fmod packs them) as files everything can play. vorbis stays the same bytes and only gets its headers back

use crate::apk::crc32;
use std::{collections::HashMap, ops::Range, sync::OnceLock};

/// how every wave looks: (1 = whole numbers, 3 = with a point), bits
type Wave = (u16, u16);

struct Song<'a> {
    kind: u32,
    rate: u32,
    channels: usize,
    samples: usize,
    /// checksum of the settings its encoder had
    settings: Option<u32>,
    data: &'a [u8],
}

fn u32at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at.checked_add(4)?)?.try_into().unwrap()))
}

/// the ending it should have, and the file. None = it's a kind we don't know or something in there doesn't fit
pub fn open(b: &[u8]) -> Option<(&'static str, Vec<u8>)> {
    let s = read(b)?;
    let whole = |bytes: usize| s.data.get(..s.samples.checked_mul(s.channels * bytes)?);
    let (wave, data): (Wave, Vec<u8>) = match s.kind {
        1 => ((1, 8), whole(1)?.into()),
        2 => ((1, 16), whole(2)?.into()),
        3 => ((1, 24), whole(3)?.into()),
        4 => ((1, 32), whole(4)?.into()),
        5 => ((3, 32), whole(4)?.into()),
        7 => ((1, 16), adpcm(&s)?),
        15 => return Some((".ogg", vorbis(&s)?)),
        _ => return None,
    };
    Some((".wav", wav(&s, wave, &data)?))
}

fn read(b: &[u8]) -> Option<Song<'_>> {
    let n = |k: usize| u32at(b, 4 + k * 4);
    let mut at: usize = match (b.starts_with(b"FSB5"), n(0)?) {
        (true, 0) => 0x40,
        (true, 1) => 0x3c,
        _ => return None,
    };
    // unity puts every sound in its own one
    let (1, heads, names, size, kind) = (n(1)?, n(2)? as usize, n(3)? as usize, n(4)? as usize, n(5)?) else { return None };
    let end = at.checked_add(heads)?;
    let from = end.checked_add(names)?;
    let data = b.get(from..from.checked_add(size)?)?;
    let head = u32at(b, at)? as u64 | (u32at(b, at + 4)? as u64) << 32;
    at += 8;
    let mut rate = [4000, 8000, 11000, 11025, 16000, 22050, 24000, 32000, 44100, 48000, 96000].get((head >> 1 & 15) as usize).copied();
    let mut channels = [1, 2, 6, 8][(head >> 5 & 3) as usize];
    let data = data.get((head >> 7 & 0x7ff_ffff) as usize * 32..)?;
    let (mut more, mut settings) = (head & 1 == 1, None);
    while more {
        let w = u32at(b, at)?;
        let len = (w >> 1 & 0xff_ffff) as usize;
        match w >> 25 {
            1 => channels = *b.get(at + 4)? as usize,
            2 => rate = Some(u32at(b, at + 4)?),
            11 => settings = Some(u32at(b, at + 4)?),
            _ => {}
        }
        at += 4 + len;
        more = w & 1 == 1;
    }
    let samples = (head >> 34) as usize;
    let rate = rate.filter(|r| (1000..=768_000).contains(r))?;
    // zeros til the sound starts at a round number
    let filled = b.get(at..end).is_some_and(|r| r.len() < 32 && r.iter().all(|x| *x == 0));
    (filled && samples > 0 && (1..=8).contains(&channels)).then_some(Song { kind, rate, channels, samples, settings, data })
}

fn wav(s: &Song, (kind, bits): Wave, data: &[u8]) -> Option<Vec<u8>> {
    let size = s.channels as u16 * (bits / 8);
    let len = u32::try_from(data.len()).ok().filter(|n| *n < u32::MAX - 64)?;
    let mut o = Vec::with_capacity(data.len() + 45);
    o.extend(b"RIFF");
    o.extend((36 + len + len % 2).to_le_bytes());
    o.extend(b"WAVEfmt \x10\0\0\0");
    o.extend([kind, s.channels as u16].map(u16::to_le_bytes).concat());
    o.extend([s.rate, s.rate.checked_mul(size as u32)?].map(u32::to_le_bytes).concat());
    o.extend([size, bits].map(u16::to_le_bytes).concat());
    o.extend(b"data");
    o.extend(len.to_le_bytes());
    o.extend(data);
    o.resize(o.len() + data.len() % 2, 0);
    Some(o)
}

/// blocks of 36 bytes for each side: the first sample, then 63 that only say how far away they are from the one before. the last 4 bits are never used
fn adpcm(s: &Song) -> Option<Vec<u8>> {
    let block = 36 * s.channels;
    let data = s.data.get(..s.samples.div_ceil(64).checked_mul(block)?)?;
    let mut out = Vec::with_capacity(data.len() / block * 128 * s.channels);
    for b in data.chunks_exact(block) {
        let sides: Vec<[i16; 64]> = (0..s.channels).map(|c| {
            let head = &b[c * 4..][..4];
            let (mut now, mut step) = (i16::from_le_bytes([head[0], head[1]]) as i32, head[2] as usize);
            // not a block then
            (step < STEPS.len() && head[3] == 0).then_some(())?;
            let mut out = [now as i16; 64];
            for (k, o) in out.iter_mut().enumerate().skip(1) {
                let k = k - 1;
                let code = b[4 * s.channels + (k / 8 * s.channels + c) * 4 + k % 8 / 2] >> (k % 2 * 4) & 15;
                let size = STEPS[step] as i32;
                let far = (size >> 3) + [size >> 2, size >> 1, size].iter().enumerate().filter(|(i, _)| code >> i & 1 == 1).map(|x| x.1).sum::<i32>();
                now = (if code & 8 == 8 { now - far } else { now + far }).clamp(-32768, 32767);
                step = (step as i32 + [-1, -1, -1, -1, 2, 4, 6, 8][code as usize & 7]).clamp(0, 88) as usize;
                *o = now as i16;
            }
            Some(out)
        }).collect::<Option<_>>()?;
        out.extend((0..64).flat_map(|k| sides.iter().flat_map(move |s| s[k].to_le_bytes())));
    }
    out.truncate(s.samples * s.channels * 2);
    Some(out)
}

const STEPS: [u16; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66, 73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307,
    337, 371, 408, 449, 494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272, 2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894,
    6484, 7132, 7845, 8630, 9493, 10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767,
];

/// checksum -> how many kinds of blocks these settings have, and the settings. `assets/codebooks.py` makes the file
fn settings(sum: u32) -> Option<(u8, &'static [u8])> {
    type All = (Vec<u8>, HashMap<u32, (u8, Range<usize>)>);
    static ALL: OnceLock<All> = OnceLock::new();
    let (b, all) = ALL.get_or_init(|| {
        let mut b = vec![];
        lzma_rs::lzma_decompress(&mut &include_bytes!("../assets/codebooks.lz")[..], &mut b).expect("our own file");
        let (mut at, mut all) = (0, HashMap::new());
        while at < b.len() {
            let len = u16::from_le_bytes([b[at + 1], b[at + 2]]) as usize;
            let r = at + 3..at + 3 + len;
            at = r.end;
            all.insert(crc32(&b[r.clone()]), (b[r.start - 3], r));
        }
        (b, all)
    });
    all.get(&sum).map(|(n, r)| (*n, &b[r.clone()]))
}

fn vorbis(s: &Song) -> Option<Vec<u8>> {
    let (kinds, settings) = settings(s.settings?)?;
    let mut head = b"\x01vorbis\0\0\0\0".to_vec();
    head.push(s.channels as u8);
    head.extend(s.rate.to_le_bytes());
    head.extend([0; 12]);
    // blocks of 256 and 2048
    head.extend([0xb8, 1]);
    let mut out = vec![];
    let mut number = 0;
    page(&mut out, &mut number, 2, 0, &[&head]);
    page(&mut out, &mut number, 0, 0, &[b"\x03vorbis\x06\0\0\0unmeta\0\0\0\0\x01", settings]);
    // samples til the end of the last whole page, and til now
    let (mut b, mut last, mut done, mut before) = (s.data, 0usize, 0usize, None);
    let (mut now, mut room): (Vec<&[u8]>, usize) = (vec![], 0);
    while let [x, y, rest @ ..] = b {
        let len = u16::from_le_bytes([*x, *y]) as usize;
        if len == 0 || len == 0xffff {
            break;
        }
        let p = rest.get(..len)?;
        b = &rest[len..];
        // 0 at the front = sound. long blocks say so right after it, and it takes two blocks next to each other to make a sound
        (p[0] & 1 == 0).then_some(())?;
        let size = if kinds == 2 && p[0] & 2 == 2 { 2048 } else { 256 };
        last = done;
        done += before.map_or(0, |b: usize| b / 4 + size / 4);
        before = Some(size);
        let takes = len / 255 + 1;
        (takes <= 255).then_some(())?;
        if room + takes > 255 {
            page(&mut out, &mut number, 0, last as u64, &now);
            now.clear();
            room = 0;
        }
        now.push(p);
        room += takes;
    }
    // what's left over only fills it up to 32
    (b.len() < 32 && b.iter().all(|x| *x == 0) && (last..=done).contains(&s.samples)).then_some(())?;
    page(&mut out, &mut number, 4, s.samples as u64, &now);
    Some(out)
}

/// one page of an .ogg. never more than 255 * 255 bytes in there
fn page(out: &mut Vec<u8>, number: &mut u32, kind: u8, end: u64, all: &[&[u8]]) {
    static TABLE: OnceLock<[u32; 256]> = OnceLock::new();
    let table = TABLE.get_or_init(|| std::array::from_fn(|i| (0..8).fold((i as u32) << 24, |c, _| (c << 1) ^ if c >> 31 == 1 { 0x04c1_1db7 } else { 0 })));
    let from = out.len();
    out.extend(b"OggS\0");
    out.push(kind);
    out.extend(end.to_le_bytes());
    out.extend([1, *number, 0].map(u32::to_le_bytes).concat());
    let lens: Vec<u8> = all.iter().flat_map(|p| std::iter::repeat_n(255, p.len() / 255).chain([(p.len() % 255) as u8])).collect();
    out.push(lens.len() as u8);
    out.extend(lens);
    all.iter().for_each(|p| out.extend(*p));
    let sum = out[from..].iter().fold(0u32, |c, x| (c << 8) ^ table[(c >> 24) as usize ^ *x as usize]);
    out[from + 22..][..4].copy_from_slice(&sum.to_le_bytes());
    *number += 1;
}

#[cfg(test)]
mod tests {
    use std::{fs, process::Command};

    #[test]
    fn sounds_come_out_the_same() {
        let d = std::env::temp_dir().join(format!("unmeta-sounds-{}", std::process::id()));
        assert!(Command::new("python3").arg(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fake/fsb.py")).arg(&d).status().unwrap().success());
        let mut n = 0;
        for f in fs::read_dir(&d).unwrap() {
            let f = f.unwrap().path();
            if f.extension().unwrap() != "fsb" {
                continue;
            }
            let (b, name) = (fs::read(&f).unwrap(), f.file_stem().unwrap().to_string_lossy().into_owned());
            match super::open(&b) {
                _ if name.starts_with("bad") => assert!(super::open(&b).is_none(), "{name}"),
                Some((ext, got)) => assert!(got == fs::read(f.with_extension(&ext[1..])).unwrap(), "{name}{ext}"),
                None => panic!("{name} didn't open"),
            }
            n += 1;
            // broken ones never take it down
            for k in 0..b.len().min(400) {
                let mut x = b.clone();
                x[k] ^= 0xff;
                super::open(&x);
                super::open(&b[..k]);
            }
        }
        assert_eq!(n, 17, "sounds tried");
        fs::remove_dir_all(d).unwrap();
    }
}
