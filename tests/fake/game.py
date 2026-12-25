"""a tiny game where we know what the c# was, in WANT. the c under it is what il2cpp makes of code like that: null checks, "is this set up yet"
checks and all. on top of clean.py's metadata and link.py's lib.  game.py outdir version  writes game.dat and game.so"""
import json, os, subprocess, sys
WANT = '''
int TakeDamage(int amount)
health -= amount; if (health < 0) health = 0; return health;

void Attack(int power)
target.Hit(power * 2);

int Total(int start)
for (int i = 0; i < scores.Length; i++) start += scores[i]; return start;

static bool IsAlive(Player p)
return p.health > 0;

int Hit(int damage)
if (damage - armor > 0) { owner.TakeDamage(damage - armor); hits++; } return armor;

string Title(int n)
if (n > 9) return "the \\"big\\" boss"; return "boss";

void Move(float by)
x += by * 0.5f; Counter.count++;

int Power(int n)
return stats.str * stats.dex + n;

int Find(int want)
for (int i = 0; i < coins.Length; i++) if (coins[i] == want) return i; return -1;

void Fill(int with)
for (int i = 0; i < coins.Length; i++) coins[i] = with;

int Digits(int n)
int d = 0; while (n > 0) { n /= 10; d++; } return d;

void HitAll(int power)
foreach (Enemy e in enemies) e.Hit(power);

int Weak(int most)
int sum = 0; foreach (Enemy e in enemies) { if (e == null) continue; if (e.hits > most) break; sum += e.armor; } return sum;

void Rows(int n)
for (int i = 0; i < n; i++) for (int j = 0; j < i; j++) owner.TakeDamage(j);

int Wait(int n)
do { n = owner.TakeDamage(n); } while (n > 5); return n;

int Last(int want)
for (int i = coins.Length - 1; i >= 0; i--) if (coins[i] == want) return i; return -1;

class Coin { int worth; Coin next; public bool Rare { get; } int[] marks; float weight = 1.5f;
Coin(int worth) { this.worth = worth; }
int Worth { get { return worth * 2; } set { worth = value + 1; } }

class Purse : Coin { Coin[] coins; Coin best; string note = "boss"; int full;
Purse(int size) : base(size) { coins = new Coin[size]; }
void Add(int worth) { Coin c = new Coin(worth); c.Worth = 3; best = c; }
int Both(Coin c) { return c.Worth + get_Lucky(3); }
int get_Lucky(int n) { return full * n; }   // not a property, somebody just called it that

class Maker { int state; string who; Player owner; Coin next;      // its constructor is so small that it's right in Make
static Maker Make(string who) { Maker m = new Maker(); m.state = 0; m.who = who; return m; }
void Pay(int n) { owner.TakeDamage(n); next.Worth = n; }
static void Count(int n) { Counter.count += n; Counter.count++; Counter.count *= n; } }

class Type0<T, T> { T first; T second; T[] _items; int _size, _version;  Type0(); void Put(T a); T Get(int n); }  static T Pick<T>(T a);     // only there with something in the <>
class Tools : Type0<int, string> { Type0<int, string> pairs;  int Room(int n) { foreach (string s in pairs) { n += After(s); }  return pairs._size + first + n; }  static int After(object a) { return (int)a + 1; }  static int Plain(object a) { return a is int ? (int)a * 3 : 7; } }     // where that is depends on the T, and il2cpp only says so when it runs
class Mixer { static Coin Mix(Coin c) { return Pick<Coin>(c); }
static int Sum(int n) { return Pick<int>(n) + 1; }
static string Name(int n) { Type0<int, string> p = new Type0<int, string>(); p.Put(n); return p.Get(3); }
static Coin Checked(Coin c) { if (c == null) throw new NullReferenceException(); return Same(c); } }

class Broken : Exception { string why; Broken(string why) { this.why = why; }  static void Fail(string why) { throw new Broken(why); }
static int Need(Coin c) { if (c == null) throw new Broken("boss"); return c.Worth; }
static int[] Numbers() { return new int[] { -478700656, -2140396647, 492874658 }; } }      // the numbers are in the metadata, behind a field nobody wrote

delegate void Pressed(int n); abstract class Door { abstract int Open(int n); abstract string Sign();  static Type Kind() { return typeof(Coin); }
[DllImport("sounds", EntryPoint = "make_a_beep")] static extern int Beep(int n); }  interface ILock { void Turn(int n); bool Shut(); }
class Hall { Pressed pressed; Door door; ILock key; Coin coin; object any;  event Pressed OnPress { add { pressed += value } }  // the way il2cpp's compiler writes that out
int Enter(int n) { return door.Open(n) + 1; }  bool Leave(int n) { key.Turn(n); return key.Shut(); }  void Listen(Player p) { pressed = new Pressed(p.Attack); any = new Pressed<int>(p.Attack); } }
struct Spot { float x, y, z; }      // three numbers that come back at once, each somewhere else
struct Map { static Spot Where(int n) { return new Spot { x = n, y = n * 2, z = 1 }; }  static float High(int n) { return Where(n).y - Where(n + 1).y; }
static Spot Between(int n) { Spot a = Where(n), b = Where(n + 1); return new Spot { x = a.x + (b.x - a.x) * 0.5f, y = .., z = .. }; }  static Spot Next(int n) { return Where(n + 3); } }
class Ghost { Coin Grab(object a) { return a as Coin; }  string Read(Door d) { return d.Sign(); }  static int Rich(Coin c) { return c.Worth + count; }
void Keep(Purse p) { p.coins[1] = p.best; last = (object)(Shade)p.full; any = (object)p.empty; } }  enum Shade { Dark, Light }

class Counter { static int count; Coin thing; object any; int size; int more;
static object Same(object a) { return a; }
void Put(object a) { any = a; thing = (Coin)Same(thing); }          // through a pointer to the field, and it asks for the class twice. every c# event looks like that
int Grow(int n) { size += n; return size; }
void Swap(int n) { int t = more; more = size + n; size = t; } }
'''
VOID, INT, STR, BOOL, FLOAT, INTS, LONG, SINT, ENEMIES, COINS = 60, 61, 62, 71, 72, 73, 74, 75, 76, 77
OBJECT, PLAYER, ENEMY, BAG, STATS, SHOP, COIN, PURSE, MAKER, BOTH = 2, 30, 31, 33, 34, 35, 36, 37, 38, 39   # every 5th type is a struct. BOTH has fields that share a spot
P, E, B, S, C, U, M, X, W, T, H, G = 120, 124, 132, 140, 144, 148, 152, 128, 112, 108, 92, 96      # their first methods. each has 4, with one thing they take
SPOT, MAP = 44, 39
names = {'Type1': 'Enumerator', 'Type44': 'Spot', 'Type39': 'Map', 'Type30': 'Player', 'Type31': 'Enemy', 'Type33': 'Bag', 'Type34': 'Stats', 'Type35': 'Shop', 'Type36': 'Coin', 'Type37': 'Purse', 'Type38': 'Maker', 'Type16': 'Delegate', 'Type17': 'MulticastDelegate', 'Type22': 'Pressed', 'Type20': 'Door', 'Type21': 'ILock', 'Type23': 'Hall', 'Type24': 'Ghost', 'Type18': 'Enum', 'Type59': 'Boolean', 'Type54': 'Int32', 'Type52': 'Single', 'Type51': 'Char', 'Type29': 'Shade', 'Type26': 'Exception', 'Type27': 'Broken', 'Type28': 'Mixer', 'Type25': 'Tools', 'Type9': 'RuntimeTypeHandle', 'Type14': 'RuntimeFieldHandle', 'Type13': 'Type', 'Type12': 'RuntimeHelpers', 'Type2': 'Object', 'Method8': '.ctor', 'Assembly0.dll': 'mscorlib.dll', 'Assembly1.dll': 'Assembly-CSharp.dll', 'Assembly2.dll': 'UnityEngine.CoreModule.dll'}
returns, params, fields, flags, takes = {8: VOID}, {}, {}, {}, {8: 0}
def method(i, name, back, arg=None, kind=0, static=False):
    names[f'Method{i}'] = name; returns[i] = back
    if not arg: takes[i] = 0; return
    if i < 90: takes[i] = 1   # the first ones take two
    p = 90 + i if i >= 90 else i * 2; names[f'param{p}'] = arg; params[p] = kind; flags[i] = 0x16 if static else 6
