//! the look: greys with a bit of the accent in them, sizes for a mouse and not a thumb, the logo's blues where something matters
use eframe::egui::{self, pos2, vec2, Color32, CornerRadius, FontFamily, FontId, Rect, Response, RichText, Sense, Stroke, Ui};
use crate::engine::Step;
use std::sync::Arc;

/// white words go on these, so none of them can be any lighter. `every_button_can_be_read` checks
pub const ACCENTS: [(&str, [u8; 3]); 7] = [
    ("Blue", [0x19, 0x70, 0xea]),
    ("Teal", [0x09, 0x82, 0x82]),
    ("Green", [0x2c, 0x85, 0x3b]),
    ("Amber", [0xa9, 0x65, 0x00]),
    ("Red", [0xd0, 0x44, 0x2d]),
    ("Pink", [0xc2, 0x33, 0x7f]),
    ("Purple", [0x6a, 0x4b, 0xe0]),
];

#[derive(Clone, Copy, Default)]
pub struct Look {
    pub dark: bool,
    pub accent: Color32,
    pub bg: Color32,
    pub card: Color32,
    pub high: Color32,
    /// behind the code. the quietest one, that's what gets read
    pub code: Color32,
    /// thin lines between things
    pub line: Color32,
    pub ink: Color32,
    pub dim: Color32,
    pub good: Color32,
    pub bad: Color32,
}

