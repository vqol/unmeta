//! `unmeta build`: an app taken apart with --smali, changed, and put back together. needs python3 and openssl.
//! APKSIGNER, ZIPALIGN and AAPT2 can say where google's own tools are, then those have to like it too
use std::{collections::BTreeMap, fs, path::PathBuf, process::{Command, Output}, sync::atomic::{AtomicUsize, Ordering::Relaxed}};

const FAKE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fake");

struct Dir(PathBuf);

impl Dir {
    fn new() -> Dir {
        static NTH: AtomicUsize = AtomicUsize::new(0);
        let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("build_{}", NTH.fetch_add(1, Relaxed)));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        Dir(d)
    }

    fn at(&self, n: &str) -> PathBuf {
        self.0.join(n)
    }

    fn write(&self, n: &str, s: impl AsRef<[u8]>) {
        fs::create_dir_all(self.at(n).parent().unwrap()).unwrap();
        fs::write(self.at(n), s).unwrap();
    }

    fn swap(&self, n: &str, from: &str, to: &str) {
        let s = fs::read_to_string(self.at(n)).unwrap();
        assert!(s.contains(from), "{n} has no {from}:\n{s}");
        self.write(n, s.replacen(from, to, 1));
    }

    fn unmeta(&self, args: &[&str]) -> Output {
        // its own home, the real one has a real key in it
        Command::new(env!("CARGO_BIN_EXE_unmeta")).args(args).current_dir(&self.0).env("HOME", &self.0).env("LOCALAPPDATA", &self.0).output().unwrap()
    }

    /// the made-up app with code, a library, and files that are packed in every way
    fn app(&self) {
        let code = r#"
import sys, zipfile
src, dex, out = sys.argv[1:]
old = zipfile.ZipFile(src)
with zipfile.ZipFile(out, "w") as z:
    def add(n, b, how):
        i = zipfile.ZipInfo(n)
        i.compress_type = how
        z.writestr(i, b)
    for i in old.infolist():
        add(i.filename, old.read(i), i.compress_type)
    dex = open(dex, "rb").read()
    add("classes.dex", dex, 8)
    # the same with another version in it, and its checksums
    import hashlib, zlib
    b = b"dex\n039\0" + bytes(24) + dex[32:]
    b = b[:12] + hashlib.sha1(b[32:]).digest() + b[32:]
    add("classes2.dex", b[:8] + zlib.adler32(b[12:]).to_bytes(4, "little") + b[12:], 0)
    add("assets/x.dex", dex, 8)
    add("lib/arm64-v8a/liba.so", b"\x7fELF" + bytes(5000), 0)
    add("lib/x86/liba.so", b"\x7fELF" + bytes(500), 8)
    add("assets/a b/\u00e9\u4e2d.txt", b"hi", 0)
    add("assets/" + "long" * 30 + ".bin", b"not much " * 90, 8)
    add("assets/A.txt", b"big", 0)
    add("assets/a.txt", b"small", 0)
    add("META-INF/services/x", b"stays", 8)
    add("META-INF/MANIFEST.MF", b"old", 8)
    add("META-INF/CERT.SF", b"old", 8)
    add("META-INF/CERT.RSA", b"old", 8)
"#;
        let ok = Command::new("python3").args(["-I", "-c", code]).args([format!("{FAKE}/res/app.apk"), format!("{FAKE}/smali/app.dex")]).arg(self.at("app.apk")).status().unwrap();
        assert!(ok.success());
    }

    fn apart(&self, app: &str, to: &str) -> String {
        let o = self.unmeta(&[app, to, "--smali"]);
        assert!(o.status.success(), "{o:?}");
        String::from_utf8(o.stdout).unwrap()
    }

    fn build(&self, from: &str, out: &str) -> Result<String, String> {
        let o = self.unmeta(&["build", from, out]);
        if !o.status.success() {
            assert!(!self.at(out).exists() && !self.at(&format!("{out}.part")).exists());
            return Err(String::from_utf8(o.stderr).unwrap());
        }
        Ok(String::from_utf8(o.stdout).unwrap())
    }

    /// everything in there as (name, what's in it), without unmeta's own two files
    fn files(&self, dir: &str) -> BTreeMap<String, Vec<u8>> {
        let (mut todo, mut out) = (vec![self.at(dir)], BTreeMap::new());
        while let Some(p) = todo.pop() {
            for f in fs::read_dir(p).unwrap().map(|f| f.unwrap().path()) {
                let n = f.strip_prefix(self.at(dir)).unwrap().to_str().unwrap().replace('\\', "/");
                match f.is_dir() {
                    true if n == "unmeta" => {}
                    true => todo.push(f),
                    false => drop(out.insert(n, fs::read(&f).unwrap())),
                }
            }
        }
        out
    }

    /// would a phone take it, and is everything but these files the same as before? says which signatures it has
    fn check(&self, apk: &str, different: &[&str]) -> String {
        let o = Command::new("python3").arg("-I").arg(format!("{FAKE}/signed.py")).args([self.at(apk), self.at("app.apk")]).args(different).output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        for (tool, args) in [("APKSIGNER", &["verify"][..]), ("ZIPALIGN", &["-c", "-P", "16", "4"])] {
            if let Ok(t) = std::env::var(tool) {
                let o = Command::new(t).args(args).arg(self.at(apk)).output().unwrap();
                assert!(o.status.success(), "{o:?}");
            }
        }
        String::from_utf8(o.stdout).unwrap().trim().into()
    }
}

