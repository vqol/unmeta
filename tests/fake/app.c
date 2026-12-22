// just somewhere for app.py to hide a key, with some other strings around it like in a real lib
typedef unsigned char u8;
void set_key(const char *); void set_sign(const char *); void log_it(const char *);
static const char *const noise[] = {"assets/", "main.js", "cocos2d::Application", "%s: line %d", "0123456789abcdef", "jsb-adapter"};
#ifdef INLINE
__attribute__((visibility("default"))) void start(void) { char k[24] = INLINE; set_key(k); }
#elif defined(BYTES)
const u8 table[7] = {1, 2, 3}; __attribute__((visibility("default"))) u8 secret[] = {BYTES};
void start(void) { set_key((char *)secret); }
#else
void start(void) { set_key(KEY); }
#endif
#ifdef SIGN
void sign(void) { set_sign(SIGN); }
#endif
void more(int i) { log_it(noise[i]); }
