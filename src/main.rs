mod elf;
mod emu;
mod find;
mod layout;

use std::{env, fs, process::exit, time::Instant};

fn die(m: impl std::fmt::Display) -> ! {
    eprintln!("error: {m}");
    exit(1)
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let verbose = args.iter().any(|a| a == "-v");
    let a: Vec<&String> = args.iter().filter(|a| *a != "-v").collect();
    if a.len() != 3 {
        eprintln!("usage: unmeta <libil2cpp.so> <global-metadata.dat> <out.dat> [-v]");
        exit(2)
    }
    let read = |p: &str| fs::read(p).unwrap_or_else(|e| die(format!("{p}: {e}")));
    let (so, meta) = (read(a[0]), read(a[1]));
    let t0 = Instant::now();

    // already readable? still run every check, the magic alone proves nothing
    if let (layout::MAGIC, Ok(s)) = (elf::u32at(&meta, 0), layout::solve(&meta, &[], &[])) {
        if s.failed.is_empty() {
            println!("metadata isn't encrypted (v{}, {} checks passed)", s.version, s.checks);
            fs::write(a[2], &s.bytes).unwrap_or_else(|e| die(e));
            return;
        }
    }

    let container = {
        let m = &meta[..meta.len().min(4)];
        // printable ascii tag that isn't the il2cpp magic = some wrapper (e.g. GMW1)
        (m.len() == 4 && m.iter().all(|c| (32..127).contains(c)) && elf::u32at(&meta, 0) != layout::MAGIC)
            .then(|| String::from_utf8_lossy(m).into_owned())
    };
    let mut packed = false;
    let e = elf::Elf::load(&so).unwrap_or_else(|e| die(e));
    let c = find::candidates(&e, 400);
    println!("{} functions, {} could be the loader", e.funcs.len(), c.len());
    let mut last = "nothing asked for the metadata file".to_string();
    let mut emu = emu::Emu::new(&e, &meta).unwrap_or_else(|x| die(x));
    for (rank, f) in c.iter().enumerate() {
        let r = match emu.run(*f) {
            Ok(Some(r)) => r,
            Ok(None) => continue,
            Err(x) => die(x),
        };
        println!("loader at {f:#x} (guess #{}), it opened \"{}\"", rank + 1, r.asked);
        // real loader mallocs ~filesize; way more means it read lengths out of still-wrapped bytes
        if r.max_alloc > 4 * meta.len() as u64 {
            packed = true;
        }
        let mut body = r.in_place;
        let mut header = None;
        let mut done = vec![];
        for (o, p) in r.pieces {
            let changed = meta[o..].iter().zip(&p).filter(|(x, y)| x != y).count();
            if verbose {
                println!("  piece {o:#x} len {:#x}, {changed} bytes changed", p.len());
            }
            if o + p.len() > body.len() {
                continue;
            }
            if o == 0 {
                header = Some(p);
            } else {
                body[o..o + p.len()].copy_from_slice(&p);
                done.push((o, p.len()));
            }
        }
        if verbose {
            println!("  run ended: {}", r.stopped);
        }
        let header = header.unwrap_or_else(|| body[..body.len().min(0x400)].to_vec());
        if elf::u32at(&header, 0) == layout::MAGIC {
            body[..header.len()].copy_from_slice(&header);
        }
        match layout::solve(&body, &header, &done) {
            Ok(s) => {
                if verbose {
                    for (n, o, z) in &s.sections {
                        println!("  {n:<28} {o:#9x} {z:#9x}");
                    }
                }
                let how = if done.is_empty() { "decrypted in place".into() } else { format!("{} pieces decrypted", done.len()) };
                println!("v{}, {}, {how}", s.version, s.how);
                if !s.failed.is_empty() {
                    last = format!("decrypted something but {} of {} checks failed: {}", s.failed.len(), s.checks, s.failed.join(", "));
                    continue;
                }
                if s.cut {
                    last = "decrypted fine, but there are too many possible layouts to check them all so I won't guess".into();
                    continue;
                }
                if s.ties > 0 {
                    // guessing here hands back a file that looks fine but lies
                    last = format!("decrypted fine, but {} layouts fit equally well so I won't guess", s.ties + 1);
                    continue;
                }
                fs::write(a[2], &s.bytes).unwrap_or_else(|e| die(e));
                println!("ok, {} checks passed in {:.2}s -> {}", s.checks, t0.elapsed().as_secs_f32(), a[2]);
                return;
            }
            Err(x) => last = x,
        }
    }
    if (packed || container.is_some()) && elf::u32at(&meta, 0) != layout::MAGIC {
        let tag = container.map_or(String::new(), |c| format!(" (magic \"{c}\")"));
        die(format!(
            "this global-metadata.dat looks like a packed/wrapped container{tag}, not raw il2cpp metadata.\n                    the game unpacks it at runtime before il2cpp reads it, so grab the UNPACKED metadata instead:\n                    dump it from the running game (frida: scan memory for the il2cpp magic), or pull it from the app's\n                    data dir after first launch, then run unmeta on that.\n       (last decrypt attempt: {last})"
        ))
    }
    die(last)
}
