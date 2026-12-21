//! places every metadata section when the header lies, then writes a clean one
//!
//! protectors shuffle the header slots and fake the offsets, but the real sizes still have to be in
//! there somewhere. sections are back to back in a fixed order, so: try each size from the header and
//! keep it only if the bytes there actually look like that section.
use crate::elf::u32at;

pub const MAGIC: u32 = 0xFAB1_1BAF;

struct Sec {
    name: &'static str,
    stride: usize,
}

fn table(ver: u32) -> Vec<Sec> {
    let m = if ver >= 31 { 36 } else { 32 };
    [
        ("stringLiteral", 8), ("stringLiteralData", 1), ("string", 1), ("events", 24), ("properties", 20),
        ("methods", m), ("parameterDefaultValues", 12), ("fieldDefaultValues", 12), ("defaultValueData", 1),
        ("fieldMarshaledSizes", 12), ("parameters", 12), ("fields", 12), ("genericParameters", 16),
        ("genericParameterConstraints", 4), ("genericContainers", 16), ("nestedTypes", 4), ("interfaces", 4),
        ("vtableMethods", 4), ("interfaceOffsets", 8), ("typeDefinitions", 88), ("images", 40), ("assemblies", 64),
        ("fieldRefs", 8), ("referencedAssemblies", 4), ("attributeData", 1), ("attributeDataRange", 8),
        ("unresolvedCallTypes", 4), ("unresolvedCallRanges", 8), ("windowsRuntimeTypeNames", 8),
        ("windowsRuntimeStrings", 1), ("exportedTypeDefinitions", 4),
    ]
    .into_iter()
    .map(|(name, stride)| Sec { name, stride })
    .collect()
}

/// ~400 sampled rows, or all of them when `all`
fn rows(n: usize, all: bool) -> impl Iterator<Item = usize> {
    let step = if all { 1 } else { (n / 400).max(1) };
    (0..n).step_by(step)
}

fn check(name: &str, b: &[u8], stride: usize, all: bool) -> bool {
    let n = b.len() / stride;
    let f = |r: usize, o: usize| u32at(b, r * stride + o);
    let tok = |o: usize, t: u32| rows(n, all).all(|r| f(r, o) >> 24 == t);
    let rising = |o: usize| rows(n, all).zip(rows(n, all).skip(1)).all(|(a, c)| f(a, o) <= f(c, o));
    match name {
        "stringLiteral" => f(0, 4) == 0 && rising(4) && (1..n.min(400)).all(|r| f(r, 4) == f(r - 1, 4).wrapping_add(f(r - 1, 0))),
        "string" => {
            let s = &b[..b.len().min(4096)];
            s.iter().filter(|c| **c == 0 || (32..127).contains(*c)).count() * 10 > s.len() * 9 && s.contains(&0)
        }
        "events" => tok(20, 0x14),
        "properties" => tok(16, 0x17),
        "methods" => tok(stride - 12, 0x06),
        "parameters" => tok(4, 0x08),
        "fields" => tok(8, 0x04),
        "typeDefinitions" => tok(84, 0x02),
        "images" => tok(28, 0) || rows(n, all).all(|r| f(r, 28) <= 1),
        "assemblies" => tok(4, 0x20),
        "parameterDefaultValues" | "fieldDefaultValues" | "fieldMarshaledSizes" => rising(0) && rows(n, all).all(|r| f(r, 0) < 1 << 24),
        "genericParameters" => rows(n, all).all(|r| f(r, 0) < 1 << 24 && f(r, 12) & 0xffff < 64),
        "genericContainers" => rows(n, all).all(|r| f(r, 8) <= 1 && (1..64).contains(&f(r, 4))) && rising(12),
        "genericParameterConstraints" | "nestedTypes" | "interfaces" | "referencedAssemblies" | "unresolvedCallTypes" => {
            rows(n, all).all(|r| f(r, 0) < 1 << 24)
        }
        "interfaceOffsets" => rows(n, all).all(|r| f(r, 0) < 1 << 24 && f(r, 4) < 1 << 16),
        "fieldRefs" => rows(n, all).all(|r| f(r, 0) < 1 << 24 && f(r, 4) < 1 << 16),
        "attributeDataRange" => rising(4) && rows(n, all).all(|r| matches!(f(r, 0) >> 24, 0 | 1 | 2 | 4 | 6 | 8 | 0x14 | 0x17 | 0x20)),
        "unresolvedCallRanges" => f(0, 0) == 0 && rising(0) && rows(n, all).all(|r| f(r, 4) < 256),
        _ => true,
    }
}

