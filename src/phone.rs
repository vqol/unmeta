//! small android funcs a loader asks on its way to the file: put a name together, what phone is this, what time is it.
//! every answer is made up here, nothing comes from the real machine. so it's also the same every time
use crate::emu::{alloc, put, read_cstr, read_int, State};
use unicorn_engine::{RegisterARM64 as R, Unicorn};

const PAGE: u64 = 4096;
const LONGEST: usize = 1 << 16;

/// a boring phone. anything else is "not set", same as on a real one
const PHONE: [(&str, &str); 15] = [
    ("ro.build.version.sdk", "33"), ("ro.build.version.release", "13"), ("ro.product.cpu.abi", "arm64-v8a"), ("ro.product.cpu.abilist", "arm64-v8a"),
    ("ro.hardware", "qcom"), ("ro.board.platform", "kona"), ("ro.product.brand", "generic_brand"), ("ro.product.manufacturer", "generic_brand"),
    ("ro.product.model", "phone"), ("ro.product.device", "phone"), ("ro.product.name", "phone"), ("ro.build.type", "user"), ("ro.build.tags", "release-keys"),
    ("ro.debuggable", "0"), ("ro.secure", "1"),
];

/// where printf gets its next value from: registers first, then the stack
pub struct Args {
    ints: Vec<u64>,
    floats: Vec<u64>,
    stack: u64,
}

impl Args {
    /// right here in this call, behind `named` normal ones
    pub fn here(uc: &Unicorn<State>, named: usize) -> Args {
        const X: [R; 8] = [R::X0, R::X1, R::X2, R::X3, R::X4, R::X5, R::X6, R::X7];
        const D: [R; 8] = [R::D0, R::D1, R::D2, R::D3, R::D4, R::D5, R::D6, R::D7];
        let get = |r: &[R]| r.iter().rev().map(|r| uc.reg_read(*r).unwrap_or(0)).collect();
        Args { ints: get(&X[named..]), floats: get(&D), stack: uc.reg_read(R::SP).unwrap_or(0) }
    }

    /// a va_list: stack, end of the saved ints, end of the saved floats, and how far before those it is
    pub fn list(uc: &Unicorn<State>, at: u64) -> Args {
        let word = |o: u64| read_int(uc, at.wrapping_add(o), 8);
        let saved = |top: u64, off: u64, step: u64| {
            let off = read_int(uc, at.wrapping_add(off), 4) as i32 as i64;
            let n = if (-128..0).contains(&off) { off.unsigned_abs() / step } else { 0 };
            (0..n).rev().map(|i| read_int(uc, top.wrapping_add_signed(off).wrapping_add(i * step), 8)).collect()
        };
        Args { ints: saved(word(8), 24, 8), floats: saved(word(16), 28, 16), stack: word(0) }
    }

    pub fn next(&mut self, uc: &Unicorn<State>, float: bool) -> u64 {
        let regs = if float { &mut self.floats } else { &mut self.ints };
        regs.pop().unwrap_or_else(|| {
            self.stack = self.stack.wrapping_add(8);
            read_int(uc, self.stack.wrapping_sub(8), 8)
        })
    }
}

type Letters<'a> = std::iter::Peekable<std::iter::Copied<std::slice::Iter<'a, u8>>>;

