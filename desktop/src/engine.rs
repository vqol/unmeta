//! runs the engine in its own process and keeps track of what it says
use eframe::egui;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// start ourselves with this first and we're the command line tool
pub const FLAG: &str = "--engine";

/// one step, and how long every little part of it took. that's what the squares are made of
#[derive(Clone, Default)]
pub struct Step {
    pub name: String,
    /// what all of its squares together are, like "the locked file"
    pub what: String,
    /// how much of it is done
    pub part: f32,
    /// seconds, in equal shares from the start of the step to its end
    took: Vec<f32>,
}

/// how finely the time gets kept. there are never more squares than this in one step
const SHARES: usize = 120;

impl Step {
    fn new(s: &str) -> Step {
        let (name, what) = s.split_once('=').unwrap_or((s, "the work"));
        Step { name: name.into(), what: what.into(), part: 0.0, took: vec![0.0; SHARES] }
    }

    /// that much time went into getting from here to there. no further than before = it's all from the share it's stuck on
    fn add(&mut self, from: f32, to: f32, secs: f32) {
        let share = |p: f32| ((p * SHARES as f32) as usize).min(SHARES - 1);
        let (a, b) = (share(from), if to > from { ((to * SHARES as f32).ceil() as usize).clamp(share(from) + 1, SHARES) } else { share(from) + 1 });
        self.took[a..b].iter_mut().for_each(|t| *t += secs / (b - a) as f32);
    }

    /// seconds that went into square i out of n
    pub fn took(&self, i: usize, n: usize) -> f32 {
        self.took.get(i * SHARES / n..(i + 1) * SHARES / n).map_or(0.0, |t| t.iter().sum())
    }

    pub fn total(&self) -> f32 {
        self.took.iter().sum()
    }
}

#[derive(Clone, Default)]
pub struct Run {
    made: String,
    error: Option<String>,
    /// (kind of file, how many)
    pub locked: Vec<(String, usize)>,
    pub got: Vec<String>,
    pub left: usize,
    /// how many ended up in the folder
    pub files: usize,
    /// the steps it goes through, which one it's on (from 0), and what it's doing there
    pub steps: Vec<Step>,
    pub step: usize,
    pub furthest: usize,
    /// when it last said something about that
    since: Option<Instant>,
    doing: String,
    pub version: Option<String>,
    pub plain: bool,
    /// what it couldn't do and why, and in which step
    need: Vec<(String, String)>,
    /// versions it can't tell apart
    pub which: Vec<String>,
    /// None = still going
    ok: Option<bool>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum State {
    Looking,
    Broken,
    Looked,
    Working,
    Which,
    Done,
    Failed,
}

pub fn size(b: u64) -> String {
    match b {
        0..1000 => format!("{b} bytes"),
        1000..1_000_000 => format!("{} KB", b / 1000),
        _ => format!("{:.1} MB", b as f64 / 1e6),
    }
}

fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

pub fn sentence(s: &str) -> String {
    let mut c = s.chars();
    let first = c.next().map_or(String::new(), |f| f.to_uppercase().collect());
    // file names keep their small letter
    let s = if s.starts_with("global-metadata") { s.to_string() } else { first + c.as_str() };
    if s.is_empty() || s.ends_with('.') { s } else { s + "." }
}

impl Run {
    fn line(&mut self, l: &str) {
        let Some(l) = l.strip_prefix('@') else {
            if let Some(e) = l.strip_prefix("error: ") {
                self.error = Some(e.into());
            }
            return;
        };
        let (what, rest) = l.split_once(' ').unwrap_or((l, ""));
        let (first, second) = rest.split_once(' ').unwrap_or((rest, ""));
        let n = first.parse::<usize>().unwrap_or(0);
        match what {
            "made" => self.made = rest.into(),
            "locked" => self.locked.push((second.into(), n)),
            "stages" => self.steps = rest.split('|').map(Step::new).collect(),
            "at" => {
                let (part, doing) = second.split_once(' ').unwrap_or((second, ""));
                let secs = self.since.replace(Instant::now()).map_or(0.0, |t| t.elapsed().as_secs_f32());
                self.moved(n.saturating_sub(1), part.parse().unwrap_or(0.0) / 1000.0, secs);
                self.doing = doing.into();
            }
            "left" => self.left = n,
            "files" => self.files = n,
            "plain" => self.plain = true,
            "need" => self.need.push((self.steps.get(self.step).map_or(String::new(), |s| s.name.clone()), sentence(rest))),
            "which" => self.which = rest.split(' ').map(|s| s.into()).collect(),
            "got" => {
                self.version = second.strip_prefix("global-metadata.dat v").map(|v| v.into());
                self.got.push(second.into());
            }
            _ => {}
        }
    }

