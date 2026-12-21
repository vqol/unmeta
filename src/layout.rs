//! places every metadata section when the header lies, then writes a clean one
//!
//! protectors shuffle the header slots and fake the offsets, but the real sizes still have to be in
//! there somewhere. sections are back to back in a fixed order, so: try each size from the header and
//! keep it only if the bytes there actually look like that section.
use crate::elf::u32at;
use crate::schema::{self, Schema, Sec};
use std::collections::HashMap;
use std::rc::Rc;

pub const MAGIC: u32 = 0xFAB1_1BAF;
const NONE: u32 = u32::MAX;

fn align(n: usize) -> usize {
    (n + 3) & !3
}

/// what the first byte of a token has to be
fn token_kind(name: &str) -> Option<u32> {
    Some(match name {
        "events" => 0x14,
        "properties" => 0x17,
        "methods" => 0x06,
        "parameters" => 0x08,
        "fields" => 0x04,
        "typeDefinitions" => 0x02,
        "assemblies" => 0x20,
        _ => return None,
    })
}

/// does this look like that section? ~400 sampled rows, or all of them when `all`
fn check(s: &Sec, b: &[u8], all: bool) -> bool {
    let n = b.len().checked_div(s.stride).unwrap_or(0);
    let step = if all { 1 } else { (n / 400).max(1) };
    let row = |r: usize| &b[r * s.stride..(r + 1) * s.stride];
    let every = |c: &str, ok: &dyn Fn(u32) -> bool| s.col(c).is_none_or(|c| (0..n).step_by(step).all(|r| ok(c.get(row(r)))));
    let rising = |c: &str| s.col(c).is_none_or(|c| (0..n).step_by(step).zip((step..n).step_by(step)).all(|(x, y)| c.get(row(x)) <= c.get(row(y))));
    let first = |c: &str| s.col(c).filter(|_| n > 0).map_or(0, |c| c.get(row(0)));
    let small = |v: u32| v < 1 << 24;
    if let Some(kind) = token_kind(s.name) {
        return every("token", &|t| t >> 24 == kind);
    }
    match s.name {
        "stringLiteral" => {
            let packed = s.col("length").is_none_or(|len| {
                let data = s.col("data").unwrap();
                (1..if all { n } else { n.min(400) }).all(|r| data.get(row(r)) == data.get(row(r - 1)).wrapping_add(len.get(row(r - 1))))
            });
            first("data") == 0 && rising("data") && packed
        }
        "string" => {
            let s = &b[..b.len().min(4096)];
            s.iter().filter(|c| **c == 0 || (32..127).contains(*c)).count() * 10 > s.len() * 9 && s.contains(&0)
        }
        "images" => every("token", &|t| t <= 1),
        "parameterDefaultValues" | "fieldDefaultValues" | "fieldMarshaledSizes" => {
            // v104+ can end with a row that owns nothing and marks where the data stops
            let owner = s.col("owner").unwrap();
            let marker = |r: usize| r + 1 == n && s.name == "fieldDefaultValues" && owner.get(row(r)) == NONE;
            rising("owner") && (0..n).step_by(step).all(|r| small(owner.get(row(r))) || marker(r))
        }
        "genericParameters" => every("owner", &small) && every("num", &|v| v < 64),
        "genericContainers" => every("isMethod", &|v| v <= 1) && every("argc", &|v| (1..64).contains(&v)) && rising("start"),
        "genericParameterConstraints" | "nestedTypes" | "interfaces" | "unresolvedCallTypes" | "attributeTypes" | "staticConstructors" => every("type", &small),
        "referencedAssemblies" => every("assembly", &small),
        "interfaceOffsets" => every("type", &small) && every("offset", &|v| v < 1 << 16),
        "fieldRefs" => every("type", &small) && every("field", &|v| v < 1 << 16),
        "metadataUsageLists" | "attributesInfo" | "unresolvedCallRanges" => {
            first("start") == 0 && rising("start") && (s.name != "unresolvedCallRanges" || every("count", &|v| v < 256)) && every("token", &attribute_token)
        }
        "attributeDataRange" => rising("start") && every("token", &attribute_token),
        _ => true,
    }
}

/// things that can have attributes. 0 = the row that marks the end
fn attribute_token(t: u32) -> bool {
    matches!(t >> 24, 0 | 1 | 2 | 4 | 6 | 8 | 0x14 | 0x17 | 0x20)
}

