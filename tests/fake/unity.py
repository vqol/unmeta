#!/usr/bin/env python3
# a made-up unity game with a picture, a model, a sound and a text in it.  unity.py make out.apk version how  /  unity.py check folder
# how: loose (the way most games ship), split, plain / lz4 / lzma (a bundle), far (picture data in the file next to it)
# the rows are spelled out here and in src/assets.rs on purpose, so a typo in one gets caught
import struct, sys, zipfile, zlib, lzma
from struct import pack

W, H = 20, 12
PIC = [bytes((x * 12, y * 20, (x * y) % 256, 255 if x > y else 90)) for y in range(H) for x in range(W)]  # top line first
POS = [(0, 0, 0), (1, 0, 0), (1, 2, 0), (0, 2, 0.5)]
UV = [(0, 0), (1, 0), (1, 1), (0, 1)]
FACES = [(0, 1, 2), (0, 2, 3)]
SOUND = b'FSB5' + bytes(range(60))
TEXT = 'level one\nспасибо\n'.encode()

def s(b): return pack('<I', len(b)) + b + bytes(-len(b) % 4)
def i(*n): return pack('<%dI' % len(n), *n)

def texture(v, far):
    px = b''.join(b''.join(PIC[y * W:y * W + W]) for y in reversed(range(H)))
    b = s(b'hero/face')
    if (2017, 3) <= v < (2023, 2): b += i(4)
    if v >= (2017, 3): b += pack('??2x', False, True)
    b += i(W, H, len(px))
    if v >= (2020, 1): b += i(0)
    b += i(4, 1) + pack('????', True, False, False, True)
    if v >= (2022, 2): b += s(b'group') + pack('?3x', True)
    if v >= (2018, 2): b += i(0)
    b += i(1, 2) + i(1, 1) + pack('<f', 0) + i(0, 0, 0) + i(6, 1)
    if v >= (2020, 2): b += s(b'\1\2\3')
    b += s(b'' if far else px) + (pack('<Q', 32) if v >= (2020, 1) else i(32))
    return b + (i(len(px)) + s(b'archive:/CAB-1/game.assets.resS') if far else i(0) + s(b'')), bytes(32) + px

def mesh(v):
    six = pack('<6f', *range(6)); b = s(b'house') + i(1) + i(0, 6, 0) + (i(0) if v >= (2017, 3) else b'') + i(0, 4) + six
    b += i(1) + bytes(40) + i(1) + i(0, 1) + pack('??2x', True, False) + i(1) + s(b'smile') + i(9, 0, 1) + i(1) + bytes(4)  # morphs
    b += i(1) + bytes(64) + i(1, 7) + i(7)  # bones
    if v >= (2019, 1): b += i(1) + six + i(2, 3, 4)
    b += pack('B???', 0, True, True, False)
    if v >= (2017, 3): b += i(0)
    b += s(b''.join(pack('<3H', *f) for f in FACES))
    if v < (2018, 2): b += i(1) + bytes(32)
    if v < (2018, 1): b += i(0)
    n, uv = (8, 3) if v < (2018, 1) else (14, 4)
    b += i(4, n) + b''.join(bytes((0, 0, 0, 3)) if c == 0 else bytes((1, 0, 0, 2)) if c == uv else bytes(4) for c in range(n))
    b += s(b''.join(pack('<3f', *p) for p in POS) + b''.join(pack('<2f', *u) for u in UV))  # 4 * 12 is 48, no gap needed
    for k in range(10): b += i(0) + (bytes(8) if k in (0, 1, 2, 3, 7) else b'') + i(0) + bytes(4)
    b += i(0) + six
    if v < (6000, 6): b += i(0)
    if v >= (2022, 1): b += i(30)
    if v >= (6000, 6): b += pack('??2x', False, False)
    b += s(b'') + s(b'abc')
    if v >= (2018, 2): b += pack('<2f', 1, 1)
    if v >= (2018, 3): b += (pack('<Q', 0) if v >= (2020, 1) else i(0)) + i(0) + s(b'')
    if v >= (6000, 2): b += pack('<2f', 0, 0) + i(1) + i(1) + i(1) + i(0, 6)
    return b

