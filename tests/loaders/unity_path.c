// builds the path the way unity's own loader does: data folder + "Metadata" + file name, then open + fstat + mmap.
// "Metadata" on its own is a folder, answering that one early hands the file to the func that joins paths
#include "pre.h"
int fstat(int, void *);
NI char *join(const char *a, const char *b, char *o) { char *p = o; while (*a) *p++ = *a++; *p++ = '/'; while (*b) *p++ = *b++; *p = 0; return o; }
NI u8 *load(int unused) { char *dir = malloc(256), *path = malloc(256); u32 st[32];
  join(join("/data/il2cpp", "Metadata", dir), "global-metadata.dat", path);
  int f = open(path, 0); if (f < 0 || fstat(f, st)) return 0; u8 *s = mmap(0, st[12], 1, 2, f, 0), *o = malloc(st[12]);
  for (u32 i = 0; i < SIZE; i++) o[i] = s[i] ^ KEY(i); return o; }
NI int init(void) { g = load(1); return g ? g[0] : 0; }
