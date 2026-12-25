//! android only installs what's signed. there's a key made on this computer for that, and nothing more to it than android needs:
//! rsa 2048 with sha256, its own certificate, the old signature (v1, files in META-INF) and the newer one (v2, in front of the file list)
use crate::{smali::Res, zip::Piece};
use sha1::Sha1;
use sha2::{Digest, Sha256};
use std::{fs, io::Write, path::Path};

/// big numbers, smallest part first
type Big = Vec<u64>;

fn more(a: &[u64], b: &[u64]) -> std::cmp::Ordering {
    a.iter().rev().cmp(b.iter().rev())
}

/// a - b, true when that went below zero
fn less(a: &mut [u64], b: &[u64]) -> bool {
    let mut borrow = false;
    for (i, x) in a.iter_mut().enumerate() {
        let (y, one) = x.overflowing_sub(b.get(i).copied().unwrap_or(0));
        let (y, two) = y.overflowing_sub(borrow as u64);
        (*x, borrow) = (y, one || two);
    }
    borrow
}

fn times(a: &[u64], b: &[u64]) -> Big {
    let mut out = vec![0; a.len() + b.len()];
    for (i, x) in a.iter().enumerate() {
        let mut carry = 0;
        for (j, y) in b.iter().enumerate() {
            let t = *x as u128 * *y as u128 + out[i + j] as u128 + carry;
            (out[i + j], carry) = (t as u64, t >> 64);
        }
        out[i + b.len()] = carry as u64;
    }
    out
}

/// what's left after dividing by a small one. `a` becomes the result
fn divide(a: &mut [u64], by: u64) -> u64 {
    a.iter_mut().rev().fold(0u64, |left, x| {
        let t = (left as u128) << 64 | *x as u128;
        *x = (t / by as u128) as u64;
        (t % by as u128) as u64
    })
}

fn left(a: &[u64], by: u64) -> u64 {
    divide(&mut a.to_vec(), by)
}

/// a^e mod n, montgomery's way. n has to be odd, a smaller than n
fn pow(a: &[u64], e: &[u64], n: &[u64]) -> Big {
    let k = n.len();
    // -1/n mod 2^64, every round gets twice as many bits right
    let inv = (0..6).fold(1u64, |x, _| x.wrapping_mul(2u64.wrapping_sub(n[0].wrapping_mul(x)))).wrapping_neg();
    let mul = |a: &[u64], b: &[u64]| {
        let mut t = vec![0u64; k + 2];
        for x in a {
            let mut c = 0u128;
            for j in 0..k {
                let v = t[j] as u128 + *x as u128 * b[j] as u128 + c;
                (t[j], c) = (v as u64, v >> 64);
            }
            let v = t[k] as u128 + c;
            (t[k], t[k + 1]) = (v as u64, (v >> 64) as u64);
            let m = t[0].wrapping_mul(inv);
            let mut c = (t[0] as u128 + m as u128 * n[0] as u128) >> 64;
            for j in 1..k {
                let v = t[j] as u128 + m as u128 * n[j] as u128 + c;
                (t[j - 1], c) = (v as u64, v >> 64);
            }
            let v = t[k] as u128 + c;
            (t[k - 1], t[k]) = (v as u64, t[k + 1] + (v >> 64) as u64);
        }
        t.truncate(k + 1);
        if t[k] > 0 || more(&t[..k], n).is_ge() {
            less(&mut t, n);
        }
        t.truncate(k);
        t
    };
    // 2^(128k) mod n, by doubling
    let mut r2 = vec![0u64; k];
    r2[0] = 1;
    for _ in 0..k * 128 {
        let high = r2[k - 1] >> 63;
        (0..k).rev().for_each(|i| r2[i] = r2[i] << 1 | if i > 0 { r2[i - 1] >> 63 } else { 0 });
        if high > 0 || more(&r2, n).is_ge() {
            less(&mut r2, n);
        }
    }
    let mut one = vec![0u64; k];
    one[0] = 1;
    let mut a = a.to_vec();
    a.resize(k, 0);
    let (a, mut out) = (mul(&a, &r2), mul(&one, &r2));
    for i in (0..e.len() * 64).rev() {
        out = mul(&out, &out);
        if e[i / 64] >> (i % 64) & 1 == 1 {
            out = mul(&out, &a);
        }
    }
    mul(&out, &one)
}

