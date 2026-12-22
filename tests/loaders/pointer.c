// file name sits behind a relocated pointer. built with normal, relr and android packed relocs
#include "pre.h"
const char *volatile names[2] = {"other.bin", "global-metadata.dat"};
NI int init(void) { u8 *m = load_file(names[1]); g = m; for (u32 i = 0; i < SIZE; i++) m[i] ^= KEY(i); return m[0]; }
