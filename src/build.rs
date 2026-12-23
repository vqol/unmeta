//! `unmeta build`: what --smali took apart, put together again.
//! the folder has the app like it was in unmeta/original.apk, and unmeta/files.txt says which file in the folder is from which one in
//! there and what its hash was. so what nobody touched goes back exactly like it was, and only the rest gets packed
use crate::{apk::{self, ext, Entry}, code::Folder, res::{self, pack}, sign::Key, smali::Res, zip::{self, Piece}};
use sha1::{Digest, Sha1};
use std::{collections::{BTreeMap, BTreeSet, HashMap, HashSet}, fs, ops::Deref, path::{Path, PathBuf}, time::Instant};

/// where the two files above are
pub const OURS: &str = "unmeta";

/// what a file in the folder is
#[derive(Clone, Copy, PartialEq)]
pub enum From {
    /// the same file as in the app
    Same(usize),
    /// text made out of that one: smali, or xml
    Text(usize),
    /// was locked in the app and isn't anymore. nobody can lock it again
    Locked(usize),
    /// only there to read
    Read,
}

/// the signature of who made it. it doesn't fit anymore after a change, so it never goes back in
fn is_signature(n: &str) -> bool {
    let n = n.to_uppercase().replace("/../", "/").replace("../", "");
    n.strip_prefix("META-INF/").is_some_and(|f| !f.contains('/') && (f == "MANIFEST.MF" || matches!(ext(f), "SF" | "RSA" | "DSA" | "EC")))
}

/// the one app in there, if it's one. apps in pieces can't be put back together
fn the_app<'a>(apks: &'a [impl Deref<Target = [u8]>]) -> Option<std::borrow::Cow<'a, [u8]>> {
    let [b] = apks else { return None };
    let all = apk::entries(b)?;
    if all.iter().any(|e| e.name == b"AndroidManifest.xml") {
        return Some((&b[..]).into());
    }
    let mut inside = all.iter().filter(|e| e.name.ends_with(b".apk"));
    let one = apk::unpack(inside.next().filter(|_| inside.next().is_none())?, &mut 0).ok()?.into_owned();
    apk::entries(&one)?.iter().any(|e| e.name == b"AndroidManifest.xml").then_some(one.into())
}

/// the last thing --smali does: everything of the app that isn't in the folder yet, and what's needed to put it back together
pub fn keep(apks: &[impl Deref<Target = [u8]>], to: &mut Folder) -> Res<()> {
    let Some(app) = the_app(apks) else {
        println!("--smali: `unmeta build` can only make single .dex files out of this one. it isn't one whole apk, and apps in pieces can't be put back together");
        return Ok(());
    };
    let io = |n: &str, e: std::io::Error| format!("{n}: {e}");
    let mut texts = HashMap::<String, Vec<String>>::new();
    std::mem::take(&mut to.texts).into_iter().for_each(|(from, file)| texts.entry(from).or_default().push(file));
    let (all, mut total) = (apk::entries(&app).ok_or("that apk is damaged or cut short")?, 0);
    for (i, e) in all.iter().enumerate() {
        let n = String::from_utf8_lossy(e.name).into_owned();
        crate::also(format_args!("saving file {} of {}", i + 1, all.len()));
        if n.ends_with('/') || is_signature(&n) {
            continue;
        }
        if let Some(files) = texts.remove(&n) {
            to.from.extend(files.into_iter().map(|f| (f, From::Text(i))));
            continue;
        }
        let b = apk::unpack(e, &mut total)?;
        let nice = to.before.get(&n).unwrap_or(&n).clone();
        // it can be there already, as itself or unlocked
        let there = |want: &dyn Fn(&[u8]) -> bool| [&n, &nice].into_iter().map(|n| crate::code::safe_name(n)).find(|f| {
            !f.is_empty() && !to.from.contains_key(f) && to.part.join(f).is_file() && fs::read(to.part.join(f)).is_ok_and(|x| want(&x))
        });
        let (file, from) = match there(&|x| x == &b[..]) {
            Some(f) => (f, From::Same(i)),
            None => match there(&|_| true).filter(|_| crate::unlock::locked_kind(&n, b.len(), &|| b[..b.len().min(4096)].to_vec()).is_some() || n.ends_with(apk::META)) {
                Some(f) => (f, From::Locked(i)),
                None => (to.put(&nice, &b).map_err(|e| io(&n, e))?, From::Same(i)),
            },
        };
        to.from.insert(file, from);
    }
    fs::create_dir_all(to.part.join(OURS)).and_then(|_| fs::write(to.part.join(OURS).join("original.apk"), &app)).map_err(|e| io("original.apk", e))
}

