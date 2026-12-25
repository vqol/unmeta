//! games that never decrypt the whole file: the loader only keeps it, and every getter opens the bit it's asked for.
//! so stay where the loader stopped and call every func with 0, 1, 2.. til all of it came out
use crate::dalvik::App;
use crate::elf::Elf;
use crate::emu::Emu;
use crate::layout::{self, Solved};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

/// (where in the file, bytes)
type Bit = (usize, Vec<u8>);
type Sections = [(&'static str, usize, usize)];

/// numbers in a row that gave nothing new before we stop. more than there are sections, some of those are empty
const MISSES: usize = 64;
/// all getters together can't give out more than this many times the file. a mean one could fill up the memory
const MOST: usize = 16;

/// Err = how far it got, and why it isn't saving anything
pub fn ask(e: &Elf, meta: &[u8], loader: u64, shortcut: bool, app: Arc<App>, stop: Instant) -> Result<Solved, (usize, String)> {
    let broke = |x| (0, x);
    let slow = || (4, "the game opens its metadata bit by bit, and there wasn't enough time to get all of it. more with -t".to_string());
    let mut emu = Emu::new(e, meta, app).map_err(broke)?;
    let bits = emu.stay(loader, shortcut, stop).map_err(broke)?;
    let mut getters = vec![];
    let mixing = crate::find::mixing(e);
    for (n, &(f, _)) in e.funcs.iter().enumerate() {
        crate::at(3, n as f32 / e.funcs.len() as f32 / 2.0, format_args!("asking function {} of {} for its part", n + 1, e.funcs.len()));
        if Instant::now() > stop {
            return Err((if getters.is_empty() { 0 } else { 4 }, slow().1));
        }
        // some start counting at 1, and not every number has something. one that's only for a single section has to get the right one
        let most = if mixing[n] { MISSES as u64 } else { 4 };
        let mut late = 0;
        for (i, room_first) in [1, 0].into_iter().chain(2..most).flat_map(|i| [(i, false), (i, true)]) {
            if emu.get(f, i, room_first).map_err(broke)?.is_some() {
                getters.push((f, room_first));
                break;
            }
            // the other order of args can still be fine, but one that never comes back eats up all the time
            late += emu.late() as u32;
            if late > 1 || Instant::now() > stop {
                break;
            }
        }
    }
    // still locked: the file itself, and what somebody would decrypt some more
    let mut locked = vec![(0, meta.to_vec())];
    let half = crate::find::halfway(e, &getters.iter().map(|g| g.0).collect::<Vec<_>>());
    let mut all = |bits: &mut Vec<Bit>, secs: &Sections| -> Result<(), (usize, String)> {
        let mut size = 0;
        for (n, &g) in getters.iter().enumerate() {
            let part = if secs.is_empty() { 0.0 } else { n as f32 / getters.len() as f32 };
            // one can take a while, so say every number it gets asked
            let say = |i: u64| crate::at(3, 0.5 + part / 2.0, format_args!("getting all of its parts out of function {} of {}, number {i}", n + 1, getters.len()));
            let got = walk(&mut emu, g, secs, meta.len(), stop, &say).map_err(broke)?.ok_or_else(slow)?;
            size += got.iter().map(|b| b.1.len()).sum::<usize>();
            if size > meta.len() * MOST {
                return Err((4, "the game's own funcs give out way more than the file has, that can't be right".to_string()));
            }
            if half.contains(&g.0) { &mut locked } else { &mut *bits }.extend(got);
        }
        Ok(())
    };
    let header = |bits: &[Bit]| {
        let all = bits.iter().filter(|b| b.0 == 0).map(|b| &b.1[..]);
        [meta].into_iter().chain(all).find_map(|b| Some((layout::sections(b, meta.len())?, b.to_vec())))
    };
    let (mut top, mut got) = (header(&bits), vec![]);
    if top.is_none() {
        // maybe there's a getter for that too
        all(&mut got, &[])?;
        top = header(&got);
    }
    let (secs, top) = top.ok_or((0, "no getter opens the header".to_string()))?;
    all(&mut got, &secs)?;

    // what the loader opened on its own can still have a layer on it. a getter knows better, but that has to show below
    let early = fill(&secs, &bits, &locked)?;
    let asked = fill(&secs, &got, &locked)?;
    let mut doubt = vec![];
    let mut have = vec![];
    for (i, (l, g)) in early.into_iter().zip(asked).enumerate() {
        let same = l.zip(g).is_none_or(|(l, g)| l.0.iter().zip(g.0).all(|(x, y)| x == y));
        if !same {
            doubt.push((i, l));
        }
        // the one with more in it, if they agree
        have.push(if same { l.into_iter().chain(g).min_by_key(|x| x.1) } else { g });
    }
    let missing: Vec<&str> = secs.iter().zip(&have).filter(|x| x.0 .2 > 0 && x.1.is_none()).map(|x| x.0 .0).collect();
    if !missing.is_empty() {
        let some = have.iter().any(|h| h.is_some());
        return Err((if some { 4 } else { 0 }, format!("the game opens its metadata bit by bit, but nothing in the game opens this: {}", missing.join(", "))));
    }
    let s = build(&secs, &top, &have).map_err(|x| (4, x))?;
    // if it also passes with what the loader had, then nothing says which of the two is right
    for (i, l) in doubt {
        crate::also(format_args!("making sure that {} is right", secs[i].0));
        let g = std::mem::replace(&mut have[i], l);
        if build(&secs, &top, &have).is_ok() {
            return Err((4, differ(secs[i].0)));
        }
        have[i] = g;
    }
    Ok(s)
}

fn differ(name: &str) -> String {
    format!("two of the game's own funcs say different things about {name}, so I won't guess")
}

/// what's in a section, and how many bytes at its end nobody opened
type Part<'a> = Option<(&'a [u8], usize)>;

fn fill<'a>(secs: &Sections, bits: &'a [Bit], locked: &[Bit]) -> Result<Vec<Part<'a>>, (usize, String)> {
    let mut have: Vec<Part> = vec![None; secs.len()];
    let edge = |end: usize| secs.iter().any(|s| (s.1 + s.2..(s.1 + s.2).next_multiple_of(4) + 1).contains(&end));
    for (at, b) in bits {
        let end = at + b.len();
        for (&(name, o, n), have) in secs.iter().zip(&mut have).filter(|x| x.0 .2 > 0) {
            // padding at the end of a section can be part of its size, no getter ever goes there
            let short = if *at == o && end < o + n && end + 4 > o + n { o + n - end } else { 0 };
            // has to start and end where sections do. else it's something that ran on into the next one with the wrong key
            let whole = *at <= o && end >= o + n && (*at == 0 || secs.iter().any(|s| s.1 == *at && s.2 > 0) && edge(end));
            if !whole && short == 0 {
                continue;
            }
            let part = &b[o - at..o - at + n - short];
            // only passed on, that says nothing
            if locked.iter().any(|(at, b)| o.checked_sub(*at).and_then(|i| b.get(i..)).is_some_and(|b| b.starts_with(part))) {
                continue;
            }
            match have {
                Some((x, _)) if !x.iter().zip(part).all(|(x, y)| x == y) => return Err((4, differ(name))),
                Some((_, s)) if *s <= short => {}
                x => *x = Some((part, short)),
            }
        }
    }
    Ok(have)
}

