//! ciphers normal apps use on their own files: aes, des, 3des, rc4, xor. every key gets one quick look first, a full try
//! only when that doesn't rule it out
use crate::proof::{proven, starts_ok};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use aes::cipher::{generic_array::GenericArray, BlockDecrypt, BlockEncrypt, KeyInit};

/// a key fit, but there was no proof for how the file starts
pub static NO_START: AtomicBool = AtomicBool::new(false);

/// a key that's ready to use
pub enum Block {
    A16(Box<aes::Aes128>),
    A24(Box<aes::Aes192>),
    A32(Box<aes::Aes256>),
    Des(Box<des::Des>),
    Des3(Box<des::TdesEde3>),
}

impl Block {
    /// a 24 byte key can be aes or 3des
    fn all(key: &[u8]) -> Vec<Block> {
        let k = GenericArray::from_slice;
        match key.len() {
            8 => vec![Block::Des(Box::new(des::Des::new(k(key))))],
            16 => vec![Block::A16(Box::new(aes::Aes128::new(GenericArray::from_slice(key))))],
            24 => vec![Block::A24(Box::new(aes::Aes192::new(GenericArray::from_slice(key)))), Block::Des3(Box::new(des::TdesEde3::new(GenericArray::from_slice(key))))],
            32 => vec![Block::A32(Box::new(aes::Aes256::new(GenericArray::from_slice(key))))],
            _ => vec![],
        }
    }

    fn size(&self) -> usize {
        if matches!(self, Block::Des(_) | Block::Des3(_)) { 8 } else { 16 }
    }

    fn name(&self) -> &'static str {
        match self {
            Block::A16(_) => "aes-128",
            Block::A24(_) => "aes-192",
            Block::A32(_) => "aes-256",
            Block::Des(_) => "des",
            Block::Des3(_) => "3des",
        }
    }

    /// one block, in place
    fn decrypt(&self, b: &mut [u8]) {
        match self {
            Block::A16(c) => c.decrypt_block(GenericArray::from_mut_slice(b)),
            Block::A24(c) => c.decrypt_block(GenericArray::from_mut_slice(b)),
            Block::A32(c) => c.decrypt_block(GenericArray::from_mut_slice(b)),
            Block::Des(c) => c.decrypt_block(GenericArray::from_mut_slice(b)),
            Block::Des3(c) => c.decrypt_block(GenericArray::from_mut_slice(b)),
        }
    }

    fn encrypt(&self, b: &mut [u8]) {
        match self {
            Block::A16(c) => c.encrypt_block(GenericArray::from_mut_slice(b)),
            Block::A24(c) => c.encrypt_block(GenericArray::from_mut_slice(b)),
            Block::A32(c) => c.encrypt_block(GenericArray::from_mut_slice(b)),
            Block::Des(c) => c.encrypt_block(GenericArray::from_mut_slice(b)),
            Block::Des3(c) => c.encrypt_block(GenericArray::from_mut_slice(b)),
        }
    }
}

/// more start values than this times every key takes forever
const MANY_IVS: usize = 2000;

/// what cbc and ctr start with
#[derive(Clone, PartialEq, Debug)]
pub enum Iv {
    /// first block of the file
    Front,
    Is(Vec<u8>),
}

