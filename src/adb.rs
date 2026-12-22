//! gets an app off a phone with google's adb, over a cable or wifi. it only ever asks what's installed and copies those apks out.
//! what a phone says is as trustworthy as a file from the internet: every name and path gets checked, because `adb shell` hands all of
//! it to a real shell on that phone
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use std::{env, fs, thread};

/// more than any phone has to say, so a broken one can't fill the memory
const MOST: u64 = 8 << 20;
const SOON: Duration = Duration::from_secs(25);

#[derive(Clone)]
pub struct Adb(PathBuf);

#[derive(Clone, Debug, PartialEq)]
pub struct Phone {
    /// what adb calls it. over wifi that's its address
    pub serial: String,
    pub name: String,
    /// why it can't be used yet, and what to do about it
    pub wait: Option<String>,
}

/// one that was here before
#[derive(Clone, Debug, PartialEq)]
pub struct Known {
    /// what it says on the phone itself, so it's the same over a cable and wifi
    pub id: String,
    pub name: String,
    /// where it was over wifi
    pub at: Option<String>,
}

/// phones unmeta used before, one line each: id, name, address. newest first
fn read_known(s: &str) -> Vec<Known> {
    s.lines().filter_map(|l| {
        let mut p = l.split('\t');
        let (id, name, at) = (p.next()?, p.next()?, p.next()?);
        (is_id(id) && !name.is_empty()).then(|| Known { id: id.into(), name: name.into(), at: Some(at.into()).filter(|a: &String| is_address(a)) })
    }).take(50).collect()
}

/// adb's own list of who it's paired with, only ids in there. a list of messages with one string each
fn read_paired(mut b: &[u8]) -> Vec<String> {
    let mut out = vec![];
    // every length in there fits in one byte, ids are short
    while let [10, all, 10, n, rest @ ..] = b {
        let n = *n as usize;
        if *all as usize != n + 2 || n >= 126 || rest.len() < n {
            break;
        }
        let guid = String::from_utf8_lossy(&rest[..n]).into_owned();
        // adb-SERIAL-abc123. looks different? then all of it is the id
        let id = guid.strip_prefix("adb-").and_then(|g| g.rsplit_once('-')).map_or(&guid[..], |g| g.0);
        if is_id(id) {
            out.push(id.into());
        }
        b = &rest[n..];
    }
    out
}

/// every phone that was here before, without asking adb anything
pub fn known() -> Vec<Known> {
    let read = |p: Option<PathBuf>| p.filter(|p| fs::metadata(p).is_ok_and(|m| m.len() < 1 << 20)).and_then(|p| fs::read(p).ok()).unwrap_or_default();
    let mut all = read_known(&String::from_utf8_lossy(&read(crate::source::home().map(|d| d.join("phones")))));
    let user = env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    for id in read_paired(&read(user.map(|d| d.join(".android/adb_known_hosts.pb")))) {
        if all.iter().all(|k| k.id != id) {
            all.push(Known { name: id.clone(), id, at: None });
        }
    }
    all
}

impl Known {
    /// is it this one?
    pub fn is(&self, p: &Phone) -> bool {
        p.serial == self.id || self.at.as_ref() == Some(&p.serial) || p.serial.strip_prefix("adb-").and_then(|s| s.strip_prefix(&self.id[..])).is_some_and(|s| s.starts_with('-'))
    }
}

fn start(c: &mut Command) -> Result<Child, String> {
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(c, 0x0800_0000); // or a black window pops up
    c.stdin(Stdio::null()).spawn().map_err(|e| format!("couldn't start adb: {e}"))
}

fn soak(from: Option<impl Read + Send + 'static>) -> mpsc::Receiver<String> {
    let (to, got) = mpsc::channel();
    thread::spawn(move || {
        let mut b = vec![];
        if let Some(f) = from {
            let _ = f.take(MOST).read_to_end(&mut b);
        }
        to.send(String::from_utf8_lossy(&b).into_owned())
    });
    got
}

/// what comes before the ":" in adb's errors is no help to anybody
fn plain(e: &str) -> String {
    let mut e = e.lines().map(str::trim).rfind(|l| !l.is_empty() && !l.starts_with('*')).unwrap_or("adb didn't say why");
    while let Some(rest) = ["adb: ", "error: ", "Failed: "].iter().find_map(|p| e.strip_prefix(p)) {
        e = rest;
    }
    e.chars().filter(|c| !c.is_control()).take(300).collect()
}

