//! the folder with all of an app's code in it: what was locked comes out unlocked, the rest is copied as it is
use crate::{apk::{each, ext}, unlock::locked_kind};
use std::{collections::{HashMap, HashSet}, fs, io, ops::Deref, path::{Path, PathBuf}};

/// a .dat or .zip at the end means just that file
pub fn is_folder(out: &Path) -> bool {
    !matches!(ext(&out.to_string_lossy().to_lowercase()), "dat" | "zip")
}

/// a name out of an app that's safe to make on any computer. never leaves the folder it's in
pub fn safe_name(name: &str) -> String {
    name.split(['/', '\\']).filter(|p| !matches!(p.trim(), "" | "." | "..")).map(|p| {
        let mut s: String = p.chars().map(|c| if c.is_control() || "<>:\"|?*".contains(c) { '_' } else { c }).collect();
        if s.len() > 150 {
            // keep the end, that says what it is
            let at = (s.len() - 150..).find(|i| s.is_char_boundary(*i)).unwrap();
            s.drain(..at);
        }
        if s.ends_with(['.', ' ']) {
            s.push('_');
        }
        // windows thinks these are printers and stuff, even with something behind the dot
        let stem = s.split('.').next().unwrap().trim().to_lowercase();
        let odd = matches!(stem.as_str(), "con" | "prn" | "aux" | "nul") || stem.len() == 4 && (stem.starts_with("com") || stem.starts_with("lpt"));
        if odd { format!("_{s}") } else { s }
    }).collect::<Vec<_>>().join("/")
}

/// everything goes in "name.part" first, so there's never a half finished one that looks done
pub struct Folder {
    pub part: PathBuf,
    to: PathBuf,
    /// lowercase, since some disks think A and a are the same
    names: HashSet<String>,
    files: usize,
    /// what the app's pictures and so on were called before they got short names in the store
    pub before: HashMap<String, String>,
    /// file in here -> which one in the app it's from, for `unmeta build`
    pub from: HashMap<String, crate::build::From>,
    /// (name in the app, file in here) of what got turned into text
    pub texts: Vec<(String, String)>,
}

impl Folder {
    /// better to hear it now than after a few minutes of work
    pub fn free(to: &Path) -> Result<PathBuf, String> {
        if to.exists() && !(to.is_dir() && fs::read_dir(to).is_ok_and(|mut d| d.next().is_none())) {
            return Err(format!("{} is already there, pick a new name so nothing gets mixed up", to.display()));
        }
        let mut part = to.as_os_str().to_owned();
        part.push(".part");
        let part = PathBuf::from(part);
        if part.exists() {
            return Err(format!("{} is still there from another run. delete it first", part.display()));
        }
        Ok(part)
    }

    pub fn new(to: &Path) -> Result<Folder, String> {
        let part = Self::free(to)?;
        fs::create_dir_all(&part).map_err(|e| format!("{}: {e}", part.display()))?;
        Ok(Folder { part, to: to.into(), names: HashSet::new(), files: 0, before: HashMap::new(), from: HashMap::new(), texts: vec![] })
    }

    pub fn add(&mut self, name: &str, b: &[u8]) -> io::Result<()> {
        self.put(name, b).map(|_| ())
    }

    /// says where it really went, not every name can be a file
    pub fn put(&mut self, name: &str, b: &[u8]) -> io::Result<String> {
        let name = match safe_name(name) {
            n if n.is_empty() => "no name".into(),
            n => n,
        };
        // two with the same name, or a file where another one needs a folder
        let taken = |n: &str, names: &HashSet<String>| {
            let n = n.to_lowercase();
            names.contains(&n) || n.match_indices('/').any(|(i, _)| names.contains(&n[..i])) || self.part.join(&n).is_dir()
        };
        let mut free = name.clone();
        let mut k = 1;
        while taken(&free, &self.names) {
            k += 1;
            free = format!("{k}/{name}");
        }
        let p = self.part.join(&free);
        fs::create_dir_all(p.parent().unwrap())?;
        fs::write(p, b)?;
        self.names.insert(free.to_lowercase());
        self.files += 1;
        Ok(free)
    }

