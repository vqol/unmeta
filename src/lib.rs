pub mod adb;
mod apk;
mod asm;
mod assets;
mod build;
mod cipher;
mod csharp;
mod dalvik;
mod dex;
mod code;
mod elf;
mod emu;
mod find;
mod java;
mod getters;
mod godot;
mod keys;
mod layout;
mod link;
mod phone;
pub mod progress;
mod proof;
mod res;
mod schema;
mod scouts;
mod sign;
mod smali;
pub mod sound;
mod source;
mod threads;
#[cfg(not(target_os = "android"))]
mod tui;
mod unlock;
pub mod update;
mod xml;
mod zip;

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::{fs, process::exit, sync::Mutex, time::Instant};

/// seconds, for the whole search. it can go over by one try
static MAX_TIME: AtomicU64 = AtomicU64::new(180);
/// an app is showing this to somebody, so also print lines it can read. they start with @
static UI: AtomicBool = AtomicBool::new(false);
/// -v
static VERBOSE: AtomicBool = AtomicBool::new(false);
/// --readable: also write a readable listing next to every .dex
static READABLE: AtomicBool = AtomicBool::new(false);
/// --smali: every .dex as text that can be changed and packed again
static SMALI: AtomicBool = AtomicBool::new(false);
/// --assets: pictures, models and sounds too
static ASSETS: AtomicBool = AtomicBool::new(false);
/// --source: real code, with jadx's help
static SOURCE: AtomicBool = AtomicBool::new(false);

/// a stage that has other work in it with stages of its own. 0 = none
static HOLD: AtomicUsize = AtomicUsize::new(0);

fn tell(m: impl std::fmt::Display) {
    if UI.load(Relaxed) {
        println!("@{m}");
    }
}

/// how far along it is, for the progress squares: which stage, how much of that is done, and the same in words
fn at(stage: usize, part: f32, words: impl std::fmt::Display) {
    if !UI.load(Relaxed) {
        return;
    }
    let (stage, part) = match HOLD.load(Relaxed) {
        0 => (stage, part),
        n => (n, 0.0),
    };
    let mut last = LAST.lock().unwrap();
    // nobody reads faster than this
    if last.is_none_or(|(s, _, t)| s != stage || t.elapsed().as_millis() > 100) {
        *last = Some((stage, part, Instant::now()));
        tell(format_args!("at {stage} {} {words}", (part.clamp(0.0, 1.0) * 1000.0) as u32));
    }
}

/// what at() said last, and when
static LAST: Mutex<Option<(usize, f32, Instant)>> = Mutex::new(None);

/// the stage it's in, but only when it's time to say something again. for when finding out how far it is costs something
fn due() -> Option<usize> {
    let last = if UI.load(Relaxed) { *LAST.lock().unwrap() } else { None };
    last.filter(|l| l.2.elapsed().as_millis() > 100).map(|l| l.0)
}

/// still in the same place, but this is what it's doing there
fn also(words: impl std::fmt::Display) {
    let last = *LAST.lock().unwrap();
    if let Some((stage, part, _)) = last {
        at(stage, part, words);
    }
}

/// names the steps for the two apps, and what one square is a piece of. saving and everything after it comes behind these
fn stages(first: &str, folder: bool, unity: bool) {
    let more = [
        (folder, "|Save=the files to save"),
        (folder && ASSETS.load(Relaxed), "|Assets=the files with assets"),
        (folder && SOURCE.load(Relaxed), "|Java=the java code"),
        (folder && SOURCE.load(Relaxed) && unity, "|C#=the game's methods"),
    ];
    tell(format_args!("stages {first}{}", more.iter().filter(|m| m.0).map(|m| m.1).collect::<String>()));
}

fn max_time() -> u64 {
    MAX_TIME.load(Relaxed)
}

fn die(m: impl std::fmt::Display) -> ! {
    eprintln!("error: {m}");
    exit(1)
}

