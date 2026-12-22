//! apps straight off a phone. everything adb does can take seconds, so it all happens on threads and this only shows what they said
use crate::look::Look;
use eframe::egui::{self, vec2, CornerRadius, Sense, Ui};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use unmeta::adb::{self, Adb, Known, Phone};

#[derive(Default)]
struct Now {
    adb: Option<Adb>,
    /// why there's nothing to show
    broken: Option<String>,
    phones: Option<Vec<Phone>>,
    /// the phone these are from
    apps: Option<(String, Result<Vec<String>, String>)>,
    /// not here now, but they were before. with where they are when they're on this wifi
    before: Vec<(Known, Option<String>)>,
    looking: bool,
    joining: bool,
    /// just connected to this one, so that's the one they want
    joined: Option<String>,
    note: String,
    /// this app, bytes so far, bytes in all
    copying: Option<(String, u64, u64)>,
    stop: bool,
    got: Option<Vec<PathBuf>>,
}

#[derive(Default)]
pub struct Page {
    now: Arc<Mutex<Now>>,
    on: Option<String>,
    address: String,
    code: String,
    find: String,
    last: Option<Instant>,
    copies: usize,
}

/// where the apps go til another one gets opened
fn place(n: usize) -> PathBuf {
    std::env::temp_dir().join(format!("unmeta-{}-phone-{n}", std::process::id()))
}

pub fn is_ours(p: &std::path::Path) -> bool {
    p.starts_with(std::env::temp_dir()) && p.parent().and_then(|d| d.file_name()).is_some_and(|n| n.to_string_lossy().starts_with(&format!("unmeta-{}-phone-", std::process::id())))
}

