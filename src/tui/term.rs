//! the real terminal. whatever happens, it has to be the way it was when we're gone
use super::grid::{Depth, Grid};
use crossterm::{event, execute, terminal};
use std::io::{stdout, Write};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering::SeqCst};

static ON: AtomicBool = AtomicBool::new(false);
/// the last signal somebody sent us
static SIGNAL: AtomicI32 = AtomicI32::new(0);

pub struct Term {
    was: Option<Grid>,
    pub depth: Depth,
}

/// what this terminal can do, from what it says about itself
fn depth(var: &dyn Fn(&str) -> Option<String>) -> Depth {
    let is = |k: &str, what: &[&str]| var(k).is_some_and(|v| what.iter().any(|w| v.contains(w)));
    if var("NO_COLOR").is_some_and(|v| !v.is_empty()) {
        Depth::None
    } else if is("TERM_PROGRAM", &["Apple_Terminal"]) {
        // some shells set COLORTERM everywhere, but this one can't
        Depth::Many
    } else if is("COLORTERM", &["truecolor", "24bit"]) || is("TERM", &["direct", "kitty", "alacritty", "ghostty"]) || cfg!(windows) {
        Depth::True
    } else if is("TERM", &["256"]) {
        Depth::Many
    } else {
        Depth::Few
    }
}

/// None = it won't say
fn is_dark(answer: &str, colorfgbg: Option<String>) -> Option<bool> {
    // "11;rgb:1e1e/1e1e/1e1e", with 1 to 4 digits each
    let one = |s: &str| {
        let s: String = s.chars().take_while(char::is_ascii_hexdigit).take(4).collect();
        Some(u32::from_str_radix(&s, 16).ok()? as f32 / (16u32.pow(s.len() as u32) - 1) as f32)
    };
    let rgb = answer.split_once("11;rgb:").and_then(|x| x.1.splitn(3, '/').map(one).collect::<Option<Vec<_>>>()).filter(|c| c.len() == 3);
    rgb.map(|c| 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2] < 0.5)
        // "15;0", the background's last
        .or_else(|| colorfgbg?.rsplit(';').next()?.parse::<u8>().ok().map(|n| n < 7 || n == 8))
}

/// asks for the background color, and right behind that something every terminal answers. so nobody waits for one that doesn't know
#[cfg(unix)]
fn ask() -> String {
    let mut got = vec![];
    let _ = stdout().write_all(b"\x1b]11;?\x1b\\\x1b[c").and_then(|_| stdout().flush());
    let until = std::time::Instant::now() + std::time::Duration::from_millis(800);
    while got.len() < 512 {
        let left = until.saturating_duration_since(std::time::Instant::now()).as_millis() as i32;
        let mut p = libc::pollfd { fd: 0, events: libc::POLLIN, revents: 0 };
        let mut b = 0u8;
        if left == 0 || unsafe { libc::poll(&mut p, 1, left) } < 1 || unsafe { libc::read(0, (&raw mut b).cast(), 1) } != 1 {
            break;
        }
        got.push(b);
        let s = String::from_utf8_lossy(&got);
        if b == b'c' && s.rfind("\x1b[?").is_some_and(|i| s[i + 3..s.len() - 1].chars().all(|c| c.is_ascii_digit() || c == ';')) {
            break;
        }
    }
    String::from_utf8_lossy(&got).into_owned()
}

#[cfg(unix)]
extern "C" fn noted(n: libc::c_int) {
    SIGNAL.store(n, SeqCst);
}

/// one that came in since the last time, 0 = none
pub fn signal() -> i32 {
    SIGNAL.swap(0, SeqCst)
}