def sound(): return s(b'boom') + i(1, 2, 44100, 16) + pack('<f', 1.5) + pack('??2x', False, False) + i(0) + pack('???x', True, False, False) + s(b'game.resource') + pack('<QQ', 5, len(SOUND)) + i(1)

def serialized(v, objects, tree):
    n = 17 if v < (2019, 1) else 21 if v < (2020, 1) else 22
    m = b'%d.%d.7f1\0' % v + i(13) + bytes([tree]) + i(len(objects))
    for kind, _ in objects:
        m += pack('<iBh', kind, 0, -1) + bytes(16)
        if tree: m += i(2, 5) + bytes(2 * (32 if n >= 19 else 24)) + b'Base\0' + (i(0) if n >= 21 else b'')
    m += i(len(objects)); head = 48 if n >= 22 else 20; body = b''
    for k, (_, b) in enumerate(objects):
        m += bytes(-(head + len(m)) % 4) + pack('<q', k + 1) + pack('<Q' if n >= 22 else '<I', len(body)) + i(len(b), k)
        body += b + bytes(-len(b) % 8)
    m += i(0, 0) + (i(0) if n >= 20 else b'') + b'\0'
    at = (head + len(m) + 15) // 16 * 16; size = at + len(body)
    h = pack('>4I4x', 0, 0, n, 0) + pack('>I3q', len(m), size, at, 0) if n >= 22 else pack('>4I4x', len(m), size, n, at)
    return h + m + bytes(at - head - len(m)) + body