impl Page {
    /// deletes every copy but the newest, or all of them
    pub fn clean(&self, all: bool) {
        if all {
            self.now.lock().unwrap().stop = true;
            // adb takes a moment to let go of the file
            for _ in 0..50 {
                if self.now.lock().unwrap().copying.is_none() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        (0..self.copies + all as usize).for_each(|n| {
            let _ = std::fs::remove_dir_all(place(n));
        });
    }

    /// the apks, once they're all here
    pub fn got(&mut self) -> Option<Vec<PathBuf>> {
        self.now.lock().unwrap().got.take()
    }

    fn look(&mut self, ctx: &egui::Context) {
        let mut n = self.now.lock().unwrap();
        if n.looking || self.last.is_some_and(|t| t.elapsed() < Duration::from_secs(2)) {
            return ctx.request_repaint_after(Duration::from_millis(500));
        }
        n.looking = true;
        self.last = Some(Instant::now());
        let (now, ctx, on, adb, had) = (self.now.clone(), ctx.clone(), self.on.clone(), n.adb.clone(), n.apps.as_ref().map(|a| a.0.clone()));
        std::thread::spawn(move || {
            let adb = adb.map_or_else(Adb::find, Ok);
            let phones = adb.as_ref().map_err(Clone::clone).and_then(|a| a.phones());
            // the list of apps only when it's another phone than before
            let on = phones.as_ref().ok().and_then(|p| picked(p, on.as_deref()));
            let apps = match (&adb, &on) {
                (Ok(a), Some(s)) if had.as_ref() != Some(s) => Some((s.clone(), a.apps(s))),
                _ => None,
            };
            if let (Ok(a), Some(_), Some(p)) = (&adb, &apps, phones.as_ref().ok().and_then(|p| p.iter().find(|p| Some(&p.serial) == on.as_ref()))) {
                a.remember(p);
            }
            let here = phones.as_deref().unwrap_or_default();
            let mut before: Vec<_> = adb::known().into_iter().filter(|k| !here.iter().any(|p| k.is(p))).map(|k| (k, None)).collect();
            if let (Ok(a), false) = (&adb, before.is_empty()) {
                let near = a.near();
                before.iter_mut().for_each(|(k, at)| *at = near.iter().find(|n| n.0 == k.id).map(|n| n.1.clone()));
            }
            let mut n = now.lock().unwrap();
            n.before = before;
            if apps.is_some() || on.is_none() {
                n.apps = apps;
            }
            n.adb = adb.ok();
            (n.phones, n.broken) = match phones {
                Ok(p) => (Some(p), None),
                Err(e) => (None, Some(e)),
            };
            n.looking = false;
            ctx.request_repaint();
        });
    }

    fn join(&mut self, ctx: &egui::Context) {
        let mut n = self.now.lock().unwrap();
        let Some(adb) = n.adb.clone().filter(|_| !n.joining) else { return };
        n.joining = true;
        n.note = "Connecting…".into();
        let (now, ctx, at, code) = (self.now.clone(), ctx.clone(), self.address.clone(), std::mem::take(&mut self.code));
        std::thread::spawn(move || {
            let note = if code.trim().is_empty() { adb.connect(&at).map(|_| (Some(at.trim().to_string()), "Connected.")) } else {
                adb.pair(&at, &code).map(|a| if a.is_some() { (a, "Paired and connected.") } else { (None, "Paired. Now put in the other address, the one on the wireless debugging page itself, without a code.") })
            };
            let mut n = now.lock().unwrap();
            (n.joined, n.note) = note.map_or_else(|e| (None, crate::engine::sentence(&e)), |(at, s)| (at, s.into()));
            n.joining = false;
            ctx.request_repaint();
        });
    }

    fn copy(&mut self, app: &str, on: &str, ctx: &egui::Context) {
        let mut n = self.now.lock().unwrap();
        let Some(adb) = n.adb.clone().filter(|_| n.copying.is_none()) else { return };
        n.copying = Some((app.into(), 0, 0));
        n.stop = false;
        n.note.clear();
        self.copies += 1;
        let (now, ctx, app, on, to) = (self.now.clone(), ctx.clone(), app.to_string(), on.to_string(), place(self.copies));
        std::thread::spawn(move || {
            let r = adb.pull(&on, &app, &to, &mut |a, b| {
                let mut n = now.lock().unwrap();
                n.copying = Some((app.clone(), a, b));
                ctx.request_repaint();
                !n.stop
            });
            let mut n = now.lock().unwrap();
            n.copying = None;
            match r {
                // stopped right when it got done
                Ok(_) if n.stop => {
                    let _ = std::fs::remove_dir_all(&to);
                }
                Ok(f) => n.got = Some(f),
                Err(_) if n.stop => {}
                Err(e) => n.note = crate::engine::sentence(&e),
            }
            ctx.request_repaint();
        });
    }

    pub fn show(&mut self, ui: &mut Ui, l: Look) {
        let ctx = ui.ctx().clone();
        let copying = self.now.lock().unwrap().copying.clone();
        ui.add_space(4.0);
        ui.label(l.bold("From a phone", 32.0));
        ui.add_space(14.0);
        if let Some((app, n, all)) = copying {
            card(ui, l, |ui| {
                ui.label(l.bold(&format!("Copying {app}"), 22.0));
                let mb = |n: u64| n / 1_000_000;
                ui.label(l.text(&if all > 0 { format!("{} of {} MB", mb(n), mb(all)) } else { format!("{} MB", mb(n)) }, 15.0).color(l.dim));
                ui.add_space(12.0);
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
                ui.painter().rect_filled(r, CornerRadius::same(4), l.high);
                let part = if all > 0 { (n as f32 / all as f32).clamp(0.0, 1.0) } else { 0.0 };
                ui.painter().rect_filled(egui::Rect::from_min_size(r.min, vec2((r.width() * part).max(8.0), 8.0)), CornerRadius::same(4), l.accent);
            });
            if l.button(ui, "Stop", false, 0.0).clicked() {
                self.now.lock().unwrap().stop = true;
            }
            return;
        }
        self.look(&ctx);
        let (broken, phones, apps, joining, note, before) = {
            let n = self.now.lock().unwrap();
            (n.broken.clone(), n.phones.clone(), n.apps.clone(), n.joining, n.note.clone(), n.before.clone())
        };
        if let Some(e) = broken {
            return card(ui, l, |ui| {
                ui.label(l.bold("Can't look for phones", 18.0));
                ui.label(l.text(&crate::engine::sentence(&e), 14.5).color(l.dim));
            });
        }
        if let Some(at) = phones.as_ref().and_then(|p| self.now.lock().unwrap().joined.take_if(|a| p.iter().any(|p| p.serial == *a))) {
            self.on = Some(at);
            self.last = None;
        }
        let on = phones.as_ref().and_then(|p| picked(p, self.on.as_deref()));
        // stays on this one when another shows up
        if on.is_some() {
            self.on = on.clone();
        }
        card(ui, l, |ui| match phones.as_deref() {
            None => drop(ui.label(l.text("Looking for phones…", 15.0).color(l.dim))),
            Some([]) => {
                ui.label(l.bold("No phone here yet", 18.0));
                ui.label(l.text("Plug in an Android phone. It needs USB debugging: open its settings, about phone, tap the build number 7 times. After that it's in developer options.", 14.5).color(l.dim));
            }
            Some(all) => for p in all {
                let name = if p.name == p.serial { p.name.clone() } else { format!("{}, {}", p.name, p.serial) };
                match &p.wait {
                    None => if l.row(ui, &name, on.as_ref() == Some(&p.serial)).clicked() {
                        self.on = Some(p.serial.clone());
                        self.last = None;
                    },
                    Some(w) => {
                        ui.label(l.bold(&name, 15.0));
                        ui.label(l.text(&crate::engine::sentence(w), 14.5).color(l.dim));
                    }
                }
            },
        });
        if !before.is_empty() {
            card(ui, l, |ui| {
                ui.label(l.text("Here before", 14.0).color(l.dim));
                for (k, near) in &before {
                    let name = if k.name == k.id { k.id.clone() } else { format!("{}, {}", k.name, k.id) };
                    // not shouting into the wifi? the old address can still be right
                    match near.as_ref().or(k.at.as_ref()) {
                        Some(at) => if l.row(ui, &format!("{name}{}", if near.is_some() { "  ·  on this wifi" } else { "" }), false).on_hover_text(format!("Connect to {at}")).clicked() {
                            self.address = at.clone();
                            self.code.clear();
                            self.join(&ctx);
                            self.last = None;
                        },
                        None => {
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                ui.add_space(13.0);
                                ui.label(l.text(&name, 15.0).color(l.dim)).on_hover_text("Plug it in, or turn on wireless debugging on it");
                            });
                        }
                    }
                }
            });
        }
        let field = |ui: &mut Ui, s: &mut String, hint: &str, w: f32| ui.add(egui::TextEdit::singleline(s).hint_text(egui::RichText::new(hint).color(l.dim)).font(l.font(15.0)).margin(egui::Margin::symmetric(14, 11)).background_color(l.high).desired_width(w));
        // with one already here this only takes up room
        egui::CollapsingHeader::new(l.text("Over wifi", 15.0).color(l.dim)).id_salt("wifi").default_open(false).open(phones.as_ref().is_some_and(|p| p.is_empty()).then_some(true)).show_unindented(ui, |ui| card(ui, l, |ui| {
            ui.label(l.text("On the phone: developer options, wireless debugging. The first time, tap \"pair with code\" and put in both. After that only the address, without a code.", 14.5).color(l.dim));
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                let a = field(ui, &mut self.address, "192.168.1.5:37000", 220.0);
                let b = field(ui, &mut self.code, "Code", 90.0);
                let enter = (a.lost_focus() || b.lost_focus()) && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (l.button(ui, "Connect", !joining, 0.0).clicked() || enter) && !self.address.trim().is_empty() {
                    self.join(&ctx);
                    self.last = None;
                }
            });
        }));
        if !note.is_empty() {
            ui.label(l.text(&note, 15.0).color(l.accent_text()));
        }
        ui.add_space(10.0);
        match (on, apps) {
            (Some(on), Some((from, Ok(all)))) if from == on => {
                field(ui, &mut self.find, &format!("Find one of {} apps", all.len()), ui.available_width() - 28.0);
                ui.add_space(8.0);
                let find = self.find.to_lowercase();
                for a in all.iter().filter(|a| a.to_lowercase().contains(find.trim())) {
                    if l.row(ui, a, false).clicked() {
                        self.copy(a, &on, &ctx);
                    }
                }
            }
            (Some(on), Some((from, Err(e)))) if from == on => drop(ui.label(l.text(&crate::engine::sentence(&e), 15.0).color(l.dim))),
            (Some(_), _) => drop(ui.label(l.text("Asking what's installed…", 15.0).color(l.dim))),
            _ if phones.is_some_and(|p| p.iter().filter(|p| p.wait.is_none()).count() > 1) => drop(ui.label(l.text("Which one? Click it.", 15.0).color(l.dim))),
            _ => {}
        }
        ui.add_space(24.0);
    }
}

/// the one they clicked, or the only one that's ready
fn picked(all: &[Phone], on: Option<&str>) -> Option<String> {
    let mut ready = all.iter().filter(|p| p.wait.is_none());
    ready.clone().find(|p| Some(p.serial.as_str()) == on).or_else(|| ready.next().filter(|_| all.len() == 1)).map(|p| p.serial.clone())
}

fn card(ui: &mut Ui, l: Look, body: impl FnOnce(&mut Ui)) {
    egui::Frame::new().fill(l.card).corner_radius(28.0).inner_margin(egui::Margin::symmetric(22, 18)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        body(ui);
    });
    ui.add_space(12.0);
}
