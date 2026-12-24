//! places every metadata section when the header lies, then writes a clean one
//!
//! protectors shuffle the header slots and fake the offsets, but the real sizes still have to be in
//! there somewhere. sections are back to back in a fixed order, so: try each size from the header and
//! keep it only if the bytes there actually look like that section.
use crate::elf::u32at;
use crate::schema::{self, Schema, Sec, Sizes};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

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
        // even an empty project has thousands of these, a couple rows of junk can pass by luck
        if n < 32 && matches!(s.name, "methods" | "parameters" | "fields" | "typeDefinitions") {
            return false;
        }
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
        // always stops right after a string
        "string" if b.last() != Some(&0) => false,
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
        "methodSpecsOnGenericType" | "genericMethodSpecsOnType" | "methodSpecs" => every("method", &small),
        "genericMethodFunctions" | "genericMethodFunctionsAdjusted" => every("spec", &small),
        "rgctxRanges" => every("token", &|t| matches!(t >> 24, 2 | 6)),
        "rgctxValues" => every("kind", &|k| k < 16),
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
        last <= data && data - last < if self.t.counts { 1 } else { 4 }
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
    fn generic_like(&self, name: &str, ok: impl Fn(bool, bool) -> bool) -> bool {
        let get = |sec: &str, r: u32, col: &str| {
            let s = &self.t.secs[self.t.sec(sec).unwrap()];
            let at = r as usize * s.stride;
            self.sec(sec).get(at..at + s.stride).map(|b| s.col(col).unwrap().get(b))
        };
        self.col(name, "method").all(|m| {
            let owner = get("methods", m, "owner").and_then(|o| get("typeDefinitions", o, "container"));
            owner.zip(get("methods", m, "container")).is_some_and(|(t, m)| ok(t != NONE, m != NONE))
        })
    }
    fn generic_methods(&self) -> usize {
        ["methodSpecsOnGenericType", "genericMethodSpecsOnType", "methodSpecs"].iter().map(|n| self.count(n)).sum()
    }
    /// what the header says about how many rows a section has. byte sections all count something else
    fn rows(&self, i: usize) -> usize {
        let s = &self.t.secs[i];
        match s.name {
            "stringLiteralData" => self.count("stringLiteral").saturating_sub(1),
            // one per different string something points at
            "string" => {
                let cols = |s: &'a Sec| s.cols.iter().filter(|c| matches!(c.name, "name" | "namespace" | "culture" | "publicKey")).map(|c| (s.name, c.name));
                self.t.secs.iter().flat_map(cols).flat_map(|(s, c)| self.col(s, c)).filter(|x| *x != NONE).collect::<HashSet<_>>().len()
            }
            // size without the padding
            "attributeData" => self.col("attributeDataRange", "start").last().unwrap_or(0) as usize,
            _ => self.count(s.name),
        }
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
            // which table a method goes in depends on what's generic: its type, just itself, or both
            "methodSpecsOnGenericType" => self.generic_like(name, |on_type, _| on_type),
            "genericMethodSpecsOnType" => self.generic_like(name, |on_type, on_method| !on_type && on_method),
            "methodSpecs" => self.generic_like(name, |on_type, on_method| on_type && on_method),
            "genericMethodFunctions" => self.points(name, "spec", self.generic_methods()),
            "genericMethodFunctionsAdjusted" => self.points(name, "spec", self.generic_methods()) && self.points(name, "adjustor", self.count(name)),
            "invokerIndices" => self.count(name) == self.count("methods"),
            "attributeData" => !self.t.counts || self.sec(name).len().is_multiple_of(4),
            "rgctxRanges" => self.count(name) == self.end("images", "rgctx", "rgctxCount"),
            "rgctxValues" => self.count(name) == self.end("rgctxRanges", "start", "count"),
            "staticConstructors" => self.count(name) == self.sum("images", "staticCtorCount") && self.points(name, "type", self.count("typeDefinitions")),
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
        extra("rgctxRanges", "rgctx range count is exact", &|| self.adds_up("rgctxRanges"));
        extra("rgctxValues", "rgctx value count is exact", &|| self.adds_up("rgctxValues"));
        extra("methodSpecs", "generic methods use real methods", &|| {
            ["methodSpecsOnGenericType", "genericMethodSpecsOnType", "methodSpecs"].iter().all(|s| self.adds_up(s))
        });
        extra("genericMethodFunctions", "generic functions use real generic methods", &|| {
            ["genericMethodFunctions", "genericMethodFunctionsAdjusted"].iter().all(|s| self.adds_up(s))
        });
        extra("invokerIndices", "one invoker per method", &|| self.adds_up("invokerIndices"));
        extra("staticConstructors", "images own real static constructors", &|| self.spans("images", "staticCtors", "staticCtorCount", n("staticConstructors")));
        extra("staticConstructors", "static constructor count is exact", &|| self.adds_up("staticConstructors"));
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
    /// with the index sizes filled in
    t: Schema,
    /// other layouts that score the same
    ties: usize,
    /// gave up before trying everything, so this might not be the real best
    cut: bool,
}

