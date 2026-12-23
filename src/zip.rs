//! writes an apk the way phones want it: stored files start at round addresses, and it's signed. nothing gets its final name
//! before it was read again and has the same in it
use crate::{apk, sign::{self, Key}, smali::Res};
use std::{borrow::Cow, collections::HashSet, fs, io::{Seek, SeekFrom, Write}, path::{Path, PathBuf}};

/// a file, squashed or not
pub struct Piece<'a> {
    pub name: Vec<u8>,
    /// 0 = as it is, 8 = deflate
    pub method: u16,
    pub crc: u32,
    pub size: usize,
    pub data: Cow<'a, [u8]>,
}

impl<'a> Piece<'a> {
    /// just like it was. protected apps lie about how a file is packed, that gets fixed here
    pub fn old(e: &apk::Entry<'a>) -> Piece<'a> {
        Piece { name: e.name.to_vec(), method: if e.method == 8 { 8 } else { 0 }, crc: e.crc, size: e.size, data: Cow::Borrowed(e.data) }
    }

    pub fn new(name: &[u8], b: Vec<u8>, squash: bool) -> Piece<'a> {
        let (crc, size) = (apk::crc32(&b), b.len());
        let data = if squash { miniz_oxide::deflate::compress_to_vec(&b, 8) } else { b };
        Piece { name: name.to_vec(), method: squash as u16 * 8, crc, size, data: Cow::Owned(data) }
    }

    /// all of it, and only when its checksum fits
    pub fn all(&self) -> Res<Vec<u8>> {
        let e = apk::Entry { name: &self.name, method: self.method as usize, crc: self.crc, data: &self.data, size: self.size };
        let b = apk::unpack(&e, &mut 0)?.into_owned();
        if apk::crc32(&b) != self.crc {
            return Err(format!("{} is damaged inside the apk", String::from_utf8_lossy(&self.name)));
        }
        Ok(b)
    }

    /// phones read these straight out of the apk, so they have to start where a page of memory can
    fn round(&self) -> usize {
        match self.method {
            0 if self.name.ends_with(b".so") => 16384,
            0 => 4,
            _ => 1,
        }
    }
}

/// "name.part", gone again when something goes wrong
struct Part(PathBuf);

