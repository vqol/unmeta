//! apps that aren't unity: make a fake one with something encrypted in it, want every file back exactly.
//! needs clang, lld and python3. no real apps.
use std::{collections::BTreeMap, fs, path::{Path, PathBuf}, process::Command, sync::atomic::{AtomicUsize, Ordering::Relaxed}};

fn fake(kind: &str) -> PathBuf {
    // tests run at the same time, so two of them can't share one
    static NTH: AtomicUsize = AtomicUsize::new(0);
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("app_{kind}_{}", NTH.fetch_add(1, Relaxed)));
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
    // python unpacks it, so it's not our own zip code agreeing with itself. extractall, not the `-m zipfile` cli: that
    // cli changed in python 3.14 and broke the build
    let to = d.join("got");
    let code = "import zipfile,sys; zipfile.ZipFile(sys.argv[1]).extractall(sys.argv[2])";
    let o = Command::new("python3").args(["-I", "-c", code]).arg(&zip).arg(&to).output().unwrap();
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

/// normal apps that hide a file, one for every way we know
#[test]
fn any_app() {
    let kinds = ["ecb", "cbc", "cbc_256", "iv_in_front", "hidden_dex", "array", "gcm", "des", "des3", "rc4", "xor", "in_resources", "in_lib", "ctr", "ctr_iv", "dll", "dll_xor", "lua", "hermes", "key_in_code", "long_key_in_code", "java_made", "java_handed", "java_pbkdf2", "java_pbkdf2_256"];
    let bad: Vec<String> = kinds.iter().filter_map(|k| std::panic::catch_unwind(|| exact(&format!("any_{k}"))).err().map(|_| k.to_string())).collect();
    assert!(bad.is_empty(), "{bad:?}");
}

/// the real code is hidden in a file, and only the app's own lib knows how to open it
#[test]
fn code_that_a_lib_unpacks() {
    for kind in ["loaded", "context", "bytes", "name"] {
        exact(&format!("any_packed_{kind}"));
    }
    // one wrong byte and the checksum doesn't fit anymore
    let said = unlock(&fake("any_packed_broken")).unwrap_err();
    assert!(said.contains("error: 1 file is locked"), "{said}");
}

/// most of the file comes out right with any iv. most isn't good enough
#[test]
fn right_key_but_no_iv() {
    for kind in ["any_unknown_iv", "any_unknown_iv_text", "any_dll_unknown_iv", "any_lua_close_iv"] {
        let said = unlock(&fake(kind)).unwrap_err();
        assert!(said.contains("error: 1 file is locked"), "{kind}: {said}");
    }
    assert!(unlock(&fake("any_unknown_iv_text")).unwrap_err().contains("found the right key"));
}

