#!/usr/bin/env python3
# a made-up unity game with a picture, a model, a sound and a text in it.  unity.py make out.apk version how  /  unity.py check folder
# how: loose (the way most games ship), split, plain / lz4 / lzma (a bundle), far (picture data in the file next to it)
# the rows are spelled out here and in src/assets.rs on purpose, so a typo in one gets caught
# apart: a bundle, but the sound and the picture data are next to it in the apk
import struct, sys, zipfile, zlib, lzma
from struct import pack

W, H = 20, 12
PIC = [bytes((x * 12, y * 20, (x * y) % 256, 255 if x > y else 90)) for y in range(H) for x in range(W)]  # top line first
POS = [(0, 0, 0), (1, 0, 0), (1, 2, 0), (0, 2, 0.5)]
UV = [(0, 0), (1, 0), (1, 1), (0, 1)]
FACES = [(0, 1, 2), (0, 2, 3)]
SOUND = b'FSB5' + bytes(range(60))  # nobody can open that one
BEEP = b'FSB5' + pack('<6I', 1, 1, 8, 0, 32, 2) + bytes(32) + pack('<Q', 8 << 1 | 6 << 34) + bytes(range(12)) + bytes(20)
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

def mesh(v, name=b'house', parts=((0, 6),)):
    six = pack('<6f', *range(6)); b = s(name) + i(len(parts))
    for at, n in parts: b += i(at * 2, n, 0) + (i(0) if v >= (2017, 3) else b'') + i(0, 4) + six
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

def sound(name=b'boom', at=5, len_=len(SOUND)): return s(name) + i(1, 2, 44100, 16) + pack('<f', 1.5) + pack('??2x', False, False) + i(0) + pack('???x', True, False, False) + s(b'game.resource') + pack('<QQ', at, len_) + i(1)

def to(id, file=0): return pack('<iq', file, id)  # points at another object
def thing(parts): return i(len(parts)) + b''.join(map(to, parts)) + i(0) + s(b'a house') + pack('<HB', 0, 1)
def has_mesh(owner, m): return to(owner) + m

def draws(v, owner, stuff, batch=(0, 0), skin=None, bone=0):
    b = to(owner) + bytes([1, 1, 1] + ([1] if v >= (2017, 2) else []) + ([0] if v >= (2021, 1) else []) + [1, 1, 1] + ([2] if v >= (2019, 3) else []) + ([0] if v >= (2020, 1) else [])); b += bytes(-len(b) % 4)
    if v >= (2018, 1): b += i(1)
    if v >= (2018, 3): b += i(0)
    b += pack('<HH8f', 65535, 65535, 1, 1, 0, 0, 1, 1, 0, 0) + i(len(stuff)) + b''.join(stuff) + pack('<HH', *batch) + to(0) * 3 + pack('<ihh', 0, 0, 0)
    if skin is None: return b + to(0) + (to(0) if v >= (2020, 1) else b'')
    return b + i(4) + pack('??2x', False, True) + skin + i(2) + to(bone) * 2 + i(1) + pack('<f', .5) + to(bone) + pack('<6f', *range(6)) + i(0)

def stuff(v, name, pics, colors):
    b = s(name) + to(0)
    b += i(1) + s(b'_NORMALMAP') + i(0) if v >= (2021, 2) else s(b'_NORMALMAP')
    b += i(4) + pack('??2x', False, False) + i(0xffffffff, 1) + s(b'RenderType') + s(b'Opaque') + i(0)
    b += i(len(pics)) + b''.join(s(n) + p + pack('<4f', *fit) for n, p, fit in pics)
    if v >= (2021, 1): b += i(0)
    b += i(1) + s(b'_Glossiness') + pack('<f', .5) + i(len(colors)) + b''.join(s(n) + pack('<4f', *c) for n, c in colors)
    return b + (i(0) if v >= (2020, 1) else b'')
NO = (1, 1, 0, 0)

