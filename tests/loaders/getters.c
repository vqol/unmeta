// the file never gets decrypted as a whole. init only keeps it (and opens the header), after that every getter opens just the bit it's asked for.
// every section has its own key. -DHOST builds what locks the file. HDR = header size, STEP = numbers per section in there
#include "pre.h"
#ifdef HOST
int main(int c, char **v) { static u8 file[1 << 20], out[1 << 20]; void *f = fopen(v[1], "rb"); fread(file, 1, sizeof file, f);
  int fputc(int, void *), fclose(void *); u8 *hdr = file, *b = file;
#else
#ifdef CROWD
#include "crowd.h"
#endif
static u8 *hdr, *made[64];
#ifndef SKIP
#define SKIP 2
#endif
#endif
#define AT(k) ((u32 *)hdr)[2 + (k) * STEP]
#define LEN(k) ((u32 *)hdr)[3 + (k) * STEP]
#define COUNT ((HDR - 8) / 4 / STEP)
#define K(k, i) (u8)(KEY(i) + (k) * 31 + 77)
#define SMALL_K(at, i) (u8)((at) * 13 + (i) * 5 + 9)   // key starts over for every string and row
#define STRING_K(at, i) (u8)(SMALL_K(at, i) | 128)   // never makes a 0, that's still where it ends
#ifdef HOST
#ifdef BULK
  for (u32 i = 0, s = 0; i < LEN(2); i++) { u8 *c = b + AT(2) + i; if (*c) *c ^= STRING_K(s, i - s); else s = i + 1; }
#endif
  for (u32 i = 0; i < sizeof file; i++) out[i] = b[i] ^ KEY(i);
#if !defined(CHUNKS) && !defined(BULK)
  for (u32 i = HDR; i < SIZE; i++) out[i] = 0xEE;   // what's between the sections is junk
  for (u32 k = 0; k < COUNT; k++) for (u32 i = 0; i < LEN(k); i++) out[AT(k) + i] = b[AT(k) + i] ^ K(k, i);
#ifdef HALF
  for (u32 k = 0; k < COUNT; k++) for (u32 i = 0; i < LEN(k); i++) out[AT(k) + i] ^= (u8)(i * 3 + 1);
#endif
#ifdef LATER
  for (u32 i = 0; i < LEN(LATER); i++) out[AT(LATER) + i] ^= (u8)(i * 3 + 1);
#endif
#ifdef SMALL
  for (u32 i = 0, s = 0; i < LEN(2); i++) { out[AT(2) + i] = b[AT(2) + i] ^ SMALL_K(s, i - s); if (!b[AT(2) + i]) s = i + 1; }
  for (u32 i = 0; i < LEN(1); i++) out[AT(1) + i] = 0xEE;
  for (u32 r = 0; r < LEN(0) / 8; r++) { u32 *l = (u32 *)(b + AT(0)) + r * 2; for (u32 i = 0; i < l[0]; i++) out[AT(1) + l[1] + i] = b[AT(1) + l[1] + i] ^ SMALL_K(r, i); }
  for (u32 i = 0; i < LEN(5); i++) out[AT(5) + i] = b[AT(5) + i] ^ SMALL_K(i / 36, i % 36);
#endif
#endif
  f = fopen(v[2], "wb"); for (u32 i = 0; i < SIZE; i++) fputc(out[i], f); fclose(f); return 0; }
#else
#ifdef BULK   // init opens all of it, but every string has one more layer that only comes off when somebody asks for it
static u8 done[SIZE];
#if BULK == 4   // and here nobody can ask, it needs more than a number
NI u8 *string(u32 a, u32 b, u32 c, u32 *how) { u32 at = how[5];
#else
NI u8 *string(u32 at) {
#endif
#if BULK == 3
  u8 *s = made[2] + at;
#else
  u8 *s = g + AT(2) + at;
#endif
#if BULK == 2   // right where it is, and only once
  if (!done[at]) { done[at] = 1; for (u32 i = 0; s[i]; i++) s[i] ^= STRING_K(at, i); }
  return s; }
#else
  u32 n = 0; while (s[n]) n++; u8 *o = malloc(n + 1); for (u32 i = 0; i < n; i++) o[i] = s[i] ^ STRING_K(at, i); o[n] = 0; return o; }
