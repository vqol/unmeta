// looks around before it decrypts: is somebody watching, and where in memory am i? the key hangs on the second one
#include "pre.h"
char *fgets(char *, int, void *); int sscanf(const char *, const char *, ...); char *strstr(const char *, const char *); int fclose(void *); long getline(char **, u64 *, void *);
int dladdr(const void *, void *); int dl_iterate_phdr(int (*)(void *, u64, void *), void *); long readlink(const char *, char *, u64); int strcmp(const char *, const char *); long strtol(const char *, char **, int);
int access(const char *, int); long close(int); int memcmp(const void *, const void *, u64);
extern const u8 __ehdr_start[] __attribute__((visibility("hidden")));
static const u8 table[64] __attribute__((used, aligned(64))) = {9, 1, 8, 2, 7, 3, 6, 4, 5};
NI u64 where(void);
#if defined(MAPS)
NI u64 where(void) { char l[512], what[5], path[256]; u64 a, b, off; int dev; void *f = fopen("/proc/self/maps", "r"); if (!f) return 0; u64 base = 0, code = 0;
  while (fgets(l, sizeof l, f)) { if (strstr(l, "frida") || strstr(l, "xposed")) return 0; if (sscanf(l, "%lx-%lx %4s %lx %*s %d %255s", &a, &b, what, &off, &dev, path) != 6) continue;
    if (!strstr(path, "/libil2cpp.so")) continue; if (!base && off == 0) base = a; if (what[2] == 'x' && a <= (u64)where && (u64)where < b) code = 1; }
  fclose(f); return code ? base : 0; }
#elif defined(READ)      // no libc helpers, one big read
NI u64 where(void) { static char b[8192]; int f = open("/proc/self/maps", 0); if (f < 0) return 0; int n = 0, k; while (n < sizeof b - 1 && (k = read(f, b + n, 100)) > 0) n += k; close(f); char *s = strstr(b, "libil2cpp.so"); if (!s) return 0;
  while (s > b && s[-1] != '\n') s--; return strtol(s, 0, 16); }
#elif defined(DLADDR)
NI u64 where(void) { struct { const char *n; u64 base; const char *s; u64 at; } i; return dladdr(where, &i) && strstr(i.n, "libil2cpp.so") ? i.base : 0; }
#else
struct info { u64 base; const char *name; const u8 *ph; unsigned short n; };
static int each(void *p, u64 size, void *out) { struct info *i = p; if (size < 32 || !strstr(i->name, "libil2cpp.so")) return 0; for (int k = 0; k < i->n; k++) if (*(u32 *)(i->ph + k * 56) == 1) { *(u64 *)out = i->base + *(u64 *)(i->ph + k * 56 + 16); return 1; } return 0; }
NI u64 where(void) { u64 b = 0; dl_iterate_phdr(each, &b); return b; }
#endif
NI int watched(void) { char *l = 0, p[64]; u64 room = 0; int pid = -1; void *f = fopen("/proc/self/status", "r"); if (!f) return 1; while (getline(&l, &room, f) > 0) if (sscanf(l, "TracerPid: %d", &pid) == 1) break; fclose(f); if (pid) return 1;
  long n = readlink("/proc/self/exe", p, 63); if (n <= 0) return 1; p[n] = 0; if (!strstr(p, "app_process")) return 1;
  int c = 0; if (!(f = fopen("/proc/cpuinfo", "r"))) return 1; while (fgets(p, 64, f)) { if (strstr(p, "Intel") || strstr(p, "ranchu")) return 1; if (!memcmp(p, "processor", 9)) c++; } if (c < 4) return 1;
  return !access("/dev/qemu_pipe", 0) || !access("/system/bin/su", 0) || access("/proc/self/maps", 4); }
NI int init(void) { if (watched()) return 1; u64 base = where(); if (base != (u64)__ehdr_start) return 2; const u8 *t = (const u8 *)(base + ((u64)table - (u64)__ehdr_start));
  int f = open("global-metadata.dat", 0); if (f < 0) return 3; u8 *m = malloc(SIZE); g = m; if (read(f, m, SIZE) != SIZE) return 4; for (u32 i = 0; i < SIZE; i++) m[i] ^= KEY(i) + t[i & 7] - table[i & 7]; return 0; }