/// each assembly stores its ref count, so the total is exact
fn refs_wanted(assemblies: &[u8]) -> usize {
    assemblies.chunks_exact(64).map(|r| u32at(r, 12) as i32).filter(|c| *c > 0).map(|c| c as usize).sum()
}
/// last literal ends where the literal data ends (± alignment)
fn literals_match(literals: &[u8], data: usize) -> bool {
    let n = literals.len();
    let want = if n < 8 { 0 } else { u32at(literals, n - 8) as usize + u32at(literals, n - 4) as usize };
    want <= data && data - want < 4
}
fn exports_wanted(images: &[u8]) -> usize {
    images.chunks_exact(40).map(|r| u32at(r, 20) as i32).filter(|c| *c > 0).map(|c| c as usize).sum()
}
/// images own ranges of attribute rows, +1 extra row marks the end
fn ranges_match(ranges: &[u8], images: &[u8], data: usize) -> bool {
    let want = images.chunks_exact(40).map(|r| u32at(r, 32) as i32 as i64 + u32at(r, 36) as i64).max().unwrap_or(0) + 1;
    let last = ranges.len().checked_sub(4).map_or(usize::MAX, |o| u32at(ranges, o) as usize);
    ranges.len() as i64 / 8 == want && last <= data && data - last < 4
}
fn calls_match(ranges: &[u8], types: usize) -> bool {
    let n = ranges.len();
    if n == 0 {
        return types == 0;
    }
    (u32at(ranges, n - 8) as usize + u32at(ranges, n - 4) as usize) * 4 == types
}

/// sections a type owns a range of: name, start offset, count offset in the type row
const OWNED: [(&str, usize, usize); 8] = [
    ("fields", 32, 68), ("methods", 36, 64), ("events", 40, 70), ("properties", 44, 66), ("nestedTypes", 48, 72),
    ("interfaces", 52, 76), ("vtableMethods", 56, 74), ("interfaceOffsets", 60, 78),
];

/// every type's range has to end inside the section it points at
fn owned_ok(types: &[u8], start: usize, count: usize, max: usize) -> bool {
    types.chunks_exact(88).all(|r| {
        let c = u32at(r, count) & 0xffff;
        c == 0 || u32at(r, start).checked_add(c).is_some_and(|e| e as usize <= max)
    })
}

type Layout = Vec<(usize, usize)>;
type Checks = Vec<(&'static str, bool)>;

/// failed checks first, then empty sections. fewer empty = more of the header explained
type Score = (usize, usize);

fn empties(l: &Layout) -> usize {
    l.iter().filter(|x| x.1 == 0).count()
}

const MAX_NODES: usize = 3_000_000;
/// full checks are slow on big files
const MAX_VERIFIED: usize = 2_000;

struct Search<'a> {
    b: &'a [u8],
    t: Vec<Sec>,
    pool: Vec<(usize, usize)>, // size, how many header slots hold it
    pieces: Vec<(usize, usize)>,
    best: Option<(Score, Checks, Layout)>,
    /// other layouts that score the same as best
    ties: usize,
    cur: Layout,
    nodes: usize,
    verified: usize,
    /// gave up before trying everything, so best might not be the real best
    cut: bool,
    deepest: usize,
}

