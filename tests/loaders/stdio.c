// fopen/fseek/ftell/fread the whole thing, decrypt in the malloc'd copy
#include "pre.h"
NI int init(void) {
  void *f = fopen("global-metadata.dat", "rb"); if (!f) return 0;
  fseek(f, 0, 2); long n = ftell(f); fseek(f, 0, 0); u8 *m = malloc(n); g = m; fread(m, 1, n, f);
  for (long i = 0; i < n; i++) m[i] ^= KEY(i); return m[0]; }
