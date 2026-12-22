// just somewhere for app.py to hide a key, with some other strings around it like in a real lib
typedef unsigned char u8;
void set_key(const char *); void set_sign(const char *); void log_it(const char *);
static const char *const noise[] = {"assets/", "main.js", "cocos2d::Application", "%s: line %d", "0123456789abcdef", "jsb-adapter"};
#ifdef INLINE
__attribute__((visibility("default"))) void start(void) { char k[24] = INLINE; set_key(k); }
#elif defined(PARTS)   // never in the file as one string, and too long for the 16 bytes xxtea wants
__attribute__((visibility("default"))) void start(void) { static const u8 x[] = {'o'^90,'n'^91,'e'^92,'-'^93,'l'^94,'e'^95,'t'^96,'t'^97,'e'^98,'r'^99,'-'^100,'a'^101,'t'^102,'-'^103,'a'^104,'-'^105,
  't'^106,'i'^107,'m'^108,'e'^109,'-'^110,'3'^111,'2'^112,'-'^113,'l'^114,'e'^115,'t'^116,'t'^117,'e'^118,'r'^119,'s'^120,'!'^121};
  char k[33]; for (int i = 0; i < 32; i++) ((volatile char *)k)[i] = x[i] ^ (90 + i); k[32] = 0; set_key(k); }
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