/// phosphor icons (mit), only the ones in here are in the font. more = `pyftsubset Phosphor.ttf --unicodes=..`
pub mod icon {
    pub const HOME: char = '\u{e2c2}';
    pub const PHONE: char = '\u{e1e0}';
    pub const GEAR: char = '\u{e272}';
    pub const FOLDER: char = '\u{e24a}';
    pub const FOLDER_OPEN: char = '\u{e256}';
    pub const OPEN: char = '\u{e25e}';
    pub const FILE: char = '\u{e230}';
    pub const CODE: char = '\u{e914}';
    pub const TEXT: char = '\u{e23a}';
    pub const IMAGE: char = '\u{ea24}';
    pub const SOUND: char = '\u{ea20}';
    pub const CUBE: char = '\u{e1da}';
    pub const CHIP: char = '\u{e610}';
    pub const DATA: char = '\u{e1de}';
    pub const FIND: char = '\u{e30c}';
    pub const CLOSE: char = '\u{e4f6}';
    pub const SAVE: char = '\u{e20c}';
    pub const UNLOCKED: char = '\u{e300}';
    pub const LOCKED: char = '\u{e2fe}';
    pub const CHECK: char = '\u{e184}';
    pub const APP: char = '\u{e390}';
    pub const ANDROID: char = '\u{e008}';
    pub const RIGHT: char = '\u{e13a}';
    pub const DOWN: char = '\u{e136}';
    pub const WARN: char = '\u{e4e2}';
    pub const UP: char = '\u{e13c}';
    pub const NEWER: char = '\u{e4c0}';
    pub const GONE: char = '\u{e704}';
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

const BOLD: &str = "bold";
const ICONS: &str = "icons";

/// more = for letters none of ours have
pub fn fonts(more: Vec<egui::FontData>) -> egui::FontDefinitions {
    let mut f = egui::FontDefinitions::default();
    for (name, bytes) in [("regular", &include_bytes!("../assets/regular.ttf")[..]), (BOLD, &include_bytes!("../assets/bold.ttf")[..]), ("code", &include_bytes!("../assets/code.ttf")[..]), (ICONS, &include_bytes!("../assets/icons.ttf")[..])] {
        f.font_data.insert(name.into(), Arc::new(egui::FontData::from_static(bytes)));
    }
    let rest = f.families[&FontFamily::Proportional].clone();
    f.families.get_mut(&FontFamily::Proportional).unwrap().insert(0, "regular".into());
    f.families.get_mut(&FontFamily::Monospace).unwrap().insert(0, "code".into());
    f.families.insert(FontFamily::Name(ICONS.into()), vec![ICONS.into()]);
    f.families.insert(FontFamily::Name(BOLD.into()), [vec![BOLD.to_string()], rest].concat());
    for (i, d) in more.into_iter().enumerate() {
        f.font_data.insert(format!("more{i}"), Arc::new(d));
        f.families.iter_mut().filter(|x| *x.0 != FontFamily::Name(ICONS.into())).for_each(|x| x.1.push(format!("more{i}")));
    }
    f
}

impl Look {
    pub fn new(dark: bool, accent: usize) -> Look {
        let [r, g, b] = ACCENTS[accent].1;
        let accent = Color32::from_rgb(r, g, b);
        // egui's own hsv is linear, android's isn't, and these numbers came from there
        let (r, g, b) = (r as f32, g as f32, b as f32);
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let d = (max - min).max(1.0);
        let hue = if max == r { ((g - b) / d).rem_euclid(6.0) } else if max == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 } / 6.0;
        let t = |s: f32, v: f32| {
            let c = |n: f32| {
                let k = (n + hue * 6.0) % 6.0;
                ((v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)) * 255.0).round() as u8
            };
            Color32::from_rgb(c(5.0), c(3.0), c(1.0))
        };
        let pick = |d, l| if dark { d } else { l };
        Look {
            dark,
            accent,
            bg: pick(t(0.42, 0.105), t(0.022, 0.965)),
            card: pick(t(0.38, 0.145), t(0.0, 1.0)),
            high: pick(t(0.34, 0.205), t(0.045, 0.925)),
            code: pick(t(0.46, 0.075), t(0.0, 1.0)),
            line: pick(t(0.32, 0.205), t(0.05, 0.885)),
            ink: pick(t(0.04, 0.94), t(0.55, 0.14)),
            dim: pick(t(0.16, 0.68), t(0.28, 0.42)),
            good: pick(Color32::from_rgb(0x6f, 0xd3, 0x9a), Color32::from_rgb(0x1b, 0x7a, 0x46)),
            bad: pick(Color32::from_rgb(0xff, 0x8f, 0x7a), Color32::from_rgb(0xb8, 0x33, 0x1c)),
        }
    }

    pub fn apply(&self, ctx: &egui::Context) {
        let mut v = if self.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        v.override_text_color = Some(self.ink);
        v.panel_fill = self.bg;
        v.window_fill = self.card;
        v.selection.bg_fill = mix(self.accent, self.bg, 0.5);
        v.extreme_bg_color = self.card;
        for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
            w.corner_radius = self.round(12);
        }
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, self.line);
        v.selection.stroke.color = self.accent_text();
        ctx.set_visuals(v);
        ctx.style_mut(|s| {
            s.interaction.selectable_labels = false;
            s.spacing.scroll = egui::style::ScrollStyle::thin();
        });
    }

    /// the accent, so it can be read on the background
    pub fn accent_text(&self) -> Color32 {
        if self.dark { mix(self.accent, Color32::WHITE, 0.45) } else { mix(self.accent, Color32::BLACK, 0.1) }
    }

    pub fn font(&self, size: f32) -> FontId {
        FontId::proportional(size)
    }

    pub fn bold_font(&self, size: f32) -> FontId {
        FontId::new(size, FontFamily::Name(BOLD.into()))
    }

    pub fn text(&self, s: &str, size: f32) -> RichText {
        RichText::new(s).size(size).color(self.ink)
    }

    pub fn bold(&self, s: &str, size: f32) -> RichText {
        RichText::new(s).font(self.bold_font(size)).color(self.ink)
    }

    /// corners. 9 = a row, 12 = something you press or type in, 18 = a card
    pub fn round(&self, n: u8) -> CornerRadius {
        CornerRadius::same(n)
    }

    pub fn icon(&self, ui: &Ui, at: egui::Pos2, i: char, size: f32, c: Color32) {
        ui.painter().text(at, egui::Align2::CENTER_CENTER, i, FontId::new(size, FontFamily::Name(ICONS.into())), c);
    }

    pub fn card(&self) -> egui::Frame {
        egui::Frame::new().fill(self.card).stroke(Stroke::new(1.0_f32, self.line)).corner_radius(self.round(18)).inner_margin(egui::Margin::same(20))
    }

    /// background for something you can press
    pub fn press(&self, ui: &Ui, r: &Response, base: Color32) -> Color32 {
        let t = ui.ctx().animate_bool(r.id, r.hovered() || r.has_focus()) * 0.07 + if r.is_pointer_button_down_on() { 0.07 } else { 0.0 };
        self.pressed(base, t)
    }

    fn pressed(&self, base: Color32, t: f32) -> Color32 {
        // darker behind white words, lighter would make them hard to read
        mix(base, if base == self.accent { Color32::BLACK } else { self.ink }, t)
    }

    /// a line around what the keyboard is on
    pub fn ring(&self, ui: &Ui, r: Rect, resp: &Response, round: CornerRadius) {
        if resp.has_focus() {
            ui.painter().rect_stroke(r, round, Stroke::new(2.0_f32, self.accent_text()), egui::StrokeKind::Outside);
        }
    }

    /// width 0 = as wide as the words
    pub fn button(&self, ui: &mut Ui, s: &str, main: bool, width: f32) -> Response {
        self.push(ui, None, s, "", main, width)
    }

    /// keys = the shortcut for it, goes behind the words
    pub fn push(&self, ui: &mut Ui, i: Option<char>, s: &str, keys: &str, main: bool, width: f32) -> Response {
        let color = if main { Color32::WHITE } else { self.ink };
        let g = ui.painter().layout_no_wrap(s.into(), self.bold_font(14.0), color);
        let k = ui.painter().layout_no_wrap(keys.into(), self.font(12.0), color);
        let (before, after) = (if i.is_some() { 24.0 } else { 0.0 }, if keys.is_empty() { 0.0 } else { k.size().x + 12.0 });
        let inside = before + g.size().x + after;
        let (r, resp) = ui.allocate_exact_size(vec2(width.max(inside + 32.0), 36.0), Sense::click());
        let base = if main { self.accent } else { self.high };
        ui.painter().rect_filled(r, self.round(12), self.press(ui, &resp, base));
        self.ring(ui, r.expand(1.0), &resp, self.round(12));
        let x = r.center().x - inside / 2.0;
        if let Some(i) = i {
            self.icon(ui, pos2(x + 8.0, r.center().y), i, 17.0, color);
        }
        ui.painter().galley(pos2(x + before, r.center().y - g.size().y / 2.0), g, color);
        ui.painter().galley(pos2(x + inside - k.size().x, r.center().y - k.size().y / 2.0), k, color);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, s));
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    }

    /// just words you can press
    pub fn quiet(&self, ui: &mut Ui, s: &str) -> Response {
        let g = ui.painter().layout_no_wrap(s.into(), self.font(14.0), Color32::PLACEHOLDER);
        let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 24.0, 32.0), Sense::click());
        let over = resp.hovered() || resp.has_focus();
        if over {
            ui.painter().rect_filled(r, self.round(12), self.press(ui, &resp, self.high));
        }
        self.ring(ui, r, &resp, self.round(12));
        ui.painter().galley(r.center() - g.size() / 2.0, g, if over { self.ink } else { self.dim });
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, s));
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    }

    /// a small round one with only an icon, name is for the tooltip and screen readers
    pub fn small(&self, ui: &mut Ui, i: char, name: &str) -> Response {
        let (r, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
        if resp.hovered() || resp.has_focus() {
            ui.painter().rect_filled(r, self.round(9), self.press(ui, &resp, self.high));
        }
        self.icon(ui, r.center(), i, 15.0, if resp.hovered() { self.ink } else { self.dim });
        self.ring(ui, r, &resp, self.round(9));
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
        resp.on_hover_text(name).on_hover_cursor(egui::CursorIcon::PointingHand)
    }

    /// the color of one of `inside::KINDS`, in the order they are there. from the logo, so not from the accent
    pub fn part(&self, k: usize) -> Color32 {
        let [r, g, b] = [[0x36, 0x8c, 0xff], [0x7a, 0x6c, 0xf5], [0x2f, 0xc4, 0xdb], [0xe0, 0x7f, 0xb8], [0xe3, 0xa4, 0x4f], [0x4f, 0xb9, 0x84], [0x86, 0x90, 0xa3]][k % 7];
        Color32::from_rgb(r, g, b)
    }

    /// how far something is, 0 to 1
    pub fn bar(&self, ui: &mut Ui, part: f32, wide: f32) {
        let (r, resp) = ui.allocate_exact_size(vec2(wide, 6.0), Sense::hover());
        ui.painter().rect_filled(r, self.round(3), mix(self.high, self.ink, 0.1));
        ui.painter().rect_filled(Rect::from_min_size(r.min, vec2((wide * part.clamp(0.0, 1.0)).max(6.0), 6.0)), self.round(3), self.accent_text());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ProgressIndicator, true, format!("{}%", (part * 100.0) as u32)));
    }

    /// one place to go in the strip on the left
    pub fn place(&self, ui: &mut Ui, i: char, s: &str, on: bool) -> Response {
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::click());
        let c = if on { self.accent_text() } else if resp.hovered() || resp.has_focus() { self.ink } else { self.dim };
        let back = Rect::from_center_size(r.center_top() + vec2(0.0, 16.0), vec2(44.0, 28.0));
        if on || resp.hovered() || resp.has_focus() {
            ui.painter().rect_filled(back, CornerRadius::same(14), if on { mix(self.bg, self.accent, 0.22) } else { self.high });
        }
        self.ring(ui, back, &resp, CornerRadius::same(14));
        self.icon(ui, back.center(), i, 20.0, c);
        ui.painter().text(pos2(r.center().x, r.top() + 40.0), egui::Align2::CENTER_CENTER, s, self.font(11.5), c);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, s));
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    }

    /// a word about how something went
    pub fn chip(&self, ui: &mut Ui, i: char, s: &str, c: Color32) -> Response {
        let g = ui.painter().layout_no_wrap(s.into(), self.bold_font(12.0), c);
        let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 32.0, 22.0), Sense::hover());
        ui.painter().rect_filled(r, CornerRadius::same(11), mix(self.bg, c, 0.14));
        self.icon(ui, pos2(r.left() + 14.0, r.center().y), i, 13.0, c);
        ui.painter().galley(pos2(r.left() + 24.0, r.center().y - g.size().y / 2.0), g, c);
        resp
    }

    /// one line in a list
    pub fn row(&self, ui: &mut Ui, s: &str, on: bool) -> Response {
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
        if on || resp.hovered() || resp.has_focus() {
            ui.painter().rect_filled(r, self.round(12), self.press(ui, &resp, self.high));
        }
        self.ring(ui, r, &resp, self.round(12));
        let mut job = egui::text::LayoutJob::simple_singleline(s.into(), if on { self.bold_font(14.0) } else { self.font(14.0) }, self.ink);
        job.wrap = egui::text::TextWrapping::truncate_at_width(r.width() - 24.0);
        let g = ui.fonts(|f| f.layout_job(job));
        ui.painter().galley(pos2(r.left() + 12.0, r.center().y - g.size().y / 2.0), g, self.ink);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, s));
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    }

    /// one of a few, all visible
    pub fn choice(&self, ui: &mut Ui, names: &[&str], now: &mut usize) {
        let (all, me) = ui.allocate_exact_size(vec2(ui.available_width().min(360.0), 36.0), Sense::hover());
        ui.painter().rect_filled(all, self.round(12), self.high);
        let w = (all.width() - 6.0) / names.len() as f32;
        for (i, s) in names.iter().enumerate() {
            let r = Rect::from_min_size(all.min + vec2(3.0 + w * i as f32, 3.0), vec2(w, 30.0));
            // not ui.id(), that one's the same in every card
            let resp = ui.interact(r, me.id.with(i), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, i == *now, *s));
            let on = i == *now;
            ui.painter().rect_filled(r, self.round(9), self.press(ui, &resp, if on { self.accent } else { self.high }));
            self.ring(ui, r, &resp, self.round(9));
            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, s, if on { self.bold_font(14.0) } else { self.font(14.0) }, if on { Color32::WHITE } else { self.ink });
            if resp.clicked() {
                *now = i;
            }
        }
    }

    /// on or off
    pub fn switch(&self, ui: &mut Ui, name: &str, now: &mut usize) {
        let (r, mut resp) = ui.allocate_exact_size(vec2(40.0, 24.0), Sense::click());
        if resp.clicked() {
            *now = 1 - (*now).min(1);
            resp.mark_changed();
        }
        let t = ui.ctx().animate_bool(resp.id.with("on"), *now == 1);
        ui.painter().rect_filled(r, self.round(12), self.press(ui, &resp, mix(mix(self.high, self.ink, 0.14), self.accent, t)));
        ui.painter().circle_filled(pos2(egui::lerp(r.left() + 12.0..=r.right() - 12.0, t), r.center().y), 8.0, Color32::WHITE);
        self.ring(ui, r, &resp, self.round(12));
        resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, *now == 1, name));
        resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    }

    /// what it is on the left, what to press on the right
    pub fn option(&self, ui: &mut Ui, title: &str, about: &str, wide: f32, body: impl FnOnce(&mut Ui)) {
        ui.horizontal_top(|ui| {
            let w = (ui.available_width() - wide - 20.0).max(80.0);
            ui.vertical(|ui| {
                ui.set_width(w);
                if about.is_empty() && wide > 60.0 {
                    ui.add_space(8.0); // in the middle of something taller than the words
                }
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(self.bold(title, 14.0));
                if !about.is_empty() {
                    ui.add(egui::Label::new(self.text(about, 13.0).color(self.dim)).wrap());
                }
            });
            ui.add_space((ui.available_width() - wide).max(0.0));
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Min), body);
        });
    }

    /// a thin line between two of those
    pub fn between(&self, ui: &mut Ui) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 21.0), Sense::hover());
        ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0_f32, self.line));
    }

    pub fn accents(&self, ui: &mut Ui, now: &mut usize) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for (i, (name, [r, g, b])) in ACCENTS.iter().enumerate() {
                let c = Color32::from_rgb(*r, *g, *b);
                let (r, resp) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::click());
                // the picked one turns into a clover
                let t = ui.ctx().animate_bool(resp.id.with("on"), i == *now);
                let grow = ui.ctx().animate_bool(resp.id, resp.hovered() || resp.has_focus()) * 1.5;
                let mut m = egui::Mesh::default();
                clover(&mut m, r.center(), 12.0 + 4.0 * t + grow, 0.0, 0.16 * t, c);
                ui.painter().add(m);
                ui.painter().circle_filled(r.center(), 3.5 * t, Color32::WHITE);
                resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, i == *now, *name));
                if resp.on_hover_text(*name).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    *now = i;
                }
            }
        });
    }
}

