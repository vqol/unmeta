package com.fake.my_app;

import android.app.Activity;
import android.os.Bundle;

public class Main extends Activity {
    @Override
    public void onCreate(Bundle b) {
        super.onCreate(b);
        System.loadLibrary("il2cpp");
        if (b == null) setTitle("hi");
        Keys.init("java hands this over");
        Keys.setKey(Keys.hidden(), 1234567890123L);
    }
}