/// --readable was asked for: turn every .dex in the output folder into a readable listing beside it
fn read_out(path: &std::path::Path) {
    if !READABLE.load(Relaxed) {
        return;
    }
    match code::readable(path) {
        Ok((0, _)) => println!("--readable: no .dex to list (native .so is the ghidra/ida step, not done here)"),
        Ok((n, texts)) => {
            println!("--readable: wrote a listing for {n} .dex file{}", if n == 1 { "" } else { "s" });
            if texts > 0 {
                println!("--readable: worked out {texts} scrambled text{} the app only makes when it runs. they're next to the calls, after `# =`", if texts == 1 { "" } else { "s" });
            }
        }
        Err(e) => eprintln!("--readable: {e}"),
    }
}

/// finds out which code belongs to which c# method, then does something with that
fn names(so: &[u8], s: &layout::Solved, and: &mut dyn FnMut(&link::Linked) -> Result<(), String>) -> Result<(), String> {
    let e = elf::Elf::load(so)?;
    let mut say = |l: link::Linked| {
        let (n, all) = l.count();
        println!("found the code of {n} methods out of {all}{}", if l.knows_types() { "" } else { ". couldn't find the list of types, those are a ? now" });
        and(&l)
    };
    let first = match link::link(&e, &e.image, s) {
        Ok(l) => return say(l),
        Err(e) => e,
    };
    // some games only fill those in when they start
    let after = emu::Emu::new(&e, &[], Default::default())?.image()?;
    say(link::link(&e, &after, s).map_err(|_| first)?)
}

/// a unity game that got unlocked: just the metadata, or a folder with all of its code. gives back what else there is to say about it
fn save(out: &str, s: &layout::Solved, b: &[u8], so: &[u8], apks: &[memmap2::Mmap], stop: Instant, verbose: bool) -> String {
    tell(format_args!("got {} global-metadata.dat v{}", b.len(), s.version));
    let path = std::path::Path::new(out);
    if !code::is_folder(path) {
        fs::write(out, b).unwrap_or_else(|e| die(format!("{out}: {e}")));
        return String::new();
    }
    at(5, 0.0, "saving the game's code");
    let r = code::Folder::new(path).and_then(|mut to| {
        let mut add = |n: &str, b: &[u8]| to.add(n, b).map_err(|e| format!("{n}: {e}"));
        if apks.is_empty() {
            add("libil2cpp.so", so)?;
        }
        add(&apk::metadata_name(apks), b)?;
        HOLD.store(5, Relaxed);
        let (n, left) = unlock::rest(apks, s, &mut to, stop, verbose)?;
        HOLD.store(0, Relaxed);
        code::copy(apks, &mut to, 5)?;
        if READABLE.load(Relaxed) || SOURCE.load(Relaxed) {
            // the c# is the last thing it does
            let step = 5 + ASSETS.load(Relaxed) as usize + if SOURCE.load(Relaxed) { 2 } else { 0 };
            at(step, 0.0, "finding out which code belongs to which name");
            let r = names(so, s, &mut |l| {
                if READABLE.load(Relaxed) {
                    to.add("script.json", l.script().as_bytes()).map_err(|e| e.to_string())?;
                    to.add("dump.cs", l.dump().as_bytes()).map_err(|e| e.to_string())?;
                    if let Some(h) = l.header() {
                        to.add("il2cpp.h", h.as_bytes()).map_err(|e| e.to_string())?;
                    }
                }
                if SOURCE.load(Relaxed) {
                    match source::csharp(so, l, &mut to, step) {
                        Ok(what) => println!("--source: {what}"),
                        Err(e) => {
                            tell(format_args!("need {e}"));
                            println!("--source: {e}")
                        }
                    }
                }
                Ok(())
            });
            if let Err(e) = r {
                println!("can't tell which code belongs to which name: {e}");
            }
        }
        to.finish()?;
        if left > 0 {
            tell(format_args!("left {left}"));
        }
        Ok((n, left))
    });
    let (n, left) = r.unwrap_or_else(|e| die(e));
    read_out(path);
    let more = if n > 0 { format!(", unlocked {n} more file{}", if n == 1 { "" } else { "s" }) } else { String::new() };
    more + &if left > 0 { format!(", {left} still locked") } else { String::new() }
}

