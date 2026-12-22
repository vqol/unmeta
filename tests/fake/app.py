"""makes a fake app that isn't unity: a tiny .so with the key in it somewhere + files encrypted with that key.
usage: app.py kind outdir. writes outdir/app.apk and what should come out of it in outdir/want/"""
import gzip,hashlib,os,struct,subprocess,sys,zipfile
kind,D=sys.argv[1:]; here=os.path.dirname(os.path.abspath(__file__)); os.makedirs(D+'/want',exist_ok=True)
KEY=b'2f9a81c7-55d0-4b'; M=0xffffffff
def xxtea(b,key):
    v=list(struct.unpack(f'<{-(-len(b)//4)}I',b+bytes(-len(b)%4)))+[len(b)]; k=struct.unpack('<4I',key[:16].ljust(16,b'\0')); n=len(v); s=0; z=v[-1]
    for _ in range(6+52//n):
        s=s+0x9e3779b9&M; e=s>>2&3
        for p in range(n):
            y=v[(p+1)%n]; z=v[p]=v[p]+(((z>>5^y<<2)+(y>>3^z<<4)^(s^y)+(k[p&3^e]^z))&M)&M
    return struct.pack(f'<{n}I',*v)
def lib(*flags,src='app.c'):
    o=D+'/lib.so'
    subprocess.run([*'clang --target=aarch64-linux-android24 -fuse-ld=lld -shared -nostdlib -fPIC -ffreestanding -fno-builtin -funwind-tables -w -O2 -Wl,--eh-frame-hdr'.split(),*flags,'-o',o,f'{here}/{src}'],check=True)
    return open(o,'rb').read()
JS=[('assets/src/settings.jsc',b'window._CCSettings={platform:"android",debug:false};\n'),('assets/assets/main/index.jsc','let héros = 1;\n'.encode()*300+b'// the end')]
LUA=[('assets/src/main.lua',b'print("hello")\nlocal x = {1, 2, 3}\n'*9),('assets/src/a/b.luac',b'\x1bLJ\2\2\x05\1\2\3\4\5\0'),('assets/res/hero.png',b'\x89PNG\r\n\x1a\n'+os.urandom(64))]
files,want=[('classes.dex',b'dex\n035\0'*99),('assets/readme.txt',b'hi')],[]
if kind=='js':   # what cocos creator does: gzip, then xxtea
    files+=[(n,xxtea(gzip.compress(b),KEY)) for n,b in JS]; want=[(n[:-1],b) for n,b in JS]; so=('libcocos2djs.so',lib('-DKEY="%s"'%KEY.decode()))
elif kind=='js_not_squashed':
    files+=[(n,xxtea(b,KEY)) for n,b in JS]; want=[(n[:-1],b) for n,b in JS]; so=('libcocos2djs.so',lib('-DKEY="%s"'%KEY.decode()))
elif kind=='key_in_code':   # the compiler turned the key into a few mov instructions
    files+=[(n,xxtea(gzip.compress(b),b'k3y-0f-th3-g4m')) for n,b in JS]; want=[(n[:-1],b) for n,b in JS]; so=('libcocos2djs.so',lib('-DINLINE="k3y-0f-th3-g4m"'))
elif kind=='key_is_bytes':
    k=bytes((i*73+11)&255 for i in range(16)); files+=[(n,xxtea(gzip.compress(b),k)) for n,b in JS]; want=[(n[:-1],b) for n,b in JS]
    so=('libcocos2djs.so',lib('-DBYTES='+','.join(map(str,k))))
elif kind=='short_key': files+=[(n,xxtea(b,b'abc12')) for n,b in LUA]; want=LUA; so=('libgame.so',lib('-DKEY="abc12"'))
elif kind=='lua':   # cocos lua puts a tag in front
    files+=[(n,b'MYSIGN'+xxtea(b,KEY)) for n,b in LUA]; want=LUA; so=('libcocos2dlua.so',lib('-DKEY="%s"'%KEY.decode(),'-DSIGN="MYSIGN"'))
elif kind=='no_key': files+=[(n,xxtea(gzip.compress(b),b'not in there....')) for n,b in JS]; so=('libcocos2djs.so',lib('-DKEY="%s"'%KEY.decode()))
elif kind=='half':   # one file has another key, that one stays locked
    files+=[(JS[0][0],xxtea(gzip.compress(JS[0][1]),KEY)),(JS[1][0],xxtea(gzip.compress(JS[1][1]),b'not in there....'))]; want=[(JS[0][0][:-1],JS[0][1])]; so=('libcocos2djs.so',lib('-DKEY="%s"'%KEY.decode()))
elif kind=='nothing_locked': files+=[('assets/a.js',b'let a = 1'),('assets/song.ogg',os.urandom(5000))]; so=('libgame.so',lib('-DKEY="%s"'%KEY.decode()))
elif kind=='bad_names':   # an app that tries to write outside the folder, or something no computer can save
    files+=[(n,b'let a = %d'%i) for i,n in enumerate(['assets/../../../out.js','/etc/x.js','assets/CON.js','assets/A.js','assets/a.js','assets/a.js/b.js','assets/a:b*?.js','assets/'+'n'*300+'.js','assets/dot. /c.js','assets\\d.js'])]
    so=('libgame.so',lib('-DKEY="%s"'%KEY.decode()))
elif kind.startswith('godot_'):   # my own empty project, exported by real godot 3.6, 4.4 and 4.8 with sha256("test") as the key
    v=kind[6:]; z=zipfile.ZipFile(f'{here}/godot/{v}.zip'); files+=[(n,z.read(n)) for n in z.namelist()]
    z=zipfile.ZipFile(f'{here}/godot/want_{v.split("_")[0]}.zip'); want=[(n,z.read(n)) for n in z.namelist() if (v,n)!=('v48','data.json')]   # that one wasn't locked
    so=('libgodot_android.so',lib('-DBYTES='+','.join(map(str,hashlib.sha256(b'test').digest()))))
else: sys.exit('no such kind: '+kind)
with zipfile.ZipFile(D+'/app.apk','w',zipfile.ZIP_DEFLATED) as z:
    for n,b in files+[('lib/arm64-v8a/'+so[0],so[1])]: z.writestr(n,b)
for n,b in want:
    os.makedirs(os.path.dirname(f'{D}/want/{n}'),exist_ok=True); open(f'{D}/want/{n}','wb').write(b)
