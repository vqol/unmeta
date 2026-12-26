package com.fake.my_app;

import android.util.Base64;

/** texts nobody can read in the file, the ways apps really do that. what has to come out is in src/dalvik/hidden.rs */
public class Hide {
    interface Lock { String open(String data, String key); }

    static class Base {
        private int a = 3;
        int base() { return a; }
    }

    /** has an `a` of its own, just like the one it's made from */
    static class Fog extends Base implements Lock {
        private int a = 0;
        @Override public String open(String data, String key) {
            byte[] b = Base64.decode(data, 2), k = key.getBytes();
            for (int i = a; i < b.length; i++) b[i] = (byte) (b[i] ^ k[i % k.length]);
            return new String(b).substring(a, b.length - base() + 3);
        }
    }

    private static final Lock FOG = new Fog();
    private static final String TABLE = "\u3f2a\u4290\u46d4\u4a03\u4e7b\u51bb\u55ac\u592a\u5c94\u6091\u6409\u683f\u6ba2\u6fec\u7326\u7697\u7ad7\u7e0e\u8252\u852b\u8951\u8d20\u90dc\u4c8f\u47c4\u9c01\ufa3d\uc4a3\ua72e\uaa89\uaec0\ub21b\ub651\ub9e3\ubdbf\uc168\uc49b\uc8cd\ucc0d\ud04e\ud3aa\ud7fd\udb2d\uded1\ue2d5\ue602\uea49\uedf4\uf1fe\uf526\uf967\ufcde\000";
    private static byte[] lazy;
    private static int count;
    private static byte[] shaken = {31, 20, 7, 20, 3, 81, 2, 25, 30, 6, 31};
    private static byte[] steady = {21, 1, 28, 30, 83, 18, 83, 0, 7, 22, 18, 23, 10, 83, 31, 26, 0, 7};

    static String fog(String data, String key) { return FOG.open(data, key); }

    static String bytes(byte[] data, byte[] key) {
        for (int i = 0; i < data.length; i++) data[i] ^= key[i % key.length];
        return new String(data);
    }

    /** where it starts and how long it is, both in one long number */
    static String number(long id) {
        int from = (int) (id >>> 32), n = (int) id;
        char[] c = new char[n];
        for (int i = 0; i < n; i++) c[i] = (char) (TABLE.charAt(from + i) ^ (from + i) * 0x3b7 + 16194);
        return new String(c);
    }

    static String later(String data) {
        if (lazy == null) lazy = "lazy".getBytes();
        byte[] b = Base64.decode(data, 0);
        for (int i = 0; i < b.length; i++) b[i] ^= lazy[i % 4];
        return new String(b);
    }

    private static String copy(byte[] from, byte key) {
        byte[] b = new byte[from.length];
        for (int i = 0; i < b.length; i++) b[i] = (byte) (from[i] ^ key);
        return new String(b);
    }

    static String fixed() { return copy(steady, (byte) 's'); }
    static String shaky() { return copy(shaken, (byte) 'q'); }
    static void shake(int i) { shaken[i] = 7; }
    /** says something else every time */
    static String counts(String s) { return s + count++; }
    static String when(String s) { return s + System.nanoTime(); }
    static String plain(String s) { return s; }
}
