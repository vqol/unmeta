# signed.py app.apk: would a phone take it? checks the zip and both signatures with openssl, and shares no code with unmeta.
# prints which signatures it has. with a second apk: every file has to be byte for byte the same in there, besides the names behind it
import base64, hashlib, re, struct, subprocess, sys, tempfile, zipfile


def ossl(*args):
    r = subprocess.run(["openssl", *args], capture_output=True)
    assert r.returncode == 0, (args, r.stderr)
    return r.stdout


def packed(path):
    b = open(path, "rb").read()
    out = {}
    for i in zipfile.ZipFile(path).infolist():
        assert i.filename not in out, f"{i.filename} twice"
        at = i.header_offset + 30 + sum(struct.unpack_from("<HH", b, i.header_offset + 26))
        out[i.filename] = (i.compress_type, i.CRC, i.file_size, b[at : at + i.compress_size], at)
    return out


def parts(b):
    out = []
    while b:
        n = struct.unpack_from("<I", b)[0]
        assert 4 + n <= len(b)
        out.append(b[4 : 4 + n])
        b = b[4 + n :]
    return out


def sections(b):
    return [dict(re.findall(r"^([\w-]+): (.*)$", s, re.M)) for s in b.decode().replace("\r\n ", "").replace("\r\n", "\n").split("\n\n") if s]


path = sys.argv[1]
b = open(path, "rb").read()
z = zipfile.ZipFile(path)
assert z.testzip() is None
files = packed(path)
for name, (method, _, _, _, at) in files.items():
    assert method or at % (16384 if name.endswith(".so") else 4) == 0, name
tmp = tempfile.mkdtemp()


def file(name, data):
    open(f"{tmp}/{name}", "wb").write(data)
    return f"{tmp}/{name}"


# v2: the block in front of the file list
end = b.rindex(b"PK\5\6")
size, start = struct.unpack_from("<II", b, end + 12)
assert start + size == end and b[start - 16 : start] == b"APK Sig Block 42"
length = struct.unpack_from("<Q", b, start - 24)[0]
block = b[start - length - 8 : start]
assert struct.unpack_from("<Q", block)[0] == length
pairs, at = {}, 8
while at < length - 16:
    n, kind = struct.unpack_from("<QI", block, at)
    pairs[kind] = block[at + 12 : at + 8 + n]
    at += 8 + n
[signers] = parts(pairs[0x7109871A])
[signer] = parts(signers)
signed, signatures, key = parts(signer)
digests, certs, more = parts(signed)
[digest], [cert], [signature] = parts(digests), parts(certs), parts(signatures)
assert digest[:4] == signature[:4] == struct.pack("<I", 0x103) and more == b""
first = len(b[: start - length - 8])
chunks = [p[i : i + (1 << 20)] for p in (b[:first], b[start:end], b[end : end + 16] + struct.pack("<I", first) + b[end + 20 :]) for i in range(0, len(p), 1 << 20)]
top = b"\x5a" + struct.pack("<I", len(chunks)) + b"".join(hashlib.sha256(b"\xa5" + struct.pack("<I", len(c)) + c).digest() for c in chunks)
assert parts(digest[4:]) == [hashlib.sha256(top).digest()]
public = ossl("x509", "-inform", "DER", "-in", file("cert", cert), "-pubkey", "-noout")
assert ossl("pkey", "-pubin", "-in", file("pem", public), "-outform", "DER") == key
ossl("dgst", "-sha256", "-verify", file("pem", public), "-signature", file("sig", parts(signature[4:])[0]), file("signed", signed))
ossl("verify", "-CAfile", file("ca", ossl("x509", "-inform", "DER", "-in", file("cert", cert))), "-check_ss_sig", "-partial_chain", f"{tmp}/ca")
found = "v2"

# v1: a list of hashes, a list of hashes of that, and that signed
signature = [n for n in files if n.startswith("META-INF/") and n.endswith(".SF")]
if signature:
    [sf] = signature
    rows = sections(z.read("META-INF/MANIFEST.MF"))
    text = z.read("META-INF/MANIFEST.MF")
    assert all(len(l) <= 72 for l in (text + z.read(sf)).split(b"\r\n"))
    how = "SHA1" if "SHA1-Digest" in rows[1] else "SHA-256"
    hash = lambda d: base64.b64encode(hashlib.new(how.replace("-", "").lower(), d).digest()).decode()
    ours = {"META-INF/MANIFEST.MF", sf, sf[:-2] + "RSA"}
    assert {r["Name"] for r in rows[1:]} == {n for n in files if n not in ours and not n.endswith("/")}
    assert all(r[how + "-Digest"] == hash(z.read(r["Name"])) for r in rows[1:])
    raw = [s + b"\r\n\r\n" for s in text.split(b"\r\n\r\n") if s]
    sums = sections(z.read(sf))
    assert sums[0][how + "-Digest-Manifest"] == hash(text) and sums[0]["X-Android-APK-Signed"] == "2"
    assert [(r["Name"], r[how + "-Digest"]) for r in sums[1:]] == [(r["Name"], hash(s)) for r, s in zip(rows[1:], raw[1:])]
    ossl("smime", "-verify", "-inform", "DER", "-in", file("rsa", z.read(sf[:-2] + "RSA")), "-content", file("sf", z.read(sf)), "-binary", "-CAfile", f"{tmp}/ca", "-purpose", "any")
    found += f" v1 {how}"

if len(sys.argv) > 2:
    old, allowed = packed(sys.argv[2]), set(sys.argv[3:])
    mine = {n: f for n, f in files.items() if not re.match(r"META-INF/(MANIFEST\.MF|[^/]*\.(SF|RSA|DSA|EC))$", n)}
    was = {n: f for n, f in old.items() if not re.match(r"META-INF/(MANIFEST\.MF|[^/]*\.(SF|RSA|DSA|EC))$", n)}
    different = {n for n in mine.keys() | was.keys() if mine.get(n, ())[:4] != was.get(n, ())[:4]}
    assert different == allowed, different ^ allowed
print(found)
