//! the window. drop an app in, see what's locked, unlock it, save it.
//! the engine is the same command line tool: this program starts itself again with the usual arguments, so a game that
//! goes wrong in there can't take the window down with it
#![cfg_attr(windows, windows_subsystem = "windows")]

mod edit;
mod engine;
mod fonts;
mod inside;
mod look;
mod model;
mod phone;
mod save;
mod sound;
mod temp;
mod viewer;

use eframe::egui::{self, pos2, vec2, Align, Color32, Layout, Rect, RichText, Sense, Ui};
use engine::Engine;
use inside::Inside;
use look::{icon, Look, ACCENTS};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use unmeta::update;
use viewer::Viewer;

fn main() -> eframe::Result {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == engine::FLAG) {
        args.remove(0);
        let _held = temp::hold();
        unmeta::run(args);
        return Ok(());
    }
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../android/res/drawable-nodpi/mark.png")).unwrap_or_default();
    let view = egui::ViewportBuilder::default().with_title("unmeta").with_app_id("unmeta").with_inner_size([1120.0, 740.0]).with_min_inner_size([620.0, 480.0]).with_drag_and_drop(true).with_icon(icon);
    // macs: no grey bar, the app goes all the way up and the three dots sit on it. does nothing anywhere else
    let view = view.with_fullsize_content_view(true).with_titlebar_shown(false).with_title_shown(false);
    #[allow(unused_mut)]
    let mut options = eframe::NativeOptions { viewport: view, ..Default::default() };
    // quit in the menu macs get from winit ends the program without asking anybody. without that menu cmd + q comes to us
    #[cfg(target_os = "macos")]
    {
        options.event_loop_builder = Some(Box::new(|b| {
            winit::platform::macos::EventLoopBuilderExtMacOS::with_default_menu(b, false);
        }));
    }
    eframe::run_native("unmeta", options, Box::new(|cc| Ok(Box::new(App::new(cc, args.iter().map(PathBuf::from).collect())))))
}

/// the room for the three dots on a mac. it does what the bar that's gone did: moves the window, and twice makes it big
fn top(ctx: &egui::Context, color: Color32) {
    // in full screen the dots are gone
    if ctx.input(|i| i.viewport().fullscreen) == Some(true) {
        return;
    }
    // the dots don't get bigger with cmd and +
    let high = 28.0 / ctx.zoom_factor();
    egui::TopBottomPanel::top("dots").exact_height(high).show_separator_line(false).frame(egui::Frame::new().fill(color)).show(ctx, |ui| {
        let r = ui.interact(ui.max_rect(), ui.id().with("move"), Sense::click_and_drag());
        if r.double_clicked() {
            let big = ctx.input(|i| i.viewport().maximized) == Some(true);
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!big));
        } else if r.drag_started_by(egui::PointerButton::Primary) {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
    });
}

/// what's remembered for next time
#[derive(Clone, Default)]
struct Settings {
    /// 0 = like the system, 1 = light, 2 = dark
    theme: usize,
    accent: usize,
    /// 0 = 3 min, 1 = 10, 2 = 30
    limit: usize,
    /// 1 = also save the code as text
    readable: usize,
    /// 1 = also pictures, models and sounds
    assets: usize,
    /// 1 = also real code, with jadx and ghidra
    source: usize,
    /// 1 = ask github for a newer version when it opens
    updates: usize,
    recent: Vec<Recent>,
}

#[derive(Clone, Default)]
struct Recent {
    files: Vec<PathBuf>,
    /// what it's made with and how it went
    made: String,
    went: String,
    /// seconds since 1970, 0 = no idea
    when: u64,
    /// not where it was. only looked up now and then, asking a disk that's asleep takes forever
    gone: bool,
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn ago(when: u64) -> String {
    let s = now().saturating_sub(when);
    let say = |n: u64, what: &str| format!("{n} {what}{} ago", if n == 1 { "" } else { "s" });
    match s {
        _ if when == 0 => String::new(),
        0..60 => "just now".into(),
        60..3600 => say(s / 60, "minute"),
        3600..86400 => say(s / 3600, "hour"),
        _ => say(s / 86400, "day"),
    }
}

impl Recent {
    fn name(&self) -> String {
        let more = if self.files.len() > 1 { format!(" + {}", self.files.len() - 1) } else { String::new() };
        self.files.first().and_then(|f| f.file_name()).map_or(String::new(), |n| n.to_string_lossy().into_owned()) + &more
    }
}

const MINUTES: [u64; 3] = [3, 10, 30];
const RECENT: usize = 12;

impl Settings {
    fn load(s: Option<&dyn eframe::Storage>) -> Settings {
        let num = |k: &str| s.and_then(|s| s.get_string(k)).and_then(|v| v.parse().ok()).unwrap_or(0);
        let list = |k: &str| s.and_then(|s| s.get_string(k)).unwrap_or_default();
        let (recent, about) = (list("recent"), list("recent_about"));
        // same order as the files. an older unmeta doesn't write these, then there's just less to show
        let about: Vec<Vec<&str>> = about.lines().map(|l| l.split('\t').collect()).collect();
        Settings {
            theme: num("theme").min(2),
            accent: num("accent").min(ACCENTS.len() - 1),
            limit: num("limit").min(2),
            readable: num("readable").min(1),
            assets: num("assets").min(1),
            source: num("source").min(1),
            updates: s.and_then(|s| s.get_string("updates")).is_none_or(|v| v != "0") as usize,
            recent: recent.lines().take(RECENT).enumerate().map(|(i, l)| {
                let a = about.get(i).filter(|a| a.len() == 3);
                let files: Vec<PathBuf> = l.split('\t').map(PathBuf::from).collect();
                Recent { gone: files.iter().any(|f| !f.exists()), made: a.map_or("", |a| a[0]).into(), went: a.map_or("", |a| a[1]).into(), when: a.and_then(|a| a[2].parse().ok()).unwrap_or(0), files }
            }).collect(),
        }
    }

