"""makes a fake app that isn't unity: a tiny .so with the key in it somewhere + files encrypted with that key.
usage: app.py kind outdir. writes outdir/app.apk and what should come out of it in outdir/want/"""
import base64,gzip,hashlib,json,os,struct,subprocess,sys,zipfile,zlib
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
def dex(strings,arrays=()):   # just enough of one: a string table and some byte arrays, the way java compilers write them
    strings=sorted(set(strings)); at=0x70+4*len(strings); ids=b''; data=b''
    for s in strings: ids+=struct.pack('<I',at+len(data)); data+=bytes([len(s)])+s.encode()+b'\0'
    for a in arrays: data+=bytes(-(at+len(data))%4)+struct.pack('<HHI',0x300,1,len(a))+a
    rest=struct.pack('<IIIIIIII',at+len(data),0x70,0x12345678,0,0,0,len(strings),0x70)+bytes(0x70-0x40)+ids+data
    rest=hashlib.sha1(rest).digest()+rest; return b'dex\n035\0'+struct.pack('<I',zlib.adler32(rest))+rest
def aes(b,key,iv=None,name='aes',pad=True):   # openssl does the work, so it's not our own code agreeing with itself
    c=f'-{name}-{len(key)*8}-' if name=='aes' else '-des-ede3-'
    c=['openssl','enc','-e',c+('cbc' if iv else 'ecb') if name=='aes' or iv else '-des-ede3','-K',key.hex()]+(['-iv',iv.hex()] if iv else [])+([] if pad else ['-nopad'])
    return subprocess.run(c,input=b,capture_output=True,check=True).stdout