fn random(words: usize) -> Res<Big> {
    let mut b = vec![0; words * 8];
    getrandom::fill(&mut b).map_err(|e| format!("this computer gives no random numbers: {e}"))?;
    Ok(b.chunks_exact(8).map(|c| u64::from_le_bytes(c.try_into().unwrap())).collect())
}

/// miller-rabin. n is odd and way bigger than what gets tried
fn is_prime(n: &[u64]) -> Res<bool> {
    if (3..2000).step_by(2).any(|d| left(n, d) == 0) {
        return Ok(false);
    }
    let mut top = n.to_vec();
    top[0] -= 1;
    let twos = (0..n.len() * 64).find(|i| top[i / 64] >> (i % 64) & 1 == 1).unwrap_or(0);
    let mut odd = top.clone();
    (0..twos).for_each(|_| { divide(&mut odd, 2); });
    let mut one = vec![0; n.len()];
    one[0] = 1;
    for _ in 0..16 {
        let mut base = random(n.len())?;
        // smaller than n for sure
        *base.last_mut().unwrap() >>= 1;
        let mut x = pow(&base, &odd, n);
        if x == one || x == top {
            continue;
        }
        if !(1..twos).any(|_| { x = pow(&x, &[2], n); x == top }) {
            return Ok(false);
        }
    }
    Ok(true)
}

const E: u64 = 65537;

pub struct Key {
    p: Big,
    q: Big,
    n: Big,
    d: Big,
}

impl Key {
    fn new() -> Res<Key> {
        let prime = || loop {
            let mut p = random(16)?;
            p[0] |= 1;
            // both high bits, so p * q always has all 2048
            p[15] |= 3 << 62;
            if left(&p, E) != 1 && is_prime(&p)? {
                return Ok::<_, String>(p);
            }
        };
        let (p, mut q) = (prime()?, prime()?);
        while p == q {
            q = prime()?;
        }
        Key::from(p, q).ok_or("making a key went wrong, try again".into())
    }

    fn from(p: Big, q: Big) -> Option<Key> {
        if p.len() != 16 || q.len() != 16 || p == q || [&p, &q].iter().any(|x| x[15] >> 62 != 3 || x[0] & 1 == 0) {
            return None;
        }
        let n = times(&p, &q);
        let less_one = |x: &Big| { let mut x = x.clone(); x[0] -= 1; x };
        let phi = times(&less_one(&p), &less_one(&q));
        // d = (1 + k * phi) / e, with the k that makes it come out even
        let small = left(&phi, E);
        let inverse = (0..16).rev().fold(1u64, |x, i| { let x = x * x % E; if (E - 2) >> i & 1 == 1 { x * small % E } else { x } });
        let mut d = times(&phi, &[(E - inverse) % E]);
        d[0] += 1;
        if small == 0 || divide(&mut d, E) != 0 {
            return None;
        }
        d.truncate(32);
        let k = Key { p, q, n, d };
        // if one of them isn't a prime, this doesn't fit
        k.sign::<Sha256>(b"does it work").is_ok().then_some(k)
    }

