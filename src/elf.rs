//! tiny elf64/arm64 reader: maps the lib, fixes relocs, lists funcs
use std::collections::HashMap;

pub fn u32at(b: &[u8], o: usize) -> u32 {
    b.get(o..).and_then(|b| b.get(..4)).map_or(0, |s| u32::from_le_bytes(s.try_into().unwrap()))
}
pub fn u64at(b: &[u8], o: usize) -> u64 {
    b.get(o..).and_then(|b| b.get(..8)).map_or(0, |s| u64::from_le_bytes(s.try_into().unwrap()))
}
fn u16at(b: &[u8], o: usize) -> u16 {
    b.get(o..).and_then(|b| b.get(..2)).map_or(0, |s| u16::from_le_bytes(s.try_into().unwrap()))
}

/// fake import stubs sit here, 16 bytes each
pub const IMPORT_BASE: u64 = 0x7000_0000_0000;

/// map base. not 0 so null derefs still fault like on a phone
pub const LOAD_BASE: u64 = 0x5000_0000_0000;

pub struct Elf {
    /// flat image, index = vaddr
    pub image: Vec<u8>,
    /// (start, end) per func, sorted
    pub funcs: Vec<(u64, u64)>,
    /// import names, index = stub slot
    pub imports: Vec<String>,
    /// constructors, run before anything else on a phone
    pub init: Vec<u64>,
    /// (start, end) of the parts with code in them
    pub exec: Vec<(u64, u64)>,
    /// same for the parts it can write to
    pub write: Vec<(u64, u64)>,
    /// dynamic tables and areas made read-only after relocation
    pub linker: Vec<(u64, u64)>,
    /// one or more, the game is always first
    pub libs: Vec<Lib>,
}

/// where a lib sits in the image and what it lets others use
pub struct Lib {
    pub name: String,
    pub exports: HashMap<String, u64>,
    /// (start, end) in the image
    pub spot: (u64, u64),
}

/// a lib that's laid out like in memory, but not connected to anything yet
struct Part {
    image: Vec<u8>,
    ph: Vec<(u32, u32, u64, u64, u64, u64)>,
    exec: Vec<(u64, u64)>,
    write: Vec<(u64, u64)>,
    dy: HashMap<u64, u64>,
}

/// where, type + symbol, addend
type Reloc = (u64, u64, u64);

const RELATIVE: u64 = 1027;
const PT_LOAD: u32 = 1;
const PT_DYNAMIC: u32 = 2;
const PT_GNU_RELRO: u32 = 0x6474_e552;
const PT_EH_FRAME: u32 = 0x6474_e550;

impl Part {
    fn read(b: &[u8]) -> Result<Part, String> {
        if b.get(..6) != Some(b"\x7fELF\x02\x01") {
            return Err("not a little endian 64 bit ELF".into());
        }
        if u16at(b, 18) != 183 {
            return Err("not arm64, use the lib/arm64-v8a one".into());
        }
        let (phoff, phsz, phn) = (u64at(b, 32) as usize, u16at(b, 54) as usize, u16at(b, 56) as usize);
        let ph: Vec<_> = (0..phn)
            .map(|i| {
                let p = phoff.saturating_add(i * phsz);
                let at = |o| p.saturating_add(o);
                (u32at(b, p), u32at(b, at(4)), u64at(b, at(8)), u64at(b, at(16)), u64at(b, at(32)), u64at(b, at(40)))
            })
            .collect();
        let top = ph.iter().filter(|p| p.0 == PT_LOAD).map(|p| p.3.saturating_add(p.5)).max().ok_or("no segments")?;
        if top > 1 << 30 {
            return Err("library claims to be over 1GB".into());
        }
        let mut image = vec![0u8; ((top + 0xfff) & !0xfff) as usize];
        let (mut exec, mut write) = (vec![], vec![]);
        for &(t, flags, off, va, fsz, msz) in &ph {
            if t != PT_LOAD {
                continue;
            }
            let src = b.get(off as usize..off.saturating_add(fsz) as usize).ok_or("segment runs past the file")?;
            image.get_mut(va as usize..va.saturating_add(fsz) as usize).ok_or("bad segment")?.copy_from_slice(src);
            if flags & 1 != 0 {
                exec.push((va, va + msz));
            }
            if flags & 2 != 0 {
                write.push((va, va + msz));
            }
        }

        let mut dy: HashMap<u64, u64> = HashMap::new();
        if let Some(d) = ph.iter().find(|p| p.0 == PT_DYNAMIC) {
            for o in (d.3 as usize..image.len()).step_by(16) {
                let (tag, val) = (u64at(&image, o), u64at(&image, o + 8));
                if tag == 0 {
                    break;
                }
                dy.insert(tag, val);
            }
        }
        Ok(Part { image, ph, exec, write, dy })
    }

