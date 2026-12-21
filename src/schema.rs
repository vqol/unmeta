//! what every metadata version looks like: which sections, in what order, and what's in a row
//!
//! v38+ shrinks indexes to 1 or 2 bytes when the thing they point at is small, so rows change size per game

pub struct Col {
    pub name: &'static str,
    pub at: usize,
    pub size: usize,
    /// all ones means "none" no matter how small it got
    index: bool,
}

impl Col {
    pub fn get(&self, row: &[u8]) -> u32 {
        let v = row[self.at..self.at + self.size].iter().rev().fold(0, |v, b| v << 8 | *b as u32);
        if self.index && v == u32::MAX >> (32 - self.size * 8) { u32::MAX } else { v }
    }
}

pub struct Sec {
    pub name: &'static str,
    /// bytes per row. 0 = we only know it's rows of something
    pub stride: usize,
    pub cols: Vec<Col>,
}

impl Sec {
    pub fn col(&self, name: &str) -> Option<&Col> {
        self.cols.iter().find(|c| c.name == name)
    }
}

pub struct Schema {
    /// 24 has a few layouts that all just say 24 in the file
    pub name: &'static str,
    pub ver: u32,
    /// header has a row count per section, not just offset + size
    pub counts: bool,
    pub secs: Vec<Sec>,
}

impl Schema {
    pub fn header_len(&self) -> usize {
        8 + self.secs.len() * if self.counts { 12 } else { 8 }
    }
    pub fn sec(&self, name: &str) -> Option<usize> {
        self.secs.iter().position(|s| s.name == name)
    }
}

/// index sizes in bytes
#[derive(Clone, Copy)]
struct Sizes {
    ty: usize,
    type_def: usize,
    container: usize,
    param: usize,
    event: usize,
    interface: usize,
    nested: usize,
    property: usize,
    method: usize,
    generic: usize,
    field: usize,
    default: usize,
}

const WIDE: Sizes = Sizes { ty: 4, type_def: 4, container: 4, param: 4, event: 4, interface: 4, nested: 4, property: 4, method: 4, generic: 4, field: 4, default: 4 };

/// (name, what the file says, layout). layout = version * 10 + sub version
const KNOWN: [(&str, u32, u32); 16] = [
    ("31", 31, 310), ("29", 29, 290), ("35", 35, 350), ("27", 27, 270), ("24.4", 24, 244), ("24.2", 24, 242), ("24.1", 24, 241),
    ("24.1 (new assemblies)", 24, 2415), ("24.0", 24, 240), ("38", 38, 380), ("39", 39, 390), ("104", 104, 1040), ("105", 105, 1050),
    ("106", 106, 1060), ("107", 107, 1060), ("108", 108, 1080),
];

pub fn supported(ver: u32) -> bool {
    KNOWN.iter().any(|k| k.1 == ver)
}

/// every layout that doesn't need the header to know its row sizes
pub fn fixed() -> impl Iterator<Item = Schema> {
    KNOWN.iter().filter(|k| k.1 < 38).map(|k| build(k.0, k.1, k.2, WIDE))
}

/// layouts for a file that says it's this version. header(i) = (size, count) of section i
pub fn for_version(ver: u32, header: impl Fn(usize) -> (usize, usize)) -> Vec<Schema> {
    KNOWN.iter().filter(|k| k.1 == ver).filter_map(|&(name, ver, l)| {
        if ver < 38 {
            return Some(build(name, ver, l, WIDE));
        }
        let wide = build(name, ver, l, WIDE);
        let need = |sec: &str, since: u32| {
            if l < since {
                return 4;
            }
            match header(wide.sec(sec).unwrap()).1 {
                0..=0xff => 1,
                0x100..=0xffff => 2,
                _ => 4,
            }
        };
        // nothing in here says how many il2cpp types there are, but interface offsets are just a type + 4 bytes
        let (size, n) = header(wide.sec("interfaceOffsets")?);
        let ty = size.checked_div(n)?.checked_sub(4).filter(|x| matches!(x, 1 | 2 | 4) && (x + 4) * n == size)?;
        Some(build(name, ver, l, Sizes {
            ty,
            type_def: need("typeDefinitions", 380),
            container: need("genericContainers", 380),
            param: need("parameters", 390),
            event: need("events", 1040),
            interface: need("interfaceOffsets", 1040),
            nested: need("nestedTypes", 1040),
            property: need("properties", 1040),
            method: need("methods", 1050),
            generic: need("genericParameters", 1060),
            field: need("fields", 1060),
            default: need("defaultValueData", 1060),
        }))
    }).collect()
}

