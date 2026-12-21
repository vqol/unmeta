// decrypt loop lives two calls below the func that opens the file
#include "pre.h"
NI void dec(u8 *m, u32 n) { for (u32 i = 0; i < n; i++) m[i] ^= KEY(i); }
NI void unlock(u8 *m) { g = m; dec(m, SIZE); }
NI int init(void) { u8 *m = load_file("global-metadata.dat"); unlock(m); return m[0]; }
