"""writes a small made-up v31 metadata file that passes every check. usage: clean.py out.dat
no game data in here, so it's safe to commit and to run in ci"""
import struct, sys
P = struct.pack
NT, NM, NF, NP, NE, NPR = 60, 240, 180, 300, 7, 31        # types methods fields params events properties
NA, NGP, NGC, NNT, NI, NV, NIO = 3, 9, 6, 11, 13, 53, 17  # assemblies, generics, nested, interfaces, vtable, offsets
NX, NREF, NFR, NFD, NPD, NFM = 19, 4, 5, 15, 12, 8
strings, at = bytearray(b'\0'), {}
def s(x):
    if x not in at:
        at[x] = len(strings); strings.extend(x.encode() + b'\0')
    return at[x]
def share(total, parts):  # split total rows over parts owners -> (start, count)
    out, pos = [], 0
    for i in range(parts):
        n = total // parts + (i < total % parts); out.append((pos if n else 0, n)); pos += n
    return out
lits = [f'literal number {i} ' * (i % 4 + 1) for i in range(37)]
lit, litdata = b'', b''
for x in lits:
    lit += P('<II', len(x), len(litdata)); litdata += x.encode()
litdata += b'\0' * (-len(litdata) % 4)
own = {k: share(n, NT) for k, n in dict(f=NF, m=NM, e=NE, p=NPR, n=NNT, i=NI, v=NV, o=NIO).items()}
types = b''.join(P('<iiiiiiiI8i8HII', s(f'Type{i}'), s('Fake.Space'), i, -1, 0, -1, -1, 1,
    *[own[k][i][0] for k in 'fmepnivo'], own['m'][i][1], own['p'][i][1], own['f'][i][1], own['e'][i][1],
    own['n'][i][1], own['v'][i][1], own['i'][i][1], own['o'][i][1], 0, 0x02000001 + i) for i in range(NT))
powner, mowner = share(NP, NM), [i for i, (_, n) in enumerate(own['m']) for _ in range(n)]
methods = b''.join(P('<iiiIiiI4H', s(f'Method{i}'), mowner[i], 1, 0x08000000, powner[i][0], -1, 0x06000001 + i,
    6, 0, 0xffff, powner[i][1]) for i in range(NM))
img, asm = b'', b''
attrs = [0x06000001 + i for i in range(23)]
ts, xs, rs = share(NT, NA), share(NX, NA), share(NREF, NA); ar = share(len(attrs), NA)
for i in range(NA):
    n = s(f'Assembly{i}.dll')
    img += P('<iiiIiIiIiI', n, i, *ts[i], *xs[i], -1, 1, *ar[i])
    asm += P('<iIii', i, 0x20000001, *rs[i]) + P('<iiiIiI4i', n, 0, 0, 0, 0, 0, 1, 0, 0, 0) + bytes(8)
S = [lit, litdata, None,
    b''.join(P('<iiiiiI', s(f'Event{i}'), 1, 0, 0, -1, 0x14000001 + i) for i in range(NE)),
    b''.join(P('<iiiII', s(f'Prop{i}'), 0, -1, 0, 0x17000001 + i) for i in range(NPR)), methods,
    b''.join(P('<iii', i * 3, 1, i * 4) for i in range(NPD)), b''.join(P('<iii', i * 5, 1, 48 + i * 4) for i in range(NFD)),
    b''.join(P('<I', 0x9E3779B9 * (i + 1) & 0xffffffff) for i in range(29)), b''.join(P('<iii', i * 7, 1, 4) for i in range(NFM)),
    b''.join(P('<iIi', s(f'param{i}'), 0x08000001 + i, 1) for i in range(NP)),
    b''.join(P('<iiI', s(f'field{i}'), 1, 0x04000001 + i) for i in range(NF)),
    b''.join(P('<iihhHH', c, s('T'), 0, 0, k, 0) for c, (_, n) in enumerate(share(NGP, NGC)) for k in range(n)),
    b''.join(P('<i', i) for i in range(3)), b''.join(P('<iiii', i, n, 0, a) for i, (a, n) in enumerate(share(NGP, NGC))),
    b''.join(P('<i', 40 + i) for i in range(NNT)), b''.join(P('<i', i + 1) for i in range(NI)),
    b''.join(P('<I', 0x60000001 + i * 2) for i in range(NV)), b''.join(P('<ii', i + 1, i) for i in range(NIO)), types, img, asm,
    b''.join(P('<ii', i, 0) for i in range(NFR)), P('<4i', 0, 1, 0, 2), b'\1\0\0\0' * 41,
    b''.join(P('<II', t, i * 7) for i, t in enumerate(attrs + [0])).replace(P('<II', 0, 161), P('<II', 0, 164)),
    b''.join(P('<i', i) for i in range(14)), b''.join(P('<II', i * 2, 2) for i in range(7)), b'', b'',
    b''.join(P('<i', i) for i in range(NX))]
strings += b'\0' * (-len(strings) % 4); S[2] = bytes(strings)
hdr, body = P('<II', 0xFAB11BAF, 31), b''
for x in S:
    assert len(x) % 4 == 0
    hdr += P('<II', 256 + len(body), len(x)); body += x
open(sys.argv[1], 'wb').write(hdr + body)
