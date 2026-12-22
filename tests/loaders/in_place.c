// the easy one: open + decrypt in the same func
#include "pre.h"
NI int init(void) { u8 *m = load_file("global-metadata.dat"); g = m; for (u32 i = 0; i < SIZE; i++) m[i] ^= KEY(i); return m[0]; }
