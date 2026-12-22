//! what every metadata version looks like: which sections, in what order, and what's in a row
//!
//! v38+ shrinks indexes to 1 or 2 bytes when the thing they point at is small, so rows change size per game

#[derive(Clone)]
pub struct Col {
    pub name: &'static str,
    pub at: usize,
    pub size: usize,
    /// all ones means "none" no matter how small it got
    index: bool,
    /// what it points at, if that decides its size
    kind: Option<usize>,
}

impl Col {
    pub fn get(&self, row: &[u8]) -> u32 {
        let v = row[self.at..self.at + self.size].iter().rev().fold(0, |v, b| v << 8 | *b as u32);
        if self.index && v == u32::MAX >> (32 - self.size * 8) { u32::MAX } else { v }
    }
}

#[derive(Clone)]
pub struct Sec {
    pub name: &'static str,
    /// bytes per row
    pub stride: usize,
    pub cols: Vec<Col>,
}

impl Sec {
    pub fn col(&self, name: &str) -> Option<&Col> {
        self.cols.iter().find(|c| c.name == name)
    }
    /// just bytes, no rows
    pub fn is_bytes(&self) -> bool {
        self.cols[0].name == "byte"
    }
    /// how many columns of each kind
    pub fn kinds(&self) -> [usize; KINDS] {
        let mut n = [0; KINDS];
        self.cols.iter().filter_map(|c| c.kind).for_each(|k| n[k] += 1);
        n
    }
    pub fn resize(&self, z: &Sizes) -> Sec {
        let mut s = self.clone();
        s.stride = 0;
        for c in &mut s.cols {
            c.size = c.kind.map_or(c.size, |k| z[k]);
            c.at = s.stride;
            s.stride += c.size;
        }
        s
    }
}

#[derive(Clone)]
pub struct Schema {
    /// 24 has a few layouts that all just say 24 in the file
    pub name: &'static str,
    pub ver: u32,
    /// header has a row count per section, not just offset + size
    pub counts: bool,
    pub secs: Vec<Sec>,
    layout: u32,
}

impl Schema {
    pub fn header_len(&self) -> usize {
        8 + self.secs.len() * if self.counts { 12 } else { 8 }
    }
    pub fn sec(&self, name: &str) -> Option<usize> {
        self.secs.iter().position(|s| s.name == name)
    }
}

/// index kinds. how many rows the target has decides how many bytes the index gets
pub const KINDS: usize = 17;
const TYPE: usize = 0;
const TYPE_DEF: usize = 1;
const CONTAINER: usize = 2;
const PARAM: usize = 3;
const EVENT: usize = 4;
const INTERFACE: usize = 5;
const NESTED: usize = 6;
const PROPERTY: usize = 7;
const METHOD: usize = 8;
const GENERIC: usize = 9;
const FIELD: usize = 10;
const DEFAULT: usize = 11;
const GENERIC_INST: usize = 12;
const GENERIC_METHOD: usize = 13;
const POINTER: usize = 14;
const INVOKER: usize = 15;
const ADJUSTOR: usize = 16;

/// bytes per index, by kind. 0 = don't know yet
pub type Sizes = [usize; KINDS];

/// (kind, first layout that shrinks it, sections it counts). no sections = the target isn't in this file
const SHRINKS: [(usize, u32, &[&str]); KINDS] = [
    (TYPE, 380, &[]),
    (TYPE_DEF, 380, &["typeDefinitions"]),
    (CONTAINER, 380, &["genericContainers"]),
    (PARAM, 390, &["parameters"]),
    (EVENT, 1040, &["events"]),
    (INTERFACE, 1040, &["interfaceOffsets"]),
    (NESTED, 1040, &["nestedTypes"]),
    (PROPERTY, 1040, &["properties"]),
    (METHOD, 1050, &["methods"]),
    (GENERIC, 1060, &["genericParameters"]),
    (FIELD, 1060, &["fields"]),
    (DEFAULT, 1060, &["defaultValueData"]),
    (GENERIC_INST, 1080, &[]),
    (GENERIC_METHOD, 1080, &["methodSpecsOnGenericType", "genericMethodSpecsOnType", "methodSpecs"]),
    (POINTER, 1080, &[]),
    (INVOKER, 1080, &[]),
    (ADJUSTOR, 1080, &["genericMethodFunctionsAdjusted"]),
];

