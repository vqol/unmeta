//! il2cpp.h: what every class in the game looks like inside, for ghidra's "Parse C Source". the names are the ones
//! script.json uses. everything is packed and every gap is written out, so a field can only be where the lib says it is.
//! what we don't know is left as a gap or as a struct with nothing in it, never filled in with a guess
use super::*;

/// no game has more than this, a broken one could ask for a lot more
const MOST_FIELDS: usize = 4_000_000;
const DEEP: u32 = 32;

struct Header<'a, 'b> {
    l: &'a Linked<'b>,
    t: &'a Types,
    /// type definition -> what it's called in c, without the _o
    structs: Vec<String>,
    /// name -> what it is, spelled out. None = two different things ended up with the same name
    seen: HashMap<String, Option<String>>,
    /// the ones that have their `_c` already
    classes: HashSet<String>,
    /// still to be written down: name, what it is, where its type is
    todo: Vec<(String, Kind, u64)>,
    /// struct name -> how big it came out. None = in the middle of it, or nobody knows
    values: HashMap<String, Option<u32>>,
    typedefs: String,
    /// structs that sit inside others have to come before them
    first: String,
    rest: String,
    fields: usize,
}

#[derive(Clone, Copy)]
enum Kind {
    Object,
    Value,
    Array,
}

/// one thing in a struct
struct Field {
    at: u32,
    name: u32,
    of: u64,
    /// what's in the <> of the class it's from
    put: Vec<u64>,
}

impl Linked<'_> {
    /// None = we don't know il2cpp's types
    pub fn header(&self) -> Option<String> {
        let t = self.types.as_ref()?;
        let mut h = Header { l: self, t, structs: self.struct_names(), seen: HashMap::new(), classes: HashSet::new(), todo: vec![], values: HashMap::new(), typedefs: String::new(), first: String::new(), rest: String::new(), fields: 0 };
        // every class, and everything il2cpp has a type for: List<int>, Coin[] and so on
        for (d, [byval]) in self.s.rows("typeDefinitions", ["byval"]).enumerate() {
            if let Some(at) = self.type_place(byval) {
                h.want(at);
            }
            // int and object don't get a struct that way, script.json still points at their class
            let name = h.structs[d].clone();
            h.class(&name, d as u32, false);
        }
        for i in 0..t.count {
            if let Some(at) = follow(self.b, t.at + i * 8) {
                h.want(at);
            }
        }
        // writing one down can turn up more
        while let Some((name, kind, at)) = h.todo.pop() {
            match kind {
                Kind::Object => h.object(&name, at),
                Kind::Value => {
                    h.value(&name, at, 0);
                }
                Kind::Array => h.array(&name, at),
            }
        }
        Some(format!("{START}{}\n{}\n{}\n#pragma pack(pop)\n", h.typedefs, h.first, h.rest))
    }
}

const START: &str = "// what the classes of this game look like inside, made by unmeta. the names are the ones in script.json
#pragma pack(push, 1)
typedef signed char int8_t;
typedef unsigned char uint8_t;
typedef short int16_t;
typedef unsigned short uint16_t;
typedef int int32_t;
typedef unsigned int uint32_t;
typedef long long int64_t;
typedef unsigned long long uint64_t;
typedef long long intptr_t;
typedef unsigned long long uintptr_t;
typedef unsigned char bool;

typedef struct Il2CppClass Il2CppClass;
typedef struct MethodInfo MethodInfo;
typedef struct Il2CppType Il2CppType;
struct Il2CppType { void *data; uint32_t bits; };
typedef struct Il2CppObject Il2CppObject;
struct Il2CppObject { Il2CppClass *klass; void *monitor; };
typedef struct System_String_o System_String_o;
struct System_String_o { Il2CppClass *klass; void *monitor; int32_t length; uint16_t chars[1]; };
";

impl Header<'_, '_> {
    fn kind_of(&self, at: u64) -> u32 {
        u32at(self.l.b, at as usize + 8) >> 16 & 0xff
    }

    /// what's in the <> of a type. None = not one of those
    fn put(&self, at: u64) -> Option<Vec<u64>> {
        if self.kind_of(at) == 0x15 { self.l.args(at, &[]) } else { Some(vec![]) }
    }

    fn is_enum(&self, d: u32) -> Option<bool> {
        Some(self.l.s.row("typeDefinitions", d, ["bits"])?[0] & 2 != 0)
    }

    /// the number an enum is
    fn under(&self, d: u32) -> Option<u64> {
        let [f] = self.l.s.row("typeDefinitions", d, ["fields"])?;
        self.l.type_place(self.l.s.row("fields", f, ["type"])?[0])
    }

