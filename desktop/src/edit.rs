//! changing a file: right in here, or in a code editor that's on this computer.
//! in here it saves by itself. it never writes over something another program changed in the meantime, then it asks
use crate::look::{icon, mix, Look};
use eframe::egui::{self, pos2, vec2, Color32, FontId, Rect, Ui};
use std::ffi::OsString;
use std::fs;
use std::hash::{BuildHasher, Hasher};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// typing in a bigger one gets slow
const MOST: usize = 1 << 19;
const LONGEST: usize = 10_000;
/// how long after the last letter it gets saved
const QUIET: Duration = Duration::from_millis(600);

/// how high a line is, same as when it's only for reading
pub const LINE: f32 = 20.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Editor {
    pub name: &'static str,
    /// a program, or on a mac the .app
    at: PathBuf,
}

/// what it's called, its command, its .app on a mac, and where it goes on windows (a * is any folder)
const EDITORS: [(&str, &[&str], &str, &[&str]); 16] = [
    ("VS Code", &["code", "com.visualstudio.code"], "Visual Studio Code", &["Programs\\Microsoft VS Code\\Code.exe", "Microsoft VS Code\\Code.exe"]),
    ("Cursor", &["cursor"], "Cursor", &["Programs\\cursor\\Cursor.exe"]),
    ("Windsurf", &["windsurf"], "Windsurf", &["Programs\\Windsurf\\Windsurf.exe"]),
    ("VSCodium", &["codium", "com.vscodium.codium"], "VSCodium", &["Programs\\VSCodium\\VSCodium.exe", "VSCodium\\VSCodium.exe"]),
    ("Zed", &["zed", "zeditor", "dev.zed.Zed"], "Zed", &["Programs\\Zed\\Zed.exe"]),
    ("Android Studio", &["studio", "android-studio", "com.google.AndroidStudio"], "Android Studio", &["Android\\Android Studio\\bin\\studio64.exe"]),
    ("IntelliJ IDEA", &["idea", "intellij-idea-ultimate", "com.jetbrains.IntelliJ-IDEA-Ultimate"], "IntelliJ IDEA", &["JetBrains\\IntelliJ IDEA*\\bin\\idea64.exe", "Programs\\IntelliJ IDEA*\\bin\\idea64.exe"]),
    ("IntelliJ IDEA CE", &["intellij-idea-community", "com.jetbrains.IntelliJ-IDEA-Community"], "IntelliJ IDEA CE", &[]),
    ("Rider", &["rider", "com.jetbrains.Rider"], "Rider", &["JetBrains\\JetBrains Rider*\\bin\\rider64.exe", "Programs\\Rider*\\bin\\rider64.exe"]),
    ("WebStorm", &["webstorm", "com.jetbrains.WebStorm"], "WebStorm", &["JetBrains\\WebStorm*\\bin\\webstorm64.exe", "Programs\\WebStorm*\\bin\\webstorm64.exe"]),
    ("PyCharm", &["pycharm", "com.jetbrains.PyCharm-Professional"], "PyCharm", &["JetBrains\\PyCharm*\\bin\\pycharm64.exe", "Programs\\PyCharm*\\bin\\pycharm64.exe"]),
    ("Sublime Text", &["subl", "com.sublimetext.three"], "Sublime Text", &["Sublime Text\\sublime_text.exe", "Sublime Text 3\\sublime_text.exe"]),
    ("Nova", &[], "Nova", &[]),
    ("BBEdit", &[], "BBEdit", &[]),
    ("Kate", &["kate", "org.kde.kate"], "Kate", &["Kate\\bin\\kate.exe"]),
    ("Notepad++", &[], "", &["Notepad++\\notepad++.exe"]),
];

