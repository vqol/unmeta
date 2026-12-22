//! is there a newer unmeta? github sends whoever asks for "latest" on to the newest release, and its number is in that address.
//! nothing else gets asked, sent or downloaded. curl does the asking, every system we build for comes with it
use std::process::{Command, Stdio};

pub const PAGE: &str = "https://github.com/vqol/unmeta/releases/latest";
pub const MINE: &str = env!("CARGO_PKG_VERSION");

/// the number of a newer one, None = this is the newest
pub fn check(page: &str, mine: &str) -> Result<Option<String>, String> {
    let nowhere = if cfg!(windows) { "NUL" } else { "/dev/null" };
    let mut c = Command::new("curl");
    c.args(["-sS", "--max-time", "10", "-o", nowhere, "-w", "%{redirect_url}", page]).stdin(Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000); // or a black window pops up
    let o = c.output().map_err(|e| format!("couldn't start curl: {e}"))?;
    if !o.status.success() {
        return Err(String::from_utf8_lossy(&o.stderr).trim().into());
    }
    newer(&String::from_utf8_lossy(&o.stdout), mine)
}

fn newer(sent_to: &str, mine: &str) -> Result<Option<String>, String> {
    // no release at all: it sends you to the empty list
    if sent_to.ends_with("/releases") {
        return Ok(None);
    }
    let tag = sent_to.split_once("/releases/tag/v").map(|x| x.1);
    match (tag.and_then(number), number(mine)) {
        (Some(n), Some(m)) => Ok((n > m).then(|| format!("{}.{}.{}", n[0], n[1], n[2]))),
        _ => Err("github's answer doesn't have a version in it".into()),
    }
}

/// exactly three numbers. they get compared as numbers, so 0.10.0 is newer than 0.9.0
fn number(s: &str) -> Option<[u32; 3]> {
    let n: Vec<u32> = s.split('.').map(|p| p.parse().ok().filter(|_| p.bytes().all(|b| b.is_ascii_digit()))).collect::<Option<_>>()?;
    n.try_into().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    /// a pretend github that answers once
    fn ask(answer: &'static str) -> Result<Option<String>, String> {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let page = format!("http://{}/releases/latest", l.local_addr().unwrap());
        let t = std::thread::spawn(move || {
            let mut s = l.accept().unwrap().0;
            let _ = s.read(&mut [0; 4096]);
            s.write_all(answer.as_bytes()).unwrap();
        });
        let r = check(&page, "0.9.0");
        t.join().unwrap();
        r
    }

    #[test]
    fn asks_and_compares() {
        let to = |t: &str| -> &'static str { format!("HTTP/1.1 302 Found\r\nLocation: https://x.test/a/b/releases{t}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").leak() };
        assert_eq!(ask(to("/tag/v0.10.0")), Ok(Some("0.10.0".into())));
        assert_eq!(ask(to("/tag/v0.9.0")), Ok(None));
        assert_eq!(ask(to("/tag/v0.8.12")), Ok(None));
        assert_eq!(ask(to("")), Ok(None));
        for bad in ["/tag/v1.0", "/tag/v1.0.0-beta", "/tag/v+1.0.0", "/tag/nightly", "/tag/v99999999999.0.0"] {
            assert!(ask(to(bad)).is_err(), "{bad}");
        }
        assert!(ask("HTTP/1.1 500 Oops\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").is_err());
        assert!(check("http://127.0.0.1:1/", "0.9.0").is_err());
    }
}