fn grade(b: &[u8], t: &Schema, l: &Layout) -> Found {
    let checks = View { b, t, l }.verify();
    Found { score: (checks.iter().filter(|x| !x.1).count(), empties(l)), checks, layout: l.clone(), t: t.clone(), ties: 0, cut: false }
}

const MAX_NODES: usize = 3_000_000;

/// how many ways got tried, and how far the best one got in thousandths
static TRIED: AtomicUsize = AtomicUsize::new(0);
static BEST: AtomicUsize = AtomicUsize::new(0);
/// full checks are slow on big files
const MAX_VERIFIED: usize = 2_000;

/// (section, rows it has to have)
type Need = (&'static str, usize);

/// one way to fill a section, not caring about the other sections yet
struct Pick {
    /// padding before it
    gap: usize,
    /// slot in the pool with the size
    size: usize,
    /// slot with the row count, if this version has those
    count: Option<usize>,
    stride: usize,
    rows: usize,
}

struct Search<'a> {
    b: &'a [u8],
    /// row sizes in here change as we go, only the placed sections are right
    t: Schema,
    pool: Vec<(usize, usize)>, // value, how many header slots hold it
    pieces: &'a [(usize, usize)],
    spots: Option<&'a HashSet<usize>>,
    best: Option<Found>,
    cur: Layout,
    sizes: Sizes,
    nodes: usize,
    ticks: usize,
    verified: usize,
    cut: bool,
    deepest: usize,
    /// (section, offset) -> can the rest of the file still work out from here?
    alive: HashMap<(usize, usize), bool>,
    /// (section, offset) -> what works there
    picks: HashMap<(usize, usize), Rc<[Pick]>>,
    /// section -> every shape its rows can have
    shapes: Vec<Vec<Sec>>,
    /// types table (offset, size, index sizes) -> rows it needs in the sections it points at
    needs: HashMap<(usize, usize, Sizes), Vec<Need>>,
}

/// every way to fill in the index sizes this section still needs. only the ones that add up to `stride`, if given
fn fill(s: &Sec, known: &Sizes, stride: Option<usize>) -> Vec<Sizes> {
    let open: Vec<(usize, usize)> = s.kinds().into_iter().enumerate().filter(|&(k, n)| n > 0 && known[k] == 0).collect();
    let base = s.resize(known).stride;
    let mut out = vec![(*known, base)];
    for (k, n) in open {
        out = out.into_iter().flat_map(|(z, sum)| [2, 4, 1].map(|w| {
            let mut z = z;
            z[k] = w;
            (z, sum + n * w)
        })).filter(|x| stride.is_none_or(|w| x.1 <= w)).collect();
    }
    out.into_iter().filter(|x| stride.is_none_or(|w| x.1 == w)).map(|x| x.0).collect()
}

/// all the shapes worth telling apart when we know nothing yet
fn shapes(s: &Sec, known: &Sizes) -> Vec<Sec> {
    let mut v: Vec<Sec> = fill(s, known, None).iter().map(|z| s.resize(z)).collect();
    // the token is all we look at here, so same token spot = same thing. there's 6561 ways to fill a types row
    if token_kind(s.name).is_some() {
        let mut seen = HashSet::new();
        v.retain(|s| seen.insert((s.stride, s.col("token").map(|c| c.at))));
    }
    v
}

/// optional sections can be empty, core ones never are
fn required(s: &Sec) -> bool {
    matches!(s.name, "string" | "methods" | "parameters" | "fields" | "typeDefinitions" | "images" | "assemblies" | "attributeData" | "attributeDataRange")
}

