// a better looking guess crashes on a bad pointer first, the emulator has to survive that. and so do copies that go past the last address there is
#include "pre.h"
NI void bad(u8 *p) { for (int i = 0; i < 64; i++) p[i] ^= p[i + 1]; for (int i = 0; i < 64; i++) p[i] ^= p[i + 2]; for (int i = 0; i < 64; i++) p[i] ^= 5;
  load_file("other.bin"); for (int i = 0; i < 9999; i++) ((volatile u8 *)0x123456789000)[i] = p[i] ^ 1; }
NI int init(void) { u8 *m = load_file("global-metadata.dat"); g = m; memcpy((u8 *)-64, m, 4096); memcpy((u8 *)-64, m + 4096, 4096); for (u32 i = 0; i < SIZE; i++) m[i] ^= KEY(i); return m[0]; }