/// sections a type owns a range of
const OWNED: [(&str, &str, &str); 8] = [
    ("types own real fields", "fields", "fieldCount"),
    ("types own real methods", "methods", "methodCount"),
    ("types own real events", "events", "eventCount"),
    ("types own real properties", "properties", "propertyCount"),
    ("types own real nested types", "nestedTypes", "nestedCount"),
    ("types own real interfaces", "interfaces", "interfaceCount"),
    ("types own real vtable slots", "vtableMethods", "vtableCount"),
    ("types own real interface offsets", "interfaceOffsets", "interfaceOffsetCount"),
];

type Layout = Vec<(usize, usize)>;
type Checks = Vec<(&'static str, bool)>;

/// sections placed so far. anything not placed yet (or not in this version) reads as empty
struct View<'a> {
    b: &'a [u8],
    t: &'a Schema,
    l: &'a [(usize, usize)],
}

impl<'a> View<'a> {
    fn sec(&self, name: &str) -> &'a [u8] {
        self.t.sec(name).and_then(|i| self.l.get(i)).map_or(&[], |x| &self.b[x.0..x.0 + x.1])
    }
    fn count(&self, name: &str) -> usize {
        self.t.sec(name).map_or(0, |i| self.sec(name).len() / self.t.secs[i].stride.max(1))
    }
    fn col(&self, name: &str, col: &str) -> impl Iterator<Item = u32> + 'a {
        let s = self.t.sec(name).map(|i| &self.t.secs[i]);
        let c = s.and_then(|s| s.col(col));
        let rows = self.sec(name).chunks_exact(s.map_or(1, |s| s.stride.max(1)));
        rows.filter_map(move |r| c.map(|c| c.get(r)))
    }
    /// every index in the column points at a real row, or at nothing
    fn points(&self, name: &str, col: &str, max: usize) -> bool {
        self.col(name, col).all(|x| x == NONE || (x as usize) < max)
    }
    /// every start + count ends inside max
    fn spans(&self, name: &str, start: &str, count: &str, max: usize) -> bool {
        self.col(name, start).zip(self.col(name, count)).all(|(a, c)| c == 0 || a as u64 + c as u64 <= max as u64)
    }
    fn sum(&self, name: &str, col: &str) -> usize {
        self.col(name, col).filter(|c| *c as i32 > 0).map(|c| c as usize).sum()
    }
    /// where the furthest start + count ends
    fn end(&self, name: &str, start: &str, count: &str) -> usize {
        self.col(name, start).zip(self.col(name, count)).filter(|x| x.0 != NONE).map(|(a, c)| a as usize + c as usize).max().unwrap_or(0)
    }

    /// last literal ends where the literal data ends (± alignment)
    fn literals_match(&self) -> bool {
        let last = self.col("stringLiteral", "data").last().unwrap_or(0) as usize + self.col("stringLiteral", "length").last().unwrap_or(0) as usize;
        let data = self.sec("stringLiteralData").len();
        last <= data && data - last < 4
    }
    /// images own ranges of attribute rows. since v29 there's one extra row that marks the end
    fn attributes_match(&self) -> bool {
        let want = self.end("images", "attributes", "attributeCount");
        if self.t.sec("attributesInfo").is_some() {
            return self.t.ver == 24 && self.t.name == "24.0" || self.count("attributesInfo") == want;
        }
        let (last, data) = (self.col("attributeDataRange", "start").last().unwrap_or(NONE) as usize, self.sec("attributeData").len());
        self.count("attributeDataRange") == want + 1 && last <= data && data - last < 4
    }
    fn defaults_inside(&self, name: &str) -> bool {
        let len = self.sec("defaultValueData").len();
        self.col(name, "data").zip(self.col(name, "owner")).all(|(d, owner)| d == NONE || (d as usize) < len || owner == NONE && d as usize == len)
    }
    /// this section's rows add up with everything placed before it
    fn adds_up(&self, name: &str) -> bool {
        match name {
            "stringLiteralData" => self.literals_match(),
            "defaultValueData" => self.defaults_inside("parameterDefaultValues") && self.defaults_inside("fieldDefaultValues"),
            "genericContainers" => self.spans(name, "start", "argc", self.count("genericParameters")),
            "metadataUsagePairs" => self.count(name) == self.end("metadataUsageLists", "start", "count"),
            "referencedAssemblies" => self.count(name) == self.sum("assemblies", "refCount") && self.points(name, "assembly", self.count("assemblies")),
            "attributesInfo" | "attributeDataRange" => self.attributes_match(),
            "attributeTypes" => self.count(name) == self.end("attributesInfo", "start", "count"),
            "unresolvedCallRanges" => self.count("unresolvedCallTypes") == self.end(name, "start", "count"),
            "exportedTypeDefinitions" => self.count(name) == self.sum("images", "exportCount") && self.points(name, "type", self.count("typeDefinitions")),
            _ => true,
        }
    }

    /// cross-checks between sections. used to rank layouts and reject garbage
    fn verify(&self) -> Checks {
        let strs = self.sec("string");
        let named = |n: &str| self.col(n, "name").all(|x| (x as usize) < strs.len() && (x == 0 || strs[x as usize - 1] == 0));
        let n = |n: &str| self.count(n);
        let types = n("typeDefinitions");
        let mut v: Checks = self.t.secs.iter().zip(self.l).filter(|x| x.1 .1 > 0).map(|(s, x)| (s.name, check(s, &self.b[x.0..x.0 + x.1], true))).collect();
        v.extend(OWNED.iter().map(|o| (o.0, self.spans("typeDefinitions", o.1, o.2, n(o.1)))));
        v.extend([
            ("type names point at real strings", named("typeDefinitions")),
            ("method names point at real strings", named("methods")),
            ("field names point at real strings", named("fields")),
            ("parameter names point at real strings", named("parameters")),
            ("property names point at real strings", named("properties")),
            ("event names point at real strings", named("events")),
            ("image names point at real strings", named("images")),
            ("assembly names point at real strings", named("assemblies")),
            ("image types add up to all types", self.sum("images", "typeCount") == types),
            ("one image per assembly", n("images") == n("assemblies")),
            ("methods belong to real types", self.points("methods", "owner", types)),
            ("methods use real parameters", self.spans("methods", "params", "paramCount", n("parameters"))),
            ("types use real generic containers", self.points("typeDefinitions", "container", n("genericContainers"))),
            ("methods use real generic containers", self.points("methods", "container", n("genericContainers"))),
            ("generic containers use real parameters", self.adds_up("genericContainers")),
            ("generic parameters use real containers", self.points("genericParameters", "owner", n("genericContainers"))),
            ("field defaults use real fields", self.points("fieldDefaultValues", "owner", n("fields"))),
            ("field defaults point inside the data", self.defaults_inside("fieldDefaultValues")),
            ("parameter defaults use real parameters", self.points("parameterDefaultValues", "owner", n("parameters"))),
            ("parameter defaults point inside the data", self.defaults_inside("parameterDefaultValues")),
            ("marshaled sizes use real fields", self.points("fieldMarshaledSizes", "owner", n("fields"))),
            ("nested types are real types", self.points("nestedTypes", "type", types)),
            ("exported types are real types", self.points("exportedTypeDefinitions", "type", types)),
            ("images own real exported types", self.spans("images", "exports", "exportCount", n("exportedTypeDefinitions"))),
            ("exported type count is exact", n("exportedTypeDefinitions") == self.sum("images", "exportCount")),
            ("referenced assemblies exist", self.points("referencedAssemblies", "assembly", n("assemblies"))),
            ("assembly reference count is exact", n("referencedAssemblies") == self.sum("assemblies", "refCount")),
            ("string literal data size is exact", self.literals_match()),
            ("attribute row count is exact", self.attributes_match()),
            ("virtual call table size is exact", self.adds_up("unresolvedCallRanges")),
        ]);
        // only in some versions
        let mut extra = |sec: &str, what, ok: &dyn Fn() -> bool| {
            if self.t.sec(sec).is_some() {
                v.push((what, ok()));
            }
        };
        extra("attributeTypes", "attribute type count is exact", &|| self.adds_up("attributeTypes"));
        extra("attributeData", "attributes point inside the data", &|| self.points("attributeDataRange", "start", self.sec("attributeData").len() + 1));
        extra("metadataUsagePairs", "metadata usage count is exact", &|| self.adds_up("metadataUsagePairs"));
        extra("rgctxEntries", "types and methods own real rgctx entries", &|| {
            ["typeDefinitions", "methods"].iter().all(|s| self.spans(s, "rgctxStart", "rgctxCount", n("rgctxEntries")))
        });
        extra("rgctxRanges", "images own real rgctx ranges", &|| self.spans("images", "rgctx", "rgctxCount", n("rgctxRanges")));
        extra("staticConstructors", "images own real static constructors", &|| self.spans("images", "staticCtors", "staticCtorCount", n("staticConstructors")));
        extra("staticConstructors", "static constructors use real types", &|| self.points("staticConstructors", "type", types));
        v
    }
}

