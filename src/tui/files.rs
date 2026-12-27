//! finding apps, and looking at what came out
use super::grid::clean;
use super::{Go, Pick, Preview, Row, Settings};
use crate::{apk, progress::size, source};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// what it really is, links don't get followed
pub fn real(p: &Path) -> Option<fs::Metadata> {
    fs::symlink_metadata(p).ok()
}

pub fn user() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).filter(|p| p.is_absolute())
}

/// ~ is easier to read, and nobody has to see somebody's name in a picture
pub fn short(p: &Path) -> String {
    match user().and_then(|u| p.strip_prefix(u).ok().map(|r| r.to_path_buf())) {
        Some(r) if r.as_os_str().is_empty() => "~".into(),
        Some(r) => format!("~{}{}", std::path::MAIN_SEPARATOR, r.display()),
        None => p.display().to_string(),
    }
}

pub fn long(s: &str) -> PathBuf {
    let rest = s.strip_prefix('~').filter(|r| r.is_empty() || r.starts_with(['/', '\\']));
    match (rest, user()) {
        (Some(r), Some(u)) => u.join(r.trim_start_matches(['/', '\\'])),
        _ => s.into(),
    }
}

pub fn is_app_name(p: &Path) -> bool {
    matches!(p.extension().map(|e| e.to_string_lossy().to_lowercase()).as_deref(), Some("apk" | "xapk" | "apks" | "apkm"))
}