/// material's clover4 (leaves in the corners), or a circle when bend is 0. a fan from the middle with a soft edge
fn clover(m: &mut egui::Mesh, at: egui::Pos2, size: f32, turn: f32, bend: f32, c: Color32) {
    const N: u32 = 48;
    let start = m.vertices.len() as u32;
    m.colored_vertex(at, c);
    for i in 0..N {
        let a = i as f32 / N as f32 * std::f32::consts::TAU;
        let r = size * 0.88 * (1.0 - bend * (4.0 * a).cos());
        let d = vec2((a + turn).cos(), (a + turn).sin());
        m.colored_vertex(at + d * (r - 0.5), c);
        m.colored_vertex(at + d * (r + 0.5), Color32::TRANSPARENT);
    }
    for i in 0..N {
        let (a, b) = (start + 1 + i * 2, start + 1 + (i + 1) % N * 2);
        m.add_triangle(start, a, b);
        m.add_triangle(a, a + 1, b);
        m.add_triangle(b, a + 1, b + 1);
    }
}

/// a block of squares for every step. a square is an equal share of that step, and the longer it took the darker it is
#[derive(Default)]
pub struct Steps {
    /// how full every block looks right now, it slides to where it should be
    shown: Vec<f32>,
}

const ROWS: usize = 6;
const RED: Color32 = Color32::from_rgb(0xd2, 0x45, 0x2d);

