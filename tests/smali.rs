//! .dex to smali. app.dex is made by google's d8 out of All.java, want/ is how its smali has to look. all of it is made up.
//! needs python3
use std::{collections::BTreeMap, fs, path::{Path, PathBuf}, process::{Command, Output}, sync::atomic::{AtomicUsize, Ordering::Relaxed}};

const FAKE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fake/smali");

fn dir() -> PathBuf {
    static NTH: AtomicUsize = AtomicUsize::new(0);
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("smali_{}", NTH.fetch_add(1, Relaxed)));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

fn files(d: &Path) -> BTreeMap<String, String> {
    let (mut todo, mut out) = (vec![d.to_path_buf()], BTreeMap::new());
    while let Some(p) = todo.pop() {
        for f in fs::read_dir(p).unwrap().map(|f| f.unwrap().path()) {
            match f.is_dir() {
                true => todo.push(f),
                false => drop(out.insert(f.strip_prefix(d).unwrap().display().to_string(), String::from_utf8_lossy(&fs::read(&f).unwrap()).into_owned())),
            }
        }
    }
    out
}

fn unmeta(args: &[&Path]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_unmeta")).args(args).output().unwrap()
}

/// (everything in the folder, what it said) for an app with these .dex files
fn unpack(dexes: &[(&str, &[u8])]) -> (BTreeMap<String, String>, String) {
    let d = dir();
    let code = "import zipfile,sys; z=zipfile.ZipFile(sys.argv[1],'w'); [z.write(sys.argv[i],sys.argv[i+1]) for i in range(2,len(sys.argv),2)]";
    let mut c = Command::new("python3");
    c.args(["-I", "-c", code]).arg(d.join("a.apk"));
    for (i, (n, b)) in dexes.iter().enumerate() {
        fs::write(d.join(i.to_string()), b).unwrap();
        c.arg(d.join(i.to_string())).arg(n);
    }
    assert!(c.status().unwrap().success());
    let o = unmeta(&[&d.join("a.apk"), &d.join("out"), Path::new("--smali")]);
    assert!(o.status.success(), "{o:?}");
    (files(&d.join("out")), String::from_utf8_lossy(&o.stdout).into_owned())
}

fn smali(dex: &[u8]) -> BTreeMap<String, String> {
    unpack(&[("classes.dex", dex)]).0.into_iter().map(|(n, s)| (n.strip_prefix("smali/").expect(&n).into(), s)).collect()
}

#[track_caller]
fn same(got: &BTreeMap<String, String>, want: &BTreeMap<String, String>) {
    assert_eq!(got.keys().collect::<Vec<_>>(), want.keys().collect::<Vec<_>>());
    for (n, s) in want {
        for (i, (g, w)) in got[n].lines().zip(s.lines()).enumerate() {
            assert_eq!(g, w, "{n}:{}", i + 1);
        }
        assert_eq!(got[n].len(), s.len(), "{n}");
    }
}

#[test]
fn every_part_of_a_dex() {
    same(&smali(&fs::read(format!("{FAKE}/app.dex")).unwrap()), &files(&Path::new(FAKE).join("want")));
}