/// every file in the folder with its hash. only when keep() was there
pub fn list(to: &Folder) -> Res<()> {
    if !to.part.join(OURS).join("original.apk").is_file() {
        return Ok(());
    }
    let mut out = String::from("made by unmeta, for `unmeta build`. hash, what it is, which file in the app, name\n");
    for (n, hash) in hashes(&files(&to.part)?)? {
        let (kind, i) = match to.from.get(&n) {
            Some(From::Same(i)) => ("same", *i),
            Some(From::Text(i)) => ("text", *i),
            Some(From::Locked(i)) => ("locked", *i),
            _ => ("read", 0),
        };
        out += &format!("{hash} {kind} {i} {n}\n");
    }
    fs::write(to.part.join(OURS).join("files.txt"), out).map_err(|e| format!("files.txt: {e}"))
}

fn sha1(b: &[u8]) -> String {
    Sha1::digest(b).iter().map(|b| format!("{b:02x}")).collect()
}

/// everything but our own two files
fn hashes(all: &[(String, PathBuf)]) -> Res<Vec<(String, String)>> {
    let all: Vec<_> = all.iter().filter(|f| !f.0.starts_with("unmeta/")).collect();
    crate::threads::each(&all, |(n, p)| {
        crate::also(format_args!("looking at {n}"));
        Ok((n.clone(), sha1(&fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?)))
    }).into_iter().collect()
}

/// every file in there, "a/b.txt" and where it is. links don't get followed, they could go anywhere
pub fn files(dir: &Path) -> Res<Vec<(String, PathBuf)>> {
    let (mut todo, mut out) = (vec![(String::new(), dir.to_path_buf())], vec![]);
    while let Some((name, p)) = todo.pop() {
        for e in fs::read_dir(&p).map_err(|e| format!("{}: {e}", p.display()))? {
            let e = e.map_err(|e| format!("{}: {e}", p.display()))?;
            let n = e.file_name().into_string().map_err(|n| format!("{n:?} has a name unmeta can't read"))?;
            let kind = e.file_type().map_err(|e| format!("{n}: {e}"))?;
            if kind.is_dir() {
                todo.push((format!("{name}{n}/"), e.path()));
            } else if kind.is_file() {
                out.push((name.clone() + &n, e.path()));
            } else {
                return Err(format!("{} is a link, those can't go in", e.path().display()));
            }
        }
    }
    out.sort();
    Ok(out)
}

fn text(p: &Path) -> Res<String> {
    fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))
}

/// a folder of .smali to one .dex. it only counts when what comes out can be read again and says the same
pub fn dex(dir: &Path, version: u32) -> Res<Vec<u8>> {
    let mut all = vec![];
    for (n, p) in files(dir)? {
        if ext(&n) == "smali" {
            all.push((n, text(&p)?));
        }
    }
    let b = crate::asm::read(&all, version)?;
    drop(all);
    crate::also("checking what came out");
    let odd = |e: String| format!("what came out doesn't read back right, so it's not saved: {e}");
    let text = crate::smali::write(&b).map_err(odd)?;
    if crate::smali::write(&crate::asm::read(&text, version).map_err(odd)?).map_err(odd)? != text {
        return Err(odd("it's not the same anymore after going back and forth".into()));
    }
    Ok(b)
}