    fn save(&self, s: &mut dyn eframe::Storage) {
        s.set_string("theme", self.theme.to_string());
        s.set_string("accent", self.accent.to_string());
        s.set_string("limit", self.limit.to_string());
        s.set_string("readable", self.readable.to_string());
        s.set_string("assets", self.assets.to_string());
        s.set_string("source", self.source.to_string());
        s.set_string("updates", self.updates.to_string());
        s.set_string("recent", self.recent.iter().map(|r| r.files.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\t")).collect::<Vec<_>>().join("\n"));
        s.set_string("recent_about", self.recent.iter().map(|r| [&r.made, &r.went, &r.when.to_string()].map(|x| x.replace(['\t', '\n'], " ")).join("\t")).collect::<Vec<_>>().join("\n"));
    }
}

#[derive(PartialEq, Clone, Copy)]
enum Page {
    Home,
    App,
    Settings,
    Phone,
}

struct App {
    look: Look,
    set: Settings,
    page: Page,
    files: Vec<PathBuf>,
    engine: Option<Engine>,
    /// false = only looking
    unlocking: bool,
    /// last thing we want to say about saving
    note: String,
    /// where it got saved
    saved: Option<PathBuf>,
    saving: Option<save::Saving>,
    /// open this in that editor, when it's saved
    editor: Option<(edit::Editor, String)>,
    /// waiting for an answer: save it first or throw it away?
    asking: Option<Then>,
    /// comes right after the saving. true = also when nothing got saved
    after: Option<(Then, bool)>,
    /// what isn't there and why, and if somebody read and closed that
    missing: Option<engine::Missing>,
    told: bool,
    /// only the c# once more
    again: Option<Engine>,
    /// said yes to closing
    sure: bool,
    /// files can be dropped on the window
    drops: bool,
    log: bool,
    steps: look::Steps,
    mark: egui::TextureHandle,
    /// where the engine puts the folder til it gets saved somewhere
    out: PathBuf,
    /// how big all of that is
    size: u64,
    viewer: Option<Viewer>,
    /// that one, while it's still reading the folder
    coming: Option<Receiver<(u64, Viewer, String)>>,
    any_locked: bool,
    /// what github said about a newer version. None = didn't ask, or no answer yet
    newest: Newest,
    /// what the app that's open is made of, and how big its files are. gets looked up on a thread, a disk can be slow
    parts: Parts,
    phone: phone::Page,
}

/// what somebody wants to do that ends what's open
#[derive(Clone)]
enum Then {
    Close,
    Open(Vec<PathBuf>),
}

/// what'd be gone after that
#[derive(Clone, Copy, PartialEq, Debug)]
enum Lose {
    Run,
    Saving,
    Results,
}

/// state = of the run that's open
fn loses(state: Option<engine::State>, saving: bool, saved: bool) -> Option<Lose> {
    match state? {
        _ if saving => Some(Lose::Saving),
        engine::State::Working => Some(Lose::Run),
        engine::State::Done if !saved => Some(Lose::Results),
        _ => None, // looking takes a second, and the rest has nothing to save
    }
}

type Parts = Arc<Mutex<Option<(u64, Option<Inside>)>>>;
type Newest = Arc<Mutex<Option<Result<Option<String>, String>>>>;

impl App {
    fn new(cc: &eframe::CreationContext, files: Vec<PathBuf>) -> App {
        cc.egui_ctx.set_fonts(look::fonts(vec![]));
        temp::sweep();
        let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../android/res/drawable-nodpi/mark.png")).unwrap_or_default();
        let pixels = egui::ColorImage::from_rgba_unmultiplied([icon.width as usize, icon.height as usize], &icon.rgba);
        let mut a = App {
            look: Look::default(),
            set: Settings::load(cc.storage),
            page: Page::Home,
            files: vec![],
            engine: None,
            unlocking: false,
            note: String::new(),
            saved: None,
            saving: None,
            asking: None,
            after: None,
            missing: None,
            told: false,
            again: None,
            sure: false,
            drops: drops(cfg!(target_os = "linux"), |n| std::env::var(n).unwrap_or_default()),
            log: false,
            steps: look::Steps::default(),
            mark: cc.egui_ctx.load_texture("mark", pixels, egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear))),
            out: temp::home().join("code"),
            size: 0,
            viewer: None,
            editor: None,
            coming: None,
            any_locked: true,
            newest: Newest::default(),
            parts: Arc::default(),
            phone: phone::Page::default(),
        };
        a.set.recent.iter().flat_map(|r| &r.files).for_each(|f| fonts::need(&cc.egui_ctx, f.as_os_str().as_encoded_bytes()));
        if a.set.updates == 1 {
            a.check(&cc.egui_ctx);
        }
        if !files.is_empty() {
            a.open(files, &cc.egui_ctx);
        }
        a
    }

    fn check(&mut self, ctx: &egui::Context) {
        self.newest = Newest::default(); // an older answer that's still on its way goes nowhere
        let (to, ctx) = (self.newest.clone(), ctx.clone());
        std::thread::spawn(move || {
            let said = update::check(update::PAGE, update::MINE);
            *to.lock().unwrap() = Some(said);
            ctx.request_repaint();
        });
    }

    fn open(&mut self, mut files: Vec<PathBuf>, ctx: &egui::Context) {
        files.iter().for_each(|f| fonts::need(ctx, f.as_os_str().as_encoded_bytes()));
        // the engine wants the library first
        files.sort_by_key(|f| (f.extension().is_none_or(|e| e != "so"), f.clone()));
        // copies from a phone are gone after this
        if !files.iter().any(|f| phone::is_ours(f)) {
            let old = self.set.recent.iter().position(|r| r.files == files).map(|i| self.set.recent.remove(i)).unwrap_or_default();
            self.set.recent.insert(0, Recent { files: files.clone(), when: now(), gone: false, ..old });
            self.set.recent.truncate(RECENT);
        }
        self.files = files;
        self.page = Page::App;
        self.parts = Arc::default(); // an older one that's still reading goes nowhere
        let (to, files, repaint) = (self.parts.clone(), self.files.clone(), ctx.clone());
        std::thread::spawn(move || {
            let size = files.iter().filter_map(|f| f.metadata().ok()).map(|m| m.len()).sum();
            let said = (size, inside::read(&files));
            *to.lock().unwrap() = Some(said);
            repaint.request_repaint();
        });
        self.look_inside(ctx);
    }

    /// a library and its metadata, already unzipped. nothing to look through, that one just goes
    fn loose(&self) -> bool {
        self.files.iter().any(|f| f.extension().is_some_and(|e| e == "so" || e == "dat"))
    }

    fn look_inside(&mut self, ctx: &egui::Context) {
        if self.loose() {
            return self.unlock(&[], ctx);
        }
        self.start(self.files.iter().map(|f| f.display().to_string()).chain(["--look".into()]).collect(), false, ctx);
    }

    fn clean(&mut self) {
        (self.engine, self.again) = (None, None); // or they'd still be writing
        self.missing = None;
        let _ = std::fs::remove_dir_all(self.spare());
        let _ = std::fs::remove_dir_all(self.spare().with_extension("part"));
        self.size = 0;
        (self.viewer, self.coming, self.editor) = (None, None, None);
        let _ = std::fs::remove_dir_all(&self.out);
        let _ = std::fs::remove_dir_all(self.out.with_extension("part"));
    }

    /// more = extra arguments, like which version it is
    fn unlock(&mut self, more: &[&str], ctx: &egui::Context) {
        self.clean();
        let mut args: Vec<String> = self.files.iter().map(|f| f.display().to_string()).collect();
        args.extend([self.out.display().to_string(), "-v".into(), "-t".into(), MINUTES[self.set.limit].to_string()]);
        if self.set.readable == 1 {
            args.push("--readable".into());
        }
        if self.set.assets == 1 {
            args.push("--assets".into());
        }
        if self.set.source == 1 {
            args.push("--source".into());
        }
        args.extend(more.iter().map(|s| s.to_string()));
        self.start(args, true, ctx);
    }

    fn start(&mut self, args: Vec<String>, unlocking: bool, ctx: &egui::Context) {
        self.engine = None; // stops the old one
        self.unlocking = unlocking;
        self.told = false;
        self.note.clear();
        self.saved = None;
        self.engine = Some(Engine::start(args, self.out.display().to_string(), ctx.clone()));
    }

    fn log_text(&self) -> String {
        self.engine.as_ref().map_or(String::new(), |e| e.log().join("\n"))
    }

    fn name(&self) -> String {
        self.files.first().and_then(|f| f.file_name()).map_or("app".into(), |n| n.to_string_lossy().into_owned())
    }

    fn pick(&mut self, ctx: &egui::Context) {
        if let Some(f) = rfd::FileDialog::new().add_filter("Apps", &["apk", "xapk", "apks", "apkm", "pck", "obb", "so", "dat"]).add_filter("Everything", &["*"]).pick_files() {
            self.leave(Then::Open(f), ctx);
        }
    }