/// java's rule for them, so nothing in it means anything to a shell
fn is_app(s: &str) -> bool {
    s.len() < 256 && s.contains('.') && s.starts_with(|c: char| c.is_ascii_alphabetic()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.')
}

fn is_id(s: &str) -> bool {
    !s.is_empty() && s.len() < 100 && s.bytes().all(|b| b.is_ascii_graphic())
}

fn is_apk(p: &str) -> bool {
    p.starts_with('/') && p.ends_with(".apk") && p.len() < 1024 && p.bytes().all(|b| b.is_ascii_alphanumeric() || b"/._-~=+".contains(&b))
}

fn is_address(a: &str) -> bool {
    a.len() < 256 && a.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '[') && a.bytes().all(|b| b.is_ascii_alphanumeric() || b".:-[]%_".contains(&b))
}

fn read_phones(said: &str) -> Vec<Phone> {
    let one = |l: &str| {
        let (serial, rest) = l.split_once(char::is_whitespace)?;
        let rest = rest.trim();
        let model = rest.split_whitespace().find_map(|w| w.strip_prefix("model:"));
        let wait = match rest.split_whitespace().next()? {
            "device" => None,
            "unauthorized" | "authorizing" => Some("unlock it and say yes on the phone, it's asking if this computer is ok".into()),
            "offline" | "connecting" => Some("it isn't answering. unplug it and plug it back in, or connect again".into()),
            "no" => Some("this computer isn't allowed to use it. on linux that needs android's udev rules (the package is called android-udev or android-sdk-platform-tools-common)".into()),
            "recovery" | "sideload" | "bootloader" | "rescue" => Some("start it up normally first".into()),
            _ => return None,
        };
        Some(Phone { serial: serial.into(), name: model.map_or(serial.into(), |m| m.replace('_', " ")), wait })
    };
    said.lines().filter(|l| !l.starts_with('*') && !l.starts_with("List of")).filter_map(one).collect()
}

impl Adb {
    pub fn find() -> Result<Adb, String> {
        let name = if cfg!(windows) { "adb.exe" } else { "adb" };
        let var = |v: &str, rest: &str| env::var_os(v).filter(|p| !p.is_empty()).map(|p| PathBuf::from(p).join(rest));
        let all = match env::var_os("ADB").filter(|p| !p.is_empty()) {
            Some(p) => vec![PathBuf::from(p)],
            // theirs before ours: two versions of adb keep stopping each other
            None => env::split_paths(&env::var_os("PATH").unwrap_or_default()).chain(crate::source::PLACES.map(PathBuf::from)).map(|d| d.join(name))
                .chain([var("ANDROID_HOME", "platform-tools"), var("ANDROID_SDK_ROOT", "platform-tools"), var("HOME", "Library/Android/sdk/platform-tools"), var("HOME", "Android/Sdk/platform-tools"), var("LOCALAPPDATA", "Android/Sdk/platform-tools"), crate::source::ours("adb")].into_iter().flatten().map(|d| d.join(name)))
                .collect(),
        };
        let a = Adb(all.into_iter().find(|p| p.is_file()).ok_or("this needs adb, and that isn't installed. unmeta's installer gets it for you, or get google's platform tools and put adb in PATH")?);
        // it leaves a helper running, and on windows that one would hold on to our end of the pipe
        let mut p = start(Command::new(&a.0).arg("start-server").stdout(Stdio::null()).stderr(Stdio::null()))?;
        let t = Instant::now();
        while p.try_wait().map_err(|e| e.to_string())?.is_none() {
            if t.elapsed() > SOON {
                let _ = p.kill();
                let _ = p.wait();
                return Err("adb doesn't start".into());
            }
            thread::sleep(Duration::from_millis(20));
        }
        Ok(a)
    }

    /// what it said when it worked, or why it didn't. more = still worth waiting for?
    fn ask(&self, args: &[&str], more: &mut dyn FnMut(Duration) -> Result<(), String>) -> Result<String, String> {
        let mut p = start(Command::new(&self.0).args(args).stdout(Stdio::piped()).stderr(Stdio::piped()))?;
        let (out, err) = (soak(p.stdout.take()), soak(p.stderr.take()));
        let t = Instant::now();
        let ok = loop {
            if let Some(s) = p.try_wait().map_err(|e| e.to_string())? {
                break s.success();
            }
            if let Err(e) = more(t.elapsed()) {
                let _ = p.kill();
                let _ = p.wait();
                return Err(e);
            }
            thread::sleep(Duration::from_millis(20));
        };
        let get = |r: mpsc::Receiver<String>| r.recv_timeout(Duration::from_secs(2)).unwrap_or_default();
        let (out, err) = (get(out), get(err));
        if ok { Ok(out) } else { Err(plain(if err.trim().is_empty() { &out } else { &err })) }
    }

