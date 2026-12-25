#!/usr/bin/env python3
"""does an app we took apart and put back really run? needs a phone on adb, a virtual one is fine.

usage: phone.py <unmeta> <folder for what's left over> [app ..]

every app is open source and from f-droid. first the original has to start, and one of the texts on its screen gets picked.
then that text and the code of its first screen get changed, and the new apk has to show the one and run the other.
--no-phone = only change + build, to try that part anywhere"""
import hashlib, html, re, subprocess, sys, time, urllib.request
import xml.etree.ElementTree as ET
from pathlib import Path

APPS = {
    "com.beemdevelopment.aegis_82": "0eecec45de0da3ff1358004b51e2960d9178551643a6ed44f6496ea9ec999c19",
    "org.fdroid.fdroid_1023050": "7ab688416efd43daef32ab76f9ac6a11d1e6e0cadf31bcc646603904ac943a77",
    "de.danoeh.antennapod_3130095": "61ebc5e7fba80c671e227363dd43b62ee0a1b572a5dcb66593877a9131765b95",
    "org.fossify.gallery_50": "2d330eda61579d2ae499bc2accab6e4d6bb77de96d2877ff90e481fac96e1b76",
    "org.breezyweather_60203": "ed3bc7369704dded7382a68e69171eb91becc1037e99df512b424bb1680ad128",
    "com.aurora.store_76": "fd9c75d90d0f4a7c132b9b4a5a2cf1992a45e03b8d8ff988b7dcfbc0db2c4d11",
}
A = "{http://schemas.android.com/apk/res/android}"
NEW = "unmeta was here"
SAYS = """
.method public static unmetaSays()V
    .registers 2
    const-string v0, "unmeta"
    const-string v1, "the new code runs"
    invoke-static {v0, v1}, Landroid/util/Log;->i(Ljava/lang/String;Ljava/lang/String;)I
    return-void
.end method
"""


def run(*cmd, ok=True, time=300, raw=False):
    r = subprocess.run([str(c) for c in cmd], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=time)
    out = r.stdout if raw else r.stdout.decode(errors="replace")
    if ok and r.returncode:
        raise Exception(f"{' '.join(map(str, cmd))}\n{out[-3000:]}")
    return out


def adb(*cmd, **k):
    return run("adb", *cmd, **k)


def first_screen(man):
    """the app's name, what to start, and whose code that is"""
    m = ET.parse(man).getroot()
    app = m.get("package")
    full = lambda n: app + n if n.startswith(".") else n if "." in n else f"{app}.{n}"
    for a in m.find("application"):
        for f in a.findall("intent-filter"):
            names = {x.get(A + "name") for x in f}
            if a.get(A + "enabled") != "false" and {"android.intent.action.MAIN", "android.intent.category.LAUNCHER"} <= names:
                return app, full(a.get(A + "name")), full(a.get(A + "targetActivity") or a.get(A + "name"))
    raise Exception("no first screen")


def texts():
    """everything on the screen right now"""
    adb("shell", "rm", "-f", "/sdcard/screen.xml", ok=False)
    adb("shell", "uiautomator", "dump", "/sdcard/screen.xml", ok=False)
    out = adb("exec-out", "cat", "/sdcard/screen.xml", ok=False)
    return [html.unescape(t) for t in re.findall(r' (?:text|content-desc)="([^"]+)"', out)]


def start(apk, app, screen, found, shot):
    """installs it, starts it, waits til found says yes"""
    adb("uninstall", app, ok=False)
    adb("install", "-g", apk)
    adb("logcat", "-b", "all", "-c", ok=False)
    adb("shell", "am", "start", "-W", "-n", f"{app}/{screen}")
    end, seen, got = time.time() + 90, [], None
    while not got and time.time() < end:
        time.sleep(2)
        seen = texts()
        got = found(seen)
    shot.write_bytes(adb("exec-out", "screencap", "-p", raw=True))
    crash = adb("logcat", "-b", "crash", "-d")
    if app in crash:
        raise Exception(f"it crashed\n{crash[-3000:]}")
    if not adb("shell", "pidof", app, ok=False).strip():
        raise Exception("it's not running anymore")
    if not got:
        raise Exception(f"not on the screen. what is: {seen}")
    return got


