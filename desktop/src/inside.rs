//! what's in an app and how much room it takes, from the list at the end of the zip. nothing gets unpacked for it
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

pub const KINDS: [&str; 7] = ["Code", "Libraries", "Pictures", "Sound and video", "Layouts and texts", "More apks", "Everything else"];

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Inside {
    /// how many files and how many bytes of the apk, for each of the kinds
    pub kinds: [(usize, u64); KINDS.len()],
    /// the processors it has libraries for
    pub chips: Vec<String>,
}

fn kind(name: &str) -> usize {
    // every name the code of a unity game uses
    if name.ends_with("/global-metadata.dat") {
        return 0;
    }
    match name.rsplit('/').next().unwrap_or("").rsplit_once('.').map_or(String::new(), |x| x.1.to_lowercase()).as_str() {
        "dex" | "dll" | "js" | "jsc" | "lua" | "luac" | "bundle" => 0,
        "so" => 1,
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg" | "ktx" | "avif" => 2,
        "ogg" | "mp3" | "wav" | "m4a" | "aac" | "opus" | "mp4" | "webm" | "bank" => 3,
        "xml" | "arsc" | "json" | "txt" | "html" | "css" | "properties" => 4,
        "apk" => 5,
        _ => 6,
    }
}

/// None = the list is broken or can't be true. some apps do that on purpose, then it's better to say nothing
fn list(f: &Path, to: &mut Inside) -> Option<()> {
    let mut f = std::fs::File::open(f).ok()?;
    let len = f.metadata().ok()?.len();
    let mut part = |at: u64, n: u64| {
        let mut b = vec![];
        f.seek(SeekFrom::Start(at)).ok()?;
        f.by_ref().take(n).read_to_end(&mut b).ok()?;
        (b.len() as u64 == n).then_some(b)
    };
    let end = part(len.saturating_sub(65557), len.min(65557))?;
    let at = end.windows(4).rposition(|w| w == b"PK\x05\x06")?;
    let u32at = |b: &[u8], at: usize| b.get(at..at + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap()));
    let u16at = |b: &[u8], at: usize| b.get(at..at + 2).map(|x| u16::from_le_bytes(x.try_into().unwrap()) as usize);
    let (size, start) = (u32at(&end, at + 12)? as u64, u32at(&end, at + 16)? as u64);
    if start + size > len || size > 64 << 20 {
        return None;
    }
    let (b, mut at, mut sum) = (part(start, size)?, 0, 0);
    while at < b.len() {
        if u32at(&b, at)? != 0x0201_4b50 {
            return None;
        }
        let (packed, name) = (u32at(&b, at + 20)? as u64, u16at(&b, at + 28)?);
        let n = String::from_utf8_lossy(b.get(at + 46..at + 46 + name)?).into_owned();
        at += 46 + name + u16at(&b, at + 30)? + u16at(&b, at + 32)?;
        sum += packed;
        if n.ends_with('/') {
            continue;
        }
        let k = &mut to.kinds[kind(&n)];
        *k = (k.0 + 1, k.1 + packed);
        if let Some(chip) = n.strip_prefix("lib/").and_then(|x| x.split_once('/')).map(|x| x.0.to_string()).filter(|c| to.chips.len() < 8 && c.len() < 16 && !to.chips.contains(c)) {
            to.chips.push(chip);
        }
    }
    (sum <= len).then_some(())
}

pub fn read(files: &[PathBuf]) -> Option<Inside> {
    let mut i = Inside::default();
    files.iter().try_for_each(|f| list(f, &mut i))?;
    i.chips.sort();
    i.kinds.iter().any(|k| k.0 > 0).then_some(i)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zip(files: &[(&str, u32)]) -> Vec<u8> {
        let (mut b, mut list) = (vec![], vec![]);
        for (n, size) in files {
            b.extend(vec![7; *size as usize]);
            let mut e = vec![0; 46];
            e[..4].copy_from_slice(b"PK\x01\x02");
            e[20..24].copy_from_slice(&size.to_le_bytes());
            e[28] = n.len() as u8;
            list.extend(e);
            list.extend(n.as_bytes());
        }
        let start = b.len() as u32;
        b.extend(&list);
        b.extend(b"PK\x05\x06\0\0\0\0\0\0\0\0");
        b.extend((list.len() as u32).to_le_bytes());
        b.extend(start.to_le_bytes());
        b.extend([0, 0]);
        b
    }

    #[test]
    fn counts_and_gives_up() {
        let f = std::env::temp_dir().join(format!("unmeta-inside-{}", std::process::id()));
        let read = |b: &[u8]| {
            std::fs::write(&f, b).unwrap();
            read(std::slice::from_ref(&f))
        };
        let good = zip(&[("classes.dex", 30), ("lib/arm64-v8a/liba.so", 9), ("lib/x86/liba.so", 8), ("res/a.PNG", 5), ("res/", 0), ("odd", 1)]);
        let i = read(&good).unwrap();
        assert_eq!(i.kinds, [(1, 30), (2, 17), (1, 5), (0, 0), (0, 0), (0, 0), (1, 1)]);
        assert_eq!(i.chips, ["arm64-v8a", "x86"]);
        // cut off anywhere, or any one byte wrong: never a panic
        for n in 0..good.len() {
            read(&good[..n]);
            let mut b = good.clone();
            b[n] = 0xff;
            read(&b);
        }
        // says it's bigger than the whole file
        let mut b = good.clone();
        b[53 + 20..53 + 24].copy_from_slice(&900_000u32.to_le_bytes());
        assert_eq!(read(&b), None);
        assert_eq!(read(b""), None);
        let _ = std::fs::remove_file(&f);
    }
}