    /// it got to here, and that took this long
    fn moved(&mut self, step: usize, part: f32, secs: f32) {
        let same = step == self.step;
        if let Some(s) = self.steps.get_mut(self.step) {
            s.add(s.part, if same { part } else { s.part }, secs);
        }
        if step > self.furthest {
            // only gets this far when everything before it worked out. squares it didn't need stay light
            self.steps.iter_mut().take(step).for_each(|s| s.part = 1.0);
            self.furthest = step;
        }
        if let Some(s) = self.steps.get_mut(step) {
            s.part = part;
        }
        self.step = step;
    }

    /// the time since it last said something counts too, that's how a square gets darker while it's stuck
    fn wait(&mut self, secs: f32) {
        if let Some(s) = self.steps.get_mut(self.step) {
            s.add(s.part, s.part, secs);
        }
    }

    fn at_this_moment(&self) -> Run {
        let mut r = self.clone();
        if let (None, Some(t)) = (r.ok, r.since) {
            r.wait(t.elapsed().as_secs_f32());
        }
        r
    }

    /// the one with all the names of a unity game's own code was locked and didn't come out. without it there's nothing of the game to read
    pub fn no_game_code(&self) -> bool {
        self.locked.iter().any(|l| l.0 == "global-metadata.dat") && self.version.is_none()
    }

    /// what the code people came for would be, whether it's there or not
    pub fn code(&self) -> Code {
        match &self.made[..] {
            _ if self.no_game_code() => Code::Locked,
            _ if self.version.is_some() => Code::Unity,
            "plain java / kotlin" => Code::Java,
            _ => Code::Other,
        }
    }

    /// what somebody would look for and not find, and why. has = is there a file that starts and ends like that
    pub fn missing(&self, has: &dyn Fn(&str, &str) -> bool) -> Option<Missing> {
        let tried = |step: &str| self.steps.iter().any(|s| s.name == step);
        let why = |cs: bool| self.need.iter().filter(|n| (n.0 == "C#") == cs).map(|n| n.1.clone()).collect::<Vec<_>>().join(" ");
        let java = if has("source/java/", ".java") { " What's in source/java is only the part Unity adds to every game, not the game." } else { "" };
        let code = self.code();
        if code == Code::Locked {
            let more = match self.left {
                0 | 1 => String::new(),
                2 => " 1 other file is still locked too.".into(),
                n => format!(" {} other files are still locked too.", n - 1),
            };
            let cs = if tried("Java") { " That's also why there are no .cs files." } else { "" };
            return Some(Missing { head: "The game's code is still locked", why: format!("global-metadata.dat didn't open, and nobody can read the game's code without it. Everything else came out.{more}{cs}{java}"), again: None, bad: true });
        }
        if code == Code::Unity && !has("source/csharp/", ".cs") {
            let tried = tried("C#");
            let why = match why(true) {
                _ if !tried => "Source code is switched off, so nobody asked for it.".into(),
                w if w.is_empty() => "Couldn't find out which code belongs to which name, the log says more.".into(),
                w => w,
            };
            let next = if has("dump.cs", "dump.cs") { " The next best thing is dump.cs: every class and method of the game, just not what they do. script.json has the same names for tools like Ghidra." } else { "" };
            return Some(Missing { head: "The game's C# code isn't in here", why: why + java + next, again: Some(if tried { "Try only that again" } else { "Get it now" }), bad: tried });
        }
        let why = why(false);
        (!why.is_empty()).then_some(Missing { head: "Not everything worked", why, again: None, bad: true })
    }

    pub fn made(&self) -> String {
        sentence(&self.made).trim_end_matches('.').into()
    }