def field(i, name, kind): names[f'field{i}'] = name; fields[i] = kind
method(P, 'TakeDamage', INT, 'amount', INT); method(P + 1, 'Attack', VOID, 'power', INT); method(P + 2, 'Total', INT, 'start', INT); method(P + 3, 'IsAlive', BOOL, 'p', PLAYER, True)
method(E, 'Hit', INT, 'damage', INT); method(E + 1, 'Title', STR, 'n', INT); method(E + 2, 'Move', VOID, 'by', FLOAT); method(E + 3, 'Power', INT, 'n', INT)
method(B, 'Find', INT, 'want', INT); method(B + 1, 'Fill', VOID, 'with', INT); method(B + 2, 'Digits', INT, 'n', INT); method(B + 3, 'HitAll', VOID, 'power', INT)
method(S, 'Weak', INT, 'most', INT); method(S + 1, 'Rows', VOID, 'n', INT); method(S + 2, 'Wait', INT, 'n', INT); method(S + 3, 'Last', INT, 'want', INT)
method(C, '.ctor', VOID, 'worth', INT); method(C + 1, 'get_Worth', INT); method(C + 2, 'set_Worth', VOID, 'value', INT); method(C + 3, 'get_Rare', BOOL)
method(U, '.ctor', VOID, 'size', INT); method(U + 1, 'Add', VOID, 'worth', INT); method(U + 2, 'Both', INT, 'c', COIN); method(U + 3, 'get_Lucky', INT, 'n', INT)
method(M, 'Make', MAKER, 'who', STR, True); method(M + 1, 'Pay', VOID, 'n', INT); method(M + 2, 'Count', VOID, 'n', INT, True); method(M + 3, '.ctor', VOID)
method(X, 'Same', OBJECT, 'a', OBJECT, True); method(X + 1, 'Put', VOID, 'a', OBJECT); method(X + 2, 'Grow', INT, 'n', INT); method(X + 3, 'Swap', VOID, 'n', INT)
method(W, 'Mix', COIN, 'c', COIN, True); method(W + 1, 'Sum', INT, 'n', INT, True); method(W + 2, 'Name', STR, 'n', INT, True); method(W + 3, 'Checked', COIN, 'c', COIN, True)
method(T, '.ctor', VOID, 'why', STR); method(T + 1, 'Fail', VOID, 'why', STR, True); method(T + 2, 'Need', INT, 'c', COIN, True)
# 0x46 = virtual, places = which slot
DELEGATE, PRESSED, LOCK, DOOR = 16, 22, 21, 20
method(64, 'Combine', DELEGATE, 'a', DELEGATE, True); takes[64] = 2; names['param129'] = 'b'; params[129] = DELEGATE
method(65, 'Remove', DELEGATE, 'a', DELEGATE, True); takes[65] = 2; names['param131'] = 'b'; params[131] = DELEGATE
# an event is a field and two methods. the first static one is right where the statics start
method(104, 'add_Failed', VOID, 'value', PRESSED, True); method(105, 'remove_Failed', VOID, 'value', PRESSED, True); method(106, 'Level', INT, 'n', INT, True); method(107, 'Watch', VOID, 'p', PRESSED, True)
method(88, '.ctor', VOID, 'object', OBJECT); takes[88] = 2; names['param177'] = 'method'; params[177] = LONG
method(89, 'Invoke', VOID, 'n', INT); method(90, 'BeginInvoke', OBJECT, 'n', INT); takes[90] = 1; method(91, 'EndInvoke', VOID)
method(80, 'Open', INT, 'n', INT); method(81, 'Sign', STR); method(84, 'Turn', VOID, 'n', INT); method(85, 'Shut', BOOL)
flags.update({80: 0x446, 81: 0x446, 84: 0x446, 85: 0x446}); places = {80: 4, 81: 5, 84: 0, 85: 1}
method(H, 'add_OnPress', VOID, 'value', PRESSED); method(H + 1, 'Enter', INT, 'n', INT); method(H + 2, 'Leave', BOOL, 'n', INT); method(H + 3, 'Listen', VOID, 'p', PLAYER)
method(G, 'Grab', COIN, 'a', OBJECT); method(G + 1, 'Read', STR, 'd', DOOR); method(G + 2, 'Rich', INT, 'c', COIN, True)
method(G + 3, 'Keep', VOID, 'p', PURSE); SHADE = 29
method(102, 'Room', INT, 'n', INT); method(101, 'After', INT, 'a', OBJECT, True); method(103, 'Plain', INT, 'a', OBJECT, True)
# what gives a new list its numbers, and what `typeof` turns into
method(48, 'InitializeArray', VOID, 'array', OBJECT, True); takes[48] = 2; names['param97'] = 'handle'; params[97] = 14
method(52, 'GetTypeFromHandle', 13, 'handle', 9, True); method(111, 'Numbers', INTS); method(82, 'Kind', 13); method(83, 'Beep', INT, 'n', INT); flags.update({111: 0x16, 82: 0x16, 83: 0x2016})
# T is a different type for a class than for a method
method(0, '.ctor', VOID); method(1, 'Put', VOID, 'a', 65); method(2, 'Get', 78, 'n', INT); method(100, 'Pick', 70, 'a', 70, True)
# what a foreach does: `pairs.GetEnumerator()`, and then MoveNext til there's nothing left. 83 = Enumerator<T, T>, 84 = its second T
method(3, 'GetEnumerator', 83); method(6, 'MoveNext', BOOL); method(7, 'Dispose', VOID)
# which one, what its class got, what it got, its code
# every class shares the code that's there for object, those don't get a row of their own
generic = [(100, -1, [COIN], None), (100, -1, [INT], 'pick_int'), (0, [INT, STR], -1, None), (1, [INT, STR], -1, None), (2, [INT, STR], -1, None), (100, -1, [STR], None),
    (100, -1, [68], 'pick_any'), (0, [INT, 68], -1, 'pair_new'), (1, [INT, 68], -1, 'pair_put'), (2, [INT, 68], -1, 'pair_get'), (2, [68, 68], -1, 'pair_new'),
    (88, [INT], -1, 'new_with_t'), (3, [INT, STR], -1, None), (6, [INT, STR], -1, None), (7, [INT, STR], -1, None), (3, [INT, 68], -1, 'pair_walk'), (6, [INT, 68], -1, 'walk_next'), (7, [INT, 68], -1, 'walk_done')]
