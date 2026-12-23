//! `unmeta build`: what --smali took apart, put together again
use crate::{apk::ext, smali::Res};
use std::{fs, path::Path, time::Instant};

/// every file in there, "a/b.txt" and where it is. links don't get followed, they could go anywhere
pub fn files(dir: &Path) -> Res<Vec<(String, std::path::PathBuf)>> {
    let (mut todo, mut out) = (vec![(String::new(), dir.to_path_buf())], vec![]);
    while let Some((name, p)) = todo.pop() {
        for e in fs::read_dir(&p).map_err(|e| format!("{}: {e}", p.display()))? {
            let e = e.map_err(|e| format!("{}: {e}", p.display()))?;
            let n = e.file_name().into_string().map_err(|n| format!("{n:?} has a name unmeta can't read"))?;
            let kind = e.file_type().map_err(|e| format!("{n}: {e}"))?;
            if kind.is_dir() {
                todo.push((format!("{name}{n}/"), e.path()));
            } else if kind.is_file() {
                out.push((name.clone() + &n, e.path()));
            } else {
                return Err(format!("{} is a link, those can't go in", e.path().display()));
            }
        }
    }
    out.sort();
    Ok(out)
}

/// a folder of .smali to one .dex. it only counts when what comes out can be read again and says the same
pub fn dex(dir: &Path, version: u32) -> Res<Vec<u8>> {
    let mut all = vec![];
    for (n, p) in files(dir)? {
        if ext(&n) == "smali" {
            all.push((n, fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?));
        }
    }
    let b = crate::asm::read(&all, version)?;
    drop(all);
    crate::also("checking what came out");
    let odd = |e: String| format!("what came out doesn't read back right, so it's not saved: {e}");
    let text = crate::smali::write(&b).map_err(odd)?;
    if crate::smali::write(&crate::asm::read(&text, version).map_err(odd)?).map_err(odd)? != text {
        return Err(odd("it's not the same anymore after going back and forth".into()));
    }
    Ok(b)
}

/// never over something that's there, and never half of it
pub fn save(out: &Path, b: &[u8]) -> Res<()> {
    if out.exists() {
        return Err(format!("{} is already there, pick a new name", out.display()));
    }
    let mut part = out.as_os_str().to_owned();
    part.push(".part");
    let part = std::path::PathBuf::from(part);
    fs::write(&part, b).and_then(|_| fs::rename(&part, out)).map_err(|e| {
        let _ = fs::remove_file(&part);
        format!("{}: {e}", out.display())
    })
}

pub fn run(args: &[String]) -> Res<()> {
    let [from, out] = args else { return Err("it needs a folder and a name: unmeta build <folder with .smali> <out.dex>".into()) };
    let t0 = Instant::now();
    if ext(&out.to_lowercase()) != "dex" {
        return Err("the name has to end in .dex".into());
    }
    let b = dex(Path::new(from), 35)?;
    save(Path::new(out), &b)?;
    println!("ok, {} KB in {:.2}s -> {out}", b.len() / 1024, t0.elapsed().as_secs_f32());
    Ok(())
}
