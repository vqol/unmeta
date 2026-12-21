// header and body go to two different new buffers
#include "pre.h"
NI int init(void) {
  u8 *m = load_file("global-metadata.dat"), *h = malloc(256), *o = malloc(SIZE); g = o;
  for (u32 i = 0; i < 256; i++) h[i] = m[i] ^ KEY(i);
  for (u32 i = 256; i < SIZE; i++) o[i - 256] = m[i] ^ KEY(i);
  return o[0] + h[0]; }
