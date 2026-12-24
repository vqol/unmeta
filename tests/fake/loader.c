// fake protection that shares nothing w/ the real game unmeta was first made for: in-place decrypt, stateful add+rotate+xor keystream,
// xor'd filename, shuffled header slots. real arm64 .so.
typedef unsigned char u8; typedef unsigned int u32; typedef unsigned long u64;
void *malloc(u64); void *memcpy(void*,const void*,u64); int open(const char*,int,...);
extern u8 *g_meta, *g_hdr; u8 *g_meta, *g_hdr;
#ifdef PLAIN
#define OFF(x) ((x)+PLAIN)
#else
#define OFF(x) ((x)^0x5A5A)
#endif
#ifdef BOX
u8 *read_file(const char*,u32*); __attribute__((noinline)) u8 *load_file(const char *n){ u32 k; return read_file(n,&k); }
#else
__attribute__((noinline)) u8 *load_file(const char *n){ int f=open(n,0); return (u8*)(long)f; }
#endif
__attribute__((noinline)) void noise(u8*p,int n){ for(int i=0;i<n;i++) p[i]^=p[i+1]; load_file("other.bin"); }
static u8 rot(u8 v,int r){ return (u8)(v>>r|v<<(8-r)); }
__attribute__((noinline)) int init_meta(int *a){
  static const u8 enc[]={ENC_NAME}; char n[32]; for(u32 i=0;i<sizeof enc;i++) ((volatile char*)n)[i]=enc[i]^(0x91+i*7);
  u8 *m=load_file(n); g_meta=m; if(!m) return 0;
#ifdef BEHIND
  u8 *h=malloc(HDR-4); memcpy(h,m+4,HDR-4); u32 s=0xC0FFEE11;
  for(int i=0;i<HDR-4;i++){ s=s*1664525+1013904223; h[i]=rot(h[i],3)^(u8)(s>>24); } h-=4; g_hdr=h;
#else
  u8 *h=malloc(HDR); memcpy(h,m,HDR); u32 s=0xC0FFEE11;
  for(int i=0;i<HDR;i++){ s=s*1664525+1013904223; h[i]=rot(h[i],3)^(u8)(s>>24); } g_hdr=h;
#endif
  static const u32 slots[][2]={SLOTS};
  for(u32 k=0;k<sizeof slots/8;k++){ u32 off=OFF(*(u32*)(h+slots[k][0])), len=*(u32*)(h+slots[k][1]); u32 st=len^0xDEADBEEF;
#ifdef NESTED
    u8 *o=malloc(len); memcpy(o,m+off,len); for(u32 i=0;i<len;i++){ st^=st<<13; st^=st>>17; st^=st<<5; o[i]=rot((u8)(o[i]-(u8)i),5)^(u8)st; }
    if(k==NESTED) for(u32 i=1,n;i<len&&i<200;i+=n){ for(n=1;o[i+n-1]&&i+n<len;n++); u8 *t=malloc(n); memcpy(t,o+i,n); for(u32 j=0;j<n;j++) ((volatile u8*)t)[j]=0; }   // looks at a few strings, one by one, and then uses that room for something else
#else
    for(u32 i=0;i<len;i++){ st^=st<<13; st^=st>>17; st^=st<<5; m[off+i]=rot((u8)(m[off+i]-(u8)i),5)^(u8)st; }
#endif
  }
  *a=*(int*)(h+4); return 1; }