    fn tag(&self, t: u64) -> usize {
        self.dy.get(&t).copied().unwrap_or(0) as usize
    }

    /// how many symbols there are. nothing just says it, but the hash table everybody has gives it away
    fn symbols(&self) -> usize {
        let b = &self.image;
        let most = b.len() / 24;
        let old = self.tag(4);
        if old != 0 {
            return (u32at(b, old.saturating_add(4)) as usize).min(most);
        }
        let at = self.tag(0x6fff_fef5);
        if at == 0 {
            return 0;
        }
        let word = |i: usize| u32at(b, at.saturating_add(i.saturating_mul(4))) as usize;
        let (buckets, first, bloom) = (word(0).min(most), word(1), word(2));
        let chains = bloom.saturating_mul(2).saturating_add(4 + buckets);
        let mut last = (0..buckets).map(|i| word(bloom.saturating_mul(2).saturating_add(4 + i))).max().unwrap_or(0);
        if last < first {
            return first.min(most);
        }
        // a chain ends at an odd one
        while last < most && word(chains.saturating_add(last - first)) & 1 == 0 {
            last += 1;
        }
        (last + 1).min(most)
    }

    /// name -> address in the big image, for everything others can use
    fn exports(&self, base: u64) -> HashMap<String, u64> {
        let (b, strtab, symtab) = (&self.image, self.tag(5), self.tag(6));
        (1..self.symbols()).filter_map(|i| {
            let s = symtab.checked_add(i * 24)?;
            // 0 = it's from somewhere else, local ones are nobody's business
            if u16at(b, s.checked_add(6)?) == 0 || b.get(s + 4)? >> 4 == 0 {
                return None;
            }
            Some((cstr(b, strtab.checked_add(u32at(b, s) as usize)?), base.wrapping_add(u64at(b, s + 8))))
        }).collect()
    }
}

impl Elf {
    pub fn load(b: &[u8]) -> Result<Elf, String> {
        Self::link(&[("libil2cpp.so", b)])
    }

    /// several libs that use each other, one behind the other in the same image. only the first one has to be fine
    pub fn link(files: &[(&str, &[u8])]) -> Result<Elf, String> {
        let mut out = Elf { image: vec![], funcs: vec![], imports: vec![], init: vec![], exec: vec![], write: vec![], linker: vec![], libs: vec![] };
        let (mut parts, mut end) = (vec![], 0u64);
        for (i, (name, b)) in files.iter().enumerate() {
            let p = match Part::read(b) {
                Err(e) if i == 0 => return Err(e),
                Err(_) => continue,
                Ok(p) if end + p.image.len() as u64 > 1 << 30 => {
                    drop(p);
                    continue;
                }
                Ok(p) => p,
            };
            out.libs.push(Lib { name: name.to_string(), exports: p.exports(end), spot: (end, end + p.image.len() as u64) });
            let base = end;
            // some libs count on 64 KB steps
            end = (end + p.image.len() as u64 + 0xffff) & !0xffff;
            parts.push((base, p));
        }
        let mut slot = HashMap::new();
        for (base, p) in parts {
            out.join(p, base, &mut slot)?;
        }
        // the others are loaded before anything runs, and that's when they change things in the game
        out.init.reverse();
        out.funcs.sort_unstable();
        Ok(out)
    }