/// windows store only, never android
fn never(s: &Sec) -> bool {
    s.name.starts_with("windowsRuntime")
}

/// the only other ones a real game leaves empty, even an empty project has something in the rest
fn often_empty(s: &Sec) -> bool {
    matches!(s.name, "typeInlineArrays" | "rgctxEntries")
}

impl Search<'_> {
    fn picks_at(&self, i: usize, at: usize, gap: usize, v: &mut Vec<Pick>) {
        let at = at + gap;
        if self.spots.is_some_and(|s| !s.contains(&at)) {
            return;
        }
        for (size, &(sz, _)) in self.pool.iter().enumerate() {
            let end = at + sz;
            // decrypted pieces are exact, a section can't straddle one
            if end > self.b.len() || self.pieces.iter().any(|&(o, n)| at < o + n && end > o && (at, sz) != (o, n)) {
                continue;
            }
            for s in &self.shapes[i] {
                let (stride, rows) = (s.stride, sz / s.stride);
                if sz % stride != 0 || v.iter().rev().take_while(|p| p.size == size && p.gap == gap).any(|p| p.stride == stride) {
                    continue;
                }
                let mut count = None;
                if self.t.counts && !s.is_bytes() {
                    count = self.pool.iter().position(|p| p.0 == rows);
                    if count.is_none() {
                        continue;
                    }
                } else if self.t.counts && s.name == "defaultValueData" {
                    count = Some(size); // its count is just the size again
                }
                if check(s, &self.b[at..end], false) {
                    v.push(Pick { gap, size, count, stride, rows });
                }
            }
        }
    }

    /// what could section i be at this offset
    fn picks(&mut self, i: usize, at: usize) -> Rc<[Pick]> {
        if let Some(x) = self.picks.get(&(i, at)) {
            return x.clone();
        }
        let mut v: Vec<Pick> = vec![];
        // default values can start on an 8 byte boundary, everything else on 4
        let padded = self.t.counts && self.t.secs[i].name == "defaultValueData" && u32at(self.b, at) == 0;
        for gap in if padded { &[0, 4][..] } else { &[0] } {
            self.picks_at(i, at, *gap, &mut v);
        }
        let v: Rc<[Pick]> = v.into();
        self.picks.insert((i, at), v.clone());
        v
    }

    /// loads of paths meet at the same offset, so one answer per offset kills them all. ignores how the sections
    /// add up, so it says yes too often but never no by mistake
    fn alive(&mut self, i: usize, at: usize) -> bool {
        self.tick();
        let Some(s) = self.t.secs.get(i) else { return true };
        if let Some(x) = self.alive.get(&(i, at)) {
            return *x;
        }
        let (required, never) = (required(s), never(s));
        let ok = !required && self.alive(i + 1, at) || !never && self.picks(i, at).iter().any(|p| self.alive(i + 1, align(at + p.gap + self.pool[p.size].0)));
        self.alive.insert((i, at), ok);
        ok
    }

    fn fits(&mut self) -> bool {
        let v = View { b: self.b, t: &self.t, l: &self.cur };
        let name = self.t.secs[self.cur.len() - 1].name;
        if name != "typeDefinitions" {
            return v.adds_up(name);
        }
        // same as adds_up, but the types get read once instead of once per path
        let (at, sz) = *self.cur.last().unwrap();
        let needs = self.needs.entry((at, sz, self.sizes)).or_insert_with(|| {
            let owned = OWNED.iter().map(|o| (o.1, v.col(name, o.1).zip(v.col(name, o.2)).filter(|x| x.1 > 0).map(|(a, c)| a as usize + c as usize).max().unwrap_or(0)));
            let containers = v.col(name, "container").filter(|x| *x != NONE).max().map_or(0, |x| x as usize + 1);
            owned.chain([("genericContainers", containers)]).collect()
        });
        needs.iter().all(|n| n.1 <= v.count(n.0))
    }

    /// index sizes after placing section i with this many rows, or None if that clashes with what we have
    fn decide(&self, i: usize, rows: usize) -> Option<Sizes> {
        let v = View { b: self.b, t: &self.t, l: &self.cur };
        let mut z = self.sizes;
        for (k, size) in self.t.decided_by(i, |n| if n == self.t.secs[i].name { rows } else { v.count(n) }) {
            if z[k] != 0 && z[k] != size {
                return None;
            }
            z[k] = size;
        }
        Some(z)
    }

    fn place(&mut self, i: usize, at: usize, sz: usize, sizes: Sizes) {
        let before = std::mem::replace(&mut self.sizes, sizes);
        self.t.secs[i] = self.t.secs[i].resize(&sizes);
        self.cur.push((at, sz));
        if self.fits() {
            self.go(i + 1, align(at + sz));
        }
        self.cur.pop();
        self.sizes = before;
    }

    /// says how it's going, for the progress squares. all versions get tried at once, the one that's furthest counts
    fn tick(&mut self) {
        self.ticks += 1;
        if self.ticks % 16 == 0 {
            TRIED.fetch_add(16, Relaxed);
            let best = BEST.fetch_max(self.deepest * 1000 / self.t.secs.len().max(1), Relaxed);
            if crate::due() == Some(4) {
                let n = TRIED.load(Relaxed);
                let n = if n < 10_000_000 { format!("{} thousand", n / 1000) } else { format!("{} million", n / 1_000_000) };
                crate::at(4, best as f32 / 1000.0, format_args!("putting the file back together, tried {n} ways so far"));
            }
        }
    }

    fn go(&mut self, i: usize, at: usize) {
        self.nodes += 1;
        self.deepest = self.deepest.max(i);
        self.tick();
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
            return self.finish();
        }
        let (required, never) = (required(&self.t.secs[i]), never(&self.t.secs[i]));
        let picks = if never { Rc::from([]) } else { self.picks(i, at) };
        for p in picks.iter() {
            let (at, sz) = (at + p.gap, self.pool[p.size].0);
            // every header slot gets used once. size and count can be the same number, then we need it twice
            let twice = p.count == Some(p.size);
            if self.pool[p.size].1 < 1 + twice as usize || p.count.is_some_and(|c| self.pool[c].1 == 0) {
                continue;
            }
            self.pool[p.size].1 -= 1;
            if let Some(c) = p.count {
                self.pool[c].1 -= 1;
            }
            if self.alive(i + 1, align(at + sz)) {
                if let Some(z) = self.decide(i, p.rows) {
                    for z in fill(&self.t.secs[i], &z, Some(p.stride)) {
                        if !self.t.counts || check(&self.t.secs[i].resize(&z), &self.b[at..at + sz], false) {
                            self.place(i, at, sz, z);
                        }
                    }
                }
            }
            self.pool[p.size].1 += 1;
            if let Some(c) = p.count {
                self.pool[c].1 += 1;
            }
        }
        if !required && self.alive(i + 1, at) {
            if let Some(z) = self.decide(i, 0) {
                self.place(i, at, 0, z);
            }
        }
    }

    fn finish(&mut self) {
        // trailing junk is fine, some protectors pad the file
        self.verified += 1;
        // sections that were empty might not have known their index sizes yet
        for s in &mut self.t.secs {
            *s = s.resize(&self.sizes);
        }
        let mut new = grade(self.b, &self.t, &self.cur);
        // the size of a section might just not be in the header we got. then it looks empty, and either something slides into
        // its place or the bytes before it swallow it. none of the checks can tell, so don't believe in empty ones
        let ok = !self.t.secs.iter().zip(&self.cur).any(|(s, x)| x.1 == 0 && !never(s) && !often_empty(s));
        new.checks.push(("no section is missing from the header", ok));
        new.score.0 += !ok as usize;
        if self.t.counts && new.score.0 == 0 {
            let v = View { b: self.b, t: &self.t, l: &self.cur };
            // the other counts already took their slots
            let mut left = self.pool.clone();
            let ok = (0..self.cur.len()).filter(|&i| self.t.secs[i].is_bytes() && self.t.secs[i].name != "defaultValueData").all(|i| match v.rows(i) {
                0 => true,
                n => left.iter_mut().find(|p| p.0 == n && p.1 > 0).map(|p| p.1 -= 1).is_some(),
            });
            new.checks.push(("every row count is in the header", ok));
            new.score.0 += !ok as usize;
        }
        match &mut self.best {
            Some(b) if new.score > b.score => {}
            Some(b) if new.score == b.score => b.ties += 1,
            b => *b = Some(new),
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
    /// other versions this could be just as well
    pub rivals: Vec<&'static str>,
    /// search hit its limit, so a better layout could be out there
    pub cut: bool,
    pub how: &'static str,
    schema: Schema,
}

impl Solved {
    fn sec(&self, name: &str) -> &[u8] {
        self.sections.iter().find(|s| s.0 == name).and_then(|s| self.bytes.get(s.1..s.1 + s.2)).unwrap_or(&[])
    }

    pub fn number(&self) -> u32 {
        self.schema.ver
    }

    /// these columns of every row. one this version doesn't have is all ones, same as "none"
    pub fn rows<const N: usize>(&self, name: &str, cols: [&str; N]) -> impl Iterator<Item = [u32; N]> + '_ {
        let (b, sec) = (self.sec(name), self.schema.sec(name).map(|i| &self.schema.secs[i]));
        let cols = cols.map(|c| sec.and_then(|s| s.col(c)));
        b.chunks_exact(sec.map_or(1, |s| s.stride)).map(move |r| cols.map(|c| c.map_or(NONE, |c| c.get(r))))
    }

    pub fn row<const N: usize>(&self, name: &str, i: u32, cols: [&str; N]) -> Option<[u32; N]> {
        let sec = &self.schema.secs[self.schema.sec(name)?];
        let at = (i as usize).checked_mul(sec.stride)?;
        let r = self.sec(name).get(at..at.checked_add(sec.stride)?)?;
        Some(cols.map(|c| sec.col(c).map_or(NONE, |c| c.get(r))))
    }

    /// a name in the metadata
    pub fn string(&self, at: u32) -> String {
        let b = self.sec("string").get(at as usize..).unwrap_or(&[]);
        String::from_utf8_lossy(&b[..b.iter().take(4096).position(|c| *c == 0).unwrap_or(0)]).into()
    }

    /// (length, start), newer ones only have the start and a row more at the end
    fn wide(&self) -> bool {
        self.schema.secs[0].col("length").is_some()
    }

    pub fn literal_count(&self) -> usize {
        let n = self.sec("stringLiteral").len();
        if self.wide() { n / 8 } else { (n / 4).saturating_sub(1) }
    }

    /// one string out of the game's c# code
    pub fn literal(&self, i: usize) -> &[u8] {
        let rows = self.sec("stringLiteral");
        if i >= self.literal_count() {
            return &[];
        }
        let (at, end) = if self.wide() {
            let at = u32at(rows, i * 8 + 4) as usize;
            (at, at.saturating_add(u32at(rows, i * 8) as usize))
        } else {
            (u32at(rows, i * 4) as usize, u32at(rows, i * 4 + 4) as usize)
        };
        self.sec("stringLiteralData").get(at..end).unwrap_or(&[])
    }

    /// all of them, with a zero behind each
    pub fn literals(&self) -> Vec<u8> {
        (0..self.literal_count()).flat_map(|i| self.literal(i).iter().copied().chain([0])).collect()
    }

    /// bytes at the end of a section that nothing points at, just padding
    pub fn unused(&self, name: &str) -> usize {
        let last = match name {
            "stringLiteralData" => self.rows("stringLiteral", ["data", "length"]).last().map(|[at, n]| at as usize + if self.wide() { n as usize } else { 0 }),
            "attributeData" => self.rows("attributeDataRange", ["start"]).last().map(|[at]| at as usize),
            _ => None,
        };
        last.map_or(0, |x| self.sec(name).len().saturating_sub(x))
    }

    /// `new byte[] {1, 2, 3}` in c# ends up in here, with every other constant
    pub fn constants(&self) -> &[u8] {
        self.sec("defaultValueData")
    }

    fn new(bytes: Vec<u8>, f: Found, how: &'static str) -> Solved {
        let t = &f.t;
        Solved {
            bytes, version: t.name, how, rivals: vec![], ties: f.ties, cut: f.cut, checks: f.checks.len(),
            schema: t.clone(),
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
            _ if s.is_bytes() => true,
            w => rows.checked_mul(w) == Some(n),
        };
        (ok && o + n <= b.len() && (n == 0 || o >= t.header_len())).then_some((o, n))
    }).collect()
}

