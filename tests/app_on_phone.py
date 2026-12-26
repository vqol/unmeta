#!/usr/bin/env python3
"""uses our own phone app the way a person does: opens an app, taps unlock, looks at a file, saves the folder.
what ends up in Downloads has to be byte for byte what the computer makes out of the same app.
needs a phone on adb, a virtual one is fine.

usage: app_on_phone.py <unmeta for this computer> <unmeta.apk> <folder for what's left over>"""
import hashlib, html, re, subprocess, sys, time, urllib.request
from pathlib import Path
from phone import APPS, adb, run

US, HERE = "io.github.vqol.unmeta", Path(__file__).parent


def screen():
    """[(text, where to tap)]"""
    adb("shell", "rm", "-f", "/sdcard/screen.xml", ok=False)
    adb("shell", "uiautomator", "dump", "/sdcard/screen.xml", ok=False)
    out = []
    for node in re.findall(r"<node [^>]*>", adb("exec-out", "cat", "/sdcard/screen.xml", ok=False)):
        get = lambda k: html.unescape((re.search(rf' {k}="([^"]*)"', node) or ["", ""])[1])
        at = [int(x) for x in re.findall(r"\d+", get("bounds"))]
        for t in {get("text"), get("content-desc")} - {""}:
            out.append((t, ((at[0] + at[2]) // 2, (at[1] + at[3]) // 2)))
    return out


def wait(*want, secs=60):
    """til one of these is on the screen. gives back (which one, where)"""
    end, seen = time.time() + secs, []
    while time.time() < end:
        seen = screen()
        for w in want:
            for t, at in seen:
                if w(t) if callable(w) else t == w:
                    return t, at
        crash = adb("logcat", "-b", "crash", "-d")
        if US in crash:
            raise Exception(f"it crashed\n{crash[-3000:]}")
    raise Exception(f"waited for {[w for w in want if not callable(w)]}, on the screen: {[t for t, _ in seen]}")


def tap(*want, secs=60):
    got, (x, y) = wait(*want, secs=secs)
    adb("shell", "input", "tap", str(x), str(y))
    return got


def shot(work, name):
    time.sleep(1)
    (work / f"{name}.png").write_bytes(adb("exec-out", "screencap", "-p", raw=True))


def files(d):
    return {f.relative_to(d).as_posix(): f.read_bytes() for f in d.rglob("*") if f.is_file()}


def fresh():
    adb("shell", "am", "force-stop", US)
    adb("logcat", "-b", "all", "-c", ok=False)
    adb("shell", "am", "start", "-W", "-n", f"{US}/.Main")


def pick(apk):
    """through android's own file picker"""
    adb("push", apk, f"/sdcard/Download/{apk.name}")
    fresh()
    tap("Open an apk")
    # it opens wherever it was last time, or on the newest files
    if wait(apk.name, "Show roots")[0] != apk.name:
        tap("Show roots")
        tap("Downloads")
    tap(apk.name)


def save(work, unmeta, name, apk, folder):
    """taps save and compares"""
    tap("Save to Downloads")
    end, want, got = time.time() + 120, work / f"{name}-want", work / f"{name}-got"
    run(unmeta, apk, want)
    want = files(want)
    # the little message is gone before anybody can read it, so count what's there
    n = 0
    while n < len(want) and time.time() < end:
        time.sleep(1)
        n = len(adb("shell", f"find '/sdcard/Download/{folder}' -type f", ok=False).splitlines())
    time.sleep(2)
    adb("pull", f"/sdcard/Download/{folder}", got)
    got = files(got)
    if got != want:
        raise Exception(f"not the same. missing {sorted(want.keys() - got.keys())[:9]}, too many {sorted(got.keys() - want.keys())[:9]}, "
                        f"other bytes {[k for k in want.keys() & got.keys() if got[k] != want[k]][:9]}")
    return want


def unity(work, unmeta):
    d = work / "unity"
    d.mkdir()
    run("python3", HERE / "fake/clean.py", d / "clean.dat", "31")
    run("python3", HERE / "fake/make.py", d / "clean.dat", d)
    apk = d / "game.apk"
    run("python3", HERE / "fake/apk.py", d / "libO2.so", d / "global-metadata.dat", apk, "normal")
    pick(apk)
    wait("Locked")
    shot(work, "unity-1-locked")
    tap("Unlock")
    wait("Unlocked", secs=240)
    shot(work, "unity-2-unlocked")
    got = save(work, unmeta, "unity", apk, "game.apk code")
    if (d / "want.dat").read_bytes() not in got.values():
        raise Exception("both made the same thing, but it's wrong")


def scripts(work, unmeta):
    d = work / "scripts"
    d.mkdir()
    run("python3", HERE / "fake/app.py", "js", d)
    apk = d / "scripts.apk"
    (d / "app.apk").rename(apk)
    pick(apk)
    wait("Locked")
    tap("Unlock")
    wait("Unlocked", secs=120)
    tap("Look through the files")
    tap("assets")
    shot(work, "scripts-1-folder")
    tap("src")
    tap("settings.js")
    # the text itself is drawn, nobody can read that out of the screen. it's in the picture
    wait("53 bytes")
    wait("Find in here")
    shot(work, "scripts-2-file")
    # file, src, assets, everything
    for _ in range(4):
        adb("shell", "input", "keyevent", "BACK")
        time.sleep(1)
    got = save(work, unmeta, "scripts", apk, "scripts.apk code")
    for name, b in files(d / "want").items():
        if got.get(name) != b:
            raise Exception(f"both made the same thing, but {name} is wrong")


def no_key(work, unmeta):
    """nothing in there opens it, so it has to say so. the rest of the app still comes out"""
    d = work / "no_key"
    d.mkdir()
    run("python3", HERE / "fake/app.py", "any_no_key", d)
    apk = d / "nokey.apk"
    (d / "app.apk").rename(apk)
    pick(apk)
    wait("Locked")
    tap("Unlock")
    wait("Got the code", secs=240)
    wait(lambda t: t.startswith("1 is still locked"))
    shot(work, "no-key")
    save(work, unmeta, "no_key", apk, "nokey.apk code")


def installed(work, unmeta):
    """a real one, out of the list of apps on the phone"""
    name = "com.beemdevelopment.aegis_82"
    apk = work / f"{name}.apk"
    with urllib.request.urlopen(f"https://f-droid.org/repo/{name}.apk", timeout=120) as r:
        apk.write_bytes(r.read())
    if hashlib.sha256(apk.read_bytes()).hexdigest() != APPS[name]:
        raise Exception("that's another file")
    adb("install", "-g", apk)
    fresh()
    wait("Aegis")
    shot(work, "installed-1-home")
    tap("Aegis")
    wait("Nothing's locked", secs=120)
    tap("Get the code")
    wait("Got the code", secs=240)
    shot(work, "installed-2-done")
    save(work, unmeta, "installed", apk, "Aegis code")


def main():
    unmeta, ours, work = Path(sys.argv[1]).resolve(), sys.argv[2], Path(sys.argv[3]).resolve()
    work.mkdir(parents=True, exist_ok=True)
    adb("shell", "settings", "put", "global", "hide_error_dialogs", "1")
    adb("install", "-g", ours)
    bad = 0
    for t in (unity, scripts, no_key, installed):
        try:
            t(work, unmeta)
            print(f"ok   {t.__name__}", flush=True)
        except (Exception, subprocess.TimeoutExpired) as e:
            bad += 1
            shot(work, f"bad-{t.__name__}")
            print(f"BAD  {t.__name__}: {e}", flush=True)
    sys.exit(bad > 0)


if __name__ == "__main__":
    main()
