//! `--source`: code you can really read. java goes through jadx, that's somebody else's program and has to be installed
use crate::apk::ext;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::{env, fs};

/// where brew and people put things. an app started from the dock on a mac doesn't get the PATH a terminal has
const PLACES: [&str; 4] = ["/opt/homebrew/bin", "/usr/local/bin", "/home/linuxbrew/.linuxbrew/bin", "/usr/bin"];

/// a program: where the variable says it is, or anywhere a terminal would find it
fn program(var: &str, name: &str) -> Option<PathBuf> {
    if let Some(p) = env::var_os(var).filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(p)).filter(|p| p.is_file());
    }
    let name = if cfg!(windows) { format!("{name}.bat") } else { name.into() };
    let path = env::var_os("PATH").unwrap_or_default();
    env::split_paths(&path).chain(PLACES.map(PathBuf::from)).map(|d| d.join(&name)).find(|p| p.is_file())
}

/// same for java, those two can't start without it
fn command(p: &Path) -> Command {
    let mut c = Command::new(p);
    let path = env::var_os("PATH").unwrap_or_default();
    if let Ok(all) = env::join_paths(env::split_paths(&path).chain(PLACES.map(PathBuf::from))) {
        c.env("PATH", all);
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

/// all the .dex files in the folder to .java, in source/java. all at once, since they use each other's classes.
/// None = there's no java in this one
pub fn java(dir: &Path, step: usize) -> Result<Option<String>, String> {
    let dex = all(dir, "dex")?;
    if dex.is_empty() {
        return Ok(None);
    }
    let jadx = program("JADX", "jadx").ok_or("the java code needs jadx, and that isn't installed. on a mac: brew install jadx. anything else: https://github.com/skylot/jadx, and put it in PATH")?;
    let to = dir.join("source/java");
    crate::at(step, 0.0, "jadx is reading the java code");
    let mut c = command(&jadx).args(["--no-res", "--comments-level", "warn"]).arg("--output-dir-src").arg(&to).arg("--output-dir").arg(&to).args(&dex).spawn().map_err(|e| format!("{}: {e}", jadx.display()))?;
    // it says how far it is, on one line that it keeps writing over
    let (mut said, mut line, mut b) = (c.stdout.take().unwrap(), vec![], [0; 4096]);
    while let Ok(n @ 1..) = said.read(&mut b) {
        for x in &b[..n] {
            if !matches!(x, b'\r' | b'\n') {
                line.push(*x);
                line.truncate(500);
                continue;
            }
            let l = String::from_utf8_lossy(&line);
            if let Some(p) = l.rsplit_once('(').and_then(|x| x.1.trim_end().strip_suffix("%)")?.parse::<f32>().ok()) {
                crate::at(step, p / 100.0, format_args!("jadx is at {p}% of the java code"));
            }
            line.clear();
        }
    }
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
    Ok(Some(format!("{} java files{more}", files.len())))
}