    /// the struct this type needs. gives its name, and writes it down later
    fn want(&mut self, at: u64) -> Option<String> {
        let kind = match self.kind_of(at) {
            // struct or class: the same bit the field offsets go by
            0x11 | 0x12 | 0x15 => {
                let d = self.l.def_of(self.t, at)?;
                if self.l.s.row("typeDefinitions", d, ["bits"])?[0] & 1 != 0 { Kind::Value } else { Kind::Object }
            }
            0x14 | 0x1d => Kind::Array,
            _ => return None,
        };
        let name = self.l.c_struct(at, &self.structs, 16)?;
        // `ref Coin` is still a Coin, and an int[,] looks the same inside as an int[]
        let of = if matches!(kind, Kind::Array) { self.l.inside(at)? } else { at };
        let spelled = self.l.spell(self.t, of, &Cell::new(100));
        let spelled = ["ref ", "out ", "in "].iter().find_map(|w| spelled.strip_prefix(w)).unwrap_or(&spelled).to_string();
        let key = name.clone() + if matches!(kind, Kind::Array) { "[]" } else { "" };
        match self.seen.get_mut(&key) {
            None => {
                self.seen.insert(key, Some(spelled));
                if name != "System_String" || !matches!(kind, Kind::Object) {
                    let end = if matches!(kind, Kind::Array) { "" } else { "_o" };
                    if !end.is_empty() {
                        let _ = writeln!(self.typedefs, "typedef struct {name}_o {name}_o;");
                    }
                    self.todo.push((name.clone(), kind, at));
                }
                // script.json also points at the class itself
                if matches!(kind, Kind::Array) {
                    let _ = writeln!(self.typedefs, "typedef struct {name} {name};");
                } else if let Some(d) = self.l.def_of(self.t, at) {
                    self.class(&name, d, self.kind_of(at) == 0x15);
                }
            }
            // List<A.B> and List<A_B> are the same name in c. then nobody gets to say what's in it
            Some(old) => {
                if old.as_ref().is_some_and(|o| *o != spelled) {
                    *old = None;
                }
            }
        }
        Some(name)
    }

    /// what a field or a thing in an array is in c, and how big. None = don't know
    fn c(&mut self, at: u64, put: &[u64], deep: u32) -> Option<(String, u32)> {
        if deep > DEEP {
            return None;
        }
        let bits = u32at(self.l.b, at as usize + 8);
        if bits & self.t.by_ref != 0 {
            return Some(("void *".into(), 8));
        }
        let some = |t: &str, n: u32| Some((t.into(), n));
        match self.kind_of(at) {
            1 | 0x16 => None,
            2 => some("bool ", 1),
            3 | 7 => some("uint16_t ", 2),
            4 => some("int8_t ", 1),
            5 => some("uint8_t ", 1),
            6 => some("int16_t ", 2),
            8 => some("int32_t ", 4),
            9 => some("uint32_t ", 4),
            0xa => some("int64_t ", 8),
            0xb => some("uint64_t ", 8),
            0xc => some("float ", 4),
            0xd => some("double ", 8),
            0xe => some("System_String_o *", 8),
            0x18 => some("intptr_t ", 8),
            0x19 => some("uintptr_t ", 8),
            0x1c => some("Il2CppObject *", 8),
            0x13 => {
                let [n] = self.l.s.row("genericParameters", u64at(self.l.b, at as usize) as u32, ["num"])?;
                self.c(*put.get(n as usize)?, &[], deep + 1)
            }
            0x0f => some("void *", 8),
            0x14 | 0x1d => Some(match Some(at).filter(|a| !self.l.open(*a, 0)).and_then(|a| self.want(a)) {
                Some(n) => (n + " *", 8),
                None => ("void *".into(), 8),
            }),
            k @ (0x11 | 0x12 | 0x15) => {
                let d = self.l.def_of(self.t, at)?;
                if self.l.s.row("typeDefinitions", d, ["bits"])?[0] & 1 == 0 {
                    // with a T of the class around it in there we don't have a name for it
                    let name = Some(at).filter(|a| k != 0x15 || !self.l.open(*a, 0)).and_then(|a| self.want(a));
                    return Some(name.map_or(("void *".into(), 8), |n| (n + "_o *", 8)));
                }
                if self.is_enum(d)? {
                    return self.c(self.under(d)?, &[], deep + 1);
                }
                if k == 0x15 && self.l.open(at, 0) {
                    return None;
                }
                let name = self.want(at)?;
                let size = self.value(&name, at, deep + 1)?;
                Some((name + "_o ", size))
            }
            _ => None,
        }
    }