/// every folder where programs could be
fn places() -> Vec<PathBuf> {
    let var = |n: &str| std::env::var_os(n).filter(|v| !v.is_empty()).map(PathBuf::from);
    if cfg!(windows) {
        return ["LOCALAPPDATA", "ProgramFiles", "ProgramFiles(x86)"].iter().filter_map(|n| var(n)).collect();
    }
    let home = var("HOME");
    let from_home = |all: &[&str]| all.iter().filter_map(|p| Some(home.as_ref()?.join(p))).collect::<Vec<_>>();
    if cfg!(target_os = "macos") {
        return [vec!["/Applications".into()], from_home(&["Applications"])].concat();
    }
    let path = std::env::var_os("PATH").map_or(vec![], |p| std::env::split_paths(&p).collect());
    // the last ones are where flatpak, snap and jetbrains' own installer put theirs. a window often gets started with a shorter PATH
    let more = ["/usr/local/bin", "/usr/bin", "/snap/bin", "/var/lib/flatpak/exports/bin"].map(PathBuf::from).to_vec();
    [path, more, from_home(&[".local/bin", ".local/share/flatpak/exports/bin", ".local/share/JetBrains/Toolbox/scripts"])].concat()
}

/// the ones that are on this computer
pub fn known() -> Vec<Editor> {
    find(&places(), if cfg!(windows) { 'w' } else if cfg!(target_os = "macos") { 'm' } else { 'l' })
}

fn find(places: &[PathBuf], system: char) -> Vec<Editor> {
    let there = |names: &[String]| places.iter().filter(|p| p.is_absolute()).flat_map(|p| names.iter().filter_map(move |n| match n.split_once('*') {
        // "JetBrains\Rider 2026.1\bin", newest last
        Some((start, end)) => {
            let (dir, name) = start.rsplit_once(['\\', '/'])?;
            let end = end.trim_start_matches(['\\', '/']);
            let mut all: Vec<PathBuf> = fs::read_dir(join(p, dir)).ok()?.flatten().filter(|f| f.file_name().to_string_lossy().starts_with(name)).map(|f| join(&f.path(), end)).filter(|f| f.is_file()).collect();
            all.sort();
            all.pop()
        }
        None => Some(join(p, n)).filter(|f| if system == 'm' { f.is_dir() } else { runs(f) }),
    })).next();
    EDITORS.iter().filter_map(|(name, cmds, app, win)| {
        let names: Vec<String> = match system {
            'w' => win.iter().map(|s| s.to_string()).collect(),
            'm' if app.is_empty() => vec![],
            'm' => vec![format!("{app}.app")],
            _ => cmds.iter().map(|s| s.to_string()).collect(),
        };
        Some(Editor { name, at: there(&names)? })
    }).collect()
}

fn join(p: &Path, more: &str) -> PathBuf {
    more.split(['\\', '/']).fold(p.into(), |p, x| p.join(x))
}

fn runs(f: &Path) -> bool {
    #[cfg(unix)]
    return fs::metadata(f).is_ok_and(|m| m.is_file() && std::os::unix::fs::PermissionsExt::mode(&m.permissions()) & 0o111 != 0);
    #[cfg(not(unix))]
    f.is_file()
}

impl Editor {
    /// the whole folder on the left, with this file open
    fn args(&self, folder: &Path, file: &Path, mac: bool) -> (PathBuf, Vec<OsString>) {
        let mut a: Vec<OsString> = vec![];
        if mac {
            a.extend(["-a".into(), self.at.clone().into()]);
        }
        if self.name != "Notepad++" {
            a.push(folder.into()); // that one would open every file in there
        }
        a.push(file.into());
        (if mac { "/usr/bin/open".into() } else { self.at.clone() }, a)
    }

    pub fn open(&self, folder: &Path, file: &Path) -> Result<(), String> {
        let (cmd, args) = self.args(folder, file, cfg!(target_os = "macos"));
        let mut c = Command::new(cmd).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| format!("Couldn't start {}: {e}", self.name))?;
        std::thread::spawn(move || c.wait()); // or it stays around as a dead one til this closes
        Ok(())
    }
}

