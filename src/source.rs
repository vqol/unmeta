//! `--source`: code you can really read. java goes through jadx, unity's c# through ghidra. those are other people's programs and have
//! to be installed
use crate::{apk::ext, code::Folder, link::Linked};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::{env, fs};

/// where brew and people put things. an app started from the dock on a mac doesn't get the PATH a terminal has
pub const PLACES: [&str; 4] = ["/opt/homebrew/bin", "/usr/local/bin", "/home/linuxbrew/.linuxbrew/bin", "/usr/bin"];

/// the folder that's ours on this computer
pub fn home() -> Option<PathBuf> {
    Some(if cfg!(windows) { PathBuf::from(env::var_os("LOCALAPPDATA")?).join("unmeta/tools") } else { PathBuf::from(env::var_os("HOME")?).join(".unmeta-tools") })
}

/// where the installers put java, jadx and ghidra
pub fn ours(what: &str) -> Option<PathBuf> {
    home().map(|d| d.join(what)).filter(|p| p.is_dir())
}

/// a program: where the variable says it is, or anywhere a terminal would find it
fn program(var: &str, name: &str) -> Option<PathBuf> {
    if let Some(p) = env::var_os(if var.is_empty() { "-" } else { var }).filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(p)).filter(|p| p.is_file());
    }
    let name = if cfg!(windows) { format!("{name}.bat") } else { name.into() };
    if let Some(p) = ours("jadx/bin").map(|d| d.join(&name)).filter(|p| p.is_file()) {
        return Some(p);
    }
    let path = env::var_os("PATH").unwrap_or_default();
    env::split_paths(&path).chain(PLACES.map(PathBuf::from)).map(|d| d.join(&name)).find(|p| p.is_file())
}

/// same for java, those two can't start without it
fn command(p: &Path) -> Command {
    let mut c = Command::new(p);
    let path = env::var_os("PATH").unwrap_or_default();
    // macs keep it a bit deeper
    let java = ours("java").and_then(|j| [j.join("Contents/Home"), j].into_iter().find(|j| j.join("bin").is_dir()));
    if let Ok(all) = env::join_paths(java.iter().map(|j| j.join("bin")).chain(env::split_paths(&path)).chain(PLACES.map(PathBuf::from))) {
        c.env("PATH", all);
    }
    if let Some(j) = java {
        c.env("JAVA_HOME", j);
    } else if env::var_os("JAVA_HOME").is_none() {
        // brew's java is there but nobody can see it
        let brew = p.ancestors().find(|a| a.join("Cellar").is_dir() || a.join("opt/ghidra").is_dir());
        let mut all: Vec<PathBuf> = brew.and_then(|b| fs::read_dir(b.join("opt")).ok()).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("openjdk"))).collect();
        all.sort();
        if let Some(j) = all.iter().rev().flat_map(|j| [j.join("libexec/openjdk.jdk/Contents/Home"), j.join("libexec")]).find(|j| j.join("bin/java").exists()) {
            c.env("JAVA_HOME", j);
        }
    }
    c.stdin(Stdio::null()).stderr(Stdio::null()).stdout(Stdio::piped());
    c
}

/// every file with that ending, in order
fn all(dir: &Path, end: &str) -> Result<Vec<PathBuf>, String> {
    let (mut todo, mut out) = (vec![dir.to_path_buf()], vec![]);
    while let Some(d) = todo.pop() {
        for e in fs::read_dir(&d).map_err(|e| format!("{}: {e}", d.display()))? {
            let e = e.map_err(|e| e.to_string())?;
            match e.file_type().map_err(|e| e.to_string())? {
                t if t.is_dir() => todo.push(e.path()),
                t if t.is_file() && ext(&e.path().to_string_lossy().to_lowercase()) == end => out.push(e.path()),
                _ => {}
            }
        }
    }
    out.sort();
    Ok(out)
}

