//! end to end: build a real arm64 .so that hides the metadata some way, run unmeta on it, want the exact bytes back.
//! needs clang, lld and python3. no game files.
use std::fmt::Write;
use std::{fs, path::PathBuf, process::Command, sync::OnceLock};

const SRC: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests");

fn sh(cmd: &str, args: &[String]) {
    let o = Command::new(cmd).args(args).output().unwrap_or_else(|e| panic!("{cmd}: {e}"));
    assert!(o.status.success(), "{cmd} {args:?}\n{}", String::from_utf8_lossy(&o.stderr));
}

fn dir(name: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

const VERSIONS: [&str; 15] = ["24.0", "24.1", "24.2", "24.4", "27", "29", "31", "35", "38", "39", "104", "105", "106", "107", "108"];

fn made_up(d: &std::path::Path, version: &str) -> (String, Vec<u8>) {
    let p = d.join(format!("clean{version}.dat")).display().to_string();
    sh("python3", &[format!("{SRC}/fake/clean.py"), p.clone(), version.into()]);
    let b = fs::read(&p).unwrap();
    (p, b)
}

fn clean() -> &'static (PathBuf, Vec<u8>) {
    static C: OnceLock<(PathBuf, Vec<u8>)> = OnceLock::new();
    C.get_or_init(|| {
        let p = dir("clean").join("clean.dat");
        sh("python3", &[format!("{SRC}/fake/clean.py"), p.display().to_string()]);
        let b = fs::read(&p).unwrap();
        (p, b)
    })
}

/// Err = what it printed when it refused. refusing has to leave no file behind
fn unmeta(so: &str, meta: &str, out: &str) -> Result<Vec<u8>, String> {
    unmeta_with(so, meta, out, &[])
}

fn unmeta_with(so: &str, meta: &str, out: &str, more: &[&str]) -> Result<Vec<u8>, String> {
    let _ = fs::remove_file(out);
    let o = Command::new(env!("CARGO_BIN_EXE_unmeta")).args([so, meta, out, "-v"]).args(more).output().unwrap();
    let said = String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr);
    if o.status.success() {
        return Ok(fs::read(out).unwrap());
    }
    assert!(!PathBuf::from(out).exists(), "failed but still wrote a file:\n{said}");
    Err(said)
}

fn key(i: usize) -> u8 {
    (i * 7 + 3 + (i >> 8)) as u8
}
fn xor(b: &[u8]) -> Vec<u8> {
    b.iter().enumerate().map(|(i, x)| x ^ key(i)).collect()
}

fn build(test: &str, src: &str, flags: &[&str], meta: &[u8]) -> Result<Vec<u8>, String> {
    let d = dir(test);
    let p = |n: &str| d.join(n).display().to_string();
    let base = ["--target=aarch64-linux-android24", "-fuse-ld=lld", "-shared", "-nostdlib", "-fPIC", "-ffreestanding", "-fno-builtin", "-funwind-tables", "-w"];
    let cc = |extra: Vec<String>| sh("clang", &base.iter().map(|x| x.to_string()).chain(extra).collect::<Vec<_>>());
    cc(vec!["-o".into(), p("libc.so"), format!("{SRC}/loaders/libc.c")]);
    let mut a: Vec<String> = flags.iter().map(|x| x.to_string()).collect();
    if !flags.iter().any(|f| f.starts_with("-DSIZE=")) {
        a.push(format!("-DSIZE={}", meta.len()));
    }
    a.extend(["-Wl,--eh-frame-hdr".into(), "-o".into(), p("game.so"), format!("{SRC}/loaders/{src}.c"), p("libc.so")]);
    cc(a);
    fs::write(p("meta.dat"), meta).unwrap();
    unmeta(&p("game.so"), &p("meta.dat"), &p("out.dat"))
}

fn exact(got: Result<Vec<u8>, String>, want: &[u8]) {
    match got {
        Ok(b) => assert!(b == want, "wrote a file but the bytes are wrong"),
        Err(said) => panic!("{said}"),
    }
}

macro_rules! loader {
    ($($test:ident: $src:literal $($flag:literal)*;)*) => {$(
        #[test]
        fn $test() {
            for opt in ["-O2", "-Os", "-O0"] {
                exact(build(concat!(stringify!($test)), $src, &[opt, $($flag),*], &xor(&clean().1)), &clean().1);
            }
        }
    )*};
}
loader! {
    in_place: "in_place";
    helper_decrypts: "helper";
    open_and_mmap: "open_mmap";
    read_in_chunks: "read_chunks";
    stdio: "stdio";
    asset_manager: "aasset";
    new_buffer: "new_buffer";
    new_buffer_per_part: "new_buffer_twice";
    constructor_fixes_name: "constructor";
    func_takes_the_name: "takes_name";
    survives_wild_writes: "wild_write";
    puts_the_name_together: "phone" "-DFORMAT";
    checks_the_phone: "phone" "-DCHECKS";
    small_libc_things: "phone" "-DMISC";
    finds_itself_in_the_maps: "self" "-DMAPS";
    reads_the_maps_in_one_go: "self" "-DREAD";
    asks_where_it_is: "self" "-DDLADDR";
    looks_through_all_libs: "self" "-DPHDR";
    normal_relocs: "pointer";
    relr_relocs: "pointer" "-Wl,--pack-dyn-relocs=relr";
    android_packed_relocs: "pointer" "-Wl,--pack-dyn-relocs=android";
}

/// a lib that needs the java half of its app
fn with_java(way: &str, key: &[u8]) -> Vec<Result<Vec<u8>, String>> {
    let want = &clean().1;
    let hidden: Vec<u8> = xor(want).iter().enumerate().map(|(i, b)| b ^ key[i % key.len()]).collect();
    ["-O2", "-Os", "-O0"].map(|opt| {
        let test = format!("jni_{way}{opt}");
        let _ = build(&test, "jni", &[opt, &format!("-D{way}")], &hidden);
        let p = |n: &str| PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(&test).join(n).display().to_string();
        let _ = fs::remove_file(p("out.dat"));
        let o = Command::new(env!("CARGO_BIN_EXE_unmeta")).args([p("game.so"), p("meta.dat"), format!("{SRC}/fake/java/classes.dex"), p("out.dat"), "-v".into()]).output().unwrap();
        let said = String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr);
        if o.status.success() { Ok(fs::read(p("out.dat")).unwrap()) } else { assert!(!PathBuf::from(p("out.dat")).exists(), "{said}"); Err(said) }
    }).into()
}

fn sh_out(py: &str) -> Vec<u8> {
    Command::new("python3").args(["-c", py]).output().unwrap().stdout
}

#[test]
fn java_opens_the_file() {
    with_java("STREAM", &[0]).into_iter().for_each(|r| exact(r, &clean().1));
}

#[test]
fn java_calls_the_loader() {
    with_java("NATIVE", &[0]).into_iter().for_each(|r| exact(r, &clean().1));
}

#[test]
fn java_has_the_key() {
    with_java("ASK", b"this one gets asked for").into_iter().for_each(|r| exact(r, &clean().1));
}