impl Drop for Part {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// old = the signature from before android 7 too, true when it even has to work before 4.3. gives back how big it is
pub fn write(out: &Path, mut pieces: Vec<Piece>, key: &Key, old: Option<bool>) -> Res<u64> {
    let there = || if out.exists() { Err(format!("{} is already there, pick a new name", out.display())) } else { Ok(()) };
    there()?;
    let mut p = out.as_os_str().to_owned();
    p.push(".part");
    let part = Part(p.into());
    let io = |e: std::io::Error| format!("{}: {e}", part.0.display());
    if let Some(old) = old {
        let mut all = vec![];
        for p in pieces.iter().filter(|p| !p.name.ends_with(b"/")) {
            let n = std::str::from_utf8(&p.name).map_err(|_| format!("{:?}: the old kind of signature can't do that name", String::from_utf8_lossy(&p.name)))?;
            all.push((n, p));
        }
        let new = sign::v1(key, &all, old)?;
        pieces.extend(new.into_iter().map(|(n, b)| Piece::new(n.as_bytes(), b, true)));
    }
    let mut had = HashSet::new();
    for p in &pieces {
        let n = String::from_utf8_lossy(&p.name);
        if !had.insert(&p.name) {
            return Err(format!("there are two files called {n:?} in it, phones don't take that"));
        }
        if p.name.is_empty() || p.name.len() > 0xffff || p.size >= u32::MAX as usize || p.data.len() >= u32::MAX as usize {
            return Err(format!("{n:?} is too big for an apk"));
        }
    }
    if pieces.is_empty() || pieces.len() >= 0xffff {
        return Err(format!("{} files is nothing an apk can have", pieces.len()));
    }
    let mut f = fs::File::create(&part.0).map_err(io)?;
    let mut w = std::io::BufWriter::with_capacity(1 << 20, &mut f);
    let (mut at, mut list) = (0usize, vec![]);
    for p in &pieces {
        let (round, start) = (p.round(), at + 30 + p.name.len());
        // the filling needs 6 bytes at least to say that it's filling
        let pad = if start % round == 0 { 0 } else { (6..).find(|n| (start + n) % round == 0).unwrap() };
        let mut extra = vec![0; pad];
        if pad > 0 {
            extra[..2].copy_from_slice(&0xd935u16.to_le_bytes());
            extra[2..4].copy_from_slice(&(pad as u16 - 4).to_le_bytes());
            extra[4..6].copy_from_slice(&(round as u16).to_le_bytes());
        }
        // what both headers have: version, flags (utf-8), method, time, date (the first of 1980), checksum, sizes, name
        let mut h = vec![20, 0];
        for x in [if p.name.is_ascii() { 0 } else { 0x800 }, p.method, 0, 0x21] {
            h.extend(x.to_le_bytes());
        }
        for x in [p.crc, p.data.len() as u32, p.size as u32] {
            h.extend(x.to_le_bytes());
        }
        h.extend((p.name.len() as u16).to_le_bytes());
        let offset = u32::try_from(at).ok().filter(|x| *x < u32::MAX).ok_or("more than 4 GB is too big for an apk")?;
        for b in [b"PK\x03\x04", &h[..], &(pad as u16).to_le_bytes(), &p.name, &extra, &p.data] {
            w.write_all(b).map_err(io)?;
        }
        list.extend(b"PK\x01\x02\x14\0");
        list.extend(h);
        list.extend([0; 12]);
        list.extend(offset.to_le_bytes());
        list.extend(&p.name);
        at = start + pad + p.data.len();
    }
    w.flush().map_err(io)?;
    drop(w);
    let end = |at: usize| -> Res<Vec<u8>> {
        let at = u32::try_from(at).ok().filter(|x| *x as usize + list.len() < u32::MAX as usize).ok_or("more than 4 GB is too big for an apk")?;
        let n = (pieces.len() as u16).to_le_bytes();
        Ok([&b"PK\x05\x06\0\0\0\0"[..], &n, &n, &(list.len() as u32).to_le_bytes(), &at.to_le_bytes(), &[0, 0]].concat())
    };
    // only this run knows that file, so nobody changes it while it's mapped
    let map = || fs::File::open(&part.0).and_then(|f| unsafe { memmap2::Mmap::map(&f) }).map_err(io);
    let block = sign::v2(key, &map()?, &list, &end(at)?)?;
    let end = end(at + block.len())?;
    f.seek(SeekFrom::Start(at as u64)).and_then(|_| f.write_all(&[&block[..], &list, &end].concat())).and_then(|_| f.sync_all()).map_err(io)?;
    drop(f);
    crate::also("checking what came out");
    let b = map()?;
    let odd = |n: &[u8]| format!("{} didn't come out right, so it's not saved", String::from_utf8_lossy(n));
    let got = apk::entries(&b).filter(|l| l.len() == pieces.len()).ok_or(odd(b"the list of files"))?;
    crate::threads::each(&got.iter().zip(&pieces).collect::<Vec<_>>(), |(e, p)| {
        let start = e.data.as_ptr() as usize - b.as_ptr() as usize;
        let same = e.name == p.name && e.method == p.method as usize && e.crc == p.crc && e.size == p.size && *e.data == *p.data && start % p.round() == 0;
        // this also finds the ones that were broken before
        if same { Piece::old(e).all().map(drop) } else { Err(odd(&p.name)) }
    }).into_iter().collect::<Res<Vec<_>>>()?;
    if b.get(at..at + block.len()) != Some(&block) || b.len() != at + block.len() + list.len() + end.len() {
        return Err(odd(b"the signature"));
    }
    let size = b.len() as u64;
    drop(b);
    there()?;
    fs::rename(&part.0, out).map_err(io)?;
    Ok(size)
}
