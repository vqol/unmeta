//! .dex to smali and back. app.dex is made by google's d8 out of All.java, want/ is how its smali has to look. all of it is made up.
//! needs python3. with DEXDUMP=/where/it/is google's own tool also says if the new .dex has the same in it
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

fn build(from: &Path) -> Result<Vec<u8>, String> {
    let out = dir().join("out.dex");
    let o = unmeta(&[Path::new("build"), from, &out]);
    if !o.status.success() {
        assert!(!out.exists() && !out.with_extension("dex.part").exists());
        return Err(String::from_utf8_lossy(&o.stderr).trim().into());
    }
    Ok(fs::read(out).unwrap())
}

/// one class, written down by hand
fn build_text(text: &str) -> Result<Vec<u8>, String> {
    let d = dir();
    fs::write(d.join("A.smali"), text).unwrap();
    build(&d)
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

#[test]
fn and_back() {
    let dex = build(&Path::new(FAKE).join("want")).unwrap();
    same(&smali(&dex), &files(&Path::new(FAKE).join("want")));
    // what only android's own code has, and what java never makes
    let odd = build(&Path::new(FAKE).join("odd")).unwrap();
    same(&smali(&odd), &files(&Path::new(FAKE).join("odd")).into_iter().map(|(n, s)| (format!("h/a b/{n}"), s)).collect());
    // the oldest format that can do all of that
    assert!(dex.starts_with(b"dex\n038\0") && odd.starts_with(b"dex\n040\0"));
}

/// not our own reader agreeing with our own writer
#[test]
fn google_reads_the_same() {
    let Ok(dexdump) = std::env::var("DEXDUMP") else { return };
    let d = dir();
    fs::write(d.join("new.dex"), build(&Path::new(FAKE).join("want")).unwrap()).unwrap();
    let dump = |p: PathBuf| {
        let o = Command::new(&dexdump).args(["-d", "-a"]).arg(p).output().unwrap();
        assert!(o.status.success() && !o.stdout.is_empty(), "{o:?}");
        // where something is in the file isn't what it says
        let text = String::from_utf8_lossy(&o.stdout).into_owned();
        let mut text: Vec<String> = text.lines().skip(2).map(|l| {
            let l = l.split(" // offset").next().unwrap();
            match l.find('|') { Some(i) if l.as_bytes()[..6.min(i)].iter().all(|c| c.is_ascii_hexdigit()) => l[i..].split("|[").next().unwrap().into(), _ => l.into() }
        }).collect();
        // annotations have no order, and classes only a loose one
        text.sort();
        text
    };
    let (a, b) = (dump(Path::new(FAKE).join("app.dex")), dump(d.join("new.dex")));
    let number = |l: &String| l.starts_with("Class #");
    let (a, b): (Vec<_>, Vec<_>) = (a.into_iter().filter(|l| !number(l)).collect(), b.into_iter().filter(|l| !number(l)).collect());
    assert_eq!(a.len(), b.len());
    a.iter().zip(&b).for_each(|(a, b)| assert_eq!(a, b));
}

/// every .dex gets its own folder, a broken one stays how it was
#[test]
fn more_than_one() {
    let dex = fs::read(format!("{FAKE}/app.dex")).unwrap();
    let broken = [&dex[..5000], &[0; 6584]].concat();
    let (got, said) = unpack(&[("classes.dex", &dex), ("classes2.dex", &build_text(".class LA;\n.super LB;").unwrap()), ("classes3.dex", &broken), ("assets/x.dex", &build_text(".class La;\n.super LA;").unwrap())]);
    assert!(said.contains("--smali: classes3.dex stays a .dex, "), "{said}");
    let mut dirs: Vec<_> = got.keys().map(|n| n.split('/').next().unwrap()).collect();
    dirs.dedup();
    assert_eq!(dirs, ["classes3.dex", "smali", "smali_assets_x", "smali_classes2"]);
    assert_eq!(got["smali_classes2/A.smali"], ".class LA;\n.super LB;\n");
}

/// people write smali in more ways than we do
#[test]
fn written_by_hand() {
    let text = "# a comment
.class public Lx/A; .super Ljava/lang/Object;
.field static a:J = 5
.field static b:B = 0xff
.field static c:F = 1.5
.field static d:I
.field static e:C = 65
.annotation build LN; v = { 1 , 0x2t,'c' } .end annotation
.method static f(JI)I
  .registers 5 # v0 v1 p0 p1 p2
  :top
  :try
  const v0, 1.0f ; ";
    assert!(build_text(text).unwrap_err().contains("A.smali:13: "), "{:?}", build_text(text));
    let text = text.replace(" ;", " ").trim_end().replace("1.0f ", "1.0f") + "
  const/16 v0, 010
  const-wide v0, 0xffffffffffffffffL
  :inner
  div-int/2addr p2, v0
  :inner_end
  if-eqz p2, :after
  invoke-static{},Lx/A;->g()V
  :after
  :end
  return p2
  .catchall {:try .. :end} :all
  .catch Ljava/lang/Exception; {:inner .. :inner_end} :some
  :some
  :all
  goto :top
.end method";
    let want = ".class public Lx/A;
.super Ljava/lang/Object;


# annotations
.annotation build LN;
    v = {
        0x1,
        0x2t,
        'c'
    }
.end annotation


# static fields
.field static a:J = 0x5L

.field static b:B = -0x1t

.field static c:F = 1.5f

.field static d:I = 0x0

.field static e:C = 'A'


# direct methods
.method static f(JI)I
    .locals 2

    :goto_0
    :try_start_0
    const v0, 0x3f800000

    const/16 v0, 0x8

    const-wide v0, -0x1L
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    :try_start_1
    div-int/2addr p2, v0
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    :try_start_2
    if-eqz p2, :cond_0

    invoke-static {}, Lx/A;->g()V
    :try_end_2
    .catchall {:try_start_2 .. :try_end_2} :catchall_0

    :cond_0
    return p2

    :catchall_0
    goto :goto_0
.end method
";
    same(&smali(&build_text(&text).unwrap()), &[("x/A.smali".to_string(), want.to_string())].into());
}

/// a jump that got too long and a text with a number that got too high, both turn into the longer version of the same thing
#[test]
fn things_that_dont_fit() {
    let head = ".class LA;\n.super LB;\n.method static f()V\n.locals 3\n";
    let far = |n: usize| format!("{head}goto :a\n{}:a\nreturn-void\n.end method", "nop\n".repeat(n));
    let first = |t: &str| smali(&build_text(t).unwrap())["A.smali"].lines().find(|l| l.starts_with("    goto") || l.starts_with("    const")).unwrap().trim().to_string();
    assert_eq!(first(&far(126)), "goto :goto_0");
    assert_eq!(first(&far(127)), "goto/16 :goto_0");
    assert_eq!(first(&far(40000)), "goto/32 :goto_0");
    let texts: String = (0..66000).map(|i| format!("const-string v0, \"{i:05}\"\n")).collect();
    let got = smali(&build_text(&format!("{head}{texts}return-void\n.end method")).unwrap());
    let last = |w: &str| got["A.smali"].lines().rfind(|l| l.trim().starts_with(w)).unwrap().trim().to_string();
    assert!(last("const-string/jumbo").ends_with("\"65999\"") && last("const-string ").contains("\"655"), "{} {}", last("const-string "), last("const-string/jumbo"));
    // a list has to start at an even place, and still be found
    let list = "packed-switch v0, :l\nreturn-void\n:x\nreturn-void\n:l\n.packed-switch 5\n:x\n.end packed-switch\n.end method";
    for nop in ["", "nop\n"] {
        let got = &smali(&build_text(&format!("{head}{nop}{list}")).unwrap())["A.smali"];
        assert!(got.contains(".packed-switch 0x5\n        :pswitch_0"), "{got}");
    }
}

/// says where and what, and saves nothing
#[test]
fn says_whats_wrong() {
    let m = |code: &str| format!(".class LA;\n.super LB;\n.method static f(I)V\n.locals 1\n{code}\n.end method");
    let many: String = (0..65537).map(|i| format!("invoke-static {{}}, LA;->m{i}()V\n")).collect();
    for (text, want) in [
        ("hi".into(), "A.smali:1: it doesn't start with .class"),
        (m("const/4 v0, 8"), "A.smali:5: const/4: 0x8 doesn't fit in there"),
        (m("move v0, v2"), "A.smali:5: move: there's no register v2, .locals is too small"),
        (m("goto :no"), "it goes to :no, but that isn't there"),
        (m("jump :no"), "A.smali:5: jump: that's not an instruction"),
        (m(":a\n:a\nreturn-void"), "A.smali:6: that label is there twice"),
        (m("const-string v0, \"a"), "A.smali:5: const-string: a text that never ends"),
        (m("packed-switch v0, :a\n:a\nreturn-void"), "packed-switch goes to something that isn't its list"),
        (m(".annotation build LX;\n x = {{{\n.end annotation"), "A.smali:"),
        (m(&(".annotation build LX;\n x = ".to_string() + &"{".repeat(100_000))), "too much inside of each other"),
        (m(&(many + "return-void")), " methods, one .dex can only have 65536"),
    ] {
        let said = build_text(&text).unwrap_err();
        assert!(said.contains(want), "{said}, not {want}");
    }
    let d = dir();
    fs::write(d.join("a.smali"), ".class LA;").unwrap();
    fs::write(d.join("b.smali"), ".class LA;").unwrap();
    assert!(build(&d).unwrap_err().contains("a.smali and b.smali have the same class"));
}