    /// every field of a class and the ones it's made from. None = can't tell where they are
    fn all_fields(&mut self, d: u32, put: Vec<u64>) -> Option<Vec<Field>> {
        let (l, t) = (self.l, self.t);
        let (mut all, mut d, mut put) = (vec![], d, put);
        for _ in 0..DEEP {
            let [first, n, parent, bits, container] = l.s.row("typeDefinitions", d, ["fields", "fieldCount", "parent", "bits", "container"])?;
            // with something in the <> the lib has no list, we work it out the way il2cpp does
            if !put.is_empty() {
                if !*l.lays.get_or_init(|| matches!(l.lays(), (1.., 0))) {
                    return None;
                }
                let (laid, ..) = l.laid(d, &put, 0)?;
                self.fields += laid.len();
                if self.fields > MOST_FIELDS {
                    return None;
                }
                // that goes all the way up, we only need to know whose <> each field is under
                let mut levels = vec![(first, n, put.clone())];
                let (mut up, mut args) = (parent, put);
                while levels.len() < DEEP as usize && bits & 1 == 0 {
                    let Some(at) = l.type_place(up).filter(|at| self.kind_of(*at) != 0x1c) else { break };
                    args = if self.kind_of(at) == 0x15 { l.args(at, &args)? } else { vec![] };
                    let [first, n, parent] = l.s.row("typeDefinitions", l.def_of(t, at)?, ["fields", "fieldCount", "parent"])?;
                    levels.push((first, n, args.clone()));
                    up = parent;
                }
                for (at, of, f) in laid {
                    let put = levels.iter().find(|x| f.checked_sub(x.0).is_some_and(|k| k < x.1))?.2.clone();
                    all.push(Field { at, name: f, of, put });
                }
                return Some(all);
            }
            // a generic one on its own has no places, every <int> or <string> has different ones
            if container != NONE {
                return Some(all);
            }
            let places = follow(l.b, t.offsets + d as u64 * 8);
            for k in 0..n {
                let Some((f, [of])) = first.checked_add(k).and_then(|f| Some((f, l.s.row("fields", f, ["type"])?))) else { break };
                if l.bits(of) & 0x50 != 0 {
                    continue;
                }
                let at = u32at(l.b, usize::try_from(places? + k as u64 * 4).ok().filter(|p| p + 4 <= l.b.len())?);
                // a struct gets counted from the start of a boxed one
                let at = at.checked_sub(16 * (bits & 1)).filter(|a| *a < 1 << 20 && (bits & 1 != 0 || *a >= 16));
                if let (Some(at), Some(of)) = (at, l.type_place(of)) {
                    all.push(Field { at, name: f, of, put: vec![] });
                }
                self.fields += 1;
                if self.fields > MOST_FIELDS {
                    return None;
                }
            }
            if bits & 1 != 0 {
                break;
            }
            let Some(up) = l.type_place(parent).filter(|at| matches!(self.kind_of(*at), 0x12 | 0x15)) else { break };
            put = if self.kind_of(up) == 0x15 { l.args(up, &[])? } else { vec![] };
            d = l.def_of(t, up)?;
        }
        Some(all)
    }

    /// the inside of a struct. gives how big it came out. from = where the first one can be
    fn body(&mut self, fields: Vec<Field>, from: u32, deep: u32) -> (String, u32) {
        let mut all: Vec<(u32, String, Option<(String, u32)>)> = vec![];
        let mut used: HashSet<String> = ["klass", "monitor"].map(String::from).into();
        // the next number to try for a name that's taken
        let mut next: HashMap<String, u32> = HashMap::new();
        for f in fields {
            let n = self.l.s.row("fields", f.name, ["name"]).map_or(String::new(), |r| c_name(&self.l.s.string(r[0])));
            let n = if n.is_empty() { "_".into() } else { n };
            let mut name = n.clone();
            while !used.insert(name.clone()) {
                let k = next.entry(n.clone()).or_default();
                *k += 1;
                name = format!("{n}_{k}");
            }
            // when we can't name what's in it we might still know how big it is
            let what = self.c(f.of, &f.put, deep).or_else(|| Some(("?".into(), self.l.room(f.of, &f.put, 0)?.0)));
            all.push((f.at, name, what));
        }
        all.sort_by_key(|f| f.0);
        let (mut out, mut end) = (String::new(), from);
        let gap = |out: &mut String, end: u32, to: u32| {
            if to > end {
                let _ = writeln!(out, "    uint8_t _gap_{end:x}[{}];", to - end);
            }
        };
        for i in 0..all.len() {
            let (at, name, what) = &all[i];
            if *at < end {
                let _ = writeln!(out, "    // {name} is at {at:#x} too, on top of the one before");
                continue;
            }
            gap(&mut out, end, *at);
            // never let one run into the next
            let room = all[i + 1..].iter().map(|f| f.0).find(|n| n > at).map(|n| n - at);
            let (line, size) = match what {
                Some((c, size)) if c != "?" && room.is_none_or(|r| *size <= r) => (format!("{c}{name};"), *size),
                Some((_, size)) => {
                    let size = room.map_or(*size, |r| r.min(*size)).max(1);
                    (format!("uint8_t {name}[{size}];"), size)
                }
                None => (format!("uint8_t {name};"), 1),
            };
            let _ = writeln!(out, "    {line} // {at:#x}{}", if what.is_none() { ", how big it is we don't know" } else { "" });
            end = at.saturating_add(size);
        }
        (out, end)
    }