def plain(s):
    """a <string> the way it looks on the screen"""
    s = html.unescape(s)
    if len(s) > 1 and s[0] == s[-1] == '"':
        s = s[1:-1]
    return re.sub(r"\\(.)", lambda m: {"n": "\n", "t": "\t"}.get(m[1], m[1]), s)


def strings(folder):
    out = {}
    for m in re.finditer(r'<string name="([^"]+)">([^<]+)</string>', (folder / "res/values/strings.xml").read_text()):
        out.setdefault(plain(m[2]).lower(), m[1])
    return out


def change_text(folder, name):
    n = 0
    for f in folder.glob("res/values*/strings.xml"):
        s, k = re.subn(rf'(<string name="{re.escape(name)}">)[^<]+(</string>)', rf"\g<1>{NEW}\g<2>", f.read_text())
        if k:
            f.write_text(s)
            n += k
    assert n, name


def change_code(folder, cls):
    """a method of its own, and the first thing onCreate does is call that"""
    while True:
        f = next(iter(folder.glob(f"smali*/{cls.replace('.', '/')}.smali")), None)
        if not f:
            raise Exception(f"no code for {cls}")
        lines = f.read_text().split("\n")
        at = next((i for i, l in enumerate(lines) if l.startswith(".method") and l.endswith(" onCreate(Landroid/os/Bundle;)V")), None)
        if at is not None:
            break
        # then a parent has it
        cls = next(l for l in lines if l.startswith(".super")).split()[1][1:-1].replace("/", ".")
    inside = False
    for i in range(at + 1, len(lines)):
        l = lines[i].strip()
        if l.startswith((".annotation", ".param")) or l.startswith(".end annotation"):
            inside = l.startswith(".annotation")
        elif not inside and l and l[0] not in ".#":
            break
    lines.insert(i, f"    invoke-static {{}}, L{cls.replace('.', '/')};->unmetaSays()V\n")
    f.write_text("\n".join(lines) + SAYS)


def one(unmeta, work, name, phone):
    apk, folder, new = work / f"{name}.apk", work / name, work / f"{name}-new.apk"
    if not apk.exists():
        with urllib.request.urlopen(f"https://f-droid.org/repo/{name}.apk", timeout=120) as r:
            apk.write_bytes(r.read())
    sha = hashlib.sha256(apk.read_bytes()).hexdigest()
    if sha != APPS[name]:
        raise Exception(f"that's another file, sha256 {sha}")
    run(unmeta, apk, folder, "--smali")
    app, screen, cls = first_screen(folder / "AndroidManifest.xml")
    known = strings(folder)
    if phone:
        pick = lambda seen: next((known[t.lower()] for t in seen if t.lower() in known), None)
        text = start(apk, app, screen, pick, work / f"{name}-before.png")
    else:
        text = next(iter(known.values()))
    change_text(folder, text)
    change_code(folder, cls)
    run(unmeta, "build", folder, new)
    if phone:
        start(new, app, screen, lambda seen: any(NEW in t.lower() for t in seen), work / f"{name}-after.png")
        if "the new code runs" not in adb("logcat", "-d", "-s", "unmeta"):
            raise Exception("the new text is there, but the new code didn't run")
        adb("uninstall", app, ok=False)
    return text


def main():
    args = [a for a in sys.argv[1:] if a != "--no-phone"]
    phone = len(args) == len(sys.argv) - 1
    unmeta, work = Path(args[0]).resolve(), Path(args[1])
    work.mkdir(parents=True, exist_ok=True)
    if phone:
        # a slow virtual phone likes to put "isn't responding" over everything
        adb("shell", "settings", "put", "global", "hide_error_dialogs", "1")
    bad = 0
    for name in args[2:] or APPS:
        try:
            print(f"ok   {name}: changed {one(unmeta, work, name, phone)}", flush=True)
        except Exception as e:
            bad += 1
            print(f"BAD  {name}: {e}", flush=True)
    sys.exit(bad > 0)


if __name__ == "__main__":
    main()
