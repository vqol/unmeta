//! the window. drop an app in, see what's locked, unlock it, save it.
//! the engine is the same command line tool: this program starts itself again with the usual arguments, so a game that
//! goes wrong in there can't take the window down with it
#![cfg_attr(windows, windows_subsystem = "windows")]

mod engine;
mod look;
mod model;
mod phone;
mod viewer;

use eframe::egui::{self, vec2, Align, Color32, CornerRadius, Layout, RichText, Sense, Ui};
use engine::Engine;
use look::{Look, ACCENTS};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use unmeta::update;
use viewer::Viewer;

fn main() -> eframe::Result {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == engine::FLAG) {
        args.remove(0);
        unmeta::run(args);
        return Ok(());
    }
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../android/res/drawable-nodpi/mark.png")).unwrap_or_default();
    let view = egui::ViewportBuilder::default().with_title("unmeta").with_app_id("unmeta").with_inner_size([1120.0, 740.0]).with_min_inner_size([620.0, 480.0]).with_icon(icon);
    eframe::run_native("unmeta", eframe::NativeOptions { viewport: view, ..Default::default() }, Box::new(|cc| Ok(Box::new(App::new(cc, args.iter().map(PathBuf::from).collect())))))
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
    recent: Vec<Vec<PathBuf>>,
}

const MINUTES: [u64; 3] = [3, 10, 30];
const RECENT: usize = 12;