#endif
NI int init(void) {
  u8 *m = load_file("global-metadata.dat"), *o = BULK == 2 ? m : malloc(SIZE);
#if BULK == 3   // every section goes somewhere else
  hdr = malloc(HDR); for (u32 i = 0; i < HDR; i++) hdr[i] = m[i] ^ KEY(i);
  for (u32 k = 0; k < COUNT; k++) { made[k] = malloc(LEN(k)); for (u32 i = 0, at = AT(k); i < LEN(k); i++) made[k][i] = m[at + i] ^ KEY(at + i); }
#else
  for (u32 i = 0; i < SIZE; i++) o[i] = m[i] ^ KEY(i); g = hdr = o;
#endif
  // it needs some of them right away, and then something goes wrong
  u32 how[6]; for (u32 at = 0, n = 0; n < 9; n++) { how[5] = at;
#if BULK == 4
    u8 *s = string(0, 0, 0, how);
#else
    u8 *s = string(at);
#endif
    while (*s) s++, at++; at++; }
  return *(volatile int *)0x1e60884; }
#else
long pread(int, void *, u64, long); static int file; u8 *section(u32);
NI int init(void) {
#if defined(READ)   // its own copy of the file
  int f = open("global-metadata.dat", 0); u8 *m = malloc(SIZE); read(f, m, SIZE); g = m;
#elif defined(PREAD)   // not even that, every getter reads its bit out of the file
  file = open("global-metadata.dat", 0); u8 *m = malloc(HDR); pread(file, m, HDR, 0);
#else
  u8 *m = load_file("global-metadata.dat"); g = m;
#endif
#ifndef CHUNKS
  u8 *h = malloc(HDR); for (u32 i = 0; i < HDR; i++) h[i] = m[i] ^ KEY(i); hdr = h;
#endif
#ifdef EAGER   // all but the strings right away
  for (u32 k = 0; k < COUNT; k++) if (k != SKIP) section(k);
#endif
  return 1; }
// two that are no help: one only copies, one makes something else out of it
NI u8 *copy(u32 k) { if (k >= COUNT || !hdr) return 0; u32 n = LEN(k); u8 *o = malloc(n), *b = g + AT(k); for (u32 i = 0; i < n; i++) ((volatile u8 *)o)[i] = b[i]; return o; }
NI u32 *info(u32 k) { if (k >= COUNT || !hdr || !LEN(k)) return 0; u32 *o = malloc(16), *b = (u32 *)(g + AT(k)); o[0] = *b ^ 0x5555; o[1] = k; return o; }
#ifdef CHUNKS
static u8 buf[256];
NI u8 *page(u32 p) { for (u32 i = 0; i < 256; i++) buf[i] = g[p * 256 + i] ^ KEY(p * 256 + i); return buf; }
#else
#ifndef HIDE
#define HIDE -1
#endif
#ifdef SMALL
#define HIDDEN(k) ((k) == 1 || (k) == 2 || (k) == 5 || (k) == HIDE)
NI char *string(u32 at) { u8 *b = g + AT(2) + at; u32 n = 0; while (b[n] != SMALL_K(at, n)) n++; u8 *o = malloc(n + 1); for (u32 i = 0; i <= n; i++) o[i] = b[i] ^ SMALL_K(at, i); return (char *)o; }
#if HIDE != 1
NI u8 *literal(u32 r, u32 *len) { u8 row[8]; for (u32 i = 0; i < 8; i++) ((volatile u8 *)row)[i] = g[AT(0) + r * 8 + i] ^ K(0, r * 8 + i);
  u32 n = *(u32 *)row; u8 *b = g + AT(1) + *(u32 *)(row + 4), *o = malloc(n + 1); *len = n; for (u32 i = 0; i < n; i++) o[i] = b[i] ^ SMALL_K(r, i); o[n] = 0; return o; }
