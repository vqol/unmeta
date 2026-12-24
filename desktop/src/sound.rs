//! plays a sound in the viewer. it gets read all at once on a thread, so the whole wave can be drawn and any spot is one click away
use crate::look::{mix, Look};
use eframe::egui::{self, pos2, vec2, Align2, Rect, Sense, Shape, Ui};
use rodio::{ChannelCount, Decoder, DeviceSinkBuilder, MixerDeviceSink, SampleRate, Source};
use std::io::Cursor;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::Duration;

/// more numbers than this don't get read, that's 18 minutes of normal music
const MOST: usize = 96 << 20;
/// how many pieces the wave has, each one knows how loud it gets
const PIECES: usize = 1200;

/// a whole sound, unpacked
pub struct Wave {
    all: Vec<i16>,
    channels: ChannelCount,
    rate: SampleRate,
    loud: Vec<f32>,
    /// there was more, but it's too long
    cut: bool,
}

/// what the part that plays and the window both look at
#[derive(Default)]
struct Now {
    /// in moments, all sides together are one
    at: AtomicUsize,
    playing: AtomicBool,
    volume: AtomicUsize,
}

pub struct Sound {
    state: State,
    now: Arc<Now>,
    /// only there once it played, some computers have nothing to play it on
    out: Option<Result<MixerDeviceSink, String>>,
}

enum State {
    Reading(Receiver<Result<Wave, String>>),
    Ready(Arc<Wave>),
    Broken(String),
}

fn read(b: Vec<u8>) -> Result<Wave, String> {
    // still packed the way unity had it
    let b = if b.starts_with(b"FSB5") { unmeta::sound::open(&b).ok_or("it's a kind of sound unmeta doesn't know")?.1 } else { b };
    let d = Decoder::new(Cursor::new(b)).map_err(|_| "it's broken, or a kind of sound unmeta doesn't know")?;
    let (channels, rate) = (d.channels(), d.sample_rate());
    let sides = channels.get() as usize;
    let mut all: Vec<i16> = d.take(MOST + 1).map(|s| (s.clamp(-1.0, 1.0) * 32767.0) as i16).collect();
    let cut = all.len() > MOST;
    all.truncate(all.len().min(MOST) / sides * sides);
    let moments = all.len() / sides;
    if moments == 0 {
        return Err("there's nothing in it".into());
    }
    let loud = (0..PIECES).map(|k| {
        let (from, to) = (k * moments / PIECES, ((k + 1) * moments).div_ceil(PIECES));
        all[from * sides..to * sides].iter().map(|s| s.unsigned_abs()).max().unwrap_or(0) as f32 / 32767.0
    }).collect();
    Ok(Wave { all, channels, rate, loud, cut })
}

impl Wave {
    fn moments(&self) -> usize {
        self.all.len() / self.channels.get() as usize
    }
    fn seconds(&self, at: usize) -> f64 {
        at as f64 / self.rate.get() as f64
    }
}

/// what goes to the speakers. never ends, it's quiet while nothing plays, so play after the end just works
struct Tape {
    wave: Arc<Wave>,
    now: Arc<Now>,
    side: usize,
    at: Option<usize>,
}

impl Iterator for Tape {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        let sides = self.wave.channels.get() as usize;
        // only between two moments, or left and right would swap
        if self.side == 0 {
            self.at = None;
            if self.now.playing.load(Relaxed) {
                let at = self.now.at.fetch_add(1, Relaxed);
                if at < self.wave.moments() {
                    self.at = Some(at);
                } else {
                    self.now.playing.store(false, Relaxed);
                    self.now.at.store(self.wave.moments(), Relaxed);
                }
            }
        }
        let s = self.at.map_or(0.0, |at| self.wave.all[at * sides + self.side] as f32 / 32768.0);
        self.side = (self.side + 1) % sides;
        Some(s * (self.now.volume.load(Relaxed) as f32 / 100.0).powi(2))
    }
}

