//! scores funcs that look like "read a file then xor-decrypt chunks of it"
use crate::elf::{bl_target, u32at, Elf};

pub fn candidates(e: &Elf, max: usize) -> Vec<(u64, usize)> {
    let mut v: Vec<(u64, usize)> = vec![];
    for &(s, end) in &e.funcs {
        if end - s < 40 || end - s > 0x10000 {
            continue;
        }
        let ins: Vec<u32> = (s..end).step_by(4).map(|a| u32at(&e.image, a as usize)).collect();
        let (mut loops, mut calls) = (0usize, 0usize);
        for (k, &i) in ins.iter().enumerate() {
            if bl_target(i, 0).is_some() {
                calls += 1;
            }
            // short backwards branch = tight loop (plain `b` too, -O0 tests at the top)
            let back = if i >> 24 == 0x54 || (i >> 25) & 0x3f == 0x1a {
                ((i << 8) as i32 >> 13) as i64
            } else if i >> 26 == 5 {
                ((i << 6) as i32 >> 6) as i64
            } else {
                0
            };
            if (-96..0).contains(&back) {
                let from = k.saturating_sub((-back) as usize);
                let body = &ins[from..k];
                let load = body.iter().any(|&x| is_load(x));
                let store = body.iter().any(|&x| is_store(x));
                let mix = body.iter().any(|&x| is_eor(x));
                if load && store && mix {
                    loops += 1;
                }
            }
        }
        if loops > 0 && calls > 0 {
            v.push((s, loops * 4 + calls.min(16)));
        }
    }
    v.sort_by_key(|x| std::cmp::Reverse(x.1));
    v.truncate(max);
    v
}

fn is_mem(i: u32) -> bool {
    (i >> 27) & 7 == 7 && (i >> 24) & 3 != 2 || (i >> 27) & 7 == 5
}
fn is_load(i: u32) -> bool {
    is_mem(i) && (i >> 22) & 3 != 0 && (i >> 22) & 1 == 1
}
fn is_store(i: u32) -> bool {
    is_mem(i) && (i >> 22) & 1 == 0
}
fn is_eor(i: u32) -> bool {
    (i & 0x7f20_0000) == 0x4a00_0000 // eor reg
        || (i & 0x7f80_0000) == 0x5200_0000 // eor imm
        || (i & 0xbfe0_fc00) == 0x2e20_1c00 // eor vector
}
