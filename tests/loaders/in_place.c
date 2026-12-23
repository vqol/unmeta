// the easy one: open + decrypt in the same func. SLOW = how long it wastes on every byte
#include "pre.h"
#ifndef SLOW
#define SLOW 0
#endif
NI int init(void) { u8 *m = load_file("global-metadata.dat"); g = m; for (u32 i = 0; i < SIZE; i++) { for (volatile int w = 0; w < SLOW; w++); m[i] ^= KEY(i); } return m[0]; }
