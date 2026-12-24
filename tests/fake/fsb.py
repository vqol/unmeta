#!/usr/bin/env python3
# unity's sounds the way fmod packs them, and what has to come out.  fsb.py folder
# the .ogg files in sound/ are a made-up tone out of the normal vorbis encoder. everything about the format is spelled out here a second time
import os, struct, sys, zlib
from struct import pack
out = sys.argv[1]; os.makedirs(out, exist_ok=True)
RATES = {8000: 1, 11000: 2, 11025: 3, 16000: 4, 22050: 5, 24000: 6, 32000: 7, 44100: 8, 48000: 9, 96000: 10}
WAYS = {1: 0, 2: 1, 6: 2, 8: 3}

def fsb(mode, rate, channels, samples, data, more=(), version=1):
    head = b''
    for k, (kind, b) in enumerate(more): head += pack('<I', (k + 1 < len(more)) | len(b) << 1 | kind << 25) + b
    head = pack('<Q', bool(more) | RATES[rate] << 1 | WAYS[channels] << 5 | samples << 34) + head
    # the real ones have no names, and zeros til the sound starts at a round number
    data += bytes(-len(data) % 32); names = b'' if version else pack('<I', 4) + b'tone\0' + bytes(7)
    if version: head += bytes(-(0x3c + len(head)) % 32)
    return b'FSB5' + pack('<6I', version, 1, len(head), len(names), len(data), mode) + bytes(36 if version == 0 else 32) + head + names + data

def packets(b):
    all, now, at, end = [], b'', 0, 0
    while at < len(b):
        assert b[at:at + 4] == b'OggS'; end, = struct.unpack_from('<q', b, at + 6); n = b[at + 26]; p = at + 27 + n
        for x in b[at + 27:p]:
            now += b[p:p + x]; p += x
            if x < 255: all.append(now); now = b''
        at = p
    return all, end

TABLE = []
for n in range(256):
    n <<= 24
    for _ in range(8): n = (n << 1 ^ (0x104c11db7 if n >> 31 else 0)) & 0xffffffff
    TABLE.append(n)
