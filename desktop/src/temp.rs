//! where files go til they get saved: one folder in the system's temp folder for every window that's open.
//! a killed one can't clean up after itself, so the next one does. a wrong guess there deletes somebody's files, so nothing's a guess:
//! the folder holds a file that says it's ours, and whoever still uses it has that file locked. the system lets go of a lock when the
//! program's gone, however it went. looking for the process number instead would find whoever got that number next
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::OnceLock;

/// tells the engine which lock to hold on to, it can outlive a killed window for a moment
pub const HOLD: &str = "UNMETA_HOLD";
const NAME: &str = "unmeta-app-";
const LOCK: &str = "lock";

struct Home {
    at: PathBuf,
    _lock: Option<File>,
}

static HOME: OnceLock<Home> = OnceLock::new();
/// the number in the newest name
static LAST: AtomicU64 = AtomicU64::new(0);

/// this window's own folder
pub fn home() -> &'static Path {
    &HOME.get_or_init(|| make(&std::env::temp_dir())).at
}

/// what's in the lock. with its name in there, a folder somebody renamed or copied to keep it isn't ours anymore
fn mark(name: &str) -> String {
    format!("{name}\nmade by the unmeta app, it deletes this folder when it's done\n")
}

fn make(temp: &Path) -> Home {
    let me = std::process::id();
    for _ in 0..100 {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        // never the same name twice: somebody can still be busy deleting the last one that had it
        let last = LAST.fetch_update(Relaxed, Relaxed, |l| Some(t.max(l + 1))).unwrap_or(t);
        let name = format!("{NAME}{me}-{}", t.max(last + 1));
        let at = temp.join(&name);
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut d = fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut d, 0o700); // nobody else on this computer needs to see it
        match d.create(&at) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return Home { at, _lock: None },
            Ok(()) => {}
        }
        let lock = at.join(LOCK);
        // the words first, windows doesn't let anybody write to a file with this kind of lock
        let file = OpenOptions::new().read(true).write(true).create_new(true).open(&lock).and_then(|mut f| f.write_all(mark(&name).as_bytes()).map(|_| f));
        match file.map(|f| (f.try_lock_shared(), f)) {
            // another one starting right now can take it for left behind, but only before we had the lock
            Ok((Ok(()), f)) if lock.exists() => return Home { at, _lock: Some(f) },
            Ok((Ok(()) | Err(TryLockError::WouldBlock), _)) => continue,
            _ => {
                // some disks can't lock. without the file nobody ever thinks it's theirs to delete
                let _ = fs::remove_file(&lock);
                return Home { at, _lock: None };
            }
        }
    }
    Home { at: temp.join(format!("{NAME}{me}")), _lock: None }
}

/// for the engine: as long as this is around, nobody deletes what it's writing
pub fn hold() -> Option<File> {
    File::open(std::env::var_os(HOLD)?).ok().filter(|f| f.try_lock_shared().is_ok())
}

pub fn lock() -> PathBuf {
    home().join(LOCK)
}

/// deletes what killed windows left behind. a disk can be slow, so not while anybody waits for it
pub fn sweep() {
    let home = home().to_path_buf();
    std::thread::spawn(move || sweep_in(&std::env::temp_dir(), &home));
}

fn sweep_in(temp: &Path, mine: &Path) {
    for f in fs::read_dir(temp).into_iter().flatten().flatten() {
        let at = f.path();
        if at != mine && f.file_name().to_str().is_some_and(is_name) && same_owner(&at, mine) {
            if let Some(lock) = left_behind(&at) {
                empty(&at);
                drop(lock);
                let _ = fs::remove_dir(&at);
            }
        }
    }
}

/// unmeta-app-123-456
fn is_name(n: &str) -> bool {
    let num = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    n.strip_prefix(NAME).and_then(|n| n.split_once('-')).is_some_and(|(a, b)| num(a) && num(b))
}

/// a real folder (not a link to one), from the same user
fn same_owner(at: &Path, mine: &Path) -> bool {
    let (Ok(a), Ok(_m)) = (fs::symlink_metadata(at), fs::symlink_metadata(mine)) else { return false };
    #[cfg(unix)]
    if std::os::unix::fs::MetadataExt::uid(&a) != std::os::unix::fs::MetadataExt::uid(&_m) {
        return false;
    }
    a.is_dir()
}

/// only when it's one of ours and nobody's using it. any doubt = no
fn left_behind(at: &Path) -> Option<File> {
    let lock = at.join(LOCK);
    if !fs::symlink_metadata(&lock).ok()?.is_file() {
        return None;
    }
    let mut f = OpenOptions::new().read(true).write(true).open(&lock).ok()?;
    f.try_lock().ok()?;
    // somebody else could've cleaned up and a new one moved in between those two. from here on nobody can, that takes the lock
    #[cfg(unix)]
    if std::os::unix::fs::MetadataExt::ino(&f.metadata().ok()?) != std::os::unix::fs::MetadataExt::ino(&fs::symlink_metadata(&lock).ok()?) {
        return None;
    }
    let mut said = vec![];
    f.rewind().ok()?;
    (&f).take(1000).read_to_end(&mut said).ok()?;
    (said == mark(at.file_name()?.to_str()?).as_bytes()).then_some(f)
}