fn format(uc: &Unicorn<State>, f: &[u8], mut args: Args) -> Vec<u8> {
    let mut out = vec![];
    let mut f: Letters = f.iter().copied().peekable();
    while let Some(c) = f.next() {
        if out.len() > LONGEST {
            break;
        }
        if c != b'%' {
            out.push(c);
            continue;
        }
        let (mut left, mut zero, mut plus, mut space, mut alt) = (false, false, false, false, false);
        while let Some(x) = f.next_if(|x| b"-0+ #".contains(x)) {
            match x {
                b'-' => left = true,
                b'0' => zero = true,
                b'+' => plus = true,
                b' ' => space = true,
                _ => alt = true,
            }
        }
        let number = |f: &mut Letters, args: &mut Args| -> i64 {
            if f.next_if_eq(&b'*').is_some() {
                return args.next(uc, false) as i32 as i64;
            }
            let mut n = 0i64;
            while let Some(d) = f.next_if(|x: &u8| x.is_ascii_digit()) {
                n = (n * 10 + (d - b'0') as i64).min(LONGEST as i64);
            }
            n
        };
        let mut width = number(&mut f, &mut args);
        if width < 0 {
            (left, width) = (true, -width);
        }
        let most = f.next_if_eq(&b'.').map(|_| number(&mut f, &mut args)).filter(|n| *n >= 0).map(|n| (n as usize).min(LONGEST));
        let mut size = 32;
        while let Some(x) = f.next_if(|x| b"hlzjtqL".contains(x)) {
            size = match (x, size) {
                (b'h', 16) => 8,
                (b'h', _) => 16,
                _ => 64,
            };
        }
        let Some(kind) = f.next() else { break };
        // what goes in front of zeros: a sign or 0x
        let mut front = String::new();
        let mut text: Vec<u8> = match kind {
            b'%' => {
                out.push(b'%');
                continue;
            }
            b'c' => vec![args.next(uc, false) as u8],
            b's' => {
                let p = args.next(uc, false);
                let mut s = if p == 0 { b"(null)".to_vec() } else { read_cstr(uc, p) };
                s.truncate(most.unwrap_or(LONGEST));
                s
            }
            b'd' | b'i' => {
                let v = (args.next(uc, false) << (64 - size)) as i64 >> (64 - size);
                front = if v < 0 { "-" } else if plus { "+" } else if space { " " } else { "" }.into();
                v.unsigned_abs().to_string().into()
            }
            b'u' | b'x' | b'X' | b'o' | b'p' => {
                let v = if kind == b'p' { args.next(uc, false) } else { args.next(uc, false) << (64 - size) >> (64 - size) };
                if kind == b'p' || alt && v != 0 && kind != b'u' {
                    front = match kind { b'X' => "0X", b'o' => "0", _ => "0x" }.into();
                }
                match kind { b'u' => format!("{v}"), b'X' => format!("{v:X}"), b'o' => format!("{v:o}"), _ => format!("{v:x}") }.into()
            }
            b'f' | b'F' | b'g' | b'G' | b'e' | b'E' => {
                let v = f64::from_bits(args.next(uc, true));
                front = if v.is_sign_negative() { "-" } else if plus { "+" } else { "" }.into();
                // nobody puts these in a file name, close is fine
                if matches!(kind, b'f' | b'F') { format!("{:.*}", most.unwrap_or(6).min(99), v.abs()) } else { format!("{}", v.abs()) }.into()
            }
            // no idea how much it would take, so everything behind it would be wrong too
            _ => break,
        };
        let int = b"diuxXop".contains(&kind);
        if let (true, Some(n)) = (int, most) {
            text.splice(0..0, vec![b'0'; n.saturating_sub(text.len())]);
        }
        let room = (width as usize).min(LONGEST).saturating_sub(text.len() + front.len());
        let zeros = if zero && !left && !(int && most.is_some()) && !b"sc".contains(&kind) { room } else { 0 };
        if !left {
            out.resize(out.len() + room - zeros, b' ');
        }
        out.extend(front.bytes());
        out.resize(out.len() + zeros, b'0');
        out.append(&mut text);
        if left {
            out.resize(out.len() + room, b' ');
        }
    }
    out
}

/// like strtol: spaces, a sign, maybe 0x, then as many digits as there are. also says where it stopped
fn number(s: &[u8], base: u64) -> (u64, usize) {
    let mut i = s.iter().take_while(|c| c.is_ascii_whitespace()).count();
    let minus = s.get(i) == Some(&b'-');
    i += matches!(s.get(i), Some(b'-' | b'+')) as usize;
    let hex = s.get(i) == Some(&b'0') && matches!(s.get(i + 1), Some(b'x' | b'X')) && s.get(i + 2).is_some_and(|c| c.is_ascii_hexdigit());
    let base = match base {
        0 | 16 if hex => {
            i += 2;
            16
        }
        0 if s.get(i) == Some(&b'0') => 8,
        0 => 10,
        2..=36 => base as u32,
        _ => return (0, 0),
    };
    let from = i;
    let mut v = 0u64;
    while let Some(d) = s.get(i).and_then(|c| (*c as char).to_digit(base)) {
        v = v.wrapping_mul(base as u64).wrapping_add(d as u64);
        i += 1;
    }
    if i == from { (0, 0) } else { (if minus { v.wrapping_neg() } else { v }, i) }
}

