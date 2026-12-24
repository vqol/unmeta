//! copying. a terminal has no clipboard of its own, so somebody else has to do it
use std::io::Write;
use std::process::{Command, Stdio};

#[derive(Debug, PartialEq)]
pub enum Copied {
    Yes,
    /// asked the terminal to do it, and those never say if they did
    Maybe,
    TooLong,
}

/// who could do that here, best first. true = wants windows' kind of text
fn ways(var: &dyn Fn(&str) -> bool) -> Vec<(&'static [&'static str], bool)> {
    // over ssh that would be the clipboard of the wrong computer
    if var("SSH_CONNECTION") || var("SSH_TTY") {
        return vec![];
    }
    let mut w: Vec<(&[&str], bool)> = vec![];
    if cfg!(target_os = "macos") {
        w.push((&["pbcopy"], false));
    }
    if cfg!(windows) || var("WSL_DISTRO_NAME") {
        w.push((&["clip.exe"], true));
    }
    if var("WAYLAND_DISPLAY") {
        w.push((&["wl-copy"], false));
    }
    if var("DISPLAY") {
        w.push((&["xclip", "-selection", "clipboard"], false));
        w.push((&["xsel", "-ib"], false));
    }
    w
}

fn give(cmd: &[&str], text: &[u8]) -> bool {
    let mut c = Command::new(cmd[0]);
    c.args(&cmd[1..]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(target_os = "macos")]
    c.env("LC_CTYPE", "UTF-8"); // or it thinks it's some old mac text
    let Ok(mut p) = c.spawn() else { return false };
    // it closes when this ends, that's how they know it's all of it
    let ok = p.stdin.take().is_some_and(|mut i| i.write_all(text).is_ok());
    // one that hangs can't take us with it
    for _ in 0..200 {
        match p.try_wait() {
            Ok(Some(s)) => return ok && s.success(),
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(10)),
            Err(_) => break,
        }
    }
    let _ = p.kill();
    let _ = p.wait();
    false
}

pub fn base64(b: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    b.chunks(3).flat_map(|c| {
        let n = (c[0] as usize) << 16 | (*c.get(1).unwrap_or(&0) as usize) << 8 | *c.get(2).unwrap_or(&0) as usize;
        (0..4).map(move |i| if i <= c.len() { ABC[n >> (18 - 6 * i) & 63] as char } else { '=' })
    }).collect()
}

pub fn copy(text: &str) -> Copied {
    for (cmd, windows) in ways(&|k| std::env::var_os(k).is_some_and(|v| !v.is_empty())) {
        // it reads utf-16 when that starts with a mark, anything else is in whatever language that windows is
        let b: Vec<u8> = if windows { std::iter::once(0xfeff).chain(text.replace('\n', "\r\n").encode_utf16()).flat_map(u16::to_le_bytes).collect() } else { text.into() };
        if give(cmd, &b) {
            return Copied::Yes;
        }
    }
    // most terminals ignore it when it's longer
    if text.len() > 74_000 {
        return Copied::TooLong;
    }
    let s = format!("\x1b]52;c;{}\x07", base64(text.as_bytes()));
    // tmux keeps it for itself, unless it's wrapped
    let s = if std::env::var_os("TMUX").is_some() { format!("{s}\x1bPtmux;{}\x1b\\", s.replace('\x1b', "\x1b\x1b")) } else { s };
    let mut o = std::io::stdout().lock();
    if o.write_all(s.as_bytes()).and_then(|_| o.flush()).is_ok() { Copied::Maybe } else { Copied::TooLong }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_like_everybody_else() {
        assert_eq!(["", "f", "fo", "foo", "foob"].map(|s| base64(s.as_bytes())), ["", "Zg==", "Zm8=", "Zm9v", "Zm9vYg=="]);
        assert_eq!(base64(&[0xfb, 0xff, 0xfe]), "+//+");
    }

    #[test]
    fn not_the_clipboard_of_the_wrong_computer() {
        assert!(ways(&|k| k != "WSL_DISTRO_NAME").is_empty());
        #[cfg(target_os = "linux")]
        assert_eq!(ways(&|k| k.ends_with("DISPLAY")).iter().map(|w| w.0[0]).collect::<Vec<_>>(), ["wl-copy", "xclip", "xsel"]);
    }

    #[cfg(unix)]
    #[test]
    fn who_isnt_there_or_says_no() {
        assert!(give(&["cat"], b"hi") && !give(&["false"], b"hi") && !give(&["there-is-no-such-thing"], b"hi"));
    }
}