/// failed checks first, then empty sections. fewer empty = more of the header explained
type Score = (usize, usize);

fn empties(l: &[(usize, usize)]) -> usize {
    l.iter().filter(|x| x.1 == 0).count()
}

struct Found {
    score: Score,
    checks: Checks,
    layout: Layout,
    /// other layouts that score the same
    ties: usize,
    /// gave up before trying everything, so this might not be the real best
    cut: bool,
}

fn grade(b: &[u8], t: &Schema, l: &Layout) -> Found {
    let checks = View { b, t, l }.verify();
    Found { score: (checks.iter().filter(|x| !x.1).count(), empties(l)), checks, layout: l.clone(), ties: 0, cut: false }
}

const MAX_NODES: usize = 3_000_000;
/// full checks are slow on big files
const MAX_VERIFIED: usize = 2_000;

struct Search<'a> {
    b: &'a [u8],
    t: &'a Schema,
    pool: Vec<(usize, usize)>, // size, how many header slots hold it
    pieces: &'a [(usize, usize)],
    best: Option<Found>,
    cur: Layout,
    nodes: usize,
    verified: usize,
    cut: bool,
    deepest: usize,
    /// (section, offset) -> can the rest of the file still work out from here?
    alive: HashMap<(usize, usize), bool>,
    /// (section, offset) -> sizes from the pool that work here
    options: HashMap<(usize, usize), Rc<[usize]>>,
    /// types table (offset, size) -> rows it needs in the sections it points at
    needs: HashMap<(usize, usize), Vec<(&'static str, usize)>>,
}