/// None = not one of these
pub fn import(uc: &mut Unicorn<State>, name: &str, [a, b, c]: [u64; 3]) -> Option<u64> {
    let x = |uc: &Unicorn<State>, r: R| uc.reg_read(r).unwrap_or(0);
    // it moves on while the game runs, or something that waits for it never stops waiting
    let nanos = uc.get_data().ticks * 100;
    Some(match name {
        "snprintf" | "sprintf" | "__snprintf_chk" | "__sprintf_chk" | "vsnprintf" | "vsprintf" | "__vsnprintf_chk" | "__vsprintf_chk" => {
            // how many normal args come before the values. the format is the last of those
            let named = 2 + name.contains("snprintf") as usize + if name.ends_with("_chk") { 2 } else { 0 };
            let at = x(uc, [R::X1, R::X2, R::X3, R::X4][named - 2]);
            let args = if name.contains("vs") { Args::list(uc, x(uc, [R::X2, R::X3, R::X4, R::X5][named - 2])) } else { Args::here(uc, named) };
            let mut s = format(uc, &read_cstr(uc, at), args);
            let n = s.len();
            if name.contains("snprintf") {
                if b == 0 {
                    return Some(n as u64);
                }
                s.truncate((b - 1).min(LONGEST as u64) as usize);
            }
            s.push(0);
            put(uc, a, &s);
            n as u64
        }
        "strtol" | "strtoul" | "strtoll" | "strtoull" | "strtoimax" | "strtoumax" | "atoi" | "atol" | "atoll" => {
            let ato = name.starts_with("ato");
            let (v, n) = number(&read_cstr(uc, a), if ato { 10 } else { c });
            if !ato && b != 0 {
                put(uc, b, &a.wrapping_add(n as u64).to_le_bytes());
            }
            v
        }
        "strnlen" => read_cstr(uc, a).len().min(b as usize) as u64,
        "strcasecmp" | "strncasecmp" => {
            let most = if name == "strcasecmp" { 512 } else { c.min(512) as usize };
            let [p, q] = [a, b].map(|p| {
                let mut s = read_cstr(uc, p).to_ascii_lowercase();
                s.truncate(most);
                s
            });
            p.cmp(&q) as i64 as u64
        }
        "memchr" => {
            let n = c.min(1 << 20);
            // it can stop before the end, so the rest doesn't have to be real memory
            let at = |p: u64| {
                let mut v = [0u8];
                uc.mem_read(p, &mut v).ok().map(|_| v[0])
            };
            (0..n).map(|i| a.wrapping_add(i)).map_while(|p| at(p).map(|v| (p, v))).find(|x| x.1 == b as u8).map_or(0, |x| x.0)
        }
        "tolower" => (a as u8).to_ascii_lowercase() as u64,
        "toupper" => (a as u8).to_ascii_uppercase() as u64,
        // 1 = go on and set it up. always saying "done already" leaves tables empty
        "__cxa_guard_acquire" => (read_int(uc, a, 1) == 0) as u64,
        "__cxa_guard_release" => {
            put(uc, a, &[1]);
            0
        }
        "sysconf" => match a {
            0x27 | 0x28 => PAGE,
            0x60 | 0x61 => 8,
            0x62 => (6 << 30) / PAGE,
            _ => u64::MAX,
        },
        "getpagesize" => PAGE,
        "getauxval" if a == 6 => PAGE,
        "getpid" | "gettid" => 4321,
        "getppid" => 800,
        "getuid" | "geteuid" => 10123,
        "__system_property_get" => {
            let n = read_cstr(uc, a);
            let v = PHONE.iter().find(|p| p.0.as_bytes() == n).map_or("", |p| p.1);
            put(uc, b, &[v.as_bytes(), &[0]].concat());
            v.len() as u64
        }
        "time" => {
            let t = 1_700_000_000 + nanos / 1_000_000_000;
            if a != 0 {
                put(uc, a, &t.to_le_bytes());
            }
            t
        }
        "clock_gettime" | "gettimeofday" => {
            // 0 = the date, everything else counts from when the phone was turned on
            let (at, wall, part) = if name == "gettimeofday" { (a, true, 1000) } else { (b, a as u32 == 0, 1) };
            let s = if wall { 1_700_000_000 } else { 50_000 } + nanos / 1_000_000_000;
            put(uc, at, &[s.to_le_bytes(), (nanos % 1_000_000_000 / part).to_le_bytes()].concat());
            0
        }
        "usleep" | "nanosleep" | "sleep" => {
            uc.get_data_mut().ticks += 1_000_000;
            0
        }
        _ => return None,
    })
}