#[test]
fn java_makes_the_key() {
    // the same thing Keys.java does, written down again
    let key = sh_out(r#"
import hashlib,sys
def h(s):
    v=0
    for c in s: v=(v*31+ord(c))&0xffffffff
    return v-(1<<32) if v>>31 else v
s='salt11:20'
for i in range(11):
    if i%3==0: s+=chr(97+i)
    elif i%3==1: s=s[::-1]
    else: s+=str(h(s))
k=bytearray(hashlib.sha256(s.encode()).digest()); m=0x123456789abcdef; M=(1<<64)-1
for i,b in enumerate(k): m=(m*6364136223846793005+(b-256 if b>127 else b))&M; k[i]=b^(m>>40&255)
sys.stdout.buffer.write(k)"#);
    assert_eq!(key.len(), 32);
    with_java("MIXED", &key).into_iter().for_each(|r| exact(r, &clean().1));
}

#[test]
fn java_keeps_the_key_in_a_field() {
    let odd = [0x11, 0x22, 0x7f, 5];
    let key: Vec<u8> = (0..20).map(|i| (i * 37) as u8 ^ odd[i % 4]).collect();
    with_java("FIELD", &key).into_iter().for_each(|r| exact(r, &clean().1));
}

#[test]
fn java_hands_over_the_key() {
    let (a, b) = (b"java hands this over", b"hidden in base64");
    let key: Vec<u8> = b.iter().enumerate().map(|(i, x)| x ^ 0x5a ^ a[i]).collect();
    with_java("TOLD", &key).into_iter().for_each(|r| exact(r, &clean().1));
}

#[test]
fn java_code_out_of_the_apk() {
    let (key, want) = (b"this one gets asked for", &clean().1);
    let hidden: Vec<u8> = xor(want).iter().enumerate().map(|(i, b)| b ^ key[i % key.len()]).collect();
    // nobody told it about the java code here, so that has to fail
    build("jni_apk", "jni", &["-O2", "-DASK"], &hidden).expect_err("made up a key");
    let p = |n: &str| PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("jni_apk").join(n).display().to_string();
    sh("python3", &[format!("{SRC}/fake/apk.py"), p("game.so"), p("meta.dat"), p("game.apk"), "with_java".into()]);
    exact(unmeta_apk(&p("game.apk"), &p("out.dat")), want);
}

#[test]
fn says_what_java_didnt_know() {
    for r in with_java("UNKNOWN", b"nobody knows") {
        let said = r.expect_err("that can't be right");
        assert!(said.contains("asked java for com/fake/my_app/Keys.secret"), "{said}");
    }
}

/// the file scrambled one way, by the same .c file that has the loader for it
fn cipher(name: &str, flags: &[&str]) {
    let id = flags.iter().fold(name.to_string(), |a, f| a + f);
    let (d, (from, want)) = (dir(&format!("cipher_{id}")), clean());
    let p = |n: &str| d.join(n).display().to_string();
    let way = format!("-D{name}");
    let mut a: Vec<String> = ["-O1", "-w", "-DHOST", &way].iter().chain(flags).map(|x| x.to_string()).collect();
    a.extend([format!("{SRC}/loaders/ciphers.c"), "-o".into(), p("hide")]);
    sh("clang", &a);
    let mut from = from.display().to_string();
    if name.starts_with('Z') {
        // gzip with a name in it, so what's in front isn't always the same size
        let py = "import sys,zlib,gzip; b=open(sys.argv[1],'rb').read(); f=open(sys.argv[2],'wb')\nif sys.argv[3]=='ZGZIP': gzip.GzipFile('some name.dat','wb',9,f).write(b)\nelse: f.write(zlib.compress(b))";
        sh("python3", &["-c".into(), py.into(), from, p("small.dat"), name.into()]);
        from = p("small.dat");
    }
    sh(&p("hide"), &[from, p("hidden.dat")]);
    let hidden = fs::read(p("hidden.dat")).unwrap();
    let (size, whole) = (format!("-DSIZE={}", want.len()), format!("-DWHOLE={}", hidden.len()));
    for opt in ["-O2", "-Os", "-O0"] {
        let all: Vec<&str> = [opt, &way, &size, &whole].into_iter().chain(flags.iter().copied()).collect();
        exact(build(&format!("cipher_{id}{opt}"), "ciphers", &all, &hidden), want);
    }
}
macro_rules! cipher {
    ($($test:ident: $name:literal $($flag:literal)*;)*) => {$(
        #[test]
        fn $test() { cipher($name, &[$($flag),*]) }
    )*};
}
cipher! {
    cipher_add: "ADD";
    cipher_nibbles: "NIBBLES";
    cipher_flip: "FLIP";
    cipher_table: "TABLE";
    cipher_backwards: "BACKWARDS";
    cipher_chain: "CHAIN";
    cipher_xtea: "XTEA";
    cipher_xxtea: "XXTEA";
    cipher_chacha: "CHACHA";
    cipher_pages: "PAGES";
    cipher_iv: "IV" "-DFRONT=16";
    cipher_packed: "PACKED";
    cipher_twice: "TWICE";
    cipher_aes: "AES";
    cipher_zlib: "ZLIB";
    cipher_zlib_in_bites: "ZSTREAM";
    cipher_gzip: "ZGZIP" "-DBITS=31" "-DBITE=7";
    cipher_gzip_or_zlib: "ZGZIP" "-DBITS=47" "-DBITE=1000";
    cipher_zlib_or_gzip: "ZSTREAM" "-DBITS=47" "-DBITE=7";
    cipher_on_a_thread: "THREAD";
    cipher_run_once: "ONCE";
}

/// locks a file so that only the getters in getters.c can open it, and every one of those only does a bit of it
fn getters(name: &str, version: &str, opt: &str, flags: &[&str]) -> (Result<Vec<u8>, String>, Vec<u8>) {
    let d = dir(&format!("getters_{name}"));
    let p = |n: &str| d.join(n).display().to_string();
    let (from, want) = made_up(&d, version);
    let hdr = u32::from_le_bytes(want[8..12].try_into().unwrap());
    let step = if version.parse::<f32>().unwrap() < 38.0 { 2 } else { 3 };
    let all = [format!("-DHDR={hdr}"), format!("-DSTEP={step}"), format!("-DSIZE={}", want.len())];
    let all: Vec<&str> = all.iter().map(|x| &x[..]).chain(flags.iter().copied()).collect();
    let host = ["-O1", "-w", "-DHOST"].iter().chain(&all).map(|x| x.to_string());
    sh("clang", &host.chain([format!("{SRC}/loaders/getters.c"), "-o".into(), p("hide")]).collect::<Vec<_>>());
    sh(&p("hide"), &[from, p("hidden.dat")]);
    let flags: Vec<&str> = [opt].into_iter().chain(all).collect();
    (build(&format!("getters_{name}_so"), "getters", &flags, &fs::read(p("hidden.dat")).unwrap()), want)
}

macro_rules! getters {
    ($($test:ident: $($version:literal)* => $($flag:literal)*;)*) => {$(
        #[test]
        fn $test() {
            for (v, opt) in [$($version),*].into_iter().flat_map(|v| ["-O2", "-Os", "-O0"].map(|o| (v, o))) {
                let (got, want) = getters(concat!(stringify!($test)), v, opt, &[$($flag),*]);
                exact(got.map_err(|e| format!("v{v} {opt}: {e}")), &want);
            }
        }
    )*};
}
getters! {
    getter_per_section: "24.0" "24.4" "31" "39" "108" =>;
    getter_in_place: "31" "108" => "-DLAZY";
    getter_own_copy: "31" => "-DREAD";
    getter_reads_the_file: "31" => "-DPREAD";
    getter_only_for_strings: "31" "108" => "-DEAGER";
    getter_with_two_layers: "31" => "-DHALF";
    getter_per_string_and_row: "31" => "-DSMALL";
    getter_after_bulk: "24.4" "31" "108" => "-DBULK=1";
    getter_after_bulk_in_place: "31" "108" => "-DBULK=2";
    getter_after_bulk_per_section: "31" "108" => "-DBULK=3";
    getter_next_to_mean_ones: "31" "108" => "-DMEAN";
    getter_per_chunk: "31" "108" => "-DCHUNKS";
}

/// a section that no getter opens = no file, whichever one it is. nothing in most of them could tell that it's junk
#[test]
fn getter_missing() {
    std::thread::scope(|s| {
        for t in 0..4 {
            s.spawn(move || {
                // 28 and 29 are empty, those are only on windows
                for k in (0..31).filter(|k| !matches!(k, 28 | 29)).skip(t).step_by(4) {
                    let (got, _) = getters(&format!("missing{t}"), "31", "-O2", &[&format!("-DHIDE={k}")]);
                    let said = got.expect_err(&format!("section {k} is missing and it saved a file"));
                    assert!(said.contains("nothing in the game opens"), "{k}: {said}");
                }
            });
        }
    });
    // same with small steps, those could run on into it
    for k in [1, 3, 6, 8, 9, 24] {
        let said = getters("missing_small", "31", "-O2", &["-DSMALL", &format!("-DHIDE={k}")]).0.expect_err(&format!("section {k} is missing and it saved a file"));
        assert!(said.contains("nothing in the game opens"), "{k}: {said}");
    }
}

/// two getters for the same thing with different answers. can't know which one is right
#[test]
fn getters_that_disagree() {
    for opt in ["-O2", "-O0"] {
        let said = getters("disagree", "31", opt, &["-DWRONG"]).0.unwrap_err();
        assert!(said.contains("say different things"), "{said}");
    }
}

/// the only getter for a section takes off one layer and leaves the other one to whoever called it. nothing in these sections could tell
#[test]
fn getter_opens_it_halfway() {
    for (k, how, opt) in [8, 24].into_iter().flat_map(|k| (1..=6).flat_map(move |h| ["-O2", "-Os", "-O0"].map(|o| (k, h, o)))) {
        let said = getters("halfway", "31", opt, &[&format!("-DBEHIND={how}"), &format!("-DHIDE={k}")]).0.map(|b| b.len()).expect_err(&format!("section {k} BEHIND={how} {opt} is half open and it saved a file"));
        assert!(said.contains("nothing in the game opens"), "{said}");
    }
}

/// same as getter_after_bulk, but nobody can ask for a string
#[test]
fn getter_after_bulk_out_of_reach() {
    for opt in ["-O2", "-Os", "-O0"] {
        getters("bulk_hidden", "31", opt, &["-DBULK=4"]).0.map(|b| b.len()).expect_err("the strings are still locked and it saved a file");
    }
}

/// the loader opens everything, but one section is only halfway there til somebody asks for it
#[test]
fn getter_for_the_last_layer() {
    for (k, how, opt) in [8, 24].into_iter().flat_map(|k| (1..=2).flat_map(move |h| ["-O2", "-Os", "-O0"].map(|o| (k, h, o)))) {
        let (got, want) = getters("last_layer", "31", opt, &["-DEAGER", "-DSKIP=2", &format!("-DLATER={k}"), &format!("-DHOW={how}")]);
        match got {
            Ok(b) => assert!(b == want, "section {k} HOW={how} {opt} is half open and it saved a file"),
            Err(said) => assert!(said.contains("say different things") || said.contains("nothing in the game opens"), "{said}"),
        }
    }
}

/// unity's own code asks for a folder called Metadata on the way. that's not the file
#[test]
fn folder_is_not_the_file() {
    for opt in ["-O2", "-Os", "-O0"] {
        let name = format!("unity_path{opt}");
        exact(build(&name, "unity_path", &[opt], &xor(&clean().1)), &clean().1);
        let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
        let o = Command::new(env!("CARGO_BIN_EXE_unmeta")).args(["game.so", "meta.dat", "out.dat", "-v"]).current_dir(d).output().unwrap();
        let said = String::from_utf8_lossy(&o.stdout);
        assert!(!said.contains("opened \"Metadata\""), "{said}");
    }
}

#[test]
fn hardware_aes() {
    let mut enc = clean().1.clone();
    for b in enc.chunks_exact_mut(16) {
        aes_round(b.try_into().unwrap(), 0x42);
    }
    for opt in ["-O2", "-O0"] {
        exact(build("aes", "aes", &[opt, "-march=armv8-a+crypto"], &enc), &clean().1);
    }
}

#[test]
fn new_buffer_rc4() {
    let mut s: Vec<u8> = (0..=255).collect();
    let mut j = 0;
    for i in 0..256 {
        j = (j + s[i] as usize + b"key"[i % 3] as usize) & 255;
        s.swap(i, j);
    }
    let (mut x, mut j) = (0, 0);
    let mut enc = clean().1.clone();
    for b in &mut enc {
        x = (x + 1) & 255;
        j = (j + s[x] as usize) & 255;
        s.swap(x, j);
        *b ^= s[(s[x] as usize + s[j] as usize) & 255];
    }
    for opt in ["-O2", "-Os", "-O0"] {
        exact(build("rc4", "new_buffer_rc4", &[opt], &enc), &clean().1);
    }
}

/// opposite of aesd + aesimc: mix columns, sub bytes, shift rows, xor key
fn aes_round(b: &mut [u8; 16], k: u8) {
    let mul = |mut a: u8, mut b: u8| {
        let mut r = 0;
        while b > 0 {
            if b & 1 == 1 {
                r ^= a;
            }
            a = (a << 1) ^ if a & 0x80 != 0 { 0x1b } else { 0 };
            b >>= 1;
        }
        r
    };
    let sbox = |x: u8| {
        let i = (0..=255u8).find(|y| mul(x, *y) == 1).unwrap_or(0);
        i ^ i.rotate_left(1) ^ i.rotate_left(2) ^ i.rotate_left(3) ^ i.rotate_left(4) ^ 0x63
    };
    let mut m = [0u8; 16];
    for i in 0..16 {
        let at = |r: usize| b[i / 4 * 4 + (i + r) % 4];
        m[i] = sbox(mul(at(0), 2) ^ mul(at(1), 3) ^ at(2) ^ at(3));
    }
    for i in 0..16 {
        b[i] = m[(i + i % 4 * 4) % 16] ^ k;
    }
}

/// hides `clean` behind fake/loader.c: shuffled header, faked offsets, decoy sizes
fn shuffle(name: &str, clean: &str, libs: &[&str]) {
    let d = dir(name);
    let p = |n: &str| d.join(n).display().to_string();
    sh("python3", &[format!("{SRC}/fake/make.py"), clean.into(), d.display().to_string()]);
    let want = fs::read(p("want.dat")).unwrap();
    for so in libs {
        exact(unmeta(&p(so), &p("global-metadata.dat"), &p("out.dat")), &want);
    }
}

#[test]
fn shuffled_header() {
    shuffle("shuffled", &clean().0.display().to_string(), &["libO2.so", "libOs.so", "libO0.so"]);
}

/// a section that got decrypted in one go, and small pieces out of the middle of it again. those say nothing about where it ends
#[test]
fn small_pieces_inside_a_section() {
    for v in ["24.4", "31", "108"] {
        let d = dir(&format!("nested{v}"));
        let p = |n: &str| d.join(n).display().to_string();
        let (from, _) = made_up(&d, v);
        sh("python3", &[format!("{SRC}/fake/make.py"), from, d.display().to_string(), "nested".into()]);
        for so in ["libO2.so", "libOs.so", "libO0.so"] {
            exact(unmeta(&p(so), &p("global-metadata.dat"), &p("out.dat")).map_err(|e| format!("v{v} {so}: {e}")), &fs::read(p("want.dat")).unwrap());
        }
    }
}

/// the header is a few bytes into the file, and there's something else between it and the first section
#[test]
fn header_further_in() {
    std::thread::scope(|s| {
        for v in ["24.4", "31", "35", "108"] {
            s.spawn(move || {
                for (gap, more) in [(0, ""), (12, ""), (4924, "nested"), (4924, "nested plain")] {
                    let d = dir(&format!("further{v}_{gap}{}", more.replace(' ', "_")));
                    let p = |n: &str| d.join(n).display().to_string();
                    let (from, _) = made_up(&d, v);
                    let how = more.split_whitespace().map(String::from);
                    sh("python3", &[format!("{SRC}/fake/make.py"), from, d.display().to_string(), format!("behind={gap}")].into_iter().chain(how).collect::<Vec<_>>());
                    for so in ["libO2.so", "libOs.so", "libO0.so"] {
                        exact(unmeta(&p(so), &p("global-metadata.dat"), &p("out.dat")).map_err(|e| format!("v{v} {gap}{more} {so}: {e}")), &fs::read(p("want.dat")).unwrap());
                    }
                }
            });
        }
    });
}

#[test]
fn every_version() {
    let d = dir("versions");
    for v in VERSIONS {
        let (_, b) = made_up(&d, v);
        exact(build(&format!("version{v}"), "in_place", &["-O2"], &xor(&b)), &b);
    }
}

#[test]
fn every_version_shuffled() {
    let d = dir("versions_shuffled");
    for v in VERSIONS {
        shuffle(&format!("shuffled{v}"), &made_up(&d, v).0, &["libO2.so"]);
    }
}

/// v106 and v107 only differ by the number in the header, so without it there's no right answer
#[test]
fn asks_which_version() {
    let d = dir("which_version");
    let p = |n: &str| d.join(n).display().to_string();
    let (from, _) = made_up(&d, "107");
    sh("python3", &[format!("{SRC}/fake/make.py"), from, d.display().to_string(), "nover".into()]);
    let (so, meta, out) = (p("libO2.so"), p("global-metadata.dat"), p("out.dat"));
    let said = unmeta(&so, &meta, &out).unwrap_err();
    assert!(said.contains("v106 or v107"), "{said}");
    exact(unmeta_with(&so, &meta, &out, &["-m", "107"]), &fs::read(p("want.dat")).unwrap());
}

/// whole file decrypted in one go with a shuffled header, so nothing says where the header ends
#[test]
fn shuffled_header_in_one_buffer() {
    let d = dir("one_buffer");
    for v in ["31", "108"] {
        let (_, mut b) = made_up(&d, v);
        let want = b.clone();
        let first = u32::from_le_bytes(b[8..12].try_into().unwrap()) as usize;
        b[..4].fill(0x55);
        let mut words: Vec<[u8; 4]> = b[8..first].chunks_exact(4).map(|w| w.try_into().unwrap()).collect();
        words.reverse();
        b[8..first].copy_from_slice(&words.concat());
        exact(build(&format!("one_buffer{v}"), "in_place", &["-O2"], &xor(&b)), &want);
    }
}

/// one number gone from the header = one section we can't know about. it can't end up as "that one's just empty"
#[test]
fn missing_header_number() {
    let d = dir("missing_number");
    for v in ["27", "31"] {
        let (_, clean) = made_up(&d, v);
        let first = u32::from_le_bytes(clean[8..12].try_into().unwrap()) as usize;
        let mut b = clean.clone();
        b[..4].fill(0x55);
        let mut words: Vec<[u8; 4]> = b[8..first].chunks_exact(4).map(|w| w.try_into().unwrap()).collect();
        words.reverse();
        b[8..first].copy_from_slice(&words.concat());
        let name = format!("missing_number{v}");
        exact(build(&name, "in_place", &["-O2"], &xor(&b)), &clean);
        let at = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
        let (at, b, clean) = (&at, &b, &clean);
        std::thread::scope(|scope| {
            for t in 0..4 {
                scope.spawn(move || {
                    let p = |n: String| at.join(n).display().to_string();
                    for (o, junk) in (8..first).step_by(4).flat_map(|o| [(o, 0), (o, 212)]).skip(t).step_by(4) {
                        let mut bad = b.clone();
                        // 212 = two neighbours added up, so one can swallow the other
                        bad[o..o + 4].copy_from_slice(&[junk, 0, 0, 0]);
                        fs::write(p(format!("bad{t}.dat")), xor(&bad)).unwrap();
                        if let Ok(got) = unmeta(&p("game.so".into()), &p(format!("bad{t}.dat")), &p(format!("out{t}.dat"))) {
                            assert!(got == *clean, "v{v}: wiped {o:#x} and it saved a wrong file");
                        }
                    }
                });
            }
        });
    }
}

#[test]
fn says_when_version_is_unknown() {
    let mut b = clean().1.clone();
    b[4] = 110;
    let said = build("unknown", "in_place", &["-O2"], &b).unwrap_err();
    assert!(said.contains("v110"), "{said}");
}

fn unmeta_apk(apk: &str, out: &str) -> Result<Vec<u8>, String> {
    unmeta_apks(&[apk], out)
}

fn unmeta_apks(apks: &[&str], out: &str) -> Result<Vec<u8>, String> {
    let _ = fs::remove_file(out);
    let o = Command::new(env!("CARGO_BIN_EXE_unmeta")).args(apks).arg(out).output().unwrap();
    if o.status.success() {
        return Ok(fs::read(out).unwrap());
    }
    assert!(!PathBuf::from(out).exists(), "failed but still wrote a file");
    Err(String::from_utf8_lossy(&o.stderr).into_owned())
}

/// encrypted sections + shuffled header, packed into an apk every way people pack them
fn fake_apk(name: &str, version: &str) -> (PathBuf, impl Fn(&str) -> String, Vec<u8>) {
    let d = dir(name);
    sh("python3", &[format!("{SRC}/fake/make.py"), made_up(&d, version).0, d.display().to_string()]);
    let (want, at) = (fs::read(d.join("want.dat")).unwrap(), d.clone());
    let apk = move |kind: &str| {
        let p = |n: &str| at.join(n).display().to_string();
        let out = p(&format!("{kind}.apk"));
        sh("python3", &[format!("{SRC}/fake/apk.py"), p("libO2.so"), p("global-metadata.dat"), out.clone(), kind.into()]);
        out
    };
    (d, apk, want)
}

/// every number in the elf headers set to something stupid, one at a time
#[test]
fn broken_elf_headers() {
    let (b, name) = (clean().1.clone(), "broken_elf");
    exact(build(name, "in_place", &["-O2"], &xor(&b)), &b);
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let p = |n: &str| d.join(n).display().to_string();
    let so = fs::read(p("game.so")).unwrap();
    let u64at = |o: usize| u64::from_le_bytes(so[o..o + 8].try_into().unwrap()) as usize;
    let headers = u64at(32)..u64at(32) + so[56] as usize * 56;
    let segment = |kind: u8| headers.clone().step_by(56).find(|&h| so[h..h + 4] == [kind, 0xe5 * (kind > 9) as u8, 0x74 * (kind > 9) as u8, 0x64 * (kind > 9) as u8]).unwrap();
    let (dynamic, unwind) = (segment(2), segment(0x50));
    let mut spots: Vec<(usize, usize)> = (32..64).step_by(8).chain(headers.clone().step_by(8)).map(|o| (o, 8)).collect();
    spots.extend((u64at(dynamic + 8)..u64at(dynamic + 8) + u64at(dynamic + 32)).skip(8).step_by(16).map(|o| (o, 8)));
    spots.extend([(u64at(unwind + 8) + 8, 4), (u64at(unwind + 8) + 12, 4)]);
    let (so, b, p, spots) = (&so, &b, &p, &spots);
    std::thread::scope(|scope| {
        for t in 0..4 {
            scope.spawn(move || {
                let (lib, out) = (p(&format!("bad{t}.so")), p(&format!("out{t}.dat")));
                for &(o, n) in spots.iter().skip(t).step_by(4) {
                    for x in [u64::MAX, u64::MAX - 7, 1 << 63, 0x7fff_ffff] {
                        let mut bad = so.clone();
                        bad[o..o + n].copy_from_slice(&x.to_le_bytes()[..n]);
                        fs::write(&lib, bad).unwrap();
                        match unmeta(&lib, &p("meta.dat"), &out) {
                            Ok(got) => assert!(got == *b, "{o:#x} = {x:#x}: wrong file"),
                            Err(said) => assert!(said.contains("error: ") && !said.contains("panicked"), "{o:#x} = {x:#x}: {said}"),
                        }
                    }
                }
            });
        }
    });
}

#[test]
fn encrypted_apks() {
    for v in ["24.4", "31", "108"] {
        let (d, apk, want) = fake_apk(&format!("apk{v}"), v);
        for kind in ["normal", "stored", "split", "fake_password", "fake_method", "comment"] {
            exact(unmeta_apk(&apk(kind), &d.join("out.dat").display().to_string()).map_err(|e| format!("{kind} v{v}: {e}")), &want);
        }
    }
}

/// an installed game is a folder of apks, in any order
#[test]
fn several_apks() {
    let (d, apk, want) = fake_apk("several_apks", "31");
    let out = d.join("out.dat").display().to_string();
    let (code, assets) = (apk("only_code"), apk("only_assets"));
    exact(unmeta_apks(&[&code, &assets], &out), &want);
    exact(unmeta_apks(&[&assets, &code], &out), &want);
    assert!(unmeta_apks(&[&assets, &assets], &out).unwrap_err().contains("no libil2cpp.so"));
}

/// not a file at the end = a folder with the game's code, metadata unlocked
#[test]
fn folder_with_the_games_code() {
    let (d, apk, want) = fake_apk("folder", "31");
    let read = |p: &str| fs::read(d.join(p)).unwrap();
    let run = |files: &[String], to: &str| {
        let o = Command::new(env!("CARGO_BIN_EXE_unmeta")).args(files).arg(d.join(to)).output().unwrap();
        assert!(o.status.success(), "{o:?}");
    };
    run(&[apk("only_code"), apk("only_assets")], "split");
    assert!(read("split/assets/bin/Data/Managed/Metadata/global-metadata.dat") == want);
    assert!(read("split/lib/arm64-v8a/libil2cpp.so") == read("libO2.so"));
    let p = |n: &str| d.join(n).display().to_string();
    run(&[p("libO2.so"), p("global-metadata.dat")], "loose");
    assert!(read("loose/global-metadata.dat") == want && read("loose/libil2cpp.so") == read("libO2.so"));
}

/// the game and a lib next to it (-DHELP), out of the same .c file
fn libs(d: &std::path::Path, src: &str, flags: &[String]) {
    let p = |n: &str| d.join(n).display().to_string();
    let cc = |out: &str, more: &[String]| {
        let base = ["--target=aarch64-linux-android24", "-fuse-ld=lld", "-shared", "-nostdlib", "-fPIC", "-ffreestanding", "-fno-builtin", "-funwind-tables", "-w", "-Wl,--eh-frame-hdr"];
        sh("clang", &base.iter().map(|x| x.to_string()).chain([format!("-Wl,-soname,{out}"), "-o".into(), p(out)]).chain(flags.iter().chain(more).cloned()).collect::<Vec<_>>());
    };
    let src = format!("{SRC}/loaders/{src}.c");
    cc("libc.so", &[format!("{SRC}/loaders/libc.c")]);
    cc("libhelp.so", &["-DHELP".into(), src.clone(), p("libc.so")]);
    cc("libil2cpp.so", &[src, p("libhelp.so"), p("libc.so")]);
}

/// what decrypts it can be in another library than the game
#[test]
fn loader_in_two_libs() {
    let want = &clean().1;
    for how in ["LINKED", "DLSYM", "HOOK"] {
        for opt in ["-O2", "-O0"] {
            let d = dir(&format!("two_libs_{how}{opt}"));
            let p = |n: &str| d.join(n).display().to_string();
            libs(&d, "two_libs", &[format!("-DSIZE={}", want.len()), format!("-D{how}"), opt.into()]);
            fs::write(p("meta.dat"), xor(want)).unwrap();
            sh("python3", &[format!("{SRC}/fake/apk.py"), p("libil2cpp.so"), p("meta.dat"), p("game.apk"), "with_help".into()]);
            exact(unmeta_apk(&p("game.apk"), &p("out.dat")), want);
            // same thing with loose files
            exact(unmeta_apks(&[&p("libil2cpp.so"), &p("meta.dat"), &p("libhelp.so")], &p("loose.dat")), want);
        }
    }
}

fn wrap(from: &str, to: &str) {
    wrap_with(from, to, 6);
}

/// squash 0 = the box is bigger than what's in it
fn wrap_with(from: &str, to: &str, squash: u8) {
    let py = "import sys,zlib,struct; b=open(sys.argv[1],'rb').read(); z=zlib.compress(b,int(sys.argv[3])); open(sys.argv[2],'wb').write(b'PKBX'+struct.pack('<II',len(b),len(z))+bytes(x^(i*13+5&255) for i,x in enumerate(z)))";
    sh("python3", &["-c".into(), py.into(), from.into(), to.into(), squash.to_string()]);
}

/// a box in a box in a box, and the file in the last one is encrypted too
#[test]
fn wrapped_more_than_once() {
    let want = &clean().1;
    for (times, squash) in [(2, 6), (2, 0), (3, 0), (4, 0)] {
        let d = dir(&format!("wrapped_{times}_{squash}"));
        let p = |n: &str| d.join(n).display().to_string();
        fs::write(p("0.dat"), xor(want)).unwrap();
        for i in 0..times {
            wrap_with(&p(&format!("{i}.dat")), &p(&format!("{}.dat", i + 1)), squash);
        }
        let meta = p(&format!("{times}.dat"));
        libs(&d, "wrapped", &[format!("-DSIZE={}", want.len()), format!("-DBOX={}", fs::metadata(&meta).unwrap().len()), "-DINNER".into(), "-O2".into()]);
        println!("{times} boxes, squash {squash}");
        exact(unmeta_apks(&[&p("libil2cpp.so"), &meta, &p("libhelp.so")], &p("out.dat")), want);
    }
    // a shuffled header and every section on its own, that one never sits in memory finished
    for (times, squash) in [(2, 6), (2, 0), (3, 0), (4, 0)] {
        let d = dir(&format!("wrapped_shuffled_{times}_{squash}"));
        let p = |n: &str| d.join(n).display().to_string();
        sh("python3", &[format!("{SRC}/fake/make.py"), made_up(&d, "31").0, p(""), "box".into()]);
        fs::rename(p("global-metadata.dat"), p("0.dat")).unwrap();
        for i in 0..times {
            wrap_with(&p(&format!("{i}.dat")), &p(&format!("{}.dat", i + 1)), squash);
        }
        let (meta, want) = (p(&format!("{times}.dat")), fs::read(p("want.dat")).unwrap());
        libs(&d, "wrapped", &[format!("-DSIZE={}", want.len()), format!("-DBOX={}", fs::metadata(&meta).unwrap().len()), "-DLINKED".into(), "-O2".into()]);
        println!("shuffled, {times} boxes, squash {squash}");
        exact(unmeta_apks(&[&p("libO2.so"), &meta, &p("libhelp.so")], &p("out.dat")), &want);
    }
}

/// same, but what comes out still has a shuffled header and its own encryption for every section
#[test]
fn wrapped_and_shuffled() {
    for v in ["31", "39"] {
        let d = dir(&format!("wrapped_shuffled{v}"));
        let p = |n: &str| d.join(n).display().to_string();
        sh("python3", &[format!("{SRC}/fake/make.py"), made_up(&d, v).0, p(""), "box".into()]);
        wrap(&p("global-metadata.dat"), &p("meta.dat"));
        let want = fs::read(p("want.dat")).unwrap();
        libs(&d, "wrapped", &[format!("-DSIZE={}", want.len()), format!("-DBOX={}", fs::metadata(p("meta.dat")).unwrap().len()), "-DLINKED".into(), "-O2".into()]);
        for lib in ["libO2.so", "libOs.so", "libO0.so"] {
            exact(unmeta_apks(&[&p(lib), &p("meta.dat"), &p("libhelp.so")], &p("out.dat")), &want);
        }
    }
}

/// the file is packed in something il2cpp can't read, another lib unpacks it on the way in
#[test]
fn wrapped_in_a_container() {
    let want = &clean().1;
    for inner in ["-DPLAIN", "-DINNER"] {
        for opt in ["-O2", "-O0"] {
            let d = dir(&format!("wrapped{inner}{opt}"));
            let p = |n: &str| d.join(n).display().to_string();
            fs::write(p("inside.dat"), if inner == "-DINNER" { xor(want) } else { want.clone() }).unwrap();
            wrap(&p("inside.dat"), &p("meta.dat"));
            let more = [format!("-DSIZE={}", want.len()), format!("-DBOX={}", fs::metadata(p("meta.dat")).unwrap().len()), inner.into(), opt.into()];
            libs(&d, "wrapped", &more);
            sh("python3", &[format!("{SRC}/fake/apk.py"), p("libil2cpp.so"), p("meta.dat"), p("game.apk"), "with_help".into()]);
            exact(unmeta_apk(&p("game.apk"), &p("out.dat")), want);
        }
    }
}

/// every method in the metadata has to end up at the address the linker gave it
#[test]
fn names_for_the_code() {
    for (version, how) in [("24.2", ""), ("27", ""), ("29", ""), ("31", ""), ("39", ""), ("106", ""), ("31", "late"), ("31", "circle"), ("31", "bad")] {
        let d = dir(&format!("names{version}{how}"));
        let p = |n: &str| d.join(n).display().to_string();
        let (meta, _) = made_up(&d, version);
        sh("python3", &[format!("{SRC}/fake/link.py"), p(""), version.into(), how.into()]);
        let o = Command::new(env!("CARGO_BIN_EXE_unmeta")).args([p("game.so"), meta, p("all"), "--readable".into()]).output().unwrap();
        let said = String::from_utf8_lossy(&o.stdout).into_owned();
        assert!(o.status.success(), "{version} {o:?}");
        if how == "bad" {
            assert!(!d.join("all/script.json").exists() && !d.join("all/dump.cs").exists() && said.contains("no table for Assembly1.dll"), "{said}");
            continue;
        }
        assert!(d.join("all/script.json").exists(), "{version}{how}: {said}");
        same_script(&p("all/script.json"), &p("want.json"));
        fs::write(d.join("alone.c"), "#include \"il2cpp.h\"\n").unwrap();
        sh("clang", &["--target=aarch64-linux-android24", "-std=c11", "-ffreestanding", "-fsyntax-only", "-Werror", "-I", &p("all"), &p("alone.c")].map(String::from));
        let dump = fs::read_to_string(d.join("all/dump.cs")).unwrap();
        // one of every kind of type
        for line in [" void Method60(", " int Method61(", " string Method62(", " Fake.Space.Type3[] Method63(", " Fake.Space.Type0<int, string> Method64(", " T Method65(", " int* Method66(", " ref int Method67(",
            " object Method68(", " int[,] Method69(", " T Method70(", " bool Method71(", " Fake.Space.Type0<T, T>.Type40 Method40(", " Fake.Space.Type1<T, T> field0; // 0x10", " Fake.Space.Type1<T, T> field4; // 0x30", "); // no code\n"] {
            if how == "circle" && line.contains("<int, string>") {
                continue;
            }
            assert!(dump.contains(line), "{version}{how}: no {line:?} in\n{dump}");
        }
    }
}

/// c# out of machine code. real ghidra only when it's here (GHIDRA_INSTALL_DIR), everybody else gets what it said about the same lib.
/// what tests/fake/game.py has to come out as is in tests/fake/csharp. not word for word what's in WANT there, but it does the same
#[cfg(unix)]
#[test]
fn code_through_ghidra() {
    use std::os::unix::fs::PermissionsExt;
    let d = dir("ghidra");
    let p = |n: &str| d.join(n).display().to_string();
    sh("python3", &[format!("{SRC}/fake/game.py"), p(""), "31".into()]);
    let save = |home: &str, to: &str| {
        let o = Command::new(env!("CARGO_BIN_EXE_unmeta")).args([p("game.so"), p("game.dat"), p(to), "--source".into()]).env("GHIDRA_INSTALL_DIR", home).output().unwrap();
        assert!(o.status.success(), "{o:?}");
        assert!(!d.join(to).join("ghidra.tmp").exists());
        String::from_utf8_lossy(&o.stdout).into_owned()
    };
    let read = |to: &str, n: &str| plain(&d.join(to).join("source/csharp/Assembly-CSharp/Fake/Space").join(n));
    let good = |to: &str, said: String| {
        assert!(said.contains("--source: 20 c# files") && said.contains(" 0 didn't work"), "{said}");
        for f in fs::read_dir(format!("{SRC}/fake/csharp")).unwrap() {
            let f = f.unwrap();
            let got = read(to, f.file_name().to_str().unwrap());
            assert!(got == fs::read_to_string(f.path()).unwrap(), "{got}");
        }
        assert!(!d.join(to).join("source/csharp/mscorlib").exists() && !d.join(to).join("source/csharp/UnityEngine.CoreModule").exists());
    };
    let pretend = |name: &str, code: &str| {
        fs::create_dir_all(d.join(name).join("support")).unwrap();
        let f = d.join(name).join("support/analyzeHeadless");
        // the 11th thing it gets is where the answer goes
        fs::write(&f, format!("#!/bin/sh\nfrom={SRC}/fake/ghidra.txt\nshift 10\n{code}")).unwrap();
        fs::set_permissions(&f, fs::Permissions::from_mode(0o755)).unwrap();
        p(name)
    };
    good("one", save(&pretend("good", "echo '@ghidra 50 80'; cat $from > $1"), "one"));
    // it broke in the middle of a method: that one is gone, the ones before it are still good
    let all = fs::read_to_string(format!("{SRC}/fake/ghidra.txt")).unwrap();
    // after everything Player.cs has in it
    let at = (120..124).map(|m| all.find(&format!("\u{1}m_{m}\n")).unwrap()).max().unwrap();
    let at = all[at + 1..].find('\u{1}').unwrap() + at + 60;
    let cut = all[..at].matches('\u{1}').count() - 1;
    let said = save(&pretend("half", &format!("head -c {at} $from > $1; echo 'ERROR it broke'; exit 1")), "two");
    assert!(said.contains(&format!("ghidra stopped in the middle (exit status: 1), so {} methods are missing. ERROR it broke", 71 - cut)), "{said}");
    assert!(said.contains(&format!(" {} didn't work", 71 - cut)) && read("two", "Player.cs") == fs::read_to_string(format!("{SRC}/fake/csharp/Player.cs")).unwrap(), "{said}");
    let said = save(&pretend("nothing", "printf '\\001m_120\\nint m_120(' > $1; echo 'ERROR it broke'; exit 1"), "none");
    assert!(said.contains("ghidra stopped in the middle") && said.contains("it broke") && !d.join("none/source").exists(), "{said}");
    let said = save(&pretend("late", "sed 's/end 71 71/end 51 71/' $from > $1"), "three");
    assert!(said.contains("ran out of time with 20 left"), "{said}");
    assert!(save("/not/there", "four").contains("isn't installed"));
    // where the installer puts it, with its own java
    fs::create_dir_all(d.join("home/.unmeta-tools/java/Contents/Home/bin")).unwrap();
    fs::rename(pretend("own", "echo $JAVA_HOME > ${0%/.unmeta-tools*}/java; cat $from > $1"), d.join("home/.unmeta-tools/ghidra")).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_unmeta")).args([p("game.so"), p("game.dat"), p("five"), "--source".into()]).env_remove("GHIDRA_INSTALL_DIR").env("HOME", d.join("home")).output().unwrap();
    good("five", String::from_utf8_lossy(&o.stdout).into_owned());
    assert_eq!(fs::read_to_string(d.join("home/java")).unwrap().trim(), p("home/.unmeta-tools/java/Contents/Home"));
    if let Ok(home) = std::env::var("GHIDRA_INSTALL_DIR") {
        good("real", save(&home, "real"));
    }
}

/// where the code gets its strings and classes from is somewhere else in the older ones, and it has to come out the same
#[cfg(unix)]
#[test]
fn slots_of_every_version() {
    use std::os::unix::fs::PermissionsExt;
    for version in ["24.0", "24.1", "24.2", "24.4", "27", "29", "31", "35", "38", "39", "104", "105", "106", "107", "108"] {
        let d = dir(&format!("slots{version}"));
        let p = |n: &str| d.join(n).display().to_string();
        sh("python3", &[format!("{SRC}/fake/game.py"), p(""), version.into()]);
        fs::create_dir_all(d.join("ghidra/support")).unwrap();
        let f = d.join("ghidra/support/analyzeHeadless");
        fs::write(&f, format!("#!/bin/sh\nshift 9\ncp $1 {}\ncat {SRC}/fake/ghidra.txt > $2", p("feed.txt"))).unwrap();
        fs::set_permissions(&f, fs::Permissions::from_mode(0o755)).unwrap();
        let mut homes = vec![p("ghidra")];
        // the real one takes a while, so only where something in there is different
        if ["24.0", "24.1", "24.4", "31", "39", "108"].contains(&version) {
            homes.extend(std::env::var("GHIDRA_INSTALL_DIR"));
        }
        for (i, home) in homes.iter().enumerate() {
            let to = format!("all{i}");
            let o = Command::new(env!("CARGO_BIN_EXE_unmeta")).args([p("game.so"), p("game.dat"), p(&to), "--source".into()]).env("GHIDRA_INSTALL_DIR", home).output().unwrap();
            assert!(o.status.success(), "{version} {o:?}");
            if i == 0 {
                // every one of these throws by calling the one before it
                let feed = fs::read_to_string(d.join("feed.txt")).unwrap();
                let names = Command::new("nm").arg(d.join("game.so")).output().map(|o| String::from_utf8(o.stdout).unwrap());
                for l in names.unwrap().lines().filter(|l| l.contains(" throw") || l.ends_with("_error") || l.ends_with(" start_class")) {
                    let (at, name) = l.split_once(' ').unwrap();
                    let at = u64::from_str_radix(at, 16).unwrap();
                    let want = match &name[2..] {
                        "null_error" => format!("\nN\t{at}\tnull\n"),
                        "range_error" => format!("\nN\t{at}\trange\n"),
                        "start_class" => format!("\nW\t{at}\tstart\n"),
                        _ => format!("\nN\t{at}\n"),
                    };
                    assert!(version == "106" && name.ends_with("start_class") || feed.contains(&want), "{version}: {name}\n{feed}");
                }
            }
            for f in fs::read_dir(format!("{SRC}/fake/csharp")).unwrap() {
                let f = f.unwrap();
                let got = plain(&d.join(&to).join("source/csharp/Assembly-CSharp/Fake/Space").join(f.file_name()));
                assert!(got == fs::read_to_string(f.path()).unwrap(), "{version} {home}: {got}\n{o:?}");
            }
        }
        let o = Command::new(env!("CARGO_BIN_EXE_unmeta")).args([p("game.so"), p("game.dat"), p("names"), "--readable".into()]).output().unwrap();
        assert!(o.status.success(), "{version} {o:?}");
        same_script(&p("names/script.json"), &p("want.json"));
        let py = "import json,sys; a=[l.rstrip().split('\\t') for l in open(sys.argv[1])]; a={l[1]: l[2] for l in a if l[0]=='L'}; b=json.load(open(sys.argv[2])); assert a==b, (a, b)";
        sh("python3", &["-c".into(), py.into(), p("feed.txt"), p("slots.json")]);
    }
}

/// il2cpp.h against the c structs the made-up game was compiled from: every field has to sit where the compiler put it
#[test]
fn a_header_that_matches_the_compiler() {
    const SAME: &[(&str, &str, &str)] = &[
        ("Player", "Player", "health speed name target scores"),
        ("Enemy", "Enemy", "armor hits owner stats x"),
        ("Stats", "Stats", "str dex wis luck sum"),
        ("Type4_Spot", "Spot", "x y z"),
        ("Coin", "Coin", "worth next marks weight"),
        ("Purse", "Purse", "coins best note full empty"),
        ("Bag", "Bag", "coins enemies owner left open"),
        ("Maker", "Maker", "state who owner next left"),
        ("Counter", "Counter", "thing any size more"),
        ("Broken", "Broken", "why a b c d"),
        ("Hall", "Hall", "pressed door key coin any"),
        ("Ghost", "Ghost", "last any two three four"),
        ("Tools", "Tools", "pairs first"),
        ("Type0_int__string_", "Pairs", "first second"),
    ];
    for version in ["24.0", "24.4", "27", "31", "39", "106"] {
        let d = dir(&format!("header{version}"));
        let p = |n: &str| d.join(n).display().to_string();
        sh("python3", &[format!("{SRC}/fake/game.py"), p(""), version.into()]);
        let o = Command::new(env!("CARGO_BIN_EXE_unmeta")).args([p("game.so"), p("game.dat"), p("all"), "--readable".into()]).output().unwrap();
        assert!(o.status.success(), "{version} {o:?}");
        let clang = |file: String, strict: &str| {
            let more = ["--target=aarch64-linux-android24", "-std=c11", "-ffreestanding", "-fsyntax-only", strict, "-I", &p("all"), "-I", &p("")];
            sh("clang", &more.iter().map(|a| a.to_string()).chain([file]).collect::<Vec<_>>());
        };
        // every type script.json takes or points at has to be in there
        let py = "import json,re,sys; j=json.load(open(sys.argv[1])); h=open(sys.argv[2]).read(); s=' '.join(str(r.get('Signature')) for k,v in j.items() if k!='Addresses' for r in v); \
            gone=set(re.findall(r'\\b(\\w+(?:_o|_c|_array))(?=\\*| \\w+[,)])', s))-set(re.findall(r'typedef struct (\\w+) ', h)); assert not gone, gone";
        sh("python3", &["-c".into(), py.into(), p("all/script.json"), p("all/il2cpp.h")]);
        // int, bool and object have their class looked at like any other
        let h = fs::read_to_string(d.join("all/il2cpp.h")).unwrap();
        assert!(h.contains("typedef struct System_Object_c System_Object_c;"), "{version}");
        // on its own it has to go through without a word
        fs::write(d.join("alone.c"), "#include \"il2cpp.h\"\n").unwrap();
        clang(p("alone.c"), "-Werror");
        let mut c = String::from("#include \"game.c\"\n#include \"il2cpp.h\"\n#define SAME(a, b, c, d) _Static_assert(__builtin_offsetof(a, b) == __builtin_offsetof(c, d), #a \".\" #b);\n");
        for (ours, theirs, fields) in SAME {
            for f in fields.split(' ') {
                // Purse has its parent's fields in front, the c does that with `Coin up`
                let _ = writeln!(c, "SAME(Fake_Space_{ours}_o, {f}, {theirs}, {f})");
            }
        }
        for f in ["worth", "next", "marks", "weight"] {
            let _ = writeln!(c, "SAME(Fake_Space_Purse_o, {f}, Coin, {f})");
        }
        // names c# makes up, and the ones a <int, string> parent brings along
        for (ours, theirs) in [("Coin_o, _Rare_k__BackingField", "Coin, rare"), ("Tools_o, _size", "Tools, size"), ("Type0_int__string__o, _items", "Pairs, items"), ("Type0_int__string__o, _version", "Pairs, version")] {
            let _ = writeln!(c, "SAME(Fake_Space_{ours}, {theirs})");
        }
        c += "SAME(Fake_Space_Counter_c, static_fields, Class, statics)\n";
        c += "SAME(System_Int32_array, m_Items, Ints, items)\n";
        c += "SAME(System_String_o, chars, String, chars)\n";
        c += "_Static_assert(__builtin_offsetof(struct Fake_Space_Counter_statics, count) == 0, \"count\");\n";
        c += "_Static_assert(sizeof(Fake_Space_Stats_o) == sizeof(Stats) && sizeof(Fake_Space_Type4_Spot_o) == sizeof(Spot), \"values\");\n";
        fs::write(d.join("check.c"), c).unwrap();
        clang(p("check.c"), "-w");
    }
}

/// both have to say exactly the same about every method and every global
fn same_script(got: &str, want: &str) {
    let py = "import json,sys; a,b=(json.load(open(p)) for p in sys.argv[1:]); assert a.keys()==b.keys(); bad=[(k,x,y) for k in a for x,y in zip(a[k],b[k]) if x!=y]; assert not bad, bad[:4]; assert a==b, {k:(len(a[k]),len(b[k])) for k in a}";
    sh("python3", &["-c".into(), py.into(), got.into(), want.into()]);
}

/// a .cs file without where every method is, that depends on the compiler
fn plain(f: &std::path::Path) -> String {
    let s = fs::read_to_string(f).unwrap();
    s.lines().map(|l| if l.contains(" // 0x") && (!l.contains("; // 0x") || l.contains(" extern ")) { l.split(" // 0x").next().unwrap() } else { l }.to_string() + "\n").collect()
}

/// the metadata isn't always the only locked thing
#[test]
fn other_locked_files_in_a_unity_game() {
    let (d, apk, want) = fake_apk("more_locked", "35");
    let o = Command::new(env!("CARGO_BIN_EXE_unmeta")).args([apk("more_locked"), d.join("all").display().to_string(), "--ui".into()]).output().unwrap();
    let said = String::from_utf8_lossy(&o.stdout).into_owned();
    assert!(o.status.success(), "{o:?}");
    assert!(fs::read(d.join("all/assets/bin/Data/Managed/Metadata/global-metadata.dat")).unwrap() == want);
    let levels: String = (0..30).map(|i| format!("{{\"id\": {i}, \"name\": \"level {i}\"}}")).collect::<Vec<_>>().join(", ");
    assert_eq!(fs::read_to_string(d.join("all/assets/levels.json")).unwrap(), format!("{{\"levels\": [{levels}]}}"));
    assert!(!d.join("all/assets/shop.json").exists() && said.contains("@left 1\n") && said.contains("1 still locked"), "{said}");
}

/// what the progress squares are made of
#[test]
fn says_which_step_its_on() {
    let (d, apk, _) = fake_apk("steps", "31");
    let o = Command::new(env!("CARGO_BIN_EXE_unmeta")).args([&apk("normal"), &d.join("out.dat").display().to_string(), "--ui"]).output().unwrap();
    let said = String::from_utf8_lossy(&o.stdout).into_owned();
    assert!(said.contains("@stages Read=the app's files|Find=the game's functions|Decrypt=the locked file|Rebuild=the file's sections\n"), "{said}");
    let mut steps: Vec<&str> = said.lines().filter_map(|l| l.strip_prefix("@at ")?.split(' ').next()).collect();
    steps.dedup();
    assert_eq!(steps, ["1", "2", "3", "4"], "{said}");
}

/// a step that takes long has to keep talking, and what it says has to be true
#[test]
fn keeps_talking_while_its_busy() {
    let want = &clean().1;
    exact(build("slow", "in_place", &["-O1", "-DSLOW=1500"], &xor(want)), want);
    let p = |n: &str| format!("{}/slow/{n}", env!("CARGO_TARGET_TMPDIR"));
    let o = Command::new(env!("CARGO_BIN_EXE_unmeta")).args([p("game.so"), p("meta.dat"), p("out.dat"), "--ui".into()]).output().unwrap();
    let said = String::from_utf8_lossy(&o.stdout).into_owned();
    assert!(o.status.success() && fs::read(p("out.dat")).unwrap() == *want, "{o:?}");
    let parts: Vec<u32> = said.lines().filter_map(|l| l.strip_prefix("@at 3 ")?.split(' ').next()?.parse().ok()).collect();
    // it goes through the file at the same speed all the way, so that's what the numbers have to look like
    assert!(parts.len() > 5 && parts.windows(2).all(|w| w[0] <= w[1]) && *parts.last().unwrap() > 900, "{said}");
    assert!(parts.iter().any(|p| (200..450).contains(p)) && parts.iter().any(|p| (550..800).contains(p)), "{said}");
    assert!(said.contains(" million steps"), "{said}");
}

/// a try only gets so long, but one that's getting somewhere isn't cut off because the computer is slow
#[test]
fn slow_computer() {
    let want = &clean().1;
    exact(build("slower", "in_place", &["-O1", "-DSLOW=1500"], &xor(want)), want);
    let p = |n: &str| format!("{}/slower/{n}", env!("CARGO_TARGET_TMPDIR"));
    let _ = fs::remove_file(p("out.dat"));
    let o = Command::new(env!("CARGO_BIN_EXE_unmeta")).env("UNMETA_TRY", "700").args([p("game.so"), p("meta.dat"), p("out.dat"), "--ui".into()]).output().unwrap();
    assert!(o.status.success() && fs::read(p("out.dat")).unwrap() == *want, "{o:?}");
    // the first one is enough, it doesn't have to start over
    let said = String::from_utf8_lossy(&o.stdout).into_owned();
    assert!(said.matches("@at 3 0 ").count() == 1, "{said}");
}

/// with several cores the answers come in any order, that can't change anything: same loader, same bytes, same things said
fn same_with_more_cores(name: &str, want: &[u8]) -> Vec<String> {
    let p = |n: &str| format!("{}/{name}/{n}", env!("CARGO_TARGET_TMPDIR"));
    let go = |cores: &str| {
        let _ = fs::remove_file(p("out.dat"));
        let begin = std::time::Instant::now();
        let o = Command::new(env!("CARGO_BIN_EXE_unmeta")).env("UNMETA_THREADS", cores).args([p("game.so"), p("meta.dat"), p("out.dat"), "-v".into(), "--ui".into()]).output().unwrap();
        let said = String::from_utf8_lossy(&o.stdout).into_owned();
        assert!(o.status.success() && fs::read(p("out.dat")).unwrap() == want, "{o:?}");
        // it says something ten times a second at most, so a quick computer is done before there's a fourth one
        let quick = begin.elapsed().as_millis() < 1000;
        // the second round starts over, and says so when there's been nothing to say for a while
        for (i, round) in said.split("@at 2 0 reading its ").flat_map(|r| r.split("none of those worked")).filter(|r| r.contains("@at 2 ")).enumerate() {
            let parts: Vec<u32> = round.lines().filter_map(|l| l.strip_prefix("@at 2 ")?.split(' ').next()?.parse().ok()).collect();
            assert!((i > 0 || quick || parts.len() > 3) && parts.windows(2).all(|w| w[0] <= w[1]), "{said}");
        }
        said.lines().filter(|l| !l.starts_with("@at ")).map(|l| l.split(" passed in ").next().unwrap().to_string()).collect::<Vec<_>>()
    };
    let one = go("1");
    for _ in 0..3 {
        assert_eq!(one, go("6"));
    }
    one
}

#[test]
fn same_loader_with_more_cores() {
    let want = &clean().1;
    let _ = build("two_askers", "two_askers", &["-O1"], &xor(want));
    let said = same_with_more_cores("two_askers", want);
    assert!(said.iter().any(|l| l.contains("(guess #37)")), "{said:?}");
}

#[test]
fn same_getters_with_more_cores() {
    let (got, want) = getters("crowd", "31", "-O1", &["-DCROWD", "-DEAGER"]);
    exact(got, &want);
    let said = same_with_more_cores("getters_crowd_so", &want);
    assert!(said.iter().any(|l| l.contains("opened bit by bit")), "{said:?}");
}

/// forgetting the output name must not eat somebody's game
#[test]
fn never_writes_over_an_app() {
    let (_, apk, _) = fake_apk("overwrite", "31");
    let (code, assets) = (apk("only_code"), apk("only_assets"));
    let before = fs::read(&assets).unwrap();
    let run = |more: &[&str]| Command::new(env!("CARGO_BIN_EXE_unmeta")).args([&code, &assets]).args(more).output().unwrap();
    let o = run(&[]);
    assert!(!o.status.success() && String::from_utf8_lossy(&o.stderr).contains("over an app"), "{o:?}");
    let o = run(&["--look"]);
    assert_eq!(String::from_utf8_lossy(&o.stdout), "made with: unity (il2cpp)\nglobal-metadata.dat is encrypted\n");
    assert!(fs::read(&assets).unwrap() == before);
}

/// one apk and nothing else = just say what's in there
#[test]
fn looks_at_any_apk() {
    let (_, apk, _) = fake_apk("looks", "31");
    for (kind, want) in [
        ("normal", "made with: unity (il2cpp)\nglobal-metadata.dat is encrypted\n"),
        ("split", "made with: unity (il2cpp)\nglobal-metadata.dat is encrypted\n"),
        ("only_code", "made with: unity (il2cpp)\n"),
        ("not_unity", "made with: plain java / kotlin\n"),
        ("flutter", "made with: flutter\n"),
        ("locked", "made with: cocos\n1 .dex file isn't really .dex inside, probably encrypted: classes2.dex\n2 .lua files aren't really .lua inside, probably encrypted: assets/a.lua ...\n"),
    ] {
        let o = Command::new(env!("CARGO_BIN_EXE_unmeta")).arg(apk(kind)).output().unwrap();
        assert_eq!((String::from_utf8_lossy(&o.stdout).as_ref(), o.status.code()), (want, Some(0)), "{kind}");
    }
}

/// the emulator is only for what's locked. when it can't do it, the rest of the app still comes out, and nothing pretends to be the metadata
#[test]
fn folder_without_the_metadata() {
    let (d, apk, _) = fake_apk("not_the_metadata", "31");
    // a loader that does nothing with it
    let (from, to) = (apk("normal"), d.join("stuck.apk"));
    let py = "import zipfile,sys\na=zipfile.ZipFile(sys.argv[1]); b=zipfile.ZipFile(sys.argv[2],'w')\nfor i in a.infolist():\n    d=a.read(i)\n    b.writestr(i.filename, bytes(x^(n*n>>3&255) for n,x in enumerate(d)) if i.filename.endswith('.dat') else d)\nb.write(sys.argv[3],'res/x.xml')\nb.writestr('classes.dex',b'dex\\n035\\0'+bytes(200))";
    let xml = d.join("x.xml");
    // <a/>, packed
    let words: [u32; 25] = [0x80003, 100, 0x1c0001, 36, 1, 0, 0x100, 32, 0, 0, 0x610101, 0x100102, 36, 1, u32::MAX, u32::MAX, 0, 0x140014, 0, 0, 0x100103, 24, 1, u32::MAX, u32::MAX];
    let mut b: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    b.extend([u32::MAX, 0].iter().flat_map(|w| w.to_le_bytes()));
    b[4] = b.len() as u8;
    fs::write(&xml, &b).unwrap();
    sh("python3", &["-I".into(), "-c".into(), py.into(), from, to.display().to_string(), xml.display().to_string()]);
    let o = Command::new(env!("CARGO_BIN_EXE_unmeta")).arg(&to).arg(d.join("got")).arg("--ui").output().unwrap();
    let said = String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success() && said.contains("global-metadata.dat stays locked: ") && said.contains("@left 1\n"), "{said}");
    let read = |p: &str| fs::read(d.join("got").join(p)).unwrap_or_else(|e| panic!("{p}: {e}\n{said}"));
    assert_eq!(String::from_utf8(read("res/x.xml")).unwrap(), "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<a />\n");
    assert!(read("lib/arm64-v8a/libil2cpp.so") == fs::read(d.join("libO2.so")).unwrap());
    assert!(!d.join("got/assets/bin/Data/Managed/Metadata/global-metadata.dat").exists());
}

