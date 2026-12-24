//! the unlocking. it's this same program again, so a bad game can't take the screen down with it
use super::files::real;
use crate::progress::Run;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

/// more lines than this and the oldest ones go, but not the very first: those say what it is
const MOST: usize = 300_000;
const FIRST: usize = 1000;
/// a line this long is an accident
const LONG: usize = 4000;

/// what's running right now and what has to be deleted when we go, for when the terminal's gone and nobody gets to drop anything
static RUNNING: Mutex<Vec<(u32, Option<PathBuf>)>> = Mutex::new(vec![]);

fn running() -> std::sync::MutexGuard<'static, Vec<(u32, Option<PathBuf>)>> {
    RUNNING.lock().unwrap_or_else(|e| e.into_inner())
}

/// it, and everything it started
fn stop(id: u32) {
    #[cfg(unix)]
    unsafe {
        libc::kill(-(id as i32), libc::SIGKILL)
    };
    #[cfg(windows)]
    let _ = Command::new("taskkill").args(["/T", "/F", "/PID", &id.to_string()]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
}

fn delete(p: &Path) {
    let _ = if real(p).is_some_and(|m| m.is_dir()) { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) };
}

/// stops all of it, from any thread. only right before we're gone
#[cfg(unix)]
pub fn stop_all() {
    let all = std::mem::take(&mut *running());
    all.iter().for_each(|w| stop(w.0));
    if !all.is_empty() {
        std::thread::sleep(std::time::Duration::from_millis(50)); // or it's still writing in there
    }
    all.iter().flat_map(|w| &w.1).for_each(|p| delete(p));
}

/// dropping it stops it
pub struct Work {
    run: Arc<Mutex<Run>>,
    /// lines nobody took yet
    fresh: Arc<Mutex<Vec<String>>>,
    child: Option<Child>,
    /// where it's writing til it's done. nothing was there before it started, so it's ours to delete
    part: Option<PathBuf>,
}

/// everything else on this computer goes first
fn gently() -> std::io::Result<Command> {
    let exe = std::env::current_exe()?;
    let nice = std::path::Path::new("/usr/bin/nice");
    if !cfg!(unix) || !nice.exists() {
        return Ok(Command::new(exe));
    }
    let mut c = Command::new(nice);
    c.args(["-n", "10"]).arg(exe);
    Ok(c)
}

/// one line at a time, whatever's in there
fn lines(from: impl Read, mut each: impl FnMut(String)) {
    let mut r = BufReader::new(from);
    let mut b = vec![];
    // a line that never ends comes in pieces instead of filling up the memory
    while let Ok(1..) = (&mut r).take(1 << 20).read_until(b'\n', &mut b) {
        let mut s = String::from_utf8_lossy(&b).trim_end_matches(['\n', '\r']).to_string();
        if s.len() > LONG {
            s.truncate((0..=LONG).rev().find(|i| s.is_char_boundary(*i)).unwrap_or(0));
            s.push('…');
        }
        each(s);
        b.clear();
    }
}

/// adds them, and forgets some when it's too many
pub fn keep(log: &mut Vec<String>, more: Vec<String>) {
    log.extend(more);
    if log.len() > MOST {
        log.drain(FIRST..FIRST + log.len() - MOST + MOST / 4);
        log.insert(FIRST, "(some lines are missing here, it got too long)".into());
    }
}

impl Work {
    /// hide = folders that shouldn't be in the log, and what to say instead
    pub fn start(args: Vec<String>, part: Option<PathBuf>, hide: Vec<(String, String)>) -> Work {
        let (run, fresh) = (Arc::new(Mutex::new(Run::default())), Arc::new(Mutex::new(vec![])));
        let child = gently().and_then(|mut c| {
            c.args(args).arg("--ui").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
            // its own group: ctrl+c isn't for it, and stopping it stops what it started too
            #[cfg(unix)]
            std::os::unix::process::CommandExt::process_group(&mut c, 0);
            // somebody killed us the hard way? then it goes too
            #[cfg(target_os = "linux")]
            unsafe {
                std::os::unix::process::CommandExt::pre_exec(&mut c, || {
                    libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
                    Ok(())
                });
            }
            #[cfg(windows)]
            std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000 | 0x4000 | 0x200); // no window, everything else first, own group
            c.spawn()
        });
        let mut w = Work { run, fresh, child: None, part };
        match child {
            Ok(mut p) => {
                let (out, err) = (p.stdout.take(), p.stderr.take());
                running().push((p.id(), w.part.clone()));
                w.child = Some(p);
                let say = {
                    let (run, fresh) = (w.run.clone(), w.fresh.clone());
                    move |mut l: String| {
                        for (a, b) in &hide {
                            l = l.replace(a, b);
                        }
                        run.lock().unwrap().line(&l);
                        if !l.starts_with('@') {
                            fresh.lock().unwrap().push(l);
                        }
                    }
                };
                let say2 = say.clone();
                let errs = std::thread::spawn(move || err.into_iter().for_each(|e| lines(e, &say2)));
                let run = w.run.clone();
                std::thread::spawn(move || {
                    out.into_iter().for_each(|o| lines(o, &say));
                    let _ = errs.join();
                    // how it ended comes from done(), this only stops the clock
                    let mut r = run.lock().unwrap();
                    *r = r.at_this_moment();
                    r.over = true;
                });
            }
            Err(e) => {
                let mut r = w.run.lock().unwrap();
                r.line(&format!("error: couldn't start it: {e}"));
                r.ok = Some(false);
            }
        }
        w
    }

    /// how far it is, and what it said since the last time
    pub fn now(&mut self) -> (Run, Vec<String>) {
        let mut r = self.run.lock().unwrap();
        if let (true, None, Some(c)) = (r.over, r.ok, &mut self.child) {
            if let Ok(Some(s)) = c.try_wait() {
                r.ok = Some(s.success());
                running().retain(|w| w.0 != c.id()); // that number can be somebody else's now
            }
        }
        (r.at_this_moment(), std::mem::take(&mut *self.fresh.lock().unwrap()))
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        if let Some(c) = &mut self.child {
            // done already? then its number could belong to somebody else by now
            if matches!(c.try_wait(), Ok(None)) {
                stop(c.id());
                let _ = c.kill();
                let _ = c.wait();
            }
            running().retain(|w| w.0 != c.id());
        }
        if let Some(p) = &self.part {
            delete(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_kind_of_line() {
        let mut got = vec![];
        let long = "é".repeat(LONG);
        lines(&[b"one\r\ntwo \xff\n\n", long.as_bytes(), b"\nlast"].concat()[..], |l| got.push(l));
        assert_eq!((got.len(), &got[0][..], &got[1][..], &got[2][..], got[3].chars().count(), &got[4][..]), (5, "one", "two \u{fffd}", "", LONG / 2 + 1, "last"));
    }

    #[test]
    fn a_log_that_never_stops() {
        let mut log = vec![];
        (0..5).for_each(|k| keep(&mut log, (0..MOST / 3).map(|i| format!("{k} {i}")).collect()));
        assert!(log.len() <= MOST && log[0] == "0 0" && log[FIRST].starts_with('(') && log.last().unwrap() == &format!("4 {}", MOST / 3 - 1));
    }
}