/// never over something that's there, and never half of it
fn save(out: &Path, b: &[u8]) -> Res<()> {
    if out.exists() {
        return Err(format!("{} is already there, pick a new name", out.display()));
    }
    let mut part = out.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    fs::write(&part, b).and_then(|_| fs::rename(&part, out)).map_err(|e| {
        let _ = fs::remove_file(&part);
        format!("{}: {e}", out.display())
    })
}

/// what editors and computers leave everywhere
fn is_junk(n: &str) -> bool {
    let last = n.rsplit('/').next().unwrap_or(n);
    n.starts_with('.') || matches!(last, ".DS_Store" | "Thumbs.db" | "desktop.ini") || last.starts_with("._") || last.ends_with('~') || matches!(ext(last), "swp" | "bak" | "orig")
}

/// a few of them, for people
fn some<'a>(all: impl IntoIterator<Item = &'a String>) -> String {
    let all: Vec<&str> = all.into_iter().map(|s| &s[..]).collect();
    format!("{}{}", all[..all.len().min(5)].join(", "), if all.len() > 5 { format!(" and {} more", all.len() - 5) } else { String::new() })
}

struct Line {
    hash: String,
    from: From,
}

/// what files.txt says
fn read_list(s: &str, count: usize) -> Option<BTreeMap<String, Line>> {
    s.lines().skip(1).map(|l| {
        let mut w = l.splitn(4, ' ');
        let (hash, kind, i, n) = (w.next()?.to_string(), w.next()?, w.next()?.parse::<usize>().ok()?, w.next()?);
        let from = match kind { "same" => From::Same(i), "text" => From::Text(i), "locked" => From::Locked(i), "read" => From::Read, _ => return None };
        (i < count).then(|| (n.to_string(), Line { hash, from }))
    }).collect()
}

