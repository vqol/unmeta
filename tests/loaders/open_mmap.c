// straight to libc, no wrapper func to catch
#include "pre.h"
NI int init(void) { int f = open("global-metadata.dat", 0); if (f < 0) return 0; u8 *m = mmap(0, SIZE, 3, 2, f, 0); g = m; for (u32 i = 0; i < SIZE; i++) m[i] ^= KEY(i); return m[0]; }