impl Search<'_> {
    /// cheap checks vs already-placed sections, kills bad guesses early
    fn fits(&self, name: &str, at: usize, end: usize) -> bool {
        let size = |n: &str| self.t.iter().position(|x| x.name == n).and_then(|i| self.cur.get(i)).map_or(0, |x| x.1);
        let sec = |n: &str| self.t.iter().position(|x| x.name == n).and_then(|i| self.cur.get(i)).map_or(&self.b[..0], |x| &self.b[x.0..x.0 + x.1]);
        let mut words = (at..end).step_by(4).map(|o| u32at(self.b, o) as usize);
        match name {
            "stringLiteralData" => literals_match(sec("stringLiteral"), end - at),
            "defaultValueData" => ["parameterDefaultValues", "fieldDefaultValues"]
                .iter()
                .all(|n| sec(n).chunks_exact(12).all(|r| u32at(r, 8) == u32::MAX || (u32at(r, 8) as usize) < end - at)),
            "genericContainers" => self.b[at..end].chunks_exact(16).all(|r| {
                u32at(r, 12).checked_add(u32at(r, 4)).is_some_and(|e| e as usize <= size("genericParameters") / 16)
            }),
            "typeDefinitions" => {
                let types = &self.b[at..end];
                OWNED.iter().all(|&(n, start, count)| {
                    let stride = self.t.iter().find(|x| x.name == n).map_or(1, |x| x.stride);
                    owned_ok(types, start, count, size(n) / stride)
                }) && types.chunks_exact(88).all(|r| u32at(r, 24) == u32::MAX || (u32at(r, 24) as usize) < size("genericContainers") / 16)
            }
            "referencedAssemblies" => (end - at) / 4 == refs_wanted(sec("assemblies")) && words.all(|w| w < size("assemblies") / 64),
            "exportedTypeDefinitions" => (end - at) / 4 == exports_wanted(sec("images")) && words.all(|w| w < size("typeDefinitions") / 88 || w == u32::MAX as usize),
            "attributeDataRange" => ranges_match(&self.b[at..end], sec("images"), size("attributeData")),
            "unresolvedCallRanges" => calls_match(&self.b[at..end], size("unresolvedCallTypes")),
            _ => true,
        }
    }

    fn go(&mut self, i: usize, at: usize) {
        self.nodes += 1;
        self.deepest = self.deepest.max(i);
        // windows store only, never android
        if i < self.t.len() && self.t[i].name.starts_with("windowsRuntime") {
            self.cur.push((at, 0));
            self.go(i + 1, at);
            self.cur.pop();
            return;
        }
        // already have a clean layout with fewer empty sections, this branch can't beat it
        let still_empty = self.t[i..].iter().filter(|x| x.name.starts_with("windowsRuntime")).count();
        if self.best.as_ref().is_some_and(|b| b.0 .0 == 0 && empties(&self.cur) + still_empty > b.0 .1) {
            return;
        }
        if self.nodes > MAX_NODES || self.verified >= MAX_VERIFIED {
            self.cut = true;
            return;
        }
        if i == self.t.len() {
            // trailing junk is fine, some protectors pad the file
            self.verified += 1;
            let v = verify(self.b, &self.t, &self.cur);
            let score = (v.iter().filter(|x| !x.1).count(), empties(&self.cur));
            match self.best.as_ref().map(|b| score.cmp(&b.0)) {
                Some(std::cmp::Ordering::Greater) => {}
                Some(std::cmp::Ordering::Equal) => self.ties += 1,
                _ => {
                    self.best = Some((score, v, self.cur.clone()));
                    self.ties = 0;
                }
            }
            return;
        }
        let (name, stride) = (self.t[i].name, self.t[i].stride);
        for k in 0..self.pool.len() {
            let (sz, left) = self.pool[k];
            let end = at + sz;
            if left == 0 || sz % stride != 0 || end > self.b.len() {
                continue;
            }
            // decrypted pieces are exact, a section can't straddle one
            if self.pieces.iter().any(|&(o, n)| at < o + n && end > o && (at, sz) != (o, n)) {
                continue;
            }
            if !check(name, &self.b[at..end], stride, false) || !self.fits(name, at, end) {
                continue;
            }
            self.pool[k].1 -= 1;
            self.cur.push((at, sz));
            self.go(i + 1, end);
            self.cur.pop();
            self.pool[k].1 += 1;
        }
        // optional sections can be empty, core ones never are
        if !matches!(name, "string" | "methods" | "parameters" | "fields" | "typeDefinitions" | "images" | "assemblies" | "attributeData" | "attributeDataRange")
            && !(name == "stringLiteralData" && !self.fits(name, at, at))
            && !(name == "defaultValueData" && !self.fits(name, at, at))
            && !(name == "referencedAssemblies" && !self.fits(name, at, at))
            && !(name == "unresolvedCallRanges" && !self.fits(name, at, at))
            && !(name == "exportedTypeDefinitions" && !self.fits(name, at, at))
        {
            self.cur.push((at, 0));
            self.go(i + 1, at);
            self.cur.pop();
        }
    }
}

