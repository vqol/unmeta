//! apps straight from a phone, with a pretend adb. what it says is what the real one (37.0.3) and android say
#![cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

const PHONE: &str = r#"#!/bin/sh
# state: a folder with what this phone has. every call gets written down
d=$(dirname "$0"); echo "$*" >> "$d/calls"
case "$*" in
start-server) exit 0 ;;
"devices -l") printf 'List of devices attached\n'; cat "$d/devices" 2>/dev/null; [ -e "$d/joined" ] && printf '192.168.1.5:41234      device product:x model:Pixel_9 device:x transport_id:3\n'; echo; exit 0 ;;
"mdns services") printf 'List of discovered mdns services\nadb-other\t_adb-tls-connect._tcp\t192.168.1.50:1111\nadb-X-pair\t_adb-tls-pairing._tcp\t192.168.1.5:37000\nadb-X\t_adb-tls-connect._tcp\t192.168.1.5:41234\n'; exit 0 ;;
"pair 192.168.1.5:37000 123456") echo 'Successfully paired to 192.168.1.5:37000 [guid=adb-X]'; exit 0 ;;
pair*) echo 'Failed: Wrong password or connection was dropped.'; exit 1 ;;
"connect 192.168.1.5:41234") touch "$d/joined"; echo 'connected to 192.168.1.5:41234'; exit 0 ;;
# yes, it says 0 for this
connect*) echo "failed to connect to '$2': Connection refused"; exit 0 ;;
esac
[ "$1" = -s ] && [ "$2" = "$(cat "$d/serial")" ] || { echo "adb: device '$2' not found" >&2; exit 1; }
shift 2
case "$*" in
"shell getprop ro.serialno") echo ABC123 ;;
"shell pm list packages -3 --user 0") printf 'package:com.b.game\r\npackage:com.a.game\r\npackage:com.x;reboot\r\nnonsense\r\n' ;;
"shell pm path --user 0 com.a.game") cat "$d/paths" ;;
"shell pm path"*) exit 1 ;;
"shell stat -c %s "*) shift 4; for f in "$@"; do wc -c < "$d/app/${f##*/}"; done ;;
pull*) [ -e "$d/short" ] && { head -c 100 "$d/app/${2##*/}" > "$3"; exit 0; }; [ -e "$d/unplugged" ] && { head -c 100 "$d/app/${2##*/}" > "$3"; echo 'adb: error: failed to read copy response: EOF' >&2; exit 1; }
    cp "$d/app/${2##*/}" "$3"; echo "$2: 1 file pulled, 0 skipped." ;;
*) echo "what is $*" >&2; exit 1 ;;
esac
"#;

struct Phone(PathBuf);

impl Phone {
    /// one that's plugged in and has the made-up game on it, split in two
    fn new(name: &str) -> Phone {
        let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join("adb").join(name);
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("app")).unwrap();
        fs::create_dir_all(d.join("tmp")).unwrap();
        fs::write(d.join("adb"), PHONE).unwrap();
        fs::set_permissions(d.join("adb"), fs::Permissions::from_mode(0o755)).unwrap();
        let o = Command::new("python3").arg("-B").arg(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fake/app.py")).arg("nothing_locked").arg(d.join("made")).output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        fs::copy(d.join("made/app.apk"), d.join("app/base.apk")).unwrap();
        fs::copy(d.join("app/base.apk"), d.join("app/split_config.arm64_v8a.apk")).unwrap();
        let p = Phone(d);
        p.set("devices", "ABC123                 device usb:1-1 product:x model:Pixel_9 device:x transport_id:1\n");
        p.set("serial", "ABC123");
        p.set("paths", "package:/data/app/~~a1-_==/com.a.game-b2==/base.apk\r\npackage:/data/app/~~a1-_==/com.a.game-b2==/split_config.arm64_v8a.apk\r\n");
        p
    }
    fn set(&self, f: &str, s: &str) {
        fs::write(self.0.join(f), s).unwrap();
    }
    fn calls(&self) -> String {
        fs::read_to_string(self.0.join("calls")).unwrap_or_default()
    }
    /// what it said, and if it worked
    fn run(&self, args: &[&str]) -> (bool, String) {
        let o = Command::new(env!("CARGO_BIN_EXE_unmeta")).arg("adb").args(args).env("ADB", self.0.join("adb")).env("HOME", self.0.join("home")).env("TMPDIR", self.0.join("tmp")).current_dir(&self.0).output().unwrap();
        // never leaves gigabytes of apk behind
        assert_eq!(fs::read_dir(self.0.join("tmp")).unwrap().count(), 0, "{args:?}");
        (o.status.success(), String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr))
    }
}