    fn quick(&self, args: &[&str]) -> Result<String, String> {
        self.ask(args, &mut |t| if t > SOON { Err("it didn't answer in time".into()) } else { Ok(()) })
    }

    pub fn phones(&self) -> Result<Vec<Phone>, String> {
        Ok(read_phones(&self.quick(&["devices", "-l"])?))
    }

    /// the one they mean. with only one there that's easy
    pub fn phone(&self, on: Option<&str>) -> Result<Phone, String> {
        let all = self.phones()?;
        let p = match (on, &all[..]) {
            (Some(s), _) => all.iter().find(|p| p.serial == s).ok_or(format!("there's no {s}. `unmeta adb` shows which ones there are"))?,
            (None, []) => return Err("no phone here. plug one in with usb debugging turned on (settings, developer options), or use `unmeta adb pair` for wifi".into()),
            (None, [p]) => p,
            (None, more) => return Err(format!("more than one phone. say which with --on: {}", more.iter().map(|p| p.serial.as_str()).collect::<Vec<_>>().join(", "))),
        };
        match &p.wait {
            Some(w) => Err(format!("{}: {w}", p.name)),
            None => Ok(p.clone()),
        }
    }

    /// for the next time somebody wonders which phones were here. not important enough to say anything when it doesn't work
    pub fn remember(&self, p: &Phone) {
        let wifi = p.serial.contains(':');
        let id = if wifi || p.serial.starts_with("adb-") { self.quick(&["-s", &p.serial, "shell", "getprop", "ro.serialno"]).unwrap_or_default().trim().to_string() } else { p.serial.clone() };
        let (Some(f), true) = (crate::source::home().map(|d| d.join("phones")), is_id(&id)) else { return };
        let mut all = read_known(&fs::read_to_string(&f).unwrap_or_default());
        let was = all.iter().position(|k| k.id == id).map(|i| all.remove(i));
        let name = p.name.chars().filter(|c| !c.is_control()).take(60).collect();
        all.insert(0, Known { id, name, at: wifi.then(|| p.serial.clone()).or(was.and_then(|w| w.at)) });
        all.truncate(50);
        let text: String = all.iter().map(|k| format!("{}\t{}\t{}\n", k.id, k.name, k.at.as_deref().unwrap_or(""))).collect();
        // renamed at the end, so two at once can't leave half a list
        let part = f.with_extension(format!("part{}", std::process::id()));
        let _ = f.parent().map(fs::create_dir_all);
        if fs::write(&part, text).and_then(|_| fs::rename(&part, &f)).is_err() {
            let _ = fs::remove_file(&part);
        }
    }

    /// phones on this wifi that are paired already and say where they are: id and address
    pub fn near(&self) -> Vec<(String, String)> {
        let said = self.quick(&["mdns", "services"]).unwrap_or_default();
        said.lines().filter(|l| l.contains("_adb-tls-connect")).filter_map(|l| {
            let mut w = l.split_whitespace();
            let id = w.next()?.strip_prefix("adb-")?.rsplit_once('-')?.0;
            let at = w.last().filter(|a| is_address(a))?;
            Some((id.into(), at.into()))
        }).collect()
    }

    /// everything that didn't come with the phone
    pub fn apps(&self, on: &str) -> Result<Vec<String>, String> {
        // without the user it also asks for the work profile and samsung's hidden folder, and then android says no to all of it
        let ask = |more: &[&str]| self.quick(&[&["-s", on, "shell", "pm", "list", "packages", "-3"], more].concat());
        let said = ask(&["--user", "0"]).or_else(|_| ask(&[]))?;
        let mut all: Vec<String> = said.lines().filter_map(|l| l.trim().strip_prefix("package:")).filter(|a| is_app(a)).map(String::from).collect();
        all.sort();
        all.dedup();
        Ok(all)
    }

