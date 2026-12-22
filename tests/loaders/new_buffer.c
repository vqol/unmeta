// decrypts into a new buffer with a plain loop, never calls memcpy
#include "pre.h"
NI int init(void) { u8 *m = load_file("global-metadata.dat"), *o = malloc(SIZE); g = o; for (u32 i = 0; i < SIZE; i++) o[i] = m[i] ^ KEY(i); return o[0]; }