names.update(Prop29='Worth', Prop30='Rare')
for k, f in enumerate([('worth', INT), ('next', COIN), ('<Rare>k__BackingField', BOOL), ('marks', INTS), ('weight', FLOAT)]): field(180 + k, *f)
for k, f in enumerate([('coins', COINS), ('best', COIN), ('note', STR), ('full', INT), ('empty', INT)]): field(185 + k, *f)
for k, f in enumerate([('state', INT), ('who', STR), ('owner', PLAYER), ('next', COIN), ('left', INT)]): field(190 + k, *f)
for t in 33, 35:
    for k, f in enumerate([('coins', INTS), ('enemies', ENEMIES), ('owner', PLAYER), ('left', INT), ('open', BOOL)]): field(t * 5 + k, *f)
for k, f in enumerate([('health', INT), ('speed', FLOAT), ('name', STR), ('target', ENEMY), ('scores', INTS)]): field(150 + k, *f)
for k, f in enumerate([('armor', INT), ('hits', INT), ('owner', PLAYER), ('stats', STATS), ('x', FLOAT)]): field(155 + k, *f)
for k, f in enumerate([('low', INT), ('high', INT), ('whole', PLAYER), ('after', INT), ('small', FLOAT)]): field(195 + k, *f)
for k, f in enumerate([('thing', COIN), ('any', OBJECT), ('size', INT), ('more', INT)]): field(161 + k, *f)
for k, f in enumerate([('str', INT), ('dex', INT), ('wis', INT), ('luck', INT), ('sum', INT)]): field(170 + k, *f)
field(160, 'count', SINT)
for k, f in enumerate([('last', OBJECT), ('any', OBJECT), ('two', INT), ('three', INT), ('four', INT)]): field(120 + k, *f)
for k, f in enumerate([('pressed', PRESSED), ('door', DOOR), ('key', LOCK), ('coin', COIN), ('any', OBJECT)]): field(115 + k, *f)
for k, f in enumerate([('why', STR), ('a', INT), ('b', INT), ('c', INT), ('d', INT)]): field(135 + k, *f)
for k, f in enumerate([('first', 65), ('second', 78), ('_items', 79), ('_size', INT), ('_version', INT)]): field(k, *f)
for k, f in enumerate([('list', OBJECT), ('index', INT), ('version', INT), ('current', 84)]): field(5 + k, *f)
fields[9] = SINT
field(125, 'pairs', 64)
for t in 16, 17, 18, 26:   # nothing in an object, or what's in their children starts later
    for k in range(5): fields[t * 5 + k] = SINT
field(130, 'Failed', 82)
for t in 9, 14:   # both are only a pointer
    for k in range(5): fields[t * 5 + k] = SINT if k else LONG