impl Source for Tape {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> ChannelCount {
        self.wave.channels
    }
    fn sample_rate(&self) -> SampleRate {
        self.wave.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

/// 0:07, 12:30
fn clock(s: f64) -> String {
    format!("{}:{:02}", s as u64 / 60, s as u64 % 60)
}

impl Sound {
    /// nothing = not a sound
    pub fn new(name: &str, b: &[u8], whole: bool, ctx: &egui::Context) -> Option<Sound> {
        let ext = name.rsplit_once('.')?.1.to_lowercase();
        if !matches!(&ext[..], "ogg" | "oga" | "wav" | "mp3" | "flac" | "m4a" | "aac" | "fsb") {
            return None;
        }
        let state = if whole {
            let (send, get) = channel();
            let (b, ctx) = (b.to_vec(), ctx.clone());
            std::thread::spawn(move || {
                // the file can be anything. a reader that falls over only costs this one sound
                let r = std::panic::catch_unwind(|| read(b)).unwrap_or(Err("it's broken".into()));
                let _ = send.send(r);
                ctx.request_repaint();
            });
            State::Reading(get)
        } else {
            State::Broken("it's too big".into())
        };
        let now = Now { volume: 80.into(), ..Now::default() };
        Some(Sound { state, now: now.into(), out: None })
    }

    /// why it can't be played
    pub fn broken(&mut self) -> Option<String> {
        self.look();
        match &self.state {
            State::Broken(e) => Some(format!("can't play this one, {e}")),
            _ => None,
        }
    }

    fn look(&mut self) {
        if let State::Reading(r) = &self.state {
            match r.try_recv() {
                Ok(Ok(w)) => self.state = State::Ready(w.into()),
                Ok(Err(e)) => self.state = State::Broken(e),
                Err(_) => {}
            }
        }
    }

    pub fn about(&self) -> String {
        let State::Ready(w) = &self.state else { return "…".into() };
        let sides = match w.channels.get() { 1 => "mono".into(), 2 => "stereo".into(), n => format!("{n} channels") };
        format!("{}  ·  {sides}  ·  {} kHz{}", clock(w.seconds(w.moments())), w.rate.get() as f64 / 1000.0, if w.cut { ", only the start of it" } else { "" })
    }

    pub fn pause(&self) {
        self.now.playing.store(false, Relaxed);
    }

    fn play(&mut self) {
        let State::Ready(w) = &self.state else { return };
        if self.now.at.load(Relaxed) >= w.moments() {
            self.now.at.store(0, Relaxed);
        }
        if !matches!(self.out, Some(Ok(_))) {
            self.out = Some(DeviceSinkBuilder::open_default_sink().map(|mut s| {
                s.log_on_drop(false);
                s.mixer().add(Tape { wave: w.clone(), now: self.now.clone(), side: 0, at: None });
                s
            }).map_err(|_| "there's nothing here to play it on".into()));
        }
        self.now.playing.store(matches!(self.out, Some(Ok(_))), Relaxed);
    }

    pub fn show(&mut self, ui: &mut Ui, l: Look) {
        self.look();
        let (all, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
        let State::Ready(w) = &self.state else {
            ui.put(Rect::from_center_size(all.center(), vec2(32.0, 32.0)), egui::Spinner::new().size(28.0));
            return;
        };
        let w = w.clone();
        let wide = (all.width() - 64.0).clamp(60.0, 760.0);
        let r = Rect::from_center_size(all.center() - vec2(0.0, 34.0), vec2(wide, 130.0f32.min(all.height() * 0.4)));
        let resp = ui.interact(r.expand2(vec2(0.0, 8.0)), ui.id().with("wave"), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let mut at = self.now.at.load(Relaxed).min(w.moments());
        if let Some(p) = resp.interact_pointer_pos().filter(|_| resp.is_pointer_button_down_on() || resp.clicked()) {
            at = (((p.x - r.left()) / r.width()).clamp(0.0, 1.0) as f64 * w.moments() as f64) as usize;
            self.now.at.store(at, Relaxed);
        }
        let rate = w.rate.get() as usize;
        let mut push = false;
        // not while somebody's typing in the search
        if !ui.ctx().wants_keyboard_input() {
            ui.input_mut(|i| {
                push = i.consume_key(egui::Modifiers::NONE, egui::Key::Space);
                let mut go = |back: bool| {
                    at = if back { at.saturating_sub(rate * 5) } else { (at + rate * 5).min(w.moments()) };
                    self.now.at.store(at, Relaxed);
                };
                if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft) {
                    go(true);
                }
                if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight) {
                    go(false);
                }
            });
        }
        // one bar every 4 points, the part that played has the color
        let done = r.left() + r.width() * (at as f64 / w.moments() as f64) as f32;
        let bars = (r.width() / 4.0) as usize;
        let dots = ui.ctx().pixels_per_point();
        let px = |x: f32| (x * dots).round() / dots;
        for k in 0..bars {
            let (from, to) = (k * PIECES / bars, ((k + 1) * PIECES).div_ceil(bars));
            let loud = w.loud[from..to].iter().fold(0.0f32, |a, b| a.max(*b));
            // on whole pixels, or some come out wider than others
            let x = px((k as f32 + 0.5) * r.width() / bars as f32 + r.left());
            let c = if x < done { l.accent } else { mix(l.code, l.ink, 0.25) };
            ui.painter().rect_filled(Rect::from_center_size(pos2(x, r.center().y), vec2(2.0, (r.height() * loud).max(2.0))), 1.0, c);
        }
        if let Some(p) = resp.hover_pos() {
            let x = p.x.clamp(r.left(), r.right());
            let there = w.seconds(w.moments()) * ((x - r.left()) / r.width()) as f64;
            ui.painter().vline(x, r.y_range(), (1.0, l.dim));
            ui.painter().text(pos2(x, r.top() - 10.0), Align2::CENTER_BOTTOM, clock(there), l.font(12.0), l.dim);
        }
        resp.widget_info(|| egui::WidgetInfo::slider(true, w.seconds(at), "Where it is"));
        ui.painter().text(pos2(r.left(), r.bottom() + 20.0), Align2::LEFT_CENTER, clock(w.seconds(at)), l.font(13.0), l.ink);
        ui.painter().text(pos2(r.right(), r.bottom() + 20.0), Align2::RIGHT_CENTER, clock(w.seconds(w.moments())), l.font(13.0), l.dim);

        let playing = self.now.playing.load(Relaxed);
        let mid = pos2(r.center().x, r.bottom() + 58.0);
        let b = ui.interact(Rect::from_center_size(mid, vec2(52.0, 52.0)), ui.id().with("play"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.painter().circle_filled(mid, 26.0, l.press(ui, &b, l.accent));
        if b.has_focus() {
            ui.painter().circle_stroke(mid, 29.0, (2.0, l.accent));
        }
        let c = egui::Color32::WHITE;
        if playing {
            for x in [-5.5, 5.5] {
                ui.painter().rect_filled(Rect::from_center_size(mid + vec2(x, 0.0), vec2(5.5, 18.0)), 1.5, c);
            }
        } else {
            ui.painter().add(Shape::convex_polygon(vec![mid + vec2(-6.0, -10.0), mid + vec2(11.0, 0.0), mid + vec2(-6.0, 10.0)], c, (0.0, c)));
        }
        b.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, if playing { "Pause" } else { "Play" }));
        if b.on_hover_text("Space does the same").clicked() || push {
            if playing { self.pause() } else { self.play() }
        }

        // how loud
        let v = Rect::from_min_size(pos2(r.right() - 96.0, mid.y - 10.0), vec2(96.0, 20.0));
        let vr = ui.interact(v, ui.id().with("volume"), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("How loud");
        if let Some(p) = vr.interact_pointer_pos() {
            self.now.volume.store(((p.x - v.left()) / v.width() * 100.0).clamp(0.0, 100.0) as usize, Relaxed);
        }
        let how = self.now.volume.load(Relaxed);
        let line = Rect::from_center_size(v.center(), vec2(v.width(), 4.0));
        ui.painter().rect_filled(line, 2.0, mix(l.code, l.ink, 0.2));
        ui.painter().rect_filled(Rect::from_min_size(line.min, vec2(v.width() * how as f32 / 100.0, 4.0)), 2.0, l.dim);
        ui.painter().circle_filled(pos2(v.left() + v.width() * how as f32 / 100.0, v.center().y), 6.0, l.dim);
        vr.widget_info(|| egui::WidgetInfo::slider(true, how as f64, "How loud"));

        if let Some(Err(e)) = &self.out {
            ui.painter().text(mid + vec2(0.0, 44.0), Align2::CENTER_CENTER, e, l.font(12.5), l.bad);
        }
        if self.now.playing.load(Relaxed) {
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(channels: u16, rate: u32, all: &[i16]) -> Vec<u8> {
        let n = all.len() as u32 * 2;
        let mut b = b"RIFF".to_vec();
        b.extend((36 + n).to_le_bytes());
        b.extend(b"WAVEfmt \x10\0\0\0\x01\0");
        b.extend(channels.to_le_bytes());
        b.extend(rate.to_le_bytes());
        b.extend((rate * channels as u32 * 2).to_le_bytes());
        b.extend((channels * 2).to_le_bytes());
        b.extend(b"\x10\0data");
        b.extend(n.to_le_bytes());
        b.extend(all.iter().flat_map(|s| s.to_le_bytes()));
        b
    }

    #[test]
    fn reads_and_plays_the_right_numbers() {
        // left and right are never the same
        let all: Vec<i16> = (0..4000).flat_map(|k| [k * 4, -k * 4]).collect();
        let w = Arc::new(read(wav(2, 8000, &all)).ok().unwrap());
        assert_eq!((w.moments(), w.channels.get(), w.rate.get(), w.cut), (4000, 2, 8000, false));
        assert!(w.all.iter().zip(&all).all(|(a, b)| (a - b).abs() <= 1));
        assert!(w.loud.len() == PIECES && w.loud[0] < 0.01 && w.loud[PIECES - 1] > 0.48);
        let now = Arc::new(Now { volume: 100.into(), ..Now::default() });
        let mut t = Tape { wave: w.clone(), now: now.clone(), side: 0, at: None };
        // quiet til somebody says play
        assert!((0..10).all(|_| t.next() == Some(0.0)));
        now.playing.store(true, Relaxed);
        now.at.store(3000, Relaxed);
        let near = |s: Option<f32>, want: i16| (s.unwrap() * 32768.0 - want as f32).abs() <= 1.0;
        assert!(near(t.next(), 12000));
        // jumping somewhere else never swaps the sides
        now.at.store(1000, Relaxed);
        assert!(near(t.next(), -12000) && near(t.next(), 4000) && near(t.next(), -4000));
        // stops at the end
        now.at.store(3999, Relaxed);
        assert!(near(t.next(), 15996) && near(t.next(), -15996) && t.next() == Some(0.0));
        assert!(!now.playing.load(Relaxed) && now.at.load(Relaxed) == 4000);
    }

    #[test]
    fn unitys_own_and_broken_ones() {
        let ogg = include_bytes!("../../tests/fake/sound/tone.ogg");
        let w = read(ogg.to_vec()).ok().unwrap();
        // the reader keeps a few thousandths of a second more than there should be
        assert!(w.channels.get() == 2 && w.rate.get() == 44100 && (26460..26460 + 1024).contains(&w.moments()));
        assert!(read(b"FSB5 and then nothing".to_vec()).is_err() && read(vec![]).is_err() && read(wav(1, 8000, &[])).is_err());
        // whatever is in there, it says so and nothing falls over
        for k in (0..ogg.len()).step_by(41) {
            let mut b = ogg.to_vec();
            b[k] ^= 0xff;
            let _ = std::panic::catch_unwind(|| { let _ = read(b); });
            let _ = std::panic::catch_unwind(|| { let _ = read(ogg[..k].to_vec()); });
        }
        assert_eq!((clock(7.9), clock(750.0)), ("0:07".into(), "12:30".into()));
    }
}
