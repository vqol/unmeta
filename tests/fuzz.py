"""breaks loaders, metadata and apks at random. unmeta has to give back the exact right file or an error, never a crash,
a hang or a wrong file. usage: fuzz.py path/to/unmeta workdir [seconds] [first seed]
anything bad stays in workdir/bad. use a debug build, those catch number overflows too"""
import os,random,shutil,struct,subprocess,sys,time
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
BIN,W=sys.argv[1:3]; SECS=int((sys.argv[3:4] or [60])[0]); SEED=int((sys.argv[4:5] or [0])[0])
here=os.path.dirname(os.path.abspath(__file__)); os.makedirs(W+'/bad',exist_ok=True)
py=lambda *a:subprocess.run([sys.executable,*a],check=True)
read=lambda p:open(p,'rb').read()
src={}
for v in '24.4 27 31 35 38 39 104 105 106 108'.split():
    d=f'{W}/{v}'; py(here+'/fake/clean.py',f'{W}/{v}.dat',v); py(here+'/fake/make.py',f'{W}/{v}.dat',d)
    clean=read(f'{W}/{v}.dat'); so=d+'/in_place.so'
    # this one only xors the whole file, so we can break what's under the encryption and still know the right answer
    subprocess.run([*'clang --target=aarch64-linux-android24 -fuse-ld=lld -shared -nostdlib -fPIC -ffreestanding -fno-builtin -funwind-tables -w -O2 -Wl,--eh-frame-hdr'.split(),
        f'-DSIZE={len(clean)}','-o',so,here+'/loaders/in_place.c',d+'/libc.so'],check=True)
    apks=[]
    for kind in ('normal','stored','split','fake_method'):
        py(here+'/fake/apk.py',d+'/libO2.so',d+'/global-metadata.dat',f'{d}/{kind}.apk',kind); apks.append(read(f'{d}/{kind}.apk'))
    src[v]=dict(clean=clean,so=so,apks=apks,lib=read(d+'/libO2.so'),dat=d+'/global-metadata.dat',want=read(d+'/want.dat'))
junk=lambda r:r.choice([0,1,127,255,r.randrange(256)])
def go(i):
    r=random.Random(i); s=src[r.choice(list(src))]; what=r.choice(['under','lib','apk']); p=f'{W}/run{i}'; out=p+'.dat'; os.makedirs(p)
    want=s['want']
    if what=='under':
        b=bytearray(s['clean']); first=struct.unpack_from('<I',b,8)[0]; w=list(struct.unpack_from(f'<{first//4-2}I',b,8)); r.shuffle(w)
        if r.random()<.5:
            for _ in range(r.choice([1,1,3])): w[r.randrange(len(w))]=r.choice([0,1,2**32-1,len(b)-1,r.randrange(len(b)),r.choice(w)])
        if r.random()<.5:
            for _ in range(r.choice([1,4,30])): b[r.randrange(first,len(b))]=junk(r)
        want=bytes(b); b[:4]=b'UUUU'; struct.pack_into(f'<{len(w)}I',b,8,*w)
        open(p+'/m.dat','wb').write(bytes(x^((k*7+3+(k>>8))&255) for k,x in enumerate(b))); args=[s['so'],p+'/m.dat']
    elif what=='lib':
        b=bytearray(s['lib'])
        if r.random()<.5:   # one number in there set to something stupid
            struct.pack_into('<Q',b,8*r.randrange(4,len(b)//8),r.choice([2**64-1,2**63,2**31-1,2**32-1,r.randrange(2**64),r.randrange(len(b))]))
        else:
            for _ in range(r.choice([1,3,10])): b[r.randrange(6,len(b))]=junk(r)
        want=None   # a broken loader can decrypt something else that still adds up, so only look for crashes
        open(p+'/g.so','wb').write(b); args=[p+'/g.so',s['dat']]
        if r.random()<.5:   # and another broken one it could need
            x=bytearray(s['lib'])
            for _ in range(r.choice([0,3,40])): x[r.choice([r.randrange(6,len(x)),r.randrange(6,1500)])]=junk(r)
            open(p+'/libhelp.so','wb').write(x); args.append(p+'/libhelp.so')
    else:
        b=bytearray(r.choice(s['apks'])); end=b.rfind(b'PK\5\6'); at=struct.unpack_from('<I',b,end+16)[0]
        for _ in range(r.choice([1,1,3,10])): b[r.choice([r.randrange(len(b)),r.randrange(at,len(b)),r.randrange(end,len(b))])]=junk(r)
        if r.random()<.1: b=b[:r.randrange(len(b))]
        open(p+'/g.apk','wb').write(b); args=[p+'/g.apk']
    try: c=subprocess.run([BIN,*args,out],capture_output=True,timeout=300).returncode
    except subprocess.TimeoutExpired: c='hang'
    wrote=os.path.exists(out)
    if c==0: res='exact' if want in (None,read(out)) else 'WRONG FILE'
    elif c==1: res='refused' if not wrote else 'WROTE ANYWAY'
    else: res=f'CRASH {c}' if c!='hang' else 'HANG'
    if wrote: os.remove(out)
    ok=res in ('exact','refused')
    if ok: shutil.rmtree(p)
    else: shutil.move(p,f'{W}/bad/{i}')
    return what,res,i
stop=time.time()+SECS; seen=Counter(); bad=[]; i=SEED
with ThreadPoolExecutor(os.cpu_count()) as pool:
    while time.time()<stop:
        for what,res,n in pool.map(go,range(i,i+64)):
            seen[what,res]+=1
            if res not in ('exact','refused'): bad.append((n,what,res))
        i+=64
for k,n in sorted(seen.items()): print(n,*k)
for b in bad[:20]: print('BAD',*b)
sys.exit(bool(bad))
