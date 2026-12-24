#!/usr/bin/env python3
# makes codebooks.lz, what src/sound.rs needs to turn unity's sounds back into .ogg.  codebooks.py folder-to-build-in codebooks.lz
# a vorbis sound starts with the settings of its encoder. fmod (the sound engine in unity) leaves those out and only keeps their checksum,
# so this runs the normal encoder with every setting and keeps what it says. fmod always takes blocks of 256 and 2048, also where the
# normal one doesn't. needs gcc, make and curl
import ctypes, lzma, os, subprocess, sys, zlib
from struct import pack

to, out = os.path.abspath(sys.argv[1]), sys.argv[2]
os.makedirs(to, exist_ok=True)
sh = lambda c: subprocess.run(c, shell=True, check=True, cwd=to, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
ogg, vorbis = 'libogg-1.3.5', 'libvorbis-1.3.7'
if not os.path.exists(to + '/made.so'):
    for kind, n in ('ogg', ogg), ('vorbis', vorbis): sh(f'curl -sSfL https://downloads.xiph.org/releases/{kind}/{n}.tar.gz | tar xz')
    sh(f'cd {ogg} && ./configure --prefix={to}/ogg --with-pic && make -j4 install')
    f = f'{to}/{vorbis}/lib/vorbisenc.c'; s = open(f).read()
    def put(at, more):
        global s
        assert s.count(at) == 1; s = s.replace(at, more)
    size = '  ci->blocksizes[0]=blockshort;\n'
    put(size, '  blockshort=how[0]; blocklong=how[1];\n' + size)
    floor = '  memcpy(f,in+x[is],sizeof(*f));'
    put(floor, '  int only[99]; if(how[2+!!ci->floors]>=0){ for(i=0;i<99;i++)only[i]=how[2+!!ci->floors]; x=only; }\n' + floor)
    put('static void vorbis_encode_floor_setup(', 'int how[4];\nstatic void vorbis_encode_floor_setup(')
    open(f, 'w').write(s)
    c = [x for x in os.listdir(f'{to}/{vorbis}/lib') if x.endswith('.c') and x not in ('psytune.c', 'tone.c', 'barkmel.c', 'vorbisfile.c')]
    sh(f'cd {vorbis}/lib && gcc -O2 -w -shared -fPIC -I../include -I. -I{to}/ogg/include {" ".join(c)} {to}/ogg/lib/libogg.a -lm -o {to}/made.so')

L = ctypes.CDLL(to + '/made.so')
class Packet(ctypes.Structure): _fields_ = [('at', ctypes.c_void_p), ('len', ctypes.c_long), ('more', ctypes.c_long * 4)]
def setup(rate, channels, quality):
    info, comment, state = (ctypes.create_string_buffer(4096) for _ in range(3)); a, b, c = Packet(), Packet(), Packet()
    L.vorbis_info_init(info)
    if L.vorbis_encode_init_vbr(info, ctypes.c_long(channels), ctypes.c_long(rate), ctypes.c_float(quality)): return b''
    L.vorbis_comment_init(comment); L.vorbis_analysis_init(state, info)
    L.vorbis_analysis_headerout(state, comment, *map(ctypes.byref, (a, b, c)))
    return ctypes.string_at(c.at, c.len)

found = {}
def every(rates, sizes, floors, qualities):
    (ctypes.c_int * 4).in_dll(L, 'how')[:] = [*sizes, *floors]
    for rate in rates:
        for channels in (1, 2, 6, 8):
            for q in qualities:
                # some settings don't exist and take the whole encoder down
                r, w = os.pipe()
                if not os.fork():
                    with open(w, 'wb') as f: f.write(setup(rate, channels, q / 100))
                    os._exit(0)
                os.close(w)
                with open(r, 'rb') as f: b = f.read()
                os.wait()
                if b: found[zlib.crc32(b)] = (1 if sizes[0] == sizes[1] else 2, b)
rough = range(-10, 101, 5)
for a in (0, 2, 4, 5): every((8000, 11000), (256, 256), (a, -1), rough)
for a in (0, 2, 4, 5):
    for b in (7, 8): every((16000, 22050, 24000), (256, 2048), (a, b), rough)
every((26000, 32000, 36000, 44100, 48000, 96000), (256, 2048), (-1, -1), range(-10, 101))
# how many kinds of blocks it has, how long it is, and the thing itself
b = b''.join(pack('<BH', n, len(b)) + b for _, (n, b) in sorted(found.items()))
b = lzma.compress(b, lzma.FORMAT_ALONE, preset=9 | lzma.PRESET_EXTREME)
open(out, 'wb').write(b)
print(len(found), 'settings,', len(b), 'bytes')
