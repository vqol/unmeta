// rc4 into a new buffer. its state table is on the heap and gets written between every read and output byte
#include "pre.h"
NI int init(void) {
  u8 *m = load_file("global-metadata.dat"), *s = malloc(256), *o = malloc(SIZE); g = o; u32 j = 0, x = 0;
  for (u32 i = 0; i < 256; i++) s[i] = i;
  for (u32 i = 0; i < 256; i++) { j = (j + s[i] + "key"[i % 3]) & 255; u8 t = s[i]; s[i] = s[j]; s[j] = t; }
  j = 0;
  for (u32 i = 0; i < SIZE; i++) { u8 c = m[i]; x = (x + 1) & 255; j = (j + s[x]) & 255; u8 t = s[x]; s[x] = s[j]; s[j] = t; o[i] = c ^ s[(s[x] + s[j]) & 255]; }
  return o[0]; }