/// puts the file together, only if every check there is says it's right
fn build(secs: &Sections, top: &[u8], have: &[Part]) -> Result<Solved, String> {
    let end = secs.iter().filter(|s| s.2 > 0).map(|s| s.1 + s.2).max().unwrap_or(0);
    // between sections there's nothing, so that stays 0
    let first = crate::elf::u32at(top, 8) as usize;
    let mut file = vec![0; end.max(first).next_multiple_of(4)];
    file[..first].copy_from_slice(&top[..first]);
    for (&(_, o, _), (b, _)) in secs.iter().zip(have).filter_map(|(s, h)| Some((s, h.as_ref()?))) {
        file[o..o + b.len()].copy_from_slice(b);
    }
    let s = layout::solve(&file, Some(&[]), &[], None)?;
    let mut failed = s.failed.clone();
    if secs.iter().zip(have).any(|(s2, h)| h.is_some_and(|h| h.1 > s.unused(s2.0))) {
        failed.push("every byte came out");
    }
    // the only check there is for what's in those
    if !(0..s.literal_count()).all(|i| std::str::from_utf8(s.literal(i)).is_ok()) {
        failed.push("string literals are text");
    }
    if !failed.is_empty() {
        return Err(format!("opened everything bit by bit, but {} of {} checks failed: {}", failed.len(), s.checks + 2, failed.join(", ")));
    }
    Ok(s)
}

/// everything one getter opens. None = ran out of time
fn walk(emu: &mut Emu, (f, room_first): (u64, bool), secs: &Sections, len: usize, stop: Instant, say: &dyn Fn(u64)) -> Result<Option<Vec<Bit>>, String> {
    let mut got: BTreeMap<usize, Vec<u8>> = BTreeMap::new();
    // opens one section (or the whole file) in small steps: where that starts, how far we are, where it ends
    let mut home: Option<(usize, usize, usize)> = None;
    let mut last: Option<(usize, usize)> = None;
    let (mut i, mut missed, mut jumped, mut size) = (0, 0, false, 0);
    while missed <= MISSES {
        if Instant::now() > stop {
            return Ok(None);
        }
        say(i);
        let hit = emu.get(f, i, room_first)?;
        if emu.late() {
            return Ok(Some(vec![]));
        }
        i += 1;
        missed += 1;
        let Some((o, b)) = hit else { continue };
        if let Some((at, n)) = last {
            if at < o && o < at + n {
                // the number counts bytes, not strings, and this is the middle of the last one. go to the next
                i += if jumped { 0 } else { n as u64 - 2 };
                jumped = true;
                continue;
            }
            if at == o {
                break; // doesn't care about the number
            }
        } else if o == 0 {
            home = Some((0, 0, len));
        } else if secs.is_empty() {
            break;
        } else {
            home = secs.iter().find(|s| s.1 == o && s.2 > b.len()).map(|s| (o, o, o + s.2));
        }
        jumped = false;
        last = Some((o, b.len()));
        match got.get(&o) {
            Some(x) if *x != b => return Ok(Some(vec![])), // can't trust that one
            Some(_) => continue,
            None => {
                size += b.len();
                got.insert(o, b)
            }
        };
        if size > len * 2 {
            return Ok(Some(vec![])); // more than there is
        }
        let Some((_, at, end)) = &mut home else {
            missed = if secs.iter().any(|s| s.1 == o && s.2 > 0) { 0 } else { missed };
            continue;
        };
        while let Some(x) = got.get(at) {
            *at += x.len();
            missed = 0;
        }
        if at >= end {
            break;
        }
    }
    Ok(Some(match home {
        Some((from, to, _)) => {
            let mut b = vec![];
            while from + b.len() < to {
                b.extend(&got[&(from + b.len())]);
            }
            vec![(from, b)]
        }
        None => got.into_iter().collect(),
    }))
}
