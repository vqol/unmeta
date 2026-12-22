// file name is scrambled til a constructor fixes it (what string encryption passes do)
#include "pre.h"
#define X(c) c ^ 9
static u8 nm[20] = {X('g'),X('l'),X('o'),X('b'),X('a'),X('l'),X('-'),X('m'),X('e'),X('t'),X('a'),X('d'),X('a'),X('t'),X('a'),X('.'),X('d'),X('a'),X('t'),9};
__attribute__((constructor)) void fix(void) { for (int i = 0; i < 20; i++) ((volatile u8 *)nm)[i] ^= 9; }
NI int init(void) { u8 *m = load_file((char *)nm); g = m; for (u32 i = 0; i < SIZE; i++) m[i] ^= KEY(i); return m[0]; }