/// only what we put there. anything else in it stays, and then the folder does too.
/// the lock goes last: when something couldn't be deleted, the next start finds it again
fn empty(at: &Path) {
    let ours = |n: &str| ["code", "code.part", "again", "again.part"].contains(&n) || n.strip_prefix("phone-").is_some_and(|k| k.parse::<usize>().is_ok());
    let mut all = true;
    for f in fs::read_dir(at).into_iter().flatten().flatten() {
        if f.file_name().to_str().is_some_and(ours) {
            all &= fs::remove_dir_all(f.path()).is_ok();
        }
    }
    if all {
        let _ = fs::remove_file(at.join(LOCK));
    }
}

/// when the window closes
pub fn done() {
    if let Some(h) = HOME.get() {
        empty(&h.at);
        let _ = fs::remove_dir(&h.at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a temp folder of its own for every test
    fn temp(name: &str) -> PathBuf {
        let t = std::env::temp_dir().join(format!("unmeta-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&t);
        fs::create_dir_all(&t).unwrap();
        t
    }
    fn fill(h: &Path) {
        for d in ["code/a/b", "code.part", "phone-3"] {
            fs::create_dir_all(h.join(d)).unwrap();
            fs::write(h.join(d).join("x"), "x").unwrap();
        }
    }
    fn there(t: &Path) -> usize {
        fs::read_dir(t).unwrap().count()
    }

    #[test]
    fn a_killed_one_gets_cleaned_up() {
        let t = temp("killed");
        let (mine, old) = (make(&t), make(&t));
        fill(&mine.at);
        fill(&old.at);
        sweep_in(&t, &mine.at);
        assert!(old.at.join("code/a/b/x").exists(), "still open, that's not ours to touch");
        // what the engine does. the window's gone but that one's still writing
        let engine = File::open(old.at.join(LOCK)).unwrap();
        engine.try_lock_shared().unwrap();
        let at = old.at.clone();
        drop(old);
        sweep_in(&t, &mine.at);
        assert!(at.join("code/a/b/x").exists());
        drop(engine);
        sweep_in(&t, &mine.at);
        assert!(!at.exists());
        assert!(mine.at.join("code/a/b/x").exists() && there(&t) == 1);
        // our own is never up for it, not even when the lock's gone
        let Home { at, _lock } = mine;
        drop(_lock);
        sweep_in(&t, &at);
        assert!(at.join("phone-3/x").exists());
        fs::remove_dir_all(t).unwrap();
    }

    #[test]
    fn anything_that_might_be_somebody_elses_stays() {
        let t = temp("others");
        let mine = make(&t);
        let dead = || {
            let Home { at, .. } = make(&t);
            fill(&at);
            at
        };
        // renamed or copied to keep it: the name in the lock doesn't fit anymore
        let kept = t.join("unmeta-app-1-1");
        fs::rename(dead(), &kept).unwrap();
        let named = t.join("my game");
        fs::rename(dead(), &named).unwrap();
        // no lock, or another one. older versions made folders like the last one
        let bare = t.join("unmeta-app-2-2");
        fill(&bare);
        let odd = t.join("unmeta-app-3-3");
        fill(&odd);
        fs::write(odd.join(LOCK), "x").unwrap();
        let old = t.join("unmeta-123");
        fill(&old);
        // somebody put their own file in one of ours
        let added = dead();
        fs::write(added.join("notes.txt"), "mine").unwrap();
        let mut stay = vec![kept.join("code/a/b/x"), named.join("code/a/b/x"), bare.join("code/a/b/x"), odd.join("code/a/b/x"), old.join("code/a/b/x"), added.join("notes.txt")];
        #[cfg(unix)]
        {
            // a link with the right name, and a link inside one that really is left over
            let away = t.join("away");
            fill(&away);
            fs::write(away.join(LOCK), mark("unmeta-app-4-4")).unwrap();
            std::os::unix::fs::symlink(&away, t.join("unmeta-app-4-4")).unwrap();
            let linked = dead();
            std::os::unix::fs::symlink(&away, linked.join("code/link")).unwrap();
            stay.push(away.join("code/a/b/x"));
        }
        sweep_in(&t, &mine.at);
        for s in stay {
            assert!(s.exists(), "{} is gone", s.display());
        }
        fs::remove_dir_all(t).unwrap();
    }

    /// a lot of windows opening and closing at once: whoever got a folder keeps it
    #[test]
    fn all_at_the_same_time() {
        let t = temp("rush");
        std::thread::scope(|s| (0..8).for_each(|_| drop(s.spawn(|| for _ in 0..60 {
            let h = make(&t);
            assert!(h._lock.is_some());
            fill(&h.at);
            sweep_in(&t, &h.at);
            assert!(h.at.join(LOCK).exists() && h.at.join("phone-3/x").exists());
        }))));
        let last = make(&t);
        sweep_in(&t, &last.at);
        assert_eq!(there(&t), 1);
        fs::remove_dir_all(t).unwrap();
    }

    #[test]
    fn names() {
        assert!(is_name("unmeta-app-1-22"));
        for n in ["unmeta-app-1", "unmeta-app-1-", "unmeta-app--1", "unmeta-app-1-2-3", "unmeta-app-1-2.part", "unmeta-12", "unmeta-app-1-x", "xunmeta-app-1-2"] {
            assert!(!is_name(n), "{n}");
        }
    }
}