for k, n in enumerate('xyz'): field(SPOT * 5 + k, n, FLOAT)
fields[SPOT * 5 + 3] = fields[SPOT * 5 + 4] = SINT
for k, (n, back) in enumerate((('Where', SPOT), ('High', FLOAT), ('Between', SPOT), ('Next', SPOT))): method(MAP * 4 + k, n, back, 'n', INT, True)
fields[15] = 80   # 0x100 = has data in the file
names['Type32'] = 'Counter'
before = '''
#undef E
#define E __attribute__((visibility("default"), noinline))
typedef struct Class { char a[STATICS]; void *statics; char b[STARTED - STATICS - 8]; int started; char c[0x127 - STARTED - 4]; char bits; } Class;
#define HEAD Class *klass; void *monitor;
typedef struct { HEAD int length; unsigned short chars[1]; } String;
typedef struct { HEAD void *bounds; u64 max; int items[1]; } Ints;
typedef struct Enemy Enemy; typedef struct { int str, dex, wis, luck, sum; } Stats;
typedef struct { float x, y, z; } Spot; E Spot m156(int n, void *method); typedef struct { HEAD int health; float speed; String *name; Enemy *target; Ints *scores; } Player;
struct Enemy { HEAD int armor, hits; Player *owner; Stats stats; float x; };
typedef struct { HEAD void *bounds; u64 max; Enemy *items[1]; } Enemies; typedef struct { HEAD Ints *coins; Enemies *enemies; Player *owner; int left; char open; } Bag;
extern void *volatile text3, *volatile text4; extern Class *volatile counter_class, *volatile coin_class, *volatile coins_class, *volatile maker_class, *volatile broken_class, *volatile shade_class, *volatile lock_class, *volatile error_class, *volatile pressed_class, *volatile pressed_int;
__attribute__((noinline)) void set_up(void *slot) { __asm__ volatile("" :: "r"(slot) : "memory"); }
// for the one who cleans up memory
__attribute__((noinline)) void barrier(void *at, void *what) { __asm__ volatile("" :: "r"(at), "r"(what) : "memory"); }
__attribute__((noinline)) void start_class(Class *k) { __asm__ volatile("" :: "r"(k) : "memory"); }
__attribute__((noinline, noreturn)) void null_error(void) { __asm__ volatile("brk 1"); __builtin_unreachable(); }
__attribute__((noinline)) void throw0(void) { __asm__ volatile("brk 2"); }
// real ones go through a lot of others before anything gets thrown, and only the first one says it never comes back
#define DEEPER(n, m) __attribute__((noinline)) void throw##n(void) { throw##m(); __asm__ volatile("nop"); }
DEEPER(1, 0) DEEPER(2, 1) DEEPER(3, 2) DEEPER(4, 3) DEEPER(5, 4) DEEPER(6, 5) DEEPER(7, 6) DEEPER(8, 7) DEEPER(9, 8)
__attribute__((noinline, noreturn)) void range_error(void) { throw9(); __builtin_unreachable(); }
__attribute__((noinline, noreturn)) void cast_error(void) { throw9(); __asm__ volatile("nop"); __builtin_unreachable(); }
__attribute__((noinline, noreturn)) void throw_it(void *what, void *method) { __asm__ volatile("" :: "r"(what), "r"(method)); throw9(); __builtin_unreachable(); }
// some lines are a func of their own when there's a lot of them
E void check2(void *p) { if (!p) null_error(); }
E void start2(Class *k) { if (!k->started) start_class(k); }
E __attribute__((noinline)) void *is_a(void *o, Class *k) { void *r; __asm__ volatile("csel %0, %1, xzr, ne" : "=r"(r) : "r"(o), "r"(k) : "memory"); return r; }
E __attribute__((noinline)) void *box_it(Class *k, void *v) { void *r; __asm__ volatile("add %0, %1, %2" : "=&r"(r) : "r"(k), "r"(v) : "memory"); return r; }
// what's in a box, and a hop to it because the real ones have that too
E __attribute__((noinline)) void *open_real(void *o) { return (char *)o + 16; }
E __attribute__((noinline)) void *open_it(void *o) { return open_real(o); }
// the classes it always needs, looked up by name
struct { void *dll, *object, *boolean, *character, *int32, *single, *more; } basic;
E __attribute__((noinline)) void *from_name(void *dll, const char *space, const char *name) { void *r; __asm__ volatile("add %0, %1, %2" : "=&r"(r) : "r"(space), "r"(name), "r"(dll) : "memory"); return r; }
E void look_up_basics(void *dll) { basic.dll = dll; basic.object = from_name(basic.dll, "System", "Object"); basic.boolean = from_name(basic.dll, "System", "Boolean"); basic.character = from_name(basic.dll, "System", "Char"); basic.int32 = from_name(basic.dll, "System", "Int32"); basic.single = from_name(basic.dll, "System", "Single"); }
// always in the same place, what ghidra said about it is saved somewhere
__attribute__((section(".beeps"))) static const char beeps[] = " sounds\\0make_a_beep";
typedef struct { char *lib; u64 lib_size; char *name; u64 name_size; int call, text, takes; char exact; } Outside;
E __attribute__((noinline)) void *outside(Outside *a) { void *r; __asm__ volatile("ldr %0, [%1]" : "=r"(r) : "r"(a) : "memory"); return r; }
E __attribute__((noinline)) void *wrong_kind(void) { void *r; __asm__ volatile("mov %0, #8" : "=r"(r) : : "memory"); return r; }
E __attribute__((noinline)) void *swap_in(void *volatile *at, void *to, void *from) { void *was = from; __atomic_compare_exchange_n(at, &was, to, 0, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST); barrier((void *)at, to); return was; }
// what a class has: 0xb0 = its interfaces and where their slots start, 0x12e = how many, 0x138 = the slots
typedef struct { void *code, *method; } Slot; typedef struct { Class *k; int at; } Has;
__attribute__((noinline)) Slot *look_up(void *o, Class *k, int slot) { Slot *r; __asm__ volatile("add %0, %1, %w3, uxtw; add %0, %0, %2" : "=&r"(r) : "r"(o), "r"(k), "r"(slot) : "memory"); return r; }
#define CLASS(o) (*(char **)(o))
static inline Slot *slot_of(void *o, Class *k, int slot) { char *c = CLASS(o); u64 n = *(unsigned short *)(c + 0x12e); if (n) { Has *h = *(Has **)(c + 0xb0); do { if (h->k == k) return (Slot *)(c + (long)(h->at + slot) * 16 + 0x138); n--; h++; } while (n); } return look_up(o, k, slot); }
#define VIRTUAL(o, n, how) ((how)*(void **)(CLASS(o) + 0x138 + n * 16))
#define ITS(o, n) *(void **)(CLASS(o) + 0x140 + n * 16)
static inline void check(void *p) { if (!p) null_error(); }
static inline void inside(int i, u64 max) { if ((unsigned)i >= (unsigned)max) range_error(); }
typedef struct Coin { HEAD int worth; struct Coin *next; char rare; Ints *marks; float weight; } Coin;
typedef struct { HEAD void *bounds; u64 max; Coin *items[1]; } Coins; typedef struct { Coin up; Coins *coins; Coin *best; String *note; int full, empty; } Purse; typedef struct { HEAD int state; String *who; Player *owner; Coin *next; int left; } Maker; typedef struct { HEAD Coin *thing; void *any; int size; int more; } Counter;
__attribute__((noinline)) void *make_object(Class *k) { void *o; __asm__ volatile("mov %0, %1" : "=r"(o) : "r"(k) : "memory"); return o; }
__attribute__((noinline)) void *make_list(Class *k, unsigned n) { void *o; __asm__ volatile("add %0, %1, %w2, uxtw" : "=r"(o) : "r"(k), "r"(n) : "memory"); return o; }
// a real game does these thousands of times, that's how they get recognized
#define ONE(n) E void more##n(Purse *p) { Coin *c = make_object(coin_class); m8(c, 0); p->best = c; barrier(&p->best, c); __asm__ volatile("nop"); }
E void m8(void *this, void *method); ONE(0) ONE(1) ONE(2) ONE(3) ONE(4) ONE(5)
#define THREE(n) E void *boxed##n(int v) { int here = v; return box_it(shade_class, &here); } E void *as##n(void *a) { void *c = is_a(a, coin_class); if (!c) cast_error(); return c; } E int swapped##n(Purse *p, void *a) { void *o = p->best; return swap_in((void **)&p->best, a, o) == o; }  E void locked##n(void *o) { Slot *s = slot_of(o, lock_class, 0); ((void (*)(void *, void *))s->code)(o, s->method); }
THREE(0) THREE(1) THREE(2) THREE(3) THREE(4) THREE(5)
#define TWO(n) E int at##n(Ints *a, int i) { set_up(a); inside(i, a->max); return a->items[i] + n; }
TWO(0) TWO(1) TWO(2) TWO(3) TWO(4) TWO(5)
E __attribute__((noinline)) void *pick_any(void *a, void *method) { __asm__ volatile("" : "+r"(a) : "r"(method)); return a; }
E __attribute__((noinline)) void new_with_t(void *this, void *object, long to, void *method) { __asm__ volatile("nop; nop" :: "r"(this), "r"(object), "r"(to)); }
E __attribute__((noinline)) int pick_int(int a, void *method) { __asm__ volatile("nop" : "+r"(a) : "r"(method)); return a; }
E __attribute__((noinline)) void pair_new(void *this, void *method) { __asm__ volatile("nop" : : "r"(this), "r"(method)); }
E __attribute__((noinline)) void pair_put(void *this, int a, void *method) { __asm__ volatile("nop" : : "r"(this), "r"(a), "r"(method)); }
E __attribute__((noinline)) String *pair_get(void *this, int n, void *method) { __asm__ volatile("nop" : "+r"(this) : "r"(n), "r"(method)); return this; }
typedef struct { HEAD int first; String *second; void *items; int size, version; } Pairs; typedef struct { void *list; int index, version; void *current; } Walk; E __attribute__((noinline)) Walk pair_walk(Pairs *this, void *method) { Walk w = {this, 0, this->version, 0}; __asm__ volatile("nop" : : "r"(method)); return w; }
E __attribute__((noinline)) char walk_next(Walk *this, void *method) { __asm__ volatile("nop" : : "r"(method)); Pairs *p = this->list; if ((unsigned)this->index >= (unsigned)p->size) { this->current = 0; return 0; } this->current = ((void **)p->items)[4 + this->index++]; return 1; }
E __attribute__((noinline)) void walk_done(Walk *this, void *method) { __asm__ volatile("nop" : : "r"(this), "r"(method)); }
 E int m101(void *a, void *method); typedef struct { HEAD int first; String *second; void *items; int size, version; Pairs *pairs; } Tools; typedef struct { HEAD String *why; int a, b, c, d; } Broken; typedef struct { HEAD void *pressed, *door, *key; Coin *coin; void *any; } Hall; typedef struct { HEAD void *last, *any; int two, three, four; } Ghost; E void *m64(void *a, void *b, void *method); E void m88(void *this, void *object, long to, void *method); E void m108(Broken *this, String *why, void *method);
#define SETUP(...) static char ready; if (!ready) { __VA_ARGS__; ready = 1; }
E void m8(void *this, void *method); E void m144(Coin *this, int worth, void *method); E int m145(Coin *this, void *method); E void m146(Coin *this, int value, void *method); E int m151(Purse *this, int n, void *method);
#define START(k) if (HAS_START(k) && !k->started) start_class(k);
E int m124(Enemy *this, int damage, void *method); E int m120(Player *this, int amount, void *method);
'''
# the globals the code gets its strings and classes from: what kind, its number, and what the feed has to call it
slots = {'ints_class': (1, 73, 'arr_a5'), 'text3': (5, 3, 'str_3'), 'text4': (5, 4, 'str_4'), 'counter_class': (1, 32, 'cls_32'), 'coin_class': (1, 36, 'cls_36'), 'coins_class': (1, 77, 'arr_ac36'), 'maker_class': (1, 38, 'cls_38'), 'lock_class': (1, 21, 'cls_21'), 'shade_class': (1, 29, 'cls_29'), 'error_class': (1, 26, 'cls_26'), 'pressed_class': (1, 22, 'cls_22'), 'pressed_int': (1, 81, 'typ_81'), 'attack_method': (3, 121, 'mth_121'), 'broken_class': (1, 27, 'cls_27'), 'fail_method': (3, 109, 'mth_109'), 'need_method': (3, 110, 'mth_110'),
    'pair_class': (1, 64, 'typ_64'), 'pick_coin': (6, 0, 'gen_0'), 'pick_n': (6, 1, 'gen_1'), 'pair_ctor': (6, 2, 'gen_2'), 'put_n': (6, 3, 'gen_3'), 'get_n': (6, 4, 'gen_4'), 'walk_n': (6, 12, 'gen_12'), 'next_n': (6, 13, 'gen_13'), 'done_n': (6, 14, 'gen_14'),
    # the first two only end up in script.json
    'some_type': (2, 63, 'hnd_63'), 'some_method': (3, 120, 'mth_120'), 'some_field': (4, 3, 'fld_3')}
