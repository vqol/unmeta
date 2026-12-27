"""runs the real thing in a real (pretend) terminal: opens an app with keys, looks at the screen, and checks that the terminal is always
the way it was after. usage: tui.py <unmeta> <app.apk> <one that takes forever.apk> <empty folder> [folder for pictures]"""
import atexit, fcntl, os, pty, select, shutil, signal, struct, subprocess, sys, termios, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from screen import Screen

EXE, APK, SLOW, TMP = [os.path.abspath(p) for p in sys.argv[1:5]]
TMP = os.path.realpath(TMP)  # the app resolves /tmp to /private/tmp on mac
SHOTS = os.path.abspath(sys.argv[5]) if len(sys.argv) > 5 else None
if SHOTS: os.makedirs(SHOTS, exist_ok=True)
ESC = "\x1b"

# keep the test log off the mac's real clipboard
if sys.platform == "darwin":
    with open(f"{TMP}/pbcopy", "w") as f:
        f.write('#!/bin/sh\ncat > "$HOME/.clipboard"\n')
    os.chmod(f.name, 0o755)
    # mac looks at a new program the first time it starts, on a busy one that takes longer than we wait for a copy
    subprocess.run([f.name], stdin=subprocess.DEVNULL, env={**os.environ, "HOME": TMP}, check=True)
    os.environ["PATH"] = TMP + os.pathsep + os.environ["PATH"]


RUNS = []


# whatever goes wrong in here, nothing stays behind. cut off = the terminals close, and that ends them too
@atexit.register
def stop_all():
    for r in RUNS:
        if r.over is None:
            try: os.kill(r.pid, signal.SIGKILL), os.waitpid(r.pid, 0)
            except (ProcessLookupError, ChildProcessError): pass
    for p in children():
        try: os.kill(p, signal.SIGKILL)
        except ProcessLookupError: pass


for s in (signal.SIGTERM, signal.SIGINT, signal.SIGHUP): signal.signal(s, lambda n, _: sys.exit(128 + n))


class Run:
    def __init__(self, name, w=100, h=30, dark=True, apk=APK, **env):
        self.home = f"{TMP}/{name}"
        os.makedirs(self.home)
        shutil.copy(apk, f"{self.home}/made up.apk")
        self.s, self.dark, self.over = Screen(w, h), dark, None
        self.ours, theirs = pty.openpty()
        self.size(w, h)
        self.before = termios.tcgetattr(theirs)
        e = {k: v for k, v in os.environ.items() if k not in ("DISPLAY", "WAYLAND_DISPLAY", "TMUX", "NO_COLOR", "SSH_TTY", "SSH_CONNECTION", "XDG_CONFIG_HOME")}
        e.update(HOME=self.home, TMPDIR=self.home, TERM="xterm-256color", COLORTERM="truecolor", **env)
        self.pid = os.fork()
        if self.pid == 0:
            for s in (signal.SIGTERM, signal.SIGINT, signal.SIGHUP): signal.signal(s, signal.SIG_DFL)
            os.setsid()
            fcntl.ioctl(theirs, termios.TIOCSCTTY, 0)
            for fd in (0, 1, 2): os.dup2(theirs, fd)
            os.closerange(3, 100)
            os.chdir(self.home)
            os.execve(EXE, [EXE], e)
        self.theirs, self.raw, self.wrote = theirs, b"", 0
        RUNS.append(self)

    def size(self, w, h):
        fcntl.ioctl(self.ours, termios.TIOCSWINSZ, struct.pack("HHHH", h, w, 0, 0))

    def look(self, secs):
        end = time.time() + secs
        while time.time() < end:
            if select.select([self.ours], [], [], 0.02)[0]:
                b = os.read(self.ours, 1 << 16)
                self.wrote += len(b)
                self.raw += b
                try: t, self.raw = self.raw.decode(), b""
                except UnicodeDecodeError as x: t, self.raw = self.raw[:x.start].decode(), self.raw[x.start:]
                if ESC + "[c" in t:  # what a terminal would say
                    c = "1010/1212/1616" if self.dark else "ffff/ffff/ffff"
                    os.write(self.ours, f"{ESC}]11;rgb:{c}{ESC}\\{ESC}[?62;22c".encode())
                self.s.feed(t)

    def wait(self, *words, secs=60):
        end = time.time() + secs
        while time.time() < end:
            self.look(0.05)
            if all(w in self.s.text() for w in words): return
            self.gone()
            if self.over is not None: break
        sys.exit(f"{self.home}: never saw {words}, ended with {self.over}\n{self.s.text()}")

    def type(self, s):
        os.write(self.ours, s.encode())
        self.look(0.15)

    def gone(self):
        if self.over is None:
            pid, st = os.waitpid(self.pid, os.WNOHANG)
            if pid: self.over = st

    def shot(self, name):
        if SHOTS:
            self.look(0.7)
            self.s.picture(light=not self.dark).save(f"{SHOTS}/{name}.png")

    def clean(self):
        """is the terminal like nothing happened?"""
        self.look(0.2)
        on = self.s.modes - {25, 7}
        assert not on and {25, 7} <= self.s.modes, f"{self.home}: still on: {on}, {self.s.modes}"
        # on mac the slave stops answering when the session leader exits. the master still sees the same settings
        assert termios.tcgetattr(self.ours if sys.platform == "darwin" else self.theirs) == self.before, f"{self.home}: the terminal's settings changed"

    def ends(self, code):
        end = time.time() + 10
        while self.over is None and time.time() < end:
            self.look(0.05)
            self.gone()
        assert self.over is not None, f"{self.home}: still there"
        assert os.waitstatus_to_exitcode(self.over) == code, f"{self.home}: ended with {os.waitstatus_to_exitcode(self.over)}, not {code}\n{self.s.text()}"
        self.clean()
        os.close(self.ours), os.close(self.theirs)


