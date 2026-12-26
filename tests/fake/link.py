"""makes a fake libil2cpp.so that belongs to clean.py's metadata: a func for every method, and the tables il2cpp has to find them.
usage: link.py outdir version [bad|late|circle|game.json]. writes game.so and want.json, where the addresses come from the linker and not from us.
bad = one table has a func too few, late = the tables only get filled in when the lib starts,
circle = a generic type that's full of itself, spelling that out would never end"""
import json, os, re, subprocess, sys
out, ver = sys.argv[1:3]; how = sys.argv[3] if len(sys.argv) > 3 else ''; V = float(ver)
O = json.load(open(how)) if how.endswith('.json') else {}   # real code for some of the methods, see game.py
def get(what, i, d): return O.get(what, {}).get(str(i), d)
NT, NM, NA, NF = 60, 240, 3, 300
share = lambda total, n: [total // n + (i < total % n) for i in range(n)]
starts = lambda parts: [sum(parts[:i]) for i in range(len(parts))]
types, methods = share(NT, NA), share(NM, NT)
c = ['typedef unsigned long u64; typedef unsigned int u32; typedef void (*fn)(void);', '#define E __attribute__((visibility("default")))']
c.append(O.get('before', ''))
for i in range(NM): c.append(get('code', i, f'E int m{i}(int x) {{ return x * {i + 3}; }}'))
c.append('struct module { const char *name; u64 count; const fn *methods; u64 rest[4]; };')
modules = []
for a in range(NA):
    first, last = starts(types)[a], starts(types)[a] + types[a]
    lo, hi = starts(methods)[first], starts(methods)[last - 1] + methods[last - 1]
    # tokens in the fake metadata don't start over for every dll, so the ones before it are empty. method 7 is abstract
    c.append(f'static fn list{a}[] = {{' + ','.join('0' if i < lo or i == 7 or i in O.get('missing', []) else f'(fn)m{i}' for i in range(hi)) + '};')
    c.append(f'struct module mod{a} = {{"{get("names", f"Assembly{a}.dll", f"Assembly{a}.dll")}", {hi - (how == "bad" and a == 1)}, list{a}}};'); modules.append(f'&mod{a}')
# il2cpp's types: what it is, and a number or pointer that goes with it
new = V >= 29   # one bit moved when "is it a struct" got its own
ref = 1 << (29 if new else 30)
c.append('struct type { u64 data; u32 bits; }; struct inst { u64 n; const struct type *const *args; }; struct generic { u64 type; const struct inst *a, *b; }; struct array { const struct type *of; unsigned char rank; };')
for i in range(NT): c.append(f'struct type t{i} = {{{i}, {get("kinds", i, 0x11 if i % 5 == 4 else 0x12)}u << 16{" | 1u << 31" if new and i % 5 == 4 else ""}}};')
prim = {60: 1, 61: 8, 62: 0xe, 68: 0x1c, 71: 2, 72: 0xc, 74: 0xa}
for i, k in prim.items(): c.append(f'struct type t{i} = {{0, {k}u << 16}};')
if how == 'circle': c.append('extern struct type t64; const struct type *const args[] = {' + ','.join(['&t64'] * 64) + '}; const struct inst pair = {64, args};')
else: c.append('const struct type *const args[] = {&t61, &t62}; const struct inst pair = {2, args};')
c.append('const struct array grid = {&t61, 2};')
c.append(f'const struct generic gen = {{{"(u64)&t0" if V >= 27 else "0"}, &pair, 0}};')
c.append('const struct type *const one_arg[] = {&t61}; const struct inst one = {1, one_arg}; const struct generic gen2 = {' + ('(u64)&t22' if V >= 27 else '22') + ', &one, 0};')
# Enumerator<T, T>, with the <T>s of the list
c.append('extern struct type t65, t78; const struct type *const walks[] = {&t65, &t78}; const struct inst walked = {2, walks}; const struct generic walker = {' + ('(u64)&t1' if V >= 27 else '1') + ', &walked, 0};')
c.append('struct type t63 = {(u64)&t3, 0x1du << 16}, t64 = {(u64)&gen, 0x15u << 16}, t65 = {0, 0x13u << 16}, t66 = {(u64)&t61, 0xfu << 16}, t67 = {0, 8u << 16 | %uu}, t69 = {(u64)&grid, 0x14u << 16}, t70 = {2, 0x1eu << 16}, t73 = {(u64)&t61, 0x1du << 16}, t75 = {0, 8u << 16 | 0x10}, t76 = {(u64)&t31, 0x1du << 16}, t77 = {(u64)&t36, 0x1du << 16}, t78 = {1, 0x13u << 16}, t84 = {3, 0x13u << 16}, t83 = {(u64)&walker, 0x15u << 16}, t79 = {(u64)&t65, 0x1du << 16}, t80 = {19, 0x11u << 16 | 0x113%s}, t82 = {22, 0x12u << 16 | 0x10}, t81 = {(u64)&gen2, 0x15u << 16};' % (ref, ' | 1u << 31' if new else ''))
c.append('const struct type *const all[] = {' + ','.join(f'&t{i}' for i in range(85)) + '};')
fields = share(NF, NT); use = O.get('slots', []) if V < 27 else []   # older ones have a list of the globals that get filled in
if use: c.append('void *const usages[] = {' + ','.join(f'(void *)&{n}' for n, _ in use) + '};')
for i in range(NT): c.append(f'const int off{i}[] = {{' + ','.join(str(x) for x in get('offsets', i, [16 + 8 * k for k in range(fields[i])])) + '};')
c.append('const int *const offs[] = {' + ','.join(f'off{i}' for i in range(NT)) + '}; const int size[4] = {16, 16, 0, 0}; ' + ''.join(f'const int size{i}[4] = {{{n}, {n - 16}, 0, 0}}; ' for i, n in O.get('sizes', {}).items()) + 'const int *const sizes[] = {' + ','.join(f'size{i}' if str(i) in O.get('sizes', {}) else 'size' for i in range(NT)) + '};')
c.append('struct module *mods[] = {' + ','.join(modules) + '};')
# methods with their <T>s filled in: [which one, what its class got, what it got itself, its code]. -1 = nothing
gen = O.get('generic', []); insts = []
for _, *with_ in gen:
    for a in with_[:2]:
        if a != -1 and a not in insts: insts.append(a)
for i, a in enumerate(insts): c.append(f'const struct type *const args{i}[] = {{' + ','.join(f'&t{x}' for x in a) + f'}}; const struct inst inst{i} = {{{len(a)}, args{i}}};')
if gen:
    c.append('const struct inst *const insts[] = {' + ','.join(f'&inst{i}' for i in range(len(insts))) + '};')
    c.append('const int specs[][3] = {' + ','.join('{%d, %d, %d}' % (m, *(-1 if a == -1 else insts.index(a) for a in (x, y))) for m, x, y, _ in gen) + '};')
    # the first one is nothing. a row got one number more in v24.5
    c.append('const fn generic_code[] = {0, ' + ','.join(f'(fn){f}' for *_, f in gen if f) + '}; const int generic_rows[][%d] = {' % (4 if V >= 27 else 3) + ','.join('{%d, %d, 0}' % (i, k + 1) for k, i in enumerate(i for i, g in enumerate(gen) if g[3])) + '};')
c.append(f'const u64 code_registration[] = {{0, 0, {f"{sum(g[3] is not None for g in gen) + 1}, (u64)generic_code" if gen else "0, 0"}, {NA}, (u64)mods}}; const u64 metadata_registration[] = {{1, (u64)&gen, {f"{len(insts)}, (u64)insts, {sum(g[3] is not None for g in gen)}, (u64)generic_rows" if gen else "1, (u64)&pair, 0, 0"}, 85, (u64)all, {f"{len(gen)}, (u64)specs" if gen else "0, 0"}, {NT}, (u64)offs, {NT}, (u64)sizes, {len(use)}, {"(u64)usages" if use else 0}}};')
if how == 'late': c.append('__attribute__((constructor)) static void fill(void) { for (int i = 0; i < 3; i++) mods[i]->count ^= 0x5555; }')
src = '\n'.join(c)
if how == 'late': src = re.sub(r'(struct module mod\d = \{"[^"]*", )(\d+)', lambda m: m[1] + str(int(m[2]) ^ 0x5555), src)
open(out + '/game.c', 'w').write(src)
# the android relocation tag looks like method 8. keep it in writable memory even on older linkers
extra = ['-Wl,--pack-dyn-relocs=android,-z,norelro'] if ver == '27' and not how else []
subprocess.check_call('clang --target=aarch64-linux-android24 -fuse-ld=lld -shared -nostdlib -fPIC -ffreestanding -fno-builtin -funwind-tables -w -Wl,--eh-frame-hdr'.split() + get('flags', 'cc', '-O1').split() + extra + ['-o', out + '/game.so', out + '/game.c'])
at = {l.split()[2]: int(l.split()[0], 16) for l in subprocess.run(['nm', '-D', '--defined-only', out + '/game.so'], capture_output=True, text=True, check=True).stdout.splitlines()}
# there are two kinds of 106 and the file doesn't say which, so only the classes the code looks up by name get one there
if 'slots' in O: json.dump({str(at[n]): label for n, label in O['slots'] if label and V != 106} | {str(at[n] + more): label for n, more, label in O.get('basics', [])}, open(out + '/slots.json', 'w'))
owner = [t for t, n in enumerate(methods) for _ in range(n)]
generic = {0: '<T, T>', 1: '<T, T>'}   # their names in the metadata are all T
nested = {40 + i: i for i in range(11)}
def name(t): return (name(nested[t]) + '.' if t in nested else get('spaces', t, 'Fake.Space') + '.') + get('names', f'Type{t}', f'Type{t}') + generic.get(t, '')
# the same method the way il2cppdumper writes it in c, and as one letter for everything it takes
def c_name(t): return re.sub('[^a-zA-Z0-9_]', '_', name(t))
def struct(t): return get('kinds', t, 0x11 if t % 5 == 4 else 0x12) == 0x11
def spell(k):
    if k < 60: return {0x1c: 'Il2CppObject*', 2: 'bool', 3: 'uint16_t', 8: 'int32_t', 0xc: 'float'}.get(get('kinds', k, 0)) or c_name(k) + ('_o' if struct(k) else '_o*')
    return {60: 'void', 61: 'int32_t', 62: 'System_String_o*', 63: c_name(3) + '_array*', 64: 'Fake_Space_Type0_int__string__o*', 66: 'int32_t*', 67: 'int32_t*', 69: 'System_Int32_array*', 71: 'bool', 72: 'float',
        73: 'System_Int32_array*', 74: 'int64_t', 75: 'int32_t', 76: c_name(31) + '_array*', 77: c_name(36) + '_array*'}.get(k, 'Il2CppObject*')
def letter(k): return 'f' if get('kinds', k, 0) == 0xc else {60: 'v', 72: 'f', 74: 'j'}.get(k, 'i')
c_word = lambda n: '_' + n if n in ('int', 'default') else n
takes, script = share(330, NM), []
for i in range(NM):
    if i == 7 or i in O.get('missing', []): continue
    said, own, back = f'{name(owner[i])}$${get("names", f"Method{i}", f"Method{i}")}', owner[i], get('returns', i, i % 72)
    args = [(get('params', k, 1), get('names', f'param{k}', f'param{k}')) for k in range(starts(takes)[i], starts(takes)[i] + get('takes', i, takes[i]))]
    fixed = get('flags', i, 6) & 0x10
    all = ([] if fixed and V > 24 else ['Il2CppObject* __this' if fixed else spell(own) + ' __this']) + [f'{spell(k)} {c_word(n)}' for k, n in args] + ['const MethodInfo* method']
    letters = letter(back) + ('' if fixed and V > 24 else 'i' if fixed else letter(own)) + ''.join(letter(k) for k, _ in args) + 'i'
    endless = how == 'circle' and 64 in [back] + [k for k, _ in args]   # nobody can write that one down
    script.append(dict(Address=at[f'm{i}'], Name=said, Signature='' if endless else f'{spell(back)} {re.sub("[^a-zA-Z0-9_]", "_", said)} ({", ".join(all)});', TypeSignature='' if endless else letters))
# and what's in the globals: (which list, the rest of the row). a method also says where it is
filled = {'ScriptString': [], 'ScriptMetadata': [], 'ScriptMetadataMethod': []}
for n, (where, row) in O.get('script', {}).items():
    if V == 106: break
    if 'MethodAddress' in row: row['MethodAddress'] = at[row['MethodAddress']]
    filled[where].append(dict(Address=at[n], **row))
json.dump(dict(ScriptMethod=script, **{k: sorted(v, key=lambda x: x['Address']) for k, v in filled.items()}, Addresses=sorted({x['Address'] for x in script})), open(out + '/want.json', 'w'))