#[track_caller]
fn same(got: &BTreeMap<String, Vec<u8>>, want: &BTreeMap<String, Vec<u8>>) {
    assert_eq!(got.keys().collect::<Vec<_>>(), want.keys().collect::<Vec<_>>());
    for (n, w) in want {
        assert!(got[n] == *w, "{n}\n{}\nshould be\n{}", String::from_utf8_lossy(&got[n]), String::from_utf8_lossy(w));
    }
}

#[test]
fn nothing_changed() {
    let d = Dir::new();
    d.app();
    d.apart("app.apk", "f");
    let all = d.files("f");
    // everything is in there, also what nobody asks for without --smali
    for n in ["smali/a/b/All.smali", "smali_classes2/a/b/All.smali", "smali_assets_x/a/b/All.smali", "2/assets/a.txt", "lib/x86/liba.so", "lib/arm64-v8a/liba.so", "assets/a b/é中.txt", "META-INF/services/x", "res/raw/hello.txt"] {
        assert!(all.contains_key(n), "{n} {:?}", all.keys());
    }
    assert!(!all.keys().any(|n| n.ends_with(".dex") || n.contains("CERT") || n.contains("MANIFEST.MF")));
    let said = d.build("f", "new.apk").unwrap();
    assert!(said.contains("nothing changed") && said.contains("can't update the app"), "{said}");
    // byte for byte, still squashed the same way
    assert_eq!(d.check("new.apk", &[]), "v2 v1 SHA-256");

    // the key: only one, only for its owner, and nobody ever sees it
    let key = if cfg!(windows) { "unmeta/tools/build-key" } else { ".unmeta-tools/build-key" };
    let secret = fs::read_to_string(d.at(key)).unwrap();
    assert!(!said.contains(&secret[..20]));
    #[cfg(unix)]
    assert_eq!(std::os::unix::fs::PermissionsExt::mode(&fs::metadata(d.at(key)).unwrap().permissions()) & 0o777, 0o600);
    d.build("f", "again.apk").unwrap();
    assert_eq!(fs::read(d.at("new.apk")).unwrap(), fs::read(d.at("again.apk")).unwrap());
    assert_eq!(fs::read_to_string(d.at(key)).unwrap(), secret);
    assert!(d.build("f", "app.apk/x.apk").is_err());
    let o = d.unmeta(&["build", "f", "new.apk"]);
    assert!(!o.status.success() && String::from_utf8_lossy(&o.stderr).contains("already there"));
}

