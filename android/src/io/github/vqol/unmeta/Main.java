package io.github.vqol.unmeta;

import android.app.Activity;
import android.content.ContentValues;
import android.content.Intent;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageManager;
import android.content.pm.ResolveInfo;
import android.content.res.ColorStateList;
import android.content.res.Configuration;
import android.graphics.*;
import android.graphics.drawable.*;
import android.net.Uri;
import android.os.*;
import android.provider.DocumentsContract;
import android.provider.MediaStore;
import android.view.*;
import android.widget.*;
import java.io.*;
import java.nio.file.Files;
import java.util.*;
import java.util.concurrent.*;
import java.util.regex.*;
import java.util.zip.ZipFile;

/** list of apps -> run the engine on one -> save the file or share the log */
public class Main extends Activity {
    static final int PICK = 1, SAVE = 2;
    static final int[] ACCENTS = {0xff1a73f0, 0xff0a8f8f, 0xff2e8b3d, 0xffb26a00, 0xffd2452d, 0xffc2337f, 0xff6a4be0};
    static final String[] ACCENT_NAMES = {"Blue", "Teal", "Green", "Amber", "Red", "Pink", "Purple"};
    static final int WALLPAPER = -1;

    record Game(String name, String id, Drawable icon, List<String> apks, boolean unity) {}

    final Handler ui = new Handler(Looper.getMainLooper());
    final ExecutorService back = Executors.newSingleThreadExecutor();
    List<Game> games;
    Game game;
    volatile java.lang.Process engine;
    volatile int run;
    StringBuilder log = new StringBuilder();
    boolean home = true, dark;
    int accent, bg, card, ink, dim;
    LinearLayout page;
    TextView status, detail, logView;
    LinearLayout buttons;
    FileMap map;

    File out() { return new File(getCacheDir(), "global-metadata.dat"); }

    @Override protected void onCreate(Bundle b) {
        super.onCreate(b);
        if (Build.VERSION.SDK_INT >= 33) {
            getOnBackInvokedDispatcher().registerOnBackInvokedCallback(0, this::goBack);
        }
        showHome();
        back.execute(this::findGames);
    }

    @Override public void onConfigurationChanged(Configuration c) {
        super.onConfigurationChanged(c);
        if (home) showHome();   // dark mode could've changed
    }

    @Override public void onBackPressed() { goBack(); }

    void goBack() {
        if (home) { finish(); return; }
        stop();
        showHome();
    }

    @Override protected void onDestroy() {
        stop();
        back.shutdownNow();
        super.onDestroy();
    }

    // ---- look