    /// copies an app's apks into a new folder. all of it or nothing. tell = bytes so far, bytes in all (0 = no idea), false = stop
    pub fn pull(&self, on: &str, app: &str, to: &Path, tell: &mut dyn FnMut(u64, u64) -> bool) -> Result<Vec<PathBuf>, String> {
        if !is_app(app) {
            return Err(format!("{app:?} isn't the name of an app. they look like com.some.game, and `unmeta adb apps` lists them"));
        }
        let ask = |more: &[&str]| self.quick(&[&["-s", on, "shell", "pm", "path"], more, &[app]].concat()).ok().filter(|s| s.contains("package:"));
        // old androids don't know --user here
        let said = ask(&["--user", "0"]).or_else(|| ask(&[])).ok_or_else(|| format!("there's no {app} on it"))?;
        let from: Vec<&str> = said.lines().filter_map(|l| l.trim().strip_prefix("package:")).collect();
        if let Some(bad) = from.iter().find(|p| !is_apk(p)) {
            return Err(format!("the phone says it's in a weird place: {bad:?}"));
        }
        let names: Vec<String> = from.iter().map(|p| match p.rsplit('/').next().unwrap() {
            "base.apk" => format!("{app}.apk"),
            n => format!("{app}.{}", n.trim_start_matches('.')),
        }).collect();
        if from.len() > 500 || names.iter().enumerate().any(|(i, n)| names[..i].iter().any(|m| m.eq_ignore_ascii_case(n))) {
            return Err("the phone listed the same file twice, so that can't be right".into());
        }
        let sizes: Vec<u64> = self.quick(&[&["-s", on, "shell", "stat", "-c", "%s"], &from[..]].concat()).ok()
            .and_then(|s| s.lines().map(|l| l.trim().parse().ok()).collect()).filter(|s: &Vec<u64>| s.len() == from.len()).unwrap_or_default();
        let all = sizes.iter().fold(0u64, |a, b| a.saturating_add(*b));

        fs::create_dir(to).map_err(|e| if e.kind() == std::io::ErrorKind::AlreadyExists { format!("{} is there already", to.display()) } else { format!("{}: {e}", to.display()) })?;
        let mut before = 0;
        let r = from.iter().zip(&names).enumerate().try_fold(vec![], |mut out, (i, (from, name))| {
            let p = to.join(name);
            let (mut last, mut moved) = (0, Instant::now());
            self.ask(&["-s", on, "pull", from, &p.display().to_string()], &mut |t| {
                let now = fs::metadata(&p).map_or(0, |m| m.len());
                if now != last {
                    (last, moved) = (now, Instant::now());
                }
                if !tell(before + now, all) {
                    return Err("stopped".into());
                }
                if t.min(moved.elapsed()) > Duration::from_secs(60) { Err("nothing came in for a minute, so it stopped".into()) } else { Ok(()) }
            })?;
            let got = fs::metadata(&p).map_err(|e| format!("{}: {e}", p.display()))?.len();
            if sizes.get(i).is_some_and(|s| *s != got) {
                return Err(format!("only got {got} bytes of {name}, not {}", sizes[i]));
            }
            before += got;
            out.push(p);
            Ok(out)
        });
        if r.is_err() {
            let _ = fs::remove_dir_all(to); // we just made it
        }
        r
    }

    pub fn connect(&self, to: &str) -> Result<(), String> {
        let to = to.trim();
        if !is_address(to) {
            return Err("that's not an address. the phone shows it under wireless debugging, like 192.168.1.5:41234".into());
        }
        let said = self.quick(&["connect", to])?;
        // it says 0 when it didn't work too
        if ["connected to", "already connected"].iter().any(|s| said.trim_start().starts_with(s)) { Ok(()) } else { Err(plain(&said)) }
    }

    /// the first time over wifi: the phone shows an address and 6 numbers. gives back the address it's connected on after, or None when
    /// that one has to be typed in too
    pub fn pair(&self, with: &str, code: &str) -> Result<Option<String>, String> {
        let (with, code) = (with.trim(), code.replace(' ', ""));
        if !is_address(with) || !with.contains(':') {
            return Err("that's not an address. the phone shows it next to the code, like 192.168.1.5:37000".into());
        }
        if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
            return Err("the code is 6 numbers. the phone shows them under wireless debugging, pair with code".into());
        }
        let said = self.quick(&["pair", with, &code])?;
        if !said.contains("Successfully paired") {
            return Err(plain(&said));
        }
        // connecting is on another port. phones shout which one into the wifi, but not right away and not every router passes it on
        let phone = &with[..=with.rfind(':').unwrap()];
        for _ in 0..12 {
            let near = self.quick(&["mdns", "services"]).unwrap_or_default();
            let at = near.lines().filter(|l| l.contains("_adb-tls-connect")).filter_map(|l| l.split_whitespace().last()).find(|a| a.starts_with(phone));
            if let Some(a) = at.filter(|a| self.connect(a).is_ok()) {
                return Ok(Some(a.into()));
            }
            thread::sleep(Duration::from_millis(500));
        }
        Ok(None)
    }
}

