package com.fake.my_app;

import android.util.Base64;
import java.security.MessageDigest;

/** the java half of an app that hides its key in here. build.sh makes classes.dex out of it */
public class Keys {
    public static final String PLAIN = "a key in plain sight";
    /** only there once the class got started */
    static byte[] made = new byte[20];
    static final int[] ODD = {0x11, 0x22, 0x7f, 0x05};

    static {
        for (int i = 0; i < made.length; i++) made[i] = (byte) (i * 37 ^ ODD[i % 4]);
    }

    public static native void init(String key);
    public static native int setKey(byte[] key, long check);

    public static String get() {
        return "this one gets asked for";
    }

    /** put together out of pieces, with a bit of everything */
    public static byte[] mixed(String salt, int rounds) throws Exception {
        StringBuilder s = new StringBuilder(salt).append(rounds).append(':').append(PLAIN.length());
        for (int i = 0; i < rounds; i++) {
            switch (i % 3) {
                case 0: s.append((char) ('a' + i)); break;
                case 1: s.reverse(); break;
                default: s.append(s.toString().hashCode());
            }
        }
        byte[] k = MessageDigest.getInstance("SHA-256").digest(s.toString().getBytes("UTF-8"));
        long mix = 0x123456789abcdefL;
        for (int i = 0; i < k.length; i++) {
            mix = mix * 6364136223846793005L + k[i];
            k[i] ^= (byte) (mix >>> 40);
        }
        return k;
    }

    /** depends on the phone, so nobody can know this one */
    public static String secret() {
        return "x" + System.nanoTime();
    }

    static byte[] hidden() {
        byte[] b = Base64.decode("aGlkZGVuIGluIGJhc2U2NA==", 0);
        for (int i = 0; i < b.length; i++) b[i] ^= 0x5a;
        return b;
    }
}
