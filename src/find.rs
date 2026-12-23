//! scores funcs that look like "read a file then decrypt chunks of it", plus whoever calls them
use crate::elf::{bl_target, u32at, u64at, Elf, LOAD_BASE};
use std::cmp::Reverse;
use std::collections::HashSet;

struct Func {
    /// loops that load, mix and store
    loops: usize,
    /// same without the mix
    copies: usize,
    calls: Vec<usize>,
    /// calls and what could be decrypting, in the order they're in. None = the second one
    steps: Vec<Option<usize>>,
}

/// best guesses first, then every other func that calls anything. also says how many are real guesses.
/// direct hits and their callers take turns, a loader is about as likely to be either
pub fn candidates(e: &Elf, max: usize) -> (Vec<u64>, usize) {
    let fs: Vec<Func> = e.funcs.iter().map(|&(s, end)| look(e, s, end)).collect();

    let mut direct: Vec<(usize, usize)> = (0..fs.len()).filter(|&i| fs[i].loops > 0 && !fs[i].calls.is_empty()).map(|i| (i, fs[i].loops * 4 + fs[i].calls.len().min(16))).collect();
    direct.sort_by_key(|x| Reverse(x.1));
    direct.truncate(max);

    // the decrypt loop is often a call or two below the func that opens the file
    let mut below: Vec<usize> = fs.iter().map(|f| f.loops * 4).collect();
    let mut via = vec![0; fs.len()];
    for _ in 0..2 {
        let prev = below.clone();
        for (i, f) in fs.iter().enumerate() {
            let best = f.calls.iter().filter(|c| **c != i).filter_map(|c| prev.get(*c)).max().copied().unwrap_or(0) / 2;
            via[i] = via[i].max(best);
            below[i] = below[i].max(best);
        }
    }
    let mut callers: Vec<(usize, usize)> = (0..fs.len()).filter(|&i| via[i] > 0).map(|i| (i, via[i] + fs[i].calls.len().min(16))).collect();
    callers.sort_by_key(|x| Reverse(x.1));
    callers.truncate(max);

    let mut seen = vec![false; fs.len()];
    let mut out = vec![];
    for k in 0..direct.len().max(callers.len()) {
        for &(i, _) in [direct.get(k), callers.get(k)].into_iter().flatten() {
            if !std::mem::replace(&mut seen[i], true) {
                out.push(e.funcs[i].0);
            }
        }
    }
    let good = out.len();
    // not everything decrypts with xor. loops that only move bytes around are next, then their callers, then the rest
    let mut rest: Vec<usize> = (0..fs.len()).filter(|&i| !seen[i] && !fs[i].calls.is_empty()).collect();
    let copies = |i: usize| fs.get(i).is_some_and(|f| f.copies > 0);
    rest.sort_by_key(|&i| Reverse((copies(i) as u8 * 2 + fs[i].calls.iter().any(|c| copies(*c)) as u8, fs[i].calls.len().min(16))));
    out.extend(rest.into_iter().map(|i| e.funcs[i].0));
    (out, good)
}

/// could it be decrypting something, itself or one call further down? one for every func
fn mixes(fs: &[Func]) -> Vec<bool> {
    let calls = |f: &Func, yes: &[bool]| f.calls.iter().any(|c| yes.get(*c) == Some(&true));
    let own: Vec<bool> = fs.iter().map(|f| f.steps.contains(&None)).collect();
    fs.iter().zip(&own).map(|(f, l)| *l || calls(f, &own)).collect()
}

/// same, for asking those a bit more
pub fn mixing(e: &Elf) -> Vec<bool> {
    mixes(&e.funcs.iter().map(|&(s, end)| look(e, s, end)).collect::<Vec<_>>())
}

/// getters that somebody calls and then decrypts some more, so what they give out is only halfway. says yes too often, that only costs a game
pub fn halfway(e: &Elf, getters: &[u64]) -> HashSet<u64> {
    let fs: Vec<Func> = e.funcs.iter().map(|&(s, end)| look(e, s, end)).collect();
    let mixes = mixes(&fs);
    let known: HashSet<u64> = getters.iter().copied().collect();
    // which getter's bytes a func hands back. a wrapper around a getter gives out the same thing
    let mut gives: Vec<HashSet<u64>> = e.funcs.iter().map(|f| known.get(&f.0).copied().into_iter().collect()).collect();
    let mut out = HashSet::new();
    for _ in 0..3 {
        let before = gives.clone();
        for (me, f) in fs.iter().enumerate() {
            // from the back, so we know what comes after a call. asking the next getter for something isn't decrypting some more
            let mut more = false;
            for s in f.steps.iter().rev() {
                match s.map(|i| (i, before.get(i))) {
                    Some((i, Some(g))) if !g.is_empty() => match more {
                        true if i != me => out.extend(g),
                        true => {}
                        // a getter that asks another one has its own answer
                        false if known.contains(&e.funcs[me].0) => {}
                        // this one hands back everything, no telling what happens to it
                        false if gives[me].len() > 64 => out.extend(g),
                        false => gives[me].extend(g),
                    },
                    Some((i, _)) => more |= mixes.get(i) == Some(&true),
                    None => more = true,
                }
            }
        }
    }
    out
}