/// a file nobody knows can look encrypted and just be squashed or so. no reason to keep the code back
#[test]
fn looks_locked_but_who_knows() {
    let (_, got, said) = folder("any_no_key", &["--ui"]);
    assert_eq!(got.into_keys().collect::<Vec<_>>(), ["classes.dex", "lib/arm64-v8a/libthing.so"]);
    assert!(said.contains("@left 1\n"), "{said}");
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

/// no .zip or .dat at the end = a folder with all the code, unlocked or not
fn folder(kind: &str, more: &[&str]) -> (PathBuf, BTreeMap<String, Vec<u8>>, String) {
    let d = fake(kind);
    let o = Command::new(env!("CARGO_BIN_EXE_unmeta")).arg(d.join("app.apk")).arg(d.join("code")).args(more).output().unwrap();
    assert!(o.status.success(), "{o:?}");
    let got = files(&d.join("code"));
    assert!(!d.join("code.part").exists());
    (d, got, String::from_utf8_lossy(&o.stdout).into_owned())
}

#[test]
fn folder_with_all_the_code() {
    for (kind, lib) in [("js", "libcocos2djs.so"), ("half", "libcocos2djs.so"), ("lua", "libcocos2dlua.so"), ("godot_v48", "libgodot_android.so"), ("nothing_locked", "libgame.so")] {
        let (d, got, said) = folder(kind, &["--ui"]);
        let mut want = files(&d.join("want"));
        want.insert("classes.dex".into(), b"dex\n035\0".repeat(99));
        want.insert(format!("lib/arm64-v8a/{lib}"), fs::read(d.join("lib.so")).unwrap());
        if kind == "nothing_locked" {
            want.insert("assets/a.js".into(), b"let a = 1".to_vec());
        }
        assert_eq!(got.keys().collect::<Vec<_>>(), want.keys().collect::<Vec<_>>(), "{kind}");
        assert!(got == want, "{kind}: wrong bytes");
        assert!(said.contains("|Save=the files to save\n") && steps(&said) == 4 - (kind == "nothing_locked") as usize * 2, "{kind}: {said}");
        assert_eq!(said.contains("@left 1\n"), kind == "half", "{said}");
    }
}

/// can't unlock it = no folder that looks finished. asking for just the rest is fine
#[test]
fn folder_without_the_locked_files() {
    let d = fake("no_key");
    let run = |more: &[&str]| Command::new(env!("CARGO_BIN_EXE_unmeta")).arg(d.join("app.apk")).arg(d.join("code")).args(more).output().unwrap();
    assert!(!run(&[]).status.success() && !d.join("code").exists() && !d.join("code.part").exists());
    let o = run(&["--skip-locked"]);
    assert!(o.status.success() && String::from_utf8_lossy(&o.stdout).contains("2 still locked"), "{o:?}");
    assert_eq!(files(&d.join("code")).into_keys().collect::<Vec<_>>(), ["classes.dex", "lib/arm64-v8a/libcocos2djs.so"]);
    // never mix it into something that's already there
    let o = run(&["--skip-locked"]);
    assert!(!o.status.success() && String::from_utf8_lossy(&o.stderr).contains("already"), "{o:?}");
}

#[test]
fn folder_keeps_everything_inside() {
    let (d, got, _) = folder("bad_names", &[]);
    let mut js: Vec<_> = got.iter().filter(|(n, _)| n.ends_with(".js")).map(|(_, b)| b.clone()).collect();
    js.sort();
    assert_eq!(js, (0..10).map(|i| format!("let a = {i}").into_bytes()).collect::<Vec<_>>(), "{:?}", got.keys());
    assert!(!d.join("out.js").exists() && !d.parent().unwrap().join("out.js").exists());
    for n in got.keys() {
        assert!(n.split('/').all(|p| p.len() < 200 && !p.contains([':', '*', '?', '\\']) && !p.ends_with(['.', ' ']) && p != "CON.js"), "{n}");
    }
}

/// checks the progress lines and gives back the last step it got to
fn steps(said: &str) -> usize {
    let all = said.lines().filter_map(|l| l.strip_prefix("@stages ")).next_back().expect(said).split('|').count();
    let (mut step, mut last) = (0, 0);
    for l in said.lines().filter_map(|l| l.strip_prefix("@at ")) {
        let w: Vec<&str> = l.splitn(3, ' ').collect();
        let (s, part): (usize, usize) = (w[0].parse().unwrap(), w[1].parse().unwrap());
        assert!((1..=all).contains(&s) && part <= 1000 && !w[2].is_empty(), "{l}");
        // only finding the next loader goes back a step
        assert!(s > step || s == step && part >= last || s == 2, "went backwards at {l}:\n{said}");
        (step, last) = (s, part);
    }
    step
}

#[test]
fn says_where_it_got_stuck() {
    let d = fake("no_key");
    let o = Command::new(env!("CARGO_BIN_EXE_unmeta")).arg(d.join("app.apk")).arg(d.join("out.zip")).arg("--ui").output().unwrap();
    assert!(!o.status.success());
    assert_eq!(steps(&String::from_utf8_lossy(&o.stdout)), 2);
}

/// the phone and desktop apps read these lines
#[test]
fn talks_to_the_ui() {
    let d = fake("half");
    let o = Command::new(env!("CARGO_BIN_EXE_unmeta")).arg(d.join("app.apk")).arg(d.join("out.zip")).args(["--ui", "-t", "1"]).output().unwrap();
    let said = String::from_utf8_lossy(&o.stdout).into_owned();
    let told: Vec<&str> = said.lines().filter(|l| l.starts_with('@') && !l.starts_with("@at ")).collect();
    assert_eq!(steps(&said), 3);
    assert_eq!(told, ["@stages Read=the app's files|Find key=the keys to try|Unlock=the locked files", "@made cocos", "@locked 2 jsc", "@got 53 assets/src/settings.js", "@left 1"], "{said}");
}

#[test]
fn unity_assets() {
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fake/unity.py");
    let run = |a: &[&str]| {
        let o = Command::new("python3").arg(script).args(a).output().unwrap();
        assert!(o.status.success(), "{a:?}: {}", String::from_utf8_lossy(&o.stderr));
    };
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("unity_assets");
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    // one for every time a row changed
    for version in ["2017.1", "2017.3", "2018.1", "2018.2", "2018.3", "2019.1", "2019.4", "2020.1", "2020.2", "2022.1", "2022.2", "2023.2", "6000.0", "6000.2", "6000.6"] {
        for how in ["loose", "split", "far", "plain", "lz4", "lzma", "apart"] {
            let p = |n: &str| d.join(format!("{version}-{how}{n}")).display().to_string();
            run(&["make", &p(".apk"), version, how]);
            let save = |b: &[u8], n: &str| {
                fs::write(p(".apk"), b).unwrap();
                let o = Command::new(env!("CARGO_BIN_EXE_unmeta")).args([&p(".apk"), &p(n), "--assets"]).output().unwrap();
                String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr)
            };
            let whole = fs::read(p(".apk")).unwrap();
            let said = save(&whole, "");
            assert!(!said.contains("not saved"), "{version} {how}: {said}");
            run(&["check", &p("")]);
            assert_eq!(files(Path::new(&p(""))).len(), 8, "{version} {how}: {said}");
        }
    }
}