/// a normal file has favorite bytes, a properly encrypted one doesn't. needs 100 bytes or so to be sure
fn looks_random(b: &[u8]) -> bool {
    let mut n = [0u32; 256];
    b.iter().for_each(|x| n[*x as usize] += 1);
    // 256 on average for random bytes no matter how many, way more for anything else
    let avg = b.len() as f32 / 256.0;
    n.iter().map(|x| (*x as f32 - avg).powi(2) / avg).sum::<f32>() < 400.0
}

/// a run is over. what the game left in memory + the raw file (base) = hopefully the whole clean file, and how much of it to keep.
/// note gets what went wrong, a bigger number means it got further
fn put_together(r: emu::Run, base: Option<&[u8]>, only: Option<u32>, verbose: bool, note: &mut dyn FnMut(usize, String)) -> Option<(layout::Solved, usize)> {
    let base = base.map_or_else(|| r.in_place.clone(), |b| b.to_vec());
    let meta = &base[..];
    for b in &r.images {
        let Ok(s) = layout::solve(b, Some(&[]), &[], only) else { continue };
        if !s.failed.is_empty() {
            note(2, format!("found a decrypted file but {} of {} checks failed: {}", s.failed.len(), s.checks, s.failed.join(", ")));
            continue;
        }
        // the buffer can be longer than the file
        let end = s.sections.iter().map(|x| x.1 + x.2).max().unwrap_or(0).next_multiple_of(4).min(b.len());
        println!("v{}, {}, whole file was in memory", s.version, s.how);
        return Some((s, end));
    }
    let mut body = r.in_place;
    let mut header: Option<((bool, bool, usize), Vec<u8>)> = None;
    let mut done = vec![];
    // guesses first so real copies land on top of them
    let (mut guesses, copies): (Vec<_>, Vec<_>) = r.pieces.into_iter().partition(|p| p.guess);
    guesses.sort_by_key(|p| std::cmp::Reverse(p.bytes.len()));
    // a small copy out of something that's there as a whole says nothing new, and by now the game can have something else in it.
    // not when it has the same start or end though, that can be one more layer
    let whole: Vec<(usize, usize)> = copies.iter().filter(|p| p.at > 0 && !p.soft && p.bytes != meta[p.at..p.at + p.bytes.len()]).map(|p| (p.at, p.at + p.bytes.len())).collect();
    // where the header ends when it isn't at the very start but a few bytes in. it's the only thing the game reads from there
    let mut top = None;
    for p in guesses.into_iter().chain(copies) {
        let (o, n) = (p.at, p.bytes.len());
        let changed = meta[o..].iter().zip(&p.bytes).filter(|(x, y)| x != y).count();
        if verbose {
            println!("  piece {o:#x} len {n:#x}, {changed} bytes changed{}", if p.guess { " (guess)" } else { "" });
        }
        if o == 0 && n <= meta.len() / 2 {
            // decrypted beats raw, a real copy beats a guess, longer beats shorter
            let rank = (changed > 0, !p.guess, n);
            if header.as_ref().is_none_or(|h| rank >= h.0) {
                header = Some((rank, p.bytes));
            }
            continue;
        }
        if whole.iter().any(|w| w.0 < o && o + n < w.1) {
            continue;
        }
        if !p.guess && changed > 0 && o <= 16 && o % 4 == 0 && n <= 0x4000 {
            top = top.max(Some(o + n));
        }
        // the game already decrypted this in place, don't let a guess mess it up
        if p.guess && body[o..o + n] != meta[o..o + n] {
            continue;
        }
        if changed > 0 {
            body[o..o + n].copy_from_slice(&p.bytes);
        }
        // over half the file = the whole body, not one section
        if !p.soft && o > 0 && n <= meta.len() / 2 {
            done.push((o, n, changed > 0, p.guess));
        }
    }
    // decrypted into another buffer = the raw copy of the same bytes says nothing
    let fresh: Vec<_> = done.iter().filter(|x| x.2).copied().collect();
    done.retain(|x| x.2 || !fresh.iter().any(|y| x.0 < y.0 + y.1 && y.0 < x.0 + x.1));
    // a bit out of the middle of a bigger piece (one string, one row) isn't a section. a guess can't overrule a real copy though
    let all = done.clone();
    done.retain(|x| !all.iter().any(|y| y.1 > x.1 && y.0 <= x.0 && x.0 + x.1 <= y.0 + y.1 && (!y.3 || x.3)));
    let done: Vec<(usize, usize)> = done.iter().map(|x| (x.0, x.1)).collect();
    if verbose {
        println!("  run ended: {}", r.stopped);
    }
    let header = header.map(|h| h.1);
    if let Some(h) = header.as_ref().filter(|h| elf::u32at(h, 0) == layout::MAGIC) {
        body[..h.len()].copy_from_slice(h);
    }
    let mut solved = layout::solve(&body, header.as_deref(), &done, only);
    if let (Err(_), None, Some(top)) = (&solved, &header, top) {
        let done: Vec<_> = done.iter().filter(|d| d.0 >= top).copied().collect();
        // what's between the header and the first section can be anything, but the header does say how big that one is
        crate::also("looking for where the first part of the file starts");
        let mut found = layout::starts(&body, top, &done).into_iter().map(|at| layout::solve_from(&body, Some(&body[..top]), &at, &done, only)).filter(|s| s.as_ref().is_ok_and(|s| s.failed.is_empty()));
        solved = match (found.next(), found.next()) {
            (Some(_), Some(_)) => Err("decrypted fine, but it can start in more than one place so I won't guess".into()),
            (Some(s), None) => s,
            _ => solved,
        };
    }
    match solved {
        Ok(s) => {
            if verbose {
                for (n, o, z) in &s.sections {
                    println!("  {n:<28} {o:#9x} {z:#9x}");
                }
            }
            let how = if done.is_empty() { "decrypted in place".into() } else { format!("{} pieces decrypted", done.len()) };
            println!("v{}, {}, {how}", s.version, s.how);
            if !s.failed.is_empty() {
                note(2, format!("decrypted something but {} of {} checks failed: {}", s.failed.len(), s.checks, s.failed.join(", ")));
                return None;
            }
            if s.cut {
                note(3, "decrypted fine, but there are too many possible layouts to check them all so I won't guess".into());
                return None;
            }
            if !s.rivals.is_empty() {
                // running it again won't change that
                tell(format_args!("which {} {}", s.version, s.rivals.join(" ")));
                die(format!("decrypted fine, but it could be v{} or v{} and the header doesn't say. if you know which, add -m <version>", s.version, s.rivals.join(" or v")))
            }
            if s.ties > 0 {
                // guessing here hands back a file that looks fine but lies
                note(3, format!("decrypted fine, but {} layouts fit equally well so I won't guess", s.ties + 1));
                return None;
            }
            let end = s.bytes.len();
            return Some((s, end));
        }
        Err(x) => {
            if verbose {
                println!("  {x}");
            }
            note(1, x)
        }
    }
    None
}