def serialized(v, objects, tree, others=()):
    n = 17 if v < (2019, 1) else 21 if v < (2020, 1) else 22
    m = b'%d.%d.7f1\0' % v + i(13) + bytes([tree]) + i(len(objects))
    for kind, _ in objects:
        m += pack('<iBh', kind, 0, -1) + bytes(16)
        if tree: m += i(2, 5) + bytes(2 * (32 if n >= 19 else 24)) + b'Base\0' + (i(0) if n >= 21 else b'')
    m += i(len(objects)); head = 48 if n >= 22 else 20; body = b''
    for k, (_, b) in enumerate(objects):
        m += bytes(-(head + len(m)) % 4) + pack('<q', k + 1) + pack('<Q' if n >= 22 else '<I', len(body)) + i(len(b), k)
        body += b + bytes(-len(b) % 8)
    m += i(0, len(others)) + b''.join(b'\0' + bytes(20) + o + b'\0' for o in others) + (i(0) if n >= 20 else b'') + b'\0'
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
    v = tuple(map(int, version.split('.'))); bundled = how in ('plain', 'lz4', 'lzma', 'apart'); far = how == 'far' or bundled
    t, ress = texture(v, far)
    a = serialized(v, [(28, t), (43, mesh(v)), (83, sound()), (49, s(b'story') + s(TEXT)), (4, b'something else'),
        (1, thing([5, 7, 8])), (33, has_mesh(6, to(2))), (23, draws(v, 6, [to(9)])), (21, stuff(v, b'brick', [(b'_BumpMap', to(0), NO), (b'_MainTex', to(1), (2, 1, .5, 0))], [(b'_Color', (1, .5, .25, 1))])), (83, sound(b'beep', 5 + len(SOUND), len(BEEP)))], bundled)
    files = [('game.assets', a), ('game.resource', b'12345' + SOUND + BEEP)] + ([('game.assets.resS', ress)] if far else [])
    with zipfile.ZipFile(out, 'w', zipfile.ZIP_DEFLATED) as z:
        z.writestr('classes.dex', b'dex\n035\0' + bytes(100)); z.writestr('res/icon.png', b'\x89PNG\r\n\x1a\nnormal'); z.writestr('assets/readme.md', 'not an asset')
        if how == 'apart':
            z.writestr('assets/bin/Data/' + files[1][0], files[1][1]); z.writestr('assets/bin/Data/data.unity3d', bundle(v, files[:1], 'lz4')); z.writestr('assets/bin/Data/' + files[2][0], ress)
        elif bundled: z.writestr('assets/aa/stuff_%s.bundle' % how, bundle(v, files, how))
        elif how == 'split':
            for k in range(0, len(a), 700): z.writestr('assets/bin/Data/game.assets.split%d' % (k // 700), a[k:k + 700])
            for n, b in files[1:]: z.writestr('assets/bin/Data/' + n, b)
        else:
            for n, b in files: z.writestr('assets/bin/Data/' + n, b)

# models with something on them, in every way a game can say it
def dressed(out):
    v = (2021, 3); t, _ = texture(v, False); white = (1, 1, 1, 1)
    main = lambda p: [(b'_MainTex', p, NO)]
    a = [(1, thing([]))]; b = []; add = lambda l, kind, x: (l.append((kind, x)), len(l))[1]
    # everything it needs is in the other file. the picture there has the same number as an object in here
    pic = add(b, 28, t); other = add(b, 28, t.replace(b'face', b'side')); far = add(b, 21, stuff(v, b'far', main(to(other)), []))
    def put(name, looks, parts=((0, 6),), **k):
        m = add(a, 43, mesh(v, name, parts))
        for l in looks: o = add(a, 1, thing([])); add(a, 33, has_mesh(o, to(m))); add(a, 23, draws(v, o, l, **k))
        return m
    put(b'far', [[to(far, 1)]])
    red = add(a, 21, stuff(v, b'red', [], [(b'_Color', (1, 0, 0, 1))])); blue = add(a, 21, stuff(v, b'blue', [], [(b'_BaseColor', (0, 0, 1, 1)), (b'_Color', (0, 0, 1, 1))]))
    two = ((0, 3), (3, 3))
    put(b'two parts', [[to(red), to(blue)]], two)
    put(b'one without', [[to(0), to(blue)]], two)
    put(b'most', [[to(red)], [to(blue)], [to(blue)]])
    put(b'only the second part', [[to(red)]], two, batch=(1, 1))
    # not sure = nothing
    put(b'two pictures', [[to(add(a, 21, stuff(v, b'x', [(b'_BaseMap', to(pic, 1), NO), (b'_MainTex', to(other, 1), NO)], [(b'_Color', white), (b'_BaseColor', (0, 0, 0, 1))])))]])
    put(b'not there', [[to(77, 1)], [to(far, 2)], [to(pic, 1)]])
    m = add(a, 43, mesh(v, b'skin')); o = add(a, 1, thing([])); add(a, 137, draws(v, o, [to(red)], skin=to(m), bone=add(a, 4, b'where it is')))
    # the same name twice, and one that would break the .mtl
    put(b'names', [[to(add(a, 21, stuff(v, b'red', [], [(b'_Color', (0, 1, 0, 1))]))), to(red)]], two)
    put(b'line', [[to(add(a, 21, stuff(v, b'a\nmap_Kd b', [], [(b'_Color', white)])))]])
    broken = bytearray(t); broken[t.index(i(4, 1) + pack('????', True, False, False, True))] = 28
    put(b'no picture', [[to(add(a, 21, stuff(v, b'gone', main(to(add(a, 28, bytes(broken)))), [])))]])
    with zipfile.ZipFile(out, 'w') as z:
        z.writestr('classes.dex', b'dex\n035\0' + bytes(100))
        # nothing with a model in it first, but its picture has the same number as the one in the next bundle
        z.writestr('assets/1.bundle', bundle(v, [('x', serialized(v, [(28, t.replace(b'hero/face', b'hero/nope'))], True))], 'plain'))
        z.writestr('assets/2.bundle', bundle(v, [('x', serialized(v, [(28, t), (43, mesh(v, b'bundled')), (1, thing([])), (33, has_mesh(3, to(2))), (23, draws(v, 3, [to(6)])), (21, stuff(v, b'b', main(to(1)), []))], True))], 'plain'))
        z.writestr('assets/bin/Data/level0', serialized(v, a, False, [b'some/where/Shared.assets', b'not there']))
        z.writestr('assets/bin/Data/shared.assets', serialized(v, b, False))

def check_dressed(d):
    d += '/unity assets/models/'; import os
    def get(n):
        o = open(d + n + '.obj').read().splitlines(); lib = [l for l in o if l.startswith('mtllib')]
        if not lib: assert not any(l.startswith('usemtl') for l in o); return None
        assert lib == ['mtllib %s.mtl' % n] and o[0] == lib[0]
        return [l[7:] for l in o if l.startswith('usemtl')], open(d + n + '.mtl').read().splitlines()
    kd = lambda n, *c: ['newmtl ' + n, 'Kd %d %d %d' % c]
    want = {
        'far': (['far'], kd('far', 1, 1, 1) + ['map_Kd ../pictures/hero_side.png']), 'bundled': (['b'], kd('b', 1, 1, 1) + ['map_Kd ../pictures/hero_face.png']),
        'two parts': (['red', 'blue'], kd('red', 1, 0, 0) + kd('blue', 0, 0, 1)), 'one without': (['nothing', 'blue'], kd('blue', 0, 0, 1)), 'most': (['blue'], kd('blue', 0, 0, 1)),
        'only the second part': (['nothing', 'red'], kd('red', 1, 0, 0)), 'two pictures': None, 'not there': None, 'skin': (['red'], kd('red', 1, 0, 0)),
        'line': (['a_map_Kd b'], kd('a_map_Kd b', 1, 1, 1)), 'no picture': (['gone'], kd('gone', 1, 1, 1) + ["# there's a picture on this, but it isn't saved"]),
    }
    for n, w in want.items(): assert get(n) == w, (n, get(n), w)
    (one, two), m = get('names'); assert {one, two} == {'red', 'red (2)'} and m == kd(one, 0, 1, 0) + kd(two, 1, 0, 0), m
    assert sorted(x[:-4] for x in os.listdir(d) if x.endswith('.obj')) == sorted([*want, 'names'])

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

# what every game has because unity (or android) put it there, and things next to it that only look like it
def common(out):
    v = (6000, 2); t, _ = texture(v, False); use = i(0, 0, 0) + i(6, 1); size = i(W, H, len(PIC) * 4); rgba = i(4, 1) + pack('????', True, False, False, True)
    assert t.count(use) == t.count(size) == t.count(rgba) == 1
    def pic(name, tag=0, w=W, h=H): return 28, s(name) + t[len(s(b'hero/face')):].replace(use, i(0, 0, 0) + i(tag, 1)).replace(size, i(w, h, w * h * 4)).replace(s(b''.join(b''.join(PIC[y * W:y * W + W]) for y in reversed(range(H)))), s(bytes(range(256)) * (w * h // 64) + bytes(w * h * 4 % 256)))
    own = [(28, t), pic(b'Lightmap-0_comp_light', 2), pic(b'Lightmap-0_comp_dir'), pic(b'cave_final', 8), pic(b'cave_dir'), pic(b'cave_shadowmask'), pic(b'wrong_way_dir'), pic(b'cave_dir', 0, 16, 16), pic(b'bumps', 4), pic(b'button', 6),
        pic(b'UISprite', 6, 32, 32), pic(b'Background', 6), pic(b'EmojiOne'), (49, s(b'LineBreaking Leading Characters') + s(b'x')), (49, s(b'story') + s(TEXT)), (43, mesh(v, b'Cube'))]
    with zipfile.ZipFile(out, 'w') as z:
        z.writestr('classes.dex', b'dex\n035\0' + bytes(100))
        for n in ('drawable-hdpi/abc_btn_radio.png', 'drawable-hdpi/icon.png', 'raw/abc_song.ogg'): z.writestr('res/' + n, b'OggS normal' if 'ogg' in n else b'\x89PNG\r\n\x1a\nnormal')
        z.writestr('assets/bin/Data/unity default resources', serialized(v, [pic(b'button'), (43, mesh(v, b'Sphere')), (28, t[:-3])], False))
        z.writestr('assets/bin/Data/Resources/unity_builtin_extra', serialized(v, [pic(b'Knob')], False))
        z.writestr('assets/bin/Data/level0', serialized(v, own, False, [b'unity default resources']))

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
    assert [' '.join(l) for l in obj if l[0] in ('mtllib', 'usemtl')] == ['mtllib house.mtl', 'usemtl brick']
    assert r(u + 'models/house.mtl') == b'newmtl brick\nKd 1 0.5 0.25\nmap_Kd -s 2 1 1 -o 0.5 0 0 ../pictures/hero_face.png\n'
    assert r(u + 'sounds/beep.wav') == b'RIFF' + i(48) + b'WAVEfmt ' + i(16) + pack('<HHIIHH', 1, 1, 44100, 88200, 2, 16) + b'data' + i(12) + bytes(range(12))
    assert r(u + 'sounds/boom.fsb') == SOUND and r(u + 'texts/story.txt') == TEXT
    assert r('res/icon.png') == b'\x89PNG\r\n\x1a\nnormal'

if __name__ == '__main__': {'make': make, 'many': many, 'dressed': dressed, 'common': common, 'check': check, 'check_dressed': check_dressed}[sys.argv[1]](*sys.argv[2:])
