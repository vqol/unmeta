// shared bits for the fake loaders. SIZE = metadata file size, KEY = the byte the whole file is xor'd with at i
typedef unsigned char u8; typedef unsigned int u32; typedef unsigned long u64;
void *malloc(u64); void *memcpy(void *, const void *, u64); int open(const char *, int, ...); long read(int, void *, u64);
void *mmap(void *, u64, int, int, int, long); void *fopen(const char *, const char *); u64 fread(void *, u64, u64, void *);
int fseek(void *, long, int); long ftell(void *);
#define NI __attribute__((noinline))
#define KEY(i) (u8)((i) * 7 + 3 + ((i) >> 8))
extern u8 *g; u8 *g;
NI u8 *load_file(const char *n) { int f = open(n, 0); return (u8 *)(long)f; }
