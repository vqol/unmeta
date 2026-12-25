// talks to the java half of its app, one way per #if
#include "pre.h"
typedef void *J; typedef const char *S;
#define E(i, r, ...) ((r(*)(J, __VA_ARGS__))(*(void ***)env)[i])
#define OUT __attribute__((visibility("default"))) NI
void *AAssetManager_fromJava(J, J); void *AAssetManager_open(void *, S, int); long AAsset_getLength(void *); const void *AAsset_getBuffer(void *);
static J vm; static u8 key[64]; static u32 len;
static J env_now(void) { J e = 0; if (((int (*)(J, J *, int))(*(void ***)vm)[6])(vm, &e, 0x10006)) return 0; return e; }
NI int undo(const u8 *s, u32 n) { if (!len) return 0; u8 *m = malloc(n); g = m; for (u32 i = 0; i < n; i++) m[i] = s[i] ^ KEY(i) ^ key[i % len]; return m[0]; }
NI void keep(J env, J arr) { if (E(228, u8, J)(env, 0)) return; int n = E(171, int, J)(env, arr); if (n > 64) return; E(200, void, J, int, int, u8 *)(env, arr, 0, n, key); len = n; }
NI void keep_text(J env, J s) { S c = E(169, S, J, u8 *)(env, s, 0); u32 n = 0; while (c[n] && n < 64) { key[n] = c[n]; n++; } len = n; E(170, void, J, S)(env, s, c); }

#if defined(STREAM)      // java opens the file and reads it in pieces
OUT int JNI_OnLoad(J v, J r) { vm = v; return 0x10006; }
NI int init(void) { J env = env_now(); if (!env) return 0;
  J k = E(6, J, S)(env, "com/unity3d/player/UnityPlayer"), f = E(144, J, J, S, S)(env, k, "currentActivity", "Landroid/app/Activity;"), act = E(145, J, J, J)(env, k, f);
  J c = E(31, J, J)(env, act), am = E(34, J, J, J, ...)(env, act, E(33, J, J, S, S)(env, c, "getAssets", "()Landroid/content/res/AssetManager;")); if (!am) return 0;
  J ac = E(31, J, J)(env, am), open = E(33, J, J, S, S)(env, ac, "open", "(Ljava/lang/String;)Ljava/io/InputStream;");
  E(34, J, J, J, ...)(env, am, open, E(167, J, S)(env, "not/in/here.txt")); if (!E(228, u8, J)(env, 0)) return 0; E(17, void, J)(env, 0);
  J in = E(34, J, J, J, ...)(env, am, open, E(167, J, S)(env, "bin/Data/Managed/Metadata/global-metadata.dat")); if (!in || E(228, u8, J)(env, 0)) return 0;
  J ic = E(31, J, J)(env, in); int all = E(49, int, J, J, ...)(env, in, E(33, J, J, S, S)(env, ic, "available", "()I")); if (all != SIZE) return 0;
  J read = E(33, J, J, S, S)(env, ic, "read", "([BII)I"), arr = E(176, J, int)(env, all); int at = 0, n;
  while (at < all && (n = E(49, int, J, J, ...)(env, in, read, arr, at, all - at < 5000 ? all - at : 5000)) > 0) at += n;
  u8 *p = E(184, u8 *, J, u8 *)(env, arr, 0); len = 1; return undo(p, at); }
#elif defined(NATIVE)    // java calls this and hands over where the assets are
OUT int Java_com_fake_my_1app_Loader_start(J env, J me, J assets) { void *am = AAssetManager_fromJava(env, assets); if (!am || !E(31, J, J)(env, me)) return 0;
  void *a = AAssetManager_open(am, "bin/Data/Managed/Metadata/global-metadata.dat", 3); if (!a) return 0; len = 1; return undo(AAsset_getBuffer(a), AAsset_getLength(a)); }
#elif defined(ASK) || defined(MIXED) || defined(FIELD) || defined(UNKNOWN)   // asks java for the key
OUT int JNI_OnLoad(J v, J r) { vm = v; return 0x10006; }
NI int init(void) { u8 *m = load_file("global-metadata.dat"); J env = env_now(); if (!env) return 0; J k = E(6, J, S)(env, "com/fake/my_app/Keys");
#if defined(ASK)
  keep_text(env, E(114, J, J, J, ...)(env, k, E(113, J, J, S, S)(env, k, "get", "()Ljava/lang/String;")));
#elif defined(MIXED)
  union { long j; J l; int i; } a[2]; a[0].l = E(167, J, S)(env, "salt"); a[1].i = 11;
  keep(env, E(116, J, J, J, void *)(env, k, E(113, J, J, S, S)(env, k, "mixed", "(Ljava/lang/String;I)[B"), a));
#elif defined(FIELD)
  keep(env, E(145, J, J, J)(env, k, E(144, J, J, S, S)(env, k, "made", "[B")));
#else
  keep_text(env, E(114, J, J, J, ...)(env, k, E(113, J, J, S, S)(env, k, "secret", "()Ljava/lang/String;")));
#endif
  return undo(m, SIZE); }
#elif defined(TOLD)      // java tells it the key by itself, right after it got loaded. one is found by its name, one gets handed to java
static int set(J env, J c, J arr, long check) { if (check != 1234567890123L) return 0; u32 n = len; u8 old[64]; for (u32 i = 0; i < n; i++) old[i] = key[i]; keep(env, arr); for (u32 i = 0; i < len && n; i++) key[i] ^= old[i % n]; return 1; }
OUT void Java_com_fake_my_1app_Keys_init(J env, J c, J s) { keep_text(env, s); }
OUT int JNI_OnLoad(J v, J r) { vm = v; J env = env_now(); struct { S n, s; void *f; } all[] = {{"setKey", "([BJ)I", set}}; return E(215, int, J, void *, int)(env, E(6, J, S)(env, "com/fake/my_app/Keys"), all, 1) ? -1 : 0x10006; }
NI int init(void) { return undo(load_file("global-metadata.dat"), SIZE); }
#endif