    /// the one from last time, or a new one. nobody else on this computer gets to read it
    pub fn ours(dir: &Path) -> Res<Key> {
        let path = dir.join("build-key");
        let odd = |e: std::io::Error| format!("{}: {e}", path.display());
        let load = || match fs::read_to_string(&path) {
            Ok(s) => {
                let big = |s: &str| (s.len() == 256 && s.is_ascii()).then(|| (0..16).rev().map(|i| u64::from_str_radix(&s[i * 16..i * 16 + 16], 16).ok()).collect::<Option<Big>>()).flatten();
                let mut l = s.lines();
                l.next().and_then(big).zip(l.next().and_then(big)).and_then(|(p, q)| Key::from(p, q)).map(Some)
                    .ok_or(format!("{} is broken. delete it and there'll be a new one, but apps signed with the old one can't be updated then", path.display()))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(odd(e)),
        };
        if let Some(k) = load()? {
            return Ok(k);
        }
        crate::also("making a key to sign with, only this once");
        let k = Key::new()?;
        fs::create_dir_all(dir).map_err(odd)?;
        // one of its own for everybody, or they throw away each other's
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let part = dir.join(format!("build-key.{}-{}.part", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        let _ = fs::remove_file(&part);
        let mut o = fs::OpenOptions::new();
        o.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        let hex = |x: &Big| x.iter().rev().map(|x| format!("{x:016x}")).collect::<String>();
        let r = o.open(&part).and_then(|mut f| {
            f.write_all(format!("{}\n{}\nmade by unmeta build, it signs your apps with this. don't give it to anybody\n", hex(&k.p), hex(&k.q)).as_bytes())?;
            f.sync_all()?;
            // two at once: the first one wins, so nobody has a key that's gone right after. not every disk can do that
            match fs::hard_link(&part, &path) {
                Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => fs::rename(&part, &path),
                _ => Ok(()),
            }
        });
        let _ = fs::remove_file(&part);
        r.map_err(odd)?;
        load()?.ok_or(format!("{} is gone again", path.display()))
    }

    /// never hands out one that doesn't fit
    fn sign<H: Hash>(&self, b: &[u8]) -> Res<Vec<u8>> {
        let info = der(0x30, &[&algorithm(H::OID), &der(4, &[&H::hash(b)])]);
        let mut m = vec![0xff; 256 - info.len()];
        (m[0], m[1]) = (0, 1);
        *m.last_mut().unwrap() = 0;
        m.extend(info);
        let m: Big = m.rchunks_exact(8).map(|c| u64::from_be_bytes(c.try_into().unwrap())).collect();
        let s = pow(&m, &self.d, &self.n);
        if pow(&s, &[E], &self.n) != m {
            return Err("the signature came out wrong, so nothing got saved".into());
        }
        Ok(bytes(&s))
    }

    fn public(&self) -> Vec<u8> {
        let rsa = der(0x30, &[&number(&bytes(&self.n)), &number(&[1, 0, 1])]);
        der(0x30, &[&algorithm(RSA), &der(3, &[&[0], &rsa])])
    }

    fn name() -> Vec<u8> {
        der(0x30, &[&der(0x31, &[&der(0x30, &[&der(6, &[&[0x55, 4, 3]]), &der(12, &[b"unmeta"])])])])
    }

    fn serial(&self) -> Vec<u8> {
        number(&[&[1], &Sha256::digest(bytes(&self.n))[..8]].concat())
    }

    /// the same every time, or android would think it's somebody else
    fn certificate(&self) -> Res<Vec<u8>> {
        let how = algorithm(SHA256_RSA);
        let when = der(0x30, &[&der(0x17, &[b"200101000000Z"]), &der(0x18, &[b"21200101000000Z"])]);
        let body = der(0x30, &[&self.serial(), &how, &Self::name(), &when, &Self::name(), &self.public()]);
        Ok(der(0x30, &[&body, &how, &der(3, &[&[0], &self.sign::<Sha256>(&body)?])]))
    }

    /// which key it was, something people can compare
    pub fn id(&self) -> Res<String> {
        Ok(Sha256::digest(self.certificate()?)[..8].iter().map(|b| format!("{b:02x}")).collect())
    }
}

fn bytes(x: &Big) -> Vec<u8> {
    x.iter().rev().flat_map(|x| x.to_be_bytes()).collect()
}

// what these things are called in certificates
const RSA: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 1, 1, 1];
const SHA256_RSA: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 1, 1, 11];
const DATA: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 1, 7, 1];
const SIGNED: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 1, 7, 2];

trait Hash {
    const OID: &'static [u8];
    const NAME: &'static str;
    fn hash(b: &[u8]) -> Vec<u8>;
}
impl Hash for Sha256 {
    const OID: &'static [u8] = &[0x60, 0x86, 0x48, 1, 0x65, 3, 4, 2, 1];
    const NAME: &'static str = "SHA-256";
    fn hash(b: &[u8]) -> Vec<u8> {
        <Sha256 as Digest>::digest(b).to_vec()
    }
}
impl Hash for Sha1 {
    const OID: &'static [u8] = &[0x2b, 14, 3, 2, 26];
    const NAME: &'static str = "SHA1";
    fn hash(b: &[u8]) -> Vec<u8> {
        <Sha1 as Digest>::digest(b).to_vec()
    }
}

