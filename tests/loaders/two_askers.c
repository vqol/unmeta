// two loaders behind lots of slow funcs. the first one takes a while before it asks for the file, the one right behind it asks
// right away. which one gets picked can't depend on how many cores the computer has
#include "pre.h"
extern volatile u32 n; volatile u32 n;
NI void wait(u32 k) { for (u32 i = 0; i < k; i++) n += i; }
#define MIX for (int i = 0; i < 9; i++) a[i] ^= a[i + 9];
#define SLOW(x) NI int slow##x(u8 *a) { wait(60000); MIX n++; MIX n++; MIX n += x; wait(60000); return a[0]; }
#define FOUR(x) SLOW(x##0) SLOW(x##1) SLOW(x##2) SLOW(x##3)
FOUR(1) FOUR(2) FOUR(3) FOUR(4) FOUR(5) FOUR(6) FOUR(7) FOUR(8) FOUR(9)
#define UNDO u8 *m = load_file("global-metadata.dat"); g = m; for (u32 i = 0; i < SIZE; i++) m[i] ^= KEY(i); return m[0];
NI int late(u8 *a) { MIX n++; wait(190000); UNDO }
NI int soon(u8 *a) { n++; UNDO }