/// numbers for the made-up text files, far from the ones for the metadata
const NOTES: u64 = 0x4000_0000;
const FAIL: u64 = u64::MAX;

fn app(lib: &str) -> String {
    format!("/data/app/~~aGVsbG8gdGhlcmU==/com.game.app-aGVsbG8gd29ybGQ==/lib/arm64/{lib}")
}

/// text files every phone has. a game reads them to find itself in memory, or to see if somebody's watching. nobody is
fn note(uc: &Unicorn<State>, name: &[u8]) -> Option<Vec<u8>> {
    let name = std::str::from_utf8(name).ok()?;
    let own = name.strip_prefix("/proc/self/").or_else(|| name.strip_prefix("/proc/4321/")).or_else(|| name.strip_prefix("/proc/self/task/4321/"));
    let mut out = String::new();
    use std::fmt::Write;
    match (own, name) {
        (Some("maps" | "smaps"), _) => {
            let mut line = |from: u64, to: u64, what: &str, off: u64, name: &str| {
                let _ = writeln!(out, "{from:x}-{to:x} {what} {off:08x} fe:01 {:<26} {name}", if name.starts_with('/') { 4711 } else { 0 });
            };
            for (i, (name, from, to, what)) in uc.get_data().spots.iter().enumerate() {
                let first = uc.get_data().spots[..=i].iter().find(|s| s.0 == *name).map_or(*from, |s| s.1);
                line(*from, *to, what, from - first, &app(name));
            }
            let own = uc.get_data().spots.len() as u64;
            // where the made-up funcs are. as far as the game knows, that's android's libc
            line(crate::elf::IMPORT_BASE, crate::elf::IMPORT_BASE + 0x1000 * (own + 1), "r-xp", 0, "/apex/com.android.runtime/lib64/bionic/libc.so");
        }
        (Some("status"), _) => out += "Name:\tcom.game.app\nUmask:\t0077\nState:\tR (running)\nTgid:\t4321\nNgid:\t0\nPid:\t4321\nPPid:\t800\nTracerPid:\t0\nUid:\t10123\t10123\t10123\t10123\nGid:\t10123\t10123\t10123\t10123\nThreads:\t24\nSeccomp:\t2\n",
        (Some("cmdline"), _) => out += "com.game.app\0",
        (Some("comm"), _) => out += "com.game.app\n",
        (Some("wchan"), _) => out += "0",
        (_, "/proc/cpuinfo") => {
            for i in 0..8 {
                let _ = write!(out, "processor\t: {i}\nBogoMIPS\t: 38.40\nFeatures\t: fp asimd evtstrm aes pmull sha1 sha2 crc32 atomics fphp asimdhp\nCPU implementer\t: 0x41\nCPU architecture: 8\nCPU variant\t: 0x1\nCPU part\t: 0xd0d\nCPU revision\t: 0\n\n");
            }
            out += "Hardware\t: qcom\n";
        }
        _ => return None,
    }
    Some(out.into_bytes())
}