/// every line it says, til it's done
fn listen(c: &mut Child, f: &mut dyn FnMut(&str)) {
    let (mut said, mut line, mut b) = (c.stdout.take().unwrap(), vec![], [0; 4096]);
    while let Ok(n @ 1..) = said.read(&mut b) {
        for x in &b[..n] {
            if matches!(x, b'\r' | b'\n') {
                f(&String::from_utf8_lossy(&line));
                line.clear();
            } else if line.len() < 500 {
                line.push(*x);
            }
        }
    }
}

/// all the .dex files in the folder to .java, in source/java. all at once, since they use each other's classes.
/// None = there's no java in this one
pub fn java(dir: &Path, step: usize) -> Result<Option<(usize, String)>, String> {
    let dex = all(dir, "dex")?;
    if dex.is_empty() {
        return Ok(None);
    }
    let jadx = program("JADX", "jadx").ok_or("the java code needs jadx, and that isn't installed. unmeta's installer gets it for you, or put it in PATH yourself: https://github.com/skylot/jadx")?;
    let to = dir.join("source/java");
    crate::at(step, 0.0, "jadx is reading the java code");
    let mut c = command(&jadx).args(["--no-res", "--comments-level", "warn"]).arg("--output-dir-src").arg(&to).arg("--output-dir").arg(&to).args(&dex).spawn().map_err(|e| format!("{}: {e}", jadx.display()))?;
    // it says how far it is, on one line that it keeps writing over
    listen(&mut c, &mut |l| {
        if let Some(p) = l.rsplit_once('(').and_then(|x| x.1.trim_end().strip_suffix("%)")?.parse::<f32>().ok()) {
            crate::at(step, p / 100.0, format_args!("jadx is at {p}% of the java code"));
        }
    });
    let ok = c.wait().map_err(|e| e.to_string())?;
    let files = if to.is_dir() { all(&to, "java")? } else { vec![] };
    if files.is_empty() {
        return Err(format!("jadx gave nothing back ({ok})"));
    }
    // it leaves a note in the file where it had to give up, and says "not ok" at the end when there's one of those
    let given_up: usize = files.iter().filter_map(|f| fs::read(f).ok()).map(|b| String::from_utf8_lossy(&b).matches("Method not decompiled").count()).sum();
    if !ok.success() && given_up == 0 {
        let _ = fs::remove_dir_all(&to);
        return Err(format!("jadx stopped in the middle ({ok}), so its files aren't kept"));
    }
    let more = if given_up > 0 { format!(". jadx couldn't do {given_up} methods, it says so in the file") } else { String::new() };
    Ok(Some((files.len(), format!("{} java files{more}", files.len()))))
}

/// ghidra without its window. it's in a folder of its own that everybody unpacks somewhere else
fn ghidra() -> Option<PathBuf> {
    let name = if cfg!(windows) { "support/analyzeHeadless.bat" } else { "support/analyzeHeadless" };
    if let Some(d) = env::var_os("GHIDRA_INSTALL_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(d).join(name)).filter(|p| p.is_file());
    }
    let brew = ["/opt/homebrew", "/usr/local", "/home/linuxbrew/.linuxbrew"].map(|b| Path::new(b).join("opt/ghidra/libexec"));
    let started = ["ghidraRun", "ghidra"].iter().filter_map(|n| program("", n)?.canonicalize().ok()?.parent().map(PathBuf::from));
    let near = ["/opt", "/Applications"].map(PathBuf::from).into_iter().chain(env::var_os("HOME").map(PathBuf::from)).filter_map(|d| fs::read_dir(d).ok()).flat_map(|d| {
        // the newest one
        let mut all: Vec<PathBuf> = d.flatten().map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().starts_with("ghidra"))).collect();
        all.sort();
        all.into_iter().rev()
    });
    ours("ghidra").into_iter().chain(brew).chain(started).chain(near).map(|d| d.join(name)).find(|p| p.is_file())
}

/// what the people who made the game wrote, and not what came with unity or .net
fn own(dll: &str) -> bool {
    let d = dll.to_lowercase();
    !["system.", "mscorlib.", "netstandard.", "mono.", "unity.", "unityengine.", "microsoft.", "__generated"].iter().any(|p| d.starts_with(p))
}

