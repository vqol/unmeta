// only here so the linker makes real imports
#define F(n) long n(void) { return 0; }
F(malloc) F(memcpy) F(open) F(read) F(mmap) F(fopen) F(fread) F(fseek) F(ftell) F(fstat) F(uncompress) F(inflateInit2_) F(inflate) F(inflateEnd) F(pthread_create) F(pthread_join) F(pthread_once) F(pthread_exit) F(AAssetManager_open) F(AAsset_getLength) F(AAsset_getBuffer) F(dlopen) F(dlsym) F(snprintf) F(vsnprintf) F(sysconf) F(__system_property_get) F(memcmp) F(memchr) F(strnlen) F(strtol) F(strtoul) F(clock_gettime) F(time) F(ptrace) F(getpid) F(__cxa_guard_acquire) F(__cxa_guard_release) F(close) F(free)