#[test]
fn everything_changed() {
    let d = Dir::new();
    d.app();
    d.apart("app.apk", "f");
    let v = |n: &str| format!("f/res/values/{n}.xml");
    let end = "</resources>\n";
    d.swap(&v("strings"), "name=\"app_name\">", "name=\"app_name\">my &amp; <b>own</b> ");
    d.swap(&v("strings"), end, "    <string name=\"zz_new\">12</string>\n    <string name=\"zz_ref\">@string/zz_new</string>\n    <string name=\"zz_spaces\">\"  中\\n\"</string>\n</resources>\n");
    d.swap(&v("colors"), end, "    <color name=\"zz_red\">#f00</color>\n</resources>\n");
    d.swap(&v("dimens"), end, "    <dimen name=\"zz_wide\">13.5dp</dimen>\n</resources>\n");
    d.swap(&v("arrays"), end, "    <array name=\"zz_all\">\n        <item>1</item>\n        <item>\\u0031</item>\n        <item>@color/zz_red</item>\n    </array>\n</resources>\n");
    d.swap(&v("styles"), end, "    <style name=\"Zz\" parent=\"@android:style/Theme\">\n        <item name=\"android:textColor\">@color/zz_red</item>\n        <item name=\"android:windowSoftInputMode\">adjustPan|stateHidden</item>\n    </style>\n</resources>\n");
    d.swap(&v("attrs"), end, "    <attr name=\"zz_way\" format=\"integer\">\n        <enum name=\"zz_up\" value=\"5\" />\n    </attr>\n</resources>\n");
    // phones it had nothing for until now
    d.write("f/res/values-tlh/strings.xml", "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<resources>\n    <string name=\"app_name\">nuqneH</string>\n    <string name=\"zz_new\">chu</string>\n</resources>\n");
    d.write("f/res/drawable-xhdpi/zz_pic.png", b"\x89PNG not really");
    d.write("f/res/layout/zz_page.xml", "<!-- mine -->\n<View xmlns:tools='http://schemas.android.com/tools' tools:context='.X'\n xmlns:android=\"http://schemas.android.com/apk/res/android\" android:id=\"@+id/zz_id\" xmlns:app=\"http://schemas.android.com/apk/res-auto\" app:zz_way=\"zz_up\"\n android:text=\"@string/zz_new\" android:layout_height='20dp' android:layout_width=\"match_parent\" style=\"@style/Zz\"/>");
    d.swap("f/AndroidManifest.xml", "4.2 beta", "5");
    d.swap("f/AndroidManifest.xml", "android:allowBackup=\"false\"", "android:allowBackup=\"true\"");
    d.write("f/smali_classes2/zz.smali", ".class public Lzz;\n.super Ljava/lang/Object;\n");
    d.write("f/smali_classes3/zz3.smali", ".class public Lzz3;\n.super Ljava/lang/Object;\n");
    d.write("f/assets/new/a.txt", "new");
    d.write("f/lib/x86/liba.so", "\x7fELF other");
    d.write("f/.DS_Store", "junk");
    fs::remove_file(d.at("f/assets/A.txt")).unwrap();
    // the ids are for us, unmeta numbers them itself
    let said = d.build("f", "new.apk").unwrap();
    d.check("new.apk", &["resources.arsc", "AndroidManifest.xml", "classes2.dex", "classes3.dex", "assets/new/a.txt", "assets/A.txt", "lib/x86/liba.so", "res/layout/zz_page.xml", "res/drawable-xhdpi/zz_pic.png"]);
    assert!(said.contains("gone: assets/A.txt") && said.contains("new: assets/new/a.txt, classes3.dex"), "{said}");

    // the version of the old one stays, and a new one gets the one of the first
    let code = "import sys,zipfile; z=zipfile.ZipFile(sys.argv[1]); print(*[z.read(n)[4:7].decode() for n in ('classes.dex','classes2.dex','classes3.dex')])";
    let o = Command::new("python3").args(["-I", "-c", code]).arg(d.at("new.apk")).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), "038 039 038");

    d.apart("new.apk", "g");
    let mut want = d.files("f");
    want.remove(".DS_Store");
    // it only had to go somewhere else because of the one that's gone
    let small = want.remove("2/assets/a.txt").unwrap();
    want.insert("assets/a.txt".into(), small);
    let ids: Vec<&str> = "color/zz_red dimen/zz_wide array/zz_all style/Zz attr/zz_way id/zz_up id/zz_id drawable/zz_pic layout/zz_page string/zz_new string/zz_ref string/zz_spaces".split(' ').collect();
    let mut got = d.files("g");
    // new numbers only where there were none
    let (old, new) = (String::from_utf8(want.remove("res/values/public.xml").unwrap()).unwrap(), String::from_utf8(got.remove("res/values/public.xml").unwrap()).unwrap());
    let old: Vec<&str> = old.lines().collect();
    let more: Vec<&str> = new.lines().filter(|l| !old.contains(l)).collect();
    assert!(old.iter().all(|l| new.contains(l)) && more.len() == ids.len(), "{more:#?}");
    for i in ids {
        let (kind, name) = i.split_once('/').unwrap();
        assert!(more.iter().any(|l| l.contains(&format!("type=\"{kind}\" name=\"{name}\""))), "{i}");
    }
    // written the way unmeta does it
    want.insert("res/layout/zz_page.xml".into(), "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<View\n    xmlns:android=\"http://schemas.android.com/apk/res/android\"\n    xmlns:app=\"http://schemas.android.com/apk/res-auto\"\n    android:id=\"@id/zz_id\"\n    android:layout_width=\"match_parent\"\n    android:layout_height=\"20dp\"\n    android:text=\"@string/zz_new\"\n    app:zz_way=\"zz_up\"\n    style=\"@style/Zz\" />\n".into());
    let known = String::from_utf8(want["res/values/ids.xml"].clone()).unwrap().replace(end, "    <item type=\"id\" name=\"zz_id\" />\n    <item type=\"id\" name=\"zz_up\" />\n</resources>\n");
    want.insert("res/values/ids.xml".into(), known.into());
    let lines = |b: &Vec<u8>| { let mut l: Vec<String> = String::from_utf8_lossy(b).lines().map(|l| l.into()).collect(); l.sort(); l };
    for n in ["res/layout/zz_page.xml", "AndroidManifest.xml"] {
        // the order of the attributes says nothing
        assert_eq!(lines(&got.remove(n).unwrap()).iter().map(|l| l.trim_end_matches([' ', '/', '>'])).collect::<Vec<_>>(), lines(&want.remove(n).unwrap()).iter().map(|l| l.trim_end_matches([' ', '/', '>'])).collect::<Vec<_>>());
    }
    same(&got, &want);

    if let Ok(aapt2) = std::env::var("AAPT2") {
        let o = Command::new(aapt2).args(["dump", "resources"]).arg(d.at("new.apk")).output().unwrap();
        let text = String::from_utf8_lossy(&o.stdout);
        for l in ["() (styled string) \"my & own Notes\" b:5,7", "(tlh) \"nuqneH\"", "() \"  \u{4e2d}\n\"", "() #ffff0000", "() 13.500000dp", "(xhdpi) (file) res/drawable-xhdpi/zz_pic.png type=PNG"] {
            assert!(o.status.success() && text.contains(l), "no {l} in\n{text}");
        }
    }
}