    pub fn state(&self, unlocking: bool) -> State {
        match (self.ok, unlocking) {
            (None, false) => State::Looking,
            (None, true) => State::Working,
            (Some(true), false) => State::Looked,
            (Some(false), false) => State::Broken,
            _ if !self.which.is_empty() => State::Which,
            (Some(true), true) => State::Done,
            (Some(false), true) => State::Failed,
        }
    }

    /// big words, small words
    pub fn words(&self, state: State, any_locked: bool, folder: u64) -> (String, String) {
        let (a, b) = match state {
            State::Looking => ("Looking inside", "Checking what this app is made with and what's locked.".into()),
            State::Broken => ("Can't open this", sentence(self.error.as_deref().unwrap_or("that's not an app"))),
            State::Looked if self.locked.is_empty() => ("Nothing's locked", "None of the files in here look encrypted. You can still get all of its code.".into()),
            State::Looked => {
                let s: Vec<String> = self.locked.iter().map(|(k, n)| match k.as_str() {
                    "global-metadata.dat" => k.clone(),
                    "godot" => count(*n, "Godot file"),
                    _ => count(*n, &format!(".{k} file")),
                }).collect();
                let (last, rest) = s.split_last().unwrap();
                let all = if rest.is_empty() { last.clone() } else { format!("{} and {last}", rest.join(", ")) };
                ("Locked", sentence(&format!("{all} {} encrypted", if self.locked.iter().map(|x| x.1).sum::<usize>() == 1 { "is" } else { "are" })))
            }
            State::Working => (if any_locked { "Unlocking" } else { "Getting the code" }, match self.steps.len() {
                0 => "Starting".into(),
                n => {
                    let secs = self.steps.get(self.step).map_or(0, |s| s.total() as u64);
                    let time = if secs < 3 { String::new() } else { format!(", {}:{:02}", secs / 60, secs % 60) };
                    format!("Step {} of {n}, {}{time}", self.step + 1, self.doing)
                }
            }),
            State::Which => ("Which one is it?", format!("It's decrypted, but it can be metadata v{}. They look the same inside, so pick the one this game's Unity version uses.", self.which.join(" or v"))),
            State::Done => {
                let n = self.got.len();
                let head = match (n, self.left) {
                    _ if self.no_game_code() => "The game's code is still locked",
                    (0, _) => "Got the code",
                    _ if self.plain => "Wasn't locked",
                    (_, 0) => "Unlocked",
                    _ => "Partly unlocked",
                };
                let unlocked = match &self.version {
                    Some(v) => format!("Metadata v{v}, every check passed. "),
                    None if n == 0 => String::new(),
                    None => format!("{} unlocked, every one checked. ", count(n, "file")),
                };
                let left = if self.left > 0 { format!("{} {} still locked. ", self.left, if self.left == 1 { "is" } else { "are" }) } else { String::new() };
                (head, format!("{unlocked}{left}The folder has {}, {}.", count(self.files, "file"), size(folder)))
            }
            State::Failed => ("Couldn't unlock it", sentence(self.error.as_deref().unwrap_or("it stopped without saying why"))),
        };
        (a.into(), b)
    }
}

/// it works for minutes, so whatever else somebody does on their computer goes first. what it starts itself (java, ghidra) gets the same
fn gently(exe: std::path::PathBuf) -> Command {
    let nice = std::path::Path::new("/usr/bin/nice");
    if !cfg!(unix) || !nice.exists() {
        return Command::new(exe);
    }
    // it turns into the program, so stopping it still works
    let mut c = Command::new(nice);
    c.args(["-n", "10"]).arg(exe);
    c
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Code {
    /// a unity game, and the file that says what's what in its code didn't open
    Locked,
    Unity,
    Java,
    Other,
}

pub struct Missing {
    pub head: &'static str,
    pub why: String,
    /// what it says on the button that tries only that part again
    pub again: Option<&'static str>,
    pub bad: bool,
}

/// dropping it stops it
pub struct Engine {
    run: Arc<Mutex<Run>>,
    /// every line it said. it can get long, so it isn't in the run, that one gets copied for every frame
    log: Arc<Mutex<Vec<String>>>,
    child: Arc<Mutex<Option<Child>>>,
}

impl Engine {
    pub fn start(args: Vec<String>, hide: String, ctx: egui::Context) -> Engine {
        let run = Arc::new(Mutex::new(Run::default()));
        let log = Arc::new(Mutex::new(vec![]));
        let said = |run: &Mutex<Run>, log: &Mutex<Vec<String>>, l: String| {
            run.lock().unwrap().line(&l);
            if !l.starts_with('@') {
                log.lock().unwrap().push(l);
            }
        };
        let mut c = gently(std::env::current_exe().unwrap_or("unmeta-app".into()));
        c.arg(FLAG).args(args).arg("--ui").env(crate::temp::HOLD, crate::temp::lock()).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000 | 0x4000); // no black console window, and everything else goes first
        let child = match c.spawn() {
            Ok(mut p) => {
                let (out, err) = (p.stdout.take(), p.stderr.take());
                let child = Arc::new(Mutex::new(Some(p)));
                let (r, c, log) = (run.clone(), child.clone(), log.clone());
                std::thread::spawn(move || {
                    let read = |b: Option<Box<dyn std::io::Read + Send>>| {
                        for l in b.into_iter().flat_map(|b| BufReader::new(b).lines().map_while(Result::ok)) {
                            said(&r, &log, l.replace(&hide, "it"));
                            ctx.request_repaint();
                        }
                    };
                    read(out.map(|x| Box::new(x) as _));
                    // errors are one or two lines right before it quits, so nothing's waiting on this
                    read(err.map(|x| Box::new(x) as _));
                    let ok = c.lock().unwrap().as_mut().and_then(|p| p.wait().ok()).is_some_and(|s| s.success());
                    let mut r = r.lock().unwrap();
                    *r = r.at_this_moment();
                    r.ok = Some(ok);
                    drop(r);
                    ctx.request_repaint();
                });
                child
            }
            Err(e) => {
                said(&run, &log, format!("error: couldn't start the engine: {e}"));
                run.lock().unwrap().ok = Some(false);
                Arc::default()
            }
        };
        Engine { run, log, child }
    }

    /// line by line. it can't say anything new while somebody holds on to this
    pub fn log(&self) -> std::sync::MutexGuard<'_, Vec<String>> {
        self.log.lock().unwrap()
    }