    /// the folder that counts: where it got saved, or ours til then
    fn place(&self) -> PathBuf {
        self.saved.clone().filter(|p| p.is_dir()).unwrap_or(self.out.clone())
    }

    fn save(&mut self, ctx: &egui::Context) {
        let base = Path::new(&self.name()).file_stem().map_or("app".into(), |n| n.to_string_lossy().into_owned());
        self.note.clear();
        let mut d = rfd::FileDialog::new().set_title("Where should the folder go?");
        if let Some(p) = self.files.first().filter(|f| !phone::is_ours(f)).and_then(|f| f.parent()) {
            d = d.set_directory(p);
        }
        let Some(at) = d.pick_folder() else { return };
        let real = |p: &Path| p.canonicalize().unwrap_or(p.into());
        if real(&at).starts_with(real(temp::home())) {
            self.note = "Not in there, that folder gets deleted when this closes".into();
            return;
        }
        fonts::need(ctx, at.as_os_str().as_encoded_bytes());
        if self.viewer.as_mut().is_some_and(|v| !v.save(ctx)) {
            self.note = "Something you changed couldn't be saved, look at the open files".into();
            return;
        }
        self.saving = Some(save::Saving::start(self.place(), at, format!("{base} code"), ctx.clone()));
    }

    fn lose(&self) -> Option<Lose> {
        loses(self.engine.as_ref().map(|e| e.state(self.unlocking)), self.saving.is_some(), self.saved.is_some() && self.again.is_none() && self.viewer.as_ref().is_none_or(|v| v.saved()))
    }

    /// does it, or asks first when something would be gone
    fn leave(&mut self, then: Then, ctx: &egui::Context) {
        if self.after.is_some() {
            return; // it's already going to do something, and says so
        }
        if let Some(v) = &mut self.viewer {
            v.save(ctx);
        }
        if self.lose().is_some() {
            self.asking = Some(then);
        } else {
            self.go(then, ctx);
        }
    }

    fn go(&mut self, then: Then, ctx: &egui::Context) {
        (self.asking, self.after) = (None, None);
        match then {
            Then::Close => {
                self.sure = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Then::Open(files) => {
                self.clean(); // a copy from a phone can still be in use
                let copy = files.iter().any(|f| phone::is_ours(f));
                self.open(files, ctx);
                if copy {
                    self.phone.clean(false);
                }
            }
        }
    }

    /// the question, over everything else
    fn ask(&mut self, ctx: &egui::Context) {
        let Some(then) = self.asking.clone().or(self.after.as_ref().map(|a| a.0.clone())) else { return };
        let (l, name, lose) = (self.look, self.name(), self.lose());
        if self.after.is_none() && lose.is_none() {
            return self.go(then, ctx); // it stopped on its own while we asked
        }
        let next = if matches!(then, Then::Close) { "close" } else { "open the other one" };
        let now = self.saving.as_ref().map(|s| s.now());
        let far = |ui: &mut Ui| if let Some(n) = &now {
            ui.add_space(10.0);
            l.bar(ui, n.done as f32 / n.all.max(1) as f32, ui.available_width());
            ui.add_space(4.0);
            ui.label(l.text(&format!("{} of {}", engine::size(n.done), engine::size(n.all)), 13.0).color(l.dim));
        };
        let (mut main, mut away, mut no) = (false, false, false);
        let asked = egui::Modal::new("leave".into()).backdrop_color(Color32::from_black_alpha(if l.dark { 140 } else { 90 })).frame(l.card()).show(ctx, |ui| {
            ui.set_width(400.0f32.min(ctx.screen_rect().width() - 80.0));
            let (head, say, yes, other) = match (&self.after, lose) {
                (Some((_, true)), _) => ("Stopping", String::new(), "", ""),
                (Some(_), _) => ("Saving", format!("It'll {next} when that's done."), "", "Stop saving"),
                (_, Some(Lose::Run)) => ("It's still working", format!("{name} isn't done yet, and nothing from it is saved."), "Keep going", if next == "close" { "Stop and close" } else { "Stop and open the other one" }),
                (_, Some(Lose::Saving)) => ("It's still saving", format!("Not all of {name} is there yet."), "Wait for it", "Throw it away"),
                _ => ("Save it first?", format!("What came out of {name} isn't saved anywhere yet. After this it's gone."), "Save folder…", "Throw it away"),
            };
            ui.label(l.bold(head, 18.0));
            if !say.is_empty() {
                ui.add(egui::Label::new(l.text(&say, 14.0).color(l.dim)).wrap());
            }
            far(ui);
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if !yes.is_empty() {
                    let b = l.button(ui, yes, true, 0.0);
                    if ui.memory(|m| m.focused().is_none()) {
                        b.request_focus(); // enter = nothing gets lost
                    }
                    main = b.clicked();
                }
                if !other.is_empty() {
                    away = l.button(ui, other, false, 0.0).clicked();
                }
                if self.after.is_none() && lose != Some(Lose::Run) {
                    no = l.quiet(ui, "Cancel").clicked();
                }
            });
        });
        no |= self.after.is_none() && asked.should_close();
        match (self.after.is_some(), lose) {
            (true, _) if away => {
                self.after = None;
                self.saving.iter().for_each(|s| s.stop());
            }
            (true, _) => {}
            _ if no => self.asking = None,
            (_, Some(Lose::Run)) if main => self.asking = None,
            (_, Some(Lose::Results)) if main => {
                self.save(ctx);
                self.after = self.saving.is_some().then_some((then, false));
                if self.after.is_some() || !self.note.is_empty() {
                    self.asking = None;
                }
            }
            (_, Some(Lose::Saving)) if main || away => {
                if away {
                    self.saving.iter().for_each(|s| s.stop());
                }
                (self.asking, self.after) = (None, Some((then, away)));
            }
            _ if away => self.go(then, ctx),
            _ => {}
        }
    }

    /// is it there yet?
    fn saved(&mut self, ctx: &egui::Context) {
        let Some(end) = self.saving.as_ref().and_then(|s| s.now().end) else { return };
        self.saving = None;
        let (editor, done) = (self.editor.take(), matches!(end, Ok(Some(_))));
        self.note = match end {
            Ok(Some(to)) => {
                let mut say = format!("Saved to {}", to.display());
                if let Some(v) = &mut self.viewer {
                    v.held = false;
                    v.moved(to.clone());
                    v.save(ctx); // what got typed while it copied
                    if let Some((e, file)) = editor {
                        v.outside = true;
                        say = e.open(&to, &to.join(file)).map_or_else(|e| e, |_| say);
                    }
                }
                self.saved = Some(to);
                say
            }
            Ok(None) => "Stopped, nothing got saved".into(),
            Err(e) => format!("Couldn't save it: {e}"),
        };
        if let Some((then, anyway)) = self.after.take() {
            if anyway || done && self.lose().is_none() {
                self.go(then, ctx);
            } else {
                self.page = Page::App; // it says why there
            }
        }
    }

    // ---- pages