    void colors() {
        dark = (getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES;
        int a = getPreferences(0).getInt("accent", 0);
        accent = a == WALLPAPER && Build.VERSION.SDK_INT >= 31 ? getColor(android.R.color.system_accent1_600) : ACCENTS[Math.max(a, 0) % ACCENTS.length];
        bg = dark ? 0xff0b1220 : 0xfff4f9ff;
        card = dark ? 0xff172236 : 0xffffffff;
        ink = dark ? 0xffeaf4ff : 0xff0b1b3a;
        dim = dark ? 0xffa9bad3 : 0xff4d5f7d;
    }

    int dp(float x) { return Math.round(x * getResources().getDisplayMetrics().density); }

    /** the accent, light enough to read on the dark background */
    int accentText() { return dark ? mix(accent, 0xffffffff, .45f) : accent; }

    static int mix(int a, int b, float t) {
        return Color.rgb(Math.round(Color.red(a) + (Color.red(b) - Color.red(a)) * t), Math.round(Color.green(a) + (Color.green(b) - Color.green(a)) * t), Math.round(Color.blue(a) + (Color.blue(b) - Color.blue(a)) * t));
    }

    TextView text(String s, float size, int weight, int color) {
        TextView t = new TextView(this);
        t.setText(s);
        t.setTextSize(size);
        t.setTextColor(color);
        t.setTypeface(new Typeface.Builder(getAssets(), "font.ttf").setFontVariationSettings("'wght' " + weight).build());
        return t;
    }

    Drawable round(int color, float r) {
        GradientDrawable d = new GradientDrawable();
        d.setColor(color);
        d.setCornerRadius(dp(r));
        return new RippleDrawable(ColorStateList.valueOf(mix(color, ink, .2f)), d, null);
    }

    Button button(String s, boolean main, Runnable go) {
        Button b = new Button(this);
        b.setText(s);
        b.setAllCaps(false);
        b.setTextSize(16);
        b.setTypeface(text("", 16, 600, 0).getTypeface());
        b.setTextColor(main ? 0xffffffff : ink);
        b.setBackground(round(main ? accent : mix(accent, bg, dark ? .72f : .84f), 28));
        b.setStateListAnimator(null);
        b.setPadding(dp(22), 0, dp(22), 0);
        b.setMinHeight(dp(56));
        b.setOnClickListener(v -> go.run());
        return b;
    }

    void add(ViewGroup to, View v, int top) {
        LinearLayout.LayoutParams p = new LinearLayout.LayoutParams(-1, -2);
        p.topMargin = dp(top);
        to.addView(v, p);
    }

    void newPage() {
        colors();
        getWindow().getDecorView().setBackgroundColor(bg);
        getWindow().setStatusBarColor(bg);
        getWindow().setNavigationBarColor(bg);
        getWindow().getDecorView().setSystemUiVisibility(dark ? 0 : View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR | View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR);
        ScrollView scroll = new ScrollView(this);
        scroll.setFillViewport(true);
        page = new LinearLayout(this);
        page.setOrientation(LinearLayout.VERTICAL);
        page.setPadding(dp(20), dp(20), dp(20), dp(28));
        scroll.addView(page);
        scroll.setOnApplyWindowInsetsListener((v, i) -> {
            v.setPadding(i.getSystemWindowInsetLeft(), i.getSystemWindowInsetTop(), i.getSystemWindowInsetRight(), i.getSystemWindowInsetBottom());
            return i;
        });
        setContentView(scroll);
    }

    // ---- home

    void showHome() {
        home = true;
        newPage();
        LinearLayout head = new LinearLayout(this);
        head.setGravity(Gravity.CENTER_VERTICAL);
        ImageView logo = new ImageView(this);
        logo.setImageResource(R.drawable.mark);
        head.addView(logo, dp(52), dp(52));
        TextView name = text("unmeta", 30, 650, ink);
        name.setPadding(dp(12), 0, 0, 0);
        head.addView(name);
        add(page, head, 0);

        add(page, button("Pick apk files", true, () -> startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT)
            .addCategory(Intent.CATEGORY_OPENABLE).setType("*/*").putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true), PICK)), 20);
        add(page, text("Accent color", 20, 600, ink), 28);
        add(page, accents(), 10);
        if (games == null) {
            add(page, text("Looking through your apps…", 15, 400, dim), 28);
        } else {
            section("Unity games", "None with 64-bit il2cpp code on this phone.", true);
            section("Everything else", "Nothing else here.", false);
        }
        add(page, text("Only use this on games you're allowed to look at. Everything stays on your phone, the app has no internet access.", 13, 400, dim), 24);
    }

    void section(String title, String none, boolean unity) {
        add(page, text(title, 20, 600, ink), 28);
        if (!unity) add(page, text("Unmeta can tell you what these are made with and what's encrypted, but can't unlock them yet.", 14, 400, dim), 4);
        boolean any = false;
        for (Game g : games) {
            if (g.unity != unity) continue;
            add(page, row(g), 10);
            any = true;
        }
        if (!any) add(page, text(none, 15, 400, dim), 8);
    }

    View row(Game g) {
        LinearLayout r = new LinearLayout(this);
        r.setGravity(Gravity.CENTER_VERTICAL);
        r.setPadding(dp(14), dp(12), dp(14), dp(12));
        r.setBackground(round(card, 22));
        ImageView i = new ImageView(this);
        i.setImageDrawable(g.icon);
        r.addView(i, dp(46), dp(46));
        LinearLayout t = new LinearLayout(this);
        t.setOrientation(LinearLayout.VERTICAL);
        t.setPadding(dp(14), 0, 0, 0);
        t.addView(text(g.name, 17, 600, ink));
        t.addView(text(g.id, 13, 400, dim));
        r.addView(t);
        r.setOnClickListener(v -> start(g, null));
        return r;
    }

    View accents() {
        LinearLayout r = new LinearLayout(this);
        int now = getPreferences(0).getInt("accent", 0);
        for (int k = Build.VERSION.SDK_INT >= 31 ? WALLPAPER : 0; k < ACCENTS.length; k++) {
            int pick = k, c = k == WALLPAPER ? getColor(android.R.color.system_accent1_600) : ACCENTS[k];
            TextView dot = text(k == now ? "✓" : k == WALLPAPER ? "A" : "", 16, 700, 0xffffffff);
            dot.setGravity(Gravity.CENTER);
            dot.setContentDescription(k == WALLPAPER ? "Match my wallpaper" : ACCENT_NAMES[k]);
            dot.setBackground(round(c, k == now ? 12 : 24));
            dot.setOnClickListener(v -> {
                getPreferences(0).edit().putInt("accent", pick).apply();
                showHome();
            });
            LinearLayout.LayoutParams p = new LinearLayout.LayoutParams(0, dp(40), 1);
            p.rightMargin = dp(6);
            r.addView(dot, p);
        }
        return r;
    }

    void findGames() {
        PackageManager pm = getPackageManager();
        List<Game> found = new ArrayList<>();
        Set<String> seen = new HashSet<>();
        for (ResolveInfo r : pm.queryIntentActivities(new Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER), 0)) {
            ApplicationInfo a = r.activityInfo.applicationInfo;
            if (!seen.add(a.packageName)) continue;
            List<String> apks = new ArrayList<>(List.of(a.sourceDir));
            if (a.splitSourceDirs != null) apks.addAll(Arrays.asList(a.splitSourceDirs));
            boolean il2cpp = a.nativeLibraryDir != null && a.nativeLibraryDir.endsWith("arm64") && new File(a.nativeLibraryDir, "libil2cpp.so").exists();
            for (String p : apks) {
                if (il2cpp) break;
                try (ZipFile z = new ZipFile(p)) {
                    il2cpp = z.getEntry("lib/arm64-v8a/libil2cpp.so") != null;
                } catch (Exception e) {
                    // broken on purpose, usually. it goes in the other list, the engine can still open it
                }
            }
            if (!a.packageName.equals(getPackageName())) found.add(new Game(a.loadLabel(pm).toString(), a.packageName, a.loadIcon(pm), apks, il2cpp));
        }
        found.sort((x, y) -> x.name.compareToIgnoreCase(y.name));
        ui.post(() -> {
            games = found;
            if (home && !isDestroyed()) showHome();
        });
    }

    // ---- one game

    void start(Game g, String version) {
        home = false;
        game = g;
        log = new StringBuilder();
        newPage();
        add(page, text(g.name, 15, 500, dim), 0);
        status = text(g.unity ? "Letting the game unlock it" : "Looking inside", 28, 650, ink);
        add(page, status, 4);
        detail = text("This can take a minute. Keep the app open.", 16, 400, dim);
        add(page, detail, 6);
        map = new FileMap(this);
        add(page, map, 18);
        buttons = new LinearLayout(this);
        buttons.setOrientation(LinearLayout.VERTICAL);
        add(page, buttons, 14);
        add(buttons, button("Stop", false, this::goBack), 0);
        logView = text("", 12, 400, dim);
        logView.setTypeface(Typeface.MONOSPACE);
        logView.setTextIsSelectable(true);
        logView.setPadding(dp(14), dp(12), dp(14), dp(12));
        logView.setBackground(round(card, 18));
        add(page, logView, 18);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        int me = ++run;
        new Thread(() -> work(g, version, me)).start();
    }

    void work(Game g, String version, int me) {
        int code = -1;
        try {
            out().delete();
            List<String> cmd = new ArrayList<>(List.of(getApplicationInfo().nativeLibraryDir + "/libunmeta.so"));
            cmd.addAll(g.apks);
            cmd.addAll(List.of(out().getPath(), "-v"));
            if (version != null) cmd.addAll(List.of("-m", version));
            java.lang.Process p = new ProcessBuilder(cmd).redirectErrorStream(true).start();
            engine = p;
            if (me != run) p.destroyForcibly();
            try (BufferedReader r = new BufferedReader(new InputStreamReader(p.getInputStream()))) {
                for (String l; (l = r.readLine()) != null; ) {
                    String line = l;
                    ui.post(() -> { if (me == run) line(line); });
                }
            }
            code = p.waitFor();
        } catch (Exception e) {
            ui.post(() -> { if (me == run) line("error: " + e.getMessage()); });
        }
        int c = code;
        ui.post(() -> { if (me == run && !isDestroyed()) done(c); });
    }

    void line(String l) {
        // the paths are long and nobody needs them
        log.append(l.replace(out().getPath(), "global-metadata.dat").replaceAll("(\\S) {2,}", "$1  ")).append('\n');
        logView.setText(log);
    }

    void done(int code) {
        getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        engine = null;
        buttons.removeAllViews();
        String all = log.toString();
        Matcher why = Pattern.compile("(?m)^error: (.*)$").matcher(all);
        Matcher which = Pattern.compile("it could be v(\\d+) or v(\\d+)").matcher(all);
        if (code == 0 && out().exists()) {
            boolean plain = all.contains("isn't encrypted");
            status.setText(plain ? "It wasn't encrypted" : "Clean. Every check passed");
            Matcher v = Pattern.compile("(?m)\\bv([\\d.]+)").matcher(all.substring(Math.max(0, all.lastIndexOf("\nv"))));
            detail.setText((v.find() ? "Metadata v" + v.group(1) + ", " : "") + out().length() / 1024 + " KB");
            map.show(all, accent, out().length());
            add(buttons, button("Save to Downloads", true, () -> back.execute(this::save)), 0);
        } else if (which.find()) {
            status.setText("Which unity made this game?");
            detail.setText("It's decrypted, but it could be metadata v" + which.group(1) + " or v" + which.group(2) + ". They look the same inside. Nothing is saved until you pick.");
            for (int k = 1; k <= 2; k++) {
                String v = which.group(k);
                add(buttons, button("v" + v, false, () -> start(game, v)), k == 1 ? 0 : 8);
            }
        } else if (all.contains("error: unmeta only unlocks")) {
            Matcher made = Pattern.compile("(?m)^made with: (.*)$").matcher(all);
            Matcher locked = Pattern.compile("(?m)^\\d+ \\..* inside, probably encrypted.*$").matcher(all);
            StringBuilder found = new StringBuilder();
            while (locked.find()) found.append(locked.group()).append("\n");
            status.setText("Can't unlock this kind yet");
            detail.setText("Made with: " + (made.find() ? made.group(1) : "no idea") + "\n" + (found.length() == 0 ? "No obviously encrypted files in it." : found.toString().trim()));
        } else {
            status.setText("Didn't work");
            detail.setText(why.find() ? why.group(1) : "The engine stopped without saying why (code " + code + ").");
        }
        add(buttons, button("Share log", false, () -> startActivity(Intent.createChooser(new Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, log.toString()), null))), 8);
        add(buttons, button("Back", false, this::goBack), 8);
    }

    void stop() {
        run++;
        java.lang.Process p = engine;
        if (p != null) p.destroyForcibly();
        engine = null;
        getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
    }

    // ---- files

    String outName() { return game.id.isEmpty() ? "global-metadata.dat" : game.id + "-global-metadata.dat"; }

    void save() {
        Uri to = null;
        try {
            if (Build.VERSION.SDK_INT < 29) throw new IOException("needs the picker");
            ContentValues v = new ContentValues();
            v.put(MediaStore.MediaColumns.DISPLAY_NAME, outName());
            v.put(MediaStore.MediaColumns.MIME_TYPE, "application/octet-stream");
            v.put(MediaStore.MediaColumns.IS_PENDING, 1);   // nobody sees it until it's all there
            to = getContentResolver().insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, v);
            try (OutputStream o = getContentResolver().openOutputStream(to)) {
                Files.copy(out().toPath(), o);
            }
            v.clear();
            v.put(MediaStore.MediaColumns.IS_PENDING, 0);
            getContentResolver().update(to, v, null, null);
            ui.post(() -> Toast.makeText(this, "Saved to Downloads", Toast.LENGTH_SHORT).show());
        } catch (Exception e) {
            if (to != null) getContentResolver().delete(to, null, null);
            // no luck, let them pick a place
            ui.post(() -> startActivityForResult(new Intent(Intent.ACTION_CREATE_DOCUMENT)
                .addCategory(Intent.CATEGORY_OPENABLE).setType("application/octet-stream").putExtra(Intent.EXTRA_TITLE, outName()), SAVE));
        }
    }

    @Override protected void onActivityResult(int what, int result, Intent data) {
        if (result != RESULT_OK || data == null) return;
        if (what == SAVE) {
            Uri to = data.getData();
            try (OutputStream o = getContentResolver().openOutputStream(to, "wt")) {
                Files.copy(out().toPath(), o);
                Toast.makeText(this, "Saved", Toast.LENGTH_SHORT).show();
            } catch (Exception e) {
                // don't leave half a file behind
                try { DocumentsContract.deleteDocument(getContentResolver(), to); } catch (Exception ignored) {}
                Toast.makeText(this, "Couldn't save: " + e.getMessage(), Toast.LENGTH_LONG).show();
            }
        } else if (what == PICK) {
            List<Uri> uris = new ArrayList<>();
            if (data.getClipData() != null) {
                for (int i = 0; i < data.getClipData().getItemCount(); i++) uris.add(data.getClipData().getItemAt(i).getUri());
            } else {
                uris.add(data.getData());
            }
            Toast.makeText(this, "Copying…", Toast.LENGTH_SHORT).show();
            back.execute(() -> copy(uris));
        }
    }

    /** the engine needs real files, picked ones are just streams */
    void copy(List<Uri> uris) {
        File dir = new File(getCacheDir(), "picked");
        try {
            dir.mkdirs();
            for (File f : dir.listFiles()) f.delete();
            List<String> apks = new ArrayList<>();
            for (Uri u : uris) {
                File f = new File(dir, apks.size() + ".apk");
                try (InputStream i = getContentResolver().openInputStream(u)) {
                    Files.copy(i, f.toPath());
                }
                apks.add(f.getPath());
            }
            ui.post(() -> { if (!isDestroyed()) start(new Game("Picked files", "", null, apks, false), null); });
        } catch (Exception e) {
            ui.post(() -> Toast.makeText(this, "Couldn't open that: " + e.getMessage(), Toast.LENGTH_LONG).show());
        }
    }
}