/// when the terminal's gone, reading from it says "nothing" forever and crossterm asks again forever, without ever coming back to us.
/// so somebody else has to notice that. costs nothing, it sleeps til it happens
#[cfg(unix)]
fn watch() {
    std::thread::spawn(|| loop {
        // mac only reports a hangup if we ask about input too. leave the actual reads to crossterm
        let events = if cfg!(target_os = "macos") { libc::POLLIN } else { 0 };
        let mut p = libc::pollfd { fd: 0, events, revents: 0 };
        let n = unsafe { libc::poll(&mut p, 1, -1) };
        if n > 0 && p.revents & (libc::POLLHUP | libc::POLLERR) != 0 {
            leave();
            super::work::stop_all();
            // the main one is stuck, so nobody's left to clean up
            unsafe { libc::_exit(128 + libc::SIGHUP) };
        }
        if n != 0 {
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
    });
}

fn enter() -> std::io::Result<()> {
    terminal::enable_raw_mode()?;
    ON.store(true, SeqCst);
    execute!(stdout(), terminal::EnterAlternateScreen, event::EnableMouseCapture, event::EnableBracketedPaste)?;
    // no cursor, and nothing jumps to the next line by itself
    stdout().write_all(b"\x1b[?25l\x1b[?7l")?;
    stdout().flush()
}

/// back to how it was. doing it twice is fine
pub fn leave() {
    if ON.swap(false, SeqCst) {
        let _ = stdout().write_all(b"\x1b[?2026l\x1b[0m\x1b[?7h");
        let _ = execute!(stdout(), event::DisableBracketedPaste, event::DisableMouseCapture, terminal::LeaveAlternateScreen);
        let _ = stdout().write_all(b"\x1b[?25h");
        let _ = stdout().flush();
        let _ = terminal::disable_raw_mode();
    }
}

impl Term {
    /// also says if the background is dark
    pub fn new() -> std::io::Result<(Term, bool)> {
        let main = std::thread::current().id();
        let old = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |p| {
            // a helper that fell over doesn't end us, and its words would land in the middle of the screen
            if std::thread::current().id() == main {
                leave();
                old(p);
            }
        }));
        #[cfg(unix)]
        for s in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP, libc::SIGQUIT, libc::SIGTSTP] {
            let f: extern "C" fn(libc::c_int) = noted;
            unsafe { libc::signal(s, f as libc::sighandler_t) };
        }
        #[cfg(unix)]
        let said = terminal::enable_raw_mode().map(|_| ask()).unwrap_or_default();
        #[cfg(not(unix))]
        let said = String::new();
        enter().inspect_err(|_| leave())?;
        #[cfg(unix)]
        watch();
        let var = |k: &str| std::env::var(k).ok();
        Ok((Term { was: None, depth: depth(&var) }, is_dark(&said, var("COLORFGBG")).unwrap_or(true)))
    }

    pub fn show(&mut self, g: Grid) -> std::io::Result<()> {
        let s = g.write(self.was.as_ref(), self.depth);
        if !s.is_empty() {
            // the two around it: show all of it at once. terminals that don't know that skip it
            let mut o = stdout().lock();
            o.write_all(format!("\x1b[?2026h{s}\x1b[?2026l").as_bytes())?;
            o.flush()?;
        }
        self.was = Some(g);
        Ok(())
    }

    /// ctrl+z. the shell gets its terminal back til `fg`
    #[cfg(unix)]
    pub fn pause(&mut self) -> std::io::Result<()> {
        leave();
        // everybody in the group, a script around us has to stop too
        unsafe { libc::kill(0, libc::SIGSTOP) };
        signal();
        self.was = None; // draws everything the next time
        enter()
    }
}

impl Drop for Term {
    fn drop(&mut self) {
        leave();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_many_colors() {
        let with = |v: &[(&str, &str)]| depth(&|k| v.iter().find(|x| x.0 == k).map(|x| x.1.to_string()));
        assert_eq!(with(&[("TERM", "xterm-256color"), ("COLORTERM", "truecolor")]), Depth::True);
        assert_eq!(with(&[("TERM", "xterm-256color"), ("COLORTERM", "truecolor"), ("TERM_PROGRAM", "Apple_Terminal")]), Depth::Many);
        assert_eq!(with(&[("COLORTERM", "truecolor"), ("NO_COLOR", "1")]), Depth::None);
        #[cfg(not(windows))]
        assert_eq!([with(&[("TERM", "xterm-256color"), ("NO_COLOR", "")]), with(&[("TERM", "xterm")])], [Depth::Many, Depth::Few]);
    }

    #[test]
    fn the_background() {
        assert_eq!(is_dark("\x1b]11;rgb:1e1e/1e1e/1e1e\x1b\\\x1b[?62;c", None), Some(true));
        assert_eq!(is_dark("\x1b]11;rgb:ff/fa/f0\x07", Some("15;0".into())), Some(false));
        assert_eq!(is_dark("\x1b[?6c", Some("0;15".into())), Some(false));
        assert_eq!(is_dark("\x1b[?6c", Some("15;default;0".into())), Some(true));
        assert_eq!([is_dark("", None), is_dark("11;rgb:zz/1/1", None), is_dark("11;rgb:1/1", None)], [None; 3]);
    }
}