    /// the strip on the left. small, so the files get the room
    fn side(&mut self, ui: &mut Ui) {
        let l = self.look;
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.add_space(12.0);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
        ui.painter().image(self.mark.id(), Rect::from_center_size(r.center(), vec2(32.0, 32.0)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        ui.vertical_centered(|ui| ui.label(l.bold("unmeta", 14.0)));
        ui.add_space(10.0);
        if l.place(ui, icon::HOME, "Start", self.page == Page::Home).clicked() {
            self.page = Page::Home;
        }
        if self.engine.is_some() && l.place(ui, icon::APP, "App", self.page == Page::App).on_hover_text(self.name()).clicked() {
            self.page = Page::App;
        }
        if l.place(ui, icon::PHONE, "Phone", self.page == Page::Phone).clicked() {
            self.page = Page::Phone;
        }
        let new = match &*self.newest.lock().unwrap() {
            Some(Ok(Some(v))) if self.set.updates == 1 => Some(v.clone()),
            _ => None,
        };
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            ui.add_space(10.0);
            if l.place(ui, icon::GEAR, "Settings", self.page == Page::Settings).clicked() {
                self.page = Page::Settings;
            }
            if let Some(v) = new {
                if l.place(ui, icon::NEWER, "Update", false).on_hover_text(format!("unmeta {v} is out")).clicked() {
                    browse(update::PAGE);
                }
            }
        });
    }