fn size_for(rows: usize) -> usize {
    match rows {
        0..=0xff => 1,
        0x100..=0xffff => 2,
        _ => 4,
    }
}

impl Schema {
    /// 4 for everything this version doesn't shrink, 0 for the rest
    pub fn unknown_sizes(&self) -> Sizes {
        SHRINKS.map(|s| if self.layout < s.1 { 4 } else { 0 })
    }
    /// index sizes we know for sure once section i is placed. rows(name) = rows in a section placed before
    pub fn decided_by(&self, i: usize, rows: impl Fn(&str) -> usize) -> impl Iterator<Item = (usize, usize)> {
        let name = self.secs[i].name;
        let l = self.layout;
        SHRINKS.iter().filter(move |s| l >= s.1 && s.2.last() == Some(&name)).map(move |s| (s.0, size_for(s.2.iter().map(|n| rows(n)).sum())))
    }
}

/// (name, what the file says, layout). layout = version * 10 + sub version
const KNOWN: [(&str, u32, u32); 16] = [
    ("31", 31, 310), ("29", 29, 290), ("35", 35, 350), ("27", 27, 270), ("24.4", 24, 244), ("24.2", 24, 242), ("24.1", 24, 241),
    ("24.1 (new assemblies)", 24, 2415), ("24.0", 24, 240), ("38", 38, 380), ("39", 39, 390), ("104", 104, 1040), ("105", 105, 1050),
    ("106", 106, 1060), ("107", 107, 1060), ("108", 108, 1080),
];

pub fn supported(ver: u32) -> bool {
    KNOWN.iter().any(|k| k.1 == ver)
}

/// every layout we know. v38+ ones still need their index sizes worked out
pub fn all() -> impl Iterator<Item = Schema> {
    KNOWN.iter().map(|k| build(k.0, k.1, k.2))
}

/// layouts for a file that says it's this version. header(i) = (size, count) of section i
pub fn for_version(ver: u32, header: impl Fn(usize) -> (usize, usize)) -> Vec<Schema> {
    all().filter(|t| t.ver == ver).filter_map(|mut t| {
        if !t.counts {
            return Some(t);
        }
        let mut z = t.unknown_sizes();
        for i in 0..t.secs.len() {
            for (k, size) in t.decided_by(i, |n| header(t.sec(n).unwrap()).1) {
                z[k] = size;
            }
        }
        // the rest has to come out of how wide some row is. order matters, each one needs the ones before
        for (kind, sec) in [(TYPE, "interfaceOffsets"), (INVOKER, "invokerIndices"), (GENERIC_INST, "genericMethodSpecsOnType"), (POINTER, "genericMethodFunctions")] {
            if z[kind] != 0 {
                continue;
            }
            let i = t.sec(sec)?;
            let (size, rows) = header(i);
            let known = t.secs[i].resize(&z).stride;
            z[kind] = match size.checked_div(rows) {
                None => 2,
                Some(row) => row.checked_sub(known).filter(|x| matches!(x, 1 | 2 | 4))?,
            };
        }
        t.secs = t.secs.iter().map(|s| s.resize(&z)).collect();
        Some(t)
    }).collect()
}