/// how dark a square is that took this long. 0.05 seconds or less is the lightest, a minute the darkest
fn hard(secs: f32) -> f32 {
    ((secs.max(1e-3) / 0.05).ln() / (60.0f32 / 0.05).ln()).clamp(0.0, 1.0)
}

fn shade(l: Look, hard: f32) -> Color32 {
    let (easy, dark) = (mix(l.accent, Color32::WHITE, 0.62), mix(l.accent, Color32::BLACK, 0.55));
    if hard < 0.5 { mix(easy, l.accent, hard * 2.0) } else { mix(l.accent, dark, hard * 2.0 - 1.0) }
}

fn time(secs: f32) -> String {
    match secs {
        0.0..0.05 => "no time at all".into(),
        0.0..10.0 => format!("{secs:.1} seconds"),
        0.0..60.0 => format!("{secs:.0} seconds"),
        _ => format!("{}:{:02} minutes", secs as u64 / 60, secs as u64 % 60),
    }
}

impl Steps {
    /// step is from 0, steps.len() = all done
    pub fn show(&mut self, ui: &mut Ui, l: Look, steps: &[Step], step: usize, busy: bool, failed: bool) {
        let gap = 14.0;
        let wide = ui.available_width();
        let cols = ((wide / 24.0) as usize / steps.len().max(1)).clamp(3, 20);
        let cell = (wide - gap * (steps.len() as f32 - 1.0)) / (cols * steps.len()) as f32;
        let (r, resp) = ui.allocate_exact_size(vec2(wide, cell * ROWS as f32 + 52.0), Sense::hover());
        let (now, dt) = ui.input(|i| (i.time as f32, i.stable_dt.min(0.06)));
        self.shown.resize(steps.len(), 0.0);
        let all = cols * ROWS;
        let (mut tip, mut moving) = (None, false);
        for (b, s) in steps.iter().enumerate() {
            let left = r.left() + b as f32 * (cols as f32 * cell + gap);
            let here = b == step;
            let want = if step >= steps.len() { 1.0 } else { s.part };
            self.shown[b] += (want - self.shown[b]) * (dt * 10.0).min(1.0);
            moving |= (want - self.shown[b]).abs() > 0.002;
            // the block it's on has a blinking square right behind the full ones, so that can't lag
            let full = if here && busy { want } else { self.shown[b] } * all as f32 + 0.01;
            // the one it's working on
            let current = if here && busy { ((s.part * all as f32) as usize).min(all - 1) } else { all };
            for i in 0..all {
                // fills up from the bottom, like water
                let (x, y) = ((i % cols) as f32, (ROWS - 1 - i / cols) as f32);
                let lit = (full - i as f32).clamp(0.0, 1.0);
                let took = s.took(i, all);
                let mut c = mix(l.high, shade(l, hard(took)), lit);
                if here && failed {
                    c = mix(l.high, RED, 0.45 + 0.55 * lit);
                } else if i == current {
                    // blinks slowly, and gets darker the longer it takes
                    c = mix(l.high, shade(l, hard(took)), 0.65 + 0.35 * (now * 5.0).sin());
                } else if here && busy && lit < 1.0 {
                    // the rest of the block breathes, so you can tell it's alive when the numbers don't move
                    c = mix(c, l.accent, ((now * 3.1 - y * 0.7 - x * 0.4).sin() + 1.0) * 0.1);
                }
                let spot = Rect::from_min_size(pos2(left + x * cell, r.top() + y * cell), vec2(cell, cell));
                if resp.hover_pos().is_some_and(|p| spot.contains(p)) {
                    let how = match (i == current, lit > 0.0, took > 0.0) {
                        (true, ..) => format!("working on it for {}", time(took)),
                        (_, true, true) => format!("took {}", time(took)),
                        (_, true, false) => "didn't have to do this one".into(),
                        (_, false, true) => format!("not done, but it spent {} on it before", time(took)),
                        _ => "not done yet".into(),
                    };
                    tip = Some(format!("{}: piece {} of {all} of {}\n{how}", s.name, i + 1, s.what));
                }
                ui.painter().rect_filled(spot.shrink(cell * 0.08), cell * 0.22, c);
            }
            let (font, c) = if here { (l.bold_font(14.0), l.ink) } else { (l.font(14.0), l.dim) };
            ui.painter().text(pos2(left + cols as f32 * cell / 2.0, r.top() + ROWS as f32 * cell + 17.0), egui::Align2::CENTER_CENTER, &s.name, font, c);
        }
        // what it all means
        let y = r.bottom() - 7.0;
        if let Some(s) = steps.get(step).or(steps.last()) {
            ui.painter().text(pos2(r.left(), y), egui::Align2::LEFT_CENTER, format!("1 square = 1/{all} of {}", s.what), l.font(12.5), l.dim);
        }
        let hard_at = ui.painter().text(pos2(r.right(), y), egui::Align2::RIGHT_CENTER, "hard", l.font(12.5), l.dim);
        for i in 0..5 {
            let at = Rect::from_center_size(pos2(hard_at.left() - 14.0 - (4 - i) as f32 * 15.0, y), vec2(12.0, 12.0));
            ui.painter().rect_filled(at, 3.0, shade(l, i as f32 / 4.0));
        }
        ui.painter().text(pos2(hard_at.left() - 88.0, y), egui::Align2::RIGHT_CENTER, "easy", l.font(12.5), l.dim);

        let said = steps.get(step).map_or("all steps done".into(), |s| format!("step {} of {}, {}{}", step + 1, steps.len(), s.name, if failed { ", failed" } else { "" }));
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ProgressIndicator, true, &said));
        if let Some(t) = tip {
            resp.on_hover_text_at_pointer(l.text(&t, 14.0));
        }
        if busy || moving {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// how the web's rules count it, 1 to 21
    fn contrast(a: Color32, b: Color32) -> f32 {
        let light = |c: Color32| {
            let l = |x: u8| { let x = x as f32 / 255.0; if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) } };
            0.2126 * l(c.r()) + 0.7152 * l(c.g()) + 0.0722 * l(c.b())
        };
        let (a, b) = (light(a), light(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn every_button_can_be_read() {
        assert!(contrast(Color32::BLACK, Color32::WHITE) > 20.9);
        let mut bad = vec![];
        for (i, (name, _)) in ACCENTS.iter().enumerate() {
            for dark in [false, true] {
                let l = Look::new(dark, i);
                let mut check = |what: &str, text: Color32, back: Color32| {
                    let c = contrast(text, back);
                    if c < 4.5 {
                        bad.push(format!("{name}, dark {dark}, {what}: {c:.2}"));
                    }
                };
                // left alone, the mouse on it, held down
                for t in [0.0, 0.07, 0.14] {
                    check(&format!("main {t}"), Color32::WHITE, l.pressed(l.accent, t));
                    check(&format!("other {t}"), l.ink, l.pressed(l.high, t));
                    check(&format!("quiet {t}"), l.ink, l.pressed(l.high, t));
                }
                check("quiet on nothing", l.dim, l.bg);
                check("quiet on a card", l.dim, l.card);
                check("place", l.accent_text(), l.bg);
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }
}