    fn home(&mut self, ui: &mut Ui) {
        let (l, ctx) = (self.look, ui.ctx().clone());
        ui.add_space((ui.available_height() * 0.06).clamp(0.0, 48.0));
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 212.0), Sense::hover());
        ui.painter().rect_filled(r, l.round(24), l.card);
        if self.drops {
            // a line made of dashes says drop here, everywhere
            let edge = around(r.shrink(0.5), l.round(24).nw as f32);
            ui.painter().extend(egui::Shape::dashed_line(&edge, egui::Stroke::new(1.0_f32, look::mix(l.line, l.dim, 0.45)), 5.0, 5.0));
        } else {
            ui.painter().rect_stroke(r, l.round(24), egui::Stroke::new(1.0_f32, l.line), egui::StrokeKind::Inside);
        }
        let mid = r.center().x;
        ui.painter().image(self.mark.id(), Rect::from_center_size(pos2(mid, r.top() + 50.0), vec2(56.0, 56.0)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        ui.painter().text(pos2(mid, r.top() + 98.0), egui::Align2::CENTER_CENTER, if self.drops { "Drop an app here" } else { "Open an app" }, l.bold_font(20.0), l.ink);
        ui.painter().text(pos2(mid, r.top() + 122.0), egui::Align2::CENTER_CENTER, "An apk, or all the split ones of an app together", l.font(14.0), l.dim);
        let mut buttons = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_center_size(pos2(mid, r.top() + 168.0), vec2(340.0, 36.0))).layout(Layout::left_to_right(Align::Center)));
        buttons.spacing_mut().item_spacing.x = 10.0;
        if l.push(&mut buttons, Some(icon::OPEN), "Choose a file", &keys(&ctx, egui::Key::O), true, 200.0).clicked() {
            self.pick(&ctx);
        }
        if l.push(&mut buttons, Some(icon::PHONE), "From a phone", "", false, 130.0).clicked() {
            self.page = Page::Phone;
        }
        ui.add_space(28.0);
        if self.set.recent.is_empty() {
            // first start: what's going to happen, so nobody has to guess
            let w = (ui.available_width() - 24.0) / 3.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                for (i, head, say) in [(icon::FIND, "It looks first", "What the app is made with, and which of its files are locked."), (icon::UNLOCKED, "Then it unlocks", "Only what passes every check gets saved, nothing that might be wrong."), (icon::CODE, "You read it", "Code, pictures and the rest, right in here or in a folder.")] {
                    let (r, _) = ui.allocate_exact_size(vec2(w, 112.0), Sense::hover());
                    l.icon(ui, r.min + vec2(12.0, 12.0), i, 22.0, l.accent_text());
                    ui.painter().text(r.min + vec2(2.0, 30.0), egui::Align2::LEFT_TOP, head, l.bold_font(14.0), l.ink);
                    let g = ui.painter().layout(say.into(), l.font(13.0), l.dim, w - 12.0);
                    ui.painter().galley(r.min + vec2(2.0, 50.0), g, l.dim);
                }
            });
            ui.add_space(4.0);
            ui.label(l.text("Everything stays on this computer.", 13.0).color(l.dim));
            return;
        }
        ui.horizontal(|ui| {
            ui.set_height(32.0);
            ui.label(l.bold("Recent", 14.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| if l.quiet(ui, "Clear").on_hover_text("Only forgets them, the files stay").clicked() {
                self.set.recent.clear();
            });
        });
        ui.add_space(4.0);
        ui.spacing_mut().item_spacing.y = 2.0;
        let (mut open, mut forget) = (None, None);
        for (i, f) in self.set.recent.iter().enumerate() {
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::click());
            let over = ui.rect_contains_pointer(r);
            if over || resp.has_focus() {
                ui.painter().rect_filled(r, l.round(12), l.press(ui, &resp, l.high));
            }
            l.ring(ui, r, &resp, l.round(12));
            let box_ = Rect::from_center_size(pos2(r.left() + 28.0, r.center().y), vec2(36.0, 36.0));
            let what = if f.gone { icon::GONE } else if f.made.starts_with("Unity") || f.made.starts_with("Godot") || f.made.starts_with("Cocos") { icon::CUBE } else if f.made.is_empty() { icon::APP } else { icon::ANDROID };
            ui.painter().rect_filled(box_, l.round(12), if f.gone { l.high } else { look::mix(l.bg, l.accent, if l.dark { 0.2 } else { 0.11 }) });
            l.icon(ui, box_.center(), what, 20.0, if f.gone { l.dim } else { l.accent_text() });
            let text = |s: &str, bold: bool, c: Color32, w: f32| {
                let mut job = egui::text::LayoutJob::simple_singleline(s.into(), if bold { l.bold_font(14.0) } else { l.font(12.5) }, c);
                job.wrap = egui::text::TextWrapping::truncate_at_width(w);
                ui.fonts(|f| f.layout_job(job))
            };
            let when = text(&ago(f.when), false, l.dim, 120.0);
            let (x, w) = (r.left() + 58.0, r.width() - 58.0 - when.size().x - 48.0);
            ui.painter().galley(pos2(x, r.top() + 8.0), text(&f.name(), true, if f.gone { l.dim } else { l.ink }, w), l.ink);
            let folder = f.files.first().and_then(|p| p.parent()).map_or(String::new(), short);
            let sub = if f.gone { format!("Not there anymore  ·  {folder}") } else { [&f.made, &f.went, &folder].into_iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join("  ·  ") };
            ui.painter().galley(pos2(x, r.top() + 28.0), text(&sub, false, l.dim, w), l.dim);
            if over {
                let mut x = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_center_size(pos2(r.right() - 24.0, r.center().y), vec2(26.0, 26.0))));
                if l.small(&mut x, icon::CLOSE, "Take it off this list").clicked() {
                    forget = Some(i);
                }
            } else {
                ui.painter().galley(pos2(r.right() - 14.0 - when.size().x, r.center().y - when.size().y / 2.0), when, l.dim);
            }
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, !f.gone, format!("{}, {sub}", f.name())));
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !f.gone {
                open = Some(f.files.clone());
            }
        }
        if let Some(i) = forget {
            self.set.recent.remove(i);
        } else if let Some(f) = open {
            self.leave(Then::Open(f), &ctx);
        }
        ui.add_space(24.0);
    }

    /// over everything while a file is held above the window, dropping works on every page
    fn drop_here(&self, ctx: &egui::Context) {
        let t = ctx.animate_bool("drop".into(), ctx.input(|i| !i.raw.hovered_files.is_empty()));
        if t > 0.0 {
            let (l, p) = (self.look, ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, "drop".into())));
            let r = ctx.screen_rect();
            p.rect_filled(r, 0.0, l.bg.gamma_multiply(0.92 * t));
            p.rect_stroke(r.shrink(14.0), l.round(24), egui::Stroke::new(2.0_f32, l.accent_text().gamma_multiply(t)), egui::StrokeKind::Inside);
            p.text(r.center(), egui::Align2::CENTER_CENTER, "Let go to open it", l.bold_font(22.0), l.ink.gamma_multiply(t));
        }
    }

    /// it worked. a short bit about it, and then all the room is for the files
    fn done(&mut self, ui: &mut Ui, run: &engine::Run) {
        let (l, ctx) = (self.look, ui.ctx().clone());
        if self.viewer.is_none() {
            let place = self.place();
            let rx = self.coming.get_or_insert_with(|| {
                let ((tx, rx), out, got, code, ctx) = (channel(), place, run.got.clone(), run.code(), ctx.clone());
                std::thread::spawn(move || {
                    let (all, bad) = files_in(&out).map_or_else(|e| (vec![], format!("Couldn't list the files: {e}")), |a| (a, String::new()));
                    all.iter().for_each(|f| fonts::need(&ctx, f.0.as_bytes()));
                    let _ = tx.send((all.iter().map(|f| f.1).sum(), Viewer::new(out, all, &got, code, &ctx), bad));
                    ctx.request_repaint();
                });
                rx
            });
            // most are there right away, then nobody needs to see that it was waiting
            let Ok((size, v, bad)) = rx.recv_timeout(viewer::BLINK) else {
                ui.centered_and_justified(|ui| ui.label(l.text("Making a list of the files", 14.0).color(l.dim)));
                return;
            };
            self.missing = run.missing(&|a, b| v.has(a, b));
            (self.size, self.viewer, self.coming) = (size, Some(v), None);
            if !bad.is_empty() {
                self.note = bad;
            }
        }
        let Some(mut v) = self.viewer.take() else { return };
        self.remember(run, engine::State::Done);
        let (head, sub) = run.words(engine::State::Done, self.any_locked, self.size);
        let mut save = false;
        egui::Frame::new().inner_margin(egui::Margin::symmetric(4, 0)).show(ui, |ui| ui.horizontal(|ui| {
            ui.set_height(48.0);
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if let Some(s) = &self.saving {
                    if l.quiet(ui, "Stop").clicked() {
                        s.stop();
                    }
                    let now = s.now();
                    self.note = format!("Saving, {} of {}", engine::size(now.done), engine::size(now.all));
                    l.bar(ui, now.done as f32 / now.all.max(1) as f32, 120.0);
                } else {
                    save = l.push(ui, Some(icon::SAVE), "Save folder…", "", true, 0.0).clicked();
                }
                if l.quiet(ui, "Log").clicked() {
                    v.log(self.log_text(), &ctx);
                }
                if let Some(p) = self.saved.as_ref().filter(|_| l.quiet(ui, "Show it").clicked()) {
                    browse(&p.display().to_string());
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(egui::Label::new(l.bold(&self.name(), 16.0)).truncate());
                    let (i, c) = if run.left > 0 { (icon::LOCKED, l.bad) } else if run.got.is_empty() { (icon::CHECK, l.accent_text()) } else { (icon::UNLOCKED, l.good) };
                    // the box right below says it bigger
                    if !run.no_game_code() || self.told || self.missing.is_none() {
                        l.chip(ui, i, &head, c).on_hover_text(&sub);
                    }
                    let say = if self.note.is_empty() { l.text(&sub, 13.0).color(l.dim) } else { l.text(&self.note, 13.0).color(l.accent_text()) };
                    ui.add(egui::Label::new(say).truncate()).on_hover_text(&sub);
                });
            });
        }));
        let (mut again, mut gone) = (false, false);
        let missing = self.missing.take();
        if let Some(m) = missing.as_ref().filter(|_| !self.told) {
            let c = if m.bad { l.bad } else { l.accent_text() };
            let busy = self.again.as_ref().map(|e| e.now());
            egui::Frame::new().fill(look::mix(l.bg, c, 0.12)).corner_radius(l.round(15)).inner_margin(egui::Margin::symmetric(16, 12)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(20.0, 26.0), Sense::hover());
                    l.icon(ui, r.center(), if run.no_game_code() { icon::LOCKED } else { icon::WARN }, 18.0, c);
                    ui.label(l.bold(m.head, 16.0));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| if busy.is_none() {
                        self.told = l.small(ui, icon::CLOSE, "Got it").clicked();
                    });
                });
                if let Some(b) = busy {
                    ui.add(egui::Label::new(l.text(&b.words(engine::State::Working, false, 0).1, 13.5)).wrap());
                    ui.add_space(2.0);
                    l.bar(ui, b.steps.get(b.step).map_or(0.0, |s| s.part), ui.available_width());
                    ui.add_space(6.0);
                    gone = l.button(ui, "Stop", false, 0.0).clicked();
                    return;
                }
                // all of it, however long. it's the only place that says why
                ui.add(egui::Label::new(l.text(&m.why, 13.5)).selectable(true).wrap());
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if let Some(s) = m.again {
                        again = l.button(ui, s, true, 0.0).clicked();
                    }
                    if v.has("dump.cs", "dump.cs") && l.button(ui, "Open dump.cs", false, 0.0).clicked() {
                        v.open_file("dump.cs", &ctx);
                    }
                    if l.button(ui, "See the log", m.again.is_none(), 0.0).clicked() {
                        v.log(self.log_text(), &ctx);
                    }
                    if l.button(ui, "Copy the whole log", false, 0.0).clicked() {
                        ctx.copy_text(format!("unmeta log for {}\n{}", self.name(), self.log_text()));
                        self.note = "Copied".into();
                    }
                });
            });
            ui.add_space(8.0);
        }
        self.missing = missing;
        if again {
            self.try_again(&v, &ctx);
        } else if gone {
            self.again = None;
        }
        v.held = self.saving.is_some();
        v.show(ui, l);
        let wants = v.wants.take();
        self.viewer = Some(v);
        if let Some((e, file)) = wants {
            // the folder in here is gone when this closes, so another program only gets the saved one
            match self.saved.clone().filter(|p| p.is_dir()) {
                Some(p) => {
                    if let Some(v) = &mut self.viewer {
                        v.save(&ctx);
                        v.outside = true;
                    }
                    self.note = e.open(&p, &p.join(&file)).map_or_else(|e| e, |_| format!("Opened in {}", e.name));
                }
                None if self.saving.is_some() => self.editor = Some((e, file)),
                None => {
                    self.editor = Some((e, file));
                    save = true;
                }
            }
        }
        if save {
            self.save(&ctx);
            if self.saving.is_none() {
                self.editor = None; // changed their mind
            }
        }
    }

    fn spare(&self) -> PathBuf {
        self.out.with_file_name("again")
    }

    /// only the c#: with the unlocked file and the library that already came out, so none of the rest runs again
    fn try_again(&mut self, v: &Viewer, ctx: &egui::Context) {
        let (Some(so), Some(meta)) = (v.path_of("libil2cpp.so"), v.path_of("global-metadata.dat")) else {
            self.note = "Can't, the library or global-metadata.dat isn't in the folder".into();
            return;
        };
        let to = self.spare();
        let _ = std::fs::remove_dir_all(&to);
        let _ = std::fs::remove_dir_all(to.with_extension("part"));
        let args = [so, meta, to.clone()].iter().map(|p| p.display().to_string()).chain(["-v", "-t", &MINUTES[self.set.limit].to_string(), "--source"].map(|s| s.into())).collect();
        self.again = Some(Engine::start(args, to.display().to_string(), ctx.clone()));
    }

    /// puts what came out of that where it belongs
    fn tried_again(&mut self, ctx: &egui::Context) {
        if self.saving.is_some() || self.viewer.as_mut().is_some_and(|v| self.again.is_some() && !v.save(ctx)) {
            return; // or half of it would be in what's getting saved
        }
        let Some(e) = self.again.as_ref().filter(|e| e.state(true) != engine::State::Working) else { return };
        let (run, log) = (e.now(), e.log().clone());
        self.again = None;
        if let Some(e) = &self.engine {
            e.log().extend(["".to_string(), "only the c# again:".into()].into_iter().chain(log));
        }
        let (from, at) = (self.spare().join("source/csharp"), self.place().join("source"));
        // copied, where it got saved can be another disk
        let moved = from.is_dir() && !at.join("csharp").exists() && std::fs::create_dir_all(&at).is_ok() && matches!(save::copy(&from, &at, "csharp", &mut |_, _| true), Ok(Some(_)));
        let _ = std::fs::remove_dir_all(self.spare());
        if moved {
            // the list of files gets made again with those in it
            (self.viewer, self.missing) = (None, None);
            self.note = "The C# code is there now".into();
        } else if let (Some(old), Some(v)) = (&mut self.missing, &self.viewer) {
            let failed = run.words(engine::State::Failed, true, 0).1;
            *old = run.missing(&|a, b| v.has(a, b)).filter(|m| m.again.is_some()).unwrap_or(engine::Missing { head: old.head, why: failed, again: old.again, bad: true });
        }
    }

    fn remember(&mut self, run: &engine::Run, state: engine::State) {
        if let Some(r) = self.set.recent.iter_mut().find(|r| r.files == self.files) {
            if !run.made().is_empty() {
                r.made = run.made();
            }
            match state {
                engine::State::Looked if r.went.is_empty() => r.went = if run.locked.is_empty() { "not locked" } else { "locked" }.into(),
                engine::State::Done => r.went = run.words(state, true, 0).0.to_lowercase(),
                engine::State::Failed => r.went = "couldn't unlock it".into(),
                _ => {}
            }
        }
    }

    fn app(&mut self, ui: &mut Ui) {
        let l = self.look;
        let Some(run) = self.engine.as_ref().map(|e| e.now()) else { return };
        let ctx = ui.ctx().clone();
        let parts = self.parts.lock().unwrap().clone();
        ui.label(l.bold(&self.name(), 22.0));
        let more = if self.files.len() > 1 { format!("{} files", self.files.len()) } else { String::new() };
        let big = parts.as_ref().filter(|p| p.0 > 0).map_or(String::new(), |p| engine::size(p.0));
        // a copy from a phone sits in a folder nobody needs to know about
        let folder = self.files.first().filter(|f| !phone::is_ours(f)).and_then(|f| f.parent()).map_or(String::new(), short);
        ui.label(l.text(&[run.made(), more, big, folder].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join("  ·  "), 14.0).color(l.dim));
        ui.add_space(12.0);

        let state = run.state(self.unlocking);
        if state == engine::State::Looked {
            self.any_locked = !run.locked.is_empty();
        }
        self.remember(&run, state);
        let (head, mut sub) = run.words(state, self.any_locked, self.size);
        // the whole path is right above, the name says enough
        for f in &self.files {
            sub = sub.replace(&f.display().to_string(), &f.file_name().map_or("it".into(), |n| n.to_string_lossy()));
        }
        l.card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (i, c) = match state {
                    engine::State::Broken | engine::State::Failed => (icon::WARN, l.bad),
                    engine::State::Looked if self.any_locked => (icon::LOCKED, l.accent_text()),
                    engine::State::Looked | engine::State::Done => (icon::CHECK, l.good),
                    engine::State::Which => (icon::UNLOCKED, l.accent_text()),
                    _ => (icon::FIND, l.accent_text()),
                };
                let (r, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
                l.icon(ui, r.center(), i, 24.0, c);
                ui.label(l.bold(&head, 20.0));
            });
            ui.add_space(2.0);
            ui.label(l.text(&sub, 14.0).color(l.dim));
            // only looking has no steps, and one that broke shows the furthest it got
            if self.unlocking && !run.steps.is_empty() && !run.plain {
                let step = match state {
                    engine::State::Done | engine::State::Which => run.steps.len(),
                    engine::State::Failed => run.furthest,
                    _ => run.step,
                };
                ui.add_space(16.0);
                self.steps.show(ui, l, &run.steps, step, state == engine::State::Working, state == engine::State::Failed);
            }
            ui.add_space(12.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let b = |ui: &mut Ui, s: &str, main: bool| l.button(ui, s, main, 0.0).clicked();
                match state {
                    engine::State::Looked => {
                        if b(ui, if self.any_locked { "Unlock" } else { "Get the code" }, true) {
                            self.unlock(&[], &ctx);
                        }
                    }
                    engine::State::Working => {
                        if b(ui, "Stop", false) {
                            if self.loose() { self.page = Page::Home; self.engine = None; } else { self.look_inside(&ctx); }
                        }
                    }
                    engine::State::Which => {
                        for v in &run.which {
                            if b(ui, &format!("v{v}"), false) {
                                self.unlock(&["-m", v], &ctx);
                            }
                        }
                    }
                    engine::State::Failed => {
                        if !self.loose() && b(ui, if run.no_game_code() { "Get everything else" } else { "Get the rest of its code" }, true) {
                            self.unlock(&["--skip-locked"], &ctx);
                        }
                        if b(ui, "Try again", false) {
                            self.unlock(&[], &ctx);
                        }
                        if b(ui, "Copy log", false) {
                            ctx.copy_text(format!("unmeta log for {}\n{}", self.name(), self.log_text()));
                            self.note = "Copied".into();
                        }
                    }
                    engine::State::Broken => {
                        if b(ui, "Choose another file", true) {
                            self.pick(&ctx);
                        }
                    }
                    _ => {}
                }
                if !self.note.is_empty() {
                    ui.label(l.text(&self.note, 14.0).color(l.accent_text()));
                }
            });
        });
        ui.add_space(12.0);
        let parts = parts.and_then(|p| p.1);
        // with these it can come out different next time, so only while nothing's running
        let ask = matches!(state, engine::State::Looked | engine::State::Failed) && !self.loose();
        let what = |ui: &mut Ui, p: &Inside| l.card().show(ui, |ui| made_of(ui, l, p));
        let get = |ui: &mut Ui, set: &mut Settings| l.card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(l.bold("What you want from it", 14.0));
            ui.add_space(10.0);
            for (i, (title, about, now)) in [("Readable code", "A listing of the code as text", &mut set.readable), ("Source code", "Java and C#, takes longer", &mut set.source), ("Pictures, models and sounds", "Needs a lot more space", &mut set.assets)].into_iter().enumerate() {
                if i > 0 {
                    l.between(ui);
                }
                l.option(ui, title, about, 40.0, |ui| l.switch(ui, title, now));
            }
            l.between(ui);
            l.option(ui, "Give up after", "", 186.0, |ui| {
                ui.set_max_width(186.0);
                l.choice(ui, &["3 min", "10 min", "30 min"], &mut set.limit);
            });
        });
        match (&parts, ask) {
            (Some(p), true) if ui.available_width() > 640.0 => {
                ui.spacing_mut().item_spacing.x = 12.0;
                ui.columns(2, |ui| {
                    what(&mut ui[0], p);
                    get(&mut ui[1], &mut self.set);
                });
            }
            (p, ask) => {
                if ask {
                    get(ui, &mut self.set);
                    ui.add_space(12.0);
                }
                if let Some(p) = p {
                    what(ui, p);
                }
            }
        }
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if l.quiet(ui, if self.log { "Hide log" } else { "Show log" }).clicked() {
                self.log = !self.log;
            }
            if self.log && l.quiet(ui, "Copy it").clicked() {
                ctx.copy_text(self.log_text());
            }
        });
        if self.log {
            l.card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                let Some(e) = &self.engine else { return };
                let log = e.log();
                ui.spacing_mut().item_spacing.y = 0.0;
                // only the lines that can be seen get drawn
                egui::ScrollArea::both().max_height(340.0).min_scrolled_height(340.0).auto_shrink([false, true]).stick_to_bottom(true).show_rows(ui, 18.0, log.len(), |ui, rows| for s in &log[rows] {
                    ui.horizontal(|ui| {
                        ui.set_height(18.0);
                        ui.add(egui::Label::new(RichText::new(s).monospace().size(12.5).color(l.dim)).selectable(true).extend());
                    });
                });
            });
        }
        ui.add_space(24.0);
    }

    fn settings(&mut self, ui: &mut Ui) {
        let l = self.look;
        ui.add_space(4.0);
        ui.label(l.bold("Settings", 22.0));
        ui.add_space(14.0);
        let group = |ui: &mut Ui, title: &str, body: &mut dyn FnMut(&mut Ui)| {
            ui.label(l.bold(title, 13.0).color(l.dim));
            ui.add_space(2.0);
            l.card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                body(ui);
            });
            ui.add_space(14.0);
        };
        group(ui, "Look", &mut |ui| {
            l.option(ui, "Theme", "", 240.0, |ui| {
                ui.set_max_width(240.0);
                l.choice(ui, &["System", "Light", "Dark"], &mut self.set.theme);
            });
            l.between(ui);
            l.option(ui, "Accent color", "", 300.0, |ui| l.accents(ui, &mut self.set.accent));
        });
        group(ui, "What you want from an app", &mut |ui| {
            l.option(ui, "Readable code", "A listing next to the code: every java class, and for unity games which code is whose. Takes longer and more space.", 40.0, |ui| l.switch(ui, "Readable code", &mut self.set.readable));
            l.between(ui);
            l.option(ui, "Source code", "Turns the code back into .java files with jadx, and .cs files with ghidra for unity games. The installer gets those two for you. Big games can take half an hour.", 40.0, |ui| l.switch(ui, "Source code", &mut self.set.source));
            l.between(ui);
            l.option(ui, "Pictures, models and sounds", "What the app shows and plays. Unity games have theirs packed, those come out as png and obj. Takes longer and a lot more space.", 40.0, |ui| l.switch(ui, "Pictures, models and sounds", &mut self.set.assets));
            l.between(ui);
            l.option(ui, "Give up after", "Stubborn apps need longer.", 240.0, |ui| {
                ui.set_max_width(240.0);
                l.choice(ui, &["3 min", "10 min", "30 min"], &mut self.set.limit);
            });
        });
        let was = self.set.updates;
        let said = self.newest.lock().unwrap().clone().filter(|_| self.set.updates == 1);
        let about = match said {
            Some(Ok(Some(v))) => format!("Version {v} is out. "),
            Some(Ok(None)) => "This is the newest one. ".into(),
            Some(Err(_)) => "Couldn't check for a newer one. ".into(),
            None => String::new(),
        };
        group(ui, "About", &mut |ui| {
            l.option(ui, "Look for updates", &(about.clone() + "Asks GitHub for the newest version when it opens. That's the only time it goes online."), 40.0, |ui| l.switch(ui, "Look for updates", &mut self.set.updates));
            l.between(ui);
            l.option(ui, concat!("unmeta ", env!("CARGO_PKG_VERSION")), "Only use it on apps you're allowed to look inside. Your files stay on this computer. unmeta is MIT, the emulator inside it (unicorn) is GPL 2, the fonts are Google Sans Flex and Code (OFL) and Hack (MIT), the icons are Phosphor (MIT).", 0.0, |_| {});
        });
        if self.set.updates != was && self.set.updates == 1 {
            self.check(ui.ctx());
        }
    }
}