/// everything you can do with those files. None = it's about another one
pub fn notes(uc: &mut Unicorn<State>, name: &str, [a, b, c, d]: [u64; 4]) -> Option<u64> {
    let path = match name {
        "open" | "open64" | "__open_2" | "fopen" | "fopen64" | "access" | "stat" | "lstat" => a,
        "openat" | "openat64" | "__openat_2" | "faccessat" => b,
        "readlink" | "readlinkat" => {
            let (at, to, n) = if name == "readlink" { (a, b, c) } else { (b, c, d) };
            let what = read_cstr(uc, at);
            if what != b"/proc/self/exe" && what != b"/proc/4321/exe" {
                return Some(FAIL);
            }
            let v = &b"/system/bin/app_process64"[..];
            put(uc, to, &v[..v.len().min(n as usize)]);
            return Some(v.len().min(n as usize) as u64);
        }
        "dladdr" => {
            let hit = uc.get_data().spots.iter().find(|s| (s.1..s.2).contains(&a)).map(|s| s.0.clone())?;
            let base = uc.get_data().spots.iter().find(|s| s.0 == hit)?.1;
            let at = text(uc, &app(&hit));
            put(uc, b, &[at, base, 0, 0].iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>());
            return Some(1);
        }
        "sscanf" | "__isoc99_sscanf" | "vsscanf" => {
            let args = if name.starts_with('v') { Args::list(uc, c) } else { Args::here(uc, 2) };
            let (s, f) = (read_cstr(uc, a), read_cstr(uc, b));
            return Some(scan(uc, &s, &f, args));
        }
        _ => {
            // the file is the last thing for some of these
            let f = match name {
                "fgets" | "__fgets_chk" | "getline" => c,
                "fread" | "__fread_chk" => d,
                "read" | "__read_chk" | "fgetc" | "getc" | "feof" | "fclose" | "close" | "fileno" | "rewind" => a,
                _ => return None,
            };
            let i = usize::try_from((f & 0xffff_ffff).checked_sub(NOTES)?).ok()?;
            let (all, pos) = uc.get_data_mut().notes.get_mut(i)?;
            let left = &all[(*pos).min(all.len())..];
            let line = |most: usize| left.iter().position(|b| *b == b'\n').map_or(left.len(), |n| n + 1).min(most);
            let n = match name {
                "feof" => return Some(left.is_empty() as u64),
                "fileno" => return Some(a),
                "rewind" => { *pos = 0; return Some(0) }
                "fclose" | "close" => return Some(0),
                "fgetc" | "getc" => left.len().min(1),
                "fgets" | "__fgets_chk" => line((b as u32 as usize).saturating_sub(1)),
                "getline" => line(left.len()),
                "read" | "__read_chk" => left.len().min(c as usize),
                _ => left.len().min(b.saturating_mul(c) as usize),
            };
            let mut got = left[..n].to_vec();
            *pos += n;
            return Some(match name {
                "fgetc" | "getc" => got.first().map_or(FAIL, |b| *b as u64),
                "read" | "__read_chk" => { put(uc, b, &got); n as u64 }
                "fread" | "__fread_chk" => { put(uc, a, &got); (n as u64).checked_div(b)? }
                _ if n == 0 => if name == "getline" { FAIL } else { 0 },
                "getline" => {
                    got.push(0);
                    let at = alloc(uc, got.len() as u64, 16);
                    put(uc, at, &got);
                    put(uc, a, &at.to_le_bytes());
                    put(uc, b, &(got.len() as u64).to_le_bytes());
                    n as u64
                }
                _ => { got.push(0); put(uc, a, &got); a }
            });
        }
    };
    let n = read_cstr(uc, path);
    let v = note(uc, &n)?;
    if !name.contains("open") {
        return if name.contains("access") { Some(0) } else { None };
    }
    let all = &mut uc.get_data_mut().notes;
    // one that never closes anything starts over at the first one
    if all.len() >= 256 {
        all.clear();
    }
    all.push((v, 0));
    Some(NOTES + all.len() as u64 - 1)
}

