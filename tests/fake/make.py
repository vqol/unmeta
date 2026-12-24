"""re-packs a clean metadata file with loader.c's scheme. usage: make.py clean.dat outdir [nover] [box] [nested] [behind=n] [plain]
nover = leave the version out of the header too. box = the loader gets the file from read_file in another lib.
nested = every section goes to its own buffer, and then some strings get copied out of theirs.
behind=n = the header starts 4 bytes into the file, and after it come n bytes of something else before the first section.
plain = the header still says where everything was before that, and has a size in it that's wrong by one row"""
import random,struct,subprocess,sys,os
clean=open(sys.argv[1],'rb').read(); out=sys.argv[2]; os.makedirs(out,exist_ok=True); here=os.path.dirname(os.path.abspath(__file__))
R=random.Random(7); first=struct.unpack_from('<I',clean,8)[0]
ver=clean[4]; C=ver>=38; step=12 if C else 8   # v38+ has a row count per section too
S=[struct.unpack_from('<II',clean,8+step*i) for i in range((first-8)//step)]; end=max(o+z for o,z in S)
behind=next((int(a[7:]) for a in sys.argv if a.startswith('behind=')),None); own=max(0x1c0,first+0x80*C)
HDR=own+(behind or 0); pad=HDR-first; body=bytearray(HDR)+bytearray(clean[first:end])+bytes(R.randrange(256) for _ in range(777*4))
words=own//4; order=list(range(2,words-(behind is not None))); R.shuffle(order); h=[R.randrange(1<<32) for _ in range(words)]; pos={}
for i,(o,z) in enumerate(S):
    a,b=order[2*i],order[2*i+1]; h[a]=o if 'plain' in sys.argv else (o+pad)^0x5A5A; h[b]=z; pos[i]=(a*4,b*4)
for w in order[2*len(S):2*len(S)+10]: h[w]=R.choice(S)[1]+4*R.randrange(1,30)   # decoy sizes in unused slots
if 'plain' in sys.argv: h[order[2*len(S)]]=S[0][1]-(8 if ver<35 else 4)
if C:
    for i in range(len(S)): h[order[2*len(S)+10+i]]=struct.unpack_from('<I',clean,16+12*i)[0]
    if 'nover' not in sys.argv: h[1]=ver
enc=[i for i in (0,1,2,5,10,11,19,20,24)]
rl=lambda v,r:((v<<r)|(v>>(8-r)))&255
def crypt(off,n):
    st=n^0xDEADBEEF
    for i in range(n):
        st^=(st<<13)&0xffffffff; st^=st>>17; st^=(st<<5)&0xffffffff
        body[off+i]=(rl(body[off+i]^(st&255),5)+i)&255
for i in enc: crypt(S[i][0]+pad,S[i][1])
hb=bytearray(struct.pack('<%dI'%words,*h)); s=0xC0FFEE11
if behind is not None: hb=hb[4:]+bytes(4)
for i in range(own): s=(s*1664525+1013904223)&0xffffffff; hb[i]=rl(hb[i]^(s>>24),3)
if behind is not None: hb=bytes([1,2,3,4])+hb[:-4]+bytes(R.randrange(256) for _ in range(behind))
body[:HDR]=hb; open(out+'/global-metadata.dat','wb').write(body)
name=b'global-metadata.dat\0'
D=['-DBOX']*('box' in sys.argv)+['-DNESTED=%d'%enc.index(2)]*('nested' in sys.argv)+['-DBEHIND']*(behind is not None)+['-DPLAIN=%d'%pad]*('plain' in sys.argv)+[f'-DHDR={own}','-DENC_NAME='+','.join(str(c^((0x91+i*7)&255)) for i,c in enumerate(name)),'-DSLOTS='+','.join('{%d,%d}'%pos[i] for i in enc)]
open(out+'/libc_stub.c','w').write('void*malloc(unsigned long n){return 0;}void*memcpy(void*a,const void*b,unsigned long n){return 0;}int open(const char*a,int b,...){return 0;}')
cc=['clang','--target=aarch64-linux-android24','-fuse-ld=lld','-shared','-nostdlib','-fPIC','-fno-builtin','-funwind-tables']
subprocess.check_call(cc+['-o',out+'/libc.so',out+'/libc_stub.c'])
for lvl in ('-O2','-Os','-O0'):
    subprocess.check_call(cc+[lvl,'-Wl,--eh-frame-hdr',*D,'-o',f'{out}/lib{lvl[1:]}.so',here+'/loader.c',out+'/libc.so'])
# the answer key
want=bytearray(HDR)+clean[first:end]+body[HDR+end-first:]; struct.pack_into('<II',want,0,0xFAB11BAF,struct.unpack_from('<I',clean,4)[0])
for i,(o,z) in enumerate(S):
    struct.pack_into('<II',want,8+step*i,o+pad,z)
    if C: want[16+12*i:20+12*i]=clean[16+12*i:20+12*i]
open(out+'/want.dat','wb').write(want)