/// one bar for the whole app, and what every color in it is
fn made_of(ui: &mut Ui, l: Look, p: &Inside) {
    ui.set_width(ui.available_width());
    ui.label(l.bold("What's in it", 14.0));
    ui.add_space(10.0);
    let all = p.kinds.iter().map(|k| k.1).sum::<u64>().max(1);
    let mut kinds: Vec<(usize, (usize, u64))> = p.kinds.iter().copied().enumerate().filter(|k| k.1.0 > 0).collect();
    kinds.sort_by_key(|k| std::cmp::Reverse(k.1.1));
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 10.0), Sense::hover());
    let room = r.width() - 2.0 * (kinds.len() - 1) as f32;
    let mut x = r.left();
    for (k, (_, n)) in &kinds {
        // even a tiny one can be seen
        let w = (room * *n as f32 / all as f32).max(3.0).min(r.right() - x);
        if w > 0.0 {
            ui.painter().rect_filled(Rect::from_min_size(pos2(x, r.top()), vec2(w, 10.0)), 3.0, l.part(*k));
        }
        x += w + 2.0;
    }
    ui.add_space(8.0);
    ui.spacing_mut().item_spacing.y = 0.0;
    for (k, (n, bytes)) in &kinds {
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
        let y = r.center().y;
        ui.painter().rect_filled(Rect::from_center_size(pos2(r.left() + 5.0, y), vec2(10.0, 10.0)), 3.0, l.part(*k));
        ui.painter().text(pos2(r.left() + 20.0, y), egui::Align2::LEFT_CENTER, inside::KINDS[*k], l.font(13.5), l.ink);
        let size = ui.painter().text(pos2(r.right(), y), egui::Align2::RIGHT_CENTER, engine::size(*bytes), l.font(13.0), l.ink);
        let count = format!("{n} file{}", if *n == 1 { "" } else { "s" });
        ui.painter().text(pos2(size.left().min(r.right() - 64.0) - 8.0, y), egui::Align2::RIGHT_CENTER, &count, l.font(13.0), l.dim);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, format!("{}, {count}, {}", inside::KINDS[*k], engine::size(*bytes))));
    }
    if !p.chips.is_empty() {
        ui.add_space(8.0);
        ui.add(egui::Label::new(l.text(&format!("Libraries for {}", p.chips.join(", ")), 13.0).color(l.dim)).wrap());
    }
}

