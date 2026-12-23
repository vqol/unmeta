// two loaders behind lots of slow funcs. the first one takes a while before it asks for the file, the one right behind it asks
// right away. which one gets picked can't depend on how many cores the computer has
#include "pre.h"
#include "crowd.h"
#define UNDO u8 *m = load_file("global-metadata.dat"); g = m; for (u32 i = 0; i < SIZE; i++) m[i] ^= KEY(i); return m[0];
NI int late(u8 *a) { MIX n++; wait(190000); UNDO }
NI int soon(u8 *a) { n++; UNDO }