/// where a readable header says everything is, for a file this long. only when it's all back to back
pub fn sections(b: &[u8], len: usize) -> Option<Vec<(&'static str, usize, usize)>> {
    if u32at(b, 0) != MAGIC {
        return None;
    }
    schema::all().filter(|t| t.ver == u32at(b, 4) && t.header_len() == u32at(b, 8) as usize && t.header_len() <= b.len()).find_map(|t| {
        let mut end = t.header_len();
        t.secs.iter().enumerate().map(|(i, s)| {
            let at = 8 + i * if t.counts { 12 } else { 8 };
            let (o, n) = (u32at(b, at) as usize, u32at(b, at + 4) as usize);
            // some start on an 8 byte boundary
            let ok = n == 0 || o >= align(end) && o <= align(end) + 4 && o + n <= len;
            end = if n == 0 { end } else { o + n };
            ok.then_some((s.name, o, n))
        }).collect()
    })
}

/// readable header for a version we don't know. two sections in a row where they should be = not encrypted
pub fn unsupported(b: &[u8]) -> Option<u32> {
    let (ver, first) = (u32at(b, 4), u32at(b, 8) as usize);
    let follows = |slot: usize| align(first.wrapping_add(u32at(b, 12) as usize)) == u32at(b, 8 + slot) as usize;
    (u32at(b, 0) == MAGIC && !schema::supported(ver) && ver < 1000 && (0x80..0x1000).contains(&first) && (follows(8) || follows(12))).then_some(ver)
}