    fn join(&mut self, p: Part, base: u64, slot: &mut HashMap<String, u64>) -> Result<(), String> {
        let load = LOAD_BASE + base;
        let Part { mut image, ph, exec, write, dy } = p;
        let g = |t: u64| dy.get(&t).copied().unwrap_or(0) as usize;
        let (strtab, symtab) = (g(5), g(6));
        let mut relocs: Vec<Reloc> = vec![];
        for (tab, size) in [(g(7), g(8)), (g(23), g(2))] {
            for r in (tab..tab.saturating_add(size).min(image.len())).step_by(24) {
                relocs.push((u64at(&image, r), u64at(&image, r + 8), u64at(&image, r + 16)));
            }
        }
        // same thing but packed smaller, newer ndks do this
        let part = |at: usize, size: usize| image.get(at..at.saturating_add(size)).unwrap_or(&[]);
        for (at, size) in [(36, 35), (0x6fff_e000, 0x6fff_e001)] {
            for at in relr(part(g(at), g(size))) {
                relocs.push((at, RELATIVE, u64at(&image, at as usize)));
            }
        }
        relocs.extend(android_packed(part(g(0x6000_0011), g(0x6000_0012)))?);
        for (at, info, add) in relocs {
            let at = at as usize;
            let val = match info & 0xffff_ffff {
                RELATIVE => load.wrapping_add(add), // relative
                257 | 1025 | 1026 => {
                    let s = symtab.saturating_add((info >> 32) as usize * 24);
                    let value = u64at(&image, s.saturating_add(8));
                    if u16at(&image, s.saturating_add(6)) != 0 {
                        load.wrapping_add(value).wrapping_add(add)
                    } else {
                        let n = strtab.saturating_add(u32at(&image, s) as usize);
                        let name = cstr(&image, n);
                        match self.libs.iter().find_map(|l| l.exports.get(&name)) {
                            Some(at) => LOAD_BASE.wrapping_add(*at).wrapping_add(add),
                            None => IMPORT_BASE + 16 * *slot.entry(name.clone()).or_insert_with(|| {
                                self.imports.push(name);
                                self.imports.len() as u64 - 1
                            }),
                        }
                    }
                }
                _ => continue,
            };
            if let Some(d) = image.get_mut(at..at.saturating_add(8)) {
                d.copy_from_slice(&val.to_le_bytes());
            }
        }

        // already relocated, so these are real addresses
        let (at, size) = (g(25), g(27));
        let mut init: Vec<u64> = (at..at.saturating_add(size).min(image.len())).step_by(8).map(|o| u64at(&image, o)).collect();
        if g(12) != 0 {
            init.insert(0, load.wrapping_add(g(12) as u64));
        }
        init.retain(|a| exec.iter().any(|x| (x.0..x.1).contains(&a.wrapping_sub(load))));

        let mut starts: Vec<u64> = vec![];
        if let Some(e) = ph.iter().find(|p| p.0 == PT_EH_FRAME) {
            let h = e.3 as usize;
            // v1 + udata4 count + datarel|sdata4 table, what lld/gold/bfd emit
            let table = image.get(h..).unwrap_or(&[]);
            if table.first() == Some(&1) && table.get(2..4) == Some(&[0x03, 0x3b]) {
                // the count can lie, the space it has can't
                for i in 0..(u32at(table, 8) as usize).min(table.len() / 8) {
                    let rel = u32at(table, 12 + i * 8) as i32 as i64;
                    starts.push(e.3.wrapping_add_signed(rel));
                }
            }
        }
        // no unwind info? treat every bl target as a func start
        if starts.is_empty() {
            for &(s, e) in &exec {
                for pc in (s..e.saturating_sub(3)).step_by(4) {
                    if let Some(t) = bl_target(u32at(&image, pc as usize), pc) {
                        if t >= s && t < e {
                            starts.push(t);
                        }
                    }
                }
            }
        }
        starts.sort_unstable();
        starts.dedup();
        let end = exec.iter().map(|x| x.1).max().unwrap_or(0);
        starts.retain(|s| *s < end);
        self.funcs.extend((0..starts.len()).map(|i| (base + starts[i], base + *starts.get(i + 1).unwrap_or(&end))));
        // backwards, link turns the whole list around
        self.init.extend(init.into_iter().rev());
        self.exec.extend(exec.iter().map(|x| (base + x.0, base + x.1)));
        self.write.extend(write.iter().map(|x| (base + x.0, base + x.1)));
        for &(kind, _, _, va, _, size) in &ph {
            if matches!(kind, PT_DYNAMIC | PT_GNU_RELRO) && size != 0 && va < image.len() as u64 {
                self.linker.push((base + va, base + va.saturating_add(size).min(image.len() as u64)));
            }
        }
        self.image.resize(base as usize, 0);
        self.image.append(&mut image);
        Ok(())
    }
}