const USAGE: &str = "usage: unmeta adb                             (which phones are here, and which were before?)
       unmeta adb pair <address> <code>       (wifi, the first time: developer options, wireless debugging, pair with code)
       unmeta adb connect <address>           (wifi, after that)
       unmeta adb apps [part of a name]       (what's installed on it)
       unmeta adb <com.some.game> [out] [-v..] (opens that one. same as with an apk, everything that works there works here)
       unmeta adb get <com.some.game> <folder> (only copies the apks)
       more than one phone? add --on and its name";

/// `unmeta adb ..`. gives back what to exit with
pub fn run(mut args: Vec<String>) -> Result<i32, String> {
    let mut on = None;
    if let Some(i) = args.iter().position(|a| a == "--on") {
        on = Some(args.get(i + 1).ok_or("--on needs which phone")?.clone());
        args.drain(i..i + 2);
    }
    let on = on.as_deref();
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    let show = |app: &str| {
        let (app, mut last) = (app.to_string(), None::<Instant>);
        move |n: u64, all: u64| {
            if last.is_none_or(|t| t.elapsed().as_secs() >= 2) {
                last = Some(Instant::now());
                let mb = |n: u64| n / 1_000_000;
                println!("copying {app}, {}{} MB", mb(n), if all > 0 { format!(" of {}", mb(all)) } else { String::new() });
            }
            true
        }
    };
    let ready = |adb: &Adb| adb.phone(on).inspect(|p| adb.remember(p));
    match a[..] {
        [] => {
            let all = Adb::find()?.phones()?;
            if all.is_empty() {
                println!("no phone here. plug one in with usb debugging turned on, or connect over wifi\n\n{USAGE}");
            }
            let before: Vec<Known> = known().into_iter().filter(|k| !all.iter().any(|p| k.is(p))).collect();
            for p in all {
                println!("{}  {}{}", p.serial, p.name, p.wait.map_or(String::new(), |w| format!("  ({w})")));
            }
            for k in before {
                println!("{}  {}  (was here before{})", k.id, k.name, k.at.map_or(String::new(), |a| format!(", over wifi at {a}")));
            }
        }
        // for the installers: only reads the lists, so adb doesn't get started
        ["known"] => known().iter().for_each(|k| println!("{}", if k.name == k.id { k.id.clone() } else { format!("{} ({})", k.name, k.id) })),
        ["-h" | "--help" | "help"] => println!("{USAGE}"),
        ["pair", at, ref code @ ..] if !code.is_empty() => match Adb::find()?.pair(at, &code.concat())? {
            Some(a) => println!("paired and connected to {a}"),
            None => println!("paired. now connect with the other address, the one on the wireless debugging page itself: unmeta adb connect <address>"),
        },
        ["connect", at] => {
            Adb::find()?.connect(at)?;
            println!("connected to {at}");
        }
        ["apps", ref find @ ..] if find.len() < 2 => {
            let adb = Adb::find()?;
            let find = find.first().map_or(String::new(), |f| f.to_lowercase());
            for p in adb.apps(&ready(&adb)?.serial)?.iter().filter(|p| p.to_lowercase().contains(&find)) {
                println!("{p}");
            }
        }
        ["get", app, to] => {
            let adb = Adb::find()?;
            for p in adb.pull(&ready(&adb)?.serial, app, Path::new(to), &mut show(app))? {
                println!("{}", p.display());
            }
        }
        [app, ref rest @ ..] if is_app(app) => {
            let adb = Adb::find()?;
            let phone = ready(&adb)?;
            let tmp = env::temp_dir().join(format!("unmeta-adb-{}", std::process::id()));
            let files = adb.pull(&phone.serial, app, &tmp, &mut show(app))?;
            // no output = only look
            let out = rest.iter().enumerate().any(|(i, a)| !a.starts_with('-') && (i == 0 || !matches!(rest[i - 1], "-t" | "-m")));
            // on its own, so these get cleaned up no matter how it ends
            let r = env::current_exe().and_then(|me| Command::new(me).args(&files).args(rest).args((!out).then_some("--look")).status());
            let _ = fs::remove_dir_all(&tmp);
            return Ok(r.map_err(|e| e.to_string())?.code().unwrap_or(1));
        }
        _ => return Err(format!("that's not something it can do\n{USAGE}")),
    }
    Ok(0)
}