script = {'ints_class': ('ScriptMetadata', dict(Name='int[]_TypeInfo', Signature='Il2CppClass*')), **{f'{n.lower()}_class': ('ScriptMetadata', dict(Name=f'Fake.Space.{t}_TypeInfo', Signature=f'Fake_Space_{t}_c*')) for n, t in (('lock', 'ILock'), ('shade', 'Shade'), ('pressed', 'Pressed'))}, 'attack_method': ('ScriptMetadataMethod', dict(Name='Method$Fake.Space.Player.Attack()', MethodAddress='m121')), 'error_class': ('ScriptMetadata', dict(Name='Fake.Space.Exception_TypeInfo', Signature='Fake_Space_Exception_c*')), 'broken_class': ('ScriptMetadata', dict(Name='Fake.Space.Broken_TypeInfo', Signature='Fake_Space_Broken_c*')), **{f'{n}_method': ('ScriptMetadataMethod', dict(Name=f'Method$Fake.Space.Broken.{n.title()}()', MethodAddress=f'm{T + k}')) for k, n in ((1, 'fail'), (2, 'need'))}, 'pair_class': ('ScriptMetadata', dict(Name='Fake.Space.Type0<int, string>_TypeInfo', Signature='Fake_Space_Type0_int__string__c*')), 'pressed_int': ('ScriptMetadata', dict(Name='Fake.Space.Pressed<int>_TypeInfo', Signature='Fake_Space_Pressed_int__c*')), 'maker_class': ('ScriptMetadata', dict(Name='Fake.Space.Maker_TypeInfo', Signature='Fake_Space_Maker_c*')), 'text3': ('ScriptString', dict(Value='the "big" boss')), 'text4': ('ScriptString', dict(Value='boss')), 'counter_class': ('ScriptMetadata', dict(Name='Fake.Space.Counter_TypeInfo', Signature='Fake_Space_Counter_c*')),
    'coin_class': ('ScriptMetadata', dict(Name='Fake.Space.Coin_TypeInfo', Signature='Fake_Space_Coin_c*')), 'coins_class': ('ScriptMetadata', dict(Name='Fake.Space.Coin[]_TypeInfo', Signature='Il2CppClass*')),
    'some_type': ('ScriptMetadata', dict(Name='Fake.Space.Type3[]_var', Signature='Il2CppType*')), 'some_method': ('ScriptMetadataMethod', dict(Name='Method$Fake.Space.Player.TakeDamage()', MethodAddress='m120')),
    'some_field': ('ScriptMetadata', dict(Name='Field$Fake.Space.Type3.field15', Signature=None))}