/// cross-checks between sections. used to rank layouts and reject garbage
fn verify(b: &[u8], t: &[Sec], l: &Layout) -> Checks {
    let s = |n: &str| {
        let i = t.iter().position(|x| x.name == n).unwrap();
        (&b[l[i].0..l[i].0 + l[i].1], t[i].stride)
    };
    let cnt = |n: &str| { let (x, st) = s(n); (x.len() / st) as u32 };
    let col = |n: &str, o: usize| -> Vec<u32> { let (x, st) = s(n); x.chunks_exact(st).map(|r| u32at(r, o)).collect() };
    let idx = |v: Vec<u32>, max: u32| v.iter().all(|x| *x < max || *x == u32::MAX);
    let strs = s("string").0;
    let name_ok = |v: Vec<u32>| v.iter().all(|x| (*x as usize) < strs.len() && (*x == 0 || strs[*x as usize - 1] == 0));
    let (nt, nm, nf, np, na) = (cnt("typeDefinitions"), cnt("methods"), cnt("fields"), cnt("parameters"), cnt("assemblies"));
    let spans = |n: &str, start: usize, count: usize, max: u32| {
        col(n, start).iter().zip(col(n, count)).all(|(a, c)| c == 0 || a.checked_add(c).is_some_and(|e| e <= max))
    };
    let pstart = if t[5].stride == 36 { 16 } else { 12 };
    let mut v: Checks = t.iter().zip(l).filter(|(_, x)| x.1 > 0).map(|(q, x)| (q.name, check(q.name, &b[x.0..x.0 + x.1], q.stride, true))).collect();
    v.extend([
        ("type names point at real strings", name_ok(col("typeDefinitions", 0))),
        ("method names point at real strings", name_ok(col("methods", 0))),
        ("field names point at real strings", name_ok(col("fields", 0))),
        ("parameter names point at real strings", name_ok(col("parameters", 0))),
        ("image names point at real strings", name_ok(col("images", 0))),
        ("image types add up to all types", col("images", 12).iter().map(|x| *x as u64).sum::<u64>() == nt as u64),
        ("one image per assembly", cnt("images") == na),
        ("methods belong to real types", idx(col("methods", 4), nt)),
        ("methods use real parameters", idx(col("methods", pstart), np + 1)),
        ("types own real fields", owned_ok(s("typeDefinitions").0, 32, 68, nf as usize)),
        ("types own real methods", owned_ok(s("typeDefinitions").0, 36, 64, nm as usize)),
        ("types own real events", owned_ok(s("typeDefinitions").0, 40, 70, cnt("events") as usize)),
        ("types own real properties", owned_ok(s("typeDefinitions").0, 44, 66, cnt("properties") as usize)),
        ("types own real nested types", owned_ok(s("typeDefinitions").0, 48, 72, cnt("nestedTypes") as usize)),
        ("types own real interfaces", owned_ok(s("typeDefinitions").0, 52, 76, cnt("interfaces") as usize)),
        ("types own real vtable slots", owned_ok(s("typeDefinitions").0, 56, 74, cnt("vtableMethods") as usize)),
        ("types own real interface offsets", owned_ok(s("typeDefinitions").0, 60, 78, cnt("interfaceOffsets") as usize)),
        ("types use real generic containers", idx(col("typeDefinitions", 24), cnt("genericContainers"))),
        ("generic containers use real parameters", spans("genericContainers", 12, 4, cnt("genericParameters"))),
        ("field defaults use real fields", idx(col("fieldDefaultValues", 0), nf)),
        ("field defaults point inside the data", idx(col("fieldDefaultValues", 8), s("defaultValueData").0.len() as u32)),
        ("parameter defaults use real parameters", idx(col("parameterDefaultValues", 0), np)),
        ("parameter defaults point inside the data", idx(col("parameterDefaultValues", 8), s("defaultValueData").0.len() as u32)),
        ("marshaled sizes use real fields", idx(col("fieldMarshaledSizes", 0), nf)),
        ("nested types are real types", idx(col("nestedTypes", 0), nt)),
        ("exported types are real types", idx(col("exportedTypeDefinitions", 0), nt)),
        ("referenced assemblies exist", idx(col("referencedAssemblies", 0), na)),
        ("attributes point inside the data", idx(col("attributeDataRange", 4), s("attributeData").0.len() as u32 + 1)),
        ("string literals point inside the data", col("stringLiteral", 0).iter().zip(col("stringLiteral", 4)).all(|(n, o)| *n as usize + o as usize <= s("stringLiteralData").0.len())),
        ("string literal data size is exact", literals_match(s("stringLiteral").0, s("stringLiteralData").0.len())),
        ("assembly reference count is exact", s("referencedAssemblies").0.len() / 4 == refs_wanted(s("assemblies").0)),
        ("attribute row count is exact", ranges_match(s("attributeDataRange").0, s("images").0, s("attributeData").0.len())),
        ("virtual call table size is exact", calls_match(s("unresolvedCallRanges").0, s("unresolvedCallTypes").0.len())),
        ("exported type count is exact", s("exportedTypeDefinitions").0.len() / 4 == exports_wanted(s("images").0)),
        ("images own real exported types", spans("images", 16, 20, cnt("exportedTypeDefinitions"))),
        ("virtual call ranges stay inside", spans("unresolvedCallRanges", 0, 4, cnt("unresolvedCallTypes"))),
    ]);
    v
}

