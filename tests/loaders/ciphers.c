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
#elif defined(AES)          // plain c aes-128-cbc, tables built when it starts
static u8 S[256], I[256];
static u8 mul(u8 a, u8 b) { u8 r = 0; for (; b; b >>= 1) { if (b & 1) r ^= a; a = a << 1 ^ (a >> 7) * 27; } return r; }
static void tables(void) { u8 p = 1, q = 1; do { p ^= p << 1 ^ (p >> 7) * 27; q ^= q << 1; q ^= q << 2; q ^= q << 4; q ^= (q >> 7) * 9; u8 x = q ^ (u8)(q << 1 | q >> 7) ^ (u8)(q << 2 | q >> 6) ^ (u8)(q << 3 | q >> 5) ^ (u8)(q << 4 | q >> 4) ^ 99; S[p] = x; I[x] = p; } while (p != 1); S[0] = 99; I[99] = 0; }
static void keys(u8 *k) { u8 r = 1; for (int i = 0; i < 16; i++) k[i] = i * 17 + 3; for (int i = 16; i < 176; i += 4) { u8 t[4]; for (int j = 0; j < 4; j++) t[j] = k[i - 4 + j]; if (i % 16 == 0) { u8 a = t[0]; t[0] = S[t[1]] ^ r; t[1] = S[t[2]]; t[2] = S[t[3]]; t[3] = S[a]; r = mul(r, 2); } for (int j = 0; j < 4; j++) k[i + j] = k[i - 16 + j] ^ t[j]; } }
#ifdef HOST
void hide(u8 *o, const u8 *s, u32 n) { u8 k[176], c[16] = {0}; tables(); keys(k); memcpy(o, s, n);
  for (u32 at = 0; at + 16 <= n; at += 16) { u8 b[16], t[16]; for (int i = 0; i < 16; i++) b[i] = s[at + i] ^ c[i] ^ k[i];
    for (int r = 1; r <= 10; r++) { for (int i = 0; i < 16; i++) t[i] = S[b[(i + i % 4 * 4) % 16]]; for (int i = 0; i < 16; i++) { u8 *w = t + i / 4 * 4; b[i] = k[r * 16 + i] ^ (r == 10 ? t[i] : mul(w[i % 4], 2) ^ mul(w[(i + 1) % 4], 3) ^ w[(i + 2) % 4] ^ w[(i + 3) % 4]); } }
    memcpy(c, b, 16); memcpy(o + at, b, 16); } }
#else
NI void block(u8 *o, const u8 *s, const u8 *k) { u8 b[16], t[16]; for (int i = 0; i < 16; i++) b[i] = s[i] ^ k[160 + i];
  for (int r = 9; r >= 0; r--) { for (int i = 0; i < 16; i++) t[(i + i % 4 * 4) % 16] = I[b[i]]; for (int i = 0; i < 16; i++) t[i] ^= k[r * 16 + i]; for (int i = 0; i < 16; i++) { u8 *w = t + i / 4 * 4; b[i] = r ? mul(w[i % 4], 14) ^ mul(w[(i + 1) % 4], 11) ^ mul(w[(i + 2) % 4], 13) ^ mul(w[(i + 3) % 4], 9) : t[i]; } }
  for (int i = 0; i < 16; i++) o[i] = b[i]; }
NI void undo(u8 *o, const u8 *s, u32 n) { static u8 k[176]; tables(); keys(k); memcpy(o, s, n); for (u32 at = 0; at + 16 <= n; at += 16) { block(o + at, s + at, k); for (int i = 0; i < 16; i++) o[at + i] ^= at ? s[at - 16 + i] : 0; } }
#endif
#elif defined(ZLIB) || defined(ZSTREAM) || defined(ZGZIP)   // squashed with real zlib, then xor'd. unpacked by android's own libz
#ifdef HOST
void hide(u8 *o, const u8 *s, u32 n) { EACH o[i] = s[i] ^ KEY2(i); }
#else
int uncompress(u8 *, u64 *, const u8 *, u64); int inflateInit2_(void *, int, const char *, int); int inflate(void *, int); int inflateEnd(void *);
#ifndef BITS
#define BITS 15
#define BITE 1000
#endif
struct z { const u8 *in; u32 nin; u64 tin; u8 *out; u32 nout; u64 tout; u64 rest[8]; };
NI void undo(u8 *o, const u8 *s, u32 n) { u8 *t = malloc(WHOLE); u64 got = n; for (u32 i = 0; i < WHOLE; i++) t[i] = s[i] ^ KEY2(i);
#ifdef ZLIB
  if (uncompress(o, &got, t, WHOLE) || got != n) o[0] = 0;
#else   // small bites, like a game that streams it
  struct z z = {0}; int r = inflateInit2_(&z, BITS, "1.2.11", sizeof z); z.out = o;
  for (u32 at = 0; at < WHOLE && r == 0;) { u32 k = WHOLE - at < BITE ? WHOLE - at : BITE; z.in = t + at; z.nin = k; at += k;
    do { z.nout = 700; r = inflate(&z, 0); } while (r == 0 && z.nout == 0); if (r == -5) r = 0; }   // -5 = wants more, not an error
  if (r != 1 || z.tout != n || z.out != o + n || inflateEnd(&z)) o[0] = 0;
#endif
}
#endif
#elif defined(THREAD) || defined(ONCE)   // simple xor, but in a func that only android itself calls
#ifdef HOST
void hide(u8 *o, const u8 *s, u32 n) { EACH o[i] = s[i] ^ KEY2(i); }
#else
int pthread_create(u64 *, void *, void *(*)(void *), void *); int pthread_join(u64, void **); int pthread_once(int *, void (*)(void)); void pthread_exit(void *);
struct job { u8 *o; const u8 *s; u32 n; }; static struct job J; static int once;
NI void work(void *p) { struct job *j = p; for (u32 i = 0; i < j->n; i++) j->o[i] = j->s[i] ^ KEY2(i); }
static void *thread(void *p) { work(p); pthread_exit(p); return 0; }
static void first(void) { work(&J); }
NI void undo(u8 *o, const u8 *s, u32 n) { struct job j = {o, s, n}; u64 t = 0; J = j;
#ifdef THREAD
  if (pthread_create(&t, 0, thread, &j) || !t || pthread_join(t, 0) || j.o != o) o[0] = 0;
#else
  pthread_once(&once, first);
#endif
}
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
