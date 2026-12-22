//! runs the engine in its own process and keeps track of what it says
use eframe::egui;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

/// start ourselves with this first and we're the command line tool
pub const FLAG: &str = "--engine";

#[derive(Clone, Default)]
pub struct Run {
    pub log: String,
    made: String,
    error: Option<String>,
    /// (kind of file, how many)
    pub locked: Vec<(String, usize)>,
    pub got: Vec<String>,
    pub left: usize,
    /// how many ended up in the folder
    pub files: usize,
    /// the steps it goes through, which one it's on (from 0), how much of that is done, and that in words
    pub steps: Vec<String>,
    pub step: usize,
    pub furthest: usize,
    pub part: f32,
    doing: String,
    pub version: Option<String>,
    pub plain: bool,
    /// what it couldn't do, and what it needs for that
    pub need: Vec<String>,
    /// versions it can't tell apart
    pub which: Vec<String>,
    /// None = still going
    ok: Option<bool>,
}

#[derive(Clone, Copy, PartialEq)]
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
            self.log += l;
            self.log += "\n";
            match l.strip_prefix("error: ") {
                Some(e) => self.error = Some(e.into()),
                None => {}
            }
            return;
        };
        let (what, rest) = l.split_once(' ').unwrap_or((l, ""));
        let (first, second) = rest.split_once(' ').unwrap_or((rest, ""));
        let n = first.parse::<usize>().unwrap_or(0);
        match what {
            "made" => self.made = rest.into(),
            "locked" => self.locked.push((second.into(), n)),
            "stages" => self.steps = rest.split('|').map(|s| s.into()).collect(),
            "at" => {
                let (part, doing) = second.split_once(' ').unwrap_or((second, ""));
                self.step = n.saturating_sub(1);
                self.furthest = self.furthest.max(self.step);
                self.part = part.parse().unwrap_or(0.0) / 1000.0;
                self.doing = doing.into();
            }
            "left" => self.left = n,
            "files" => self.files = n,
            "plain" => self.plain = true,
            "need" => self.need.push(sentence(rest)),
            "which" => self.which = rest.split(' ').map(|s| s.into()).collect(),
            "got" => {
                self.version = second.strip_prefix("global-metadata.dat v").map(|v| v.into());
                self.got.push(second.into());
            }
            _ => {}
        }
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
                n => format!("Step {} of {n}, {}", self.step + 1, self.doing),
            }),
            State::Which => ("Which one is it?", format!("It's decrypted, but it can be metadata v{}. They look the same inside, so pick the one this game's Unity version uses.", self.which.join(" or v"))),
            State::Done => {
                let n = self.got.len();
                let head = match (n, self.left) {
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
                let need: String = self.need.iter().map(|n| format!("{n} ")).collect();
                (head, format!("{unlocked}{left}{need}The folder has {}, {}.", count(self.files, "file"), size(folder)))
            }
            State::Failed => ("Couldn't unlock it", sentence(self.error.as_deref().unwrap_or("it stopped without saying why"))),
        };
        (a.into(), b)
    }
}

/// dropping it stops it
pub struct Engine {
    run: Arc<Mutex<Run>>,
    child: Arc<Mutex<Option<Child>>>,
}

impl Engine {
    pub fn start(args: Vec<String>, hide: String, ctx: egui::Context) -> Engine {
        let run = Arc::new(Mutex::new(Run::default()));
        let mut c = Command::new(std::env::current_exe().unwrap_or("unmeta-app".into()));
        c.arg(FLAG).args(args).arg("--ui").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000); // no black console window
        let child = match c.spawn() {
            Ok(mut p) => {
                let (out, err) = (p.stdout.take(), p.stderr.take());
                let child = Arc::new(Mutex::new(Some(p)));
                let (r, c) = (run.clone(), child.clone());
                std::thread::spawn(move || {
                    let read = |b: Option<Box<dyn std::io::Read + Send>>| {
                        for l in b.into_iter().flat_map(|b| BufReader::new(b).lines().map_while(Result::ok)) {
                            r.lock().unwrap().line(&l.replace(&hide, "it"));
                            ctx.request_repaint();
                        }
                    };
                    read(out.map(|x| Box::new(x) as _));
                    // errors are one or two lines right before it quits, so nothing's waiting on this
                    read(err.map(|x| Box::new(x) as _));
                    let ok = c.lock().unwrap().as_mut().and_then(|p| p.wait().ok()).is_some_and(|s| s.success());
                    r.lock().unwrap().ok = Some(ok);
                    ctx.request_repaint();
                });
                child
            }
            Err(e) => {
                let mut r = run.lock().unwrap();
                r.line(&format!("error: couldn't start the engine: {e}"));
                r.ok = Some(false);
                Arc::default()
            }
        };
        Engine { run, child }
    }

    pub fn now(&self) -> Run {
        self.run.lock().unwrap().clone()
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        // the thread only takes this once the process is done, so it's never held for long
        if let Some(p) = self.child.lock().unwrap().as_mut() {
            let _ = p.kill();
        }
    }
}