#[test]
fn lists_phones_and_apps() {
    let p = Phone::new("lists");
    assert_eq!(p.run(&[]), (true, "ABC123  Pixel 9\n".into()));
    // that third one would restart the phone if it ever got into a command
    assert_eq!(p.run(&["apps"]), (true, "com.a.game\ncom.b.game\n".into()));
    assert_eq!(p.run(&["apps", "B.G"]), (true, "com.b.game\n".into()));
    p.set("devices", "ABC123                 unauthorized usb:1-1 transport_id:1\n");
    let (ok, said) = p.run(&["apps"]);
    assert!(!ok && said.contains("say yes on the phone"), "{said}");
    p.set("devices", "ABC123                 no permissions (missing udev rules? user is in the plugdev group); see [http://developer.android.com/tools/device.html] usb:1-1\n");
    let (ok, said) = p.run(&["apps"]);
    assert!(!ok && said.contains("udev"), "{said}");
    p.set("devices", "");
    let (ok, said) = p.run(&["apps"]);
    assert!(!ok && said.contains("no phone"), "{said}");
    // two of them: it has to be told which
    p.set("devices", "ABC123                 device model:Pixel_9\nXYZ                    device model:Other\n");
    let (ok, said) = p.run(&["apps"]);
    assert!(!ok && said.contains("--on") && said.contains("XYZ"), "{said}");
    assert_eq!(p.run(&["apps", "--on", "ABC123"]), (true, "com.a.game\ncom.b.game\n".into()));
}

#[test]
fn pulls_and_opens() {
    let p = Phone::new("pulls");
    let (ok, said) = p.run(&["com.a.game"]);
    assert!(ok && said.contains("made with"), "{said}");
    let (ok, said) = p.run(&["com.a.game", "out", "-t", "5"]);
    assert!(ok && said.contains("ok, ") && p.0.join("out").is_dir(), "{said}");
    // only the apks, exactly like they are on the phone
    let (ok, said) = p.run(&["get", "com.a.game", "kept"]);
    assert!(ok, "{said}");
    for (to, from) in [("com.a.game.apk", "base.apk"), ("com.a.game.split_config.arm64_v8a.apk", "split_config.arm64_v8a.apk")] {
        assert_eq!(fs::read(p.0.join("kept").join(to)).unwrap(), fs::read(p.0.join("app").join(from)).unwrap());
    }
    assert_eq!(fs::read_dir(p.0.join("kept")).unwrap().count(), 2);
    let (ok, said) = p.run(&["get", "com.a.game", "kept"]);
    assert!(!ok && said.contains("already"), "{said}");
}

#[test]
fn half_an_app_is_no_app() {
    for how in ["short", "unplugged"] {
        let p = Phone::new(how);
        p.set(how, "");
        let (ok, said) = p.run(&["get", "com.a.game", "kept"]);
        assert!(!ok && !p.0.join("kept").exists(), "{how}: {said}");
        let (ok, said) = p.run(&["com.a.game", "out"]);
        assert!(!ok && !p.0.join("out").exists(), "{how}: {said}");
    }
}

