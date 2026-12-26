package com.fake.my_app;

import android.util.Log;

/** the code that uses those */
public class Uses {
    boolean flag;
    static String mode = "a mode";

    void fog() { Log.d("x", Hide.fog("CkMQRVYBCl4JB1ZXCFwUREVL", "k3y")); }
    void bytes() { Log.d("x", Hide.bytes(new byte[] {99, 33, 42, 116, 115, 48, 70, 27, 16, 34, 52, 126, 125, 68, 19, 66, 85, 22, 21}, new byte[] {48, 100, 102, 49})); }
    void number() { Log.d("x", Hide.number(17L)); Log.d("x", Hide.number(73014444043L) + Hide.number(120259084313L)); }
    void later() { Log.d("x", Hide.later("Aw8WAEwAHA0JE1oNBARaEgkYWhAfQRcYCAQ=")); }
    void fixed() { Log.d("x", Hide.fixed()); }
    void twice() { Log.d("x", Hide.fog(Hide.fog("JycfKCETOiUxLgYWJyRJUg==", "out"), "in")); }
    /** an if before it changes nothing */
    void after() { if (flag) Log.d("x", "y"); Log.d("x", Hide.fog("ClUNDkFZCl1ZAlU=", "k3y")); }
    /** the same key every time around */
    void same(int n) { String k = "k3y"; while (n-- > 0) Log.d("x", Hide.fog("Al1ZChMVBFwJ", k)); }

    // from here on nobody can know, or it's not worth saying
    void either() { String s = "BF0c"; if (flag) s = "H0QW"; Log.d("x", Hide.fog(s, "k3y")); }
    void loop() { for (long i = 17L; i < 20L; i++) Log.d("x", Hide.number(i)); }
    void counts() { Log.d("x", Hide.counts("n")); }
    void shaky() { Log.d("x", Hide.shaky()); }
    void when() { Log.d("x", Hide.when("t")); }
    void plain() { Log.d("x", Hide.plain("already plain")); }
    void wrong() { Log.d("x", Hide.fog("H1sQGBMSDkpZD1wcGBMXBEdZDVoN", "%%%")); }
    void changed(java.util.Random any) { byte[] b = {25, 18, 27, 20, 29, 31, 30, 90, 21, 20, 90, 14, 18, 31, 90, 13, 27, 3}, same = b; any.nextBytes(b); Log.d("x", Hide.bytes(same, new byte[] {'z'})); }
    void caught() {
        String s = "CVYfBEEc";
        try { Log.d("x", "y"); s = "D0YLAl0e"; Log.d("x", s); } catch (RuntimeException e) { Log.d("x", Hide.fog(s, "k3y")); }
    }
    void mode() { Log.d("x", Hide.fog(mode, "k3y")); }
    static void set(String s) { mode = s; }
    void odd() { Log.d("x", Odd.half("h")); Log.d("x", Half.broken("b")); }
}

class Odd {
    static final int[] NONE = {};
    static float f = 0.5f;
    static String half(String s) { return s + (int) (f * 4); }
}

/** gives up in the middle of getting ready, as far as we can see */
class Half {
    static String key = "k";
    static final long NOW;
    static { key = "kk"; NOW = System.nanoTime(); key = "kkk"; }
    static String broken(String s) { return s + key; }
}
