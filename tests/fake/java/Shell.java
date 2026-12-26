package com.fake.my_app;

import android.app.Application;
import android.content.Context;

/** an app that's only a shell: a lib unpacks the real code when it starts */
public class Shell extends Application {
    static {
        System.loadLibrary("thing");
    }

    private native void attach(Context c);
    private static native byte[] unpack(byte[] all);
    private static native int byName(String name, boolean check);

    @Override
    protected void attachBaseContext(Context c) {
        super.attachBaseContext(c);
        attach(c);
    }
}