/// optional sections can be empty, core ones never are
fn required(s: &Sec) -> bool {
    matches!(s.name, "string" | "methods" | "parameters" | "fields" | "typeDefinitions" | "images" | "assemblies" | "attributeData" | "attributeDataRange")
}

/// windows store only, never android
fn never(s: &Sec) -> bool {
    s.name.starts_with("windowsRuntime")
}

impl Search<'_> {
    /// could section i be these bytes, not caring about the other sections
    fn possible(&self, i: usize, at: usize, sz: usize) -> bool {
        let (s, end) = (&self.t.secs[i], at + sz);
        // decrypted pieces are exact, a section can't straddle one
        sz % s.stride == 0 && end <= self.b.len() && !self.pieces.iter().any(|&(o, n)| at < o + n && end > o && (at, sz) != (o, n)) && check(s, &self.b[at..end], false)
    }

    /// loads of paths meet at the same offset, so one answer per offset kills them all. ignores how the sections
    /// add up, so it says yes too often but never no by mistake
    fn alive(&mut self, i: usize, at: usize) -> bool {
        let Some(s) = self.t.secs.get(i) else { return true };
        if let Some(x) = self.alive.get(&(i, at)) {
            return *x;
        }
        let ok = !required(s) && self.alive(i + 1, at)
            || !never(s) && (0..self.pool.len()).any(|k| {
                let sz = self.pool[k].0;
                self.possible(i, at, sz) && self.alive(i + 1, align(at + sz))
            });
        self.alive.insert((i, at), ok);
        ok
    }

    fn fits(&mut self) -> bool {
        let v = View { b: self.b, t: self.t, l: &self.cur };
        let name = self.t.secs[self.cur.len() - 1].name;
        if name != "typeDefinitions" {
            return v.adds_up(name);
        }
        // same as adds_up, but the types get read once instead of once per path
        let needs = self.needs.entry(*self.cur.last().unwrap()).or_insert_with(|| {
            let owned = OWNED.iter().map(|o| (o.1, v.col(name, o.1).zip(v.col(name, o.2)).filter(|x| x.1 > 0).map(|(a, c)| a as usize + c as usize).max().unwrap_or(0)));
            let containers = v.col(name, "container").filter(|x| *x != NONE).max().map_or(0, |x| x as usize + 1);
            owned.chain([("genericContainers", containers)]).collect()
        });
        needs.iter().all(|n| n.1 <= v.count(n.0))
    }

    fn options(&mut self, i: usize, at: usize) -> Rc<[usize]> {
        if let Some(x) = self.options.get(&(i, at)) {
            return x.clone();
        }
        let v: Rc<[usize]> = (0..self.pool.len()).filter(|&k| {
            let sz = self.pool[k].0;
            self.possible(i, at, sz) && self.alive(i + 1, align(at + sz))
        }).collect();
        self.options.insert((i, at), v.clone());
        v
    }

    fn go(&mut self, i: usize, at: usize) {
        self.nodes += 1;
        self.deepest = self.deepest.max(i);
        if i < self.t.secs.len() && never(&self.t.secs[i]) {
            self.cur.push((at, 0));
            self.go(i + 1, at);
            self.cur.pop();
            return;
        }
        // already have a clean layout with fewer empty sections, this branch can't beat it
        let still_empty = self.t.secs[i..].iter().filter(|s| never(s)).count();
        if self.best.as_ref().is_some_and(|b| b.score.0 == 0 && empties(&self.cur) + still_empty > b.score.1) {
            return;
        }
        if self.nodes > MAX_NODES || self.verified >= MAX_VERIFIED {
            self.cut = true;
            return;
        }
        if i == self.t.secs.len() {
            // trailing junk is fine, some protectors pad the file
            self.verified += 1;
            let new = grade(self.b, self.t, &self.cur);
            match &mut self.best {
                Some(b) if new.score > b.score => {}
                Some(b) if new.score == b.score => b.ties += 1,
                b => *b = Some(new),
            }
            return;
        }
        let s = &self.t.secs[i];
        for &k in self.options(i, at).iter() {
            let (sz, left) = self.pool[k];
            let next = align(at + sz);
            if left == 0 {
                continue;
            }
            self.cur.push((at, sz));
            if self.fits() {
                self.pool[k].1 -= 1;
                self.go(i + 1, next);
                self.pool[k].1 += 1;
            }
            self.cur.pop();
        }
        if !required(s) {
            self.cur.push((at, 0));
            if self.alive(i + 1, at) && self.fits() {
                self.go(i + 1, at);
            }
            self.cur.pop();
        }
    }
}

