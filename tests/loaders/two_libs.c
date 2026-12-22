// the loader is in libil2cpp.so, but what decrypts is in another lib (-DHELP builds that one)
#include "pre.h"
void *dlopen(const char *, int); void *dlsym(void *, const char *);
typedef void (*undo_t)(u8 *, u32);
#ifdef HELP
__attribute__((visibility("default"))) NI void undo(u8 *m, u32 n) { for (u32 i = 0; i < n; i++) m[i] ^= KEY(i); }
#ifdef HOOK   // puts itself into the game when it gets loaded
__attribute__((constructor)) static void hook(void) { void *h = dlopen("libil2cpp.so", 2); undo_t *slot = dlsym(h, "on_load"); if (slot) *slot = undo; }
#endif
#else
#ifdef HOOK
__attribute__((visibility("default"))) undo_t on_load;
#endif
NI int init(void) { u8 *m = load_file("global-metadata.dat");
#if defined(HOOK)
  g = m; if (on_load) on_load(m, SIZE);
#elif defined(DLSYM)
  undo_t undo = dlsym(dlopen("/data/app/x/lib/arm64/libhelp.so", 2), "undo"); g = m; if (!undo) return 0; undo(m, SIZE);
#else
  void undo(u8 *, u32); g = m; undo(m, SIZE);
#endif
  return m[0]; }
#endif
