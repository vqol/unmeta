// the file is in a box: 4 letters, how big it is inside, how big the box is, then zlib with an xor over it. the game itself can't open that, but
// another lib (-DHELP) puts itself in front of the func that reads files. with -DINNER the game still has to decrypt what comes out
#include "pre.h"
void *dlopen(const char *, int); void *dlsym(void *, const char *); int uncompress(u8 *, u64 *, const u8 *, u64); int close(int); void free(void *);
typedef u8 *(*read_t)(const char *, u32 *);
#ifdef HELP
static read_t old;
static u8 *mine(const char *n, u32 *len) { u8 *b = old(n, len); while (b && *(u32 *)b == 0x58424b50) {   // a box can have another box in it
  u32 inside = *(u32 *)(b + 4), size = *(u32 *)(b + 8); u8 *t = malloc(size), *o = malloc(inside); u64 got = inside;
  for (u32 i = 0; i < size; i++) t[i] = b[12 + i] ^ (u8)(i * 13 + 5);
  if (uncompress(o, &got, t, size)) return 0; free(t); free(b); *len = got; b = o; } return b; }
#ifdef LINKED   // the game asks this lib for the file by itself
static NI u8 *plain(const char *n, u32 *len) { int f = open(n, 0); if (f < 0) return 0; u8 *b = malloc(BOX); *len = read(f, b, BOX); return b; }
__attribute__((visibility("default"))) u8 *read_file(const char *n, u32 *len) { old = plain; return mine(n, len); }
#else
__attribute__((constructor)) static void hook(void) { read_t *slot = dlsym(dlopen("libil2cpp.so", 2), "read_file"); if (!slot) return; old = *slot; *slot = mine; }
#endif
#else
static NI u8 *plain(const char *n, u32 *len) { int f = open(n, 0); if (f < 0) return 0; u8 *b = malloc(BOX); u32 at = 0; for (long k; (k = read(f, b + at, 4096)) > 0;) at += k; close(f); *len = at; return b; }
__attribute__((visibility("default"))) read_t read_file = plain;
NI int init(void) { u32 n = 0; u8 *m = read_file("Metadata/global-metadata.dat", &n); g = m; if (!m || n != SIZE) return 1;
#ifdef INNER
  for (u32 i = 0; i < n; i++) m[i] ^= KEY(i);
#endif
  if (*(u32 *)m != 0xFAB11BAF) return 2; return 0; }
#endif
