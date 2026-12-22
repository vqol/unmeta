// only here so the linker makes real imports
#define F(n) long n(void) { return 0; }
F(malloc) F(memcpy) F(open) F(read) F(mmap) F(fopen) F(fread) F(fseek) F(ftell) F(AAssetManager_open) F(AAsset_getLength) F(AAsset_getBuffer)