type Spec = (&'static str, usize, bool, bool, Option<usize>);

fn build(name: &'static str, ver: u32, l: u32) -> Schema {
    // 24.1 + 5: same as 24.1 apart from the assembly rows
    let (l, new_asm) = if l == 2415 { (241, true) } else { (l, l >= 244) };
    let mut secs = vec![];
    // (name, size, is it an index, does this version have it, kind)
    let mut sec = |name, has: bool, cols: &[Spec]| {
        if has {
            let mut at = 0;
            let cols = cols.iter().filter(|c| c.3).map(|&(name, size, index, _, kind)| {
                at += size;
                Col { name, at: at - size, size, index, kind }
            }).collect();
            secs.push(Sec { name, stride: at, cols });
        }
    };
    let i = |name, size| (name, size, true, true, None);
    let n = |name, size| (name, size, false, true, None);
    let to = |name, kind| (name, 4, true, true, Some(kind));
    let when = |has, c: Spec| (c.0, c.1, c.2, has, c.4);
    let bytes = [n("byte", 1)];
    let old_attr = when(l <= 240, i("attribute", 4));
    let rgctx = [when(l <= 241, i("rgctxStart", 4)), when(l <= 241, n("rgctxCount", 4))];
    let token = n("token", 4);

    sec("stringLiteral", true, &[when(l <= 310, n("length", 4)), n("data", 4)]);
    sec("stringLiteralData", true, &bytes);
    sec("string", true, &bytes);
    sec("events", true, &[i("name", 4), to("type", TYPE), to("add", METHOD), to("remove", METHOD), to("raise", METHOD), old_attr, token]);
    sec("properties", true, &[i("name", 4), to("get", METHOD), to("set", METHOD), n("attrs", 4), old_attr, token]);
    sec("methods", true, &[
        i("name", 4), to("owner", TYPE_DEF), to("return", TYPE), when(l >= 310, n("returnToken", 4)), to("params", PARAM), old_attr,
        to("container", CONTAINER), when(l <= 241, i("method", 4)), when(l <= 241, i("invoker", 4)), when(l <= 241, i("wrapper", 4)),
        rgctx[0], rgctx[1], token, n("flags", 2), n("implFlags", 2), n("slot", 2), n("paramCount", 2),
    ]);
    sec("parameterDefaultValues", true, &[to("owner", PARAM), to("type", TYPE), to("data", DEFAULT)]);
    sec("fieldDefaultValues", true, &[to("owner", FIELD), to("type", TYPE), to("data", DEFAULT)]);
    sec("defaultValueData", true, &bytes);
    sec("fieldMarshaledSizes", true, &[to("owner", FIELD), to("type", TYPE), n("size", 4)]);
    sec("parameters", true, &[i("name", 4), token, old_attr, to("type", TYPE)]);
    sec("fields", true, &[i("name", 4), to("type", TYPE), old_attr, token]);
    sec("genericParameters", true, &[to("owner", CONTAINER), i("name", 4), n("constraints", 2), n("constraintCount", 2), n("num", 2), n("flags", 2)]);
    sec("genericParameterConstraints", true, &[to("type", TYPE)]);
    sec("genericContainers", true, &[
        i("owner", 4), n("argc", if l >= 1060 { 2 } else { 4 }), n("isMethod", if l >= 1060 { 1 } else { 4 }), to("start", GENERIC),
    ]);
    sec("nestedTypes", true, &[i("type", 4)]);
    sec("interfaces", true, &[to("type", TYPE)]);
    sec("vtableMethods", true, &[n("method", 4)]);
    sec("interfaceOffsets", true, &[to("type", TYPE), n("offset", 4)]);
    sec("typeDefinitions", true, &[
        i("name", 4), i("namespace", 4), old_attr, to("byval", TYPE), when(l <= 244, i("byref", 4)), to("declaring", TYPE), to("parent", TYPE),
        when(l <= 310, i("element", 4)), rgctx[0], rgctx[1], to("container", CONTAINER), n("flags", 4), to("fields", FIELD), to("methods", METHOD),
        to("events", EVENT), to("properties", PROPERTY), to("nestedTypes", NESTED), to("interfaces", INTERFACE), i("vtableMethods", 4),
        to("interfaceOffsets", INTERFACE), n("methodCount", 2), n("propertyCount", 2), n("fieldCount", 2), n("eventCount", 2), n("nestedCount", 2),
        n("vtableCount", 2), n("interfaceCount", 2), n("interfaceOffsetCount", 2), n("bits", 4), token,
    ]);
    sec("rgctxEntries", l <= 241, &[n("kind", 4), i("data", 4)]);
    sec("typeInlineArrays", l >= 1040, &[to("type", TYPE), n("length", 4)]);
    sec("images", true, &[
        i("name", 4), i("assembly", 4), to("types", TYPE_DEF), n("typeCount", 4), to("exports", TYPE_DEF), n("exportCount", 4), to("entry", METHOD), token,
        when(l >= 241, i("attributes", 4)), when(l >= 241, n("attributeCount", 4)), when(l >= 1080, n("invokers", 4)), when(l >= 1080, i("rgctx", 4)),
        when(l >= 1080, n("rgctxCount", 4)), when(l >= 1080, to("staticCtors", TYPE_DEF)), when(l >= 1080, n("staticCtorCount", 4)),
    ]);
    sec("assemblies", true, &[
        i("image", 4), when(l >= 241, token), when(l >= 380, n("moduleToken", 4)), old_attr, i("refs", 4), n("refCount", 4), i("name", 4), i("culture", 4),
        when(!new_asm, i("hash", 4)), i("publicKey", 4), n("hashAlg", 4), n("hashLen", 4), n("flags", 4), n("major", 4), n("minor", 4), n("build", 4),
        n("revision", 4), n("keyToken", 4), n("keyToken2", 4),
    ]);
    sec("metadataUsageLists", l <= 244, &[n("start", 4), n("count", 4)]);
    sec("metadataUsagePairs", l <= 244, &[n("slot", 4), n("source", 4)]);
    sec("fieldRefs", true, &[to("type", TYPE), to("field", FIELD)]);
    sec("referencedAssemblies", true, &[i("assembly", 4)]);
    sec("attributesInfo", l < 290, &[when(l >= 241, token), n("start", 4), n("count", 4)]);
    sec("attributeTypes", l < 290, &[i("type", 4)]);
    sec("attributeData", l >= 290, &bytes);
    sec("attributeDataRange", l >= 290, &[token, n("start", 4)]);
    sec("unresolvedCallTypes", true, &[to("type", TYPE)]);
    sec("unresolvedCallRanges", true, &[n("start", 4), n("count", 4)]);
    sec("windowsRuntimeTypeNames", true, &[i("name", 4), to("type", TYPE)]);
    sec("windowsRuntimeStrings", l >= 270, &bytes);
    sec("exportedTypeDefinitions", true, &[i("type", 4)]);
    sec("methodSpecsOnGenericType", l >= 1080, &[to("method", METHOD), to("inst", GENERIC_INST)]);
    sec("genericMethodSpecsOnType", l >= 1080, &[to("method", METHOD), to("inst", GENERIC_INST)]);
    sec("methodSpecs", l >= 1080, &[to("method", METHOD), to("classInst", GENERIC_INST), to("inst", GENERIC_INST)]);
    sec("genericMethodFunctions", l >= 1080, &[to("spec", GENERIC_METHOD), to("pointer", POINTER), to("invoker", INVOKER)]);
    sec("genericMethodFunctionsAdjusted", l >= 1080, &[to("spec", GENERIC_METHOD), to("pointer", POINTER), to("invoker", INVOKER), to("adjustor", ADJUSTOR)]);
    sec("invokerIndices", l >= 1080, &[to("invoker", INVOKER)]);
    sec("rgctxRanges", l >= 1080, &[token, n("start", 4), n("count", 4)]);
    sec("rgctxValues", l >= 1080, &[n("kind", 1), n("data", 4)]);
    sec("staticConstructors", l >= 1080, &[to("type", TYPE_DEF)]);
    Schema { name, ver, counts: l >= 380, secs, layout: l }
}
