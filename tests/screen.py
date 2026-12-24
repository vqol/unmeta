"""a small terminal, only as much of one as unmeta needs. takes what a program writes and knows what's on the screen then.
python3 tests/screen.py <file.110x32>... makes a .png next to each (needs pillow)"""
import re
import sys
import unicodedata

CODE = re.compile(r"\x1b\[([?>=]?)([0-9;:]*)([ -/]*)([@-~])|\x1b\]([^\x07\x1b]*)(?:\x07|\x1b\\)|\x1b([ -/]*[0-OQ-Z\\^-~])")
FEW = [(0, 0, 0), (170, 0, 0), (0, 150, 0), (150, 120, 0), (40, 70, 200), (150, 0, 150), (0, 140, 170), (170, 170, 170),
       (95, 95, 95), (240, 80, 80), (80, 220, 80), (230, 210, 80), (75, 140, 250), (230, 100, 230), (90, 215, 245), (255, 255, 255)]


def many(n):
    if n < 16:
        return FEW[n]
    if n >= 232:
        return (8 + (n - 232) * 10,) * 3
    n -= 16
    return tuple([0, 95, 135, 175, 215, 255][i] for i in (n // 36, n // 6 % 6, n % 6))


def wide(c):
    if unicodedata.combining(c):
        return 0
    return 2 if unicodedata.east_asian_width(c) in "WF" else 1


class Screen:
    def __init__(self, w, h):
        self.w, self.h = w, h
        self.modes, self.codes, self.left = {7, 25}, set(), ""  # long lines wrap and there's a cursor, til somebody turns that off
        self.clear()
        self.pen()

    def clear(self):
        self.cells = [[(" ", None, None, False, False)] * self.w for _ in range(self.h)]
        self.x = self.y = 0

    def pen(self):
        self.fg = self.bg = None
        self.bold = self.flip = self.faint = False

    def style(self, a):
        a = [int(x or 0) for x in a.replace(":", ";").split(";")]
        while a:
            n = a.pop(0)
            if n == 0: self.pen()
            elif n == 1: self.bold = True
            elif n == 2: self.faint = True
            elif n == 7: self.flip = True
            elif 30 <= n < 38: self.fg = FEW[n - 30]
            elif 40 <= n < 48: self.bg = FEW[n - 40]
            elif 90 <= n < 98: self.fg = FEW[n - 82]
            elif 100 <= n < 108: self.bg = FEW[n - 92]
            elif n in (38, 48):
                c = tuple(a[1:4]) if a[0] == 2 else many(a[1])
                a = a[4 if a[0] == 2 else 2:]
                if n == 38: self.fg = c
                else: self.bg = c

    def feed(self, s):
        s, i = self.left + s, 0
        self.left = ""
        while i < len(s):
            c = s[i]
            if c == "\x1b":
                m = CODE.match(s, i)
                if not m:
                    self.left = s[i:]  # the rest of it comes later
                    return
                i = m.end()
                self.codes.add(m.group(0) if m.group(4) not in ("H", "m") else m.group(4))
                p, a, k = m.group(1), m.group(2), m.group(4)
                if k == "H":
                    y, x = (a.split(";") + ["", ""])[:2]
                    self.y, self.x = int(y or 1) - 1, int(x or 1) - 1
                elif k == "m" and not p: self.style(a)
                elif k == "J": self.cells = [[(" ", None, None, False, False)] * self.w for _ in range(self.h)]
                elif k in ("h", "l") and p == "?":
                    for n in a.split(";"):
                        (self.modes.add if k == "h" else self.modes.discard)(int(n))
                        if n == "1049": self.clear()  # another screen
                continue
            i += 1
            if c == "\r": self.x = 0
            elif c == "\n": self.y = min(self.y + 1, self.h - 1)
            elif c >= " ":
                n = wide(c)
                if n == 0:
                    x = self.x - 1
                    while x > 0 and self.cells[self.y][x][0] == "": x -= 1
                    t = self.cells[self.y][x]
                    self.cells[self.y][x] = (t[0] + c,) + t[1:]
                    continue
                if self.x < self.w and self.y < self.h:
                    fg, bg = (self.bg, self.fg) if self.flip else (self.fg, self.bg)
                    self.cells[self.y][self.x] = (c, fg, bg, self.bold, self.flip and self.fg is None)
                    if n == 2 and self.x + 1 < self.w: self.cells[self.y][self.x + 1] = ("", fg, bg, self.bold, False)
                self.x += n

    def text(self):
        return "\n".join("".join(c[0] for c in r).rstrip() for r in self.cells)

    def picture(self, light=False, big=2):
        from PIL import Image, ImageDraw, ImageFont
        W, H = 9 * big, 19 * big
        back, ink = ((250, 251, 253), (24, 28, 36)) if light else ((14, 17, 23), (228, 232, 240))
        im = Image.new("RGB", (self.w * W + 24 * big, self.h * H + 24 * big), back)
        d, fonts = ImageDraw.Draw(im), "/usr/share/fonts/truetype/"
        def font(p):
            try: return ImageFont.truetype(fonts + p, 15 * big)
            except OSError: return ImageFont.load_default()
        normal, bold, other = font("jetbrains-mono/JetBrainsMono-Regular.ttf"), font("jetbrains-mono/JetBrainsMono-Bold.ttf"), font("dejavu/DejaVuSansMono.ttf")
        quarter = dict(zip(" ▘▝▀▖▌▞▛▗▚▐▜▄▙▟█", range(16)))
        for y, row in enumerate(self.cells):
            for x, (c, fg, bg, b, swapped) in enumerate(row):
                l, t = 12 * big + x * W, 12 * big + y * H
                fg, bg = (fg or (back if swapped else ink)), (bg or (ink if swapped else None))
                if bg: d.rectangle((l, t, l + W - 1, t + H - 1), bg)
                if c in ("", " "): continue
                if c in quarter:
                    for i in range(4):
                        if quarter[c] >> i & 1:
                            a, e = l + i % 2 * W / 2, t + i // 2 * H / 2
                            d.rectangle((a, e, a + W / 2 - 1, e + H / 2 - (0.5 if i < 2 else 1)), fg)
                elif c == "▇": d.rectangle((l, t + H // 8, l + W - 1, t + H - 1), fg)
                elif c in "━─": d.rectangle((l, t + H // 2 - big * (c == "━"), l + W - 1, t + H // 2 + big * (c == "━")), fg)
                elif c in "│┃": d.rectangle((l + W // 2 - big * (c == "┃"), t, l + W // 2 + big * (c == "┃"), t + H - 1), fg)
                elif c == "▏": d.rectangle((l, t, l + W // 8, t + H - 1), fg)
                else: d.text((l, t - big), c, fg, font=other if c in "▸▾●·❯✓✗" or ord(c[0]) > 0x2fff else bold if b else normal)
        return im


if __name__ == "__main__":
    for p in sys.argv[1:]:
        w, h = map(int, p.rsplit(".", 1)[1].split("x"))
        s = Screen(w, h)
        s.feed(open(p, encoding="utf-8", newline="").read())
        s.picture("light" in p).save(p.rsplit(".", 1)[0] + ".png")
