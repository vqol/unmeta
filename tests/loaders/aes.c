// hardware aes, one round per block. no eor anywhere
#include <arm_neon.h>
#include "pre.h"
NI int init(void) { u8 *m = load_file("global-metadata.dat"); g = m; uint8x16_t k = vdupq_n_u8(0x42);
  for (u32 i = 0; i + 16 <= SIZE; i += 16) vst1q_u8(m + i, vaesimcq_u8(vaesdq_u8(vld1q_u8(m + i), k))); return m[0]; }
