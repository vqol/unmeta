//! apps that aren't unity: make a fake one with something encrypted in it, want every file back exactly.
//! needs clang, lld and python3. no real apps.
use std::{collections::BTreeMap, fs, path::{Path, PathBuf}, process::Command};

fn fake(kind: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("app_{kind}"));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    let o = Command::new("python3").arg(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fake/app.py")).arg(kind).arg(&d).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    d
}

fn files(d: &Path) -> BTreeMap<String, Vec<u8>> {
    let (mut todo, mut out) = (vec![d.to_path_buf()], BTreeMap::new());
    while let Some(p) = todo.pop() {
        for f in fs::read_dir(p).unwrap().map(|f| f.unwrap().path()) {
            match f.is_dir() {
                true => todo.push(f),
                false => drop(out.insert(f.strip_prefix(d).unwrap().display().to_string(), fs::read(&f).unwrap())),
            }
        }
    }
    out
}

/// Err = what it said when it refused
fn unlock(d: &Path) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let zip = d.join("out.zip");
    let o = Command::new(env!("CARGO_BIN_EXE_unmeta")).arg(d.join("app.apk")).arg(&zip).arg("-v").output().unwrap();
    let said = String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr);
    if !o.status.success() {
        assert!(!zip.exists(), "failed but still wrote a file:\n{said}");
        return Err(said);
    }
    // python unpacks it, so it's not our own zip code agreeing with itself
    let to = d.join("got");
    let o = Command::new("python3").args(["-m", "zipfile", "-e"]).arg(&zip).arg(&to).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    Ok(files(&to))
}

fn exact(kind: &str) {
    let d = fake(kind);
    let (got, want) = (unlock(&d).unwrap_or_else(|e| panic!("{kind}: {e}")), files(&d.join("want")));
    assert_eq!(got.keys().collect::<Vec<_>>(), want.keys().collect::<Vec<_>>(), "{kind}");
    assert!(got == want, "{kind}: wrong bytes");
}

#[test]
fn encrypted_scripts() {
    for kind in ["js", "js_not_squashed", "key_in_code", "key_is_bytes", "short_key", "lua", "half"] {
        exact(kind);
    }
}

/// real exports, unlocked ones came out of godot too
#[test]
fn godot() {
    for kind in ["godot_v3", "godot_v4", "godot_v48", "godot_v48_phone2", "godot_v48_phone3"] {
        exact(kind);
    }
}

#[test]
fn says_when_it_cant() {
    let said = unlock(&fake("no_key")).unwrap_err();
    assert!(said.contains("error: 2 files are locked"), "{said}");
    // the list of what's in there is encrypted, it still has to say so
    let o = Command::new(env!("CARGO_BIN_EXE_unmeta")).arg(fake("godot_v4").join("app.apk")).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&o.stdout), "made with: godot\n10 files are locked with godot's own encryption: game.pck ...\n");
    let said = unlock(&fake("nothing_locked")).unwrap_err();
    assert!(said.contains("error: nothing in this app looks locked"), "{said}");
}

/// the phone and desktop apps read these lines
#[test]
fn talks_to_the_ui() {
    let d = fake("half");
    let o = Command::new(env!("CARGO_BIN_EXE_unmeta")).arg(d.join("app.apk")).arg(d.join("out.zip")).args(["--ui", "-t", "1"]).output().unwrap();
    let said = String::from_utf8_lossy(&o.stdout).into_owned();
    let told: Vec<&str> = said.lines().filter(|l| l.starts_with('@')).collect();
    assert_eq!(told, ["@made cocos", "@locked 2 jsc", "@got 53 assets/src/settings.js", "@left 1"], "{said}");
}