#[derive(Clone, PartialEq, Debug)]
pub enum Mode {
    Ecb,
    Cbc(Iv),
    Ctr(Iv),
    /// 12 bytes nonce in front, 16 bytes tag at the end. what android tells everybody to use
    Gcm,
    Rc4,
    Xor,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Cipher {
    pub mode: Mode,
    pub key: Vec<u8>,
    /// a 24 byte key can be both
    pub des: bool,
}

fn xor(b: &mut [u8], with: &[u8]) {
    b.iter_mut().zip(with).for_each(|(x, y)| *x ^= y);
}

/// 1 to 16 bytes that all say how many there are
fn pad(b: &[u8], block: usize) -> Option<usize> {
    let n = *b.last()? as usize;
    ((1..=block).contains(&n) && b.len() >= n && b[b.len() - n..].iter().all(|x| *x as usize == n)).then_some(n)
}

fn rc4(b: &[u8], key: &[u8]) -> Vec<u8> {
    let mut s: [u8; 256] = std::array::from_fn(|i| i as u8);
    let mut j = 0u8;
    for i in 0..256 {
        j = j.wrapping_add(s[i]).wrapping_add(key[i % key.len()]);
        s.swap(i, j as usize);
    }
    let (mut i, mut j) = (0u8, 0u8);
    b.iter().map(|c| {
        i = i.wrapping_add(1);
        j = j.wrapping_add(s[i as usize]);
        s.swap(i as usize, j as usize);
        c ^ s[s[i as usize].wrapping_add(s[j as usize]) as usize]
    }).collect()
}

/// a whole number of blocks, and more than one so there's something to check
fn blocks(b: &[u8], size: usize) -> bool {
    b.len() >= size * 2 && b.len().is_multiple_of(size)
}

/// makes the key stream from a counter that starts at iv. both ways are the same
fn ctr(c: &Block, b: &[u8], iv: &[u8]) -> Option<Vec<u8>> {
    let mut at = u128::from_be_bytes(iv.try_into().ok()?);
    let mut out = b.to_vec();
    for part in out.chunks_mut(16) {
        let mut x = at.to_be_bytes();
        c.encrypt(&mut x);
        xor(part, &x);
        at = at.wrapping_add(1);
    }
    Some(out)
}

fn gcm(c: &Block, b: &[u8]) -> Option<Vec<u8>> {
    let (nonce, rest) = b.split_at_checked(12)?;
    let (body, tag) = rest.split_at_checked(rest.len().checked_sub(16)?)?;
    let stream = |i: u32| {
        let mut x = [nonce, &i.to_be_bytes()].concat();
        c.encrypt(&mut x);
        x
    };
    let mut h = [0u8; 16];
    c.encrypt(&mut h);
    let h = u128::from_be_bytes(h);
    let mut y = 0u128;
    let lengths = ((body.len() as u128) * 8).to_be_bytes();
    for part in body.chunks(16).chain([&lengths[..]]) {
        let mut x = [0u8; 16];
        x[..part.len()].copy_from_slice(part);
        y ^= u128::from_be_bytes(x);
        let (mut z, mut v) = (0u128, h);
        for k in (0..128).rev() {
            z ^= v & 0u128.wrapping_sub(y >> k & 1);
            v = v >> 1 ^ (0xe1u128 << 120 & 0u128.wrapping_sub(v & 1));
        }
        y = z;
    }
    let mut want = stream(1);
    xor(&mut want, &y.to_be_bytes());
    if want != tag {
        return None;
    }
    let mut out = body.to_vec();
    for (i, part) in out.chunks_mut(16).enumerate() {
        xor(part, &stream((i as u32).wrapping_add(2)));
    }
    Some(out)
}

/// the start and the end of a locked file, that's all a quick look needs
pub struct Sample<'a> {
    pub name: &'a str,
    pub b: &'a [u8],
}

impl Sample<'_> {
    /// tries one key in every way it could be used. ivs = everything in the app that could be a start value
    pub fn try_sized(&self, key: &[u8], ivs: &[Vec<u8>]) -> Option<Cipher> {
        let b = self.b;
        for c in Block::all(key) {
            let n = c.size();
            let made = |mode| Cipher { mode, key: key.to_vec(), des: n == 8 };
            let works = |mode| Some(made(mode)).filter(|m| m.open(self.name, b).is_some());
            if blocks(b, n) {
                // both ends, one of them has to look right. the last block is the same for every iv
                let (mut first, mut last) = (b[..n].to_vec(), b[b.len() - n..].to_vec());
                c.decrypt(&mut last);
                c.decrypt(&mut first);
                if pad(&last, n).is_some() || starts_ok(&first) {
                    if let Some(k) = works(Mode::Ecb) {
                        return Some(k);
                    }
                }
                xor(&mut last, &b[b.len() - n * 2..]);
                if pad(&last, n).is_some() {
                    if let Some(k) = works(Mode::Cbc(Iv::Front)) {
                        return Some(k);
                    }
                    let fit = ivs.iter().filter(|iv| iv.len() == n).filter(|iv| {
                        let mut x = first.clone();
                        xor(&mut x, iv);
                        starts_ok(&x)
                    });
                    // two that both look fine = no way to know which one it is
                    let mut good = fit.filter_map(|iv| works(Mode::Cbc(Iv::Is(iv.clone()))));
                    if let Some(k) = good.next() {
                        return good.next().is_none().then_some(k);
                    }
                }
            }
            if n == 16 && b.len() > 28 {
                let mut x = [&b[..12], &[0, 0, 0, 2]].concat();
                c.encrypt(&mut x);
                xor(&mut x, &b[12..b.len() - 16]);
                if starts_ok(&x[..(b.len() - 28).min(16)]) {
                    if let Some(k) = works(Mode::Gcm) {
                        return Some(k);
                    }
                }
            }
            // no padding here to rule keys out with, so every start value costs a try. in a big app only the usual ones
            if n == 16 && b.len() > 32 {
                let fits = |iv: &[u8], b: &[u8]| ctr(&c, &b[..16], iv).is_some_and(|x| starts_ok(&x));
                if fits(&b[..16], &b[16..]) {
                    if let Some(k) = works(Mode::Ctr(Iv::Front)) {
                        return Some(k);
                    }
                }
                let few = if ivs.len() > MANY_IVS { &ivs[..1] } else { ivs };
                for iv in few.iter().map(|iv| &iv[..]).chain([&key[..16]]).filter(|iv| iv.len() == 16 && fits(iv, b)) {
                    if let Some(k) = works(Mode::Ctr(Iv::Is(iv.to_vec()))) {
                        return Some(k);
                    }
                }
            }
        }
        None
    }

    /// ciphers that take a key of any length
    pub fn try_raw(&self, key: &[u8]) -> Option<Cipher> {
        let front = &self.b[..self.b.len().min(32)];
        [Mode::Rc4, Mode::Xor].into_iter().map(|mode| Cipher { mode, key: key.to_vec(), des: false }).find(|c| {
            c.stream(front).is_some_and(|x| starts_ok(&x)) && c.open(self.name, self.b).is_some()
        })
    }
}