/// a whole folder to an apk
fn app(dir: &Path, out: &Path) -> Res<()> {
    let ours = dir.join(OURS);
    let path = ours.join("original.apk");
    if !path.is_file() {
        return Err(format!("{} is missing, so there's no way to know how the app was. take it apart again: unmeta <app.apk> <folder> --smali. apps that came in several pieces can't be put back together", path.display()));
    }
    let map = fs::File::open(&path).and_then(|f| unsafe { memmap2::Mmap::map(&f) }).map_err(|e| format!("{}: {e}", path.display()))?;
    let was: Vec<Entry> = apk::entries(&map).ok_or(format!("{} is damaged", path.display()))?;
    let known = read_list(&text(&ours.join("files.txt"))?, was.len()).ok_or("unmeta/files.txt is damaged, take the app apart again")?;
    let name = |i: usize| String::from_utf8_lossy(was[i].name).into_owned();
    let all = files(dir)?;
    crate::also("looking for what changed");
    let now: BTreeMap<String, String> = hashes(&all)?.into_iter().collect();
    let at = |n: &str| dir.join(n);

    // what's different: per file in the app, and what's new
    let (mut touched, mut locked, mut read) = (BTreeMap::<usize, Vec<&String>>::new(), vec![], vec![]);
    let mut files_of = BTreeMap::<usize, Vec<&String>>::new();
    for (n, l) in &known {
        let same = now.get(n) == Some(&l.hash);
        match l.from {
            From::Same(i) | From::Text(i) => {
                files_of.entry(i).or_default().push(n);
                if !same {
                    touched.entry(i).or_default().push(n);
                }
            }
            From::Locked(_) if !same => locked.push(n),
            From::Read if !same && now.contains_key(n) => read.push(n),
            _ => {}
        }
    }
    if !locked.is_empty() {
        return Err(format!("{} was locked in the app, and unmeta can't lock it again. put it back the way it was", some(locked)));
    }
    if !read.is_empty() {
        println!("changed, but only there to read, so that's not in the app: {}", some(read));
    }
    // a folder with nothing from the app in it is only there to read too
    let tops: HashSet<&str> = known.iter().filter(|k| k.1.from != From::Read).filter_map(|k| k.0.split_once('/').map(|x| x.0)).collect();
    let only_read: HashSet<&str> = known.keys().filter_map(|k| k.split_once('/').map(|x| x.0)).filter(|t| !tops.contains(t)).collect();
    let mut fresh: Vec<&String> = now.keys().filter(|n| !known.contains_key(*n) && !is_junk(n) && !n.split_once('/').is_some_and(|x| only_read.contains(x.0))).collect();

    let mut built = BTreeMap::<usize, Option<Vec<u8>>>::new();
    let mut more = BTreeMap::<String, Vec<u8>>::new();
    // the code
    let dexes: BTreeMap<String, usize> = files_of.iter().filter(|(i, f)| known[f[0]].from == From::Text(**i) && f[0].ends_with(".smali")).filter_map(|(i, f)| Some((f[0].split_once('/')?.0.to_string(), *i))).collect();
    let mut dirs = BTreeSet::new();
    fresh.retain(|n| match n.split_once('/') {
        Some((d, _)) if ext(n) == "smali" && (d == "smali" || d.starts_with("smali_")) => { dirs.insert(d.to_string()); false }
        _ => true,
    });
    dirs.extend(dexes.iter().filter(|d| touched.remove(d.1).is_some()).map(|d| d.0.clone()));
    let main = was.iter().find(|e| e.name == b"classes.dex").and_then(|e| crate::smali::version(&apk::unpack(e, &mut 0).ok()?)).unwrap_or(35);
    for d in dirs {
        crate::also(format_args!("packing the code in {d}"));
        let old = dexes.get(&d).copied();
        let version = old.and_then(|i| crate::smali::version(&apk::unpack(&was[i], &mut 0).ok()?)).unwrap_or(main);
        let left = now.keys().any(|n| n.strip_prefix(&d).is_some_and(|n| n.starts_with('/')) && ext(n) == "smali");
        let b = if left { Some(dex(&at(&d), version).map_err(|e| format!("{d}: {e}"))?) } else { None };
        match (old, b) {
            (Some(i), b) => { built.insert(i, b); }
            (None, Some(b)) => {
                let n = match d.strip_prefix("smali_") { None => "classes.dex".to_string(), Some(n) => format!("{n}.dex") };
                if n != "classes.dex" && n.strip_prefix("classes").and_then(|n| n.strip_suffix(".dex")?.parse::<u32>().ok()).is_none_or(|k| k < 2) {
                    return Err(format!("{d} is new, and only smali_classes2, smali_classes3 and so on can be"));
                }
                more.insert(n, b);
            }
            _ => {}
        }
    }

    // texts, colors, styles, and which picture is where
    let there: HashSet<String> = (0..was.len()).map(name).collect();
    let table_at = was.iter().position(|e| e.name == res::TABLE.as_bytes());
    let table_old = table_at.map(|i| apk::unpack(&was[i], &mut 0)).transpose()?.unwrap_or_default();
    let (mut changed, mut added) = (pack::Files::default(), vec![]);
    let is_values = |n: &str| n.starts_with("res/values") && n.split('/').count() == 3 && ext(n) == "xml";
    let in_table = |i: usize| Some(i) == table_at && known[files_of[&i][0]].from == From::Text(i);
    let new_values = fresh.iter().any(|n| is_values(n));
    fresh.retain(|n| !is_values(n));
    let mut plain = vec![];
    for n in fresh {
        match pack::place(n) {
            Some((what, when)) if table_at.is_some() => {
                if there.contains(n) {
                    return Err(format!("{n} can't go in, the app has another file with that name inside"));
                }
                changed.new.push((what, when, n.clone()));
                added.push(n);
            }
            _ if n.starts_with("res/") => return Err(format!("{n} isn't somewhere android looks. it has to be like res/drawable/name.png")),
            _ => plain.push(n),
        }
    }
    for (i, _) in touched.iter().filter(|(i, f)| **i != table_at.unwrap_or(usize::MAX) && f.iter().all(|n| !now.contains_key(*n))) {
        changed.gone.insert(name(*i));
    }
    let raw = |n: &str| n.starts_with("res/raw/") || n.starts_with("res/raw-");
    let packed_xml = |n: &str| ext(n) == "xml" && !raw(n);
    let mut layouts = vec![];
    for (i, f) in &touched {
        if known[f[0]].from == From::Text(*i) && Some(*i) != table_at && now.contains_key(f[0]) {
            layouts.push((f[0], text(&at(f[0]))?));
        }
    }
    for n in added.iter().filter(|n| packed_xml(n)) {
        layouts.push((n, text(&at(n))?));
    }
    changed.ids.extend(layouts.iter().flat_map(|l| pack::new_ids(&l.1)));
    let table_touched = table_at.is_some_and(|i| touched.contains_key(&i) && in_table(i));
    let mut table = table_old.to_vec();
    if let Some(i) = table_at.filter(|_| table_touched || new_values || !changed.new.is_empty() || !changed.gone.is_empty() || !changed.ids.is_empty()) {
        if !in_table(i) {
            return Err("the app's list of texts and values (resources.arsc) didn't get unpacked, so there's nothing that can be changed in it".into());
        }
        crate::also("packing its texts and values");
        let before = res::Table::read(&[&table_old]).values(&there);
        // unmeta can learn to write things nicer. then it can't tell anymore what a person changed
        if before.len() != files_of[&i].len() || before.iter().any(|(n, x)| known.get(n).is_none_or(|l| l.hash != sha1(x.as_bytes()))) {
            return Err("this folder's texts and values are from another version of unmeta. take the app apart again with this one".into());
        }
        let mut after = vec![];
        for n in now.keys().filter(|n| is_values(n)) {
            after.push((n.clone(), text(&at(n))?));
        }
        table = pack::table(&table_old, &there, &before, &after, &changed)?;
        if table != table_old[..] {
            built.insert(i, Some(table.clone()));
        }
    } else if new_values {
        return Err("the app has no resources.arsc, so there's nowhere to put res/values".into());
    }
    touched.retain(|i, _| Some(*i) != table_at || !in_table(*i));

    // the manifest, layouts and so on
    let (t, first) = (res::Table::read(&[&table]), res::Table::read(&[&table_old]));
    let (names, old_names) = (pack::Names::new(&t), &first);
    for (n, x) in layouts {
        crate::also(format_args!("packing {n}"));
        let odd = |e: String| format!("{n}: {e}");
        let old = known.get(n).and_then(|l| if let From::Text(i) = l.from { Some(i) } else { None });
        let before = old.map(|i| apk::unpack(&was[i], &mut 0)).transpose()?;
        if let Some(b) = &before {
            if sha1(old_names.xml(b).map_err(odd)?.as_bytes()) != known[n].hash {
                return Err(odd("it was unpacked by another version of unmeta. take the app apart again with this one".into()));
            }
        }
        let b = pack::file(&names, before.as_deref(), &x).map_err(odd)?;
        match old {
            Some(i) => { touched.remove(&i); built.insert(i, Some(b)); }
            None => { more.insert(n.clone(), b); }
        }
    }
    // everything else is just a file
    for (i, f) in touched {
        let b = if now.contains_key(f[0]) { Some(fs::read(at(f[0])).map_err(|e| format!("{}: {e}", f[0]))?) } else { None };
        built.insert(i, b);
    }
    for n in plain.iter().chain(&added) {
        if there.contains(*n) || is_signature(n) {
            return Err(format!("{n} can't go in, the app has another file with that name inside"));
        }
        if !more.contains_key(*n) {
            more.insert(n.to_string(), fs::read(at(n)).map_err(|e| format!("{n}: {e}"))?);
        }
    }

    let gone: Vec<String> = built.iter().filter(|b| b.1.is_none()).map(|b| name(*b.0)).collect();
    if let Some(n) = gone.iter().find(|n| matches!(&n[..], "AndroidManifest.xml" | res::TABLE)) {
        return Err(format!("{n} is gone, and no app works without it"));
    }
    if !built.is_empty() || !more.is_empty() {
        let changed: Vec<String> = built.iter().filter(|b| b.1.is_some()).map(|b| name(*b.0)).collect();
        for (what, all) in [("changed", changed), ("new", more.keys().cloned().collect()), ("gone", gone)] {
            if !all.is_empty() {
                println!("{what}: {}", some(&all));
            }
        }
    } else {
        println!("nothing changed in there, so it's the same app with a new signature");
    }

    // stored or squashed: like the others of its kind. what's squashed already doesn't get smaller
    let stored: HashSet<&str> = was.iter().filter(|e| e.method != 8 && e.size > 0).filter_map(|e| std::str::from_utf8(e.name).ok().map(ext)).collect();
    let mut pieces: Vec<Piece> = vec![];
    let mut manifest = vec![];
    for (i, e) in was.iter().enumerate() {
        if is_signature(&name(i)) {
            continue;
        }
        let old = Piece::old(e);
        let p = match built.remove(&i) {
            None => old,
            Some(None) => continue,
            Some(Some(b)) => Piece::new(e.name, b, old.method == 8),
        };
        if e.name == b"AndroidManifest.xml" {
            manifest = p.all()?;
        }
        pieces.push(p);
    }
    for (n, b) in more {
        let squashed = matches!(ext(&n), "png" | "jpg" | "jpeg" | "webp" | "gif" | "mp3" | "ogg" | "mp4" | "zip" | "m4a" | "aac");
        let squash = !squashed && (!stored.contains(ext(&n)) || ext(&n).is_empty());
        pieces.push(Piece::new(n.as_bytes(), b, squash));
    }
    let nth = |n: &[u8]| n.strip_prefix(b"classes").and_then(|n| std::str::from_utf8(n.strip_suffix(b".dex")?).ok()).and_then(|n| if n.is_empty() { Some(1) } else { n.parse::<u32>().ok() });
    let have: BTreeSet<u32> = pieces.iter().filter_map(|p| nth(&p.name)).collect();
    if let Some(k) = (1..=have.last().copied().unwrap_or(0)).find(|k| !have.contains(k)) {
        return Err(format!("there's a classes{}.dex, but no classes{}.dex. android stops looking at the first one that's missing", have.last().unwrap(), if k == 1 { String::new() } else { k.to_string() }));
    }

    let home = crate::source::home().ok_or("no idea where your home folder is, and that's where the key to sign with has to go")?;
    let key = Key::ours(&home)?;
    let oldest = pack::oldest(&manifest);
    crate::also("putting it together");
    let size = zip::write(out, pieces, &key, (oldest < 24).then_some(oldest < 18))?;
    println!("ok, {} KB -> {}", size / 1024, out.display());
    println!("it's signed with a key that's only on this computer ({}), not the one of who made the app. so it can't update the app that's installed, that one has to go first (with everything saved in it). and apps that check who signed them may not start", key.id()?);
    let says = first.xml(&manifest).unwrap_or_default();
    if ["isSplitRequired=\"true\"", "requiredSplitTypes=", "com.android.vending.splits.required"].iter().any(|s| says.contains(s)) {
        println!("the app also says it needs more pieces than this one. it may not install or start without them");
    }
    Ok(())
}

pub fn run(args: &[String]) -> Res<()> {
    let args: Vec<&String> = args.iter().filter(|a| *a != "-v").collect();
    let [from, out] = args[..] else { return Err("it needs a folder and a name: unmeta build <folder from --smali> <out.apk>, or <folder with .smali> <out.dex>".into()) };
    let (t0, dir) = (Instant::now(), Path::new(from));
    if !dir.is_dir() {
        return Err(format!("{from} isn't a folder"));
    }
    match ext(&out.to_lowercase()) {
        "apk" => {
            app(dir, Path::new(out))?;
            println!("that took {:.2}s", t0.elapsed().as_secs_f32());
        }
        "dex" => {
            let b = dex(dir, 35)?;
            save(Path::new(out), &b)?;
            println!("ok, {} KB in {:.2}s -> {out}", b.len() / 1024, t0.elapsed().as_secs_f32());
        }
        _ => return Err("the name has to end in .apk or .dex".into()),
    }
    Ok(())
}
