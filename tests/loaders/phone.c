// asks the phone things before it decrypts, and gives up when an answer makes no sense
#include "pre.h"
int snprintf(char *, u64, const char *, ...); int vsnprintf(char *, u64, const char *, __builtin_va_list); long sysconf(int); int __system_property_get(const char *, char *); int memcmp(const void *, const void *, u64);
void *memchr(const void *, int, u64); u64 strnlen(const char *, u64); long strtol(const char *, char **, int); int clock_gettime(int, void *); long ptrace(int, ...); int getpid(void);
int __cxa_guard_acquire(u64 *); void __cxa_guard_release(u64 *); long time(long *); u64 strtoul(const char *, char **, int);
NI int fmt(char *o, u64 n, const char *f, ...) { __builtin_va_list v; __builtin_va_start(v, f); int r = vsnprintf(o, n, f, v); __builtin_va_end(v); return r; }
NI u8 *map(const char *n, u64 size) { int f = open(n, 0); return f < 0 ? 0 : mmap(0, size, 3, 2, f, 0); }
static u64 once; static int set;
NI int init(void) {
#ifdef FORMAT       // the name gets put together, with a bit of everything in it
  char n[128], v[128]; int k = snprintf(n, sizeof n, "%s/%.*s-metadata%c%s", "/data", 6, "globalXXXX", '.', "dat"); if (k != 25) return 1;
  if (fmt(v, sizeof v, "%05d|%-4u|%#lx|%08X|%lld|%s|%%|%zu|%d|%d|%d", -42, 7u, 0xabcdefUL, 0xbeefu, -5LL, "x", 9UL, 1, 2, 3) != 43) return 2;
  const char w[] = "-0042|7   |0xabcdef|0000BEEF|-5|x|%|9|1|2|3"; for (int i = 0; i < sizeof w; i++) if (v[i] != w[i]) return 3;
#else
  const char *n = "global-metadata.dat";
#endif
#ifdef CHECKS
  char p[92]; long t[2] = {0}, t2[2]; if (ptrace(0, 0, 0, 0) < 0) return 4;
  if (__system_property_get("ro.hardware", p) <= 0) return 5; for (char *c = p; *c; c++) if (c[0] == 'g' && c[1] == 'o' && c[2] == 'l') return 6;   // goldfish = emulator
  if (__system_property_get("ro.build.version.sdk", p) <= 0 || strtol(p, 0, 10) < 21) return 7;
  if (__system_property_get("ro.kernel.qemu", p) > 0 && p[0] == '1') return 8;
  if (clock_gettime(1, t) || clock_gettime(1, t2) || t[0] <= 0 || t2[0] < t[0] || t2[0] - t[0] > 1 || time(0) < 1600000000 || getpid() <= 1) return 9;
#endif
#ifdef MISC
  if (strnlen("abcdef", 3) != 3 || memchr("abc", 'c', 3) == 0 || memchr("abc", 'd', 3) || strtoul("0x1F", 0, 0) != 31) return 12;
  if (__cxa_guard_acquire(&once)) { set = 5; __cxa_guard_release(&once); } if (__cxa_guard_acquire(&once)) set = 0; if (set != 5) return 13;
#endif
  u64 page = sysconf(39); if (page < 4096 || page & (page - 1)) return 14;
  u8 *m = map(n, (SIZE + page - 1) & -page); if (!m) return 15; g = m; for (u32 i = 0; i < SIZE; i++) m[i] ^= KEY(i); return 0; }
