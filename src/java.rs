//! the java half of a phone, all made up. a lib can ask it for classes, texts, byte arrays and the files in the app. the app's
//! own java code answers for itself (`dalvik.rs`), the rest gets boring answers. the metadata is still the only file in here
use crate::dalvik::{takes, App, Val};
use crate::emu::{alloc, copy, put, read_file, read_int, State, META};
use crate::phone::Args;
use std::sync::Arc;
use unicorn_engine::{RegisterARM64 as R, Unicorn};

/// JavaVM*, right behind it JNIEnv*, then the two tables they point to
pub const JAVA: u64 = 0x6a00_0000_0000;
pub const SIZE: u64 = 0x3000;
pub const VM: u64 = JAVA;
pub const ENV: u64 = JAVA + 8;
const CODE: u64 = JAVA + 0x1000;
/// where the vm's own funcs start
const VMS: u64 = 256;
/// things a lib can hold on to. nobody looks inside those, so there's no memory behind it
const THINGS: u64 = 0x6b00_0000_0000;
const MOST: usize = 1 << 16;
const LONGEST: u64 = 1 << 20;
/// something that's not important, good enough for anybody who needs an object
const ANY: &str = "android/content/Context";

/// same order as in jni.h
const NAMES: &str = "GetVersion DefineClass FindClass FromReflectedMethod FromReflectedField ToReflectedMethod GetSuperclass IsAssignableFrom ToReflectedField Throw ThrowNew ExceptionOccurred ExceptionDescribe ExceptionClear FatalError PushLocalFrame PopLocalFrame NewGlobalRef DeleteGlobalRef DeleteLocalRef IsSameObject NewLocalRef EnsureLocalCapacity AllocObject NewObject* GetObjectClass IsInstanceOf GetMethodID CallObjectMethod* CallBooleanMethod* CallByteMethod* CallCharMethod* CallShortMethod* CallIntMethod* CallLongMethod* CallFloatMethod* CallDoubleMethod* CallVoidMethod* CallNonvirtualObjectMethod* CallNonvirtualBooleanMethod* CallNonvirtualByteMethod* CallNonvirtualCharMethod* CallNonvirtualShortMethod* CallNonvirtualIntMethod* CallNonvirtualLongMethod* CallNonvirtualFloatMethod* CallNonvirtualDoubleMethod* CallNonvirtualVoidMethod* GetFieldID GetField+ SetField+ GetStaticMethodID CallStaticObjectMethod* CallStaticBooleanMethod* CallStaticByteMethod* CallStaticCharMethod* CallStaticShortMethod* CallStaticIntMethod* CallStaticLongMethod* CallStaticFloatMethod* CallStaticDoubleMethod* CallStaticVoidMethod* GetStaticFieldID GetStaticField+ SetStaticField+ NewString GetStringLength GetStringChars ReleaseStringChars NewStringUTF GetStringUTFLength GetStringUTFChars ReleaseStringUTFChars GetArrayLength NewObjectArray GetObjectArrayElement SetObjectArrayElement NewArray- GetArrayElements- ReleaseArrayElements- GetArrayRegion- SetArrayRegion- RegisterNatives UnregisterNatives MonitorEnter MonitorExit GetJavaVM GetStringRegion GetStringUTFRegion GetPrimitiveArrayCritical ReleasePrimitiveArrayCritical GetStringCritical ReleaseStringCritical NewWeakGlobalRef DeleteWeakGlobalRef ExceptionCheck NewDirectByteBuffer GetDirectBufferAddress GetDirectBufferCapacity GetObjectRefType";
const KINDS: &[u8] = b"LZBCSIJFD";

/// (what it's called, which kind) per slot. * = three ways to hand over the args, + = one per kind, - = same without objects
fn table() -> Vec<(&'static str, u8)> {
    let mut all = vec![("", 0); 4];
    for n in NAMES.split(' ') {
        match n.as_bytes()[n.len() - 1] {
            b'*' => all.extend([0, b'V', b'A'].map(|k| (&n[..n.len() - 1], k))),
            b'+' => all.extend(KINDS.iter().map(|k| (&n[..n.len() - 1], *k))),
            b'-' => all.extend(KINDS[1..].iter().map(|k| (&n[..n.len() - 1], *k))),
            _ => all.push((n, 0)),
        }
    }
    all
}