#[test]
fn bad_apks_say_why() {
    let (d, apk, _) = fake_apk("bad_apk", "31");
    let out = d.join("out.dat").display().to_string();
    for (kind, why) in [("only_32bit", "32-bit"), ("no_metadata", "no global-metadata.dat"), ("not_unity", "isn't a unity game"), ("locked", "3 files are locked"), ("two_libs", "more than one"), ("damaged", "damaged"), ("bomb", "too much")] {
        let out = if kind == "locked" { out.replace(".dat", ".zip") } else { out.clone() };
        let said = unmeta_apk(&apk(kind), &out).unwrap_err();
        assert!(said.contains(why), "{kind}: {said}");
        assert!(!std::path::Path::new(&out).exists());
    }
    assert!(!std::path::Path::new(&out).exists());
    // cut short or full of junk has to be an error too, not a panic
    let whole = fs::read(apk("normal")).unwrap();
    let cut = d.join("cut.apk").display().to_string();
    for n in [0, 3, 22, whole.len() / 2, whole.len() - 1] {
        fs::write(&cut, &whole[..n]).unwrap();
        let said = unmeta_apk(&cut, &out).unwrap_err();
        assert!(said.starts_with("error: "), "{n}: {said}");
    }
}

/// real unity builds, not in this repo. ci grabs them, or point UNMETA_SAMPLES at a folder of clean .dat files
#[test]
fn real_files() {
    let Ok(from) = std::env::var("UNMETA_SAMPLES") else { return eprintln!("UNMETA_SAMPLES isn't set, skipping") };
    let mut files: Vec<_> = fs::read_dir(from).unwrap().map(|f| f.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "dat")).collect();
    files.sort();
    assert!(!files.is_empty(), "no .dat files in there");
    std::thread::scope(|s| {
        for (i, f) in files.iter().enumerate() {
            s.spawn(move || {
                let b = fs::read(f).unwrap();
                exact(build(&format!("real{i}"), "in_place", &["-O2"], &xor(&b)), &b);
                shuffle(&format!("real_shuffled{i}"), &f.display().to_string(), &["libO2.so"]);
            });
        }
    });
}

#[test]
fn already_clean() {
    exact(build("already_clean", "in_place", &["-O2"], &clean().1), &clean().1);
}

/// one bad section has to mean no file, not a slightly wrong file
#[test]
fn damaged_file_saves_nothing() {
    let mut b = clean().1.clone();
    let methods = u32::from_le_bytes(b[48..52].try_into().unwrap()) as usize;
    b[methods + 36 * 100 + 27] ^= 0x40; // a method token
    assert!(build("damaged", "in_place", &["-O2"], &xor(&b)).is_err());
}