# mac has no /proc. remember the engine so we can still check it after the terminal exits
engines = set()


def children():
    if sys.platform == "darwin":
        import ctypes
        proc = ctypes.CDLL("/usr/lib/libproc.dylib")
        ids = (ctypes.c_int * 64)()
        for r in RUNS:
            if r.over is None:
                n = proc.proc_listchildpids(r.pid, ids, ctypes.sizeof(ids))
                assert 0 <= n < len(ids), n
                engines.update(ids[:n])
        for pid in engines.copy():
            try:
                if os.getsid(pid) in (r.pid for r in RUNS): continue
            except ProcessLookupError: pass
            engines.remove(pid)
        return engines

    out = []
    for p in filter(str.isdigit, os.listdir("/proc")) if os.path.isdir("/proc") else []:
        try:
            a = open(f"/proc/{p}/cmdline", "rb").read()
            if TMP.encode() in a and b"--ui" in a: out.append(int(p))
        except OSError: pass
    return out


# all the way through, with keys
r = Run("through")
r.wait("made up.apk", "from a phone", "drop an app in here")
r.shot("1-start")
r.type("nothing like that")
r.wait("nothing called that")
r.type("\x15")
r.wait("from a phone")
r.type("up\r")
r.wait("encrypted", "save it to", "~/made up")
r.shot("2-options")
r.type("\r")
r.wait("unlocked", "open the folder", "config.json", " 1  ")
out = f"{r.home}/made up"
assert os.path.isdir(out) and not os.path.exists(out + ".part")
r.shot("3-done")
r.type("l")
r.wait("hide the log")
r.type("s")
r.wait("saved ~/made up-log.txt")
r.shot("4-log")
log = open(f"{r.home}/made up-log.txt").read()
assert log.startswith("unmeta ") and "-v -t 3" in log.split("\n")[0] and "ok, " in log and r.home not in log, log
r.type("c")
r.wait("copied") if any(map(shutil.which, ("pbcopy", "clip.exe"))) else r.wait("asked the terminal to copy")
if sys.platform == "darwin":
    assert open(f"{r.home}/.clipboard", "rb").read() == log.encode()
import base64
if not any(map(shutil.which, ("pbcopy", "clip.exe"))):
    c = next(c for c in r.s.codes if c.startswith(ESC + "]52;"))
    assert base64.b64decode(c.split(";")[2].rstrip("\x07")).decode() == log
