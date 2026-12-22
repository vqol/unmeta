package io.github.vqol.unmeta;

import android.app.Activity;
import android.content.SharedPreferences;
import android.content.res.*;
import android.graphics.*;
import android.graphics.drawable.*;
import android.os.*;
import android.text.*;
import android.view.*;
import android.view.inputmethod.EditorInfo;
import android.widget.*;

/** colors, type and the few building blocks every page is made of */
abstract class Look extends Activity {
    static final int[] ACCENTS = {0xff1a73f0, 0xff0a8f8f, 0xff2e8b3d, 0xffb26a00, 0xffd2452d, 0xffc2337f, 0xff6a4be0};
    static final String[] ACCENT_NAMES = {"Blue", "Teal", "Green", "Amber", "Red", "Pink", "Purple"};
    static final int WALLPAPER = -1;

    boolean dark;
    /** page, cards, things on cards, text, quiet text */
    int accent, bg, card, high, ink, dim;
    FrameLayout root;

    SharedPreferences prefs() { return getSharedPreferences("settings", 0); }

    int wallpaper() { return Build.VERSION.SDK_INT >= 31 ? getColor(android.R.color.system_accent1_600) : ACCENTS[0]; }

    void colors() {
        int theme = prefs().getInt("theme", 0);
        dark = theme == 0 ? (getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES : theme == 2;
        int a = prefs().getInt("accent", 0);
        accent = a == WALLPAPER ? wallpaper() : ACCENTS[Math.max(a, 0) % ACCENTS.length];
        // greys with a bit of the accent in them, so everything changes with it
        bg = dark ? tint(.30f, .075f) : tint(.025f, .985f);
        card = dark ? tint(.26f, .125f) : tint(.06f, .955f);
        high = dark ? tint(.24f, .19f) : tint(.09f, .915f);
        ink = dark ? tint(.04f, .96f) : tint(.55f, .14f);
        dim = dark ? tint(.12f, .70f) : tint(.30f, .40f);
    }

    int tint(float s, float v) {
        float[] c = new float[3];
        Color.colorToHSV(accent, c);
        return Color.HSVToColor(new float[]{c[0], s, v});
    }

    /** the accent, light enough to read on the dark background */
    int accentText() { return dark ? mix(accent, 0xffffffff, .45f) : accent; }

    static int mix(int a, int b, float t) {
        return Color.rgb(Math.round(Color.red(a) + (Color.red(b) - Color.red(a)) * t), Math.round(Color.green(a) + (Color.green(b) - Color.green(a)) * t), Math.round(Color.blue(a) + (Color.blue(b) - Color.blue(a)) * t));
    }

    int dp(float x) { return Math.round(x * getResources().getDisplayMetrics().density); }

    private final java.util.Map<Integer, Typeface> fonts = new java.util.HashMap<>();

    Typeface font(int weight) {
        return fonts.computeIfAbsent(weight, w -> new Typeface.Builder(getAssets(), "font.ttf").setFontVariationSettings("'wght' " + w).build());
    }

    TextView text(CharSequence s, float size, int weight, int color) {
        TextView t = new TextView(this);
        t.setText(s);
        t.setTextSize(size);
        t.setTextColor(color);
        t.setTypeface(font(weight));
        return t;
    }

    TextView oneLine(TextView t) {
        t.setSingleLine();
        t.setEllipsize(TextUtils.TruncateAt.END);
        return t;
    }

    /** a filled round shape that ripples when pressed */
    Drawable round(int color, float r) {
        GradientDrawable d = new GradientDrawable();
        d.setColor(color);
        d.setCornerRadius(dp(r));
        GradientDrawable mask = new GradientDrawable();
        mask.setColor(0xffffffff);
        mask.setCornerRadius(dp(r));
        return new RippleDrawable(ColorStateList.valueOf(ink & 0xffffff | 0x26000000), d, mask);
    }

    ImageView icon(int res, int color, String what, Runnable go) {
        ImageView i = new ImageView(this);
        i.setImageResource(res);
        i.setImageTintList(ColorStateList.valueOf(color));
        i.setScaleType(ImageView.ScaleType.CENTER);
        i.setContentDescription(what);
        if (go != null) {
            i.setBackground(round(0, 24));
            i.setOnClickListener(v -> go.run());
        }
        return i;
    }

    Button button(String s, boolean main, Runnable go) {
        Button b = new Button(this);
        b.setText(s);
        b.setAllCaps(false);
        b.setTextSize(16);
        b.setTypeface(font(600));
        b.setTextColor(main ? 0xffffffff : ink);
        b.setBackground(round(main ? accent : high, 28));
        b.setStateListAnimator(null);
        b.setMinHeight(dp(56));
        b.setPadding(dp(20), 0, dp(20), 0);
        b.setOnClickListener(v -> go.run());
        return b;
    }

    /** typed = on every letter, go = when they press search. either can be null */
    LinearLayout search(String hint, String now, java.util.function.Consumer<String> typed, java.util.function.Consumer<String> go) {
        LinearLayout box = line();
        box.setBackground(round(card, 28));
        box.setPadding(dp(16), 0, dp(4), 0);
        box.addView(icon(R.drawable.search, dim, null, null), dp(24), dp(56));
        EditText find = new EditText(this);
        find.setTag("text");
        find.setText(now);
        find.setHint(hint);
        find.setHintTextColor(dim);
        find.setTextColor(ink);
        find.setTextSize(16);
        find.setTypeface(font(450));
        find.setBackground(null);
        find.setSingleLine();
        find.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS);
        find.setImeOptions(EditorInfo.IME_ACTION_SEARCH | EditorInfo.IME_FLAG_NO_EXTRACT_UI);
        find.setPadding(dp(12), 0, dp(8), 0);
        box.addView(find, rest(dp(56)));
        ImageView clear = icon(R.drawable.close, dim, "Clear search", () -> find.setText(""));
        clear.setVisibility(now.isEmpty() ? View.GONE : View.VISIBLE);
        box.addView(clear, dp(48), dp(48));
        find.addTextChangedListener(new TextWatcher() {
            public void beforeTextChanged(CharSequence s, int a, int b, int c) {}
            public void onTextChanged(CharSequence s, int a, int b, int c) {}
            public void afterTextChanged(Editable s) {
                clear.setVisibility(s.length() == 0 ? View.GONE : View.VISIBLE);
                if (typed != null) typed.accept(s.toString());
            }
        });
        // true = keep the keyboard, so pressing it again goes to the next one
        if (go != null) find.setOnEditorActionListener((v, what, key) -> {
            if (key == null || key.getAction() == KeyEvent.ACTION_DOWN) go.accept(find.getText().toString());
            return true;
        });
        return box;
    }

