// reads through one small reused buffer, so the bytes are only all there in the final copy
#include "pre.h"
NI int init(void) {
  int f = open("global-metadata.dat", 0); if (f < 0) return 0;
  u8 *t = malloc(1024), *m = malloc(SIZE); g = m; u32 at = 0; long n;
  while ((n = read(f, t, 1024)) > 0) { for (long i = 0; i < n; i++) t[i] ^= KEY(at + i); memcpy(m + at, t, n); at += n; }
  return m[0]; }
