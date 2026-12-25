"""writes a small made-up metadata file that passes every check. usage: clean.py out.dat [version] [changes.json]
no game data in here, so it's safe to commit and to run in ci.
rows are spelled out here on purpose instead of sharing tables with src/schema.rs, so a typo in one shows up"""
import json, struct, sys
ver = sys.argv[2] if len(sys.argv) > 2 else '31'
V = float(ver); FILE = int(V)
O = json.load(open(sys.argv[3])) if len(sys.argv) > 3 else {}   # other names and types for some of it, see game.py
def get(what, i, d): return O.get(what, {}).get(str(i), d)
NT, NM, NF, NP, NE, NPR = 60, 240, 300, 330, 7, 31        # types methods fields params events properties
NA, NGP, NGC, NNT, NI, NV, NIO = 3, 9, 6, 11, 13, 53, 17  # assemblies, generics, nested, interfaces, vtable, offsets
NX, NREF, NFR, NFD, NPD, NFM = 19, 4, 5, 15, 12, 8

def size(n, since): return 4 if V < since else 1 if n <= 255 else 2 if n <= 65535 else 4
TY = 4 if V < 38 else 2   # index sizes from here down
TD, GC, PA = size(NT, 38), size(NGC, 38), size(NP, 39)
EV, IF, NE_, PR = size(NE, 104), size(NIO, 104), size(NNT, 104), size(NPR, 104)
ME, GP, FI, DV = size(NM, 105), size(NGP, 106), size(NF, 106), size(124, 106)

def row(*cols):  # (value, bytes[, does this version have it])
    return b''.join((c[0] & ((1 << 8 * c[1]) - 1)).to_bytes(c[1], 'little') for c in cols if len(c) < 3 or c[2])
def rows(n, f): return b''.join(row(*f(i)) for i in range(n))
strings, at = bytearray(b'\0'), {}
def s(x):
    x = get('names', x, x)
    if x not in at:
        at[x] = len(strings); strings.extend(x.encode() + b'\0')
    return at[x], 4
def share(total, parts):  # split total rows over parts owners -> (start, count)
    out, pos = [], 0
    for i in range(parts):
        n = total // parts + (i < total % parts); out.append((pos if n else 0, n)); pos += n
    return out
attr, rgctx = (-1, 4, V <= 24.0), [(-1, 4, V <= 24.1), (0, 4, V <= 24.1)]

S = {}
lits, litdata, lit = [get('text', i, f'literal number {i} ' * (i % 4 + 1)) for i in range(37)], b'', b''
for x in lits:
    lit += row((len(x), 4, V <= 31), (len(litdata), 4)); litdata += x.encode()
if V >= 35: lit += row((len(litdata), 4))   # one extra to mark the end
S['lit'] = lit
S['litdata'] = litdata if V >= 38 else litdata + b'\0' * (-len(litdata) % 4)
S['strings'] = None
ev = O.get('events', {})   # name, type, and which of its class's methods
S['events'] = rows(NE, lambda i: [s(ev.get(str(i), [f'Event{i}'])[0]), *((x, ME if k else TY) for k, x in enumerate(ev.get(str(i), [0, 1, 0, 0])[1:])), (-1, ME), attr, (0x14000001 + i, 4)])
S['props'] = rows(NPR, lambda i: [s(f'Prop{i}'), (get('getters', i, 0), ME), (get('setters', i, -1), ME), (0, 4), attr, (0x17000001 + i, 4)])
own = {k: share(n, NT) for k, n in dict(f=NF, m=NM, e=NE, p=NPR, n=NNT, i=NI, v=NV, o=NIO).items()}
if ev: own['e'] = [(0, NE - 1) if i == 0 else (NE - 1, int(i == int(O['event_in']))) for i in range(NT)]
if 'props' in O: own['p'] = [(sum(O['props'].get(str(k), 0) for k in range(i)), O['props'].get(str(i), 0)) for i in range(NT)]
powner, mowner = share(NP, NM), [i for i, (_, n) in enumerate(own['m']) for _ in range(n)]
gmethod = {4: 2, 5: 3, 100: 4, 101: 5}   # methods 0-7 are on the two generic types
S['methods'] = rows(NM, lambda i: [s(f'Method{i}'), (mowner[i], TD), (get('returns', i, i % 72), TY),   # types 60+ are the odd ones, see link.py
    (0x08000000, 4, V >= 31), (powner[i][0], PA), attr, (gmethod.get(i, -1), GC),
    *[(-1, 4, V <= 24.1)] * 3, *rgctx, (0x06000001 + i, 4), (get('flags', i, 6), 2), (0, 2), (get('places', i, 0xffff), 2), (get('takes', i, powner[i][1]), 2)])