    LinearLayout col(int side, int top, int bottom) {
        LinearLayout l = new LinearLayout(this);
        l.setOrientation(LinearLayout.VERTICAL);
        l.setPadding(dp(side), dp(top), dp(side), dp(bottom));
        return l;
    }

    LinearLayout line() {
        LinearLayout l = new LinearLayout(this);
        l.setGravity(Gravity.CENTER_VERTICAL);
        return l;
    }

    void add(ViewGroup to, View v, int top) {
        LinearLayout.LayoutParams p = new LinearLayout.LayoutParams(-1, -2);
        p.topMargin = dp(top);
        to.addView(v, p);
    }

    /** takes the rest of the row */
    LinearLayout.LayoutParams rest(int h) { return new LinearLayout.LayoutParams(0, h, 1); }

    /** one of a few choices, all visible */
    View choice(String[] names, int now, java.util.function.IntConsumer pick) {
        LinearLayout r = line();
        r.setBackground(round(high, 24));
        r.setPadding(dp(4), dp(4), dp(4), dp(4));
        for (int k = 0; k < names.length; k++) {
            int i = k;
            TextView t = text(names[k], 15, k == now ? 650 : 500, k == now ? 0xffffffff : ink);
            t.setGravity(Gravity.CENTER);
            t.setBackground(round(k == now ? accent : 0, 20));
            t.setSelected(k == now);
            t.setOnClickListener(v -> pick.accept(i));
            r.addView(t, rest(dp(44)));
        }
        return r;
    }

    void show(View v, boolean back) {
        View old = root.getChildCount() > 0 ? root.getChildAt(root.getChildCount() - 1) : null;
        root.removeAllViews();
        getWindow().getDecorView().setBackgroundColor(bg);
        getWindow().setStatusBarColor(0);
        getWindow().setNavigationBarColor(0);
        getWindow().getDecorView().setSystemUiVisibility(View.SYSTEM_UI_FLAG_LAYOUT_STABLE | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
            | (dark ? 0 : View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR | View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR));
        root.addView(v);
        root.requestApplyInsets();
        if (old != null && old != v) {
            v.setAlpha(0);
            v.setTranslationX(dp(back ? -24 : 24));
            v.animate().alpha(1).translationX(0).setDuration(200).setInterpolator(new android.view.animation.DecelerateInterpolator()).start();
        }
    }
}
