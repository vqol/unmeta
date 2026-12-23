//! same look as the phone app: greys with a bit of the accent in them, big round shapes, clovers
use eframe::egui::{self, pos2, vec2, Color32, CornerRadius, FontFamily, FontId, Rect, Response, RichText, Sense, Ui};
use crate::engine::Step;
use std::sync::Arc;

pub const ACCENTS: [(&str, [u8; 3]); 7] = [
    ("Blue", [0x1a, 0x73, 0xf0]),
    ("Teal", [0x0a, 0x8f, 0x8f]),
    ("Green", [0x2e, 0x8b, 0x3d]),
    ("Amber", [0xb2, 0x6a, 0x00]),
    ("Red", [0xd2, 0x45, 0x2d]),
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
    pub ink: Color32,
    pub dim: Color32,
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

const BOLD: &str = "bold";
const ICONS: &str = "icons";

pub fn fonts(ctx: &egui::Context) {
    let mut f = egui::FontDefinitions::default();
    for (name, bytes) in [("regular", &include_bytes!("../assets/regular.ttf")[..]), (BOLD, &include_bytes!("../assets/bold.ttf")[..]), ("code", &include_bytes!("../assets/code.ttf")[..]), (ICONS, &include_bytes!("../assets/icons.ttf")[..])] {
        f.font_data.insert(name.into(), Arc::new(egui::FontData::from_static(bytes)));
    }
    let rest = f.families[&FontFamily::Proportional].clone();
    f.families.get_mut(&FontFamily::Proportional).unwrap().insert(0, "regular".into());
    f.families.get_mut(&FontFamily::Monospace).unwrap().insert(0, "code".into());
    f.families.insert(FontFamily::Name(ICONS.into()), vec![ICONS.into()]);
    f.families.insert(FontFamily::Name(BOLD.into()), [vec![BOLD.to_string()], rest].concat());
    ctx.set_fonts(f);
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
            bg: pick(t(0.30, 0.075), t(0.025, 0.985)),
            card: pick(t(0.26, 0.125), t(0.06, 0.955)),
            high: pick(t(0.24, 0.19), t(0.09, 0.915)),
            ink: pick(t(0.04, 0.96), t(0.55, 0.14)),
            dim: pick(t(0.12, 0.70), t(0.30, 0.40)),
        }
    }

    pub fn apply(&self, ctx: &egui::Context) {
        let mut v = if self.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        v.override_text_color = Some(self.ink);
        v.panel_fill = self.bg;
        v.window_fill = self.card;
        v.selection.bg_fill = mix(self.accent, self.bg, 0.5);
        v.extreme_bg_color = self.card;
        // text boxes sit in cards with 20 round corners and 8 of padding, so 12 follows the same curve
        for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
            w.corner_radius = CornerRadius::same(12);
        }
        ctx.set_visuals(v);
        ctx.style_mut(|s| {
            s.interaction.selectable_labels = false;
            s.spacing.scroll = egui::style::ScrollStyle::thin();
        });
    }

    /// the accent, light enough to read on the dark background
    pub fn accent_text(&self) -> Color32 {
        if self.dark { mix(self.accent, Color32::WHITE, 0.45) } else { self.accent }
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

    /// background for something you can press
    fn press(&self, ui: &Ui, r: &Response, base: Color32) -> Color32 {
        let t = ui.ctx().animate_bool(r.id, r.hovered() || r.has_focus()) * 0.08 + if r.is_pointer_button_down_on() { 0.08 } else { 0.0 };
        mix(base, self.ink, t)
    }

    /// width 0 = as wide as the words
    pub fn button(&self, ui: &mut Ui, s: &str, main: bool, width: f32) -> Response {
        let color = if main { Color32::WHITE } else { self.ink };
        let g = ui.painter().layout_no_wrap(s.into(), self.bold_font(16.0), color);
        let (r, resp) = ui.allocate_exact_size(vec2(width.max(g.size().x + 48.0), 50.0), Sense::click());
        ui.painter().rect_filled(r, CornerRadius::same(25), self.press(ui, &resp, if main { self.accent } else { self.high }));
        ui.painter().galley(r.center() - g.size() / 2.0, g, color);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, s));
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    }

    /// just words you can press
    pub fn quiet(&self, ui: &mut Ui, s: &str) -> Response {
        let g = ui.painter().layout_no_wrap(s.into(), self.font(15.0), self.dim);
        let (r, resp) = ui.allocate_exact_size(g.size() + vec2(24.0, 16.0), Sense::click());
        ui.painter().rect_filled(r, CornerRadius::same(16), self.press(ui, &resp, self.bg));
        ui.painter().galley(r.center() - g.size() / 2.0, g, self.dim);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, s));
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    }

    /// one line in the sidebar
    pub fn row(&self, ui: &mut Ui, s: &str, on: bool) -> Response {
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
        ui.painter().rect_filled(r, CornerRadius::same(20), self.press(ui, &resp, if on { self.high } else { self.bg }));
        let mut job = egui::text::LayoutJob::simple_singleline(s.into(), if on { self.bold_font(15.0) } else { self.font(15.0) }, self.ink);
        job.wrap = egui::text::TextWrapping::truncate_at_width(r.width() - 26.0);
        let g = ui.fonts(|f| f.layout_job(job));
        ui.painter().galley(pos2(r.left() + 13.0, r.center().y - g.size().y / 2.0), g, self.ink);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, s));
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    }

    /// one of a few, all visible
    pub fn choice(&self, ui: &mut Ui, names: &[&str], now: &mut usize) {
        let (all, me) = ui.allocate_exact_size(vec2(ui.available_width().min(420.0), 48.0), Sense::hover());
        ui.painter().rect_filled(all, CornerRadius::same(24), self.high);
        let w = (all.width() - 8.0) / names.len() as f32;
        for (i, s) in names.iter().enumerate() {
            let r = Rect::from_min_size(all.min + vec2(4.0 + w * i as f32, 4.0), vec2(w, 40.0));
            // not ui.id(), that one's the same in every card
            let resp = ui.interact(r, me.id.with(i), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, i == *now, *s));
            let on = i == *now;
            ui.painter().rect_filled(r, CornerRadius::same(20), self.press(ui, &resp, if on { self.accent } else { self.high }));
            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, s, if on { self.bold_font(15.0) } else { self.font(15.0) }, if on { Color32::WHITE } else { self.ink });
            if resp.clicked() {
                *now = i;
            }
        }
    }

    pub fn accents(&self, ui: &mut Ui, now: &mut usize) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for (i, (name, [r, g, b])) in ACCENTS.iter().enumerate() {
                let c = Color32::from_rgb(*r, *g, *b);
                let (r, resp) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::click());
                // the picked one turns into a clover
                let t = ui.ctx().animate_bool(resp.id.with("on"), i == *now);
                let grow = ui.ctx().animate_bool(resp.id, resp.hovered() || resp.has_focus()) * 1.5;
                let mut m = egui::Mesh::default();
                clover(&mut m, r.center(), 16.0 + 4.0 * t + grow, 0.0, 0.16 * t, c);
                ui.painter().add(m);
                ui.painter().circle_filled(r.center(), 4.5 * t, Color32::WHITE);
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