/// the whole command line tool. prints as it goes and ends the process when something's wrong
pub fn run(mut args: Vec<String>) {
    // only when asked. unlocking something never goes online
    if args == ["--update"] {
        return match update::check(update::PAGE, update::MINE) {
            Ok(Some(v)) => println!("unmeta {v} is out, this is {}\n{}", update::MINE, update::PAGE),
            Ok(None) => println!("unmeta {} is the newest", update::MINE),
            Err(e) => die(format!("couldn't check: {e}")),
        };
    }
    if args.first().is_some_and(|a| a == "adb") {
        exit(adb::run(args.split_off(1)).unwrap_or_else(|e| die(e)));
    }
    if args.first().is_some_and(|a| a == "build") {
        return build::run(&args[1..]).unwrap_or_else(|e| die(e));
    }
    let verbose = args.iter().any(|a| a == "-v");
    VERBOSE.store(verbose, Relaxed);
    let mut only = None;
    if let Some(i) = args.iter().position(|a| a == "-m") {
        only = args.get(i + 1).and_then(|v| v.parse().ok()).filter(|v| schema::supported(*v));
        if only.is_none() {
            die("-m needs a metadata version unmeta knows, like -m 107");
        }
        args.drain(i..i + 2);
    }
    if let Some(i) = args.iter().position(|a| a == "-t") {
        match args.get(i + 1).and_then(|v| v.parse().ok()).filter(|n: &u64| (1..=600).contains(n)) {
            Some(n) => MAX_TIME.store(n * 60, Relaxed),
            None => die("-t needs how many minutes it can take, 1 to 600"),
        }
        args.drain(i..i + 2);
    }
    UI.store(args.iter().any(|a| a == "--ui"), Relaxed);
    READABLE.store(args.iter().any(|a| a == "--readable"), Relaxed);
    SMALI.store(args.iter().any(|a| a == "--smali"), Relaxed);
    ASSETS.store(args.iter().any(|a| a == "--assets"), Relaxed);
    SOURCE.store(args.iter().any(|a| a == "--source"), Relaxed);
    let a: Vec<&String> = args.iter().filter(|a| !matches!(a.as_str(), "-v" | "--ui" | "--look" | "--skip-locked" | "--readable" | "--smali" | "--assets" | "--source")).collect();
    if a.is_empty() {
        #[cfg(not(target_os = "android"))]
        if args.is_empty() && tui::fits() {
            exit(tui::run());
        }
        eprintln!("usage: unmeta <any.apk>    (just says what's in there. several split ones: add --look)\n       unmeta <any.apk>... <folder> [-v] [-t minutes] [-m version] [--skip-locked]    (everything it runs, unlocked)\n           that folder can have more in it: --readable (listings), --smali (java code you can change), --source (.java and .cs, needs jadx and ghidra), --assets (pictures, models, sounds)\n       unmeta <unity game.apk>... <out.dat> [-v] [-t minutes] [-m version]\n       unmeta <any other app.apk>... <out.zip> [-v] [-t minutes]\n       unmeta <libil2cpp.so> <global-metadata.dat> <out.dat> [-v] [-m version]\n       unmeta build <folder from --smali> <out.apk>    (puts it back together with what you changed, and signs it. a folder with only .smali: <out.dex>)\n       unmeta adb    (straight from a phone)\n       unmeta --update    (is there a newer one?)");
        exit(2)
    }
    let read = |p: &str| fs::read(p).unwrap_or_else(|e| die(format!("{p}: {e}")));
    // apks can be gigabytes and we need a few MB of it. mapping is only unsafe if somebody changes the file while we read
    let map = |p: &str| fs::File::open(p).and_then(|f| unsafe { memmap2::Mmap::map(&f) }).unwrap_or_else(|e| die(format!("{p}: {e}")));
    if a.len() == 1 || args.iter().any(|a| a == "--look") {
        let b: Vec<_> = a.iter().map(|p| map(p)).collect();
        if let Some(i) = b.iter().position(|b| !apk::is_app(b)) {
            die(format!("{} isn't an apk", a[i]));
        }
        return println!("{}", apk::look(&b).unwrap_or_else(|e| die(e)).join("\n"));
    }
    let t0 = Instant::now();
    let stop = t0 + std::time::Duration::from_secs(max_time());
    let (out, files) = a.split_last().unwrap();
    if fs::metadata(out).is_ok() && matches!(apk::ext(&out.to_lowercase()), "apk" | "xapk" | "apks" | "apkm" | "obb" | "pck" | "so") {
        die(format!("{out} is where it would save, and it's not writing over an app. put the output name last"));
    }
    let path = std::path::Path::new(out);
    let folder = code::is_folder(path);
    if READABLE.load(Relaxed) && !folder {
        die("--readable writes listings into a folder, so the output name can't end in .dat or .zip");
    }
    if SMALI.load(Relaxed) && !folder {
        die("--smali needs a folder to put the code in, so the output name can't end in .dat or .zip");
    }
    if ASSETS.load(Relaxed) && !folder {
        die("--assets needs a folder to put them in, so the output name can't end in .dat or .zip");
    }
    if SOURCE.load(Relaxed) && !folder {
        die("--source needs a folder to put the code in, so the output name can't end in .dat or .zip");
    }
    if folder {
        code::Folder::free(path).unwrap_or_else(|e| die(e));
    }
    let mut apks: Vec<_> = files.iter().map(|p| map(p)).collect();
    let unity = !apks.iter().all(|b| apk::is_app(b)) || apk::is_il2cpp(&apks).unwrap_or_else(|e| die(e));
    if !folder && unity != (apk::ext(&out.to_lowercase()) == "dat") {
        die(if unity { "for a unity game the output has to end in .dat, or be a folder" } else { "this one isn't a unity game, so the output has to end in .zip, or be a folder" });
    }
    let skip = args.iter().any(|a| a == "--skip-locked");
    stages(if unity { "Read=the app's files|Find=the game's functions|Decrypt=the locked file|Rebuild=the file's sections" } else { "Read=the app's files|Find key=the keys to try|Unlock=the locked files" }, folder, unity);
    at(1, 0.0, "reading the app");
    let (so, meta) = match apks.iter().position(|b| !apk::is_app(b)) {
        None => {
            println!("{}", apk::look(&apks).unwrap_or_else(|e| die(e)).join("\n"));
            if !unity || skip {
                let (n, left) = unlock::run(&apks, path, skip, verbose).unwrap_or_else(|e| die(e));
                read_out(path);
                let what = if n == 0 { "nothing to unlock, saved its code".into() } else { format!("unlocked {n} file{}", if n == 1 { "" } else { "s" }) };
                return println!("ok, {what}{} in {:.2}s -> {out}", if left > 0 { format!(", {left} still locked") } else { String::new() }, t0.elapsed().as_secs_f32());
            }
            apk::open(&apks).unwrap_or_else(|e| die(e))
        }
        // anything behind those two is a lib the loader needs, or the app's java code
        Some(_) if files.len() >= 2 && !apks.iter().any(|b| apk::is_app(b)) => {
            apks.clear();
            (read(files[0]), read(files[1]))
        }
        Some(i) => die(format!("{} isn't an apk. for loose files give it both: libil2cpp.so global-metadata.dat out.dat", files[i])),
    };

    // already readable? still run every check, the magic alone proves nothing
    if let (layout::MAGIC, Ok(s)) = (elf::u32at(&meta, 0), layout::solve(&meta, Some(&[]), &[], None)) {
        if s.failed.is_empty() {
            tell("plain");
            let more = save(out, &s, &s.bytes, &so, &apks, stop, verbose);
            println!("metadata isn't encrypted (v{}, {} checks passed){more}", s.version, s.checks);
            return;
        }
    }

    if let Some(v) = layout::unsupported(&meta) {
        die(format!("metadata isn't encrypted, but it's v{v} and unmeta doesn't know that version yet"));
    }

    if let (true, Ok(s)) = (verbose, layout::solve(&meta, Some(&[]), &[], None)) {
        println!("not usable as is, v{} fails: {}", s.version, s.failed.join(", "));
    }
    let container = {
        let m = &meta[..meta.len().min(4)];
        // printable ascii tag that isn't the il2cpp magic = some wrapper
        (m.len() == 4 && m.iter().all(|c| (32..127).contains(c)) && elf::u32at(&meta, 0) != layout::MAGIC)
            .then(|| String::from_utf8_lossy(m).into_owned())
    };
    if verbose {
        // says a lot about what a game did to it, for when all we get is somebody's log
        let blocks: Vec<_> = meta.chunks_exact(4096).collect();
        let locked = blocks.iter().filter(|b| looks_random(b)).count();
        println!("metadata is {} bytes, starts with {:02x?}, {}% looks encrypted", meta.len(), &meta[..meta.len().min(16)], locked * 100 / blocks.len().max(1));
    }
    let (mut packed, mut gave_up) = (false, String::new());
    // the attempt that got furthest is the one worth telling about
    let mut last = (0, "nothing asked for the metadata file".to_string());
    let mut note = |rank: usize, m: String| {
        if rank > last.0 {
            last = (rank, m);
        }
    };
    let how = |shortcut, watch| emu::How { shortcut, watch };
    // cheapest first, most games are done after the first one
    let tries = [how(true, false), how(false, false), how(true, true), how(false, true)];
    // a lib can ask the java half of its app for things
    let java = if apks.is_empty() { files[2..].iter().filter(|p| p.ends_with(".dex")).map(|p| read(p)).collect() } else { apk::java(&apks) };
    let app = std::sync::Arc::new(dalvik::App::new(java));
    let mut game = Some(elf::Elf::load(&so).unwrap_or_else(|e| die(e)));
    // first go: only the good guesses, only the game itself
    let mut alone = true;
    // every loader that asked for the file, and if it got it early
    let mut askers = vec![];
    while let Some(e) = game.take() {
        at(2, 0.0, format_args!("reading its {} functions", e.funcs.len()));
        let (c, good) = find::candidates(&e, 400);
        println!("{} functions, {good} could be the loader", e.funcs.len());
        // no other libs = those were all tried already
        let from = if !alone && e.libs.len() == 1 { good } else { 0 };
        let mut emu = emu::Emu::new(&e, &meta, app.clone()).unwrap_or_else(|x| die(x));
        let (mut last_asker, mut wild, mut early) = (None, false, true);
        let start = emu.start();
        let list = if alone { &c[..good] } else { &c[..] };
        let scouts = scouts::Scouts::new(list, from);
        let more = start.fitting().min(threads::workers()) - 1;
        let begin = Instant::now();
        let mut helped = more == 0;
        let hit = std::thread::scope(|scope| {
            let _stop = scouts::Stop(&scouts);
            for (rank, f, how) in list.iter().enumerate().skip(from).flat_map(|(i, f)| tries.map(|h| (i, *f, h))) {
                if rank >= good {
                    // none of the guesses worked, so try everything. most funcs crash right away, so it's quicker than it sounds
                    if !std::mem::replace(&mut wild, true) {
                        println!("none of those worked, trying all {} other functions", c.len() - good);
                    }
                }
                let of = if rank < good { good } else { c.len() };
                at(2, rank as f32 / of as f32, format_args!("trying function {} of {of}", rank + 1));
                if t0.elapsed().as_secs() > max_time() {
                    gave_up = format!("\n       (stopped after {rank} of {} functions, {} minutes is the limit)", c.len(), max_time() / 60);
                    break;
                }
                // the first guesses are usually right, so it's only worth it when they aren't
                if !helped && begin.elapsed().as_millis() > 300 {
                    helped = true;
                    (0..more).for_each(|_| drop(scope.spawn(|| scouts.help(start.clone()))));
                }
                if how.shortcut && !how.watch {
                    last_asker = scouts.asks(rank, &mut emu).unwrap_or_else(|x| die(x)).then_some(f);
                }
                // nothing to hand over early last time = this one would be the same run again
                if last_asker != Some(f) || !how.shortcut && !early {
                    continue;
                }
                at(3, 0.0, "running the game's own loader");
                let Some(r) = start.run(f, how, None, stop).unwrap_or_else(|x| die(x)) else {
                    early = true;
                    continue;
                };
                early = r.early;
                if !how.watch {
                    askers.push((f, how.shortcut));
                }
                if verbose || how.shortcut && !how.watch {
                    println!("loader at {f:#x} (guess #{}), it opened \"{}\"", rank + 1, r.asked);
                }
                if verbose {
                    println!("  file handed over {}{}", if r.early { "early" } else { "through the file api" }, if how.watch { ", watching memory" } else { "" });
                }
                // real loader mallocs ~filesize; way more means it read lengths out of still-wrapped bytes
                if r.max_alloc > 4 * meta.len() as u64 {
                    packed = true;
                }
                at(4, 0.0, "putting the file back together");
                let unpacked = r.unpacked.clone();
                let mut hit = scouts.alone(|| put_together(r, Some(&meta), only, verbose, &mut note));
                // it was packed, and what came out needs more work. go again and pretend that's the file
                if hit.is_none() && (container.is_some() || packed) {
                    hit = unpacked.into_iter().find_map(|b| {
                        let r = start.run(f, how, Some(b), stop).unwrap_or_else(|x| die(x))?;
                        scouts.alone(|| put_together(r, None, only, verbose, &mut note))
                    });
                }
                if hit.is_some() {
                    return hit;
                }
            }
            None
        });
        drop((emu, start));
        if let Some((s, end)) = hit {
            let more = save(out, &s, &s.bytes[..end], &so, &apks, stop, verbose);
            println!("ok, {} checks passed{more} in {:.2}s -> {}", s.checks, t0.elapsed().as_secs_f32(), out);
            return;
        }
        // maybe half of the loader is in another lib. those have to be in there for real before trying everything
        if std::mem::take(&mut alone) && gave_up.is_empty() {
            let more = if !apks.is_empty() {
                apk::other_libs(&apks).unwrap_or_else(|e| die(e))
            } else {
                files[2..].iter().filter(|p| !p.ends_with(".dex")).map(|p| (p.rsplit(['/', '\\']).next().unwrap_or(p).to_string(), read(p))).collect()
            };
            let all: Vec<(&str, &[u8])> = [("libil2cpp.so", &so[..])].into_iter().chain(more.iter().map(|(n, b)| (&n[..], &b[..]))).collect();
            let linked = elf::Elf::link(&all).unwrap_or_else(|e| die(e));
            let n = linked.libs.len() - 1;
            if n > 0 {
                askers.clear();
                println!("none of those worked, trying again with {n} more of its libraries");
            }
            game = Some(linked);
        } else if gave_up.is_empty() {
            // nobody ever has the whole file. then the game has to open it bit by bit, and we can ask for every bit
            for &(f, shortcut) in &askers {
                match getters::ask(&e, &meta, f, shortcut, app.clone(), stop) {
                    Ok(s) => {
                        println!("v{}, opened bit by bit with the game's own funcs", s.version);
                        // constants and attributes are just bytes, a layer that's still on those wouldn't fail any check
                        println!("  careful: that way is new. every check fits, but nothing can check what's in the constants and attributes");
                        let more = save(out, &s, &s.bytes, &so, &apks, stop, verbose);
                        println!("ok, {} checks passed{more} in {:.2}s -> {}", s.checks, t0.elapsed().as_secs_f32(), out);
                        return;
                    }
                    Err((rank, x)) => {
                        if verbose {
                            println!("  asking for every part after {f:#x}: {x}");
                        }
                        note(rank, x)
                    }
                }
            }
        }
    }
    let last = last.1;
    // that one stays locked, but everything else in the app was never the problem
    if folder && !apks.is_empty() {
        println!("global-metadata.dat stays locked: {last}{gave_up}");
        let (_, left) = unlock::run(&apks, path, true, verbose).unwrap_or_else(|e| die(e));
        read_out(path);
        return println!("ok, saved everything that isn't locked, {left} still locked in {:.2}s -> {out}", t0.elapsed().as_secs_f32());
    }
    if (packed || container.is_some()) && elf::u32at(&meta, 0) != layout::MAGIC {
        let tag = container.map_or(String::new(), |c| format!(" (magic \"{c}\")"));
        die(format!(
            "this global-metadata.dat looks like a packed/wrapped container{tag}, not raw il2cpp metadata.\n                    the game unpacks it at runtime before il2cpp reads it, so grab the UNPACKED metadata instead:\n                    dump it from the running game (frida: scan memory for the il2cpp magic), or pull it from the app's\n                    data dir after first launch, then run unmeta on that.\n       (last decrypt attempt: {last})"
        ))
    }
    die(last + &gave_up)
}