    /// every .dex in there becomes a folder of smali. one that can't be written down exactly stays a .dex
    fn smali(&mut self) -> Result<(), String> {
        let (mut dexes, mut dirs, mut classes) = (vec![], vec![String::new()], 0);
        while let Some(d) = dirs.pop() {
            for e in fs::read_dir(self.part.join(&d)).map_err(|e| format!("{d}: {e}"))? {
                let e = e.map_err(|e| e.to_string())?;
                let n = d.clone() + &e.file_name().to_string_lossy();
                if e.path().is_dir() {
                    dirs.push(n + "/");
                } else if ext(&n) == "dex" {
                    dexes.push(n);
                }
            }
        }
        dexes.sort();
        // the listings are made from the .dex files, and those won't be there anymore. all of them before the first one goes
        let read = crate::READABLE.load(std::sync::atomic::Ordering::Relaxed);
        let mut texts = HashMap::new();
        if read {
            let mut dirs: Vec<&str> = dexes.iter().map(|n| n.rfind('/').map_or("", |i| &n[..i])).collect();
            dirs.dedup();
            for d in dirs {
                texts.extend(scrambled(&self.part.join(d))?);
            }
            worked_out(&texts);
        }
        for n in &dexes {
            crate::also(format_args!("writing the smali of {n}"));
            let from = self.part.join(n);
            let b = fs::read(&from).map_err(|e| format!("{n}: {e}"))?;
            if let Some(d) = crate::dex::Dex::read(&b).filter(|_| read) {
                let text = d.listing(&texts.remove(&from).unwrap_or_default());
                self.add(&format!("{n}.txt"), text.as_bytes()).map_err(|e| format!("{n}.txt: {e}"))?;
            }
            let dir = smali_dir(n);
            let all = match crate::smali::write(&b) {
                Ok(all) if !self.part.join(&dir).exists() => all,
                Ok(_) => {
                    println!("--smali: {n} stays a .dex, there's already something called {dir}");
                    continue;
                }
                Err(e) => {
                    println!("--smali: {n} stays a .dex, {e}");
                    continue;
                }
            };
            for (class, text) in &all {
                // a.smali and A.smali are the same file on some disks. what it's called doesn't matter, the class is in there too
                let name = (1..).map(|k| safe_name(&if k == 1 { format!("{dir}/{class}.smali") } else { format!("{dir}/{class}.{k}.smali") })).find(|n| !self.names.contains(&n.to_lowercase())).unwrap();
                let to = self.put(&name, text.as_bytes()).map_err(|e| format!("{name}: {e}"))?;
                self.texts.push((n.clone(), to));
            }
            fs::remove_file(&from).map_err(|e| format!("{n}: {e}"))?;
            self.names.remove(&n.to_lowercase());
            self.files -= 1;
            classes += all.len();
        }
        println!("--smali: {classes} classes out of {} .dex file{}", dexes.len(), if dexes.len() == 1 { "" } else { "s" });
        Ok(())
    }

    pub fn finish(self) -> Result<(), String> {
        crate::build::list(&self)?;
        // an empty one can be there already, windows won't rename over that
        let _ = fs::remove_dir(&self.to);
        fs::rename(&self.part, &self.to).map_err(|e| format!("{}: {e}", self.to.display()))?;
        crate::tell(format_args!("files {}", self.files));
        Ok(())
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        // gone already when it worked
        let _ = fs::remove_dir_all(&self.part);
    }
}

/// is it something the app runs?
pub fn is_code(name: &str, head: &dyn Fn() -> Vec<u8>) -> bool {
    match ext(name) {
        "dex" | "so" | "dll" | "js" | "jsc" | "lua" | "luac" | "py" | "pyc" | "gd" | "gdc" | "wasm" | "hbc" | "swf" | "nut" | "cs" | "bc" => true,
        // react native's code and unity's assets have the same ending
        "bundle" => !head().starts_with(b"Unity"),
        _ => false,
    }
}