/// winit can't take dropped files on wayland, only on x11, windows and mac. it goes with wayland when one of these is set, so that's
/// what we look at too
fn drops(linux: bool, var: impl Fn(&str) -> String) -> bool {
    !linux || ["WAYLAND_DISPLAY", "WAYLAND_SOCKET"].iter().all(|n| var(n).is_empty())
}

/// a folder the way people write it
fn short(p: &Path) -> String {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    match home.as_ref().and_then(|h| p.strip_prefix(h).ok()) {
        Some(rest) => Path::new("~").join(rest).display().to_string(),
        None => p.display().to_string(),
    }
}

/// ctrl or the mac one, however this system writes it
fn keys(ctx: &egui::Context, k: egui::Key) -> String {
    ctx.format_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, k))
}

/// the edge of a box with round corners, as points
fn around(r: Rect, round: f32) -> Vec<egui::Pos2> {
    let r2 = r.shrink(round);
    let turn = |c: egui::Pos2, from: f32| (0..=8).map(move |i| c + round * egui::Vec2::angled((from + i as f32 / 8.0) * std::f32::consts::FRAC_PI_2));
    let mut p: Vec<_> = turn(r2.right_bottom(), 0.0).chain(turn(r2.left_bottom(), 1.0)).chain(turn(r2.left_top(), 2.0)).chain(turn(r2.right_top(), 3.0)).collect();
    p.push(p[0]);
    p
}

