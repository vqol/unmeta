// a lib that unpacks the real app out of core.bin, in a way nobody else uses. one way to get there per #if
#include "pre.h"
typedef void *J; typedef const char *S;
#define E(i, r, ...) ((r(*)(J, __VA_ARGS__))(*(void ***)env)[i])
#define OUT __attribute__((visibility("default"))) NI
void *AAssetManager_fromJava(J, J); void *AAssetManager_open(void *, S, int); long AAsset_getLength(void *); int AAsset_read(void *, void *, u64);
// every byte hangs on the one before it, and nothing that's in the lib is the key as it is
NI void undo(u8 *b, u32 n) { u32 s = 0x1d2c3b4a ^ n; u8 last = 0; for (u32 i = 0; i < n; i++) { s = s * 1103515245 + 12345 + last; u8 c = b[i]; b[i] = (u8)(c - (s >> 16)) ^ (u8)(i * 13); last = c; } }
#if defined(LOADED)      // right when it gets loaded, from where the app copied it to
OUT int JNI_OnLoad(J vm, J r) { int f = open("/data/user/0/com.fake.my_app/files/core.bin", 0); if (f < 0) return -1; u8 *m = malloc(SIZE); g = m; u32 at = 0; int n; while (at < SIZE && (n = read(f, m + at, 3000)) > 0) at += n; undo(m, at); return 0x10006; }
#elif defined(CONTEXT)   // java calls it with its context
OUT void Java_com_fake_my_1app_Shell_attach(J env, J me, J ctx) { J c = E(31, J, J)(env, ctx), am = E(34, J, J, J, ...)(env, ctx, E(33, J, J, S, S)(env, c, "getAssets", "()Landroid/content/res/AssetManager;"));
  void *m = AAssetManager_fromJava(env, am), *a = m ? AAssetManager_open(m, "core.bin", 3) : 0; if (!a) return; u32 n = AAsset_getLength(a); u8 *b = malloc(n); g = b; AAsset_read(a, b, n); undo(b, n); }
#elif defined(BYTES)     // java reads it and hands over the bytes
static J unpack(J env, J c, J in) { int n = E(171, int, J)(env, in); if (n < 100) return 0; J out = E(176, J, int)(env, n); u8 *p = E(184, u8 *, J, u8 *)(env, in, 0), *q = E(184, u8 *, J, u8 *)(env, out, 0); memcpy(q, p, n); undo(q, n); E(192, void, J, void *, int)(env, out, q, 0); return out; }
OUT int JNI_OnLoad(J vm, J r) { J env = 0; if (((int (*)(J, J *, int))(*(void ***)vm)[6])(vm, &env, 0x10006)) return -1; struct { S n, s; void *f; } all[] = {{"unpack", "([B)[B", unpack}}; return E(215, int, J, void *, int)(env, E(6, J, S)(env, "com/fake/my_app/Shell"), all, 1) ? -1 : 0x10006; }
#elif defined(NAME)      // java says which file
OUT int Java_com_fake_my_1app_Shell_byName(J env, J c, J s, int check) { S n = E(169, S, J, u8 *)(env, s, 0); int f = open(n, 0); if (f < 0) return 1; u8 *m = mmap(0, SIZE, 3, 2, f, 0); undo(m, SIZE); g = m; return 0; }
S keep = "core.bin";
#endif