S['pdefault'] = rows(NPD, lambda i: [(i * 3, PA), (1, TY), (i * 4, DV)])
S['fdefault'] = rows(NFD, lambda i: [(i * 5, FI), (1, TY), (48 + i * 4, DV)]) + (row((-1, FI), (-1, TY), (116, DV)) if FILE == 106 else b'')
S['defaults'] = rows(29, lambda i: [(0x9E3779B9 * (i + 1), 4)])
S['marshal'] = rows(NFM, lambda i: [(i * 7, FI), (1, TY), (4, 4)])
S['params'] = rows(NP, lambda i: [s(f'param{i}'), (0x08000001 + i, 4), attr, (get('params', i, 1), TY)])
S['fields'] = rows(NF, lambda i: [s(f'field{i}'), (get('fields', i, 1), TY), attr, (0x04000001 + i, 4)])
S['gparams'] = b''.join(row((c, GC), s('T'), (0, 2), (0, 2), (k, 2), (0, 2)) for c, (_, n) in enumerate(share(NGP, NGC)) for k in range(n))
S['constraints'] = rows(3, lambda i: [(i, TY)])
S['containers'] = rows(NGC, lambda i: [(i, 4), (share(NGP, NGC)[i][1], 2 if V >= 106 else 4), (0, 1 if V >= 106 else 4), (share(NGP, NGC)[i][0], GP)])
S['nested'] = rows(NNT, lambda i: [(40 + i, 4)])
S['ifaces'] = rows(NI, lambda i: [(i + 1, TY)])
S['vtable'] = rows(NV, lambda i: [(0x60000001 + i * 2, 4)])
S['ioffsets'] = rows(NIO, lambda i: [(i + 1, TY), (i, 4)])
S['types'] = rows(NT, lambda i: [s(f'Type{i}'), s(get('spaces', i, 'Fake.Space')), attr, (i, TY), (i, 4, V <= 24.4), (-1, TY), (get('parents', i, 0), TY), (-1, 4, V <= 31), *rgctx, (i if i < 2 else -1, GC),
    (get('classes', i, 1), 4), *[(own[k][i][0], w) for k, w in zip('fmepnivo', (FI, ME, EV, PR, NE_, IF, 4, IF))], *[(own[k][i][1], 2) for k in 'mpfenvio'],
    (get('bits', i, 0), 4), (0x02000001 + i, 4)])
if V <= 24.1: S['rgctx'] = b''
if V >= 104: S['inline'] = b''
attrs = [0x06000001 + i for i in range(23)]
ts, xs, rs, ar, cc = share(NT, NA), share(NX, NA), share(NREF, NA), share(len(attrs), NA), share(5, NA)
S['images'] = rows(NA, lambda i: [s(f'Assembly{i}.dll'), (i, 4), (ts[i][0], TD), (ts[i][1], 4), (xs[i][0], TD), (xs[i][1], 4), (-1, ME), (1, 4),
    (ar[i][0], 4, V >= 24.1), (ar[i][1], 4, V >= 24.1), (0, 4, V >= 108), (i * 2, 4, V >= 108), (2, 4, V >= 108), (cc[i][0], TD, V >= 108), (cc[i][1], 4, V >= 108)])
S['assemblies'] = rows(NA, lambda i: [(i, 4), (0x20000001, 4, V >= 24.1), (1, 4, V >= 38), attr, (rs[i][0], 4), (rs[i][1], 4), s(f'Assembly{i}.dll'),
    (0, 4), (-1, 4, V <= 24.2), (0, 4), (0, 4), (0, 4), (0, 4), (1, 4), (0, 4), (0, 4), (0, 4), (0, 8)])