#[test]
fn a_phone_that_lies() {
    let p = Phone::new("lies");
    for bad in ["package:base.apk\n", "package:/data/app/x/..\n", "package:/data/app/x/base.txt\n", "package:/data/app/x;reboot/base.apk\n", "package:/data/app/a/base.apk\npackage:/data/app/b/base.apk\n", "package:-x/base.apk\n", ""] {
        p.set("paths", bad);
        let (ok, said) = p.run(&["get", "com.a.game", "kept"]);
        assert!(!ok && !p.0.join("kept").exists(), "{bad}: {said}");
    }
    assert!(!p.calls().contains("reboot"), "{}", p.calls());
    let before = p.calls();
    for bad in ["com.a.game;reboot", "com.a game", "$(reboot).x", "-x.y", "nodots"] {
        assert!(!p.run(&[bad]).0, "{bad}");
    }
    assert!(!p.calls()[before.len()..].contains("pm path"));
}

#[test]
fn over_wifi() {
    let p = Phone::new("wifi");
    p.set("devices", "");
    p.set("serial", "192.168.1.5:41234");
    let (ok, said) = p.run(&["connect", "192.168.1.9:5555"]);
    assert!(!ok && said.contains("Connection refused"), "{said}");
    let (ok, said) = p.run(&["pair", "192.168.1.5:37000", "999999"]);
    assert!(!ok && said.contains("Wrong password"), "{said}");
    // pairing and connecting are two different ports. it finds the second one, on the same phone and not on somebody else's
    let (ok, said) = p.run(&["pair", "192.168.1.5:37000", "123 456"]);
    assert!(ok && said.contains("connected"), "{said}");
    assert!(p.calls().contains("connect 192.168.1.5:41234") && !p.calls().contains("1.50"), "{}", p.calls());
    assert_eq!(p.run(&["apps"]).1, "com.a.game\ncom.b.game\n");
    for bad in [["pair", "192.168.1.5:37000", "12x456"], ["pair", "-x", "123456"]] {
        assert!(!p.run(&bad).0);
    }
}

#[test]
fn knows_who_was_here() {
    let p = Phone::new("known");
    assert_eq!(p.run(&["known"]), (true, String::new()));
    p.run(&["apps"]);
    assert_eq!(p.run(&["known"]), (true, "Pixel 9 (ABC123)\n".into()));
    // it's here now, so it isn't one from before
    assert_eq!(p.run(&[]), (true, "ABC123  Pixel 9\n".into()));
    // same phone over wifi is still one phone. plus one that only adb knows, and one with an id that looks different
    p.set("devices", "");
    p.set("serial", "192.168.1.5:41234");
    p.run(&["pair", "192.168.1.5:37000", "123456"]);
    p.run(&["apps"]);
    fs::create_dir_all(p.0.join("home/.android")).unwrap();
    let hosts = |guids: &[&str]| guids.iter().flat_map(|g| [&[10, g.len() as u8 + 2, 10, g.len() as u8], g.as_bytes()].concat()).collect::<Vec<u8>>();
    let pb = p.0.join("home/.android/adb_known_hosts.pb");
    let all = hosts(&["adb-ABC123-aB3xYz", "adb-R5-CT-0Zq1Lm", "strange"]);
    fs::write(&pb, &all).unwrap();
    assert_eq!(p.run(&["known"]), (true, "Pixel 9 (ABC123)\nR5-CT\nstrange\n".into()));
    fs::remove_file(p.0.join("joined")).unwrap();
    let (ok, said) = p.run(&[]);
    assert!(ok && said.contains("ABC123  Pixel 9  (was here before, over wifi at 192.168.1.5:41234)\nR5-CT  R5-CT  (was here before)\n"), "{said}");
    // broken lists are no list
    for n in 0..all.len() {
        fs::write(&pb, &all[..n]).unwrap();
        assert!(p.run(&["known"]).0);
    }
    fs::write(&pb, [10, 255, 255, 255, 255, 15]).unwrap();
    fs::write(p.0.join("home/.unmeta-tools/phones"), "\t\t\nx\n\u{1b}[2J\tevil\t\nXYZ\tOther\t-bad\n").unwrap();
    assert_eq!(p.run(&["known"]), (true, "Other (XYZ)\n".into()));
}

#[test]
fn no_adb() {
    let o = Command::new(env!("CARGO_BIN_EXE_unmeta")).arg("adb").env("ADB", "/not/there").output().unwrap();
    assert!(!o.status.success() && String::from_utf8_lossy(&o.stderr).contains("isn't installed"));
}