/// opens a page in whatever browser they use
fn browse(page: &str) {
    let with = if cfg!(windows) { "explorer" } else if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    let _ = std::process::Command::new(with).arg(page).spawn();
}

/// every file in there with its size, biggest first
fn files_in(d: &Path) -> Result<Vec<(String, u64)>, String> {
    let (mut todo, mut out) = (vec![d.to_path_buf()], vec![]);
    while let Some(p) = todo.pop() {
        let bad = |e: std::io::Error| format!("{}: {e}", p.display());
        for f in std::fs::read_dir(&p).map_err(bad)? {
            let f = f.map_err(bad)?;
            let m = f.metadata().map_err(bad)?;
            if m.is_dir() {
                todo.push(f.path());
            } else {
                out.extend(f.path().strip_prefix(d).ok().map(|n| (n.display().to_string().replace('\\', "/"), m.len())));
            }
        }
    }
    out.sort_by_key(|x| std::cmp::Reverse(x.1));
    Ok(out)
}

impl eframe::App for App {
    fn save(&mut self, s: &mut dyn eframe::Storage) {
        self.set.save(s);
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        // only when the system didn't let us ask. it's named .part, so it doesn't look done either way
        if let Some(s) = &self.saving {
            s.stop();
            for _ in 0..40 {
                if s.now().end.is_some() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        }
        if let Some(v) = &mut self.viewer {
            v.save(&egui::Context::default());
        }
        self.clean();
        self.phone.clean(true);
        temp::done();
    }

    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        Color32::to_normalized_gamma_f32(self.look.bg)
    }

    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let dark = match self.set.theme {
            0 => ctx.system_theme().is_none_or(|t| t == egui::Theme::Dark),
            t => t == 2,
        };
        self.look = Look::new(dark, self.set.accent);
        self.look.apply(ctx);
        self.saved(ctx);
        self.tried_again(ctx);
        if ctx.input(|i| i.viewport().close_requested()) && !self.sure && (self.after.is_some() || self.lose().is_some()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            // it can be closed from the taskbar too, nobody would see the question then
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            self.leave(Then::Close, ctx);
        }
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if !dropped.is_empty() {
            self.leave(Then::Open(dropped), ctx);
        }
        if self.after.is_none() {
            if let Some(files) = self.phone.got() {
                self.leave(Then::Open(files), ctx);
            }
        }
        if self.asking.is_none() && self.after.is_none() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::O)) {
            self.pick(ctx);
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Q)) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let l = self.look;
        let fill = |x: i8, y: i8| egui::Frame::new().fill(l.bg).inner_margin(egui::Margin::symmetric(x, y));
        if cfg!(target_os = "macos") {
            top(ctx, l.bg);
        }
        egui::SidePanel::left("side").exact_width(72.0).resizable(false).show_separator_line(false).frame(fill(8, 0)).show(ctx, |ui| self.side(ui));
        let run = self.engine.as_ref().filter(|_| self.page == Page::App).map(|e| e.now()).filter(|r| r.state(self.unlocking) == engine::State::Done);
        let edge = if run.is_some() { fill(8, 8) } else { fill(24, 0) };
        egui::CentralPanel::default().frame(edge).show(ctx, |ui| {
            if let Some(run) = run {
                return self.done(ui, &run);
            }
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                // in the middle, a wide window would have it all stuck to the left
                let wide = ui.available_width();
                let at = Rect::from_min_size(ui.cursor().min + vec2(((wide - 760.0) / 2.0).max(0.0), 0.0), vec2(wide.min(760.0), ui.available_height()));
                ui.scope_builder(egui::UiBuilder::new().max_rect(at), |ui| {
                    if self.page != Page::Home {
                        ui.add_space(20.0);
                    }
                    match self.page {
                        Page::Home => self.home(ui),
                        Page::App => self.app(ui),
                        Page::Phone => self.phone.show(ui, l),
                        Page::Settings => self.settings(ui),
                    }
                });
            });
        });
        self.ask(ctx);
        self.drop_here(ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::State::*;

    /// nobody can see a mac in the tests, but what the strip asks the window for can be checked
    #[test]
    fn the_strip_moves_the_window() {
        let run = |full: bool, zoom: f32, events: Vec<Vec<egui::Event>>| {
            let ctx = egui::Context::default();
            ctx.set_zoom_factor(zoom);
            let (mut said, mut left) = (vec![], 0.0);
            for (n, events) in events.into_iter().enumerate() {
                let mut i = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0))), time: Some(n as f64 * 0.05), events, ..Default::default() };
                i.viewports.entry(egui::ViewportId::ROOT).or_default().fullscreen = Some(full);
                let out = ctx.run(i, |ctx| {
                    top(ctx, Color32::BLACK);
                    left = ctx.available_rect().top();
                });
                said.extend(out.viewport_output[&egui::ViewportId::ROOT].commands.clone());
            }
            (said, left)
        };
        let at = |y: f32| egui::Event::PointerMoved(pos2(300.0, y));
        let press = |y: f32, pressed| egui::Event::PointerButton { pos: pos2(300.0, y), button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        let drag = |y: f32| vec![vec![at(y)], vec![at(y)], vec![press(y, true)], vec![at(y + 9.0)], vec![at(y + 12.0)]];
        assert_eq!(run(false, 1.0, drag(10.0)), (vec![egui::ViewportCommand::StartDrag], 28.0));
        assert_eq!(run(false, 1.0, drag(200.0)), (vec![], 28.0));
        assert_eq!(run(true, 1.0, drag(10.0)), (vec![], 0.0));
        let twice = vec![vec![at(10.0)], vec![at(10.0)], vec![press(10.0, true)], vec![press(10.0, false)], vec![press(10.0, true)], vec![press(10.0, false)]];
        assert_eq!(run(false, 1.0, twice), (vec![egui::ViewportCommand::Maximized(true)], 28.0));
        assert!((run(false, 2.0, vec![vec![], vec![]]).1 - 14.0).abs() < 0.6);
    }

    #[test]
    fn dropping_only_where_it_works() {
        let with = |set: &'static str| move |n: &str| if n == set { "x".into() } else { String::new() };
        assert!(drops(true, with("DISPLAY")) && drops(false, with("WAYLAND_DISPLAY")));
        assert!(!drops(true, with("WAYLAND_DISPLAY")) && !drops(true, with("WAYLAND_SOCKET")));
    }

    #[test]
    fn asks_only_when_something_would_be_gone() {
        assert_eq!(loses(None, false, false), None);
        for s in [Looking, Broken, Looked, Which, Failed] {
            assert_eq!(loses(Some(s), false, false), None);
        }
        assert_eq!(loses(Some(Working), false, false), Some(Lose::Run));
        assert_eq!(loses(Some(Done), false, false), Some(Lose::Results));
        assert_eq!(loses(Some(Done), false, true), None);
        // saving it a second time, somewhere else
        assert_eq!(loses(Some(Done), true, false), Some(Lose::Saving));
        assert_eq!(loses(Some(Done), true, true), Some(Lose::Saving));
    }
}