pub struct Solved {
    pub bytes: Vec<u8>,
    pub version: &'static str,
    pub sections: Vec<(&'static str, usize, usize)>,
    pub checks: usize,
    pub failed: Vec<&'static str>,
    pub ties: usize,
    /// search hit its limit, so a better layout could be out there
    pub cut: bool,
    pub how: &'static str,
}

impl Solved {
    fn new(bytes: Vec<u8>, t: &Schema, f: Found, how: &'static str) -> Solved {
        Solved {
            bytes, version: t.name, how, ties: f.ties, cut: f.cut, checks: f.checks.len(),
            sections: t.secs.iter().zip(&f.layout).map(|(s, x)| (s.name, x.0, x.1)).collect(),
            failed: f.checks.iter().filter(|x| !x.1).map(|x| x.0).collect(),
        }
    }
}

/// every section is inside the file and has a whole number of rows
fn read_header(b: &[u8], t: &Schema) -> Option<Layout> {
    t.secs.iter().enumerate().map(|(i, s)| {
        let at = 8 + i * if t.counts { 12 } else { 8 };
        let (o, n) = (u32at(b, at) as usize, u32at(b, at + 4) as usize);
        let rows = if t.counts { u32at(b, at + 8) as usize } else { n.checked_div(s.stride)? };
        // byte sections count strings or skip the padding, so only real rows have to match
        let ok = match s.stride {
            _ if !t.counts => n % s.stride == 0,
            0 => n.checked_rem(rows).unwrap_or(n) == 0,
            1 if s.cols[0].name == "byte" => true,
            w => rows.checked_mul(w) == Some(n),
        };
        (ok && o + n <= b.len() && (n == 0 || o >= t.header_len())).then_some((o, n))
    }).collect()
}

/// readable header for a version we don't know. two sections in a row where they should be = not encrypted
pub fn unsupported(b: &[u8]) -> Option<u32> {
    let (ver, first) = (u32at(b, 4), u32at(b, 8) as usize);
    let follows = |slot: usize| align(first.wrapping_add(u32at(b, 12) as usize)) == u32at(b, 8 + slot) as usize;
    (u32at(b, 0) == MAGIC && !schema::supported(ver) && ver < 1000 && (0x80..0x1000).contains(&first) && (follows(8) || follows(12))).then_some(ver)
}

/// b: full file w/ decrypted pieces patched in. header: decrypted header, slots in any order
pub fn solve(b: &[u8], header: &[u8], pieces: &[(usize, usize)]) -> Result<Solved, String> {
    if u32at(b, 0) == MAGIC {
        let slot = |i: usize| (u32at(b, 12 + i * 12) as usize, u32at(b, 16 + i * 12) as usize);
        let fine = schema::for_version(u32at(b, 4), slot).into_iter().filter_map(|t| {
            let l = read_header(b, &t)?;
            Some((grade(b, &t, &l), t))
        });
        if let Some((f, t)) = fine.min_by_key(|x| x.0.score) {
            return Ok(Solved::new(b.to_vec(), &t, f, "header was fine once decrypted"));
        }
        if u32at(b, 4) >= 38 && schema::supported(u32at(b, 4)) {
            return Err(format!("v{} with a broken header, can't rebuild those yet", u32at(b, 4)));
        }
    }

    let mut pool: Vec<(usize, usize)> = vec![];
    for w in header.chunks_exact(4).map(|c| u32at(c, 0) as usize).filter(|w| *w > 0 && *w < b.len()) {
        match pool.iter_mut().find(|p| p.0 == w) {
            Some(p) => p.1 += 1,
            None => pool.push((w, 1)),
        }
    }
    // big sizes first, else tiny wrong ones eat the whole search
    pool.sort_by_key(|p| std::cmp::Reverse(p.0));

    let mut best: Option<(Found, Schema)> = None;
    let mut deepest = (0, "", 0);
    let mut gave_up = false;
    let pool = &pool;
    // versions don't affect each other, so one thread each
    let tried: Vec<_> = std::thread::scope(|scope| {
        let runs: Vec<_> = schema::fixed().map(|t| {
            scope.spawn(move || {
                let mut s = Search {
                    b, t: &t, pool: pool.clone(), pieces, best: None, cur: vec![], nodes: 0, verified: 0, cut: false, deepest: 0,
                    alive: HashMap::new(), options: HashMap::new(), needs: HashMap::new(),
                };
                s.go(0, header.len());
                // the memo looks further ahead than the search ever gets when nothing fits
                let deepest = s.deepest.max(s.alive.keys().map(|k| k.0).max().unwrap_or(0));
                let (cut, best) = (s.cut, s.best);
                (deepest, cut, best, t)
            })
        }).collect();
        runs.into_iter().map(|r| r.join().unwrap()).collect()
    });
    for (deep, cut, found, t) in tried {
        if deep > deepest.0 {
            deepest = (deep, t.secs.get(deep).map_or("the end", |x| x.name), t.secs.len());
        }
        gave_up |= cut;
        let Some(f) = found else { continue };
        match &mut best {
            Some((b, _)) if f.score.0 > b.score.0 => {}
            // two versions fit? no way to tell which one's real
            Some((b, _)) if f.score.0 == b.score.0 => b.ties += 1,
            b => *b = Some((f, t)),
        }
    }
    let Some((mut f, t)) = best else {
        if gave_up {
            return Err("decrypted something, but there are too many possible layouts to try them all".into());
        }
        return Err(format!("couldn't place every section, got as far as {} ({} of {})", deepest.1, deepest.0, deepest.2));
    };
    // could be the real one is in the part we never got to
    f.cut = gave_up;
    let first = f.layout[0].0;
    if first < t.header_len() {
        return Err("no room to write a normal header".into());
    }
    let mut bytes = b.to_vec();
    bytes[..first].fill(0);
    bytes[..4].copy_from_slice(&MAGIC.to_le_bytes());
    bytes[4..8].copy_from_slice(&t.ver.to_le_bytes());
    for (i, x) in f.layout.iter().enumerate() {
        bytes[8 + i * 8..12 + i * 8].copy_from_slice(&(x.0 as u32).to_le_bytes());
        bytes[12 + i * 8..16 + i * 8].copy_from_slice(&(x.1 as u32).to_le_bytes());
    }
    Ok(Solved::new(bytes, &t, f, "header rebuilt from scratch"))
}
