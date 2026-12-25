"""packs a loader + its encrypted metadata into a fake apk. enough for unmeta, a phone won't install it.
usage: apk.py lib.so global-metadata.dat out.apk kind"""
import hashlib,io,json,struct,subprocess,sys,zipfile
so,meta=(open(p,'rb').read() for p in sys.argv[1:3]); out,kind=sys.argv[3:]
SO='lib/arm64-v8a/libil2cpp.so'; META='assets/bin/Data/Managed/Metadata/global-metadata.dat'
def pack(files,how=zipfile.ZIP_DEFLATED):
    b=io.BytesIO()
    with zipfile.ZipFile(b,'w',how) as z:
        for n,x in files: z.writestr(n,x)
    return bytearray(b.getvalue())
junk=[('AndroidManifest.xml',b'\3\0\x08\0'*50),('classes.dex',b'dex\n035\0'*99),('lib/arm64-v8a/libunity.so',b'\x7fELF nope')]
both=junk+[(SO,so),(META,meta)]
def headers(b,local,central):
    """b's zip headers, so they can be messed with. (offset of flags, offset of method) for each"""
    with zipfile.ZipFile(io.BytesIO(b)) as z: at,infos=z.start_dir,z.infolist()
    for i in infos:
        local(i.header_offset+6); central(at+8); at+=46+sum(struct.unpack_from('<HHH',b,at+28))
if kind=='normal': b=pack(both)
elif kind=='stored': b=pack(both,zipfile.ZIP_STORED)
elif kind=='split':   # xapk / apks: the lib and the assets are in different apks inside
    b=pack([('manifest.json',b'{}'),('base.apk',pack(junk+[(META,meta)])),('config.arm64_v8a.apk',pack([(SO,so)])),('config.en.apk',pack(junk[:1]))],zipfile.ZIP_STORED)
elif kind=='with_java': b=pack([junk[0],('classes.dex',b'dex\n035\0'*99),('classes2.dex',open(__file__.rsplit('/',1)[0]+'/java/classes.dex','rb').read()),(SO,so),(META,meta)])   # the first one is broken
elif kind=='only_assets': b=pack(junk+[(META,meta)])   # these two are what a split game looks like once it's installed
elif kind=='only_code': b=pack([(SO,so)])
elif kind=='fake_password':   # says every file needs a password. android doesn't care, most tools give up
    b=pack(both)
    def f(at): b[at]|=1
    headers(b,f,f)
elif kind=='fake_method':   # says it's packed with something that doesn't exist, but it's just stored
    b=pack(both,zipfile.ZIP_STORED)
    def f(at): struct.pack_into('<H',b,at+2,0x1337)
    headers(b,f,f)
elif kind=='comment': b=pack(both); b[-2:]=struct.pack('<H',300); b+=b'PK\5\6'+b'x'*296   # looks like a second zip end
elif kind=='only_32bit': b=pack(junk+[('lib/armeabi-v7a/libil2cpp.so',so),(META,meta)])
elif kind=='no_metadata': b=pack(junk+[(SO,so)])
elif kind=='not_unity': b=pack(junk[:2])
elif kind=='flutter': b=pack(junk[:2]+[('lib/arm64-v8a/libflutter.so',b'\x7fELF'),('assets/a.json',b'{}'),('assets/aa/x.bundle',b'UnityFS\0\0\0\0\x08'),('res/pic.png',b'RIFF1234WEBP')])   # webp called .png is normal
elif kind=='locked':   # not unity, and half of it is encrypted
    x=lambda b: bytes(c^0xa7 for c in b)
    b=pack([('classes.dex',b'dex\n035\0'*99),('classes2.dex',x(b'dex\n035\0'*99)),('lib/arm64-v8a/libcocos2dcpp.so',b'\x7fELF'),('assets/ok.lua',b'print(1)'),('assets/a.lua',x(b'print(1)')),('assets/b.lua',x(b'print(2)'*9999))])
elif kind=='more_locked':   # its own files are encrypted too. one key is a c# string, so it only shows up once the metadata is open
    aes=lambda b,k: subprocess.run(['openssl','enc','-e','-aes-128-cbc','-K',k.hex(),'-iv','0'*32],input=b,capture_output=True,check=True).stdout
    conf=json.dumps({'levels':[{'id':i,'name':f'level {i}'} for i in range(30)]}).encode()
    b=pack(both+[('assets/levels.json',aes(conf,hashlib.md5(b'literal number 4 ').digest())),('assets/shop.json',aes(conf,b'not in there....'))])
elif kind=='with_help': b=pack(both+[('lib/arm64-v8a/libhelp.so',open(sys.argv[1].rsplit('/',1)[0]+'/libhelp.so','rb').read()),('lib/arm64-v8a/libbroken.so',b'\x7fELF\2\1'+bytes(range(256)))])
elif kind=='two_libs': b=pack([('a.apk',pack(both)),('b.apk',pack([(SO,so+b'x')]))])
elif kind=='bomb':   # one 60 MB apk full of nothing, listed 2000 times
    b=pack([('x.apk',pack([('zeros',bytes(60<<20))],zipfile.ZIP_STORED))]); at=struct.unpack_from('<I',b,len(b)-6)[0]; row=b[at:-22]
    b=b[:at]+row*2000+struct.pack('<IHHHHIIH',0x06054b50,0,0,2000,2000,len(row)*2000,at,0)
elif kind=='damaged':
    b=pack([(META,meta),(SO,so)]); b[len(b)//2]^=0x40
else: sys.exit('no such kind: '+kind)
open(out,'wb').write(b)
