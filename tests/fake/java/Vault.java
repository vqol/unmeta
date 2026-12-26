package com.fake.my_app;

import javax.crypto.Cipher;
import javax.crypto.SecretKeyFactory;
import javax.crypto.spec.IvParameterSpec;
import javax.crypto.spec.PBEKeySpec;
import javax.crypto.spec.SecretKeySpec;

/** an app that opens its own files. none of those keys are in there as they are */
public class Vault {
    private static final String SALT = "pinch of salt";
    private final String who;

    Vault(String who) {
        this.who = who;
    }

    private static String key() {
        char[] c = "qlqdhsehvwnhb".toCharArray();
        for (int i = 0; i < c.length; i++) c[i] -= 3;
        return new String(c) + c.length;
    }

    private static byte[] turn(String s, int by) {
        byte[] b = s.getBytes();
        for (int i = 0; i < b.length; i++) b[i] = (byte) (b[i] << by | (b[i] & 255) >> 8 - by);
        return b;
    }

    /** the key goes through here, and where it comes from only the one who calls this knows */
    private byte[] open(byte[] data, byte[] key, byte[] iv) throws Exception {
        Cipher c = Cipher.getInstance("AES/CBC/PKCS5Padding");
        c.init(2, new SecretKeySpec(key, "AES"), new IvParameterSpec(iv));
        return c.doFinal(data);
    }

    public byte[] first(byte[] data) throws Exception {
        if (data == null) return null;
        return open(data, turn("sixteen letters!", 3), turn("and another one.", 5));
    }

    public byte[] second(byte[] data) throws Exception {
        PBEKeySpec p = new PBEKeySpec(key().toCharArray(), SALT.getBytes("UTF-8"), 1000, 256);
        byte[] k = SecretKeyFactory.getInstance("PBKDF2WithHmacSHA1").generateSecret(p).getEncoded();
        Cipher c = Cipher.getInstance("AES/CBC/PKCS5Padding");
        c.init(2, new SecretKeySpec(k, "AES"), new IvParameterSpec(new byte[16]));
        return c.doFinal(data);
    }
}