/// what can't be right doesn't become an apk
#[test]
fn says_no() {
    let d = Dir::new();
    d.app();
    d.apart("app.apk", "f");
    let strings = "f/res/values/strings.xml";
    let add = |s: &str| fs::read_to_string(d.at(strings)).unwrap().replace("</resources>", &format!("{s}</resources>"));
    let page = |s: &str| format!("<View xmlns:android=\"http://schemas.android.com/apk/res/android\" {s}/>");
    let manifest = fs::read_to_string(d.at("f/AndroidManifest.xml")).unwrap();
    let public = fs::read_to_string(d.at("f/res/values/public.xml")).unwrap();
    for (n, s, why) in [
        (strings, add("<string name='zz'>@string/nope</string>"), "there's no @string/nope"),
        (strings, add("<string name='app_name'>x</string>"), "in there twice"),
        (strings, add("<string name='zz'>a"), "strings.xml, line "),
        (strings, add("<string name='z z'>a</string>"), "isn't a name"),
        (strings, add("<string name='zz'>\"a</string>"), "a \" is missing"),
        (strings, add("<color name='zz'>red</color>"), "isn't something <color> can be"),
        (strings, add("<menu name='zz'>red</menu>"), "can't pack <menu>"),
        (strings, add("<style name='zz.a'/>"), "no style zz"),
        (strings, add("<style name='zz' parent=''><item name='android:nope'>1</item></style>"), "no attribute android:nope"),
        (strings, add("<item type='menu' name='zz'>1</item>"), "has no menu at all"),
        ("f/res/values-dogs/a.xml", "<resources><string name='zz'>a</string></resources>".into(), "kind of phone"),
        ("f/res/layout/zz.xml", page("android:layout_width='wide'"), "layout_width can't be \"wide\""),
        ("f/res/layout/zz.xml", page("android:nope='1'"), "android has no attribute called nope"),
        ("f/res/layout/zz.xml", page("app:x='1'"), "xmlns:app"),
        ("f/res/layout/main.png", "x".into(), "already a layout/main"),
        ("f/res/x.png", "x".into(), "isn't somewhere android looks"),
        ("f/res/values/public.xml", public.replacen("name=\"app_name\" id=\"0x7f0d00", "name=\"app_name\" id=\"0x7f0dff", 1), "has to stay 0x7f0d00"),
        ("f/AndroidManifest.xml", manifest.replace("</manifest>", ""), "never gets closed"),
        ("f/AndroidManifest.xml", String::new(), "nothing in it"),
        ("f/smali/a.smali", ".class La;\n.super".into(), "smali: "),
        ("f/smali_classes5/a.smali", ".class La;\n.super Lb;\n".into(), "but no classes3.dex"),
        ("f/smali_what/a.smali", ".class La;\n.super Lb;\n".into(), "only smali_classes2"),
        ("f/unmeta/files.txt", "x\ny".into(), "files.txt is damaged"),
        ("f/unmeta/files.txt", "x\na same 99999999 b".into(), "files.txt is damaged"),
        ("f/unmeta/original.apk", "PK".into(), "damaged"),
    ] {
        let was = fs::read(d.at(n)).ok();
        d.write(n, &s);
        let e = d.build("f", "new.apk").expect_err(why);
        assert!(e.contains(why), "{n}: {e}, not {why}");
        match was { Some(b) => fs::write(d.at(n), b).unwrap(), None => fs::remove_file(d.at(n)).unwrap() }
    }
    for (n, why) in [("f/AndroidManifest.xml", "no app works without"), ("f/unmeta/original.apk", "original.apk is missing"), ("f/unmeta/files.txt", "files.txt")] {
        fs::rename(d.at(n), d.at("aside")).unwrap();
        let e = d.build("f", "new.apk").expect_err(why);
        assert!(e.contains(why), "{n}: {e}, not {why}");
        fs::rename(d.at("aside"), d.at(n)).unwrap();
    }
    d.build("f", "new.apk").unwrap();
    d.check("new.apk", &[]);
}

