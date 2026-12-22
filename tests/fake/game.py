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
'''
VOID, INT, STR, BOOL, FLOAT, INTS, LONG, SINT = 60, 61, 62, 71, 72, 73, 74, 75
PLAYER, ENEMY, STATS = 30, 31, 34   # every 5th type is a struct
P, E, ST = 120, 124, 136             # their first methods. each has 4, with one thing they take
names = {'Type30': 'Player', 'Type31': 'Enemy', 'Type34': 'Stats', 'Assembly0.dll': 'mscorlib.dll', 'Assembly1.dll': 'Assembly-CSharp.dll', 'Assembly2.dll': 'UnityEngine.CoreModule.dll'}
returns, params, fields, flags = {}, {}, {}, {}
def method(i, name, back, arg, kind, static=False):
    names[f'Method{i}'] = name; returns[i] = back; names[f'param{90 + i}'] = arg; params[90 + i] = kind; flags[i] = 0x16 if static else 6
def field(i, name, kind): names[f'field{i}'] = name; fields[i] = kind
method(P, 'TakeDamage', INT, 'amount', INT); method(P + 1, 'Attack', VOID, 'power', INT); method(P + 2, 'Total', INT, 'start', INT); method(P + 3, 'IsAlive', BOOL, 'p', PLAYER, True)
method(E, 'Hit', INT, 'damage', INT); method(E + 1, 'Title', STR, 'n', INT); method(E + 2, 'Move', VOID, 'by', FLOAT); method(E + 3, 'Power', INT, 'n', INT)
for k, f in enumerate([('health', INT), ('speed', FLOAT), ('name', STR), ('target', ENEMY), ('scores', INTS)]): field(150 + k, *f)
for k, f in enumerate([('armor', INT), ('hits', INT), ('owner', PLAYER), ('stats', STATS), ('x', FLOAT)]): field(155 + k, *f)
for k, f in enumerate([('str', INT), ('dex', INT), ('wis', INT), ('luck', INT), ('sum', INT)]): field(170 + k, *f)
field(160, 'count', SINT)
names['Type32'] = 'Counter'
before = '''
#undef E
#define E __attribute__((visibility("default"), noinline))
typedef struct Class { char a[0xb8]; void *statics; char b[0x20]; int started; } Class;
#define HEAD Class *klass; void *monitor;
typedef struct { HEAD int length; unsigned short chars[1]; } String;
typedef struct { HEAD void *bounds; u64 max; int items[1]; } Ints;
typedef struct Enemy Enemy; typedef struct { int str, dex, wis, luck, sum; } Stats;
typedef struct { HEAD int health; float speed; String *name; Enemy *target; Ints *scores; } Player;
struct Enemy { HEAD int armor, hits; Player *owner; Stats stats; float x; };
#define SLOT(kind, i) (void *)((u64)kind << 29 | i << 1 | 1)
void *volatile text3 = SLOT(5, 3), *volatile text4 = SLOT(5, 4); Class *volatile counter_class = SLOT(1, 32);
__attribute__((noinline)) void set_up(void *slot) { __asm__ volatile("" :: "r"(slot) : "memory"); }
__attribute__((noinline)) void start_class(Class *k) { __asm__ volatile("" :: "r"(k) : "memory"); }
__attribute__((noinline, noreturn)) void null_error(void) { __asm__ volatile("brk 1"); __builtin_unreachable(); }
__attribute__((noinline, noreturn)) void range_error(void) { __asm__ volatile("brk 2"); __builtin_unreachable(); }
static inline void check(void *p) { if (!p) null_error(); }
E int m124(Enemy *this, int damage, void *method);
'''
code = {
 P: 'E int m120(Player *this, int amount, void *method) { int h = this->health; this->health = h - amount; if (this->health < 0) this->health = 0; return this->health; }',
 P + 1: 'E void m121(Player *this, int power, void *method) { Enemy *t = this->target; check(t); m124(t, power * 2, 0); }',
 P + 2: 'E int m122(Player *this, int start, void *method) { int i = 0; for (;;) { Ints *a = this->scores; check(a); if (i >= (int)a->max) return start; if ((unsigned)i >= (unsigned)a->max) range_error(); start += a->items[i]; i++; } }',
 P + 3: 'E char m123(Player *p, void *method) { check(p); return p->health > 0; }',
 E: 'E int m124(Enemy *this, int damage, void *method) { if (damage - this->armor > 0) { Player *o = this->owner; check(o); m120(o, damage - this->armor, 0); this->hits = this->hits + 1; } return this->armor; }',
 E + 1: 'E String *m125(Enemy *this, int n, void *method) { static char ready; if (!ready) { set_up(&text3); set_up(&text4); ready = 1; } if (n > 9) return text3; return text4; }',
 E + 2: 'E void m126(Enemy *this, float by, void *method) { static char ready; if (!ready) { set_up(&counter_class); ready = 1; } this->x = this->x + by * 0.5f; Class *k = counter_class; if (!k->started) start_class(k); int *n = k->statics; *n = *n + 1; }',
 E + 3: 'E int m127(Enemy *this, int n, void *method) { return this->stats.str * this->stats.dex + n; }',
}
if __name__ == '__main__':
    out, ver = sys.argv[1:3]; here = os.path.dirname(os.path.abspath(__file__)); how = out + '/game.json'
    json.dump(dict(names=names, returns=returns, params=params, fields=fields, flags=flags, bits={STATS: 1}, text={3: 'the "big" boss', 4: 'boss'}, before=before, code=code,
        offsets={PLAYER: [16, 20, 24, 32, 40], ENEMY: [16, 20, 24, 32, 52], STATS: [16, 20, 24, 28, 32], 32: [0, 16, 24, 32, 40]}, sizes={STATS: 36, PLAYER: 48, ENEMY: 56}), open(how, 'w'))
    subprocess.check_call([sys.executable, here + '/clean.py', out + '/game.dat', ver, how]); subprocess.check_call([sys.executable, here + '/link.py', out, ver, how])