#[derive(Debug, PartialEq)]
enum State {
    Saved,
    Waiting(Instant),
    /// why it couldn't. it tries again with the next letter
    Failed(String),
    /// another program changed the file since
    Other,
}

/// one file that's being changed in here
pub struct Edit {
    text: String,
    /// what the file has in it, as far as we know
    disk: Vec<u8>,
    /// windows ends its lines with two letters. there's no way to see those, so they only come back when it saves
    two: bool,
    state: State,
    colors: Option<(u64, egui::text::LayoutJob)>,
    seed: std::collections::hash_map::RandomState,
}

/// can it be changed in here? Err = why not
pub fn can(b: &[u8], whole: bool) -> Result<(), &'static str> {
    let Ok(s) = std::str::from_utf8(b) else { return Err("This isn't normal text") };
    if s.contains('\0') {
        return Err("This isn't normal text");
    }
    if !whole || b.len() > MOST {
        return Err("Too big for this one");
    }
    if s.lines().any(|l| l.len() > LONGEST) {
        return Err("Its lines are too long for this one");
    }
    Ok(())
}

/// never half a file: it's written next to it first
fn write(at: &Path, b: &[u8]) -> Result<(), String> {
    let name = at.file_name().ok_or("no name")?.to_string_lossy();
    let part = at.with_file_name(format!(".{name}.{}.part", std::process::id()));
    use std::io::Write;
    let mut f = fs::File::create_new(&part).map_err(|e| e.to_string())?;
    let r = f.write_all(b).and_then(|_| f.set_permissions(fs::metadata(at)?.permissions()));
    drop(f);
    let r = r.and_then(|_| fs::rename(&part, at));
    if r.is_err() {
        let _ = fs::remove_file(&part);
    }
    r.map_err(|e| e.to_string())
}

impl Edit {
    pub fn new(b: &[u8]) -> Edit {
        let s = String::from_utf8_lossy(b);
        let n = |x: &str| s.matches(x).count();
        let two = n("\r\n") > 0 && n("\r\n") == n("\n") && n("\r\n") == n("\r");
        Edit { text: if two { s.replace("\r\n", "\n") } else { s.into() }, disk: b.into(), two, state: State::Saved, colors: None, seed: Default::default() }
    }

    fn bytes(&self) -> Vec<u8> {
        if self.two { self.text.replace('\n', "\r\n").into() } else { self.text.clone().into() }
    }

    pub fn changed(&self) -> bool {
        self.state != State::Saved
    }

    /// true = the file's different now
    pub fn save(&mut self, at: &Path) -> bool {
        if matches!(self.state, State::Saved | State::Other) {
            return false;
        }
        self.write(at, false)
    }

    /// is it time?
    pub fn tick(&mut self, at: &Path, ctx: &egui::Context) -> bool {
        let State::Waiting(since) = self.state else { return false };
        if let Some(left) = QUIET.checked_sub(since.elapsed()).filter(|l| !l.is_zero()) {
            ctx.request_repaint_after(left);
            return false;
        }
        self.write(at, false)
    }

    fn write(&mut self, at: &Path, over: bool) -> bool {
        let new = self.bytes();
        let now = fs::read(at);
        self.state = match now {
            // both ended up with the same thing, or it got changed back
            Ok(d) if d == new => State::Saved,
            Ok(d) if d != self.disk && !over => State::Other,
            Err(e) => State::Failed(e.to_string()),
            Ok(_) => match write(at, &new) {
                Ok(()) => State::Saved,
                Err(e) => State::Failed(e),
            },
        };
        let done = self.state == State::Saved && self.disk != new;
        if self.state == State::Saved {
            self.disk = new;
        }
        done
    }

    /// another program changed it and nothing got typed since, so that's just what's in it now
    pub fn follow(&mut self, b: &[u8]) {
        if self.state == State::Saved && self.disk != b && can(b, true).is_ok() {
            *self = Edit::new(b);
        }
    }