impl Settings {
    fn load(s: Option<&dyn eframe::Storage>) -> Settings {
        let num = |k: &str| s.and_then(|s| s.get_string(k)).and_then(|v| v.parse().ok()).unwrap_or(0);
        let recent = s.and_then(|s| s.get_string("recent")).unwrap_or_default();
        Settings {
            theme: num("theme").min(2),
            accent: num("accent").min(ACCENTS.len() - 1),
            limit: num("limit").min(2),
            readable: num("readable").min(1),
            assets: num("assets").min(1),
            source: num("source").min(1),
            updates: s.and_then(|s| s.get_string("updates")).is_none_or(|v| v != "0") as usize,
            recent: recent.lines().map(|l| l.split('\t').map(PathBuf::from).collect()).take(RECENT).collect(),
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
        s.set_string("recent", self.recent.iter().map(|f| f.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\t")).collect::<Vec<_>>().join("\n"));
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
    log: bool,
    steps: look::Steps,
    mark: egui::TextureHandle,
    /// where the engine puts the folder til it gets saved somewhere
    out: PathBuf,
    /// what's in there, biggest first
    inside: Vec<(String, u64)>,
    viewer: Option<Viewer>,
    any_locked: bool,
    /// what github said about a newer version. None = didn't ask, or no answer yet
    newest: Newest,
    phone: phone::Page,
}

type Newest = Arc<Mutex<Option<Result<Option<String>, String>>>>;

impl App {
    fn new(cc: &eframe::CreationContext, files: Vec<PathBuf>) -> App {
        look::fonts(&cc.egui_ctx);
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
            log: false,
            steps: look::Steps::default(),
            mark: cc.egui_ctx.load_texture("mark", pixels, egui::TextureOptions::LINEAR),
            out: std::env::temp_dir().join(format!("unmeta-{}", std::process::id())),
            inside: vec![],
            viewer: None,
            any_locked: true,
            newest: Newest::default(),
            phone: phone::Page::default(),
        };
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
        // the engine wants the library first
        files.sort_by_key(|f| (f.extension().is_none_or(|e| e != "so"), f.clone()));
        // copies from a phone are gone after this
        if !files.iter().any(|f| phone::is_ours(f)) {
            self.set.recent.retain(|r| *r != files);
            self.set.recent.insert(0, files.clone());
            self.set.recent.truncate(RECENT);
        }
        self.files = files;
        self.page = Page::App;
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
        self.engine = None; // or it'd still be writing
        self.inside.clear();
        self.viewer = None;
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
        self.note.clear();
        self.engine = Some(Engine::start(args, self.out.display().to_string(), ctx.clone()));
    }

    fn name(&self) -> String {
        self.files.first().and_then(|f| f.file_name()).map_or("app".into(), |n| n.to_string_lossy().into_owned())
    }

    fn pick(&mut self, ctx: &egui::Context) {
        if let Some(f) = rfd::FileDialog::new().add_filter("Apps", &["apk", "xapk", "apks", "apkm", "pck", "obb", "so", "dat"]).add_filter("Everything", &["*"]).pick_files() {
            self.open(f, ctx);
        }
    }

    fn save(&mut self) {
        let base = Path::new(&self.name()).file_stem().map_or("app".into(), |n| n.to_string_lossy().into_owned());
        let mut d = rfd::FileDialog::new().set_title("Where should the folder go?");
        if let Some(p) = self.files.first().filter(|f| !phone::is_ours(f)).and_then(|f| f.parent()) {
            d = d.set_directory(p);
        }
        let Some(at) = d.pick_folder() else { return };
        // never into something that's already there
        let to = (1..).map(|k| at.join(if k == 1 { format!("{base} code") } else { format!("{base} code {k}") })).find(|p| !p.exists()).unwrap();
        let copy = || self.inside.iter().try_for_each(|(n, _)| {
            let t = to.join(n);
            std::fs::create_dir_all(t.parent().unwrap())?;
            std::fs::copy(self.out.join(n), t).map(|_| ())
        });
        self.note = match copy() {
            Ok(_) => format!("Saved to {}", to.display()),
            Err(e) => {
                let _ = std::fs::remove_dir_all(&to); // don't leave half of it there
                format!("Couldn't save it: {e}")
            }
        };
    }

    // ---- pages

    fn side(&mut self, ui: &mut Ui) {
        let l = self.look;
        ui.add_space(18.0);
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            ui.image((self.mark.id(), vec2(34.0, 34.0)));
            ui.add_space(2.0);
            ui.label(l.bold("unmeta", 22.0));
        });
        ui.add_space(16.0);
        if l.button(ui, "Open an app", true, ui.available_width()).clicked() {
            self.pick(&ui.ctx().clone());
        }
        ui.add_space(8.0);
        if l.row(ui, "From a phone", self.page == Page::Phone).clicked() {
            self.page = Page::Phone;
        }
        ui.add_space(12.0);
        let new = match &*self.newest.lock().unwrap() {
            Some(Ok(Some(v))) if self.set.updates == 1 => Some(v.clone()),
            _ => None,
        };
        let bottom = if new.is_some() { 104.0 } else { 56.0 };
        let h = ui.available_height() - bottom;
        egui::ScrollArea::vertical().max_height(h).auto_shrink([false, false]).show(ui, |ui| {
            if !self.set.recent.is_empty() {
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    ui.label(l.text("Recent", 14.0).color(l.dim));
                });
            }
            ui.add_space(2.0);
            for files in self.set.recent.clone() {
                let here = self.page == Page::App && files == self.files;
                let name = files[0].file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
                let more = if files.len() > 1 { format!(" + {}", files.len() - 1) } else { String::new() };
                if l.row(ui, &format!("{name}{more}"), here).on_hover_text(files.iter().map(|f| f.display().to_string()).collect::<Vec<_>>().join("\n")).clicked() && !here {
                    self.open(files, &ui.ctx().clone());
                }
            }
        });
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            ui.add_space(12.0);
            if l.row(ui, "Settings", self.page == Page::Settings).clicked() {
                self.page = Page::Settings;
            }
            if let Some(v) = new {
                if l.row(ui, &format!("Get unmeta {v}"), true).clicked() {
                    browse(update::PAGE);
                }
            }
        });
    }

    fn home(&mut self, ui: &mut Ui) {
        let (l, hover) = (self.look, ui.input(|i| !i.raw.hovered_files.is_empty()));
        let r = ui.available_rect_before_wrap();
        let click = ui.allocate_rect(r, Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.painter().rect_filled(r, CornerRadius::same(36), if hover { look::mix(l.card, l.accent, 0.25) } else { l.card });
        let size = 128.0 + 14.0 * ui.ctx().animate_bool(click.id, hover);
        let field = egui::Rect::from_center_size(r.center() - vec2(0.0, 70.0), vec2(size, size));
        ui.painter().image(self.mark.id(), field, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
        let mid = r.center().x;
        ui.painter().text(egui::pos2(mid, r.center().y + 40.0), egui::Align2::CENTER_CENTER, if hover { "Let go" } else { "Drop an app here" }, l.bold_font(30.0), l.ink);
        ui.painter().text(egui::pos2(mid, r.center().y + 76.0), egui::Align2::CENTER_CENTER, "An apk, or all the split ones of an app together", l.font(16.0), l.dim);
        if click.clicked() {
            self.pick(&ui.ctx().clone());
        }
    }

    /// it worked. a short bit about it, and then all the room is for the files
    fn done(&mut self, ui: &mut Ui, run: &engine::Run) {
        let (l, ctx) = (self.look, ui.ctx().clone());
        if self.inside.is_empty() {
            self.inside = files_in(&self.out);
        }
        let mut v = self.viewer.take().unwrap_or_else(|| Viewer::new(self.out.clone(), &self.inside, &run.got, &ctx));
        let (head, sub) = run.words(engine::State::Done, self.any_locked, self.inside.iter().map(|x| x.1).sum());
        ui.horizontal(|ui| {
            ui.set_height(54.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if l.button(ui, "Save folder…", true, 0.0).clicked() {
                    self.save();
                }
                if l.quiet(ui, "Log").clicked() {
                    v.log(&run.log, &ctx);
                }
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.add(egui::Label::new(l.bold(&format!("{}: {}", self.name(), head.to_lowercase()), 22.0)).truncate());
                    let say = if self.note.is_empty() { l.text(&sub, 14.5).color(l.dim) } else { l.text(&self.note, 14.5).color(l.accent_text()) };
                    ui.add(egui::Label::new(say).truncate()).on_hover_text(&sub);
                });
            });
        });
        ui.add_space(8.0);
        v.show(ui, l);
        self.viewer = Some(v);
    }

    fn app(&mut self, ui: &mut Ui) {
        let l = self.look;
        let Some(run) = self.engine.as_ref().map(|e| e.now()) else { return };
        let ctx = ui.ctx().clone();
        ui.add_space(4.0);
        ui.label(l.bold(&self.name(), 26.0));
        let more = if self.files.len() > 1 { format!("{} files", self.files.len()) } else { String::new() };
        ui.label(l.text(&[run.made(), more].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(", "), 15.0).color(l.dim));
        ui.add_space(16.0);

        let state = run.state(self.unlocking);
        if state == engine::State::Looked {
            self.any_locked = !run.locked.is_empty();
        }
        let (head, sub) = run.words(state, self.any_locked, self.inside.iter().map(|x| x.1).sum());
        egui::Frame::new().fill(l.card).corner_radius(36.0).inner_margin(egui::Margin::symmetric(28, 26)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(l.bold(&head, 30.0));
            ui.add_space(4.0);
            ui.label(l.text(&sub, 16.0).color(l.dim));
            // only looking has no steps, and one that broke shows the furthest it got
            if self.unlocking && !run.steps.is_empty() && !run.plain {
                let step = match state {
                    engine::State::Done | engine::State::Which => run.steps.len(),
                    engine::State::Failed => run.furthest,
                    _ => run.step,
                };
                ui.add_space(20.0);
                self.steps.show(ui, l, &run.steps, step, state == engine::State::Working, state == engine::State::Failed);
            }
        });
        ui.add_space(14.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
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
                    if b(ui, "Copy log", true) {
                        ctx.copy_text(format!("unmeta log for {}\n{}", self.name(), run.log));
                        self.note = "Copied".into();
                    }
                    if b(ui, "Get the rest of its code", false) {
                        self.unlock(&["--skip-locked"], &ctx);
                    }
                    if b(ui, "Try again", false) {
                        self.unlock(&[], &ctx);
                    }
                }
                _ => {}
            }
        });
        if !self.note.is_empty() {
            ui.add_space(6.0);
            ui.label(l.text(&self.note, 15.0).color(l.accent_text()));
        }
        ui.add_space(12.0);
        if l.quiet(ui, if self.log { "Hide log" } else { "Show log" }).clicked() {
            self.log = !self.log;
        }
        if self.log {
            egui::Frame::new().fill(l.card).corner_radius(20.0).inner_margin(egui::Margin::same(16)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(egui::Label::new(RichText::new(&run.log).monospace().size(12.5).color(l.dim)).selectable(true).wrap());
            });
        }
        ui.add_space(24.0);
    }

    fn settings(&mut self, ui: &mut Ui) {
        let l = self.look;
        ui.add_space(4.0);
        ui.label(l.bold("Settings", 32.0));
        ui.add_space(14.0);
        let card = |ui: &mut Ui, title: &str, about: &str, body: &mut dyn FnMut(&mut Ui)| {
            egui::Frame::new().fill(l.card).corner_radius(28.0).inner_margin(egui::Margin::symmetric(22, 18)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(l.bold(title, 18.0));
                if !about.is_empty() {
                    ui.label(l.text(about, 14.5).color(l.dim));
                }
                ui.add_space(10.0);
                body(ui);
            });
            ui.add_space(12.0);
        };
        card(ui, "Theme", "", &mut |ui| l.choice(ui, &["System", "Light", "Dark"], &mut self.set.theme));
        card(ui, "Accent color", "", &mut |ui| l.accents(ui, &mut self.set.accent));
        card(ui, "Give up after", "Stubborn apps need longer.", &mut |ui| l.choice(ui, &["3 min", "10 min", "30 min"], &mut self.set.limit));
        card(ui, "Readable code", "Also saves the code as text: java listings, and for unity games every class with where its code is. Takes longer and more space.", &mut |ui| l.choice(ui, &["Off", "On"], &mut self.set.readable));
        card(ui, "Source code", "Turns the code back into something you can read: .java files with jadx, and .cs files with ghidra for Unity games. The installer gets those two for you. Big games can take half an hour.", &mut |ui| l.choice(ui, &["Off", "On"], &mut self.set.source));
        card(ui, "Pictures, models and sounds", "Also saves what the app shows and plays. Unity games have theirs packed, those come out as png and obj. Takes longer and a lot more space.", &mut |ui| l.choice(ui, &["Off", "On"], &mut self.set.assets));
        let was = self.set.updates;
        card(ui, "Updates", "Asks GitHub for the newest version when it opens. That's the only time it goes online.", &mut |ui| l.choice(ui, &["Off", "On"], &mut self.set.updates));
        if self.set.updates != was && self.set.updates == 1 {
            self.check(ui.ctx());
        }
        let said = self.newest.lock().unwrap().clone().filter(|_| self.set.updates == 1);
        let about = match said {
            Some(Ok(Some(v))) => format!("Version {v} is out. "),
            Some(Ok(None)) => "This is the newest one. ".into(),
            Some(Err(_)) => "Couldn't check for a newer one. ".into(),
            None => String::new(),
        };
        card(ui, concat!("unmeta ", env!("CARGO_PKG_VERSION")), &(about + "Only use it on apps you're allowed to look inside. Your files stay on this computer. unmeta is MIT, the emulator inside it (unicorn) is GPL 2, the fonts are Google Sans Flex and Code (OFL) and Hack (MIT), the icons are Phosphor (MIT)."), &mut |_| {});
    }
}