#[derive(Clone, Debug)]
enum Thing {
    /// com/x/Y
    Class(String),
    Text(Vec<u16>),
    /// the memory is on the heap, so it gets put back between tries like everything else
    Array { kind: u8, at: u64, len: u64 },
    /// a method or a field
    Member { class: String, name: String, sig: String },
    /// the metadata, opened by java
    Stream(u64),
    Buffer(u64, u64),
    Other(String),
}
use Thing::*;

#[derive(Clone)]
pub struct Java {
    pub app: Arc<App>,
    table: Arc<[(&'static str, u8)]>,
    things: Vec<Thing>,
    /// what the lib said java can call: class, name + sig, where
    natives: Vec<(String, String, u64)>,
    thrown: bool,
    /// the first thing we had no answer for
    pub unknown: Option<String>,
}

impl Java {
    pub fn new(app: Arc<App>) -> Java {
        Java { app, table: table().into(), things: vec![], natives: vec![], thrown: false, unknown: None }
    }

    /// back to how it was right after the game started
    pub fn rewind(&mut self, start: &Java) {
        self.things.truncate(start.things.len());
        self.natives.truncate(start.natives.len());
        self.thrown = false;
        self.unknown = None;
    }

    fn add(&mut self, t: Thing) -> u64 {
        if self.things.len() >= MOST {
            return 0;
        }
        self.things.push(t);
        THINGS + self.things.len() as u64 * 16
    }

    fn get(&self, at: u64) -> Option<&Thing> {
        self.things.get(usize::try_from(at.checked_sub(THINGS)? / 16).ok()?.checked_sub(1)?)
    }

    fn text(&self, at: u64) -> Option<&[u16]> {
        if let Some(Text(t)) = self.get(at) { Some(t) } else { None }
    }

    fn dont_know(&mut self, what: String) {
        self.unknown.get_or_insert(what);
    }
}

/// com/x/Y.name(sig) -> Java_com_x_Y_name
fn exported(class: &str, name: &str) -> String {
    let mut out = "Java_".to_string();
    for c in format!("{class}/{name}").chars() {
        match c {
            '/' => out.push('_'),
            '_' => out += "_1",
            c if c.is_ascii_alphanumeric() => out.push(c),
            c => out += &format!("_0{:04x}", c as u32),
        }
    }
    out
}

pub fn map(uc: &mut Unicorn<State>) -> Result<(), String> {
    let er = |x| format!("emulator: {x:?}");
    uc.mem_map(JAVA, SIZE, unicorn_engine::Prot::ALL).map_err(er)?;
    let mut b = vec![0u8; 0x1000];
    let mut word = |at: usize, v: u64| b[at..at + 8].copy_from_slice(&v.to_le_bytes());
    word(0, JAVA + 0x10);
    word(8, JAVA + 0x100);
    (3..8).for_each(|i| word(0x10 + i * 8, CODE + (VMS + i as u64) * 16));
    (4..233).for_each(|i| word(0x100 + i * 8, CODE + i as u64 * 16));
    uc.mem_write(JAVA, &b).map_err(er)?;
    uc.mem_write(CODE, &0xd65f_03c0u32.to_le_bytes().repeat((SIZE as usize - 0x1000) / 4)).map_err(er)
}

/// java's side of the start: everybody's JNI_OnLoad, then what the app's own code tells its libs. (where, what goes in)
pub fn starts(uc: &mut Unicorn<State>, base: u64) -> Vec<(u64, Vec<u64>)> {
    let libs = uc.get_data().libs.clone();
    // the game itself is the first one, the others have to be ready for it
    libs.iter().rev().filter_map(|l| l.1.get("JNI_OnLoad")).map(|at| (base.wrapping_add(*at), vec![VM, 0])).collect()
}

pub fn told(uc: &mut Unicorn<State>, base: u64) -> Vec<(u64, Vec<u64>)> {
    let (libs, app) = (uc.get_data().libs.clone(), uc.get_data().java.app.clone());
    if !libs.iter().any(|l| l.1.keys().any(|k| k.starts_with("Java_"))) && uc.get_data().java.natives.is_empty() {
        return vec![];
    }
    app.gives().into_iter().filter_map(|((class, name, sig), vals)| {
        let j = &uc.get_data().java;
        let at = j.natives.iter().rev().find(|n| n.0 == class && n.1 == format!("{name}{sig}")).map(|n| n.2);
        let at = at.or_else(|| libs.iter().find_map(|l| l.1.get(&exported(&class, &name))).map(|a| base.wrapping_add(*a)))?;
        let me = uc.get_data_mut().java.add(Class(class));
        let vals = vals.into_iter().map(|v| from_val(uc, v));
        Some((at, [ENV, me].into_iter().chain(vals).collect()))
    }).collect()
}

/// every method the app's java has in one of its libs: where, whose it is, what it takes. the ones that sound like they take a file first
pub fn natives(uc: &mut Unicorn<State>, base: u64) -> Vec<(u64, String, String)> {
    let (libs, app) = (uc.get_data().libs.clone(), uc.get_data().java.app.clone());
    let mut all: Vec<_> = app.natives().into_iter().filter_map(|(class, name, sig)| {
        let j = &uc.get_data().java;
        let at = j.natives.iter().rev().find(|n| n.0 == class && n.1 == format!("{name}{sig}")).map(|n| n.2);
        let at = at.or_else(|| libs.iter().find_map(|l| l.1.get(&exported(&class, &name))).map(|a| base.wrapping_add(*a)))?;
        Some((at, class, sig))
    }).collect();
    all.sort_by_key(|n| !["[B", "Landroid/content/", "Ljava/lang/String;", "Ljava/nio/ByteBuffer;"].iter().any(|k| n.2.contains(k)));
    all
}

/// what such a method gets: the file when it takes bytes, its name when it takes a text
pub fn with_the_file(uc: &mut Unicorn<State>, class: &str, sig: &str, name: &str) -> Vec<u64> {
    let file = uc.get_data().meta.clone();
    let len = file.len() as u64;
    let me = uc.get_data_mut().java.add(Class(class.into()));
    let kinds = takes(sig);
    let bytes = kinds.iter().any(|k| *k == "[B" || k.contains("ByteBuffer"));
    let mut all = vec![ENV, me];
    for k in kinds {
        let v = match k {
            "[B" => {
                let h = array(uc, b'B', len);
                if let Some(&Array { at, .. }) = uc.get_data().java.get(h) {
                    put(uc, at, &file);
                }
                h
            }
            "Ljava/nio/ByteBuffer;" => {
                let at = alloc(uc, len, 16);
                put(uc, at, &file);
                uc.get_data_mut().java.add(Buffer(at, len))
            }
            "Ljava/lang/String;" => uc.get_data_mut().java.add(Text(name.strip_prefix("assets/").unwrap_or(name).encode_utf16().collect())),
            "I" | "J" if bytes => len,
            k if k.starts_with(['L', '[']) => uc.get_data_mut().java.add(Other(ANY.into())),
            _ => 0,
        };
        all.push(v);
    }
    all.truncate(8);
    all
}

/// java calls those itself, so they don't get the same as everybody else. gives back what goes in
pub fn called_by_java(uc: &mut Unicorn<State>, at: u64, base: u64) -> Option<Vec<u64>> {
    let s = uc.get_data_mut();
    let sig = s.java.natives.iter().find(|n| n.2 == at).map(|n| n.1.clone());
    if sig.is_none() && !s.libs.iter().any(|l| l.1.iter().any(|(n, a)| base.wrapping_add(*a) == at && n.starts_with("Java_"))) {
        return None;
    }
    let any = s.java.add(Other(ANY.into()));
    let mut all = vec![ENV, any];
    match sig {
        Some(sig) => all.extend(takes(&sig).iter().map(|k| if k.starts_with(['L', '[']) { any } else { 0 })),
        None => all.extend([any; 6]),
    }
    all.truncate(8);
    Some(all)
}

fn size(kind: u8) -> u64 {
    match kind {
        b'Z' | b'B' => 1,
        b'C' | b'S' => 2,
        b'I' | b'F' => 4,
        _ => 8,
    }
}

fn array(uc: &mut Unicorn<State>, kind: u8, len: u64) -> u64 {
    // everything in it starts as 0, and a new spot on the heap is that already
    match len.checked_mul(size(kind)).map_or(0, |n| alloc(uc, n, 16)) {
        0 => 0,
        at => uc.get_data_mut().java.add(Array { kind, at, len }),
    }
}

fn from_val(uc: &mut Unicorn<State>, v: Val) -> u64 {
    match v {
        Val::Num(n) => n as u64,
        Val::Null => 0,
        Val::Text(t) => uc.get_data_mut().java.add(Text(t)),
        Val::Nums(kind, all) => {
            let h = array(uc, kind, all.len() as u64);
            if let Some(&Array { at, .. }) = uc.get_data().java.get(h) {
                let n = size(kind) as usize;
                put(uc, at, &all.iter().flat_map(|v| v.to_le_bytes()[..n].to_vec()).collect::<Vec<_>>());
            }
            h
        }
    }
}

fn to_val(uc: &Unicorn<State>, v: u64, kind: &str) -> Option<Val> {
    if !kind.starts_with(['L', '[']) {
        let n = v as i64;
        return Some(Val::Num(match kind { "I" => n as i32 as i64, "S" => n as i16 as i64, "B" => n as i8 as i64, "C" => n as u16 as i64, "Z" => n & 1, "J" => n, _ => return None }));
    }
    if v == 0 {
        return Some(Val::Null);
    }
    match uc.get_data().java.get(v)? {
        Text(t) => Some(Val::Text(t.clone())),
        &Array { kind, at, len } if kind != b'L' && len * size(kind) <= LONGEST => {
            let (n, b) = (size(kind) as usize, uc.mem_read_as_vec(at, (len * size(kind)) as usize).ok()?);
            Some(Val::Nums(kind, b.chunks_exact(n).map(|c| {
                let v = c.iter().rev().fold(0u64, |a, b| a << 8 | *b as u64);
                if matches!(kind, b'C' | b'Z') { v as i64 } else { ((v << (64 - 8 * n)) as i64) >> (64 - 8 * n) }
            }).collect()))
        }
        _ => None,
    }
}

/// like read_cstr, but texts can be long
fn words(uc: &Unicorn<State>, at: u64) -> String {
    let mut out = vec![];
    let mut b = [0u8; 1];
    while (out.len() as u64) < LONGEST && uc.mem_read(at.wrapping_add(out.len() as u64), &mut b).is_ok() && b[0] != 0 {
        out.push(b[0]);
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn call(uc: &mut Unicorn<State>, pc: u64) -> Option<u64> {
    let i = (pc - CODE) / 16;
    let x = [R::X1, R::X2, R::X3, R::X4].map(|r| uc.reg_read(r).unwrap_or(0));
    let [a, b, c, d] = x;
    if i >= VMS {
        // GetEnv, AttachCurrentThread, AttachCurrentThreadAsDaemon
        if matches!(i - VMS, 4 | 6 | 7) {
            put(uc, a, &ENV.to_le_bytes());
        }
        return Some(0);
    }
    let (name, kind) = uc.get_data().java.table.get(i as usize).copied()?;
    macro_rules! java { () => { uc.get_data_mut().java } }
    let class_of = |t: &Thing| match t {
        Class(_) => "java/lang/Class".to_string(),
        Text(_) => "java/lang/String".into(),
        Array { kind, .. } => format!("[{}", *kind as char),
        Stream(_) => "java/io/InputStream".into(),
        Buffer(..) => "java/nio/ByteBuffer".into(),
        Member { .. } => "java/lang/reflect/Method".into(),
        Other(c) => c.clone(),
    };
    let index = |v: u64| v as u32 as i32;
    Some(match name {
        "GetVersion" => 0x10006,
        "FindClass" => {
            let n = words(uc, a);
            java!().add(Class(n))
        }
        "GetObjectClass" => {
            let n = class_of(java!().get(a)?);
            java!().add(Class(n))
        }
        "GetSuperclass" => java!().add(Class("java/lang/Object".into())),
        "IsAssignableFrom" | "IsInstanceOf" => 1,
        "IsSameObject" => (a == b) as u64,
        "NewGlobalRef" | "NewLocalRef" | "NewWeakGlobalRef" | "PopLocalFrame" => a,
        "GetObjectRefType" => 1,
        "ExceptionCheck" => java!().thrown as u64,
        "ExceptionOccurred" => if java!().thrown { java!().add(Other("java/lang/Exception".into())) } else { 0 },
        "ExceptionClear" => { java!().thrown = false; 0 }
        "Throw" | "ThrowNew" => { java!().thrown = true; 0 }
        "FatalError" => return None,
        "GetMethodID" | "GetStaticMethodID" | "GetFieldID" | "GetStaticFieldID" => {
            let Some(Class(class)) = java!().get(a) else { return Some(0) };
            let class = class.clone();
            let (name, sig) = (words(uc, b), words(uc, c));
            java!().add(Member { class, name, sig })
        }
        "AllocObject" => {
            let Some(Class(n)) = java!().get(a).cloned() else { return Some(0) };
            java!().add(Other(n))
        }
        "GetField" | "GetStaticField" => {
            let Some(Member { class, name, sig }) = java!().get(b).cloned() else { return Some(0) };
            let fixed = matches!(java!().get(a), Some(Class(_)));
            field(uc, &class, &name, &sig, fixed)
        }
        "NewStringUTF" => {
            let t = words(uc, a).encode_utf16().collect();
            if a == 0 { 0 } else { java!().add(Text(t)) }
        }
        "NewString" => {
            let v = uc.mem_read_as_vec(a, (b.min(LONGEST) * 2) as usize).ok()?;
            java!().add(Text(v.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect()))
        }
        "GetStringLength" => java!().text(a).map_or(0, |t| t.len() as u64),
        "GetStringUTFLength" => java!().text(a).map_or(0, |t| String::from_utf16_lossy(t).len() as u64),
        "GetStringUTFChars" | "GetStringChars" | "GetStringCritical" => {
            let t = java!().text(a).map(<[u16]>::to_vec).unwrap_or_default();
            let mut v = if name == "GetStringUTFChars" { String::from_utf16_lossy(&t).into_bytes() } else { t.iter().flat_map(|c| c.to_le_bytes()).collect() };
            v.extend([0, 0]);
            if b != 0 {
                put(uc, b, &[1]);
            }
            let at = alloc(uc, v.len() as u64, 16);
            put(uc, at, &v);
            at
        }
        "GetStringRegion" | "GetStringUTFRegion" => {
            let t = java!().text(a).unwrap_or_default().to_vec();
            let (from, n) = (usize::try_from(index(b)).ok(), usize::try_from(index(c)).ok());
            let Some(t) = from.zip(n).and_then(|(f, n)| t.get(f..f.checked_add(n)?)) else { java!().thrown = true; return Some(0) };
            let v = if name == "GetStringUTFRegion" { let mut v = String::from_utf16_lossy(t).into_bytes(); v.push(0); v } else { t.iter().flat_map(|c| c.to_le_bytes()).collect() };
            put(uc, d, &v);
            0
        }
        "GetArrayLength" => if let Some(Array { len, .. }) = java!().get(a) { *len } else { 0 },
        "NewArray" | "NewObjectArray" => match u64::try_from(index(a)) {
            Ok(n) => array(uc, if kind == 0 { b'L' } else { kind }, n),
            _ => { java!().thrown = true; 0 }
        },
        "GetObjectArrayElement" | "SetObjectArrayElement" => {
            let Some(&Array { kind: b'L', at, len }) = java!().get(a) else { return Some(0) };
            let Some(i) = u64::try_from(index(b)).ok().filter(|i| *i < len) else { java!().thrown = true; return Some(0) };
            if name.starts_with('S') {
                put(uc, at + i * 8, &c.to_le_bytes());
                return Some(0);
            }
            read_int(uc, at + i * 8, 8)
        }
        "GetArrayElements" | "GetPrimitiveArrayCritical" => {
            if b != 0 {
                put(uc, b, &[0]);
            }
            if let Some(Array { at, .. }) = java!().get(a) { *at } else { 0 }
        }
        "GetArrayRegion" | "SetArrayRegion" => {
            let Some(&Array { kind, at, len }) = java!().get(a) else { return Some(0) };
            let (Ok(from), Ok(n)) = (u64::try_from(index(b)), u64::try_from(index(c))) else { java!().thrown = true; return Some(0) };
            if from + n > len {
                java!().thrown = true;
                return Some(0);
            }
            let (here, n) = (at + from * size(kind), n * size(kind));
            if name.starts_with('G') { copy(uc, d, here, n, false) } else { copy(uc, here, d, n, false) }
            0
        }
        "NewDirectByteBuffer" => java!().add(Buffer(a, b)),
        "GetDirectBufferAddress" => if let Some(Buffer(at, _)) = java!().get(a) { *at } else { 0 },
        "GetDirectBufferCapacity" => if let Some(Buffer(_, n)) = java!().get(a) { *n } else { u64::MAX },
        "RegisterNatives" => {
            let Some(Class(class)) = java!().get(a).cloned() else { return Some(u64::MAX) };
            for i in 0..c.min(1000) {
                let at = b.wrapping_add(i * 24);
                let who = words(uc, read_int(uc, at, 8)) + &words(uc, read_int(uc, at.wrapping_add(8), 8));
                let f = read_int(uc, at.wrapping_add(16), 8);
                if java!().natives.len() < 10_000 {
                    java!().natives.push((class.clone(), who, f));
                }
            }
            0
        }
        "GetJavaVM" => { put(uc, a, &VM.to_le_bytes()); 0 }
        _ if name.starts_with("Call") || name == "NewObject" => {
            let odd = name.starts_with("CallNonvirtual");
            let (method, rest, at) = if odd { (c, 4, R::X4) } else { (b, 3, R::X3) };
            let Some(Member { class, name: m, sig }) = java!().get(method).cloned() else { return Some(0) };
            let kinds = takes(&sig);
            let list = uc.reg_read(at).unwrap_or(0);
            let vals: Vec<u64> = if kind == b'A' {
                (0..kinds.len() as u64).map(|i| read_int(uc, list.wrapping_add(i * 8), 8)).collect()
            } else {
                let mut v = if kind == b'V' { Args::list(uc, list) } else { Args::here(uc, rest) };
                kinds.iter().map(|k| v.next(uc, matches!(*k, "F" | "D"))).collect()
            };
            let me = if name.starts_with("CallStatic") || name == "NewObject" { None } else { Some(a) };
            method_call(uc, me, &class, &m, &sig, &vals)
        }
        _ => 0,
    })
}

/// something of that kind that says nothing. a text or bytes nobody knows get noted, that could've been the key
fn boring(uc: &mut Unicorn<State>, kind: &str, who: &str, why: &str) -> u64 {
    let j = &mut uc.get_data_mut().java;
    match kind {
        "Ljava/lang/String;" => { j.dont_know(format!("{who} ({why})")); j.add(Text(vec![])) }
        k if k.starts_with('[') => {
            j.dont_know(format!("{who} ({why})"));
            array(uc, if k.len() == 2 { k.as_bytes()[1] } else { b'L' }, 0)
        }
        k if k.starts_with('L') => j.add(Other(k[1..].trim_end_matches(';').into())),
        _ => 0,
    }
}

fn field(uc: &mut Unicorn<State>, class: &str, name: &str, sig: &str, fixed: bool) -> u64 {
    let app = uc.get_data().java.app.clone();
    if class == "android/os/Build" || class == "android/os/Build$VERSION" {
        return match name {
            "SDK_INT" => 33,
            "RELEASE" => from_val(uc, Val::Text("13".encode_utf16().collect())),
            _ if sig == "Ljava/lang/String;" => from_val(uc, Val::Text("phone".encode_utf16().collect())),
            _ => 0,
        };
    }
    let why = match app.field(class, name, sig) {
        Ok(v) if fixed => return from_val(uc, v),
        Err(e) => e,
        _ => "not a static one".into(),
    };
    boring(uc, sig, &format!("{class}.{name}"), &why)
}

fn method_call(uc: &mut Unicorn<State>, me: Option<u64>, class: &str, name: &str, sig: &str, vals: &[u64]) -> u64 {
    let back = sig.rsplit(')').next().unwrap_or("");
    let thing = me.and_then(|m| uc.get_data().java.get(m)).cloned();
    let text = |uc: &Unicorn<State>, i: usize| vals.get(i).and_then(|v| uc.get_data().java.text(*v)).map(String::from_utf16_lossy);
    let kinds = takes(sig);
    match (name, &thing) {
        ("open", _) if back == "Ljava/io/InputStream;" => {
            let n = text(uc, 0).unwrap_or_default();
            return match uc.get_data_mut().open(n.as_bytes()) {
                Some(f) => uc.get_data_mut().java.add(Stream(f)),
                // FileNotFoundException
                None => { uc.get_data_mut().java.thrown = true; 0 }
            };
        }
        (_, Some(Stream(f))) => {
            let f = *f;
            let len = uc.get_data().meta.len() as u64;
            let pos = uc.get_data_mut().pos(f).copied().unwrap_or(len);
            let left = len.saturating_sub(pos);
            let n = match (name, &kinds[..]) {
                ("available", _) => return left.min(i32::MAX as u64),
                ("read", []) => return if left == 0 { u64::MAX } else { *uc.get_data_mut().pos(f).unwrap() += 1; read_int(uc, META + pos, 1) },
                ("read", _) => {
                    let Some(&Array { at, len, .. }) = vals.first().and_then(|v| uc.get_data().java.get(*v)) else { return 0 };
                    let (from, n) = if kinds.len() == 3 { (vals[1] as u32 as u64, vals[2] as u32 as u64) } else { (0, len) };
                    if from + n > len {
                        uc.get_data_mut().java.thrown = true;
                        return 0;
                    }
                    if left == 0 && n > 0 {
                        return u64::MAX;
                    }
                    read_file(uc, at + from, pos, n)
                }
                ("readAllBytes", _) => {
                    let h = array(uc, b'B', left);
                    if let Some(&Array { at, .. }) = uc.get_data().java.get(h) {
                        read_file(uc, at, pos, left);
                    }
                    let _ = uc.get_data_mut().pos(f).map(|p| *p = len);
                    return h;
                }
                ("skip", _) => vals.first().map_or(0, |n| left.min((*n as i64).max(0) as u64)),
                ("reset", _) => { let _ = uc.get_data_mut().pos(f).map(|p| *p = 0); return 0 }
                _ => return 0,
            };
            if let Some(p) = uc.get_data_mut().pos(f) {
                *p += n;
            }
            return n;
        }
        ("getClass", Some(t)) => {
            let n = if let Other(c) = t { c.clone() } else { "java/lang/Object".into() };
            return uc.get_data_mut().java.add(Class(n));
        }
        ("loadClass" | "findClass" | "forName", _) if back == "Ljava/lang/Class;" => {
            let n = text(uc, 0).unwrap_or_default().replace('.', "/");
            return uc.get_data_mut().java.add(Class(n));
        }
        _ => {}
    }
    // a text's own methods work the same here and in the app's code
    let mut all: Vec<Val> = vec![];
    let mut fine = true;
    let own = if me.is_none() && name == "<init>" { class == "java/lang/String" } else { matches!(thing, Some(Text(_))) };
    if own && name != "<init>" {
        all.extend(to_val(uc, me.unwrap_or(0), "L"));
    }
    for (v, k) in vals.iter().zip(&kinds) {
        match to_val(uc, *v, k) {
            Some(v) => all.push(v),
            None => fine = false,
        }
    }
    let app = uc.get_data().java.app.clone();
    let why = if name == "<init>" && !own {
        return uc.get_data_mut().java.add(Other(class.into()));
    } else if own {
        let got = if fine { crate::dalvik::text_method(name, sig, &all) } else { Err("odd args".into()) };
        match got { Ok(v) => return from_val(uc, v), Err(e) => e }
    } else if me.is_some() && !matches!(thing, Some(Class(_))) {
        "it's a method of something, only static ones work".into()
    } else if fine {
        match app.call(class, name, sig, &all) { Ok(v) => return from_val(uc, v), Err(e) => e }
    } else {
        "odd args".into()
    };
    boring(uc, back, &format!("{class}.{name}"), &why)
}

#[test]
fn the_table_is_the_one_in_jni_h() {
    let t = table();
    // numbers everybody who writes one of those by hand knows
    for (i, n) in [(4, "GetVersion"), (6, "FindClass"), (31, "GetObjectClass"), (33, "GetMethodID"), (34, "CallObjectMethod"), (94, "GetFieldID"), (113, "GetStaticMethodID"), (114, "CallStaticObjectMethod"), (144, "GetStaticFieldID"), (145, "GetStaticField"), (167, "NewStringUTF"), (169, "GetStringUTFChars"), (171, "GetArrayLength"), (176, "NewArray"), (184, "GetArrayElements"), (200, "GetArrayRegion"), (208, "SetArrayRegion"), (215, "RegisterNatives"), (219, "GetJavaVM"), (228, "ExceptionCheck"), (232, "GetObjectRefType")] {
        assert_eq!(t[i].0, n, "{i}");
    }
    assert_eq!(t.len(), 233);
    assert_eq!(exported("com/x/My_Keys", "getKey"), "Java_com_x_My_1Keys_getKey");
}
