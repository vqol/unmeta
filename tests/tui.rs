//! `unmeta` with nothing behind it, in a pretend terminal. what the pages look like gets tested in src/tui
use std::{fs, path::PathBuf, process::{Command, Stdio}};

fn dir(name: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

/// scripts and both apps never get to see it
#[test]
fn no_terminal_no_pictures() {
    let o = Command::new(env!("CARGO_BIN_EXE_unmeta")).stdin(Stdio::null()).output().unwrap();
    assert_eq!((o.status.code(), &o.stdout[..]), (Some(2), &b""[..]));
    assert!(o.stderr.starts_with(b"usage: unmeta <any.apk>") && !o.stderr.contains(&0x1b));
}

#[cfg(unix)]
#[test]
fn in_a_terminal() {
    let fake = |f: &str| format!("{}/tests/{f}", env!("CARGO_MANIFEST_DIR"));
    let (app, tmp) = (dir("tui_app"), dir("tui"));
    assert!(Command::new("python3").arg(fake("fake/app.py")).arg("any_xor").arg(&app).status().unwrap().success());
    // a game that takes forever, to stop halfway
    let p = |n: &str| app.join(n).display().to_string();
    let junk: Vec<u8> = (0u32..60_000).map(|i| (i.wrapping_mul(0x9e37_79b1) >> 13) as u8).collect();
    fs::write(p("meta.dat"), junk).unwrap();
    for (out, src, more) in [("libc.so", "libc", None), ("game.so", "in_place", Some(p("libc.so")))] {
        let flags = "--target=aarch64-linux-android24 -fuse-ld=lld -shared -nostdlib -fPIC -ffreestanding -fno-builtin -funwind-tables -w -O1 -DSIZE=60000 -DSLOW=100000 -Wl,--eh-frame-hdr -o";
        assert!(Command::new("clang").args(flags.split(' ')).arg(p(out)).arg(fake(&format!("loaders/{src}.c"))).args(more).status().unwrap().success());
    }
    assert!(Command::new("python3").arg(fake("fake/apk.py")).args([p("game.so"), p("meta.dat"), p("slow.apk"), "normal".into()]).status().unwrap().success());
    let mut c = Command::new("python3");
    c.arg("-B").arg(fake("tui.py")).arg(env!("CARGO_BIN_EXE_unmeta")).args([p("app.apk"), p("slow.apk")]).arg(&tmp);
    c.args(std::env::var_os("UNMETA_SHOTS"));
    let o = c.output().unwrap();
    assert!(o.status.success(), "{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
}
