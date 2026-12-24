//! `unmeta` with nothing behind it: the same thing as the desktop app, in the terminal
mod clip;
mod files;
mod grid;
mod logo;
mod show;
mod term;
mod work;

use crate::{adb, code, progress::{Run, State}};
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use grid::{Color, Depth};
use std::path::{Path, PathBuf};
use std::sync::{atomic::{AtomicBool, Ordering::Relaxed}, mpsc, Arc};
use std::time::{Duration, Instant};

/// colors that aren't the same on a light background
#[derive(Clone, Copy)]
pub struct Theme {
    /// text that isn't important, and what's barely there
    dim: Color,
    low: Color,
    /// what's behind something that got picked
    pick: Color,
    accent: Color,
    good: Color,
    red: Color,
    /// words in code: comments, strings, numbers, words that mean something
    code: [Color; 4],
    dark: bool,
}

impl Theme {
    pub const fn new(dark: bool) -> Theme {
        use Color::Rgb;
        if dark {
            Theme { dim: Rgb(138, 143, 152), low: Rgb(78, 82, 90), pick: Rgb(28, 44, 70), accent: Rgb(95, 175, 255), good: Rgb(94, 215, 245), red: Rgb(255, 95, 95),
                code: [Rgb(118, 124, 134), Rgb(152, 205, 140), Rgb(235, 180, 110), Rgb(110, 180, 255)], dark }
        } else {
            Theme { dim: Rgb(100, 105, 114), low: Rgb(178, 183, 191), pick: Rgb(214, 230, 252), accent: Rgb(0, 95, 215), good: Rgb(0, 125, 165), red: Rgb(200, 30, 30),
                code: [Rgb(120, 125, 134), Rgb(30, 120, 50), Rgb(160, 85, 0), Rgb(0, 85, 200)], dark }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum Page {
    #[default]
    Home,
    Phone,
    App,
    Work,
    Done,
}

/// what happens when you pick something
#[derive(Clone, Debug, PartialEq, Default)]
enum Go {
    #[default]
    Nothing,
    Files(Vec<PathBuf>),
    /// goes on typing from there
    Type(String),
    Phones,
    Phone(adb::Phone),
    Join(String),
    App(String),
    Version(String),
    /// can't be picked, and why
    Say(String),
}

/// a line in a list you can pick from
#[derive(Clone, Debug, PartialEq, Default)]
struct Pick {
    name: String,
    /// "opened before", "in this folder"
    from: &'static str,
    /// where it is, how big, how long ago
    about: String,
    size: String,
    when: String,
    go: Go,
}

/// a line in the list of what came out
#[derive(Clone, Debug, PartialEq)]
struct Row {
    deep: usize,
    name: String,
    path: PathBuf,
    /// Some = a folder, and if it's open
    open: Option<bool>,
    /// it was locked
    got: bool,
    size: u64,
}

/// what's in a file
#[derive(Clone, Debug, Default)]
struct Preview {
    name: String,
    lines: Vec<String>,
    /// not text, so these are its bytes
    raw: bool,
    /// the first line that's on the screen
    at: usize,
    about: String,
}

/// what a click on something does
#[derive(Clone, Copy, Debug, PartialEq)]
enum Act {
    /// the same as that key
    Press(KeyCode),
    Row(usize),
    Switch(usize),
    Poke,
}

const MINUTES: [u64; 3] = [3, 10, 30];
/// the switches, and the three things under them
const LIMIT: usize = 4;
const OUT: usize = 5;
const GO: usize = 6;

#[derive(Clone, Default)]
struct Settings {
    /// readable, source, assets, smali
    on: [bool; 4],
    limit: usize,
}

/// what the helpers found out
enum News {
    Apps(Vec<Pick>),
    Phones(Result<(adb::Adb, Vec<adb::Phone>, Vec<(String, String)>), String>),
    PhoneApps(String, Result<Vec<String>, String>),
    Joined(Result<String, String>),
    Copying(u64, u64),
    Copied(Result<Vec<PathBuf>, String>),
    Weight(PathBuf, u64),
}

#[derive(Default)]
struct Phones {
    adb: Option<adb::Adb>,
    all: Vec<adb::Phone>,
    near: Vec<(String, String)>,
    known: Vec<adb::Known>,
    /// None = still asking
    asked: Option<Result<(), String>>,
    on: Option<adb::Phone>,
    apps: Option<Result<Vec<String>, String>>,
    /// which app, bytes so far, all of them (0 = nobody knows)
    copying: Option<(String, u64, u64)>,
    joining: bool,
    /// true = whoever's working for this page can stop
    stop: Arc<AtomicBool>,
}

struct App {
    t: Theme,
    depth: Depth,
    /// goes up 30 times a second while something moves
    frame: u64,
    /// the frame this page came up. everything on it is scrambled for a moment
    came: u64,
    /// nobody's looking, so nothing moves
    still: bool,
    bytes: logo::Bytes,
    page: Page,
    /// the other look for the first page
    split: bool,
    input: String,
    /// what's in the list right now, and where that came from
    picks: Vec<Pick>,
    found: Option<Vec<Pick>>,
    recent: Vec<Vec<PathBuf>>,
    at: usize,
    phones: Phones,
    // the app
    files: Vec<PathBuf>,
    looked: Run,
    set: Settings,
    row: usize,
    out: String,
    // working on it
    work: Option<work::Work>,
    flags: Vec<String>,
    run: Run,
    since: Instant,
    secs: u64,
    log: Vec<String>,
    log_open: bool,
    /// how many lines up from the end
    log_up: usize,
    // what came out
    rows: Vec<Row>,
    row_at: usize,
    preview: Preview,
    in_preview: bool,
    folder: u64,
    /// something it just did, like copying, and when
    note: String,
    noted: u64,
    /// esc once already
    sure: bool,
    /// folders of ours with apps from phones in them
    temps: Vec<PathBuf>,
    memory: Option<PathBuf>,
    news: (mpsc::Sender<News>, mpsc::Receiver<News>),
    /// what's under the mouse: x, y, w, h
    zones: Vec<(usize, usize, usize, usize, Act)>,
    /// where the right half starts, for the wheel
    half: usize,
}

impl App {
    fn new(t: Theme) -> App {
        App {
            t, depth: Depth::True, frame: 0, came: 0, still: false, bytes: Default::default(), page: Page::Home, split: false, input: String::new(), picks: vec![], found: None, recent: vec![], at: 0, phones: Default::default(),
            files: vec![], looked: Run::default(), set: Default::default(), row: GO, out: String::new(), work: None, flags: vec![], run: Run::default(), since: Instant::now(), secs: 0, log: vec![], log_open: false, log_up: 0,
            rows: vec![], row_at: 0, preview: Default::default(), in_preview: false, folder: 0, note: String::new(), noted: 0, sure: false, temps: vec![], memory: None, news: mpsc::channel(), zones: vec![], half: usize::MAX,
        }
    }

    fn name(&self) -> String {
        self.files.first().and_then(|f| f.file_name()).map_or("app".into(), |n| n.to_string_lossy().into_owned())
    }

    /// just the two files out of a unity game, without the game around them
    fn loose(&self) -> bool {
        self.files.iter().any(|f| f.extension().is_some_and(|e| e == "so"))
    }

    fn say(&mut self, s: impl Into<String>) {
        (self.note, self.noted) = (s.into(), self.frame);
    }

    fn turn_to(&mut self, p: Page) {
        (self.page, self.came, self.at, self.sure) = (p, self.frame, 0, false);
        self.input.clear();
        self.note.clear();
        self.refresh();
    }

    /// something in the background, that says how it went
    fn ask(&self, f: impl FnOnce(&mpsc::Sender<News>) + Send + 'static) {
        let to = self.news.0.clone();
        std::thread::spawn(move || f(&to));
    }

    fn home(&mut self) {
        self.phones.stop.store(true, Relaxed);
        self.work = None;
        self.temps.drain(..).for_each(|t| drop(std::fs::remove_dir_all(t)));
        self.bytes.red = false;
        self.turn_to(Page::Home);
        let recent = self.recent.clone();
        self.ask(move |to| drop(to.send(News::Apps(files::found(&recent)))));
    }

    /// the list for what's typed right now
    fn refresh(&mut self) {
        let typed = self.input.trim().to_lowercase();
        let has = |p: &Pick| p.name.to_lowercase().contains(&typed);
        self.picks = match self.page {
            Page::Home if files::is_path(self.input.trim()) => files::typed(self.input.trim_start()),
            Page::Home => {
                let phone = Pick { name: "from a phone".into(), from: "somewhere else", when: "usb or wifi".into(), go: Go::Phones, ..Default::default() };
                self.found.iter().flatten().cloned().chain([phone]).filter(has).collect()
            }
            Page::Phone => self.phones.list().into_iter().filter(|p| self.phones.on.is_none() || has(p)).collect(),
            Page::Done if self.run.state(true) == State::Which => self.run.which.iter().map(|v| Pick { name: format!("v{v}"), go: Go::Version(v.clone()), ..Default::default() }).collect(),
            _ => vec![],
        };
        self.at = self.at.min(self.picks.len().saturating_sub(1));
    }

    fn pick(&mut self, go: Go) {
        match go {
            Go::Nothing => {}
            Go::Say(s) => self.say(s),
            Go::Files(f) => self.open(f),
            Go::Type(s) => {
                (self.input, self.at) = (s, 0);
                self.refresh();
            }
            Go::Phones => {
                self.phones = Phones { known: adb::known(), adb: self.phones.adb.take(), ..Default::default() };
                self.turn_to(Page::Phone);
                self.watch();
            }
            Go::Phone(p) => {
                let Some(adb) = self.phones.adb.clone() else { return };
                (self.phones.on, self.phones.apps) = (Some(p.clone()), None);
                self.turn_to(Page::Phone);
                self.ask(move |to| {
                    let apps = adb.apps(&p.serial);
                    if apps.is_ok() {
                        adb.remember(&p);
                    }
                    let _ = to.send(News::PhoneApps(p.serial, apps));
                });
            }
            Go::Join(what) => {
                let Some(adb) = self.phones.adb.clone().filter(|_| !self.phones.joining) else { return };
                self.phones.joining = true;
                self.say("connecting");
                self.ask(move |to| {
                    let mut w = what.split_whitespace();
                    let (at, code) = (w.next().unwrap_or("").to_string(), w.collect::<String>());
                    let r = if code.is_empty() { adb.connect(&at).map(|_| "connected".into()) } else {
                        adb.pair(&at, &code).map(|a| if a.is_some() { "paired and connected".into() } else { "paired. now put in the other address, the one on the wireless debugging page itself".into() })
                    };
                    let _ = to.send(News::Joined(r));
                });
            }
            Go::App(app) => {
                let (Some(adb), Some(on), None) = (self.phones.adb.clone(), self.phones.on.clone(), &self.phones.copying) else { return };
                self.phones.copying = Some((app.clone(), 0, 0));
                static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
                let to_dir = std::env::temp_dir().join(format!("unmeta-tui-{}-{}", std::process::id(), N.fetch_add(1, Relaxed)));
                self.temps.push(to_dir.clone());
                let stop = Arc::new(AtomicBool::new(false));
                self.phones.stop.store(true, Relaxed);
                self.phones.stop = stop.clone();
                self.ask(move |to| {
                    let r = adb.pull(&on.serial, &app, &to_dir, &mut |now, all| to.send(News::Copying(now, all)).is_ok() && !stop.load(Relaxed));
                    let _ = to.send(News::Copied(r));
                });
            }
            Go::Version(v) => self.start(Some(v)),
        }
    }

    /// keeps looking which phones are there while that page is open
    fn watch(&mut self) {
        let (stop, had) = (self.phones.stop.clone(), self.phones.adb.clone());
        self.ask(move |to| {
            let mut adb = had;
            while !stop.load(Relaxed) {
                let r = match adb.take() { Some(a) => Ok(a), None => adb::Adb::find() }.and_then(|a| {
                    let all = a.phones()?;
                    let near = a.near();
                    adb = Some(a.clone());
                    Ok((a, all, near))
                });
                if to.send(News::Phones(r)).is_err() {
                    return;
                }
                for _ in 0..20 {
                    if !stop.load(Relaxed) {
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
            }
        });
    }

    fn open(&mut self, f: Vec<PathBuf>) {
        self.phones.stop.store(true, Relaxed);
        self.files = f;
        let pulled = self.files.iter().any(|f| self.temps.iter().any(|t| f.starts_with(t)));
        if !pulled {
            self.recent.retain(|r| *r != self.files);
            self.recent.insert(0, self.files.clone());
            self.recent.truncate(12);
            self.save_settings();
        }
        (self.log, self.log_up, self.looked) = (vec![], 0, Run::default());
        self.row = GO;
        self.name_it();
        self.turn_to(Page::App);
        // the loose files have nothing to look into
        self.work = (!self.loose()).then(|| work::Work::start(self.names().chain(["--look".into()]).collect(), None, self.hide()));
    }

    /// a new name for what comes out
    fn name_it(&mut self) {
        self.out = files::short(&files::free(&files::place(), &files::stem(&self.files), if self.loose() { ".dat" } else { "" }));
    }

    fn names(&self) -> impl Iterator<Item = String> + use<> {
        // one that starts with - would look like a switch
        self.files.iter().map(|f| std::path::absolute(f).unwrap_or(f.clone()).to_string_lossy().into_owned()).collect::<Vec<_>>().into_iter()
    }

    /// what shouldn't be in a log somebody sends around
    fn hide(&self) -> Vec<(String, String)> {
        let sep = std::path::MAIN_SEPARATOR;
        let temps = self.temps.iter().map(|t| (format!("{}{sep}", t.display()), String::new()));
        temps.chain(files::user().filter(|u| u.parent().is_some()).map(|u| (format!("{}{sep}", u.display()), format!("~{sep}")))).collect()
    }

    fn save_settings(&self) {
        if let Some(m) = &self.memory {
            files::remember(m, &self.recent, &self.set);
        }
    }

    fn start(&mut self, version: Option<String>) {
        if self.looked.ok != Some(true) && !self.loose() {
            return self.say(if self.looked.ok.is_none() { "still looking inside" } else { "there's nothing in it to open" });
        }
        let out = files::long(self.out.trim());
        let out = std::path::absolute(&out).unwrap_or(out);
        if self.out.trim().is_empty() || out.file_name().is_none() {
            return self.say("it needs a name to save it under");
        }
        // it checks that again itself, but in here there's still time to fix it. and nothing there now = the half finished one is ours
        self.work = None;
        let part = match code::Folder::free(&out) {
            Ok(p) => p,
            Err(e) => return self.say(e),
        };
        self.out = files::short(&out);
        let mut flags = vec!["-v".to_string(), "-t".into(), MINUTES[self.set.limit].to_string()];
        if code::is_folder(&out) && !self.loose() {
            flags.extend(["--readable", "--source", "--assets", "--smali"].iter().zip(self.set.on).filter(|f| f.1).map(|f| f.0.to_string()));
        }
        flags.extend(version.into_iter().flat_map(|v| ["-m".into(), v]));
        self.save_settings();
        let args = self.names().chain([out.to_string_lossy().into_owned()]).chain(flags.iter().cloned()).collect();
        self.work = Some(work::Work::start(args, Some(part), self.hide()));
        (self.flags, self.run, self.log, self.log_up, self.since, self.secs) = (flags, Run::default(), vec![], 0, Instant::now(), 0);
        self.bytes.red = false;
        self.turn_to(Page::Work);
    }

    fn out_path(&self) -> PathBuf {
        files::long(&self.out)
    }

    /// it ended, one way or the other
    fn finished(&mut self) {
        let state = self.run.state(true);
        let out = self.out_path();
        self.work = None;
        (self.row_at, self.in_preview, self.folder, self.preview) = (0, false, 0, Preview::default());
        self.log_open = state == State::Failed;
        self.bytes.red = state == State::Failed;
        self.rows = if state != State::Done { vec![] } else if out.is_dir() { files::rows(&out, &out, 0, &self.run.got) } else {
            vec![Row { deep: 0, name: out.file_name().unwrap_or_default().to_string_lossy().into_owned(), path: out.clone(), open: None, got: true, size: files::real(&out).map_or(0, |m| m.len()) }]
        };
        self.turn_to(Page::Done);
        self.bytes.ring(usize::MAX, 0);
        self.go_to_first(&out);
        self.show_file();
        self.ask(move |to| {
            let n = files::weigh(&out, &|| true);
            let _ = to.send(News::Weight(out, n));
        });
    }

    /// what got unlocked is why they're here, so that's what's open first
    fn go_to_first(&mut self, out: &Path) {
        let Some(name) = self.run.got.first() else { return };
        let want = out.join(if name.starts_with("global-metadata.dat v") { "assets/bin/Data/Managed/Metadata/global-metadata.dat" } else { name });
        while let Some(i) = self.rows.iter().position(|r| r.open == Some(false) && want.starts_with(&r.path)) {
            self.row_at = i;
            self.fold(Some(true));
        }
        self.row_at = self.rows.iter().position(|r| r.got).unwrap_or(0);
    }

    fn show_file(&mut self) {
        self.preview = self.rows.get(self.row_at).filter(|r| r.open.is_none()).map_or(Preview::default(), |r| files::preview(&r.path));
    }

    /// opens or closes a folder in the list
    fn fold(&mut self, want: Option<bool>) {
        let Some(r) = self.rows.get(self.row_at) else { return };
        let (deep, path, Some(open)) = (r.deep, r.path.clone(), r.open) else { return };
        if want == Some(open) {
            return;
        }
        self.rows[self.row_at].open = Some(!open);
        let from = self.row_at + 1;
        if open {
            let n = self.rows[from..].iter().take_while(|r| r.deep > deep).count();
            self.rows.drain(from..from + n);
        } else {
            let more = files::rows(&path, &self.out_path(), deep + 1, &self.run.got);
            self.rows.splice(from..from, more);
        }
    }

    fn log_text(&self) -> String {
        // first what we'd have to ask for anyway
        let mut s = format!("unmeta {} on {} {}, {}\n", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH, if self.flags.is_empty() { "only looked".into() } else { self.flags.join(" ") });
        self.log.iter().for_each(|l| s += &(grid::clean(l) + "\n"));
        s
    }

    fn copy_log(&mut self) {
        let n = self.log.len();
        self.say(match clip::copy(&self.log_text()) {
            clip::Copied::Yes => format!("copied all {n} lines"),
            clip::Copied::Maybe => format!("asked the terminal to copy all {n} lines. nothing there when you paste? s saves it to a file"),
            clip::Copied::TooLong => "that's too long to copy from here, s saves it to a file".into(),
        });
    }

    fn save_log(&mut self) {
        let to = files::free(&files::place(), &format!("{}-log", files::stem(&self.files)), ".txt");
        let r = std::fs::OpenOptions::new().write(true).create_new(true).open(&to).and_then(|mut f| std::io::Write::write_all(&mut f, self.log_text().as_bytes()));
        self.say(match r {
            Ok(()) => format!("saved {}", files::short(&to)),
            Err(e) => format!("couldn't save it: {e}"),
        });
    }

    fn open_folder(&mut self) {
        let out = self.out_path();
        let dir = if out.is_dir() { out } else { out.parent().map_or(out.clone(), Path::to_path_buf) };
        let cmd = if cfg!(target_os = "macos") { "open" } else if cfg!(windows) { "explorer" } else { "xdg-open" };
        let nobody = cfg!(all(unix, not(target_os = "macos"))) && std::env::var_os("DISPLAY").is_none() && std::env::var_os("WAYLAND_DISPLAY").is_none();
        let null = std::process::Stdio::null;
        let mut c = std::process::Command::new(cmd);
        match if nobody { None } else { c.arg(&dir).stdin(null()).stdout(null()).stderr(null()).spawn().ok() } {
            Some(mut p) => {
                std::thread::spawn(move || p.wait());
                self.say("opened it");
            }
            None => self.say(format!("it's in {}", files::short(&dir))),
        }
    }

    /// what the helpers and the engine said since the last time. true = something's new
    fn news(&mut self) -> bool {
        let mut new = false;
        while let Ok(n) = self.news.1.try_recv() {
            new = true;
            match n {
                News::Apps(a) => self.found = Some(a),
                News::Phones(r) => {
                    let p = &mut self.phones;
                    p.asked = Some(match r {
                        Ok((adb, all, near)) => {
                            (p.adb, p.all, p.near) = (Some(adb), all, near);
                            Ok(())
                        }
                        Err(e) => Err(e),
                    });
                }
                News::PhoneApps(on, a) => {
                    if self.phones.on.as_ref().is_some_and(|p| p.serial == on) {
                        self.phones.apps = Some(a);
                    }
                }
                News::Joined(r) => {
                    self.phones.joining = false;
                    if r.is_ok() {
                        self.input.clear();
                    }
                    self.say(r.unwrap_or_else(|e| e));
                }
                News::Copying(a, b) => {
                    if let Some(c) = &mut self.phones.copying {
                        (c.1, c.2) = (a, b);
                    }
                }
                News::Copied(r) => {
                    self.phones.copying = None;
                    match r {
                        Ok(f) if self.page == Page::Phone => self.open(f),
                        Ok(_) => {}
                        Err(e) => self.say(e),
                    }
                }
                News::Weight(p, n) => {
                    if p == self.out_path() {
                        self.folder = n;
                    }
                }
            }
            if matches!(self.page, Page::Home | Page::Phone) {
                self.refresh();
            }
        }
        if let Some(w) = &mut self.work {
            let (run, lines) = w.now();
            new |= !lines.is_empty() || run.ok.is_some();
            // scrolled up? then it stays where it is
            if self.log_up > 0 {
                self.log_up += lines.len();
            }
            work::keep(&mut self.log, lines);
            if self.page == Page::Work {
                self.secs = self.since.elapsed().as_secs();
                self.run = run;
                if self.run.ok.is_some() {
                    self.finished();
                }
            } else {
                self.looked = run;
                if self.looked.ok.is_some() {
                    self.work = None;
                }
            }
        }
        if !self.note.is_empty() && self.frame > self.noted + 240 {
            self.note.clear();
            self.sure = false;
        }
        new
    }

    /// up and down, in whatever's in front
    fn move_by(&mut self, n: isize) {
        let go = |at: usize, len: usize| at.saturating_add_signed(n).min(len.saturating_sub(1));
        match self.page {
            Page::App => self.row = if self.loose() { go(self.row.max(LIMIT), GO + 1).max(LIMIT) } else { go(self.row, GO + 1) },
            Page::Work => self.scroll(n),
            Page::Done if self.log_open => self.scroll(n),
            Page::Done if self.in_preview => self.preview.at = go(self.preview.at, self.preview.lines.len()),
            Page::Done if self.picks.is_empty() => {
                let at = go(self.row_at, self.rows.len());
                if at != self.row_at {
                    self.row_at = at;
                    self.show_file();
                }
            }
            _ => self.at = go(self.at, self.picks.len()),
        }
    }

    fn scroll(&mut self, n: isize) {
        self.log_up = self.log_up.saturating_add_signed(-n).min(self.log.len().saturating_sub(1));
    }

    fn switch(&mut self, by: usize) {
        match self.row {
            i @ 0..LIMIT => self.set.on[i] = !self.set.on[i],
            LIMIT => self.set.limit = (self.set.limit + by) % MINUTES.len(),
            _ => {}
        }
    }

    /// Some = we're done here, and what to say to the shell
    fn key(&mut self, k: KeyEvent) -> Option<i32> {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        if ctrl && k.code == KeyCode::Char('c') {
            return Some(130);
        }
        let was_sure = std::mem::take(&mut self.sure);
        let typing = matches!(self.page, Page::Home | Page::Phone) || self.page == Page::App && self.row == OUT;
        match k.code {
            KeyCode::Up => self.move_by(-1),
            KeyCode::Down => self.move_by(1),
            KeyCode::PageUp => self.move_by(-15),
            KeyCode::PageDown => self.move_by(15),
            KeyCode::Home => self.move_by(isize::MIN + 1),
            KeyCode::End => self.move_by(isize::MAX),
            // emacs keys, every shell has them
            KeyCode::Char('u') if ctrl && typing => self.edit(|s| s.clear()),
            KeyCode::Char('w') if ctrl && typing => self.edit(|s| s.truncate(s.trim_end_matches(['/', ' ']).rfind(['/', ' ']).map_or(0, |i| i + 1))),
            KeyCode::Char(_) if ctrl || k.modifiers.contains(KeyModifiers::ALT) && !cfg!(windows) => {}
            KeyCode::Backspace if typing => self.edit(|s| { s.pop(); }),
            KeyCode::Char(c) if typing => self.edit(|s| s.push(c)),
            _ => return match self.page {
                Page::Home => self.home_key(k.code),
                Page::Phone => { self.phone_key(k.code); None }
                Page::App => { self.app_key(k.code); None }
                Page::Work => { self.work_key(k.code, was_sure); None }
                Page::Done => self.done_key(k.code),
            },
        }
        None
    }

    fn edit(&mut self, f: impl FnOnce(&mut String)) {
        if self.page == Page::App {
            return f(&mut self.out);
        }
        f(&mut self.input);
        self.input.truncate((0..=4096.min(self.input.len())).rev().find(|i| self.input.is_char_boundary(*i)).unwrap_or(0));
        self.at = 0;
        self.refresh();
    }

    fn home_key(&mut self, k: KeyCode) -> Option<i32> {
        match k {
            KeyCode::Esc if self.input.is_empty() => return Some(0),
            KeyCode::Esc => self.edit(|s| s.clear()),
            KeyCode::Tab => {
                if let Some(s) = files::finish(&self.input, &self.picks).filter(|_| files::is_path(self.input.trim())) {
                    self.edit(|i| *i = s);
                }
            }
            KeyCode::Enter => {
                let f = files::dropped(&self.input, &|p| p.is_file());
                if files::is_path(self.input.trim()) && !f.is_empty() && f.iter().all(|f| f.is_file()) {
                    self.take(f);
                } else if let Some(p) = self.picks.get(self.at) {
                    self.pick(p.go.clone());
                } else {
                    self.say("there's nothing called that");
                }
            }
            _ => {}
        }
        None
    }

    /// files somebody dropped or typed
    fn take(&mut self, f: Vec<PathBuf>) {
        let f: Vec<_> = f.into_iter().map(|p| std::path::absolute(&p).unwrap_or(p)).collect();
        let so = f.iter().filter(|p| p.extension().is_some_and(|e| e == "so")).count();
        if so > 0 && so == f.len() {
            return self.say("that also needs the global-metadata.dat, drop both at once");
        }
        self.open(f);
    }

    fn phone_key(&mut self, k: KeyCode) {
        match k {
            KeyCode::Esc if !self.input.is_empty() => self.edit(|s| s.clear()),
            KeyCode::Esc if self.phones.copying.is_some() => self.phones.stop.store(true, Relaxed),
            KeyCode::Esc if self.phones.on.is_some() => self.pick(Go::Phones),
            KeyCode::Esc => self.home(),
            KeyCode::Enter if self.phones.on.is_none() && !self.input.trim().is_empty() => self.pick(Go::Join(self.input.trim().into())),
            KeyCode::Enter => {
                if let Some(p) = self.picks.get(self.at) {
                    self.pick(p.go.clone());
                }
            }
            _ => {}
        }
    }

    fn app_key(&mut self, k: KeyCode) {
        match k {
            KeyCode::Esc => self.home(),
            KeyCode::Enter => self.start(None),
            KeyCode::Char(' ') | KeyCode::Right => self.switch(1),
            KeyCode::Left => self.switch(MINUTES.len() - 1),
            _ => {}
        }
    }

    fn log_key(&mut self, k: KeyCode) {
        match k {
            KeyCode::Char('l') => (self.log_open, self.log_up) = (!self.log_open, 0),
            KeyCode::Char('c') => self.copy_log(),
            KeyCode::Char('s') => self.save_log(),
            _ => {}
        }
    }

    fn work_key(&mut self, k: KeyCode, sure: bool) {
        match k {
            KeyCode::Esc if sure => {
                self.work = None;
                self.home();
                self.say("stopped. nothing got saved");
            }
            KeyCode::Esc => {
                self.say("esc again stops it");
                self.sure = true;
            }
            _ => self.log_key(k),
        }
    }

    fn done_key(&mut self, k: KeyCode) -> Option<i32> {
        match k {
            KeyCode::Char('q') => return Some(0),
            KeyCode::Char('n') | KeyCode::Esc => self.home(),
            KeyCode::Char('o') if self.run.state(true) == State::Done => self.open_folder(),
            // back to the switches, with another try
            KeyCode::Char('r') if self.run.state(true) != State::Done => {
                self.bytes.red = false;
                self.name_it();
                self.turn_to(Page::App);
            }
            KeyCode::Enter if !self.picks.is_empty() => {
                self.name_it();
                self.pick(self.picks[self.at].go.clone());
            }
            KeyCode::Tab => self.in_preview = !self.in_preview && !self.preview.lines.is_empty(),
            KeyCode::Left if self.in_preview => self.in_preview = false,
            KeyCode::Enter | KeyCode::Right | KeyCode::Char(' ') => match self.rows.get(self.row_at).map(|r| r.open.is_some()) {
                Some(true) => self.fold((k == KeyCode::Right).then_some(true)),
                Some(false) => self.in_preview = !self.preview.lines.is_empty(),
                None => {}
            },
            KeyCode::Left => {
                // closes this one, or goes to the one it's in
                let r = self.rows.get(self.row_at)?;
                if r.open == Some(true) {
                    self.fold(Some(false));
                } else if let Some(i) = self.rows[..self.row_at].iter().rposition(|x| x.deep < r.deep) {
                    self.row_at = i;
                    self.show_file();
                }
            }
            _ => self.log_key(k),
        }
        None
    }

    fn mouse(&mut self, m: MouseEvent) -> Option<i32> {
        let (x, y) = (m.column as usize, m.row as usize);
        match m.kind {
            MouseEventKind::Moved => self.bytes.touch(x, y),
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                let n = if m.kind == MouseEventKind::ScrollUp { -3 } else { 3 };
                // over the file it scrolls that, wherever the keys go
                let was = self.in_preview;
                self.in_preview = self.page == Page::Done && x >= self.half;
                self.move_by(if self.page == Page::Work || self.in_preview || self.log_open { n } else { n.signum() });
                self.in_preview = was;
            }
            MouseEventKind::Down(MouseButton::Left) => {
                let hit = self.zones.iter().find(|z| (z.0..z.0 + z.2).contains(&x) && (z.1..z.1 + z.3).contains(&y)).map(|z| z.4);
                match hit {
                    Some(Act::Press(k)) => return self.key(KeyEvent::new(k, KeyModifiers::NONE)),
                    Some(Act::Row(i)) if self.page == Page::Done && self.picks.is_empty() => {
                        (self.row_at, self.in_preview) = (i, false);
                        self.show_file();
                        self.fold(None);
                    }
                    Some(Act::Row(i)) => {
                        self.at = i;
                        if let Some(p) = self.picks.get(i) {
                            self.pick(p.go.clone());
                        }
                    }
                    Some(Act::Switch(GO)) => self.start(None),
                    Some(Act::Switch(i)) => {
                        self.row = i;
                        self.switch(1);
                    }
                    Some(Act::Poke) | None => self.bytes.ring(x, y),
                }
            }
            _ => {}
        }
        None
    }

    fn event(&mut self, e: Event) -> Option<i32> {
        match e {
            Event::Key(k) if k.kind != KeyEventKind::Release => return self.key(k),
            Event::Mouse(m) => return self.mouse(m),
            Event::Paste(s) => {
                let f = files::dropped(&s, &|p| p.is_file());
                let all = !f.is_empty() && f.iter().all(|f| f.is_file());
                // a file dropped on any page that isn't busy opens it
                if all && !matches!(self.page, Page::Work | Page::Phone) {
                    self.work = None;
                    self.bytes.red = false;
                    self.take(f);
                } else if matches!(self.page, Page::Home | Page::Phone) || self.page == Page::App && self.row == OUT {
                    self.edit(|i| i.push_str(&s.replace(['\n', '\r'], " ")));
                }
            }
            _ => {}
        }
        None
    }

    fn run(&mut self, term: &mut term::Term) -> std::io::Result<i32> {
        const GAP: Duration = Duration::from_millis(33);
        let begin = Instant::now();
        let (mut next, mut touched, mut new) = (begin, begin, true);
        loop {
            let now = Instant::now();
            // it's working, so it shows that. otherwise it stops moving when nobody's there
            let busy = self.work.is_some() || self.phones.copying.is_some();
            self.still = !busy && !self.bytes.busy() && now - touched > Duration::from_secs(20);
            let wait = if new || !self.still { next.saturating_duration_since(now) } else { Duration::from_millis(250) };
            if event::poll(wait)? {
                (touched, new) = (Instant::now(), true);
                while event::poll(Duration::ZERO)? {
                    let e = event::read()?;
                    #[cfg(unix)]
                    if matches!(e, Event::Key(k) if k.code == KeyCode::Char('z') && k.modifiers.contains(KeyModifiers::CONTROL)) {
                        term.pause()?;
                        continue;
                    }
                    if let Some(code) = self.event(e) {
                        return Ok(code);
                    }
                    // a mouse that never stops still leaves time to draw
                    if Instant::now() > next + GAP {
                        break;
                    }
                }
            }
            match term::signal() {
                0 => {}
                #[cfg(unix)]
                libc::SIGTSTP => term.pause()?,
                n => return Ok(128 + n),
            }
            new |= self.news();
            #[cfg(debug_assertions)]
            if std::env::var_os("UNMETA_FALL").is_some_and(|_| self.frame > 5) {
                panic!("fell over, as asked"); // for tests/tui.py
            }
            if Instant::now() >= next && (new || !self.still) {
                let (w, h) = crossterm::terminal::size()?;
                if !self.still {
                    self.frame = begin.elapsed().as_millis() as u64 / 33;
                }
                term.show(self.frame(w.min(1000) as usize, h.min(500) as usize))?;
                // a bit slower when it's only the squares, the work needs that cpu more
                next = Instant::now() + if busy && touched.elapsed() > Duration::from_secs(5) { GAP * 3 / 2 } else { GAP };
                new = false;
            }
        }
    }
}

impl Phones {
    fn list(&self) -> Vec<Pick> {
        if self.on.is_some() {
            return self.apps.iter().flatten().flatten().map(|a| Pick { name: a.clone(), go: Go::App(a.clone()), ..Default::default() }).collect();
        }
        let mut out: Vec<Pick> = self.all.iter().map(|p| {
            let go = p.wait.as_ref().map_or(Go::Phone(p.clone()), |w| Go::Say(w.clone()));
            Pick { name: p.name.clone(), from: "here now", about: p.serial.clone(), when: if p.wait.is_some() { "not ready".into() } else { "ready".into() }, go, ..Default::default() }
        }).collect();
        for (id, at) in &self.near {
            if !self.all.iter().any(|p| p.serial == *at || p.serial.contains(id.as_str())) {
                let name = self.known.iter().find(|k| k.id == *id).map_or(id.clone(), |k| k.name.clone());
                out.push(Pick { name, from: "on this wifi", about: at.clone(), when: "connect".into(), go: Go::Join(at.clone()), ..Default::default() });
            }
        }
        for k in &self.known {
            if !self.all.iter().any(|p| k.is(p)) && !self.near.iter().any(|n| n.0 == k.id) {
                let go = k.at.as_ref().map_or(Go::Say("plug it in, or turn on wireless debugging on it".into()), |a| Go::Join(a.clone()));
                out.push(Pick { name: k.name.clone(), from: "was here before", about: k.at.clone().unwrap_or_default(), when: if k.at.is_some() { "try again".into() } else { "not here".into() }, go, ..Default::default() });
            }
        }
        out
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.work = None;
        self.phones.stop.store(true, Relaxed);
        // give it a moment to stop copying, or it goes on into a folder that's gone
        let until = Instant::now() + Duration::from_secs(2);
        while self.phones.copying.is_some() {
            match self.news.1.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(News::Copied(_)) | Err(_) => self.phones.copying = None,
                Ok(_) => {}
            }
        }
        self.temps.iter().for_each(|t| drop(std::fs::remove_dir_all(t)));
    }
}

/// can we have the whole terminal?
pub fn fits() -> bool {
    use std::io::IsTerminal;
    std::io::stdin().is_terminal() && std::io::stdout().is_terminal() && std::env::var_os("TERM").is_none_or(|t| t != "dumb")
}

/// gives back what to exit with
pub fn run() -> i32 {
    let (mut term, dark) = match term::Term::new() {
        Ok(t) => t,
        Err(e) => {
            eprintln!("error: can't draw in this terminal: {e}");
            return 1;
        }
    };
    let mut app = App::new(Theme::new(dark));
    app.depth = term.depth;
    app.split = std::env::var("UNMETA_TUI").is_ok_and(|v| v == "b");
    app.memory = files::memory();
    if let Some(m) = &app.memory {
        (app.recent, app.set) = files::remembered(m);
    }
    std::thread::spawn(|| files::tidy(&std::env::temp_dir()));
    app.home();
    let r = app.run(&mut term);
    // first the terminal, stopping everything can take a moment
    drop(term);
    drop(app);
    r.unwrap_or_else(|e| {
        eprintln!("error: lost the terminal: {e}");
        1
    })
}