    /// how it's going, in a few words
    pub fn say(&self, held: bool) -> (String, bool) {
        match &self.state {
            State::Saved => ("Saved".into(), true),
            State::Waiting(_) if held => ("Saves when the folder's done".into(), true),
            State::Waiting(_) => ("Saving".into(), true),
            State::Failed(e) => (format!("Couldn't save it: {e}"), false),
            State::Other => ("Not saved".into(), false),
        }
    }

    /// paint = colors for one line. true = something got saved because of a button in here
    pub fn show(&mut self, ui: &mut Ui, l: Look, at: &Path, jump: Option<usize>, hit: Option<usize>, paint: &dyn Fn(&str) -> Vec<(usize, Color32)>) -> bool {
        let mut done = false;
        if self.state == State::Other {
            egui::Frame::new().fill(mix(l.code, l.bad, 0.14)).inner_margin(egui::Margin::symmetric(12, 6)).show(ui, |ui| ui.horizontal(|ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.x = 8.0;
                let (r, _) = ui.allocate_exact_size(vec2(20.0, 36.0), egui::Sense::hover());
                l.icon(ui, r.center(), icon::WARN, 16.0, l.bad);
                ui.label(l.text("Another program changed this file too. Which one should stay?", 13.5));
                if l.button(ui, "Keep mine", true, 0.0).clicked() {
                    done = self.write(at, true);
                }
                if l.button(ui, "Keep the other one", false, 0.0).clicked() {
                    if let Ok(b) = fs::read(at).map_err(|e| self.state = State::Failed(e.to_string())) {
                        match can(&b, true) {
                            Ok(()) => (*self, done) = (Edit::new(&b), true),
                            Err(e) => self.state = State::Failed(e.into()),
                        }
                    }
                }
            }));
        }
        let font = FontId::monospace(13.0);
        let letter = ui.fonts(|f| f.glyph_width(&font, '0'));
        let left = self.text.split('\n').count().to_string().len().max(3) as f32 * letter + 26.0;
        let mut area = egui::ScrollArea::both().id_salt("edit").auto_shrink([false, false]);
        if let Some(line) = jump {
            area = area.vertical_scroll_offset((line as f32 * LINE - ui.available_height() / 2.0).max(0.0));
        }
        let (colors, seed) = (&mut self.colors, &self.seed);
        let mut layout = |ui: &Ui, s: &dyn egui::TextBuffer, _: f32| {
            let mut h = seed.build_hasher();
            h.write(s.as_str().as_bytes());
            h.write_u8(l.dark as u8);
            h.write(&l.accent.to_array());
            let key = h.finish();
            if colors.as_ref().is_none_or(|c| c.0 != key) {
                let mut job = egui::text::LayoutJob::default();
                for line in s.as_str().split_inclusive('\n') {
                    let mut from = 0;
                    let text = line.trim_end_matches('\n');
                    for (to, color) in paint(text).into_iter().chain([(line.len(), l.ink)]) {
                        if to > from {
                            job.append(&line[from..to], 0.0, egui::TextFormat { line_height: Some(LINE), valign: egui::Align::Center, ..egui::TextFormat::simple(font.clone(), color) });
                            from = to;
                        }
                    }
                }
                job.wrap.max_width = f32::INFINITY;
                *colors = Some((key, job));
            }
            ui.fonts(|f| f.layout_job(colors.as_ref().unwrap().1.clone()))
        };
        let r = area.show(ui, |ui| {
            let from = ui.cursor().min;
            if let Some(line) = hit {
                ui.painter().rect_filled(Rect::from_min_size(from + vec2(0.0, line as f32 * LINE), vec2(9e4, LINE)), 0.0, mix(l.code, l.accent, 0.22));
            }
            let out = egui::TextEdit::multiline(&mut self.text).id_salt("text").font(font.clone()).code_editor().frame(false).desired_width(f32::INFINITY).margin(egui::Margin { left: left as i8, right: 24, top: 0, bottom: 0 }).min_size(ui.clip_rect().size() - vec2(left + 24.0, 0.0)).layouter(&mut layout).show(ui);
            // only the numbers somebody can see
            let (top, bottom) = (ui.clip_rect().top() - from.y, ui.clip_rect().bottom() - from.y);
            let n = out.galley.rows.len();
            for k in (top / LINE).max(0.0) as usize..((bottom / LINE).max(0.0).ceil() as usize).min(n) {
                ui.painter().text(pos2(from.x + left - 16.0, from.y + (k as f32 + 0.5) * LINE), egui::Align2::RIGHT_CENTER, k + 1, FontId::monospace(13.0), mix(l.code, l.dim, 0.7));
            }
            out.response.changed()
        });
        if r.inner && self.state != State::Other {
            self.state = State::Waiting(Instant::now());
            ui.ctx().request_repaint_after(QUIET);
        }
        done
    }
}