def lz4(b):
    # the simplest one that still has matches in it: only looks for runs of the same 4 bytes
    out, at, lit = b'', 0, 0
    def more(n): return b'' if n < 15 else b'\xff' * ((n - 15) // 255) + bytes([(n - 15) % 255])
    while at + 20 < len(b):
        n = 0
        while at >= 4 and at + n + 8 < len(b) and b[at + n] == b[at + n - 4]: n += 1
        if n < 4: at += 1; continue
        k = at - lit; out += bytes([min(k, 15) << 4 | min(n - 4, 15)]) + more(k) + b[lit:at] + b'\4\0' + more(n - 4); at += n; lit = at
    k = len(b) - lit
    return out + bytes([min(k, 15) << 4]) + more(k) + b[lit:]

def pack_lzma(b):
    f = {'id': lzma.FILTER_LZMA1, 'dict_size': 1 << 16, 'lc': 3, 'lp': 0, 'pb': 2}
    return b'\x5d' + i(1 << 16) + lzma.compress(b, lzma.FORMAT_RAW, filters=[f])

def bundle(v, files, how):
    whole = b''.join(b for _, b in files); size = len(whole) if how == 'lzma' else 1000
    do, no = {'plain': (lambda b: b, 0), 'lz4': (lz4, 3), 'lzma': (pack_lzma, 1)}[how]
    blocks = [(len(whole[k:k + size]), do(whole[k:k + size])) for k in range(0, len(whole), size)]
    m = bytes(16) + pack('>I', len(blocks)) + b''.join(pack('>IIH', n, len(b), no) for n, b in blocks) + pack('>I', len(files)); at = 0
    for name, b in files: m += pack('>QQI', at, len(b), 4) + name.encode() + b'\0'; at += len(b)
    p = lz4(m) if how == 'lz4' else m; new = v >= (2020, 1)
    h = b'UnityFS\0' + pack('>I', 7 if new else 6) + b'5.x.x\0%d.%d.7f1\0' % v; h += pack('>QIII', 0, len(p), len(m), (3 if how == 'lz4' else 0) | 0x40 | (0x200 if new else 0))
    if new: h += bytes(-len(h) % 16)
    h += p
    if new: h += bytes(-len(h) % 16)
    return h + b''.join(b for _, b in blocks)

def make(out, version, how):
    v = tuple(map(int, version.split('.'))); bundled = how in ('plain', 'lz4', 'lzma'); far = how == 'far' or bundled
    t, ress = texture(v, far)
    a = serialized(v, [(28, t), (43, mesh(v)), (83, sound()), (49, s(b'story') + s(TEXT)), (4, b'something else')], bundled)
    files = [('game.assets', a), ('game.resource', b'12345' + SOUND)] + ([('game.assets.resS', ress)] if far else [])
    with zipfile.ZipFile(out, 'w', zipfile.ZIP_DEFLATED) as z:
        z.writestr('classes.dex', b'dex\n035\0' + bytes(100)); z.writestr('res/icon.png', b'\x89PNG\r\n\x1a\nnormal'); z.writestr('assets/readme.md', 'not an asset')
        if bundled: z.writestr('assets/aa/stuff_%s.bundle' % how, bundle(v, files, how))
        elif how == 'split':
            for k in range(0, len(a), 700): z.writestr('assets/bin/Data/game.assets.split%d' % (k // 700), a[k:k + 700])
            for n, b in files[1:]: z.writestr('assets/bin/Data/' + n, b)
        else:
            for n, b in files: z.writestr('assets/bin/Data/' + n, b)

# lots of pictures that share names, with other things and broken ones in between. each is a bundle on its own, the last file in the apk is damaged
def many(out):
    v = (2021, 3); t, _ = texture(v, False); fmt = t.index(i(4, 1) + pack('????', True, False, False, True))
    with zipfile.ZipFile(out, 'w', zipfile.ZIP_STORED) as z:
        z.writestr('classes.dex', b'dex\n035\0' + bytes(100))
        for k in range(90):
            pic = bytearray(t); pic[-60 - k] ^= 85  # every one a bit different
            if k % 7 == 3: pic[fmt] = 25  # not that many bytes in one of those
            story = s(b'story') + s(TEXT + b'%d' % k)
            z.writestr('assets/aa/%d.bundle' % k, bundle(v, [('x', serialized(v, [(28, bytes(pic)), (49, story), (28, t)], True))], 'plain'))
        z.writestr('assets/last.png', b'\x89PNG damaged')
    b = open(out, 'rb').read(); open(out, 'wb').write(b.replace(b'PNG damaged', b'PNG DAMAGED'))

def pixels(b):
    assert b[:8] == b'\x89PNG\r\n\x1a\n'; at = 8; d = b''
    while at < len(b):
        n, = struct.unpack('>I', b[at:at + 4]); kind, x = b[at + 4:at + 8], b[at + 8:at + 8 + n]
        assert zlib.crc32(kind + x) == struct.unpack('>I', b[at + 8 + n:at + 12 + n])[0]
        if kind == b'IHDR': assert x == pack('>II5B', W, H, 8, 6, 0, 0, 0), x
        if kind == b'IDAT': d += x
        at += 12 + n
    d = zlib.decompress(d); up = bytes(W * 4); out = b''
    for y in range(H):
        line = d[y * (W * 4 + 1):][:W * 4 + 1]; assert line[0] == 2
        up = bytes((a + b) % 256 for a, b in zip(line[1:], up)); out += up
    return out

def check(d):
    r = lambda n: open(d + '/' + n, 'rb').read(); u = 'unity assets/'
    assert pixels(r(u + 'pictures/hero_face.png')) == b''.join(PIC), 'picture'
    obj = [l.split() for l in r(u + 'models/house.obj').decode().splitlines()]
    get = lambda k: [tuple(map(float, l[1:])) for l in obj if l[0] == k]
    assert get('v') == [(-x, y, z) for x, y, z in POS] and get('vt') == UV, 'model'
    assert [tuple(l[1:]) for l in obj if l[0] == 'f'] == [tuple('%d/%d' % (n + 1, n + 1) for n in reversed(f)) for f in FACES], 'faces'
    assert r(u + 'sounds/boom.fsb') == SOUND and r(u + 'texts/story.txt') == TEXT
    assert r('res/icon.png') == b'\x89PNG\r\n\x1a\nnormal'

if __name__ == '__main__': {'make': make, 'many': many, 'check': check}[sys.argv[1]](*sys.argv[2:])