    /// a struct that sits inside of whatever has it. writes it down and gives its size
    fn value(&mut self, name: &str, at: u64, deep: u32) -> Option<u32> {
        if let Some(size) = self.values.get(name) {
            return *size;
        }
        self.values.insert(name.into(), None);
        if deep > DEEP || self.seen.get(name).is_some_and(Option::is_none) {
            return None;
        }
        let (l, t) = (self.l, self.t);
        let (d, put) = (l.def_of(t, at)?, self.put(at)?);
        if self.is_enum(d)? || put.is_empty() && l.s.row("typeDefinitions", d, ["container"])?[0] != NONE {
            return None;
        }
        // how big il2cpp says it is
        let size = if put.is_empty() {
            let p = follow(l.b, t.sizes + d as u64 * 8).filter(|p| p + 4 <= l.b.len() as u64)?;
            u32at(l.b, p as usize).checked_sub(16).filter(|s| *s < 1 << 20)?
        } else {
            if !*l.lays.get_or_init(|| matches!(l.lays(), (1.., 0))) {
                return None;
            }
            l.laid(d, &put, 0)?.1
        };
        let fields = self.all_fields(d, put)?;
        let (mut body, end) = self.body(fields, 0, deep);
        if end > size || size == 0 {
            return None;
        }
        if size > end {
            let _ = writeln!(body, "    uint8_t _gap_{end:x}[{}];", size - end);
        }
        let _ = writeln!(self.first, "struct {name}_o {{\n{body}}};");
        self.values.insert(name.into(), Some(size));
        Some(size)
    }

    /// an object of a class: il2cpp's two pointers, then the fields
    fn object(&mut self, name: &str, at: u64) {
        if self.seen.get(name).is_some_and(Option::is_none) {
            return;
        }
        let Some((d, put)) = self.l.def_of(self.t, at).zip(self.put(at)) else { return };
        let fields = self.all_fields(d, put).unwrap_or_default();
        let (body, _) = self.body(fields, 16, 0);
        let _ = writeln!(self.rest, "struct {name}_o {{\n    {name}_c *klass;\n    void *monitor;\n{body}}};");
    }

    fn array(&mut self, name: &str, at: u64) {
        if self.seen.get(&format!("{name}[]")).is_some_and(Option::is_none) {
            return;
        }
        let item = self.l.inside(at).and_then(|of| self.c(of, &[], 0));
        // a real one is as long as it is, this is how il2cppdumper says that too
        let item = item.map_or(String::new(), |(c, _)| format!("    {c}m_Items[65535]; // 0x20\n"));
        let _ = writeln!(self.rest, "struct {name} {{\n    Il2CppClass *klass;\n    void *monitor;\n    void *bounds;\n    uintptr_t max_length;\n{item}}};");
    }

    /// the class itself. all we know in there is where it says where the statics are. filled = it has something in the <>
    fn class(&mut self, name: &str, d: u32, filled: bool) {
        if !self.classes.insert(name.into()) {
            return;
        }
        let _ = writeln!(self.typedefs, "typedef struct {name}_c {name}_c;");
        let Some([first, n, container]) = self.l.s.row("typeDefinitions", d, ["fields", "fieldCount", "container"]) else { return };
        // ones with <> keep theirs somewhere we'd have to work out
        let places = follow(self.l.b, self.t.offsets + d as u64 * 8).filter(|_| container == NONE && !filled);
        let mut fields = vec![];
        for k in 0..n.min(4096) {
            let Some((f, [of])) = first.checked_add(k).and_then(|f| Some((f, self.l.s.row("fields", f, ["type"])?))) else { break };
            let Some(places) = places.filter(|_| self.l.bits(of) & 0x50 == 0x10) else { continue };
            let Some(p) = usize::try_from(places + k as u64 * 4).ok().filter(|p| p + 4 <= self.l.b.len()) else { break };
            // the ones every thread has its own of say -1
            if let Some(of) = self.l.type_place(of).filter(|_| u32at(self.l.b, p) < 1 << 20) {
                fields.push(Field { at: u32at(self.l.b, p), name: f, of, put: vec![] });
            }
        }
        let mut kind = "void".to_string();
        if !fields.is_empty() {
            let (body, _) = self.body(fields, 0, 0);
            kind = format!("struct {name}_statics");
            let _ = writeln!(self.rest, "{kind} {{\n{body}}};");
        }
        let _ = writeln!(self.rest, "struct {name}_c {{\n    uint8_t _il2cpp[{}];\n    {kind} *static_fields;\n}};", self.l.class_places().0);
    }
}