/// a picture can go and get another one in its place, and what the table says about it goes along
#[test]
fn swapped_files() {
    let d = Dir::new();
    d.app();
    d.apart("app.apk", "f");
    fs::remove_file(d.at("f/res/drawable/note.xml")).unwrap();
    d.write("f/res/drawable/note.png", b"\x89PNG a picture");
    fs::remove_file(d.at("f/res/xml/words.xml")).unwrap();
    d.build("f", "new.apk").unwrap();
    d.check("new.apk", &["resources.arsc", "res/drawable/note.xml", "res/drawable/note.png", "res/xml/words.xml"]);
    d.apart("new.apk", "g");
    let (mut got, mut want) = (d.files("g"), d.files("f"));
    // the name of what's gone isn't used by anything anymore
    let (got, want) = (String::from_utf8(got.remove("res/values/public.xml").unwrap()).unwrap(), String::from_utf8(want.remove("res/values/public.xml").unwrap()).unwrap());
    assert_eq!(got.lines().collect::<Vec<_>>(), want.lines().filter(|l| !l.contains("\"words\"")).collect::<Vec<_>>());
}

/// apps in pieces can't be put back, and that gets said before somebody does all the work
#[test]
fn pieces() {
    let d = Dir::new();
    d.app();
    let o = d.unmeta(&["app.apk", concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fake/res/short.apk"), "f", "--smali"]);
    assert!(o.status.success() && String::from_utf8_lossy(&o.stdout).contains("apps in pieces can't be put back together"), "{o:?}");
    assert!(d.build("f", "new.apk").unwrap_err().contains("several pieces"));
    // but one that's only wrapped is fine
    let code = "import sys,zipfile; z=zipfile.ZipFile(sys.argv[2],'w'); z.write(sys.argv[1],'base.apk'); z.writestr('icon.txt','x')";
    assert!(Command::new("python3").args(["-I", "-c", code]).args([d.at("app.apk"), d.at("a.xapk")]).status().unwrap().success());
    d.apart("a.xapk", "g");
    d.build("g", "new.apk").unwrap();
    d.check("new.apk", &[]);
}

/// nobody can lock a file again, so a change in one of those can't get lost quietly
#[test]
fn locked_files() {
    let d = Dir::new();
    let ok = Command::new("python3").arg(format!("{FAKE}/app.py")).arg("any_dll").arg(&d.0).status().unwrap();
    assert!(ok.success());
    let code = "import sys,zipfile; zipfile.ZipFile(sys.argv[1],'a').writestr('AndroidManifest.xml',zipfile.ZipFile(sys.argv[2]).read('AndroidManifest.xml'))";
    assert!(Command::new("python3").args(["-I", "-c", code]).arg(d.at("app.apk")).arg(format!("{FAKE}/res/app.apk")).status().unwrap().success());
    d.apart("app.apk", "f");
    d.build("f", "new.apk").unwrap();
    d.check("new.apk", &[]);
    let list = fs::read_to_string(d.at("f/unmeta/files.txt")).unwrap();
    let open = list.lines().find(|l| l.contains(" locked ")).expect(&list).splitn(4, ' ').nth(3).unwrap();
    d.write(&format!("f/{open}"), "mine");
    assert!(d.build("f", "no.apk").unwrap_err().contains("was locked in the app"));
}

/// which signature it needs depends on the oldest phone it's for
#[test]
fn old_phones() {
    let d = Dir::new();
    d.app();
    d.apart("app.apk", "f");
    for (old, new, what) in [("23", "24", "v2"), ("24", "18", "v2 v1 SHA-256"), ("18", "17", "v2 v1 SHA1"), ("17", "Q", "v2 v1 SHA1")] {
        d.swap("f/AndroidManifest.xml", &format!("minSdkVersion=\"{old}\""), &format!("minSdkVersion=\"{new}\""));
        let out = format!("{new}.apk");
        d.build("f", &out).unwrap();
        assert_eq!(d.check(&out, &["AndroidManifest.xml"]), what);
    }
}