/// even word = an address, odd word = bitmap of the 63 slots after it
fn relr(b: &[u8]) -> Vec<u64> {
    let (mut out, mut at) = (vec![], 0u64);
    for w in b.chunks_exact(8).map(|c| u64at(c, 0)) {
        if w & 1 == 0 {
            out.push(w);
            at = w.wrapping_add(8);
        } else {
            out.extend((0..63).filter(|i| w >> (i + 1) & 1 == 1).map(|i| at.wrapping_add(i * 8)));
            at = at.wrapping_add(63 * 8);
        }
    }
    out
}

/// android's "APS2" format: groups of relocs as sleb128 deltas
fn android_packed(b: &[u8]) -> Result<Vec<Reloc>, String> {
    let Some(b) = b.strip_prefix(b"APS2") else { return Ok(vec![]) };
    let mut p = 0;
    let mut next = || -> Result<u64, String> {
        let (mut v, mut shift) = (0u64, 0);
        loop {
            let c = *b.get(p).filter(|_| shift < 64).ok_or("packed relocs are cut off")?;
            p += 1;
            v |= ((c & 0x7f) as u64) << shift;
            shift += 7;
            if c & 0x80 == 0 {
                return Ok(if c & 0x40 != 0 && shift < 64 { v | !0 << shift } else { v });
            }
        }
    };
    let (total, mut at) = (next()?, next()?);
    if total > 1 << 27 {
        return Err("packed reloc count makes no sense".into());
    }
    let (mut info, mut add, mut out) = (0, 0u64, vec![]);
    while (out.len() as u64) < total {
        let (n, flags) = (next()?, next()?);
        if n == 0 || n > total - out.len() as u64 {
            return Err("packed reloc group makes no sense".into());
        }
        let (same_info, same_delta, same_add, has_add) = (flags & 1 != 0, flags & 2 != 0, flags & 4 != 0, flags & 8 != 0);
        let delta = if same_delta { next()? } else { 0 };
        if same_info {
            info = next()?;
        }
        if !has_add {
            add = 0;
        } else if same_add {
            add = add.wrapping_add(next()?);
        }
        for _ in 0..n {
            at = at.wrapping_add(if same_delta { delta } else { next()? });
            if !same_info {
                info = next()?;
            }
            if has_add && !same_add {
                add = add.wrapping_add(next()?);
            }
            out.push((at, info, add));
        }
    }
    Ok(out)
}

pub fn cstr(b: &[u8], o: usize) -> String {
    b.get(o..).unwrap_or(&[]).iter().take(512).take_while(|c| **c != 0).map(|c| *c as char).collect()
}

pub fn bl_target(i: u32, pc: u64) -> Option<u64> {
    (i >> 26 == 0x25).then(|| (pc as i64 + (((i << 6) as i32 >> 6) as i64) * 4) as u64)
}
