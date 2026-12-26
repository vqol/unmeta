//! copies the finished folder to where somebody wants it. it's called .part til every file is there, so half of one never looks done
use eframe::egui;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
pub struct Now {
    /// bytes
    pub done: u64,
    pub all: u64,
    /// Ok(None) = got stopped
    pub end: Option<Result<Option<PathBuf>, String>>,
    stop: bool,
}

pub struct Saving(Arc<Mutex<Now>>);

impl Saving {
    /// base = what the folder should be called
    pub fn start(from: PathBuf, at: PathBuf, base: String, ctx: egui::Context) -> Saving {
        let now = Arc::new(Mutex::new(Now::default()));
        let to = now.clone();
        std::thread::spawn(move || {
            let end = copy(&from, &at, &base, &mut |done, all| {
                let mut n = to.lock().unwrap();
                (n.done, n.all) = (done, all);
                ctx.request_repaint();
                !n.stop
            });
            to.lock().unwrap().end = Some(end);
            ctx.request_repaint();
        });
        Saving(now)
    }

    pub fn now(&self) -> Now {
        self.0.lock().unwrap().clone()
    }

    /// it takes what it already copied away again, so it isn't over right away
    pub fn stop(&self) {
        self.0.lock().unwrap().stop = true;
    }
}

/// "name", "name 2", .. whatever isn't taken
fn names<'a>(at: &'a Path, base: &'a str) -> impl Iterator<Item = PathBuf> + 'a {
    // a broken link is also something
    let free = |p: &PathBuf| fs::symlink_metadata(p).is_err_and(|e| e.kind() == ErrorKind::NotFound);
    (1..1000).map(move |k| at.join(if k == 1 { base.to_string() } else { format!("{base} {k}") })).filter(free)
}

/// say gets how far it is and says if it should go on
pub fn copy(from: &Path, at: &Path, base: &str, say: &mut dyn FnMut(u64, u64) -> bool) -> Result<Option<PathBuf>, String> {
    let full = || format!("no free name for \"{base}\" in {}", at.display());
    // whoever makes the folder has it, so two at once can't end up in the same one
    let mut part = None;
    for p in names(at, &format!("{base}.part")) {
        match fs::create_dir(&p) {
            Ok(()) => {
                part = Some(p);
                break;
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(format!("{}: {e}", at.display())),
        }
    }
    let part = part.ok_or_else(full)?;
    let r = fill(from, &part, say).and_then(|all| {
        if !all {
            return Ok(None);
        }
        let to = names(at, base).next().ok_or_else(full)?;
        fs::rename(&part, &to).map_err(|e| format!("{}: {e}", to.display()))?;
        Ok(Some(to))
    });
    if !matches!(r, Ok(Some(_))) {
        let _ = fs::remove_dir_all(&part); // we made that one ourselves, just now
    }
    r
}

/// false = got stopped
fn fill(from: &Path, to: &Path, say: &mut dyn FnMut(u64, u64) -> bool) -> Result<bool, String> {
    let files = crate::files_in(from)?;
    let (mut done, all) = (0, files.iter().map(|f| f.1).sum());
    let mut buf = vec![0; 1 << 20];
    for (name, size) in files {
        let bad = |e: std::io::Error| format!("{name}: {e}");
        let t = to.join(&name);
        fs::create_dir_all(t.parent().unwrap()).map_err(bad)?;
        let mut a = File::open(from.join(&name)).map_err(bad)?;
        let mut b = OpenOptions::new().write(true).create_new(true).open(t).map_err(bad)?;
        let mut left = size;
        loop {
            if !say(done, all) {
                return Ok(false);
            }
            let n = a.read(&mut buf).map_err(bad)?;
            if n == 0 {
                break;
            }
            b.write_all(&buf[..n]).map_err(bad)?;
            done += n as u64;
            left = left.checked_sub(n as u64).ok_or(format!("{name} changed while it got copied"))?;
        }
        if left > 0 {
            return Err(format!("{name} changed while it got copied"));
        }
    }
    Ok(say(done, all))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(name: &str) -> (PathBuf, PathBuf) {
        let t = std::env::temp_dir().join(format!("unmeta-test-{}-save-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&t);
        fs::create_dir_all(t.join("from/a/b")).unwrap();
        fs::create_dir_all(t.join("to")).unwrap();
        fs::write(t.join("from/a/b/big"), (0..3_000_000u32).map(|i| (i % 251) as u8).collect::<Vec<_>>()).unwrap();
        fs::write(t.join("from/small"), "hi").unwrap();
        fs::write(t.join("from/a/empty"), "").unwrap();
        (t.join("from"), t.join("to"))
    }
    fn there(d: &Path) -> Vec<String> {
        let mut v: Vec<_> = fs::read_dir(d).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
        v.sort();
        v
    }

    #[test]
    fn whole_and_never_over_something() {
        let (from, to) = place("whole");
        // one's taken by a file, and somebody else's half finished one is there too
        fs::write(to.join("app code"), "x").unwrap();
        fs::create_dir(to.join("app code.part")).unwrap();
        let mut seen = vec![];
        let got = copy(&from, &to, "app code", &mut |a, b| {
            assert!(!there(&to).contains(&"app code 2".into()), "looks done too early");
            seen.push((a, b));
            true
        }).unwrap().unwrap();
        assert_eq!(got, to.join("app code 2"));
        assert!(seen.windows(2).all(|w| w[0].0 <= w[1].0) && seen.len() > 5 && *seen.last().unwrap() == (3_000_002, 3_000_002));
        for f in ["a/b/big", "small", "a/empty"] {
            assert!(fs::read(from.join(f)).unwrap() == fs::read(got.join(f)).unwrap(), "{f}");
        }
        assert_eq!(there(&to), ["app code", "app code 2", "app code.part"]);
        assert_eq!(fs::read(to.join("app code")).unwrap(), b"x");
        fs::remove_dir_all(from.parent().unwrap()).unwrap();
    }

    #[test]
    fn stopped_or_broken_leaves_nothing() {
        let (from, to) = place("stopped");
        assert_eq!(copy(&from, &to, "app", &mut |a, _| a < 1_500_000), Ok(None));
        // the last word counts too, when everything's there but not named yet
        assert_eq!(copy(&from, &to, "app", &mut |a, b| a < b), Ok(None));
        assert!(there(&to).is_empty());
        // a file that gets shorter halfway
        let cut = copy(&from, &to, "app", &mut |a, _| {
            if a == 1 << 20 {
                File::options().write(true).open(from.join("a/b/big")).unwrap().set_len(1 << 20).unwrap();
            }
            true
        });
        assert!(cut.unwrap_err().contains("changed"));
        assert!(there(&to).is_empty());
        assert!(copy(&from.join("nope"), &to, "app", &mut |_, _| true).is_err());
        assert!(copy(&from, &to.join("nope"), "app", &mut |_, _| true).is_err());
        assert!(there(&to).is_empty());
        fs::remove_dir_all(from.parent().unwrap()).unwrap();
    }
}