def ctr(b,key,iv): return subprocess.run(['openssl','enc','-e',f'-aes-{len(key)*8}-ctr','-K',key.hex(),'-iv',iv.hex()],input=b,capture_output=True,check=True).stdout
def gcm(b,key,nonce):
    e=lambda x: aes(x,key,pad=False); h=int.from_bytes(e(bytes(16)),'big'); n=-(-len(b)//16)
    ks=e(b''.join(nonce+(i+1).to_bytes(4,'big') for i in range(n+1))); c=bytes(x^y for x,y in zip(b,ks[16:])); y=0
    for i in list(range(0,len(c),16))+[-1]:
        y^=int.from_bytes((c[i:i+16].ljust(16,b'\0') if i>=0 else struct.pack('>QQ',0,len(c)*8)),'big'); z=0; v=h
        for k in range(127,-1,-1):
            if y>>k&1: z^=v
            v=v>>1^(0xe1<<120 if v&1 else 0)
        y=z
    return nonce+c+(y^int.from_bytes(ks[:16],'big')).to_bytes(16,'big')
def rc4(b,key):
    s=list(range(256)); j=0; o=bytearray()
    for i in range(256): j=(j+s[i]+key[i%len(key)])&255; s[i],s[j]=s[j],s[i]
    i=j=0
    for c in b: i=(i+1)&255; j=(j+s[i])&255; s[i],s[j]=s[j],s[i]; o.append(c^s[(s[i]+s[j])&255])
    return bytes(o)
WORDS=['hello world','Lcom/fake/Main;','onCreate','api_url','https://example.com/a','0123456789','key','the quick brown fox','%s failed: %d','UTF-8']
NICE=json.dumps({'api':'https://example.com','items':[{'id':i,'name':f'thing {i}'} for i in range(20)]}).encode()
chunk=lambda t,b: struct.pack('>I',len(b))+t+b+struct.pack('>I',zlib.crc32(t+b))
PNG=b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('>IIBBBBB',8,8,8,0,0,0,0))+chunk(b'IDAT',zlib.compress(bytes(72)))+chunk(b'IEND',b'')
# what every c# compiler puts in front of a dll, one section behind it
DLL=bytes.fromhex('4d5a90000300000004000000ffff0000b800000000000000400000000000000000000000000000000000000000000000000000000000000000000000800000000e1fba0e00b409cd21b8014ccd21')+b'This program cannot be run in DOS mode.\r\r\n$'+bytes(7)
DLL+=b'PE\0\0'+struct.pack('<HHIIIHH',0x14c,1,0,0,0,0xe0,0x2102)+b'\x0b\1'.ljust(0xe0,b'\0')+struct.pack('<8sIIII',b'.text',0x300,0x2000,0x400,0x200)+bytes(16); DLL=DLL.ljust(0x200,b'\0')+bytes((i*i>>3)&255 for i in range(0x400))
LUA51=b'\x1bLua\x51\0\1\4\x08\4\x08\0'+struct.pack('<Q',6)+b'@a.lua'[:5]+b'\0'+bytes((i*7>>2)&255 for i in range(300))
HERMES=bytes.fromhex('c61fbc03c103191f')+struct.pack('<I',96)+bytes(20)+struct.pack('<I',36+500+20)+bytes((i*5>>1)&255 for i in range(500)); HERMES+=hashlib.sha1(HERMES).digest()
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
elif kind.startswith('any_'):   # not a game, just an app that hides its files. key and iv are in the java code unless it says so
    k=kind[4:]; s=[]; arrays=[]; extra=[]; so=('libthing.so',lib('-DKEY="nothing to see"')); IV=b'9f8e7d6c5b4a3928'
    def hide(name,plain,locked): files.append((name,locked)); want.append((name.removesuffix('.enc'),plain))
    if k=='ecb': s=['MySecretKey12345']; hide('assets/config.json',NICE,base64.b64encode(aes(NICE,s[0].encode())))
    elif k=='cbc': s=['Zq8#kP2m!vR5tY7w',IV.decode()]; hide('assets/config.enc',NICE,aes(NICE,s[0].encode(),IV))
    elif k=='cbc_256': s=['abcdefghijklmnopqrstuvwxyz012345']; hide('assets/config.json',NICE,aes(NICE,s[0].encode(),s[0][:16].encode()))
    elif k=='iv_in_front': s=['00112233445566778899aabbccddeeff']; r=os.urandom(16); hide('res/raw/data.bin',NICE,r+aes(NICE,bytes.fromhex(s[0]),r))
    elif k=='hidden_dex': s=['some password']; d=dex(WORDS+['the real app']); files.append(('assets/core.dat',aes(d,hashlib.md5(s[0].encode()).digest(),bytes(16)))); want.append(('assets/core.dat.dex',d))
    elif k=='array': arrays=[bytes((i*73+11)&255 for i in range(16)),IV]; hide('assets/logo.png',PNG,aes(PNG,arrays[0],arrays[1]))
    elif k=='gcm': s=['correct horse']; hide('assets/config.bin',NICE,gcm(NICE,hashlib.sha256(s[0].encode()).digest(),os.urandom(12)))
    elif k=='ctr': s=['Zq8#kP2m!vR5tY7w']; r=os.urandom(15)+b'\xff'; hide('assets/config.bin',NICE,r+ctr(NICE,s[0].encode(),r))
    elif k=='ctr_iv': s=['Zq8#kP2m!vR5tY7w',IV.decode()]; hide('assets/config.bin',NICE,ctr(NICE,s[0].encode(),IV))
    elif k=='dll': s=['Zq8#kP2m!vR5tY7w',IV.decode()]; hide('assets/bin/Data/Managed/Assembly-CSharp.dll',DLL,aes(DLL,s[0].encode(),IV))
    elif k=='dll_xor': s=['a longer xor key']; hide('assets/bin/Data/Managed/Assembly-CSharp.dll',DLL,bytes(c^s[0].encode()[i%16] for i,c in enumerate(DLL)))
    elif k=='dll_unknown_iv': s=['Zq8#kP2m!vR5tY7w']; files.append(('assets/bin/Data/Managed/Assembly-CSharp.dll',aes(DLL,s[0].encode(),b'0123456789abcdeX')))
    elif k=='lua': s=['Zq8#kP2m!vR5tY7w']; hide('assets/main.luac',LUA51,aes(LUA51,s[0].encode()))
    elif k=='lua_close_iv':   # the app has an iv that's only wrong in the last byte. everything looks right, it isn't
        s=['Zq8#kP2m!vR5tY7w','9f8e7d6c5b4a392_']; files.append(('assets/main.luac',aes(LUA51,s[0].encode(),IV)))
    elif k=='hermes': s=['Zq8#kP2m!vR5tY7w',IV.decode()]; hide('assets/index.android.bundle',HERMES,aes(HERMES,s[0].encode(),IV))
    elif k=='key_in_code': so=('libthing.so',lib('-DINLINE="k3y-0f-th3-g4m"')); hide('assets/config.json',NICE,aes(NICE,hashlib.md5(b'k3y-0f-th3-g4m').digest(),bytes(16)))
    elif k=='long_key_in_code': so=('libthing.so',lib('-DPARTS','-O1')); hide('assets/config.json',NICE,aes(NICE,b'one-letter-at-a-time-32-letters!',bytes(16)))
    elif k=='des': s=['8bytekey']; x=b'<?xml version="1.0"?>\n<a>'+b'<b c="d"/>'*50+b'</a>\n'; hide('assets/layout.xml',x,aes(x,s[0].encode()*3,name='des'))
    elif k=='des3': s=['twentyfour bytes of key!']; hide('assets/config.json',NICE,aes(NICE,s[0].encode(),b'\1\2\3\4\5\6\7\x08',name='des')); arrays=[bytes(range(1,9))]
    elif k=='rc4': s=['rc4 password']; hide('assets/config.json',NICE,rc4(NICE,s[0].encode()))
    elif k=='xor': s=['xorme']; hide('assets/config.json',NICE,bytes(c^s[0].encode()[i%5] for i,c in enumerate(NICE)))
    elif k=='in_resources': extra=[('resources.arsc',b'\2\0\x0c\0'+b'\x10\x10kept-in-strings!\0'+b'\3\3app\0')]; hide('assets/config.json',NICE,aes(NICE,b'kept-in-strings!'))
    elif k=='in_lib': b=bytes((i*73+11)&255 for i in range(16)); so=('libthing.so',lib('-DBYTES='+','.join(map(str,b)))); hide('assets/config.json',NICE,aes(NICE,b))
    elif k=='unknown_iv': s=['MySecretKey12345']; files.append(('assets/config.json',aes(NICE,s[0].encode(),b'0123456789abcdeX')))   # the key fits, but the first 16 bytes stay wrong
    elif k=='unknown_iv_text': s=['MySecretKey12345']; files.append(('assets/app.js',aes(b'let a = "hello";\n'*30,s[0].encode(),os.urandom(16))))
    # those three keys only exist after the app's java code ran, java/Vault.java has it
    elif k=='java_made': hide('assets/config.json',NICE,aes(NICE,hashlib.md5(b'ninaepbestke_13').digest(),bytes(16)))
    elif k=='java_handed': t=lambda b,n: bytes((c<<n|c>>8-n)&255 for c in b); hide('assets/config.bin',NICE,aes(NICE,t(b'sixteen letters!',3),t(b'and another one.',5)))
    elif k in ('java_pbkdf2','java_pbkdf2_256'): hide('assets/config.bin',NICE,aes(NICE,hashlib.pbkdf2_hmac('sha256' if '256' in k else 'sha1',b'ninaepbestke_13',b'pinch of salt',1000,32),bytes(16)))
    elif k.startswith('packed_'):   # tests/loaders/packer.c has the way back
        way=k[7:]; real=[dex(WORDS+['the real app']+[f'line {i}' for i in range(400)]),dex(WORDS+['more of it'])]
        if way=='name':
            with zipfile.ZipFile(D+'/real.jar','w',zipfile.ZIP_DEFLATED) as z: z.writestr('classes.dex',real[0]); z.writestr('a.txt','hello '*50)
            real=[open(D+'/real.jar','rb').read()]
        if way=='bytes': real=real[:1]
        b=b''.join(real); n=len(b); o=bytearray(); st=0x1d2c3b4a^n; last=0
        for i,c in enumerate(b): st=(st*1103515245+12345+last)&M; last=((c^(i*13&255))+(st>>16))&255; o.append(last)
        if way=='broken': o[n//2]^=1; way='context'
        files.append(('assets/core.bin',bytes(o))); e='zip' if way=='name' else 'dex'
        if k!='packed_broken': want+=[('assets/core.bin.'+(f'{i+1}.' if i else '')+e,r) for i,r in enumerate(real)]
        libc=D+'/libc.so'; subprocess.run([*'clang --target=aarch64-linux-android24 -fuse-ld=lld -shared -nostdlib -fPIC -ffreestanding -fno-builtin -w -Wl,-soname,libc.so'.split(),'-o',libc,f'{here}/../loaders/libc.c'],check=True)
        so=('libthing.so',lib('-D'+way.upper(),f'-DSIZE={n}',libc,src='../loaders/packer.c'))
    elif k=='no_key': files.append(('assets/model.bin',os.urandom(5008)))
    else: sys.exit('no such kind: '+kind)
    files[0]=('classes.dex',dex(WORDS+s,arrays)); files+=extra
    if k.startswith(('java_','packed_')): files.append(('classes2.dex',open(here+'/java/classes.dex','rb').read()))
elif kind.startswith('godot_'):   # an empty project, exported by real godot 3.6, 4.4 and 4.8 with sha256("test") as the key
    v=kind[6:]; z=zipfile.ZipFile(f'{here}/godot/{v}.zip'); files+=[(n,z.read(n)) for n in z.namelist()]
    z=zipfile.ZipFile(f'{here}/godot/want_{v.split("_")[0]}.zip'); want=[(n,z.read(n)) for n in z.namelist() if (v,n)!=('v48','data.json')]   # that one wasn't locked
    so=('libgodot_android.so',lib('-DBYTES='+','.join(map(str,hashlib.sha256(b'test').digest()))))
else: sys.exit('no such kind: '+kind)
with zipfile.ZipFile(D+'/app.apk','w',zipfile.ZIP_DEFLATED) as z:
    for n,b in files+[('lib/arm64-v8a/'+so[0],so[1])]: z.writestr(n,b)
for n,b in want:
    os.makedirs(os.path.dirname(f'{D}/want/{n}'),exist_ok=True); open(f'{D}/want/{n}','wb').write(b)