/// everything the app runs that isn't locked, exactly as it is. step = which one this is, for the progress squares
pub fn copy(apks: &[impl Deref<Target = [u8]>], to: &mut Folder, step: usize) -> Result<(), String> {
    let mut chips = HashSet::new();
    each(apks, &mut |n, _, _| {
        chips.extend(chip(n).map(|c| c.to_string()));
        false
    }, &mut |_, _| Ok(()))?;
    // every kind of phone gets its own copy of the same libraries, one is enough
    let best = ["arm64-v8a", "armeabi-v7a", "armeabi", "x86_64", "x86"].into_iter().find(|c| chips.contains(*c));
    let pick = |n: &str, size: usize, head: &dyn Fn() -> Vec<u8>| size > 0 && chip(n).is_none_or(|c| Some(c) == best) && is_code(n, head) && locked_kind(n, size, head).is_none();
    let (mut total, mut nth) = (0, 0);
    each(apks, &mut |n, size, head| {
        total += pick(n, size, head) as usize;
        false
    }, &mut |_, _| Ok(()))?;
    each(apks, &mut |n, size, head| pick(n, size, head), &mut |n, b| {
        crate::at(step, nth as f32 / total as f32, format_args!("saving file {} of {total}", nth + 1));
        nth += 1;
        to.add(n, &b).map_err(|e| format!("{n:?}: {e}"))
    })?;
    resources(apks, to)?;
    if crate::ASSETS.load(std::sync::atomic::Ordering::Relaxed) {
        // the code is what people come for, so that still gets saved
        if let Err(e) = crate::assets::save(apks, to, step + 1) {
            println!("assets: stopped early, {e}");
        }
    }
    if crate::SOURCE.load(std::sync::atomic::Ordering::Relaxed) {
        // same here
        match crate::source::java(&to.part, step + 1 + crate::ASSETS.load(std::sync::atomic::Ordering::Relaxed) as usize) {
            Ok(Some((n, what))) => {
                to.files += n;
                println!("--source: {what}")
            }
            Ok(None) => println!("--source: no java code in this one"),
            Err(e) => {
                crate::tell(format_args!("need {e}"));
                println!("--source: {e}")
            }
        }
    }
    if crate::SMALI.load(std::sync::atomic::Ordering::Relaxed) {
        to.smali()?;
        crate::build::keep(apks, to)?;
    }
    Ok(())
}

/// where the smali of a .dex goes: smali, smali_classes2, smali_assets_extra
pub fn smali_dir(dex: &str) -> String {
    match dex.strip_suffix(".dex").unwrap_or(dex) {
        "classes" => "smali".into(),
        n => format!("smali_{}", n.replace('/', "_")),
    }
}

/// the manifest, layouts, texts and so on, as normal xml
fn resources(apks: &[impl Deref<Target = [u8]>], to: &mut Folder) -> Result<(), String> {
    let (mut there, mut tables, mut files) = (HashSet::new(), vec![], vec![]);
    each(apks, &mut |n, size, head| {
        there.insert(n.to_string());
        // in short-named apps they don't have to end in .xml
        size > 0 && (n == "resources.arsc" || (n.ends_with(".xml") || n.starts_with("res/") || n.starts_with("r/")) && crate::res::is_xml(&head()))
    }, &mut |n, b| {
        if n == "resources.arsc" { tables.push(b) } else { files.push((n.to_string(), b)) }
        Ok(())
    })?;
    if tables.is_empty() && files.is_empty() {
        return Ok(());
    }
    crate::also("unpacking its texts and layouts");
    let (done, bad, before) = crate::res::unpack_all(&files, &tables.iter().map(|b| &b[..]).collect::<Vec<_>>(), &there);
    to.before = before;
    if !done.is_empty() {
        println!("unpacked {} layouts, texts and settings", done.len());
    }
    if !bad.is_empty() {
        println!("couldn't unpack {}{}", bad[..bad.len().min(3)].join(", "), if bad.len() > 3 { format!(" and {} more", bad.len() - 3) } else { String::new() });
    }
    for (n, x, from) in done {
        let put = to.put(&n, x.as_bytes()).map_err(|e| format!("{n:?}: {e}"))?;
        to.texts.push((from, put));
    }
    Ok(())
}