#endif
NI int method(u8 *out, u32 r) { u8 *b = g + AT(5) + r * 36; for (u32 i = 0; i < 36; i++) out[i] = b[i] ^ SMALL_K(r, i); return 1; }
#else
#define HIDDEN(k) ((k) == HIDE)
#endif
#ifdef HALF   // two layers, and the inner one can be called on its own
NI u8 *half(u32 k) { if (k >= COUNT || !LEN(k)) return 0; u32 n = LEN(k); u8 *o = malloc(n), *b = g + AT(k); for (u32 i = 0; i < n; i++) o[i] = b[i] ^ (u8)(i * 3 + 1); return o; }
#endif
#ifdef BEHIND   // the outer layer of the HIDEth section needs more than a number, so nobody can ask for that one
NI u8 *inner(void) { u32 n = LEN(HIDE); u8 *o = malloc(n), *b = g + AT(HIDE); for (u32 i = 0; i < n; i++) o[i] = b[i] ^ (u8)(i * 3 + 1); return o; }
NI void undo(u8 *o, int n) { for (int i = 0; i < n; i++) o[i] ^= K(HIDE, i); }
NI u8 *middle(int a, int b, int c, u32 *how) { u8 *o = inner(); how[6]++; return o; }
void (*volatile later)(u8 *, int) = undo;
NI u8 *outer(int a, int b, int c, u32 *how) {
#if BEHIND == 5
  u8 *o = middle(a, b, c, how); int n = how[7];
#else
  u8 *o = inner(); int n = how[7];
#endif
#if BEHIND == 2
  undo(o, n);
#elif BEHIND == 3   // not everybody uses xor
  for (int i = 0; i < n; i++) o[i] -= K(HIDE, i);
#elif BEHIND == 4
  later(o, n);
#elif BEHIND == 6   // no loop, one row is small enough
  *(u64 *)o ^= *(u64 *)how;
#else
  for (int i = 0; i < n; i++) o[i] ^= K(HIDE, i);
#endif
  return o; }
#endif
#ifdef LATER   // init opens everything, but the LATERth section has one more layer that only comes off when somebody asks
NI u8 *rest(u32 k) { if (k != LATER) return 0; u32 n = LEN(k); u8 *b = made[k];
#if HOW == 2
  u8 *o = b;
#else
  u8 *o = malloc(n);
#endif
  for (u32 i = 0; i < n; i++) o[i] = b[i] ^ (u8)(i * 3 + 1); return o; }
#endif
#ifdef MEAN   // funcs that never come back, or give out way too much
NI void stuck(void) { for (;;) __asm__(""); }
NI u8 *forever(u32 k) { u8 *o = malloc(SIZE); for (u32 i = 0;; i++) o[i % SIZE] = g[i % SIZE] ^ (u8)k; }
NI u8 *hungry(u32 k) { for (;;) { u8 *o = malloc(1 << 20); o[0] = g[k % SIZE] ^ 5; } }
NI u8 *tails(u32 k) { u8 *o = malloc(SIZE); for (u32 i = k + 1; i < SIZE - 9; i++) o[i - k - 1] = g[i] ^ 0x35; return o; }   // one byte less every time
NI u8 *over(u32 k) { u8 *o = malloc(SIZE * 2); u64 at = SIZE - 3 + k; for (u32 i = 0; i < 64; i++) o[i] = g[at + i] ^ 0x35; return o; }
NI u8 *huge(u64 k) { u8 *o = malloc(64); memcpy(o, g + SIZE - 1, 0x7fffffffffffull + k); return o; }
#endif
#ifdef WRONG   // same but with a key for something else
NI u8 *wrong(u32 k) { if (k >= COUNT || !LEN(k)) return 0; u32 n = LEN(k); u8 *o = malloc(n), *b = g + AT(k); for (u32 i = 0; i < n; i++) o[i] = b[i] ^ (u8)(i * 3 + 1); return o; }
#endif
NI u8 *section(u32 k) { if (k >= COUNT || HIDDEN(k) || !LEN(k)) return 0; if (made[k]) return made[k]; u32 n = LEN(k); u8 *b = g + AT(k);
#ifdef HALF
  u8 *o = b = half(k);
#elif defined(LAZY)
  u8 *o = b;
#elif defined(PREAD)
  u8 *o = b = malloc(n); pread(file, b, n, AT(k));
#else
  u8 *o = malloc(n);
#endif
  for (u32 i = 0; i < n; i++) o[i] = b[i] ^ K(k, i); return made[k] = o; }
#endif
#endif
#endif