fn text(uc: &mut Unicorn<State>, s: &str) -> u64 {
    let at = alloc(uc, s.len() as u64 + 1, 16);
    put(uc, at, s.as_bytes());
    at
}

/// what dl_iterate_phdr says about a lib: where, its name, its program headers and how many
pub fn about_the_game(uc: &mut Unicorn<State>) -> u64 {
    let Some((name, base, ..)) = uc.get_data().spots.first().cloned() else { return 0 };
    let name = text(uc, &app(&name));
    let (ph, n) = (read_int(uc, base + 32, 8), read_int(uc, base + 56, 2));
    let at = alloc(uc, 64, 16);
    put(uc, at, &[base, name, base.wrapping_add(ph), n].iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>());
    at
}

/// sscanf. gives back how many it found
fn scan(uc: &mut Unicorn<State>, s: &[u8], f: &[u8], mut args: Args) -> u64 {
    let (mut i, mut k, mut found) = (0, 0, 0);
    let skip = |i: &mut usize| while s.get(*i).is_some_and(|c| c.is_ascii_whitespace()) { *i += 1 };
    while let Some(&c) = f.get(k) {
        k += 1;
        if c.is_ascii_whitespace() {
            skip(&mut i);
            continue;
        }
        if c != b'%' {
            if s.get(i) != Some(&c) {
                return found;
            }
            i += 1;
            continue;
        }
        let keep = f.get(k) != Some(&b'*');
        k += !keep as usize;
        let mut most = 0usize;
        while let Some(d) = f.get(k).filter(|c| c.is_ascii_digit()) {
            most = most.saturating_mul(10).saturating_add((d - b'0') as usize);
            k += 1;
        }
        let most = if most == 0 { usize::MAX } else { most };
        let mut size = 4;
        while let Some(c) = f.get(k).filter(|c| b"lhjzt".contains(c)) {
            size = if *c == b'h' { size / 2 } else { 8 };
            k += 1;
        }
        let Some(&kind) = f.get(k) else { return found };
        k += 1;
        if !matches!(kind, b'c' | b'[' | b'n' | b'%') {
            skip(&mut i);
        }
        let left = &s[i.min(s.len())..];
        let left = &left[..left.len().min(most)];
        let run = |fits: &dyn Fn(u8) -> bool| left.iter().position(|c| !fits(*c)).unwrap_or(left.len());
        let mut out = match kind {
            b'n' => {
                let at = args.next(uc, false);
                put(uc, at, &(i as u64).to_le_bytes()[..size]);
                continue;
            }
            b's' => left[..run(&|c| !c.is_ascii_whitespace())].to_vec(),
            b'c' => left[..left.len().min(if most == usize::MAX { 1 } else { most })].to_vec(),
            b'[' => {
                let not = f.get(k) == Some(&b'^');
                k += not as usize;
                // a ] right at the start is one of the letters
                let Some(end) = f.get(k + 1..).and_then(|r| r.iter().position(|c| *c == b']')) else { return found };
                let set = &f[k..k + 1 + end];
                k += end + 2;
                let has = |c: u8| set.contains(&c) || set.windows(3).any(|w| w[1] == b'-' && (w[0]..=w[2]).contains(&c));
                left[..run(&|c| has(c) != not)].to_vec()
            }
            b'd' | b'u' | b'x' | b'X' | b'p' | b'i' | b'o' => {
                let base = match kind { b'd' | b'u' => 10, b'o' => 8, b'i' => 0, _ => 16 };
                let (v, n) = number(left, base);
                if n == 0 {
                    return found;
                }
                i += n;
                if keep {
                    let at = args.next(uc, false);
                    put(uc, at, &v.to_le_bytes()[..if kind == b'p' { 8 } else { size.max(1) }]);
                    found += 1;
                }
                continue;
            }
            _ => return found,
        };
        if out.is_empty() {
            return found;
        }
        i += out.len();
        if keep {
            if kind != b'c' {
                out.push(0);
            }
            let at = args.next(uc, false);
            put(uc, at, &out);
            found += 1;
        }
    }
    found
}