#[cfg(test)]
pub fn typed(e: &mut Edit, s: &str) {
    e.text = s.into();
    e.state = State::Waiting(Instant::now());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let t = std::env::temp_dir().join(format!("unmeta-test-{}-edit-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&t);
        fs::create_dir_all(&t).unwrap();
        t
    }
    use super::typed;

    #[test]
    fn saving_leaves_an_existing_part_alone() {
        let t = temp("part");
        let at = t.join("note");
        let part = t.join(format!(".note.{}.part", std::process::id()));
        fs::write(&at, "old").unwrap();
        fs::write(&part, "other").unwrap();
        assert!(write(&at, b"new").is_err());
        assert_eq!(fs::read(at).unwrap(), b"old");
        assert_eq!(fs::read(part).unwrap(), b"other");
        fs::remove_dir_all(t).unwrap();
    }

    #[test]
    fn saves_and_keeps_how_lines_end() {
        let t = temp("save");
        let at = t.join("a.txt");
        for (before, now, want) in [("a\r\nb\r\n", "a\nx\nb\n", "a\r\nx\r\nb\r\n"), ("a\nb", "a\nbé", "a\nbé"), ("a\r\nb\nc", "a\r\nb\ncd", "a\r\nb\ncd"), ("", "x", "x")] {
            fs::write(&at, before).unwrap();
            let mut e = Edit::new(before.as_bytes());
            assert!(!e.save(&at) && !e.changed());
            typed(&mut e, now);
            assert!(e.changed() && e.save(&at) && !e.changed());
            assert_eq!(fs::read(&at).unwrap(), want.as_bytes());
        }
        assert_eq!(fs::read_dir(&t).unwrap().count(), 1, "left something behind");
        fs::remove_dir_all(t).unwrap();
    }

    #[test]
    fn never_over_what_somebody_else_wrote() {
        let t = temp("other");
        let at = t.join("a.txt");
        fs::write(&at, "one").unwrap();
        let mut e = Edit::new(b"one");
        typed(&mut e, "mine");
        fs::write(&at, "theirs").unwrap();
        assert!(!e.save(&at) && e.state == State::Other && e.changed());
        assert!(!e.save(&at) && fs::read(&at).unwrap() == b"theirs");
        assert!(e.write(&at, true) && fs::read(&at).unwrap() == b"mine");
        // nothing typed since, so it just follows. or it stays, when there is something
        e.follow(b"theirs");
        assert_eq!(e.text, "theirs");
        typed(&mut e, "mine");
        e.follow(b"more of theirs");
        assert_eq!(e.text, "mine");
        // gone, or no room: still there to save later
        fs::remove_file(&at).unwrap();
        assert!(!e.save(&at) && matches!(e.state, State::Failed(_)) && !at.exists());
        fs::write(&at, "theirs").unwrap();
        assert!(e.save(&at) && fs::read(&at).unwrap() == b"mine");
        fs::remove_dir_all(t).unwrap();
    }

    #[test]
    fn only_what_fits_in_here() {
        assert!(can("int é;\n".as_bytes(), true).is_ok() && can(b"", true).is_ok());
        assert!(can(b"abc", false).is_err() && can(b"a\0b", true).is_err() && can(b"\xff\xfe", true).is_err());
        assert!(can(&[b'x'; LONGEST + 1], true).is_err() && can(&b"x\n".repeat(MOST), true).is_err());
    }

    #[test]
    #[cfg(unix)]
    fn starts_the_one_that_got_picked() {
        let t = temp("start");
        let (cmd, said) = (t.join("code"), t.join("said"));
        fs::write(&cmd, format!("#!/bin/sh\nprintf '%s|' \"$@\" > '{0}.part'\nmv '{0}.part' '{0}'\n", said.display())).unwrap();
        fs::set_permissions(&cmd, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        if cfg!(target_os = "macos") {
            return; // `open` only takes real apps
        }
        // nothing in a name can turn into a command
        Editor { name: "VS Code", at: cmd }.open(Path::new("/x y"), Path::new("/x y/$(a) 'b'.cs")).unwrap();
        for _ in 0..200 {
            if said.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(fs::read_to_string(&said).unwrap(), "/x y|/x y/$(a) 'b'.cs|");
        assert!(Editor { name: "Zed", at: t.join("nope") }.open(&t, &t).is_err() || cfg!(target_os = "macos"));
        fs::remove_dir_all(t).unwrap();
    }

    #[test]
    fn finds_the_editors() {
        let t = temp("find");
        let put = |p: &str| {
            let f = join(&t, p);
            fs::create_dir_all(f.parent().unwrap()).unwrap();
            fs::write(&f, "").unwrap();
            #[cfg(unix)]
            fs::set_permissions(&f, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
            f
        };
        let names = |v: &[Editor]| v.iter().map(|e| e.name).collect::<Vec<_>>();
        let code = put("bin/code");
        put("scripts/rider");
        #[cfg(unix)]
        fs::set_permissions(put("bin/subl"), std::os::unix::fs::PermissionsExt::from_mode(0o644)).unwrap(); // can't be started
        #[cfg(unix)]
        assert_eq!(names(&find(&[t.join("nope"), t.join("bin"), t.join("scripts")], 'l')), ["VS Code", "Rider"]);
        // somebody's PATH can have "." in it, and an app could bring a program called code
        assert!(find(&["".into(), ".".into(), "bin".into()], 'l').is_empty());
        put("Program Files/JetBrains/JetBrains Rider 2025.1/bin/rider64.exe");
        let new = put("Program Files/JetBrains/JetBrains Rider 2026.2/bin/rider64.exe");
        put("Program Files/Notepad++/notepad++.exe");
        let win = find(&[t.join("Program Files")], 'w');
        assert_eq!((names(&win), &win[0].at), (vec!["Rider", "Notepad++"], &new));
        fs::create_dir_all(t.join("Applications/Zed.app")).unwrap();
        let mac = find(&[t.join("Applications")], 'm');
        assert_eq!(names(&mac), ["Zed"]);
        // what gets started
        let (dir, file) = (Path::new("/x y"), Path::new("/x y/a.cs"));
        assert_eq!(mac[0].args(dir, file, true), ("/usr/bin/open".into(), vec!["-a".into(), t.join("Applications/Zed.app").into(), "/x y".into(), "/x y/a.cs".into()]));
        assert_eq!(Editor { name: "VS Code", at: code.clone() }.args(dir, file, false), (code, vec!["/x y".into(), "/x y/a.cs".into()]));
        assert_eq!(win[1].args(dir, file, false).1, ["/x y/a.cs"]);
        fs::remove_dir_all(t).unwrap();
    }
}