    pub fn state(&self, unlocking: bool) -> State {
        self.run.lock().unwrap().state(unlocking)
    }

    pub fn now(&self) -> Run {
        self.run.lock().unwrap().at_this_moment()
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        // the thread only takes this once the process is done, so it's never held for long
        if let Some(p) = self.child.lock().unwrap().as_mut() {
            let _ = p.kill();
            let _ = p.wait(); // it's still writing til it's really gone
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run() -> Run {
        let mut r = Run::default();
        r.line("@stages Read=the app's files|Find=the game's functions|Decrypt=the locked file");
        r
    }
    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.01
    }

    #[test]
    fn says_when_the_games_own_code_stayed_locked() {
        let done = |lines: &[&str]| {
            let mut r = Run::default();
            lines.iter().for_each(|l| r.line(l));
            r.ok = Some(true);
            (r.words(State::Done, true, 0).0, r.no_game_code(), r.missing(&|s, _| s == "source/java/").map_or(String::new(), |m| m.why))
        };
        let (head, no, why) = done(&["@locked 1 global-metadata.dat", "@stages Read=a|Save=b|Java=c", "@files 9", "@left 1"]);
        assert!(head == "The game's code is still locked" && no && why.contains(".cs files") && why.contains("source/java") && !why.contains("other file"));
        // nobody asked for source code, and there's more that's locked
        let (_, no, why) = done(&["@locked 1 global-metadata.dat", "@locked 2 json", "@stages Read=a|Save=b", "@left 3"]);
        assert!(no && !why.contains(".cs files") && why.contains("2 other files are still locked"));
        // some of the others opened, it's still not the game's code
        assert_eq!(done(&["@locked 1 global-metadata.dat", "@locked 2 json", "@got 9 assets/a.json", "@left 1"]).0, "The game's code is still locked");
        assert_eq!(done(&["@locked 1 global-metadata.dat", "@locked 1 json", "@got 9 global-metadata.dat v31", "@left 1"]).0, "Partly unlocked");
        assert_eq!(done(&["@locked 3 lua", "@left 3"]).0, "Got the code");
    }

    #[test]
    fn says_why_there_is_no_c_sharp() {
        let run = |more: &[&str]| {
            let mut r = Run::default();
            ["@made unity (il2cpp)", "@locked 1 global-metadata.dat"].iter().chain(more).for_each(|l| r.line(l));
            r
        };
        let steps = "@stages Read=a|Java=b|C#=c";
        let got = "@got 9 global-metadata.dat v31";
        let crash = "ghidra stopped in the middle (exit status: 1). ERROR something very long";
        let r = run(&[steps, got, "@at 2 0 jadx", "@need the java code needs jadx", "@at 3 0 ghidra", &format!("@need {crash}")]);
        let only_java = |s: &str, _: &str| s == "source/java/" || s == "dump.cs";
        let m = r.missing(&only_java).unwrap();
        assert!(m.why.contains(&crash[1..]) && !m.why.contains("jadx") && m.why.contains("only the part Unity adds") && m.why.contains("dump.cs") && m.again.is_some() && m.bad);
        // it came out after all, then only the java one's worth a word
        assert!(r.missing(&|_, _| true).unwrap().why.contains("jadx"));
        // nobody wanted it, or no word why
        let m = run(&["@stages Read=a|Save=b", got]).missing(&|_, _| false).unwrap();
        assert!(m.why.contains("switched off") && !m.why.contains("dump.cs") && !m.bad);
        assert!(run(&[steps, got]).missing(&|_, _| false).unwrap().why.contains("log"));
        assert!(run(&[steps, got]).missing(&|_, _| true).is_none());
        assert_eq!(run(&[steps]).code(), Code::Locked);
        assert_eq!(run(&[got]).code(), Code::Unity);
        let mut r = Run::default();
        r.line("@made plain java / kotlin");
        assert!(r.code() == Code::Java && r.missing(&|_, _| false).is_none());
    }

    #[test]
    fn time_lands_in_the_right_squares() {
        let mut r = run();
        r.moved(1, 0.0, 1.0);
        assert!(near(r.steps[0].took(0, 6), 1.0) && r.steps[0].part == 1.0);
        r.moved(1, 0.5, 3.0);
        let f = |r: &Run, i| r.steps[1].took(i, 6);
        assert!((0..3).all(|i| near(f(&r, i), 1.0)) && (3..6).all(|i| near(f(&r, i), 0.0)));
        // stuck: only the square it's on gets darker
        r.moved(1, 0.5, 2.0);
        r.wait(2.0);
        assert!(near(f(&r, 3), 4.0) && near(f(&r, 2), 1.0) && near(f(&r, 4), 0.0));
        assert!(near(r.steps[1].total(), 7.0));
    }

    #[test]
    fn going_back_keeps_what_it_found_out() {
        let mut r = run();
        r.moved(1, 0.2, 0.0);
        r.moved(2, 0.0, 1.0);
        r.moved(2, 0.4, 1.0);
        // that one wasn't it, next function
        r.moved(1, 0.3, 5.0);
        assert!(r.steps[1].part == 0.3 && r.steps[2].part == 0.4 && near(r.steps[2].total(), 6.0));
        r.moved(2, 0.0, 1.0);
        assert!(r.steps[1].part == 0.3 && r.steps[2].part == 0.0 && near(r.steps[2].total(), 6.0));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn others_go_first() {
        let nice = |stat: &str| stat.rsplit(')').next().unwrap().split_whitespace().nth(16).unwrap().parse::<i32>().unwrap();
        let mine = nice(&std::fs::read_to_string("/proc/self/stat").unwrap());
        let mut p = gently("/bin/cat".into()).arg("/proc/self/stat").arg("-").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let mut said = String::new();
        BufReader::new(p.stdout.take().unwrap()).read_line(&mut said).unwrap();
        // same process, not one behind it that keeps going when this one gets stopped
        assert_eq!(said.split(' ').next().unwrap(), p.id().to_string());
        assert_eq!(nice(&said), (mine + 10).min(19));
        p.kill().unwrap();
        p.wait().unwrap();
    }

    #[test]
    fn odd_lines_are_fine() {
        let mut r = run();
        for l in ["@at", "@at 0", "@at 99 5000 x", "@at 2 -7 x", "@at 2 9999 x", "@at 2 1000 x", "@at 2 0 x", "@at x y z"] {
            r.line(l);
            r.wait(1.0);
        }
    }
}