/// kind, length, what's in it
fn der(kind: u8, parts: &[&[u8]]) -> Vec<u8> {
    let n: usize = parts.iter().map(|p| p.len()).sum();
    let mut out = vec![kind];
    if n < 128 {
        out.push(n as u8);
    } else {
        let len: Vec<u8> = n.to_be_bytes().into_iter().skip_while(|b| *b == 0).collect();
        out.push(0x80 | len.len() as u8);
        out.extend(len);
    }
    parts.iter().for_each(|p| out.extend_from_slice(p));
    out
}

/// a high first bit would make it negative
fn number(b: &[u8]) -> Vec<u8> {
    der(2, &[if b[0] & 0x80 != 0 { &[0] } else { &[] }, b])
}

fn algorithm(oid: &[u8]) -> Vec<u8> {
    der(0x30, &[&der(6, &[oid]), &[5, 0]])
}

fn base64(b: &[u8]) -> String {
    const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    b.chunks(3).flat_map(|c| {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        (0..4).map(move |i| if i > c.len() { '=' } else { ABC[(n >> (18 - i * 6) & 63) as usize] as char })
    }).collect()
}

/// the old signature: every file's hash in a list, the hash of that list in another one, and that one signed.
/// old = android before 4.3, that only knows sha1
pub fn v1(k: &Key, files: &[(&str, &Piece)], old: bool) -> Res<Vec<(String, Vec<u8>)>> {
    if old { v1_with::<Sha1>(k, files) } else { v1_with::<Sha256>(k, files) }
}

fn v1_with<H: Hash>(k: &Key, files: &[(&str, &Piece)]) -> Res<Vec<(String, Vec<u8>)>> {
    // lines can only be 72 bytes long, the rest goes on the next one behind a space
    let line = |out: &mut Vec<u8>, l: String| {
        let (first, rest) = l.as_bytes().split_at(l.len().min(70));
        out.extend_from_slice(first);
        rest.chunks(69).for_each(|c| { out.extend(b"\r\n "); out.extend_from_slice(c) });
        out.extend(b"\r\n");
    };
    let mut list = vec![];
    line(&mut list, "Manifest-Version: 1.0".into());
    line(&mut list, "Created-By: 1.0 (unmeta)".into());
    list.extend(b"\r\n");
    let mut rows = vec![];
    let hashes = crate::threads::each(files, |(_, p)| p.all().map(|b| H::hash(&b)));
    for ((name, _), hash) in files.iter().zip(hashes) {
        if name.contains(['\r', '\n', '\0']) {
            return Err(format!("{name:?} has a line break in its name, the old kind of signature can't do that"));
        }
        let mut row = vec![];
        line(&mut row, format!("Name: {name}"));
        line(&mut row, format!("{}-Digest: {}", H::NAME, base64(&hash?)));
        row.extend(b"\r\n");
        list.extend(&row);
        rows.push((name, H::hash(&row)));
    }
    let mut sf = vec![];
    line(&mut sf, "Signature-Version: 1.0".into());
    line(&mut sf, "Created-By: 1.0 (unmeta)".into());
    line(&mut sf, format!("{}-Digest-Manifest: {}", H::NAME, base64(&H::hash(&list))));
    // so a newer phone won't believe this one alone
    line(&mut sf, "X-Android-APK-Signed: 2".into());
    sf.extend(b"\r\n");
    for (name, hash) in rows {
        line(&mut sf, format!("Name: {name}"));
        line(&mut sf, format!("{}-Digest: {}", H::NAME, base64(&hash)));
        sf.extend(b"\r\n");
    }
    let how = algorithm(H::OID);
    let who = der(0x30, &[&Key::name(), &k.serial()]);
    let signer = der(0x30, &[&number(&[1]), &who, &how, &algorithm(RSA), &der(4, &[&k.sign::<H>(&sf)?])]);
    let all = der(0x30, &[&number(&[1]), &der(0x31, &[&how]), &der(0x30, &[&der(6, &[DATA])]), &der(0xa0, &[&k.certificate()?]), &der(0x31, &[&signer])]);
    let rsa = der(0x30, &[&der(6, &[SIGNED]), &der(0xa0, &[&all])]);
    Ok(vec![("META-INF/MANIFEST.MF".into(), list), ("META-INF/UNMETA.SF".into(), sf), ("META-INF/UNMETA.RSA".into(), rsa)])
}