fn build(name: &'static str, ver: u32, l: u32, z: Sizes) -> Schema {
    // 24.1 + 5: same as 24.1 apart from the assembly rows
    let (l, new_asm) = if l == 2415 { (241, true) } else { (l, l >= 244) };
    let mut secs = vec![];
    // (name, size, is it an index, does this version have it)
    let mut sec = |name, has: bool, cols: &[(&'static str, usize, bool, bool)]| {
        if has {
            let mut at = 0;
            let cols = cols.iter().filter(|c| c.3).map(|&(name, size, index, _)| {
                at += size;
                Col { name, at: at - size, size, index }
            }).collect();
            secs.push(Sec { name, stride: at, cols });
        }
    };
    let i = |name, size| (name, size, true, true);
    let n = |name, size| (name, size, false, true);
    let when = |has, c: (&'static str, usize, bool, bool)| (c.0, c.1, c.2, has);
    let bytes = [n("byte", 1)];
    let old_attr = when(l <= 240, i("attribute", 4));
    let rgctx = [when(l <= 241, i("rgctxStart", 4)), when(l <= 241, n("rgctxCount", 4))];
    let token = n("token", 4);

    sec("stringLiteral", true, &[when(l <= 310, n("length", 4)), n("data", 4)]);
    sec("stringLiteralData", true, &bytes);
    sec("string", true, &bytes);
    sec("events", true, &[i("name", 4), i("type", z.ty), i("add", z.method), i("remove", z.method), i("raise", z.method), old_attr, token]);
    sec("properties", true, &[i("name", 4), i("get", z.method), i("set", z.method), n("attrs", 4), old_attr, token]);
    sec("methods", true, &[
        i("name", 4), i("owner", z.type_def), i("return", z.ty), when(l >= 310, n("returnToken", 4)), i("params", z.param), old_attr,
        i("container", z.container), when(l <= 241, i("method", 4)), when(l <= 241, i("invoker", 4)), when(l <= 241, i("wrapper", 4)),
        rgctx[0], rgctx[1], token, n("flags", 2), n("implFlags", 2), n("slot", 2), n("paramCount", 2),
    ]);
    sec("parameterDefaultValues", true, &[i("owner", z.param), i("type", z.ty), i("data", z.default)]);
    sec("fieldDefaultValues", true, &[i("owner", z.field), i("type", z.ty), i("data", z.default)]);
    sec("defaultValueData", true, &bytes);
    sec("fieldMarshaledSizes", true, &[i("owner", z.field), i("type", z.ty), n("size", 4)]);
    sec("parameters", true, &[i("name", 4), token, old_attr, i("type", z.ty)]);
    sec("fields", true, &[i("name", 4), i("type", z.ty), old_attr, token]);
    sec("genericParameters", true, &[i("owner", z.container), i("name", 4), n("constraints", 2), n("constraintCount", 2), n("num", 2), n("flags", 2)]);
    sec("genericParameterConstraints", true, &[i("type", z.ty)]);
    sec("genericContainers", true, &[
        i("owner", 4), n("argc", if l >= 1060 { 2 } else { 4 }), n("isMethod", if l >= 1060 { 1 } else { 4 }), i("start", z.generic),
    ]);
    sec("nestedTypes", true, &[i("type", 4)]);
    sec("interfaces", true, &[i("type", z.ty)]);
    sec("vtableMethods", true, &[n("method", 4)]);
    sec("interfaceOffsets", true, &[i("type", z.ty), n("offset", 4)]);
    sec("typeDefinitions", true, &[
        i("name", 4), i("namespace", 4), old_attr, i("byval", z.ty), when(l <= 244, i("byref", 4)), i("declaring", z.ty), i("parent", z.ty),
        when(l <= 310, i("element", 4)), rgctx[0], rgctx[1], i("container", z.container), n("flags", 4), i("fields", z.field), i("methods", z.method),
        i("events", z.event), i("properties", z.property), i("nestedTypes", z.nested), i("interfaces", z.interface), i("vtableMethods", 4),
        i("interfaceOffsets", z.interface), n("methodCount", 2), n("propertyCount", 2), n("fieldCount", 2), n("eventCount", 2), n("nestedCount", 2),
        n("vtableCount", 2), n("interfaceCount", 2), n("interfaceOffsetCount", 2), n("bits", 4), token,
    ]);
    sec("rgctxEntries", l <= 241, &[n("kind", 4), i("data", 4)]);
    sec("typeInlineArrays", l >= 1040, &[i("type", z.ty), n("length", 4)]);
    sec("images", true, &[
        i("name", 4), i("assembly", 4), i("types", z.type_def), n("typeCount", 4), i("exports", z.type_def), n("exportCount", 4), i("entry", z.method), token,
        when(l >= 241, i("attributes", 4)), when(l >= 241, n("attributeCount", 4)), when(l >= 1080, n("invokers", 4)), when(l >= 1080, i("rgctx", 4)),
        when(l >= 1080, n("rgctxCount", 4)), when(l >= 1080, i("staticCtors", z.type_def)), when(l >= 1080, n("staticCtorCount", 4)),
    ]);
    sec("assemblies", true, &[
        i("image", 4), when(l >= 241, token), when(l >= 380, n("moduleToken", 4)), old_attr, i("refs", 4), n("refCount", 4), i("name", 4), i("culture", 4),
        when(!new_asm, i("hash", 4)), i("publicKey", 4), n("hashAlg", 4), n("hashLen", 4), n("flags", 4), n("major", 4), n("minor", 4), n("build", 4),
        n("revision", 4), n("keyToken", 4), n("keyToken2", 4),
    ]);
    sec("metadataUsageLists", l <= 244, &[n("start", 4), n("count", 4)]);
    sec("metadataUsagePairs", l <= 244, &[n("slot", 4), n("source", 4)]);
    sec("fieldRefs", true, &[i("type", z.ty), i("field", z.field)]);
    sec("referencedAssemblies", true, &[i("assembly", 4)]);
    sec("attributesInfo", l < 290, &[when(l >= 241, token), n("start", 4), n("count", 4)]);
    sec("attributeTypes", l < 290, &[i("type", 4)]);
    sec("attributeData", l >= 290, &bytes);
    sec("attributeDataRange", l >= 290, &[token, n("start", 4)]);
    sec("unresolvedCallTypes", true, &[i("type", z.ty)]);
    sec("unresolvedCallRanges", true, &[n("start", 4), n("count", 4)]);
    sec("windowsRuntimeTypeNames", true, &[i("name", 4), i("type", z.ty)]);
    sec("windowsRuntimeStrings", l >= 270, &bytes);
    sec("exportedTypeDefinitions", true, &[i("type", 4)]);
    for name in ["methodSpecsOnGenericType", "genericMethodSpecsOnType", "methodSpecs", "genericMethodFunctions", "genericMethodFunctionsAdjusted", "invokerIndices"] {
        sec(name, l >= 1080, &[]);
    }
    sec("rgctxRanges", l >= 1080, &[token, n("start", 4), n("count", 4)]);
    sec("rgctxValues", l >= 1080, &[]);
    sec("staticConstructors", l >= 1080, &[i("type", z.type_def)]);
    Schema { name, ver, counts: l >= 380, secs }
}