/// opens a page in whatever browser they use
fn browse(page: &str) {
    let with = if cfg!(windows) { "explorer" } else if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    let _ = std::process::Command::new(with).arg(page).spawn();
}

/// every file in there with its size, biggest first
fn files_in(d: &Path) -> Vec<(String, u64)> {
    let (mut todo, mut out) = (vec![d.to_path_buf()], vec![]);
    while let Some(p) = todo.pop() {
        for f in std::fs::read_dir(p).into_iter().flatten().flatten() {
            match f.metadata() {
                Ok(m) if m.is_dir() => todo.push(f.path()),
                Ok(m) => out.extend(f.path().strip_prefix(d).ok().map(|n| (n.display().to_string().replace('\\', "/"), m.len()))),
                _ => {}
            }
        }
    }
    out.sort_by_key(|x| std::cmp::Reverse(x.1));
    out
}

impl eframe::App for App {
    fn save(&mut self, s: &mut dyn eframe::Storage) {
        self.set.save(s);
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.clean();
        self.phone.clean(true);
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
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if !dropped.is_empty() {
            self.open(dropped, ctx);
        }
        if let Some(files) = self.phone.got() {
            self.clean(); // the old copy can still be in use
            self.open(files, ctx);
            self.phone.clean(false);
        }
        let fill = |c: Color32, x: i8, y: i8| egui::Frame::new().fill(c).inner_margin(egui::Margin::symmetric(x, y));
        egui::SidePanel::left("side").exact_width(236.0).resizable(false).show_separator_line(false).frame(fill(self.look.bg, 14, 0)).show(ctx, |ui| self.side(ui));
        egui::CentralPanel::default().frame(fill(self.look.bg, 16, 16)).show(ctx, |ui| match self.page {
            Page::Home => self.home(ui),
            p => {
                let run = self.engine.as_ref().map(|e| e.now()).filter(|r| p == Page::App && r.state(self.unlocking) == engine::State::Done);
                if let Some(run) = run {
                    return self.done(ui, &run);
                }
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.set_max_width(ui.available_width().min(760.0));
                    match p {
                        Page::App => self.app(ui),
                        Page::Phone => self.phone.show(ui, self.look),
                        _ => self.settings(ui),
                    }
                });
            }
        });
    }
}