/// classes.dex, classes2.dex, .. classes10.dex, then whatever else there is. a phone looks in that order too
fn order(p: &Path) -> (u32, String) {
    let name = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    let n = name.strip_prefix("classes").and_then(|n| n.strip_suffix(".dex")).and_then(|n| if n.is_empty() { Some(1) } else { n.parse().ok() });
    (n.unwrap_or(u32::MAX), name)
}

type Texts = HashMap<PathBuf, HashMap<(usize, usize), String>>;

/// what the .dex files of one folder only say when they run
fn scrambled(dir: &Path) -> Result<Texts, String> {
    let mut dexes = vec![];
    for e in fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let p = e.map_err(|e| e.to_string())?.path();
        if !p.is_dir() && ext(&p.to_string_lossy().to_lowercase()) == "dex" {
            dexes.push(p);
        }
    }
    dexes.sort_by_key(|p| order(p));
    let all = dexes.iter().map(|p| fs::read(p).map_err(|e| format!("{}: {e}", p.display()))).collect::<Result<Vec<_>, _>>()?;
    // all the code in a folder is one app. with a part of it missing nobody knows what that part does to the rest
    if all.is_empty() || all.iter().any(|b| crate::dex::Dex::read(b).is_none()) {
        return Ok(HashMap::new());
    }
    let (texts, done) = crate::dalvik::App::new(all).hidden();
    if !done {
        println!("--readable: too much code to look at all of it for scrambled texts, there can be more than it says");
    }
    Ok(dexes.into_iter().zip(texts).collect())
}

fn worked_out(texts: &Texts) {
    let n = texts.values().map(|t| t.len()).sum::<usize>();
    if n > 0 {
        println!("--readable: worked out {n} text{} the app only makes when it runs. they're next to the calls, after `# =`", if n == 1 { "" } else { "s" });
    }
}

/// after the folder is written, turn every .dex in it into a readable listing right beside it. smali = that's done already, besides
/// for the ones that came later
pub fn readable(dir: &Path, smali: bool) -> Result<usize, String> {
    let mut n = 0;
    let mut stack = vec![dir.to_path_buf()];
    let mut texts = Texts::new();
    let mut dexes = vec![];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).map_err(|e| format!("{}: {e}", d.display()))? {
            let p = e.map_err(|e| e.to_string())?.path();
            if p.is_dir() {
                stack.push(p);
            } else if ext(&p.to_string_lossy().to_lowercase()) == "dex" {
                dexes.push(p);
            }
        }
        // the rest of the code is smali by now, and half an app isn't enough to be sure
        if !smali {
            texts.extend(scrambled(&d)?);
        }
    }
    worked_out(&texts);
    for p in dexes {
        let mut out = p.clone().into_os_string();
        out.push(".txt");
        if smali && Path::new(&out).exists() {
            continue;
        }
        crate::also(format_args!("listing what's in {}", p.file_name().unwrap_or_default().to_string_lossy()));
        let b = fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        if let Some(d) = crate::dex::Dex::read(&b) {
            let text = d.listing(&texts.remove(&p).unwrap_or_default());
            fs::write(&out, text).map_err(|e| format!("{}: {e}", Path::new(&out).display()))?;
            n += 1;
        }
    }
    Ok(n)
}

/// "arm64-v8a" out of lib/arm64-v8a/x.so
fn chip(name: &str) -> Option<&str> {
    name.strip_prefix("lib/")?.split_once('/').map(|x| x.0)
}
