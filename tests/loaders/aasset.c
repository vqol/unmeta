// reads the file out of the apk with the android asset api
#include "pre.h"
void *AAssetManager_open(void *, const char *, int); long AAsset_getLength(void *); const void *AAsset_getBuffer(void *);
NI int init(void *mgr) { void *a = AAssetManager_open(mgr, "bin/Data/Managed/Metadata/global-metadata.dat", 3); if (!a) return 0;
  long n = AAsset_getLength(a); const u8 *s = AAsset_getBuffer(a); u8 *m = malloc(n); g = m; memcpy(m, s, n); for (long i = 0; i < n; i++) m[i] ^= KEY(i); return m[0]; }
