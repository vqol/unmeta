// the func that gets passed the name is the whole loader, so answering it early skips the decrypt
#include "pre.h"
NI int load(const char *n) { int f = open(n, 0); if (f < 0) return 0; u8 *m = malloc(SIZE); g = m; read(f, m, SIZE); for (u32 i = 0; i < SIZE; i++) m[i] ^= KEY(i); return m[0]; }
NI int init(void) { return load("global-metadata.dat") + 1; }