r.type("l")
r.size(60, 20)
was, r.s = r.s, Screen(60, 20)
r.s.modes = was.modes
r.look(0.5)
assert "assets" in r.s.text() and "unlocked" in r.s.text(), r.s.text()
r.type("n")
r.wait("made up.apk")
# a mouse: click the app in the list
y = next(i for i, l in enumerate(r.s.text().split("\n")) if "made up.apk" in l)
r.type(f"{ESC}[<0;10;{y + 1}M{ESC}[<0;10;{y + 1}m")
r.wait("encrypted", "~/made up 2")
r.type(ESC)
r.wait("from a phone")
r.type(ESC)
r.ends(0)
assert open(f"{r.home}/.unmeta-tools/tui").read().count("open\t") == 1

# a dropped file, a light background, and ctrl+c
r = Run("dropped", 80, 24, dark=False)
r.wait("from a phone")
r.type(f"{ESC}[200~{r.home}/made\\ up.apk{ESC}[201~")
r.wait("encrypted")
r.shot("5-light")
r.type("\x03")
r.ends(130)

# while it's working: esc twice, then kill. nothing's left behind
def gone(r):
    end = time.time() + 5
    while children() and time.time() < end: time.sleep(0.05)
    assert not children() and not [f for f in os.listdir(r.home) if f != "made up.apk" and f[0] != "."], (children(), os.listdir(r.home))
def busy():
    r.wait("made up.apk")
    r.type("made\r")
    r.wait("made with Unity", "global-metadata.dat is encrypted")
    r.type("\r")
    r.wait("step 3 of", "decrypt")
    r.look(4)
    assert children()
r = Run("stop", 120, 32, apk=SLOW)
busy()
r.shot("7-working")
r.type("l")
r.wait("could be the loader", "hide the log")
r.shot("8-working-log")
r.type(ESC)
r.wait("esc again stops it")
r.type(ESC)
r.wait("stopped. nothing got saved")
gone(r)
busy()
os.kill(r.pid, signal.SIGTERM)
r.ends(143)
gone(r)

# the terminal's gone: once with nothing going on, once in the middle of it
for name, apk in (("closed", APK), ("closed-busy", SLOW)):
    r = Run(name, apk=apk)
    if apk == SLOW:
        busy()
    else: r.wait("from a phone")
    os.close(r.ours), os.close(r.theirs)
    end = time.time() + 2
    while r.over is None and time.time() < end:
        time.sleep(0.02)
        r.gone()
    assert r.over is not None, f"{name}: still there after 2 seconds"
    assert not children(), f"{name}: the engine's still there"
    gone(r)

# ctrl+z and back
r = Run("pause")
r.wait("from a phone")
r.type("\x1a")
end = time.time() + 5
while True:
    pid, st = os.waitpid(r.pid, os.WNOHANG | os.WUNTRACED)
    if pid: break
    assert time.time() < end, "didn't stop"
    r.look(0.05)
assert os.WIFSTOPPED(st), st
r.clean()
r.s = Screen(100, 30)
os.kill(r.pid, signal.SIGCONT)
r.wait("from a phone")
# after a while nobody's looking any more, then it writes nothing at all
r.look(21)
n = r.wrote
ticks = lambda: sum(map(int, open(f"/proc/{r.pid}/stat").read().rsplit(")", 1)[1].split()[11:13])) if os.path.isdir("/proc") else 0
t = ticks()
r.look(3)
assert r.wrote == n, f"wrote {r.wrote - n} bytes for nobody"
assert ticks() - t <= 5, f"{ticks() - t} ticks for nobody"
os.kill(r.pid, signal.SIGTERM)
r.ends(143)

# falls over (only debug builds can do that on purpose)
if "/debug/" in EXE:
    r = Run("falls", UNMETA_FALL="1")
    r.ends(101)
    assert "fell over" in r.s.text(), r.s.text()

# no colors at all
r = Run("grey", 80, 24, NO_COLOR="1")
r.wait("from a phone")
assert all(c[1] is None and c[2] is None for row in r.s.cells for c in row)
r.shot("6-no-colors")
r.type(ESC)
r.ends(0)
print("ok")