def page(number, kind, end, all):
    lens = b''.join(b'\xff' * (len(p) // 255) + bytes([len(p) % 255]) for p in all); assert len(lens) < 256
    b = b'OggS' + pack('<BBqIII', 0, kind, end, 1, number, 0) + bytes([len(lens)]) + lens + b''.join(all); c = 0
    for x in b: c = (c << 8 ^ TABLE[c >> 24 ^ x]) & 0xffffffff
    return b[:22] + pack('<I', c) + b[26:]

# the sounds as they were -> without their first three packets, and back again
def vorbis(name, rate, channels):
    (a, _, setup, *sound), samples = packets(open(os.path.dirname(os.path.abspath(__file__)) + f'/sound/{name}.ogg', 'rb').read())
    assert a == b'\1vorbis' + pack('<IBIIIIBB', 0, channels, rate, *struct.unpack_from('<3I', a, 16), 0xb8, 1)
    data = b''.join(pack('<H', len(p)) + p for p in sound)
    packed = lambda n=samples, d=data, c=zlib.crc32(setup), **k: fsb(15, rate, channels, n, d, [(3, bytes(8)), (11, pack('<I', c) + bytes(16))], **k)
    open(f'{out}/{name}.fsb', 'wb').write(packed()); open(f'{out}/{name}-old.fsb', 'wb').write(packed(version=0))
    # long blocks say so in their second bit, and a block only makes sound together with the one before it
    size = [2048 if p[0] & 2 else 256 for p in sound]; at = [0]
    for x, y in zip(size, size[1:]): at.append(at[-1] + x // 4 + y // 4)
    pages = [page(0, 2, 0, [b'\1vorbis' + pack('<IBIIIIBB', 0, channels, rate, 0, 0, 0, 0xb8, 1)]), page(1, 0, 0, [b'\3vorbis' + pack('<I', 6) + b'unmeta' + bytes(4) + b'\1', setup])]
    now, room = [], 0
    for k, p in enumerate(sound):
        if room + len(p) // 255 + 1 > 255: pages.append(page(len(pages), 0, at[k - 1], now)); now, room = [], 0
        now.append(p); room += len(p) // 255 + 1
    pages.append(page(len(pages), 4, samples, now)); assert len(pages) > 2
    want = b''.join(pages); assert packets(want)[0][2:] == [setup, *sound]
    for n in (name, name + '-old'): open(f'{out}/{n}.ogg', 'wb').write(want)
    if name == 'tone':
        bad = {'other-settings': packed(c=1), 'too-long': packed(samples + 3000), 'too-short': packed(samples - 3000), 'cut': packed()[:-200], 'not-sound': packed(d=data[:2] + b'\1' + data[3:]), 'rest': packed(d=data + b'\0\0' + b'x' * 90)}
        for n, b in bad.items(): open(f'{out}/bad-{n}.fsb', 'wb').write(b)
vorbis('tone', 44100, 2); vorbis('mono', 48000, 1)

def wav(kind, rate, channels, bits, data):
    size = channels * bits // 8
    return b'RIFF' + pack('<I', 36 + len(data) + len(data) % 2) + b'WAVEfmt ' + pack('<IHHIIHHI', 16, kind, channels, rate, rate * size, size, bits, 0)[:-4] + b'data' + pack('<I', len(data)) + data + bytes(len(data) % 2)
def put(name, *a): open(f'{out}/{name}.fsb', 'wb').write(fsb(*a[:5])); open(f'{out}/{name}.wav', 'wb').write(a[5])
raw = bytes(k * 7 % 256 for k in range(5 * 4 * 2))
put('pcm8', 1, 8000, 1, 5, raw[:5], wav(1, 8000, 1, 8, raw[:5]))
put('pcm16', 2, 22050, 2, 7, raw[:28], wav(1, 22050, 2, 16, raw[:28]))
put('float', 5, 48000, 2, 5, raw, wav(3, 48000, 2, 32, raw))
open(f'{out}/bad-pcm.fsb', 'wb').write(fsb(2, 44100, 2, 700, raw)); open(f'{out}/bad-kind.fsb', 'wb').write(fsb(10, 44100, 2, 5, raw))

# ima adpcm: blocks of 36 bytes for each side. the first sample as it is, 63 more that only say how far away they are, 4 bits never used
STEPS = [7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66, 73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449, 494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272, 2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493, 10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767]
def side(first, step, codes):
    all, now, at = [first], first, step
    for c in codes:
        far = STEPS[at] >> 3
        for bit, part in (1, STEPS[at] >> 2), (2, STEPS[at] >> 1), (4, STEPS[at]): far += part if c & bit else 0
        now = max(-32768, min(32767, now - far if c & 8 else now + far)); at = max(0, min(88, at + (-1, -1, -1, -1, 2, 4, 6, 8)[c & 7])); all.append(now)
    codes = [*codes, 0]
    return all, pack('<hBB', first, step, 0), [bytes(codes[k + j] | codes[k + j + 1] << 4 for j in range(0, 8, 2)) for k in range(0, 64, 8)]
def codes(seed): return [(seed * (k + 3) * (k + 7) >> 3) % 16 for k in range(63)]
a, b = [side(300, 20, codes(5)), side(-32000, 88, codes(9))], [side(32000, 60, codes(11))]
put('ima', 7, 22050, 1, 192, b''.join(h + b''.join(c) for _, h, c in a + b), wav(1, 22050, 1, 16, pack('<192h', *(x for s, *_ in a + b for x in s))))
both = lambda l, r: (l[1] + r[1] + b''.join(x + y for x, y in zip(l[2], r[2])), [x for p in zip(l[0], r[0]) for x in p])
one, two = both(a[0], a[1]), both(b[0], a[0])
put('ima2', 7, 44100, 2, 100, one[0] + two[0], wav(1, 44100, 2, 16, pack('<200h', *(one[1] + two[1])[:200])))