/// b: full file w/ decrypted pieces patched in. header: decrypted header, slots in any order, or None if all we have
/// is the file. only: the version, if somebody told us
pub fn solve(b: &[u8], header: Option<&[u8]>, pieces: &[(usize, usize)], only: Option<u32>) -> Result<Solved, String> {
    solve_from(b, header, &Start { at: header.map_or(0, |h| h.len()), spots: None }, pieces, only)
}

/// where the first section is. at = 0 when nobody knows the header either
pub struct Start {
    at: usize,
    /// the only places where a section can be, if the header still says those
    spots: Option<HashSet<usize>>,
}

/// where the first section could be, when there's something else behind the header. that one is always the string literals. it's
/// close to the header, or it got decrypted, or it ends where the first decrypted piece starts
pub fn starts(b: &[u8], top: usize, pieces: &[(usize, usize)]) -> Vec<Start> {
    let first = pieces.iter().map(|p| p.0).min();
    let sizes: HashSet<usize> = b[..top].chunks_exact(4).map(|c| u32at(c, 0) as usize).collect();
    let mut v: Vec<usize> = schema::all().flat_map(|t| {
        let s = t.secs[0].clone();
        let ok = move |at: usize, n: usize| n > 0 && n % s.stride == 0 && at >= top && at % 4 == 0 && b.get(at..at + n).is_some_and(|b| check(&s, b, true));
        sizes.iter().flat_map(|&n| first.and_then(|f| f.checked_sub(n)).into_iter().chain(first).chain((top..top + 64).step_by(4)).filter(|at| ok(*at, n)).collect::<Vec<_>>()).collect::<Vec<_>>()
    }).collect();
    v.sort();
    v.dedup();
    // whoever put something in front of the sections often leaves the offsets like they were, so all of them are off by the same
    let mut fits: Vec<Start> = v.iter().filter(|_| pieces.iter().filter(|p| !v.contains(&p.0)).count() >= 2).flat_map(|&at| {
        let sizes = &sizes;
        sizes.iter().filter(move |w| **w <= at).map(move |w| at - w).filter(move |by| pieces.iter().all(|p| p.0.checked_sub(*by).is_some_and(|o| sizes.contains(&o))))
            .map(move |by| Start { at, spots: Some(sizes.iter().map(|o| o + by).collect()) })
    }).collect();
    if fits.is_empty() {
        fits = v.into_iter().map(|at| Start { at, spots: None }).collect();
    }
    fits
}