impl Cipher {
    fn stream(&self, b: &[u8]) -> Option<Vec<u8>> {
        match self.mode {
            _ if self.key.is_empty() => None,
            Mode::Rc4 => Some(rc4(b, &self.key)),
            Mode::Xor => Some(b.iter().zip(self.key.iter().cycle()).map(|(x, y)| x ^ y).collect()),
            _ => None,
        }
    }

    /// only gives something back when it's proven right
    pub fn open(&self, name: &str, b: &[u8]) -> Option<Vec<u8>> {
        if matches!(self.mode, Mode::Rc4 | Mode::Xor) {
            // wrong xor keys that are close to the right one give text that's close to right
            return self.stream(b).filter(|x| proven(name, x, self.mode == Mode::Xor));
        }
        let c = Block::all(&self.key).into_iter().find(|c| (c.size() == 8) == self.des)?;
        let n = c.size();
        if self.mode == Mode::Gcm {
            return gcm(&c, b); // the tag is all the proof anybody needs
        }
        if let Mode::Ctr(iv) = &self.mode {
            let (iv, b) = match iv {
                Iv::Front => b.split_at_checked(16)?,
                Iv::Is(iv) => (&iv[..], b),
            };
            // any other start value gives noise from start to end, so it's like a wrong key
            return ctr(&c, b, iv).filter(|x| proven(name, x, false));
        }
        if !blocks(b, n) {
            return None;
        }
        let mut out = b.to_vec();
        out.chunks_mut(n).for_each(|x| c.decrypt(x));
        if let Mode::Cbc(iv) = &self.mode {
            xor(&mut out[n..], b);
            match iv {
                Iv::Front => drop(out.drain(..n)),
                Iv::Is(iv) => xor(&mut out, iv),
            }
        }
        // some don't do padding, then it's zeros or nothing
        // with the wrong iv only the first block is off, or missing when it's not really in front. so being text proves nothing
        let strict = matches!(self.mode, Mode::Cbc(_));
        if let Some(p) = pad(&out, n) {
            let cut = &out[..out.len() - p];
            if proven(name, cut, strict) {
                return Some(cut.to_vec());
            }
            if strict && proven(name, cut, false) {
                NO_START.store(true, Relaxed);
            }
        }
        let text = out.len() - out.iter().rev().take(n).take_while(|x| **x == 0).count();
        [out.len(), text].into_iter().find(|n| proven(name, &out[..*n], true)).map(|n| out[..n].to_vec())
    }

    pub fn name(&self) -> String {
        let nice = |b: &[u8]| match b.iter().all(|c| (32..127).contains(c)) {
            true => format!("\"{}\"", String::from_utf8_lossy(b)),
            false => b.iter().map(|x| format!("{x:02x}")).collect(),
        };
        let what = Block::all(&self.key).into_iter().find(|c| (c.size() == 8) == self.des).map_or("", |c| c.name());
        let key = nice(&self.key);
        match &self.mode {
            Mode::Ecb => format!("{what} ecb, key {key}"),
            Mode::Cbc(Iv::Front) => format!("{what} cbc, key {key}, iv in front of the file"),
            Mode::Cbc(Iv::Is(iv)) => format!("{what} cbc, key {key}, iv {}", nice(iv)),
            Mode::Ctr(Iv::Front) => format!("{what} ctr, key {key}, iv in front of the file"),
            Mode::Ctr(Iv::Is(iv)) => format!("{what} ctr, key {key}, iv {}", nice(iv)),
            Mode::Gcm => format!("{what} gcm, key {key}"),
            Mode::Rc4 => format!("rc4, key {key}"),
            Mode::Xor => format!("xor, key {key}"),
        }
    }
}