/// which picture goes on which model, and nothing when the game doesn't say for sure
#[test]
fn unity_models_with_pictures() {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("dressed");
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    let run = |a: &str, p: PathBuf| {
        let o = Command::new("python3").arg(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fake/unity.py")).arg(a).arg(p).output().unwrap();
        assert!(o.status.success(), "{a}: {}", String::from_utf8_lossy(&o.stderr));
    };
    run("dressed", d.join("app.apk"));
    let o = Command::new(env!("CARGO_BIN_EXE_unmeta")).arg(d.join("app.apk")).arg(d.join("out")).arg("--assets").output().unwrap();
    assert!(o.status.success(), "{o:?}");
    run("check_dressed", d.join("out"));
}

/// buttons, watermarks and light maps are in every unity game, nobody's looking for those
#[test]
fn only_the_games_own_assets() {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("common");
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    let o = Command::new("python3").arg(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fake/unity.py")).arg("common").arg(d.join("app.apk")).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let o = Command::new(env!("CARGO_BIN_EXE_unmeta")).arg(d.join("app.apk")).arg(d.join("out")).args(["--assets", "-v"]).output().unwrap();
    let said = String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr);
    let got = files(&d.join("out"));
    let mut got: Vec<&str> = got.keys().map(|n| n.trim_start_matches("unity assets/")).collect();
    got.sort();
    // the same name isn't enough: another size, or no light map that goes with it
    assert_eq!(got, ["classes.dex", "models/Cube.obj", "pictures/Background.png", "pictures/bumps.png", "pictures/button.png", "pictures/cave_dir.png", "pictures/hero_face.png", "pictures/wrong_way_dir.png",
        "res/drawable-hdpi/icon.png", "res/raw/abc_song.ogg", "texts/story.txt"], "{said}");
    assert!(said.contains("left out: 5 light maps, 8 that come with unity or android") && !said.contains("not saved"), "{said}");
    for n in ["UISprite", "cave_shadowmask", "Knob", "Sphere", "abc_btn_radio.png"] {
        assert!(said.contains(n), "{n}: {said}");
    }
}

/// lots of pictures get made at the same time. names, order and what's left out have to be like it was one by one
#[test]
fn same_assets_with_more_cores() {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("many_assets");
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    let o = Command::new("python3").arg(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fake/unity.py")).arg("many").arg(d.join("app.apk")).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let go = |cores: &str| {
        let o = Command::new(env!("CARGO_BIN_EXE_unmeta")).env("UNMETA_THREADS", cores).arg(d.join("app.apk")).arg(d.join(cores)).arg("--assets").output().unwrap();
        let said = String::from_utf8_lossy(&o.stdout).into_owned();
        assert!(o.status.success() && said.contains("assets: stopped early") && o.stderr.is_empty(), "{o:?}");
        files(&d.join(cores))
    };
    let one = go("1");
    // 90 times two pictures and a text, 13 pictures are broken. and the .dex
    assert_eq!(one.len(), 90 * 3 - 13 + 1);
    assert!(one.keys().any(|n| n.ends_with("hero_face (167).png")) && one["unity assets/texts/story (9).txt"].ends_with(b"\n8"));
    assert!(one["unity assets/pictures/hero_face.png"] != one["unity assets/pictures/hero_face (2).png"]);
    for cores in ["2", "6"] {
        assert!(go(cores) == one, "not the same with {cores} threads");
    }
}

/// jadx itself is only tried when it's here: JADX=/where/it/is. everybody else gets a pretend one
#[cfg(unix)]
#[test]
fn java_through_jadx() {
    use std::os::unix::fs::PermissionsExt;
    let d = fake("js");
    let save = |jadx: &str, to: &str| {
        let o = Command::new(env!("CARGO_BIN_EXE_unmeta")).args([&d.join("app.apk"), &d.join(to)]).arg("--source").env("JADX", jadx).output().unwrap();
        assert!(o.status.success(), "{o:?}");
        assert!(!d.join(format!("{to}.part")).exists());
        String::from_utf8_lossy(&o.stdout).into_owned()
    };
    let pretend = |name: &str, code: &str| {
        let p = d.join(name);
        // the 5th one is where it goes, the .dex files are behind the 7th
        fs::write(&p, format!("#!/bin/sh\nto=$5; shift 7\n{code}")).unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
        p.display().to_string()
    };
    let write = "mkdir -p $to/a && printf 'class B {}' > $to/a/B.java && printf 'progress: 1 of 2 (50%%)\\r'";
    let said = save(&pretend("good", &format!("{write}; head -c 3 $1 > $to/a/got.java")), "one");
    assert!(said.contains("--source: 2 java files\n"), "{said}");
    assert_eq!(files(&d.join("one/source")).into_iter().collect::<Vec<_>>(), [("java/a/B.java".into(), b"class B {}".to_vec()), ("java/a/got.java".into(), b"dex".to_vec())]);
    // quit halfway: the rest still gets saved, but nothing that looks like all of the code
    let said = save(&pretend("bad", &format!("{write}; exit 1")), "two");
    assert!(said.contains("stopped in the middle") && files(&d.join("two")).keys().all(|f| !f.starts_with("source")), "{said}");
    let said = save(&pretend("some", &format!("{write}; echo '// Method not decompiled: x' >> $to/a/B.java; exit 3")), "three");
    assert!(said.contains("1 java files. jadx couldn't do 1 methods"), "{said}");
    assert!(save("/not/there", "four").contains("isn't installed"));
}

/// the manifest, layouts, texts and styles as normal xml again. short.apk is the same app the way stores hand it out: files with short
/// names, and other ways to store the table. what's in want/ packs back to the same thing with google's own tool
#[test]
fn unpacks_androids_own_formats() {
    let res = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fake/res"));
    let want = files(&res.join("want"));
    for (apk, more) in [("app", None), ("short", None), ("short", Some("--assets"))] {
        let d = fake("js");
        let out = d.join("res");
        let o = Command::new(env!("CARGO_BIN_EXE_unmeta")).arg(res.join(format!("{apk}.apk"))).arg(&out).args(more).output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let mut got = files(&out);
        if more.is_some() {
            // with its old name back
            assert_eq!(got.remove("res/raw/hello.txt").unwrap(), fs::read(res.join("app/res/raw/hello.txt")).unwrap());
        }
        assert_eq!(got.keys().collect::<Vec<_>>(), want.keys().collect::<Vec<_>>(), "{apk}");
        for (n, b) in &want {
            assert_eq!(String::from_utf8_lossy(&got[n]), String::from_utf8_lossy(b), "{apk}: {n}");
        }
    }
}

#[test]
fn scrambled_texts_next_to_their_calls() {
    let d = std::env::temp_dir().join(format!("unmeta-scrambled-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let py = "import sys, zipfile\nwith zipfile.ZipFile(sys.argv[2], 'w') as z: z.write(sys.argv[1], 'classes.dex'); z.writestr('AndroidManifest.xml', b'x')";
    let o = Command::new("python3").args(["-I", "-c", py, concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fake/java/hidden.dex")]).arg(d.join("app.apk")).output().unwrap();
    assert!(o.status.success(), "{o:?}");
    for (to, more) in [("plain", &["--readable"][..]), ("smali", &["--readable", "--smali"])] {
        let o = Command::new(env!("CARGO_BIN_EXE_unmeta")).arg(d.join("app.apk")).arg(d.join(to)).args(more).output().unwrap();
        let said = String::from_utf8_lossy(&o.stdout);
        assert!(o.status.success() && said.contains("worked out 11 texts"), "{to}: {said}");
        let text = std::fs::read_to_string(d.join(to).join("classes.dex.txt")).unwrap();
        let lines: Vec<&str> = text.lines().filter(|l| l.contains("  # = ")).collect();
        // the call is still there, the text only comes after it
        assert!(lines.len() == 11 && lines.iter().all(|l| l.contains(": invoke-static {") && l.contains(")Ljava/lang/String;  # = \"")), "{to}: {lines:#?}");
        for t in ["api.example.com/v2", "SELECT * FROM users", "grüße 🎮 日本", "two layers"] {
            assert!(lines.iter().any(|l| l.ends_with(&format!("  # = \"{t}\""))), "{to}: {t}");
        }
    }
    let _ = std::fs::remove_dir_all(&d);
}
