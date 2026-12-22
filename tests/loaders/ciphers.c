// every common way to scramble a file. built twice: as a loader that undoes it, and (-DHOST) as the tool that does it
// undo(out, in, n) gets the whole file. FRONT = extra bytes in front of the real data, WHOLE = size of the scrambled file
#ifndef HOST
#include "pre.h"
#else
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
typedef unsigned char u8; typedef unsigned int u32; typedef unsigned long u64;
#define NI __attribute__((noinline))
#endif
#define KEY2(i) (u8)((i) * 13 + 5)
#define ROL(x, n) ((x) << (n) | (x) >> (32 - (n)))
static const u32 K[4] = {0x11223344, 0x55667788, 0x99aabbcc, 0xddeeff01};
#define EACH for (u32 i = 0; i < n; i++)
#ifndef FRONT
#define FRONT 0
#endif

#if defined(ADD)            // no xor anywhere
NI void undo(u8 *o, const u8 *s, u32 n) { EACH o[i] = s[i] - KEY2(i); }
void hide(u8 *o, const u8 *s, u32 n) { EACH o[i] = s[i] + KEY2(i); }
#elif defined(NIBBLES)      // no key at all
NI void undo(u8 *o, const u8 *s, u32 n) { EACH o[i] = s[i] << 4 | s[i] >> 4; }
#define hide undo
#elif defined(FLIP)
NI void undo(u8 *o, const u8 *s, u32 n) { EACH o[i] = ~s[i]; }
#define hide undo
#elif defined(TABLE)        // byte for byte lookup
#ifdef HOST
void hide(u8 *o, const u8 *s, u32 n) { EACH o[i] = s[i] * 167 + 41; }
#else
static u8 box[256];
NI void undo(u8 *o, const u8 *s, u32 n) { for (u32 i = 0; i < 256; i++) box[(u8)(i * 167 + 41)] = i; EACH o[i] = box[s[i]]; }
#endif
#elif defined(BACKWARDS)
NI void undo(u8 *o, const u8 *s, u32 n) { EACH o[i] = s[n - 1 - i]; }
#define hide undo
#elif defined(CHAIN)        // every byte depends on the one before
NI void undo(u8 *o, const u8 *s, u32 n) { u8 p = 77; EACH { u8 c = s[i]; o[i] = (c ^ p) - 9; p = c; } }
void hide(u8 *o, const u8 *s, u32 n) { u8 p = 77; EACH p = o[i] = (u8)(s[i] + 9) ^ p; }
#elif defined(XTEA)
NI void block(u32 *v) { u32 a = v[0], b = v[1], s = 0x9e3779b9u * 32; for (int r = 0; r < 32; r++) { b -= ((a << 4 ^ a >> 5) + a) ^ (s + K[s >> 11 & 3]); s -= 0x9e3779b9u; a -= ((b << 4 ^ b >> 5) + b) ^ (s + K[s & 3]); } v[0] = a; v[1] = b; }
NI void undo(u8 *o, const u8 *s, u32 n) { u32 *w = (u32 *)o; memcpy(o, s, n); for (u32 i = 0; i + 8 <= n; i += 8) block(w + i / 4); }
void hide(u8 *o, const u8 *in, u32 n) { u32 *w = (u32 *)o; memcpy(o, in, n); for (u32 i = 0; i + 8 <= n; i += 8, w += 2) { u32 a = w[0], b = w[1], s = 0; for (int r = 0; r < 32; r++) { a += ((b << 4 ^ b >> 5) + b) ^ (s + K[s & 3]); s += 0x9e3779b9u; b += ((a << 4 ^ a >> 5) + a) ^ (s + K[s >> 11 & 3]); } w[0] = a; w[1] = b; } }
#elif defined(XXTEA)        // the whole file is one block, done from the end to the start, 6 times over
#define MX (((z >> 5 ^ y << 2) + (y >> 3 ^ z << 4)) ^ ((sum ^ y) + (K[p & 3 ^ e] ^ z)))
NI void undo(u8 *o, const u8 *s, u32 len) { memcpy(o, s, len); u32 *v = (u32 *)o, n = len / 4, p, e, q = 6 + 52 / n, sum = q * 0x9e3779b9u, y = v[0], z;
  do { e = sum >> 2 & 3; for (p = n - 1; p > 0; p--) { z = v[p - 1]; y = v[p] -= MX; } z = v[n - 1]; y = v[0] -= MX; sum -= 0x9e3779b9u; } while (sum); }
void hide(u8 *o, const u8 *s, u32 len) { memcpy(o, s, len); u32 *v = (u32 *)o, n = len / 4, p, e, q = 6 + 52 / n, sum = 0, z = v[n - 1], y;
  while (q--) { sum += 0x9e3779b9u; e = sum >> 2 & 3; for (p = 0; p < n - 1; p++) { y = v[p + 1]; z = v[p] += MX; } y = v[0]; z = v[n - 1] += MX; } }