pub struct Solved {
    pub bytes: Vec<u8>,
    pub version: u32,
    pub sections: Vec<(&'static str, usize, usize)>,
    pub checks: usize,
    pub failed: Vec<&'static str>,
    pub ties: usize,
    /// search hit its limit, so a better layout could be out there
    pub cut: bool,
    pub how: &'static str,
}

fn normal_header(b: &[u8], n: usize) -> Option<Layout> {
    let l: Layout = (0..n).map(|i| (u32at(b, 8 + i * 8) as usize, u32at(b, 12 + i * 8) as usize)).collect();
    (u32at(b, 0) == MAGIC && l.iter().all(|x| x.0.checked_add(x.1).is_some_and(|e| e <= b.len()))).then_some(l)
}

/// b: full file w/ decrypted pieces patched in. header: decrypted header, slots in any order
pub fn solve(b: &[u8], header: &[u8], pieces: &[(usize, usize)]) -> Result<Solved, String> {
    let mut best: Option<(usize, Solved)> = None;
    let mut deepest = (0, "");
    for ver in [31u32, 29] {
        let t = table(ver);
        let (top, ties, cut, how) = match normal_header(b, t.len()) {
            Some(l) if u32at(b, 4) == ver => {
                let v = verify(b, &t, &l);
                (((v.iter().filter(|x| !x.1).count(), empties(&l)), v, l), 0, false, "header was fine once decrypted")
            }
            Some(_) => continue,
            None => {
                let mut pool: Vec<(usize, usize)> = vec![];
                for w in header.chunks_exact(4).map(|c| u32at(c, 0) as usize).filter(|w| *w > 0 && *w < b.len()) {
                    match pool.iter_mut().find(|p| p.0 == w) {
                        Some(p) => p.1 += 1,
                        None => pool.push((w, 1)),
                    }
                }
                // big sizes first, else tiny wrong ones eat the whole search
                pool.sort_by_key(|p| std::cmp::Reverse(p.0));
                let mut s = Search { b, t: table(ver), pool, pieces: pieces.to_vec(), best: None, ties: 0, cur: vec![], nodes: 0, verified: 0, cut: false, deepest: 0 };
                s.go(0, header.len());
                if s.deepest > deepest.0 {
                    deepest = (s.deepest, t.get(s.deepest).map_or("the end", |x| x.name));
                }
                let Some(top) = s.best else { continue };
                (top, s.ties, s.cut, "header rebuilt from scratch")
            }
        };
        let mut bytes = b.to_vec();
        let hdr_end = 8 + t.len() * 8;
        if how != "header was fine once decrypted" {
            let first = top.2[0].0;
            if first < hdr_end {
                return Err("no room to write a normal header".into());
            }
            bytes[..first].fill(0);
            bytes[..4].copy_from_slice(&MAGIC.to_le_bytes());
            bytes[4..8].copy_from_slice(&ver.to_le_bytes());
            for (i, x) in top.2.iter().enumerate() {
                bytes[8 + i * 8..12 + i * 8].copy_from_slice(&(x.0 as u32).to_le_bytes());
                bytes[12 + i * 8..16 + i * 8].copy_from_slice(&(x.1 as u32).to_le_bytes());
            }
        }
        let r = Solved {
            bytes, version: ver, how, ties, cut, checks: top.1.len(),
            sections: t.iter().zip(&top.2).map(|(q, x)| (q.name, x.0, x.1)).collect(),
            failed: top.1.iter().filter(|x| !x.1).map(|x| x.0).collect(),
        };
        if best.as_ref().is_none_or(|x| top.0 .0 < x.0) {
            best = Some((top.0 .0, r));
        }
    }
    best.map(|x| x.1).ok_or_else(|| format!("couldn't place every section, got as far as {} ({} of 31)", deepest.1, deepest.0))
}