if FILE == 24:
    use = O.get('usages') or [0x20000001 + i for i in range(24)]   # which global gets what: kind << 29 | number
    n = max(8, -(-len(use) // 3))
    S['ulists'] = rows(n, lambda i: [(i * 3, 4), (3, 4)])
    S['upairs'] = rows(n * 3, lambda i: [(i % len(use), 4), (use[i % len(use)], 4)])
S['frefs'] = rows(NFR, lambda i: [(i, TY), (0, FI)])
S['refs'] = b''.join(row((x, 4)) for x in (0, 1, 0, 2))
if V < 29:
    S['attrs'] = rows(len(attrs), lambda i: [(attrs[i], 4, V >= 24.1), (i * 2, 4), (2, 4)])
    S['attrtypes'] = rows(len(attrs) * 2, lambda i: [(i % 9, 4)])
else:
    S['attrs'] = b'\1\0\0\0' * 41 if V < 38 else b'\1\0\0\0' * 40 + b'\1\0'
    S['attrranges'] = rows(len(attrs) + 1, lambda i: [((attrs + [0])[i], 4), (i * 7 if i < len(attrs) else len(S['attrs']) if V < 38 else 162, 4)])
S['calltypes'] = rows(14, lambda i: [(i, TY)])
S['callranges'] = rows(7, lambda i: [(i * 2, 4), (2, 4)])
S['wintypes'] = b''
if V >= 27: S['winstrings'] = b''
S['exports'] = rows(NX, lambda i: [(i, 4)])
if V >= 108:
    # generic methods: inst indexes 2 bytes, pointer table 2, invoker 1, adjustor 1
    S['ongeneric'] = rows(12, lambda i: [(i % 8, ME), (i, 2)])
    S['ontype'] = rows(9, lambda i: [(100 + i % 2, ME), (i + 2, 2)])
    S['specs'] = rows(4, lambda i: [(4 + i % 2, ME), (i, 2), (i + 1, 2)])
    S['functions'] = rows(21, lambda i: [(i, 1), (i * 2, 2), (i % 5, 1)])
    S['adjusted'] = rows(3, lambda i: [(i + 21, 1), (i * 2, 2), (i % 5, 1), (i, 1)])
    S['invokers'] = rows(NM, lambda i: [(i % 5, 1)])
    S['rgctxranges'] = rows(6, lambda i: [(0x02000001 + i, 4), (i * 3, 4), (3, 4)])
    S['rgctxvalues'] = rows(18, lambda i: [(i % 3 + 1, 1), (i, 4)])
    S['cctors'] = rows(5, lambda i: [(i, TD)])
S['strings'] = bytes(strings) if V >= 38 else bytes(strings) + b'\0' * (-len(strings) % 4)

W = dict(lit=8 if V <= 31 else 4, litdata=1, strings=1, defaults=1, attrs=1, winstrings=1, events=4 + TY + 3 * ME + 4, props=4 + 2 * ME + 8,
    methods=20 + TD + TY + PA + GC, pdefault=PA + TY + DV, fdefault=FI + TY + DV, marshal=FI + TY + 4, params=8 + TY, fields=8 + TY, gparams=GC + 12,
    constraints=TY, containers=(7 if V >= 106 else 12) + GP, nested=4, ifaces=TY, vtable=4, ioffsets=TY + 4, assemblies=68, frefs=TY + FI, refs=4,
    attrranges=8, calltypes=TY, callranges=8, exports=4, ongeneric=ME + 2, ontype=ME + 2, specs=ME + 4, functions=4, adjusted=5, invokers=1,
    rgctxranges=12, rgctxvalues=5, cctors=TD)
W.update(types=len(S['types']) // NT, images=len(S['images']) // NA)   # only used when the header has counts
counts = dict(litdata=len(lits), strings=len(at) + 1, attrs=162)   # these count something else than bytes. +1 for the empty string
hsize = 8 + len(S) * (12 if V >= 38 else 8)
hdr, body = struct.pack('<II', 0xFAB11BAF, FILE), b''
for name, x in S.items():
    hdr += struct.pack('<II', hsize + len(body), len(x))
    if V >= 38: assert len(x) % W.get(name, 1) == 0, name; hdr += struct.pack('<I', counts.get(name, len(x) // W.get(name, 1)))
    pad = -len(x) % 4
    if name == 'attrs' and pad: x += b'\0' * pad; hdr = hdr[:-8] + struct.pack('<II', len(x), 162); pad = 0   # its size includes the padding
    body += x + b'\0' * pad
open(sys.argv[1], 'wb').write(hdr + body)
