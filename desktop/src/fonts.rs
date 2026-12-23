//! chinese, japanese and korean letters. a font with all of them is bigger than the whole app, so it's one the system already has,
//! and only once there's something to write with it
use eframe::egui::{self, epaint::{text::Fonts, AlphaFromCoverage}, FontData, FontDefinitions, FontFamily, FontId};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// what a font has to have to count for a language, and how fontconfig calls that one
const NEED: [(&str, &str); 3] = [("汉漢字", "zh-cn"), ("あア語", "ja"), ("한글", "ko")];
/// bigger ones don't get opened
const MOST: u64 = 200 << 20;

/// call it with everything that ends up on the screen
pub fn need(ctx: &egui::Context, s: &[u8]) {
    static ASKED: AtomicBool = AtomicBool::new(false);
    if !ASKED.load(Ordering::Relaxed) && foreign(s) && !ASKED.swap(true, Ordering::Relaxed) {
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let more = pick(&NEED.map(|n| places(n.1)));
            if !more.is_empty() {
                ctx.set_fonts(crate::look::fonts(more));
                ctx.request_repaint();
            }
        });
    }
}

/// from U+3000 to U+DFFF is all kana, chinese and hangul, and in utf-8 those start with these. the wide , ! ? come with others
fn foreign(s: &[u8]) -> bool {
    s.iter().any(|b| (0xe3..=0xed).contains(b))
}

/// where it could be, best first. the number is which one in a file with more than one
fn places(lang: &str) -> Vec<(PathBuf, u32)> {
    let list = |dir: PathBuf, names: &[&str]| names.iter().map(|n| (dir.join(n), 0)).collect::<Vec<_>>();
    if cfg!(windows) {
        let dir = std::env::var_os("SystemRoot").map_or("C:\\Windows".into(), PathBuf::from).join("Fonts");
        return list(dir, match lang {
            "ja" => &["YuGothM.ttc", "meiryo.ttc", "msgothic.ttc", "msyh.ttc"],
            "ko" => &["malgun.ttf", "gulim.ttc"],
            _ => &["msyh.ttc", "msyh.ttf", "simsun.ttc", "msjh.ttc"],
        });
    }
    if cfg!(target_os = "macos") {
        return list("/System/Library/Fonts".into(), match lang {
            "ja" => &["ヒラギノ角ゴシック W3.ttc", "Hiragino Sans GB.ttc", "Supplemental/Arial Unicode.ttf"],
            "ko" => &["AppleSDGothicNeo.ttc", "Supplemental/AppleGothic.ttf", "Supplemental/Arial Unicode.ttf"],
            _ => &["Hiragino Sans GB.ttc", "STHeiti Medium.ttc", "STHeiti Light.ttc", "Supplemental/Arial Unicode.ttf"],
        });
    }
    // every linux keeps them somewhere else, fontconfig knows. it always says something, also when no font has it
    let mut all = vec![];
    let mut c = std::process::Command::new("fc-match");
    if let Ok(o) = c.args(["-f", "%{index} %{file}", &format!("sans-serif:lang={lang}")]).output() {
        let s = String::from_utf8_lossy(&o.stdout);
        all.extend(s.split_once(' ').map(|(n, f)| (f.into(), n.parse::<u32>().unwrap_or(0) & 0xffff))); // the upper half is something else
    }
    all.extend(list("/usr/share/fonts".into(), &["opentype/noto/NotoSansCJK-Regular.ttc", "noto-cjk/NotoSansCJK-Regular.ttc", "google-noto-cjk/NotoSansCJK-Regular.ttc", "truetype/wqy/wqy-zenhei.ttc", "truetype/nanum/NanumGothic.ttf"]));
    all
}

/// as few as it takes for all of them. often the first one has everything
fn pick(places: &[Vec<(PathBuf, u32)>; 3]) -> Vec<FontData> {
    let mut out: Vec<FontData> = vec![];
    for (places, (letters, _)) in places.iter().zip(NEED) {
        if !out.iter().any(|f| has(f, letters)) {
            out.extend(places.iter().filter_map(|(p, i)| read(p, *i)).find(|f| has(f, letters)));
        }
    }
    // egui keeps two copies of a font it owns. these stay til the end anyway
    out.into_iter().map(|f| FontData { index: f.index, ..FontData::from_static(Box::leak(f.font.into_owned().into_boxed_slice())) }).collect()
}

fn read(p: &Path, index: u32) -> Option<FontData> {
    if !p.metadata().is_ok_and(|m| m.is_file() && m.len() <= MOST) {
        return None;
    }
    Some(FontData { index, ..FontData::from_owned(std::fs::read(p).ok()?) })
}

/// egui panics when a font's broken or a kind it can't read, better in here than in the window
fn has(f: &FontData, letters: &str) -> bool {
    let mut d = FontDefinitions::empty();
    d.font_data.insert("x".into(), Arc::new(f.clone()));
    d.families = [FontFamily::Proportional, FontFamily::Monospace].map(|f| (f, vec!["x".to_string()])).into();
    std::panic::catch_unwind(move || Fonts::new(1.0, 1024, AlphaFromCoverage::default(), d).has_glyphs(&FontId::proportional(14.0), letters)).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_when_it_needs_one() {
        for s in ["原神", "ゲーム", "게임", "a 名"] {
            assert!(foreign(s.as_bytes()), "{s}");
        }
        for s in ["", "game.apk", "Привет", "über … — “x” · ≥", "🎮", "ไทย"] {
            assert!(!foreign(s.as_bytes()), "{s}");
        }
    }

    #[test]
    fn broken_ones_get_skipped() {
        let d = std::env::temp_dir().join(format!("unmeta-test-{}-fonts", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("bad.ttf"), "not a font").unwrap();
        // a real one that hasn't got them
        std::fs::write(d.join("plain.ttf"), include_bytes!("../assets/regular.ttf")).unwrap();
        let p: Vec<(PathBuf, u32)> = vec![(d.join("gone.ttf"), 0), (d.clone(), 0), (d.join("bad.ttf"), 0), (d.join("plain.ttf"), 0), (d.join("plain.ttf"), 9)];
        assert!(pick(&[p.clone(), p.clone(), p]).is_empty());
        assert!(has(&read(&d.join("plain.ttf"), 0).unwrap(), "abc"));
        std::fs::remove_dir_all(d).unwrap();
    }

    /// not every computer has them, so this only says something where they are
    #[test]
    fn finds_the_ones_on_here() {
        let places = NEED.map(|n| places(n.1));
        let there = NEED.iter().zip(&places).map(|(n, p)| p.iter().filter_map(|(p, i)| read(p, *i)).any(|f| has(&f, n.0))).collect::<Vec<_>>();
        let got = pick(&places);
        for (n, there) in NEED.iter().zip(there) {
            assert_eq!(got.iter().any(|f| has(f, n.0)), there, "{}", n.1);
            println!("{}: {there}", n.1);
        }
    }
}