/// same, but the first section isn't right behind the header
pub fn solve_from(b: &[u8], header: Option<&[u8]>, start: &Start, pieces: &[(usize, usize)], only: Option<u32>) -> Result<Solved, String> {
    if u32at(b, 0) == MAGIC {
        let slot = |i: usize| (u32at(b, 12 + i * 12) as usize, u32at(b, 16 + i * 12) as usize);
        let fine = schema::for_version(u32at(b, 4), slot).into_iter().filter_map(|t| Some(grade(b, &t, &read_header(b, &t)?)));
        if let Some(f) = fine.min_by_key(|f| f.score) {
            return Ok(Solved::new(b.to_vec(), f, "header was fine once decrypted"));
        }
    }

    TRIED.store(0, Relaxed);
    BEST.store(0, Relaxed);
    // versions don't affect each other, so they don't have to wait for each other either
    let attempt = |want: &dyn Fn(u32) -> bool| -> Vec<(usize, bool, Option<Found>, Schema)> {
        crate::threads::each(&schema::all().filter(|t| want(t.ver)).collect::<Vec<_>>(), |t| {
            // don't know where it ends? then hope it's still the normal size
            let header = header.unwrap_or(&b[..t.header_len().min(b.len())]);
            let mut pool: Vec<(usize, usize)> = vec![];
            for w in header.chunks_exact(4).map(|c| u32at(c, 0) as usize).filter(|w| *w > 0 && *w < b.len()) {
                match pool.iter_mut().find(|p| p.0 == w) {
                    Some(p) => p.1 += 1,
                    None => pool.push((w, 1)),
                }
            }
            // big sizes first, else tiny wrong ones eat the whole search
            pool.sort_by_key(|p| std::cmp::Reverse(p.0));
            let sizes = t.unknown_sizes();
            let mut s = Search {
                b, pool, pieces, spots: start.spots.as_ref(), best: None, cur: vec![], sizes, nodes: 0, ticks: 0, verified: 0, cut: false, deepest: 0, alive: HashMap::new(),
                picks: HashMap::new(), shapes: t.secs.iter().map(|s| shapes(s, &sizes)).collect(), needs: HashMap::new(), t: t.clone(),
            };
            s.go(0, if start.at > 0 { start.at } else { header.len() });
            // the memo looks further ahead than the search ever gets when nothing fits
            let deepest = s.deepest.max(s.alive.keys().map(|k| k.0).max().unwrap_or(0));
            (deepest, s.cut, s.best, s.t)
        })
    };
    // the header usually still says its version. if that one fits there's no point trying the rest
    let says = only.unwrap_or(header.map_or(u32at(b, 4), |h| u32at(h, 4)));
    let mut tried = attempt(&|v| v == says);
    if only.is_none() && !tried.iter().any(|x| x.2.as_ref().is_some_and(|f| f.score.0 == 0)) {
        tried.extend(attempt(&|v| v != says));
    }

    let gave_up = tried.iter().any(|x| x.1);
    let deepest = tried.iter().max_by_key(|x| x.0).map_or(String::new(), |(deep, _, _, t)| {
        format!("{} ({deep} of {})", t.secs.get(*deep).map_or("the end", |x| x.name), t.secs.len())
    });
    let mut found: Vec<Found> = tried.into_iter().filter_map(|x| x.2).collect();
    let fewest = found.iter().map(|f| f.score.0).min();
    found.retain(|f| Some(f.score.0) == fewest);
    // some versions only differ by the number in the header
    let rivals: Vec<_> = found.iter().skip(1).map(|f| f.t.name).collect();
    let Some(mut f) = found.into_iter().next() else {
        if gave_up {
            return Err("decrypted something, but there are too many possible layouts to try them all".into());
        }
        return Err(format!("couldn't place every section, got as far as {deepest}"));
    };
    // could be the real one is in the part we never got to
    f.cut = gave_up;
    let (first, t) = (f.layout[0].0, &f.t);
    if first < t.header_len() {
        return Err("no room to write a normal header".into());
    }
    let mut bytes = b.to_vec();
    bytes[..first].fill(0);
    let v = View { b, t, l: &f.layout };
    let mut words = vec![MAGIC, t.ver];
    for (i, x) in f.layout.iter().enumerate() {
        words.extend([x.0 as u32, x.1 as u32]);
        if t.counts {
            words.push(v.rows(i) as u32);
        }
    }
    for (i, w) in words.iter().enumerate() {
        bytes[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
    }
    let mut s = Solved::new(bytes, f, "header rebuilt from scratch");
    s.rivals = rivals;
    Ok(s)
}