fn look(e: &Elf, s: u64, end: u64) -> Func {
    let mut f = Func { loops: 0, copies: 0, calls: vec![], steps: vec![] };
    if end - s < 16 || end - s > 0x10000 {
        return f;
    }
    let ins: Vec<u32> = (s..end).step_by(4).map(|a| u32at(&e.image, a as usize)).collect();
    let (mut steps, mut looped) = (vec![], vec![false; ins.len()]);
    for (k, &i) in ins.iter().enumerate() {
        // plain `b` out of the func is a tail call
        let pc = s + k as u64 * 4;
        let target = bl_target(i, pc).or_else(|| bl_target(i | 1 << 31, pc).filter(|t| i >> 26 == 5 && !(s..end).contains(t)));
        if let Some(t) = target {
            let t = through_plt(e, t).unwrap_or(t);
            // real imports aren't a known func, but still count as a call
            f.calls.push(e.funcs.binary_search_by_key(&t, |x| x.0).unwrap_or(usize::MAX));
            steps.push((k, f.calls.last().copied()));
        }
        // through a pointer, no telling where it goes. hooked and virtual funcs are always like that
        if i & 0xffff_fc1f == 0xd63f_0000 {
            f.calls.push(usize::MAX);
            steps.push((k, None));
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
            looped[from..k].fill(true);
            if body.iter().any(|&x| is_load(x)) && body.iter().any(|&x| is_store(x)) {
                let mix = body.iter().any(|&x| is_mix(x));
                match mix {
                    true => f.loops += 1,
                    false => f.copies += 1,
                }
                if mix || body.iter().any(|&x| is_sum(x)) {
                    steps.push((k, None));
                }
            }
        }
    }
    // a small row doesn't need a loop. xor with 1 is only how you write "not"
    steps.extend((0..ins.len()).filter(|&k| !looped[k] && is_mix(ins[k]) && ins[k] & 0x7fff_fc00 != 0x5200_0000).map(|k| (k, None)));
    steps.sort_by_key(|x| x.0);
    f.steps = steps.into_iter().map(|x| x.1).collect();
    f
}

/// exported funcs get called through a stub: adrp x16, page / ldr x17, [x16, #off] / ... / br x17
fn through_plt(e: &Elf, t: u64) -> Option<u64> {
    let (a, l) = (u32at(&e.image, t as usize), u32at(&e.image, t as usize + 4));
    if a & 0x9f00_001f != 0x9000_0010 || l & 0xffc0_03ff != 0xf940_0211 {
        return None;
    }
    let pages = ((((a >> 5 & 0x7ffff) << 2 | (a >> 29 & 3)) << 11) as i32 >> 11) as i64;
    let slot = (t as i64 & !0xfff) + pages * 4096 + ((l >> 10 & 0xfff) * 8) as i64;
    u64at(&e.image, usize::try_from(slot).ok()?).checked_sub(LOAD_BASE)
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
/// xor or hardware aes
fn is_mix(i: u32) -> bool {
    (i & 0x7f00_0000) == 0x4a00_0000 // eor/eon reg
        || (i & 0x7f80_0000) == 0x5200_0000 // eor imm
        || (i & 0xbfe0_fc00) == 0x2e20_1c00 // eor vector
        || (i & 0xffe0_8000) == 0xce00_0000 // eor3
        || (i & 0xffff_cc00) == 0x4e28_4800 // aese/aesd/aesmc/aesimc
}
/// add or sub with two registers, some ciphers use that. 64 bit is only ever addresses, and into nowhere is a compare
fn is_sum(i: u32) -> bool {
    (i & 0x9f00_0000) == 0x0b00_0000 && i & 31 != 31 || (i & 0x9f20_fc00) == 0x0e20_8400
}