fn long(parts: &[&[u8]]) -> Vec<u8> {
    let n: usize = parts.iter().map(|p| p.len()).sum();
    let mut out = (n as u32).to_le_bytes().to_vec();
    parts.iter().for_each(|p| out.extend_from_slice(p));
    out
}

/// the newer signature. files, list, end = the three parts of a zip. what comes back goes between the first two
pub fn v2(k: &Key, files: &[u8], list: &[u8], end: &[u8]) -> Res<Vec<u8>> {
    let pieces: Vec<&[u8]> = [files, list, end].iter().flat_map(|p| p.chunks(1 << 20)).collect();
    let (done, all) = (std::sync::atomic::AtomicUsize::new(0), pieces.len());
    let hashes = crate::threads::each(&pieces, |p| {
        let nth = done.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        crate::also(format_args!("signing it, {nth} of {all} MB"));
        Sha256::new().chain_update([0xa5]).chain_update((p.len() as u32).to_le_bytes()).chain_update(p).finalize()
    });
    let mut h = Sha256::new().chain_update([0x5a]).chain_update((pieces.len() as u32).to_le_bytes());
    hashes.iter().for_each(|x| h.update(x));
    let how = 0x103u32.to_le_bytes();
    let signed = [long(&[&long(&[&how, &long(&[&h.finalize()])])]), long(&[&long(&[&k.certificate()?])]), long(&[])].concat();
    let signature = long(&[&long(&[&how, &long(&[&k.sign::<Sha256>(&signed)?])])]);
    let signer = long(&[&long(&[&signed]), &signature, &long(&[&k.public()])]);
    let value = long(&[&signer]);
    let size = (8 + 4 + value.len() + 8 + 16) as u64;
    Ok([&size.to_le_bytes()[..], &(value.len() as u64 + 4).to_le_bytes(), &0x7109_871au32.to_le_bytes(), &value, &size.to_le_bytes(), b"APK Sig Block 42"].concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        // 3^100 mod a prime with 128 bits, python says so
        let n = [0xffff_ffff_ffff_ff61, u64::MAX];
        assert_eq!(pow(&[3], &[100], &n), [0xd6947d8de0e61e47, 0x673768565b41f775]);
        assert!(is_prime(&n).unwrap());
        assert!(!is_prime(&[0xffff_ffff_ffff_ff63, u64::MAX]).unwrap());
        assert_eq!(base64(b"a"), "YQ==");
        assert_eq!(base64(b"unmeta!"), "dW5tZXRhIQ==");
    }

    /// made once, then always the same one, and nobody else can read it
    #[test]
    fn one_key() {
        let d = std::env::temp_dir().join(format!("unmeta-key-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let ids = crate::threads::each(&[0; 3], |_| Key::ours(&d).unwrap().id().unwrap());
        assert!(ids.iter().all(|i| *i == Key::ours(&d).unwrap().id().unwrap()), "{ids:?}");
        assert_eq!(fs::read_dir(&d).unwrap().count(), 1);
        let f = d.join("build-key");
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&fs::metadata(&f).unwrap().permissions()) & 0o777, 0o600);
        // one digit wrong isn't a prime anymore. that can't end in a signature nobody accepts
        let good = fs::read_to_string(&f).unwrap();
        fs::write(&f, good.replacen(&good[100..101], if &good[100..101] == "0" { "1" } else { "0" }, 1)).unwrap();
        assert!(Key::ours(&d).err().unwrap().contains("is broken"));
        fs::write(&f, "").unwrap();
        assert!(Key::ours(&d).err().unwrap().contains("is broken"));
        fs::remove_dir_all(d).unwrap();
    }
}
