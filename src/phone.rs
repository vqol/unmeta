//! small android funcs a loader asks on its way to the file: put a name together, what phone is this, what time is it.
//! every answer is made up here, nothing comes from the real machine. so it's also the same every time
use crate::emu::{put, read_cstr, read_int, State};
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