def inside_class(ver):
    # il2cpp's class got two pointers more in 24.1, and one more in 24.2
    a, b = {'24.0': (0xa0, 0xbc), '24.1': (0xb8, 0xd8)}.get(ver, (0xb8, 0xe0 if float(ver) < 39 else 0xe4))   # newer ones ask the one behind it
    return f'\n#define STATICS {a}\n#define STARTED {b}\n'
def filled(ver):
    # til 26 they start empty and a list in the metadata says what goes in, after that the lib has it
    # 107 threw kind 2 out, so everything after it is one lower
    V = float(ver)
    c = ''.join(f'{"Class" if k == 1 else "void"} *volatile {n} = (void *){0 if V < 27 else f"{(k - (V >= 107 and k > 1)) << 29 | i << 1 | 1}ul"};' for n, (k, i, _) in slots.items())
    # the older ones also ask if there's anything to set up
    return c + '\n#define HAS_START(k) ' + ('(k->bits & 2)' if V < 27 else '1') + '\n'
code = {
 P: 'E int m120(Player *this, int amount, void *method) { int h = this->health; this->health = h - amount; if (this->health < 0) this->health = 0; return this->health; }',
 P + 1: 'E void m121(Player *this, int power, void *method) { Enemy *t = this->target; check(t); m124(t, power * 2, 0); }',
 P + 2: 'E int m122(Player *this, int start, void *method) { int i = 0; for (;;) { Ints *a = this->scores; check(a); if (i >= (int)a->max) return start; if ((unsigned)i >= (unsigned)a->max) range_error(); start += a->items[i]; i++; } }',
 P + 3: 'E char m123(Player *p, void *method) { check(p); return p->health > 0; }',
 E: 'E int m124(Enemy *this, int damage, void *method) { if (damage - this->armor > 0) { Player *o = this->owner; check(o); m120(o, damage - this->armor, 0); this->hits = this->hits + 1; } return this->armor; }',
 E + 1: 'E String *m125(Enemy *this, int n, void *method) { static char ready; if (!ready) { set_up(&text3); set_up(&text4); ready = 1; } if (n > 9) return text3; return text4; }',
 E + 2: 'E void m126(Enemy *this, float by, void *method) { static char ready; if (!ready) { set_up(&counter_class); ready = 1; } this->x = this->x + by * 0.5f; Class *k = counter_class; if (HAS_START(k) && !k->started) start_class(k); int *n = k->statics; *n = *n + 1; }',
 E + 3: 'E int m127(Enemy *this, int n, void *method) { return this->stats.str * this->stats.dex + n; }',
 # loops the way il2cpp writes them: jump to the check, and everything gets read again every time
 B: 'E int m132(Bag *this, int want, void *method) { int i = 0; goto check; body: { Ints *a = this->coins; check(a); inside(i, a->max); if (a->items[i] != want) goto next; return i; } next: i = i + 1; check: { Ints *a = this->coins; check(a); if (i < (int)a->max) goto body; } return -1; }',
 B + 1: 'E void m133(Bag *this, int with, void *method) { int i = 0; goto check; body: { Ints *a = this->coins; check(a); inside(i, a->max); a->items[i] = with; } i = i + 1; check: { Ints *a = this->coins; check(a); if (i < (int)a->max) goto body; } }',
 B + 2: 'E int m134(Bag *this, int n, void *method) { int d = 0; goto check; body: n = n / 10; d = d + 1; check: if (n > 0) goto body; return d; }',
 B + 3: 'E void m135(Bag *this, int power, void *method) { Enemies *a = this->enemies; int i = 0; goto check; body: { check(a); inside(i, a->max); Enemy *e = a->items[i]; check(e); m124(e, power, 0); } i = i + 1; check: check(a); if (i < (int)a->max) goto body; }',
 S: 'E int m140(Bag *this, int most, void *method) { int sum = 0; Enemies *a = this->enemies; int i = 0; goto check; body: { check(a); inside(i, a->max); Enemy *e = a->items[i]; if (!e) goto next; if (e->hits > most) goto done; sum = sum + e->armor; } next: i = i + 1; check: check(a); if (i < (int)a->max) goto body; done: return sum; }',
 S + 1: 'E void m141(Bag *this, int n, void *method) { int i = 0; goto check; body: { int j = 0; goto check2; body2: { Player *o = this->owner; check(o); m120(o, j, 0); } j = j + 1; check2: if (j < i) goto body2; } i = i + 1; check: if (i < n) goto body; }',
 S + 2: 'E int m142(Bag *this, int n, void *method) { again: { Player *o = this->owner; check(o); n = m120(o, n, 0); } if (n > 5) goto again; return n; }',
 48: 'E __attribute__((noinline)) void m48(void *array, void *handle, void *method) { __asm__ volatile("nop" :: "r"(array), "r"(handle) : "memory"); }',
 52: 'E __attribute__((noinline)) void *m52(void *handle, void *method) { __asm__ volatile("nop" : "+r"(handle) :: "memory"); return handle; }',
 111: 'E Ints *m111(void *method) { SETUP(set_up(&ints_class); set_up(&some_field)) Ints *a = make_list(ints_class, 3); m48(a, some_field, 0); return a; }',
 156: 'E __attribute__((noinline)) Spot m156(int n, void *method) { Spot s = {n, n * 2, 1}; return s; }',
 157: 'E float m157(int n, void *method) { float y = m156(n, 0).y; return y - m156(n + 1, 0).y; }',
 158: 'E Spot m158(int n, void *method) { Spot a = m156(n, 0), b = m156(n + 1, 0); Spot s = {a.x + (b.x - a.x) * 0.5f, a.y + (b.y - a.y) * 0.5f, a.z + (b.z - a.z) * 0.5f}; return s; }',
 159: 'E Spot m159(int n, void *method) { return m156(n + 3, 0); }',
 # in another lib
 83: 'E int m83(int n, void *method) { static int (*f)(int); if (!f) { Outside a = {(char *)beeps + 1, 6, (char *)beeps + 8, 11, 0, 2, 4, 0}; f = outside(&a); } return f(n); }',
 82: 'E void *m82(void *method) { SETUP(set_up(&coin_class)) return m52((char *)coin_class + 0x20, 0); }',
 S + 3: 'E int m143(Bag *this, int want, void *method) { Ints *a = this->coins; check(a); int i = (int)a->max - 1; goto check; body: { Ints *a = this->coins; check(a); inside(i, a->max); if (a->items[i] != want) goto next; return i; } next: i = i - 1; check: if (i >= 0) goto body; return -1; }',
 8: 'E __attribute__((noinline)) void m8(void *this, void *method) { __asm__ volatile("" :: "r"(this)); }',
 C: 'E void m144(Coin *this, int worth, void *method) { this->weight = 1.5f; m8(this, 0); this->worth = worth; }',
 C + 1: 'E int m145(Coin *this, void *method) { return this->worth * 2; }',
 C + 2: 'E void m146(Coin *this, int value, void *method) { this->worth = value + 1; }',
 C + 3: 'E char m147(Coin *this, void *method) { return this->rare; }',
 U: 'E void m148(Purse *this, int size, void *method) { SETUP(set_up(&coins_class); set_up(&text4)) String *t = text4; this->note = t; barrier(&this->note, t); m144(&this->up, size, 0); Coins *a = make_list(coins_class, size); this->coins = a; barrier(&this->coins, a); }',
 U + 1: 'E void m149(Purse *this, int worth, void *method) { SETUP(set_up(&coin_class)) Coin *c = make_object(coin_class); check(c); m144(c, worth, 0); check(c); m146(c, 3, 0); this->best = c; barrier(&this->best, c); }',
 U + 2: 'E int m150(Purse *this, Coin *c, void *method) { check(c); int n = m145(c, 0); return n + m151(this, 3, 0); }',
 U + 3: 'E int m151(Purse *this, int n, void *method) { return this->full * n; }',
 M: 'E Maker *m152(String *who, void *method) { SETUP(set_up(&maker_class)) Maker *o = make_object(maker_class); m8(o, 0); o->state = 0; o->who = who; barrier(&o->who, who); return o; }',
 M + 1: 'E void m153(Maker *this, int n, void *method) { Player *o = this->owner; if (o) { m120(o, n, 0); Coin *c = this->next; if (c) { m146(c, n, 0); return; } } null_error(); }',
 M + 2: 'E void m154(int n, void *method) { SETUP(set_up(&counter_class)) Class *k = counter_class; START(k) int *c = k->statics; *c = *c + n; k = counter_class; START(k) c = k->statics; *c = *c + 1; k = counter_class; START(k) c = k->statics; *c = *c * n; }',
 M + 3: 'E void m155(Maker *this, void *method) { m8(this, 0); }',
 64: 'E void *m64(void *a, void *b, void *method) { __asm__ volatile("" : "+r"(a) : "r"(b), "r"(method)); return a; }',
 65: 'E __attribute__((noinline)) void *m65(void *a, void *b, void *method) { __asm__ volatile("nop" : "+r"(a) : "r"(b), "r"(method)); return a; }',
 104: 'E void m104(void *value, void *method) { SETUP(set_up(&error_class); set_up(&pressed_class)) void *a = *(void **)error_class->statics, *was; do { was = a; void *d = m64(a, value, 0); if (d && *(void **)d != pressed_class) cast_error(); a = swap_in(error_class->statics, d, was); } while (a != was); }',
 105: 'E void m105(void *value, void *method) { SETUP(set_up(&error_class); set_up(&pressed_class)) void *a = *(void **)error_class->statics, *was; do { was = a; void *d = m65(a, value, 0); if (d && *(void **)d != pressed_class) cast_error(); a = swap_in(error_class->statics, d, was); } while (a != was); }',
 106: 'E int m106(int n, void *method) { return n + 3; }',
 107: 'E void m107(void *p, void *method) { void m104(void *, void *); m104(p, 0); }',
 88: 'E void m88(void *this, void *object, long to, void *method) { __asm__ volatile("nop" :: "r"(this), "r"(object), "r"(to)); }',
 H: 'E void m92(Hall *this, void *value, void *method) { SETUP(set_up(&pressed_class)) void *a = this->pressed, *was; do { was = a; void *d = m64(a, value, 0), *n; if (!d) n = 0; else { n = is_a(d, pressed_class); if (!n) cast_error(); } a = swap_in(&this->pressed, n, was); } while (a != was); }',
 H + 1: 'E int m93(Hall *this, int n, void *method) { void *d = this->door; check(d); return VIRTUAL(d, 4, int (*)(void *, int, void *))(d, n, ITS(d, 4)) + 1; }',
 H + 2: 'E char m94(Hall *this, int n, void *method) { SETUP(set_up(&lock_class)) void *k = this->key; check(k); Slot *s = slot_of(k, lock_class, 0); ((void (*)(void *, int, void *))s->code)(k, n, s->method); k = this->key; check(k); s = slot_of(k, lock_class, 1); return ((char (*)(void *, void *))s->code)(k, s->method) & 1; }',
 H + 3: 'E void m95(Hall *this, Player *p, void *method) { SETUP(set_up(&pressed_class); set_up(&pressed_int); set_up(&attack_method)) void *d = make_object(pressed_class); m88(d, p, (long)attack_method, 0); this->pressed = d; barrier(&this->pressed, d); d = make_object(pressed_int); new_with_t(d, p, (long)attack_method, 0); this->any = d; barrier(&this->any, d); void m105(void *, void *); m105(this->pressed, 0); }',
 G: 'E void *m96(void *this, void *a, void *method) { SETUP(set_up(&coin_class)) return is_a(a, coin_class); }',
 G + 1: 'E void *m97(void *this, void *d, void *method) { check2(d); return VIRTUAL(d, 5, void *(*)(void *, void *))(d, ITS(d, 5)); }',
 G + 2: 'E int m98(Coin *c, void *method) { SETUP(set_up(&coin_class); set_up(&counter_class)) check2(c); int n = m145(c, 0); start2(counter_class); return n + *(int *)counter_class->statics; }',
 G + 3: 'E void m99(Ghost *this, Purse *p, void *method) { SETUP(set_up(&shade_class)) check(p); Coins *a = p->coins; Coin *c = p->best; check(a); if (c && !is_a(c, *(Class **)(CLASS(a) + 0x40))) throw_it(wrong_kind(), 0); if ((unsigned)a->max <= 1) range_error(); a->items[1] = c; barrier(&a->items[1], c); int s = p->full; void *o = box_it(shade_class, &s); this->last = o; barrier(&this->last, o); int e = p->empty; o = box_it(basic.int32, &e); this->any = o; barrier(&this->any, o); }',
 T: 'E void m108(Broken *this, String *why, void *method) { m8(this, 0); this->why = why; barrier(&this->why, why); }',
 T + 1: 'E void m109(String *why, void *method) { SETUP(set_up(&broken_class)) Broken *b = make_object(broken_class); m108(b, why, 0); set_up(&fail_method); throw_it(b, fail_method); }',
 T + 2: 'E int m110(Coin *c, void *method) { SETUP(set_up(&coin_class)) if (!c) { set_up(&broken_class); Broken *b = make_object(broken_class); set_up(&text4); m108(b, text4, 0); set_up(&need_method); throw_it(b, need_method); } return m145(c, 0); }',
 101: 'E int m101(void *a, void *method) { check(a); if (*(void **)(CLASS(a) + 0x40) != *(void **)((char *)basic.int32 + 0x40)) cast_error(); return *(int *)open_it(a) + 1; }',
 103: 'E int m103(void *a, void *method) { if (a && *(void **)a == basic.int32) return *(int *)open_it(a) * 3; return 7; }',
 102: 'E int m102(Tools *this, int n, void *method) { SETUP(set_up(&walk_n); set_up(&next_n); set_up(&done_n)) Pairs *p = this->pairs; check(p); Walk e = pair_walk(p, walk_n); while (walk_next(&e, next_n)) n += m101(e.current, 0); walk_done(&e, done_n); p = this->pairs; check(p); return p->size + this->first + n; }',
 W: 'E Coin *m112(Coin *c, void *method) { SETUP(set_up(&pick_coin)) return pick_any(c, pick_coin); }',
 W + 1: 'E int m113(int n, void *method) { SETUP(set_up(&pick_n)) return pick_int(n, pick_n) + 1; }',
 W + 2: 'E String *m114(int n, void *method) { SETUP(set_up(&pair_class); set_up(&pair_ctor); set_up(&put_n); set_up(&get_n)) void *p = make_object(pair_class); pair_new(p, pair_ctor); check(p); pair_put(p, n, put_n); return pair_get(p, 3, get_n); }',
 W + 3: 'E Coin *m128(Coin *a, void *method); E Coin *m115(Coin *c, void *method) { check(c); return m128(c, 0); }',
 X: 'E Coin *m128(Coin *a, void *method) { __asm__ volatile("" : "+r"(a)); return a; }',
 X + 1: 'E Coin *m128(Coin *a, void *method); E void m129(Counter *this, Coin *a, void *method) { SETUP(set_up(&coin_class)) this->any = a; barrier(&this->any, a); Coin **at = &this->thing, *c = m128(*at, 0); if (!c) *at = 0; else { Class *k = coin_class; if (((void **)c)[0] != k) cast_error(); *at = c; if (((void **)c)[0] != k) cast_error(); } barrier(at, c); }',
 X + 2: 'E int m130(Counter *this, int n, void *method) { return this->size += n; }',
 X + 3: 'E void m131(Counter *this, int n, void *method) { int *a = &this->more, *b = &this->size, t = *a; *a = *b + n; *b = t; }',
}
if __name__ == '__main__':
    out, ver = sys.argv[1:3]
    if float(ver) >= 107: del slots['some_type'], script['some_type']   # those don't have that kind
    here = os.path.dirname(os.path.abspath(__file__)); how = out + '/game.json'
    json.dump(dict(generic=generic, places=places, classes={21: 0xa1, BOTH: 0x111, 54: 0x101}, missing=[0, 1, 2, 3, 6, 100, 80, 81, 84, 85], names=names, returns=returns, params=params, fields=fields, flags={**flags, 'cc': '-Os -fno-strict-aliasing -Wl,--section-start=.beeps=0x40000'}, takes=takes, props={COIN: 2, 0: 29}, getters={29: 1, 30: 3}, setters={29: 2}, parents={0: 68, 25: 64, COIN: 68, PURSE: COIN, MAKER: 68, 32: 68, 28: 68, 26: 68, 27: 26, 16: 68, 17: 16, 18: 68, 20: 68, 21: 68, 23: 68, 24: 68, 22: 17, 29: 18}, basics=[('basic', 8 * n + 8, f'cls_{c}') for n, c in enumerate((OBJECT, 59, 51, 54, 52))], spaces={1: 'System.Collections.Generic', **{i: 'System' for i in (OBJECT, 9, 12, 13, 14, 51, 52, 54, 59)}}, kinds={1: 0x11, OBJECT: 0x1c, 59: 2, 54: 8, 52: 0xc, 51: 3}, bits={1: 1, STATS: 1, BOTH: 1, 9: 1, 14: 1, 19: 1, SPOT: 1}, text={3: 'the "big" boss', 4: 'boss'}, before=inside_class(ver) + before + filled(ver), code=code, slots=[(n, s[2]) for n, s in slots.items()], script=script, usages=[k << 29 | i for k, i, _ in slots.values()],
        events={6: ['Failed', PRESSED, 0, 1]}, event_in=26, offsets={26: [0, 8, 12, 16, 20], 25: [48, 56, 64, 72, 80], SPOT: [16, 20, 24, 0, 0], 9: [16, 0, 0, 0, 0], 14: [16, 0, 0, 0, 0], 24: [16, 24, 32, 36, 40], 23: [16, 24, 32, 40, 48], 27: [16, 24, 28, 32, 36], PLAYER: [16, 20, 24, 32, 40], ENEMY: [16, 20, 24, 32, 52], STATS: [16, 20, 24, 28, 32], 32: [0, 16, 24, 32, 36], BAG: [16, 24, 32, 40, 44], SHOP: [16, 24, 32, 40, 44], COIN: [16, 24, 32, 40, 48], PURSE: [56, 64, 72, 80, 84], MAKER: [16, 24, 32, 40, 48], BOTH: [16, 20, 16, 24, 16]}, sizes={SPOT: 28, 9: 24, 14: 24, 19: 28, 0: 64, 25: 88, 23: 56, 24: 44, 20: 16, 16: 16, 17: 16, 18: 16, 22: 24, 26: 16, 27: 40, 32: 40, STATS: 36, MAKER: 56, BOTH: 32, PLAYER: 48, ENEMY: 56, BAG: 48, SHOP: 48, COIN: 56, PURSE: 88}), open(how, 'w'))
    subprocess.check_call([sys.executable, here + '/clean.py', out + '/game.dat', ver, how]); subprocess.check_call([sys.executable, here + '/link.py', out, ver, how])
