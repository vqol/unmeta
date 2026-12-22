#!/usr/bin/env python3
# makes a tiny but real .dex by hand, so the disassembler has something exact to check against. not a compiler: the
# bytecode is written out opcode by opcode. matches the dex format closely enough that dexdump reads it too
import struct, sys, zlib, hashlib

def uleb(n):
    out = bytearray()
    while True:
        b = n & 0x7f
        n >>= 7
        out.append(b | (0x80 if n else 0))
        if not n:
            return bytes(out)

def mutf8(s):
    b = s.encode()
    return uleb(len(s)) + b + b"\x00"

# the pools. order doesn't matter to our reader, so keep it readable
strings = ["Lcom/x/T;", "Ljava/lang/Object;", "Ljava/lang/String;", "Ljava/lang/System;", "Ljava/io/PrintStream;",
           "add", "hi", "run", "println", "out", "secret-key-123", "V", "I", "(II)I", "()Ljava/lang/String;", "(I)V",
           "(Ljava/lang/String;)V", "III", "L", "VI", "VL"]
si = {s: i for i, s in enumerate(strings)}

types = ["Lcom/x/T;", "Ljava/lang/Object;", "Ljava/lang/String;", "Ljava/lang/System;", "Ljava/io/PrintStream;", "V", "I"]
ti = {t: i for i, t in enumerate(types)}

# (shorty, return, [params])
protos = [("III", "I", ["I", "I"]), ("L", "Ljava/lang/String;", []), ("VI", "V", ["I"]), ("VL", "V", ["Ljava/lang/String;"])]
# (class, type, name)
fields = [("Ljava/lang/System;", "Ljava/io/PrintStream;", "out")]
# (class, proto index, name)
methods = [("Lcom/x/T;", 0, "add"), ("Lcom/x/T;", 1, "hi"), ("Lcom/x/T;", 2, "run"), ("Ljava/io/PrintStream;", 3, "println")]

def ins(*words):
    return struct.pack("<%dH" % len(words), *words)

# one code_item: registers, ins, outs, the instruction words
def code(regs, nin, outs, words):
    body = struct.pack("<HHHHII", regs, nin, outs, 0, 0, len(words)) + ins(*words)
    return body

# add-int/2addr v0,v1 ; return v0
m_add = code(2, 2, 0, [0x10b0, 0x000f])
# const-string v0, "secret-key-123" ; return-object v0
m_hi = code(1, 0, 0, [0x001a, si["secret-key-123"], 0x0011])
# const/4 v0,#0 ; sget-object v0, System.out ; const-string v1,"hi" ; invoke-virtual {v0,v1} println ; return-void
m_run = code(2, 1, 2, [0x0012, 0x0062, 0, 0x011a, si["hi"], 0x206e, 3, 0x0010, 0x000e])

codes = [m_add, m_hi, m_run]

# ---- assemble, tracking offsets as we go ----
HEADER = 0x70
n_str, n_type, n_proto, n_field, n_method, n_class = len(strings), len(types), len(protos), len(fields), len(methods), 1
off = HEADER
string_ids_off = off; off += n_str * 4
type_ids_off = off; off += n_type * 4
proto_ids_off = off; off += n_proto * 12
field_ids_off = off; off += n_field * 8
method_ids_off = off; off += n_method * 8
class_defs_off = off; off += n_class * 32

def align(o):
    return (o + 3) & ~3

# data: type_lists, code_items, string_data, class_data, map
blobs = bytearray()
data_start = off

type_list_off = {}
for p in protos:
    if p[2]:
        off = align(data_start + len(blobs))
        blobs += b"\x00" * (off - (data_start + len(blobs)))
        type_list_off[tuple(p[2])] = off
        blobs += struct.pack("<I", len(p[2])) + b"".join(struct.pack("<H", ti[t]) for t in p[2])

code_off = []
for c in codes:
    off = align(data_start + len(blobs))
    blobs += b"\x00" * (off - (data_start + len(blobs)))
    code_off.append(off)
    blobs += c

string_data_off = []
for s in strings:
    string_data_off.append(data_start + len(blobs))
    blobs += mutf8(s)

# class_data: no fields, 3 direct methods (add, hi, run), 0 virtual. method idx as diffs from 0
class_data_off = data_start + len(blobs)
cd = bytearray(uleb(0) + uleb(0) + uleb(3) + uleb(0))
prev = 0
for idx, co in zip([0, 1, 2], code_off):
    cd += uleb(idx - prev) + uleb(0x9) + uleb(co)  # public static
    prev = idx
blobs += cd

map_off = align(data_start + len(blobs))
blobs += b"\x00" * (map_off - (data_start + len(blobs)))

# now the fixed tables
string_ids = b"".join(struct.pack("<I", o) for o in string_data_off)
type_ids = b"".join(struct.pack("<I", si[t]) for t in types)
proto_ids = b""
for sh, ret, params in protos:
    proto_ids += struct.pack("<III", si[sh], ti[ret], type_list_off.get(tuple(params), 0) if params else 0)
field_ids = b"".join(struct.pack("<HHI", ti[c], ti[t], si[n]) for c, t, n in fields)
method_ids = b"".join(struct.pack("<HHI", ti[c], pi, si[n]) for c, pi, n in methods)
class_defs = struct.pack("<IIIIIIII", ti["Lcom/x/T;"], 0x1, ti["Ljava/lang/Object;"], 0, 0xffffffff, 0, class_data_off, 0)

# map_list
# dexdump's verifier wants every section in the map, data items included
entries = [(0x0000, 1, 0), (0x0001, n_str, string_ids_off), (0x0002, n_type, type_ids_off), (0x0003, n_proto, proto_ids_off),
           (0x0004, n_field, field_ids_off), (0x0005, n_method, method_ids_off), (0x0006, n_class, class_defs_off),
           (0x1001, len(type_list_off), min(type_list_off.values())), (0x2001, len(code_off), code_off[0]),
           (0x2002, n_str, string_data_off[0]), (0x2000, 1, class_data_off), (0x1000, 1, map_off)]
entries.sort(key=lambda e: e[2])
map_body = struct.pack("<I", len(entries)) + b"".join(struct.pack("<HHII", t, 0, sz, o) for t, sz, o in entries)
# splice the map into the data blob at map_off
map_rel = map_off - data_start
blobs[map_rel:map_rel] = map_body

data_size = len(blobs)
file_size = data_start + data_size

head = bytearray(b"dex\n035\x00")
head += b"\x00" * (0x70 - len(head))
struct.pack_into("<I", head, 0x20, file_size)
struct.pack_into("<I", head, 0x24, HEADER)
struct.pack_into("<I", head, 0x28, 0x12345678)
struct.pack_into("<IIIIIIIIII", head, 0x38,
                 n_str, string_ids_off, n_type, type_ids_off, n_proto, proto_ids_off,
                 n_field, field_ids_off, n_method, method_ids_off)
struct.pack_into("<IIII", head, 0x60, n_class, class_defs_off, data_size, data_start)
struct.pack_into("<I", head, 0x34, map_off)

body = bytes(head) + string_ids + type_ids + proto_ids + field_ids + method_ids + class_defs + bytes(blobs)
body = bytearray(body)
# signature = sha1 of everything after the first 32 bytes
struct.pack_into("<20s", body, 12, hashlib.sha1(body[32:]).digest())
# checksum = adler32 of everything after the first 12 bytes
struct.pack_into("<I", body, 8, zlib.adler32(body[12:]) & 0xffffffff)

sys.stdout.buffer.write(bytes(body))
