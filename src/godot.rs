//! godot's own encryption: aes-256 with one key that's compiled into the engine, and an md5 of the real contents in
//! front of every file. so a key is either right or it isn't, no guessing
use crate::elf::{u32at, u64at};
use aes::cipher::{BlockDecrypt, BlockEncrypt, KeyInit};
use aes::Aes256;
use md5::{Digest, Md5};
use std::collections::HashMap;

/// one encrypted file: what it should hash to, how long it is, and the locked bytes
pub struct Blob<'a> {
    md5: [u8; 16],
    len: usize,
    /// godot 4 has one, godot 3 locks every 16 bytes on their own
    iv: Option<[u8; 16]>,
    data: &'a [u8],
}

const HEAD: usize = 44;

impl<'a> Blob<'a> {
    /// b can go on after the end. head is fine too if whole is how long it really is
    pub fn read(b: &'a [u8], whole: usize) -> Option<(Blob<'a>, usize)> {
        let old = b.starts_with(b"GDEC") && u32at(b, 4) == 1;
        let at = if old { 8 } else if b.starts_with(b"GDEC") { 4 } else { 0 };
        let len = usize::try_from(u64at(b, at + 16)).ok().filter(|n| *n > 0)?;
        let start = at + if old { 24 } else { 40 };
        let end = start.checked_add(len.checked_next_multiple_of(16)?)?;
        let iv = if old { None } else { Some(b.get(at + 24..at + 40)?.try_into().unwrap()) };
        (end <= whole).then_some(())?;
        Some((Blob { md5: b.get(at..at + 16)?.try_into().unwrap(), len, iv, data: b.get(start..end.min(b.len()))? }, end))
    }

    pub fn size(&self) -> usize {
        self.len
    }

    /// back to how it was in the file
    pub fn raw(&self) -> Vec<u8> {
        let head = if self.iv.is_none() { b"GDEC\x01\0\0\0".to_vec() } else { vec![] };
        [&head[..], &self.md5, &(self.len as u64).to_le_bytes(), self.iv.as_ref().map_or(&[][..], |x| x), self.data].concat()
    }

    pub fn open(&self, key: &[u8; 32]) -> Option<Vec<u8>> {
        let aes = Aes256::new(key.into());
        let mut out = self.data.to_vec();
        let mut last = self.iv;
        for (o, i) in out.chunks_exact_mut(16).zip(self.data.chunks_exact(16)) {
            match &mut last {
                Some(x) => {
                    aes.encrypt_block((&mut *x).into());
                    o.iter_mut().zip(x.iter()).for_each(|(o, k)| *o ^= k);
                    x.copy_from_slice(i);
                }
                None => aes.decrypt_block(o.into()),
            }
        }
        out.truncate(self.len);
        (out.len() == self.len && Md5::digest(&out)[..] == self.md5).then_some(out)
    }
}

/// nothing but one encrypted file. the length in there fits exactly, that doesn't happen by accident
pub fn is_blob(head: &[u8], whole: usize) -> bool {
    whole > HEAD && Blob::read(&head[..head.len().min(64)], whole).is_some_and(|x| x.1 == whole)
}

pub struct Entry {
    pub name: String,
    at: usize,
    size: usize,
    md5: [u8; 16],
    pub locked: bool,
}

/// a .pck: a header, a list of files and the files. on phones the files can also sit next to it (sparse)
pub struct Pack<'a> {
    b: &'a [u8],
    files_at: usize,
    list: &'a [u8],
    count: usize,
    pub list_locked: bool,
    pub sparse: bool,
    salt: String,
}

impl<'a> Pack<'a> {
    pub fn read(b: &'a [u8]) -> Option<Pack<'a>> {
        let version = u32at(b, 4);
        // godot 3 can't lock a pack, only the scripts in it. those have their own header
        if !b.starts_with(b"GDPC") || !(1..=4).contains(&version) {
            return None;
        }
        let flags = if version == 1 { 0 } else { u32at(b, 20) };
        let (list_locked, sparse) = (flags & 1 != 0, flags & 4 != 0);
        let files_at = if version == 1 { 0 } else { usize::try_from(u64at(b, 24)).ok()? };
        let (mut list, mut salt) = (if version == 1 { 20 + 64 } else { 32 + 64 }, String::new());
        if version > 2 {
            list = usize::try_from(u64at(b, 32)).ok()?;
            if version == 4 && sparse && list_locked {
                salt = b.get(40..72)?.iter().map(|c| *c as char).collect();
            }
        }
        let count = u32at(b, list) as usize;
        Some(Pack { b, files_at, list: b.get(list.checked_add(4)?..)?, count, list_locked, sparse, salt })
    }

    /// how many of its own files are encrypted
    pub fn locked(&self) -> usize {
        match (self.sparse, self.list_locked) {
            (true, _) => 0,
            (_, true) => self.count,
            _ => self.entries(None).unwrap_or_default().iter().filter(|e| e.locked).count(),
        }
    }

    /// the list of files when that's encrypted itself
    pub fn locked_list(&self) -> Option<Blob<'a>> {
        self.list_locked.then(|| Blob::read(self.list, self.list.len())).flatten().map(|x| x.0)
    }

    pub fn entries(&self, key: Option<&[u8; 32]>) -> Option<Vec<Entry>> {
        let open = if self.list_locked { self.locked_list()?.open(key?)? } else { vec![] };
        let list = if self.list_locked { &open[..] } else { self.list };
        let version = u32at(self.b, 4);
        let (mut at, mut out) = (0usize, vec![]);
        for _ in 0..self.count {
            let n = u32at(list, at) as usize;
            let name = list.get(at + 4..(at + 4).checked_add(n)?)?;
            let name = String::from_utf8_lossy(name).trim_end_matches('\0').trim_start_matches("res://").to_string();
            at += 4 + n;
            let row = list.get(at..at + if version == 1 { 32 } else { 36 })?;
            at += row.len();
            out.push(Entry {
                name,
                at: self.files_at.checked_add(usize::try_from(u64at(row, 0)).ok()?)?,
                size: usize::try_from(u64at(row, 8)).ok()?,
                md5: row[16..32].try_into().unwrap(),
                locked: version > 1 && u32at(row, 32) & 1 != 0,
            });
        }
        Some(out)
    }

    /// where a sparse pack's file is in the apk. with a locked list the names are hashed
    pub fn name_in_apk(&self, e: &Entry) -> String {
        let hash = |s: String| sha2::Sha256::digest(s).iter().map(|b| format!("{b:02x}")).collect::<String>();
        if self.salt.is_empty() { e.name.clone() } else { hash(format!("res://{}{}", e.name, self.salt)) }
    }

    pub fn blob(&self, e: &Entry) -> Option<Blob<'a>> {
        let b = self.b.get(e.at..)?;
        // the size in the list is the unlocked one
        Blob::read(b, b.len()).map(|x| x.0).filter(|x| x.len == e.size)
    }

    /// a file that isn't encrypted, checked against its hash
    pub fn plain(&self, e: &Entry) -> Option<&'a [u8]> {
        let b = self.b.get(e.at..e.at.checked_add(e.size)?)?;
        (Md5::digest(b)[..] == e.md5).then_some(b)
    }
}

/// apk name -> real name, for the files of sparse packs
pub fn real_names(p: &Pack, key: &[u8; 32]) -> HashMap<String, String> {
    p.entries(Some(key)).unwrap_or_default().into_iter().map(|e| (p.name_in_apk(&e), e.name)).collect()
}