#elif defined(CHACHA)
#define Q(a, b, c, d) a += b; d = ROL(d ^ a, 16); c += d; b = ROL(b ^ c, 12); a += b; d = ROL(d ^ a, 8); c += d; b = ROL(b ^ c, 7);
NI void undo(u8 *o, const u8 *s, u32 n) {
  for (u32 at = 0; at < n; at += 64) { u32 x[16] = {0x61707865, 0x3320646e, 0x79622d32, 0x6b206574, 1, 2, 3, 4, 5, 6, 7, 8, at / 64, 9, 10, 11}, y[16];
    for (int i = 0; i < 16; i++) y[i] = x[i];
    for (int r = 0; r < 10; r++) { Q(y[0], y[4], y[8], y[12]) Q(y[1], y[5], y[9], y[13]) Q(y[2], y[6], y[10], y[14]) Q(y[3], y[7], y[11], y[15]) Q(y[0], y[5], y[10], y[15]) Q(y[1], y[6], y[11], y[12]) Q(y[2], y[7], y[8], y[13]) Q(y[3], y[4], y[9], y[14]) }
    for (int i = 0; i < 16; i++) y[i] += x[i];
    for (u32 i = 0; i < 64 && at + i < n; i++) o[at + i] = s[at + i] ^ ((u8 *)y)[i]; } }
#define hide undo
#elif defined(PAGES)        // nothing changed, just the 4 KB pages in another order
NI void undo(u8 *o, const u8 *s, u32 n) { u32 p = n / 4096; for (u32 i = 0; i < p; i++) memcpy(o + i * 4096, s + (p - 1 - i) * 4096, 4096); memcpy(o + p * 4096, s + p * 4096, n % 4096); }
#define hide undo
#elif defined(IV)           // 16 random bytes in front that the key comes from. (* 5 because clang 21 miscompiles a plain [i & 15] here)
NI void undo(u8 *o, const u8 *s, u32 n) { EACH o[i] = s[i + 16] ^ (u8)(s[i * 5 & 15] + i); }
void hide(u8 *o, const u8 *s, u32 n) { for (u32 i = 0; i < 16; i++) o[i] = i * 37 + 11; EACH o[i + 16] = s[i] ^ (u8)(o[i * 5 & 15] + i); }
#elif defined(PACKED)       // squashed, then xor'd: runs of the same byte become (byte, byte, count)
NI u32 unpack(u8 *o, const u8 *s, u32 n) { u32 w = 0; for (u32 i = 0; w < n; ) { u8 c = o[w++] = s[i] ^ KEY2(i); i++; if (w > 1 && o[w - 2] == c && w < n + 1) { u8 k = s[i] ^ KEY2(i); i++; while (k--) o[w++] = c; } } return w; }
NI void undo(u8 *o, const u8 *s, u32 n) { unpack(o, s, n); }
u32 hide(u8 *o, const u8 *s, u32 n) { u32 w = 0; for (u32 i = 0; i < n; ) { o[w++] = s[i]; i++; if (i > 1 && s[i - 1] == s[i - 2]) { u32 k = 0; while (k < 255 && i + k < n && s[i + k] == s[i - 1]) k++; o[w++] = k; i += k; } } for (u32 i = 0; i < w; i++) o[i] ^= KEY2(i); return w; }
#elif defined(TWICE)        // two different ones on top of each other, with a buffer in between
NI void one(u8 *o, const u8 *s, u32 n) { EACH o[i] = s[i] ^ KEY2(i); }
NI void two(u8 *o, const u8 *s, u32 n) { EACH o[i] = s[i] - (u8)(i >> 3); }
#ifdef HOST
void hide(u8 *o, const u8 *s, u32 n) { EACH o[i] = (u8)(s[i] + (u8)(i >> 3)) ^ KEY2(i); }
#else
NI void undo(u8 *o, const u8 *s, u32 n) { u8 *t = malloc(n); one(t, s, n); two(o, t, n); }
#endif
#endif

#ifdef HOST
int main(int c, char **a) {
  static u8 in[1 << 26], out[1 << 27]; FILE *f = fopen(a[1], "rb"); u32 n = fread(in, 1, sizeof in, f), w = n + FRONT; fclose(f);
#ifdef PACKED
  w = hide(out, in, n);
#else
  hide(out, in, n);
#endif
  f = fopen(a[2], "wb"); fwrite(out, 1, w, f); return fclose(f);
}
#else
NI int init(void) { u8 *s = load_file("global-metadata.dat"), *o = malloc(SIZE); g = o; undo(o, s, SIZE); return o[0]; }
#endif