/// %20 and friends
fn percent(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (vec![], 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten().and_then(|h| std::str::from_utf8(h).ok()).filter(|h| h.bytes().all(|c| c.is_ascii_hexdigit())).and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// what a terminal types when a file gets dropped on it. every one does that differently: quotes, \ before spaces, file://, or nothing
pub fn dropped(s: &str, there: &dyn Fn(&Path) -> bool) -> Vec<PathBuf> {
    let one = |s: &str| match s.strip_prefix("file://") {
        // file:///home and file://computer/home
        Some(r) => PathBuf::from(percent(r.find('/').map_or(r, |i| &r[i + (cfg!(windows) as usize)..]))),
        None => long(s),
    };
    let s = s.trim();
    // the whole thing, spaces and all
    if there(&one(s)) {
        return vec![one(s)];
    }
    let (mut out, mut now, mut some) = (vec![], String::new(), false);
    let mut quote = None;
    let mut c = s.chars();
    while let Some(x) = c.next() {
        match (x, quote) {
            (q, Some(e)) if q == e => quote = None,
            // "\ " and friends. on windows it's what paths are made of
            ('\\', None) if !cfg!(windows) => now.extend(c.next()),
            ('\\', Some('"')) if !cfg!(windows) => match c.next() {
                Some(n) if "\"\\$`".contains(n) => now.push(n),
                n => {
                    now.push('\\');
                    now.extend(n);
                }
            },
            ('\'' | '"', None) => (quote, some) = (Some(x), true),
            (x, None) if x.is_whitespace() => {
                if some || !now.is_empty() {
                    out.push(one(&std::mem::take(&mut now)));
                }
                some = false;
            }
            _ => now.push(x),
        }
    }
    if !now.is_empty() {
        out.push(one(&now));
    }
    out.retain(|p| !p.as_os_str().is_empty());
    // libil2cpp.so has to come first, split apks don't care
    out.sort_by_key(|f| (f.extension().is_none_or(|e| e != "so"), f.clone()));
    out
}

pub fn ago(t: Option<SystemTime>) -> String {
    let Some(s) = t.and_then(|t| t.elapsed().ok()).map(|d| d.as_secs()) else { return String::new() };
    let n = |n: u64, what: &str| if n == 1 { format!("{} {what} ago", if what == "hour" { "an" } else { "a" }) } else { format!("{n} {what}s ago") };
    match s / 60 {
        0..2 => "just now".into(),
        m @ 2..60 => format!("{m} min ago"),
        m => match m / 60 {
            h @ 1..24 => n(h, "hour"),
            h => match h / 24 {
                1 => "yesterday".into(),
                d @ 2..14 => n(d, "day"),
                d @ 14..60 => n(d / 7, "week"),
                d @ 60..730 => n(d / 30, "month"),
                d => n(d / 365, "year"),
            },
        },
    }
}

/// None = it's gone
fn pick(files: Vec<PathBuf>, from: &'static str) -> Option<Pick> {
    let m = files.iter().map(|f| fs::metadata(f).ok().filter(|m| m.is_file())).collect::<Option<Vec<_>>>()?;
    let first = files.first()?;
    let more = if files.len() > 1 { format!(" + {}", files.len() - 1) } else { String::new() };
    Some(Pick {
        name: first.file_name()?.to_string_lossy().into_owned() + &more,
        from,
        about: short(first.parent()?),
        size: size(m.iter().map(|m| m.len()).sum()),
        when: ago(m[0].modified().ok()),
        go: Go::Files(files),
    })
}

/// every app in a folder, newest first
fn apps_in(dir: &Path, from: &'static str) -> Vec<Pick> {
    let mut all: Vec<_> = fs::read_dir(dir).into_iter().flatten().take(20_000).flatten().map(|e| e.path()).filter(|p| is_app_name(p))
        .filter_map(|p| Some((fs::metadata(&p).ok()?.modified().ok(), p))).collect();
    all.sort_by(|a, b| b.cmp(a));
    all.into_iter().take(40).filter_map(|p| pick(vec![p.1], from)).collect()
}

fn downloads() -> Option<PathBuf> {
    let u = user()?;
    let set = fs::read_to_string(std::env::var_os("XDG_CONFIG_HOME").map_or(u.join(".config"), PathBuf::from).join("user-dirs.dirs")).unwrap_or_default();
    let named = set.lines().find_map(|l| l.trim().strip_prefix("XDG_DOWNLOAD_DIR=")).map(|v| v.trim_matches('"').replace("$HOME", &u.to_string_lossy()));
    named.map(PathBuf::from).filter(|p| p.is_dir()).or(Some(u.join("Downloads"))).filter(|p| p.is_dir())
}

/// recent ones, this folder, downloads. each app only once
pub fn found(recent: &[Vec<PathBuf>]) -> Vec<Pick> {
    let here = std::env::current_dir().ok();
    let mut out: Vec<Pick> = recent.iter().filter_map(|f| pick(f.clone(), "opened before")).collect();
    let mut add = |more: Vec<Pick>| more.into_iter().for_each(|p| if !out.iter().any(|o| o.go == p.go) { out.push(p) });
    here.iter().for_each(|d| add(apps_in(d, "in this folder")));
    downloads().iter().for_each(|d| add(apps_in(d, "in downloads")));
    out
}

/// is that somebody typing where something is, or just a name?
pub fn is_path(s: &str) -> bool {
    s.starts_with(['/', '~', '.', '"', '\'']) || s.contains(['/', '\\']) || s.starts_with("file:")
}

/// what's in the folder that's being typed: folders and apps that start like that
pub fn typed(s: &str) -> Vec<Pick> {
    let cut = s.rfind(|c| c == '/' || cfg!(windows) && c == '\\').map_or(0, |i| i + 1);
    let (dir, start) = if s == "~" { ("~/", "") } else { s.split_at(cut) };
    let at = if dir.is_empty() { PathBuf::from(".") } else { long(dir) };
    let start = start.to_lowercase();
    let mut all: Vec<Pick> = fs::read_dir(at).into_iter().flatten().take(20_000).flatten().filter_map(|e| {
        let name = e.file_name().into_string().ok()?;
        if !name.to_lowercase().starts_with(&start) || name.starts_with('.') && !start.starts_with('.') {
            return None;
        }
        let p = e.path();
        if p.is_dir() {
            Some(Pick { name: format!("{name}/"), from: "in there", go: Go::Type(format!("{dir}{name}/")), ..Default::default() })
        } else if is_app_name(&p) {
            pick(vec![std::path::absolute(&p).ok()?], "in there").map(|x| Pick { about: String::new(), ..x })
        } else {
            None
        }
    }).collect();
    all.sort_by_key(|p| (matches!(p.go, Go::Type(_)), p.name.to_lowercase()));
    all.truncate(500);
    all
}

/// tab: as far as everything in the list agrees
pub fn finish(s: &str, list: &[Pick]) -> Option<String> {
    let cut = s.rfind(|c| c == '/' || cfg!(windows) && c == '\\').map_or(0, |i| i + 1);
    let first: Vec<char> = list.first()?.name.chars().collect();
    let n = list.iter().map(|p| p.name.chars().zip(&first).take_while(|(a, b)| a == *b).count()).min()?;
    let dir = if s == "~" { "~/" } else { &s[..cut] };
    let new = dir.to_string() + &first[..n].iter().collect::<String>();
    (new.len() > s.len()).then_some(new)
}

/// a name nobody's using
pub fn free(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    (1..).map(|i| dir.join(if i == 1 { format!("{stem}{ext}") } else { format!("{stem} {i}{ext}") }))
        .find(|p| real(p).is_none() && real(&PathBuf::from(format!("{}.part", p.display()))).is_none()).unwrap()
}

/// where new things go: right here, or home when this folder isn't ours to write in
pub fn place() -> PathBuf {
    let ok = |p: &PathBuf| {
        #[cfg(unix)]
        return std::ffi::CString::new(std::os::unix::ffi::OsStrExt::as_bytes(p.as_os_str())).is_ok_and(|c| unsafe { libc::access(c.as_ptr(), libc::W_OK) } == 0);
        #[cfg(not(unix))]
        !fs::metadata(p).is_ok_and(|m| m.permissions().readonly())
    };
    std::env::current_dir().ok().filter(|p| p.parent().is_some() && ok(p)).or_else(user).unwrap_or_else(std::env::temp_dir)
}

/// made-up-game.apk -> made-up-game
pub fn stem(files: &[PathBuf]) -> String {
    let s = files.first().and_then(|f| f.file_stem()).map_or(String::new(), |s| crate::code::safe_name(&clean(&s.to_string_lossy())));
    // the loose files are always called the same
    if s.is_empty() || s == "libil2cpp" { "unlocked".into() } else { s }
}

/// what was open before and how the switches were. one thing per line
pub fn remembered(from: &Path) -> (Vec<Vec<PathBuf>>, Settings) {
    let s = fs::metadata(from).ok().filter(|m| m.len() < 1 << 20).and_then(|_| fs::read_to_string(from).ok()).unwrap_or_default();
    let (mut recent, mut set) = (vec![], Settings::default());
    for l in s.lines() {
        let mut p = l.split('\t');
        match p.next() {
            Some("open") => recent.push(p.map(PathBuf::from).filter(|p| p.is_absolute()).collect::<Vec<_>>()),
            Some("get") => p.next().unwrap_or("").chars().zip(&mut set.on).for_each(|(c, on)| *on = c == '1'),
            Some("minutes") => set.limit = p.next().and_then(|n| n.parse().ok()).filter(|n| *n < super::MINUTES.len()).unwrap_or(0),
            _ => {}
        }
    }
    recent.retain(|r: &Vec<PathBuf>| !r.is_empty());
    recent.truncate(12);
    (recent, set)
}

pub fn remember(to: &Path, recent: &[Vec<PathBuf>], set: &Settings) {
    let mut s = format!("get\t{}\nminutes\t{}\n", set.on.map(|b| if b { '1' } else { '0' }).iter().collect::<String>(), set.limit);
    for r in recent.iter().take(12) {
        let r: Option<Vec<&str>> = r.iter().map(|p| p.to_str().filter(|p| !p.contains(['\t', '\n', '\r']))).collect();
        if let Some(r) = r {
            s += &format!("open\t{}\n", r.join("\t"));
        }
    }
    let part = to.with_extension(format!("part{}", std::process::id()));
    let _ = to.parent().map(fs::create_dir_all);
    use std::io::Write;
    let Ok(mut f) = fs::File::create_new(&part) else { return };
    let written = f.write_all(s.as_bytes());
    drop(f);
    if written.and_then(|_| fs::rename(&part, to)).is_err() {
        let _ = fs::remove_file(&part);
    }
}

pub fn memory() -> Option<PathBuf> {
    source::home().map(|h| h.join("tui"))
}

/// one folder's rows. got = names of what was locked
pub fn rows(dir: &Path, top: &Path, deep: usize, got: &[String]) -> Vec<Row> {
    let mut all: Vec<Row> = fs::read_dir(dir).into_iter().flatten().take(20_000).flatten().filter_map(|e| {
        let mut path = e.path();
        let m = real(&path)?;
        let mut name = e.file_name().to_string_lossy().into_owned();
        // a folder with only a folder in it is one row
        while m.is_dir() && name.len() < 200 {
            let mut d = fs::read_dir(&path).ok().into_iter().flatten().flatten();
            let (Some(one), None) = (d.next(), d.next()) else { break };
            if !real(&one.path()).is_some_and(|m| m.is_dir()) {
                break;
            }
            name = format!("{name}/{}", one.file_name().to_string_lossy());
            path = one.path();
        }
        let rel = path.strip_prefix(top).ok()?.to_string_lossy().replace('\\', "/");
        let got = !m.is_dir() && got.iter().any(|g| *g == rel || g.starts_with("global-metadata.dat v") && rel.ends_with("global-metadata.dat"));
        Some(Row { deep, name, path, open: m.is_dir().then_some(false), got, size: m.len() })
    }).collect();
    all.sort_by_key(|r| (r.open.is_none(), r.name.to_lowercase()));
    all
}

/// bytes in a folder. false = nobody wants to know any more
pub fn weigh(p: &Path, go_on: &dyn Fn() -> bool) -> u64 {
    match real(p) {
        Some(m) if m.is_dir() => fs::read_dir(p).into_iter().flatten().flatten().take_while(|_| go_on()).map(|e| weigh(&e.path(), go_on)).sum(),
        Some(m) => m.len(),
        None => 0,
    }
}

/// the start of a file. that's enough to see what it is
pub fn preview(p: &Path) -> Preview {
    const START: u64 = 256 << 10;
    let name = p.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
    let Some(m) = real(p).filter(|m| m.is_file()) else { return Preview { name, ..Default::default() } };
    let mut b = vec![];
    if let Err(e) = fs::File::open(p).and_then(|f| std::io::Read::read_to_end(&mut std::io::Read::take(f, START), &mut b)) {
        return Preview { name, about: e.to_string(), ..Default::default() };
    }
    let more = m.len() > b.len() as u64;
    let raw = !apk::is_text(&b);
    let about = if more && !raw { format!("the start of {}", size(m.len())) } else { size(m.len()) };
    let lines = if raw {
        b.chunks(16).take(1024).enumerate().map(|(i, c)| {
            let hex: String = (0..16).map(|k| c.get(k).map_or("   ".into(), |b| format!("{b:02x} ")) + if k == 7 { " " } else { "" }).collect();
            format!("{:06x}  {hex} {}", i * 16, c.iter().map(|b| if (32..127).contains(b) { *b as char } else { '.' }).collect::<String>())
        }).collect()
    } else {
        // nobody reads a line that long in here
        String::from_utf8_lossy(&b).lines().map(|l| l.chars().take(1000).collect()).collect()
    };
    Preview { name, lines, raw, at: 0, about }
}

/// folders of ours that got left behind when somebody killed us, from phones
pub fn tidy(tmp: &Path) {
    for e in fs::read_dir(tmp).into_iter().flatten().flatten() {
        let old = || real(&e.path()).filter(|m| m.is_dir())?.modified().ok()?.elapsed().ok();
        if e.file_name().to_string_lossy().starts_with("unmeta-tui-") && old().is_some_and(|d| d > Duration::from_secs(2 * 86400)) {
            let _ = fs::remove_dir_all(e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("unmeta-test-tui-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[cfg(unix)]
    #[test]
    fn every_way_to_drop_a_file() {
        let d = |s: &str| dropped(s, &|p| p == Path::new("/a/my game.apk")).iter().map(|p| p.display().to_string()).collect::<Vec<_>>();
        for s in ["/a/my game.apk", "/a/my\\ game.apk ", "'/a/my game.apk'", "\"/a/my game.apk\"\n", "file:///a/my%20game.apk", "file://computer/a/my%20game.apk"] {
            assert_eq!(d(s), ["/a/my game.apk"], "{s}");
        }
        assert_eq!(d("'/b/it'\\''s.apk'  /b/two.apk"), ["/b/it's.apk", "/b/two.apk"]);
        assert_eq!(d("/b/global-metadata.dat\n/b/libil2cpp.so"), ["/b/libil2cpp.so", "/b/global-metadata.dat"]);
        assert_eq!((d(""), d("''"), d("\\"), d("%zz%4")), (vec![], vec![], vec![], vec!["%zz%4".into()]));
        assert_eq!(percent("a%20b%zz%4%c3%a9%"), "a b%zz%4é%");
    }

    #[test]
    fn tab_keeps_home() {
        let list = [Pick { name: "Downloads/".into(), ..Default::default() }];
        assert_eq!(finish("~", &list).as_deref(), Some("~/Downloads/"));
    }

    #[test]
    fn typing_a_path() {
        let d = tmp("typing");
        for f in ["made-up-one.apk", "made-up-two.apk", "notes.txt", ".hidden.apk"] {
            fs::write(d.join(f), "x").unwrap();
        }
        fs::create_dir(d.join("more")).unwrap();
        let s = |x: &str| format!("{}/{x}", d.display());
        let names = |x: &str| typed(&s(x)).into_iter().map(|p| p.name).collect::<Vec<_>>();
        assert_eq!(names(""), ["made-up-one.apk", "made-up-two.apk", "more/"]);
        assert_eq!((names("MADE-UP-T"), names(".h")), (vec!["made-up-two.apk".into()], vec![".hidden.apk".to_string()]));
        assert_eq!(finish(&s("ma"), &typed(&s("ma"))), Some(s("made-up-")));
        assert_eq!((finish(&s("mo"), &typed(&s("mo"))), finish(&s("made-up-"), &typed(&s("made-up-")))), (Some(s("more/")), None));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn settings_leave_an_existing_part_alone() {
        let d = tmp("part");
        let f = d.join("tui");
        let part = f.with_extension(format!("part{}", std::process::id()));
        fs::write(&part, "other").unwrap();
        remember(&f, &[], &Settings::default());
        assert_eq!(fs::read(part).unwrap(), b"other");
        assert!(!f.exists());
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn remembers() {
        let d = tmp("remember");
        let (f, app) = (d.join("tui"), d.join("made up é.apk"));
        let set = Settings { on: [true, false, true, false], limit: 2 };
        remember(&f, &[vec![app.clone()], vec![d.join("a\tb.apk")], vec![app.clone(), d.join("two")]], &set);
        let (r, s) = remembered(&f);
        assert_eq!((r, s.on, s.limit), (vec![vec![app.clone()], vec![app, d.join("two")]], set.on, 2));
        fs::write(&f, "open\nopen\tnot/all/of/it\nget\t11111111\nminutes\t99\n???").unwrap();
        let (r, s) = remembered(&f);
        assert_eq!((r.len(), s.on, s.limit), (0, [true; 4], 0));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn what_came_out() {
        let d = tmp("out");
        fs::create_dir_all(d.join("assets/bin/Data")).unwrap();
        fs::write(d.join("assets/bin/Data/global-metadata.dat"), [0xaf, 0x1b, 0xb1, 0xfa, 0]).unwrap();
        fs::write(d.join("b.txt"), "one\n\ttwo\x20\n").unwrap();
        let r = rows(&d, &d, 0, &["b.txt".into()]);
        assert_eq!(r.iter().map(|r| (&r.name[..], r.open, r.got)).collect::<Vec<_>>(), [("assets/bin/Data", Some(false), false), ("b.txt", None, true)]);
        assert!(rows(&r[0].path, &d, 1, &["global-metadata.dat v31".into()])[0].got);
        assert_eq!(weigh(&d, &|| true), 5 + 10);
        let p = preview(&d.join("b.txt"));
        assert_eq!((p.raw, &p.about[..], p.lines), (false, "10 bytes", vec!["one".to_string(), "\ttwo ".into()]));
        let p = preview(&r[0].path.join("global-metadata.dat"));
        assert!(p.raw && p.lines[0].starts_with("000000  af 1b b1 fa 00 ") && p.lines[0].ends_with("  ....."), "{:?}", p.lines);
        assert_eq!(free(&d, "b", ".txt"), d.join("b 2.txt"));
        // a link out of the folder is only a link
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/etc", d.join("link")).unwrap();
            assert!(rows(&d, &d, 0, &[]).iter().any(|r| r.name == "link" && r.open.is_none()));
            assert!(preview(&d.join("link")).lines.is_empty());
        }
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn how_long_ago() {
        let t = |s: u64| ago(Some(SystemTime::now() - Duration::from_secs(s)));
        assert_eq!([t(5), t(300), t(3700), t(7300), t(90_000), t(3 * 86400), t(20 * 86400), t(70 * 86400), t(400 * 86400)],
            ["just now", "5 min ago", "an hour ago", "2 hours ago", "yesterday", "3 days ago", "2 weeks ago", "2 months ago", "13 months ago"]);
    }
}