/// the game's own classes to .cs, in source/csharp
pub fn csharp(so: &[u8], l: &Linked, to: &mut Folder, step: usize) -> Result<String, String> {
    if !l.knows_types() {
        return Err("no c# without the list of types".into());
    }
    let g = ghidra().ok_or("the c# code needs ghidra, and that isn't installed. unmeta's installer gets it for you, or get it from https://ghidra-sre.org and set GHIDRA_INSTALL_DIR to its folder")?;
    // goes away with everything in it, also when something breaks
    struct Gone(PathBuf);
    impl Drop for Gone {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let d = Gone(std::path::absolute(to.part.join("ghidra.tmp")).map_err(|e| e.to_string())?);
    let p = |n: &str| d.0.join(n);
    let write = |n: &str, b: &[u8]| fs::write(p(n), b).map_err(|e| format!("{n}: {e}"));
    fs::create_dir_all(p("project")).map_err(|e| e.to_string())?;
    write("libil2cpp.so", so)?;
    write("feed.txt", l.feed(&own).as_bytes())?;
    write("unmeta_ghidra.java", include_bytes!("../assets/unmeta_ghidra.java"))?;
    crate::at(step, 0.0, "ghidra is reading the game's code");
    // big games have a lot of it, 20000 methods is normal. two hours, or what -t says when that's more
    let time = crate::max_time().max(7200);
    let mut c = command(&g).arg(p("project")).arg("game").arg("-import").arg(p("libil2cpp.so")).args(["-noanalysis", "-scriptPath"]).arg(&d.0)
        .args(["-postScript", "unmeta_ghidra.java"]).arg(p("feed.txt")).arg(p("out.txt")).arg(time.to_string()).spawn().map_err(|e| format!("{}: {e}", g.display()))?;
    let mut wrong = String::new();
    listen(&mut c, &mut |l| {
        if let Some((n, all)) = l.strip_prefix("@ghidra ").and_then(|l| l.split_once(' ')).and_then(|(a, b)| Some((a.parse::<u32>().ok()?, b.parse::<u32>().ok()?))) {
            crate::at(step, n as f32 / all.max(1) as f32, format_args!("ghidra did {n} of {all} methods"));
        } else if wrong.is_empty() && (l.contains("ERROR") || l.contains("Exception")) {
            wrong = l.chars().filter(|c| !c.is_control()).take(200).collect();
        }
    });
    let ok = c.wait().map_err(|e| e.to_string())?;
    let text = fs::read(p("out.txt")).unwrap_or_default();
    let text = String::from_utf8_lossy(&text);
    let mut parts: Vec<&str> = text.split('\u{1}').skip(1).collect();
    let end = parts.pop().and_then(|e| e.strip_prefix("end ")?.trim().split_once(' ')).and_then(|(a, b)| Some((a.parse::<usize>().ok()?, b.parse::<usize>().ok()?)));
    // no end = it broke. the last one could be half a method and got thrown out up there, the ones before it are whole
    if end.is_none() && parts.is_empty() {
        return Err(format!("ghidra stopped in the middle ({ok}). {wrong}"));
    }
    let c: HashMap<u32, String> = parts.iter().filter_map(|p| p.split_once('\n')).filter_map(|(n, c)| Some((n.strip_prefix("m_")?.parse().ok()?, c.into()))).collect();
    let (files, [good, some, none]) = l.sources(&own, &c);
    for (n, b) in &files {
        let b = format!("// put back together from the machine code. it does the same, but comments and the names of variables were gone\n{b}");
        to.add(&format!("source/csharp/{n}"), b.as_bytes()).map_err(|e| format!("{n}: {e}"))?;
    }
    let late = match end {
        Some((did, all)) if did < all => format!(". ran out of time with {} left, -t gives it more", all - did),
        Some(_) => String::new(),
        None => format!(". ghidra stopped in the middle ({ok}), so {none} methods are missing. {wrong}"),
    };
    Ok(format!("{} c# files. {good} methods are all c#, {some} still have bits of machine code in them, {none} didn't work{late}", files.len()))
}
