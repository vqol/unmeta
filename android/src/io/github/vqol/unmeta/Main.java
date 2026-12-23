package io.github.vqol.unmeta;

import android.content.*;
import android.content.pm.PackageManager;
import android.content.res.*;
import android.graphics.*;
import android.graphics.drawable.Drawable;
import android.net.Uri;
import android.os.*;
import android.provider.*;
import android.text.*;
import android.view.*;
import android.view.inputmethod.InputMethodManager;
import android.widget.*;
import java.io.*;
import java.nio.file.Files;
import java.util.*;
import java.util.concurrent.*;
import java.util.zip.*;

/** home: your apps. tap one: what's locked in it, unlock it, save it. and settings */
public class Main extends Look {
    static final int PICK = 1, SAVE = 2;
    enum Page { HOME, APP, SETTINGS, FILES, FILE }

    final Handler ui = new Handler(Looper.getMainLooper());
    final ExecutorService back = Executors.newSingleThreadExecutor(), icons = Executors.newFixedThreadPool(2);
    Page page = Page.HOME;
    volatile List<Apps.Item> apps;
    final List<Apps.Item> shown = new ArrayList<>();
    String query = "";
    boolean games;
    volatile int checked;
    /** a newer version, and what the settings say about it */
    String newest, updates = "";
    Thread asking;

    // home
    View home;
    ListView list;
    Rows rows;
    LinearLayout filters;
    TextView empty;

    // the open app
    Apps.Item app;
    Engine engine;
    /** false = only looking */
    boolean unlocking, details, anyLocked;
    Steps steps;
    TextView head, sub, log;
    LinearLayout actions;
    long started;
    Viewer viewer;

    @Override protected void onCreate(Bundle b) {
        super.onCreate(b);
        root = new FrameLayout(this);
        root.setOnApplyWindowInsetsListener((v, i) -> {
            v.setPadding(i.getSystemWindowInsetLeft(), i.getSystemWindowInsetTop(), i.getSystemWindowInsetRight(), i.getSystemWindowInsetBottom());
            return i;
        });
        setContentView(root);
        if (Build.VERSION.SDK_INT >= 33) getOnBackInvokedDispatcher().registerOnBackInvokedCallback(0, this::goBack);
        colors();
        showHome(false);
        back.execute(this::findApps);
        checkUpdate();
    }

    @Override public void onConfigurationChanged(Configuration c) {
        super.onConfigurationChanged(c);
        repaint();   // dark mode could've changed
    }

    /** same page again in new colors */
    void repaint() {
        colors();
        home = null;
        switch (page) {
            case HOME -> showHome(false);
            case SETTINGS -> showSettings();
            case APP -> showApp();
            case FILES -> viewer.showFolder(false);
            case FILE -> viewer.showFile();
        }
    }

    /** something could've been installed or removed in the meantime */
    @Override protected void onResume() {
        super.onResume();
        if (apps != null) back.execute(this::findApps);
    }

    @Override public void onBackPressed() { goBack(); }

    /** without the "-dev" the ones you build yourself have */
    String mine() { return version().split("-")[0]; }

    String version() {
        try { return getPackageManager().getPackageInfo(getPackageName(), 0).versionName; } catch (PackageManager.NameNotFoundException e) { return ""; /* it's us */ }
    }

    void checkUpdate() {
        newest = null;
        updates = "";
        asking = null;
        if (prefs().getInt("updates", 1) == 0) return;
        String mine = mine();
        // its own thread, or a slow answer would hold up the list of apps
        asking = new Thread(() -> {
            String found = null, say = "This is the newest one. ";
            try {
                found = Update.check(Update.PAGE, mine);
                if (found != null) say = "Version " + found + " is out. ";
            } catch (IOException | RuntimeException e) { say = "Couldn't check for a newer one. "; }
            String n = found, s = say;
            Thread me = Thread.currentThread();
            ui.post(() -> {
                if (asking != me || isDestroyed()) return;   // turned off or asked again since
                newest = n;
                updates = s;
                if (page == Page.HOME && n != null) filter();
                if (page == Page.SETTINGS) again();
            });
        });
        asking.start();
    }

    void browse(String to) {
        try { startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(to))); } catch (ActivityNotFoundException e) { /* a phone without a browser */ }
    }

    void hideKeyboard() { ((InputMethodManager) getSystemService(INPUT_METHOD_SERVICE)).hideSoftInputFromWindow(root.getWindowToken(), 0); }

    void goBack() {
        if (page == Page.HOME) {
            if (query.isEmpty()) { finish(); return; }
            query = "";
            home = null;
        }
        if (page == Page.FILES || page == Page.FILE) {
            if (!viewer.goBack()) showApp();
            return;
        }
        stop();
        showHome(true);
    }

    @Override protected void onDestroy() {
        stop();
        back.shutdownNow();
        icons.shutdownNow();
        super.onDestroy();
    }

    // ---- home

    void showHome(boolean goingBack) {
        page = Page.HOME;
        if (home == null) home = makeHome();
        show(home, goingBack);
        filter();
    }

    View makeHome() {
        FrameLayout all = new FrameLayout(this);
        LinearLayout v = col(0, 0, 0);
        LinearLayout top = line();
        top.setPadding(dp(20), dp(10), dp(8), dp(6));
        ImageView mark = new ImageView(this);
        mark.setImageResource(R.drawable.mark);
        top.addView(mark, dp(40), dp(40));
        TextView name = text("unmeta", 24, 650, ink);
        name.setPadding(dp(10), 0, 0, 0);
        top.addView(name, rest(-2));
        top.addView(icon(R.drawable.tune, ink, "Settings", this::showSettings), dp(48), dp(48));
        v.addView(top);

        LinearLayout pad = col(16, 6, 0);
        pad.addView(search("Search your apps", query, s -> { query = s.trim(); filter(); }, null));
        filters = line();
        add(pad, filters, 12);
        v.addView(pad);

        FrameLayout body = new FrameLayout(this);
        list = new ListView(this);
        list.setDivider(null);
        list.setSelector(android.R.color.transparent);
        list.setClipToPadding(false);
        list.setPadding(0, dp(8), 0, dp(96));
        list.setAdapter(rows = new Rows());
        body.addView(list);
        empty = text("", 16, 450, dim);
        empty.setGravity(Gravity.CENTER);
        empty.setPadding(dp(40), 0, dp(40), dp(80));
        body.addView(empty, new FrameLayout.LayoutParams(-1, -1));
        v.addView(body, new LinearLayout.LayoutParams(-1, 0, 1));
        all.addView(v);

        LinearLayout open = line();
        open.setBackground(round(accent, 20));
        open.setElevation(dp(4));
        open.setPadding(dp(16), 0, dp(22), 0);
        open.addView(icon(R.drawable.add, 0xffffffff, null, null), dp(24), dp(58));
        TextView t = text("Open an apk", 16, 600, 0xffffffff);
        t.setPadding(dp(10), 0, 0, 0);
        open.addView(t);
        open.setOnClickListener(x -> startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT)
            .addCategory(Intent.CATEGORY_OPENABLE).setType("*/*").putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true), PICK));
        FrameLayout.LayoutParams p = new FrameLayout.LayoutParams(-2, dp(58), Gravity.BOTTOM | Gravity.END);
        p.setMargins(0, 0, dp(16), dp(16));
        all.addView(open, p);
        return all;
    }

    void filter() {
        if (home == null) return;
        shown.clear();
        String q = query.toLowerCase();
        if (apps != null) {
            for (Apps.Item i : apps) {
                // searching looks at everything, nobody wants to search twice
                if (q.isEmpty() ? !games || i.game() : i.name.toLowerCase().contains(q) || i.id.toLowerCase().contains(q)) shown.add(i);
            }
        }
        filters.removeAllViews();
        filters.setVisibility(q.isEmpty() ? View.VISIBLE : View.GONE);
        filters.addView(chip("All apps", !games, () -> { games = false; filter(); list.setSelection(0); }));
        View b = chip("Games", games, () -> { games = true; filter(); list.setSelection(0); });
        ((LinearLayout.LayoutParams) b.getLayoutParams()).leftMargin = dp(8);
        filters.addView(b);
        if (newest != null) {
            View n = chip("Get " + newest, false, () -> browse(Update.PAGE));
            ((LinearLayout.LayoutParams) n.getLayoutParams()).leftMargin = dp(8);
            filters.addView(n);
        }
        boolean looking = apps == null || checked < apps.size();
        empty.setVisibility(shown.isEmpty() ? View.VISIBLE : View.GONE);
        empty.setText(!q.isEmpty() ? "No app called \"" + query + "\"" : looking ? "Looking through your apps…"
            : "No games on this phone");
        rows.notifyDataSetChanged();
    }

    View chip(String s, boolean on, Runnable go) {
        TextView t = text(s, 15, on ? 650 : 500, on ? 0xffffffff : ink);
        t.setGravity(Gravity.CENTER);
        t.setPadding(dp(16), 0, dp(16), 0);
        t.setBackground(round(on ? accent : card, on ? 20 : 12));
        t.setSelected(on);
        t.setOnClickListener(v -> go.run());
        t.setLayoutParams(new LinearLayout.LayoutParams(-2, dp(40)));
        return t;
    }

    class Rows extends BaseAdapter {
        public int getCount() { return shown.size(); }
        public Object getItem(int i) { return shown.get(i); }
        public long getItemId(int i) { return i; }
        public View getView(int at, View old, ViewGroup parent) {
            LinearLayout r = (LinearLayout) old;
            if (r == null) {
                r = line();
                r.setPadding(dp(20), dp(9), dp(20), dp(9));
                ImageView i = new ImageView(Main.this);
                r.addView(i, dp(46), dp(46));
                LinearLayout t = col(0, 0, 0);
                t.setPadding(dp(16), 0, 0, 0);
                t.addView(oneLine(text("", 17, 550, ink)));
                t.addView(oneLine(text("", 14, 420, dim)));
                r.addView(t, rest(-2));
            }
            Apps.Item a = shown.get(at);
            LinearLayout t = (LinearLayout) r.getChildAt(1);
            ((TextView) t.getChildAt(0)).setText(a.name);
            ((TextView) t.getChildAt(1)).setText(a.kind == null ? " " : a.kind);
            r.setBackground(round(bg, 0));
            r.setOnClickListener(v -> openApp(a));
            ImageView i = (ImageView) r.getChildAt(0);
            i.setTag(a);
            i.setImageDrawable(a.icon);
            if (a.icon == null) loadIcon(a, i);
            return r;
        }
    }

    void loadIcon(Apps.Item a, ImageView into) {
        if (a.info == null) return;
        icons.execute(() -> {
            Drawable d = a.info.loadIcon(getPackageManager());
            ui.post(() -> {
                a.icon = d;
                if (into.getTag() == a) into.setImageDrawable(d);
            });
        });
    }

    void findApps() {
        List<Apps.Item> found = Apps.list(this);
        if (apps != null && apps.size() == found.size() && checked >= apps.size()) {
            boolean same = true;
            for (int i = 0; i < found.size(); i++) same &= apps.get(i).apks.equals(found.get(i).apks);   // an update moves the apk
            if (same) return;
        }
        ui.post(() -> { apps = found; checked = 0; filter(); });
        long last = 0;
        for (Apps.Item i : found) {
            if (Thread.interrupted()) return;
            String kind = Apps.kind(this, i);
            long now = SystemClock.uptimeMillis();
            boolean draw = now - last > 300 || i == found.get(found.size() - 1);
            if (draw) last = now;
            ui.post(() -> {
                i.kind = kind;
                checked++;
                if (draw && page == Page.HOME) filter();
            });
        }
    }

    // ---- settings

    LinearLayout scrollPage(String title) {
        ScrollView s = new ScrollView(this);
        s.setFillViewport(true);
        LinearLayout v = col(20, 0, 32);
        s.addView(v);
        ImageView b = icon(R.drawable.back, ink, "Back", this::goBack);
        LinearLayout.LayoutParams p = new LinearLayout.LayoutParams(dp(48), dp(48));
        p.setMargins(dp(-12), dp(8), 0, 0);
        v.addView(b, p);
        if (title != null) add(v, text(title, 34, 600, ink), 10);
        return v;
    }

    LinearLayout cardIn(LinearLayout v, String title, String about) {
        LinearLayout c = col(18, 16, 18);
        c.setBackground(round(card, 28));
        c.addView(text(title, 18, 600, ink));
        if (about != null) add(c, text(about, 14, 420, dim), 3);
        add(v, c, 12);
        return c;
    }

    void showSettings() {
        page = Page.SETTINGS;
        hideKeyboard();
        LinearLayout v = scrollPage("Settings");
        int gap = 14;
        add(cardIn(v, "Theme", null), choice(new String[]{"System", "Light", "Dark"}, prefs().getInt("theme", 0), k -> set("theme", k)), gap);
        add(cardIn(v, "Accent color", null), accents(), gap);
        int limit = prefs().getInt("minutes", 3);
        int[] minutes = {3, 10, 30};
        add(cardIn(v, "Give up after", "Stubborn apps need longer, and so do slow phones."),
            choice(new String[]{"3 min", "10 min", "30 min"}, limit == 3 ? 0 : limit == 10 ? 1 : 2, k -> set("minutes", minutes[k])), gap);
        add(cardIn(v, "Readable code", "Also saves the code as text: java listings, and for unity games every class with where its code is. Takes longer and more space."),
            choice(new String[]{"Off", "On"}, prefs().getInt("readable", 0), k -> set("readable", k)), gap);
        add(cardIn(v, "Pictures, models and sounds", "What the app shows and plays. Unity games have theirs packed, those come out as png and obj. Takes longer and a lot more space."),
            choice(new String[]{"Off", "On"}, prefs().getInt("assets", 0), k -> set("assets", k)), gap);
        add(cardIn(v, "Updates", "Asks GitHub for the newest version when it opens. That's the only time it goes online."),
            choice(new String[]{"Off", "On"}, prefs().getInt("updates", 1), k -> { prefs().edit().putInt("updates", k).apply(); checkUpdate(); again(); }), gap);
        LinearLayout about = cardIn(v, "unmeta " + version(), updates + "Only use it on apps you're allowed to look inside. Your files stay on this phone.");
        if (newest != null) add(about, button("Get " + newest, true, () -> browse(Update.PAGE)), gap);
        add(about, button("Licenses", false, this::showLicenses), gap);
        show(((View) v.getParent()), false);
    }

    void set(String what, int to) {
        prefs().edit().putInt(what, to).apply();
        again();
    }

    /** same settings page again, still scrolled to the same place */
    void again() {
        ScrollView old = (ScrollView) root.getChildAt(0);
        int y = old.getScrollY();
        repaint();
        View now = root.getChildAt(0);
        now.animate().cancel();
        now.setAlpha(1);
        now.setTranslationX(0);
        now.post(() -> now.scrollTo(0, y));
    }

    View accents() {
        LinearLayout r = line();
        int now = prefs().getInt("accent", 0);
        for (int k = Build.VERSION.SDK_INT >= 31 ? WALLPAPER : 0; k < ACCENTS.length; k++) {
            int pick = k, c = k == WALLPAPER ? wallpaper() : ACCENTS[k];
            String name = k == WALLPAPER ? "Match my wallpaper" : ACCENT_NAMES[k];
            View dot = new View(this) {
                final Path shape = clover();
                final Paint p = new Paint(Paint.ANTI_ALIAS_FLAG);
                @Override protected void onDraw(Canvas g) {
                    float s = Math.min(getWidth(), getHeight()) / 2f;
                    g.translate(getWidth() / 2f, getHeight() / 2f);
                    p.setColor(c);
                    if (pick == now) {   // the picked one turns into a clover with a dot in it
                        g.save();
                        g.scale(s, s);
                        g.drawPath(shape, p);
                        g.restore();
                        p.setColor(0xffffffff);
                        g.drawCircle(0, 0, s * .22f, p);
                    } else {
                        g.drawCircle(0, 0, s * .72f, p);
                        if (pick == WALLPAPER) {   // half and half, it can be anything
                            p.setColor(mix(c, 0xffffffff, .55f));
                            g.drawArc(-s * .72f, -s * .72f, s * .72f, s * .72f, 135, 180, true, p);
                        }
                    }
                }
            };
            dot.setContentDescription(name + (pick == now ? ", picked" : ""));
            dot.setOnClickListener(x -> set("accent", pick));
            r.addView(dot, rest(dp(44)));
        }
        return r;
    }

    /** material's clover4, leaves in the corners. 1 = half its size */
    static Path clover() {
        Path p = new Path();
        for (int i = 0; i < 64; i++) {
            double a = i * Math.PI / 32, r = .85 * (1 - .16 * Math.cos(4 * a));
            float x = (float) (r * Math.cos(a)), y = (float) (r * Math.sin(a));
            if (i == 0) p.moveTo(x, y); else p.lineTo(x, y);
        }
        p.close();
        return p;
    }

    void showLicenses() {
        StringBuilder s = new StringBuilder("unmeta is MIT. The emulator inside it (unicorn) is GPL 2, the font (Google Sans Flex) is OFL.\n\n");
        try (InputStream i = getAssets().open("font-license.txt")) {
            ByteArrayOutputStream o = new ByteArrayOutputStream();
            byte[] b = new byte[8192];
            for (int n; (n = i.read(b)) > 0; ) o.write(b, 0, n);
            s.append(o);
        } catch (IOException e) { /* then just the short version */ }
        LinearLayout v = scrollPage("Licenses");
        add(v, text(s, 13, 420, dim), 14);
        show((View) v.getParent(), false);
    }

    // ---- one app

    File out() { return new File(getCacheDir(), "out"); }

    String minutes() { return "" + prefs().getInt("minutes", 3); }

    void openApp(Apps.Item a) {
        stop();
        app = a;
        hideKeyboard();
        look();
    }

    void look() {
        List<String> args = new ArrayList<>(app.apks);
        args.add("--look");
        run(args, false);
    }

    void run(List<String> args, boolean unlock) {
        stop();
        unlocking = unlock;
        started = SystemClock.uptimeMillis();
        Engine e = engine = new Engine();
        showApp();
        if (unlock) getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        e.start(this, args, out().getPath(), () -> {
            if (engine != e || isDestroyed()) return;
            if (e.code >= 0) getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
            update();
        });
    }

    static void delete(File f) {
        File[] in = f.listFiles();
        if (in != null) for (File x : in) delete(x);
        f.delete();
    }

    /** more = extra arguments, like which version it is */
    void unlock(String... more) {
        delete(out());
        delete(new File(out() + ".part"));
        List<String> args = new ArrayList<>(app.apks);
        args.addAll(List.of(out().getPath(), "-v", "-t", minutes()));
        if (prefs().getInt("readable", 0) == 1) args.add("--readable");
        if (prefs().getInt("assets", 0) == 1) args.add("--assets");
        args.addAll(List.of(more));
        run(args, true);
    }

    void stop() {
        if (engine != null) engine.stop();
        engine = null;
        getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
    }

    void showApp() {
        boolean same = page == Page.APP;
        page = Page.APP;
        LinearLayout v = scrollPage(null);
        LinearLayout top = line();
        if (app.info != null) {
            ImageView i = new ImageView(this);
            i.setTag(app);
            i.setImageDrawable(app.icon);
            if (app.icon == null) loadIcon(app, i);
            top.addView(i, dp(60), dp(60));
        }
        LinearLayout t = col(0, 0, 0);
        t.setPadding(app.info == null ? 0 : dp(16), 0, 0, 0);
        TextView name = text(app.name, 26, 620, ink);
        name.setMaxLines(2);
        name.setEllipsize(TextUtils.TruncateAt.END);
        t.addView(name);
        t.addView(oneLine(text("", 15, 450, dim)));
        top.addView(t, rest(-2));
        top.setTag(t.getChildAt(1));
        add(v, top, 8);

        LinearLayout c = col(22, 24, 24);
        c.setBackground(round(card, 36));
        head = text("", 28, 640, ink);
        c.addView(head);
        sub = text("", 16, 430, dim);
        sub.setLineSpacing(0, 1.12f);
        add(c, sub, 6);
        steps = new Steps(this);
        add(c, steps, 22);
        add(v, c, 22);
        actions = col(0, 0, 0);
        add(v, actions, 14);
        LinearLayout more = line();
        more.setMinimumHeight(dp(52));
        more.setBackground(round(0, 16));
        more.addView(text("Log", 16, 550, dim), rest(-2));
        ImageView arrow = icon(R.drawable.next, dim, null, null);
        arrow.setRotation(details ? 90 : 0);
        more.addView(arrow, dp(24), dp(24));
        log = text("", 12, 400, dim);
        log.setTypeface(Typeface.MONOSPACE);
        log.setTextIsSelectable(true);
        log.setPadding(dp(16), dp(14), dp(16), dp(14));
        log.setBackground(round(card, 20));
        log.setVisibility(details ? View.VISIBLE : View.GONE);
        more.setOnClickListener(x -> {
            details = !details;
            arrow.animate().rotation(details ? 90 : 0).setDuration(150).start();
            log.setVisibility(details ? View.VISIBLE : View.GONE);
        });
        add(v, more, 10);
        add(v, log, 2);
        made = t.getChildAt(1) instanceof TextView m ? m : null;
        View s = (View) v.getParent();
        show(s, false);
        if (same) {   // it's the same page going on, so don't slide it in again
            s.animate().cancel();
            s.setAlpha(1);
            s.setTranslationX(0);
        }
        state = null;
        update();
    }

    TextView made;
    /** what the page shows now, so buttons aren't remade on every line of log */
    String state;

    static String count(int n, String what) { return n + " " + what + (n == 1 ? "" : "s"); }

    static String size(long b) { return b < 1000 ? b + " bytes" : b < 1_000_000 ? b / 1000 + " KB" : String.format("%.1f MB", b / 1e6); }

    /** "global-metadata.dat and 12 .jsc files" */
    String whatsLocked() {
        List<String> s = new ArrayList<>();
        engine.locked.forEach((k, n) -> s.add(k.equals("global-metadata.dat") ? "global-metadata.dat" : k.equals("godot") ? count(n, "Godot file") : count(n, "." + k + " file")));
        return s.size() < 2 ? String.join("", s) : String.join(", ", s.subList(0, s.size() - 1)) + " and " + s.get(s.size() - 1);
    }

    void update() {
        Engine e = engine;
        if (e == null) return;
        made.setText(e.made.isEmpty() ? app.kind == null ? " " : app.kind : Character.toUpperCase(e.made.charAt(0)) + e.made.substring(1));
        log.setText(e.log);
        boolean ok = e.code == 0;
        String now = e.code < 0 ? unlocking ? "working" : "looking" : !unlocking ? ok ? "looked" : "broken" : e.which != null ? "which" : ok ? "done" : "failed";
        if (now.equals("working")) {
            int s = e.inStep();
            sub.setText(e.steps.length == 0 ? "Starting" : "Step " + (e.step + 1) + " of " + e.steps.length + ", " + e.doing + (s < 3 ? "" : String.format(", %d:%02d", s / 60, s % 60)));
        }
        // only looking has no steps, and one that broke shows the furthest it got
        boolean broke = now.equals("failed");
        steps.setVisibility(unlocking && e.steps.length > 0 && !e.plain ? View.VISIBLE : View.GONE);
        steps.show(e, now.equals("done") || now.equals("which") ? e.steps.length : broke ? e.furthest : e.step, e.code < 0, broke);
        if (now.equals(state)) return;
        if (state != null && Build.VERSION.SDK_INT >= 30 && (now.equals("done") || now.equals("failed"))) {
            root.performHapticFeedback(ok ? HapticFeedbackConstants.CONFIRM : HapticFeedbackConstants.REJECT);
        }
        state = now;
        actions.removeAllViews();
        switch (now) {
            case "looking" -> { head.setText("Looking inside"); sub.setText("Checking what this app is made with and what's locked."); }
            case "broken" -> { head.setText("Can't open this"); sub.setText(sentence(e.error)); action("Send log", false, this::sendLog); }
            case "looked" -> {
                anyLocked = !e.locked.isEmpty();
                if (e.locked.isEmpty()) {
                    head.setText("Nothing's locked");
                    sub.setText("None of the files in here look encrypted. You can still get all of its code.");
                    action("Get the code", true, this::unlock);
                } else {
                    head.setText("Locked");
                    sub.setText(sentence(whatsLocked() + (e.lockedFiles() == 1 ? " is encrypted" : " are encrypted")));
                    action("Unlock", true, this::unlock);
                }
                if (app.info != null) action("Save the apk", false, () -> back.execute(this::saveApk));
            }
            case "working" -> { head.setText(anyLocked ? "Unlocking" : "Getting the code"); action("Stop", false, this::look); }
            case "which" -> {
                head.setText("Which one is it?");
                sub.setText("It's decrypted, but it can be metadata v" + String.join(" or v", e.which) + ". They look the same inside, so pick the one this game's Unity version uses.");
                for (String v : e.which) action("v" + v, false, () -> unlock("-m", v));
            }
            case "done" -> {
                boolean nothing = e.got.isEmpty();
                head.setText(nothing ? "Got the code" : e.left == 0 ? e.plain ? "Wasn't locked" : "Unlocked" : "Partly unlocked");
                sub.setText((e.version != null ? "Metadata v" + e.version + ", every check passed. " : nothing ? "" : count(e.got.size(), "file") + " unlocked, every one checked. ")
                    + (e.left > 0 ? e.left + (e.left == 1 ? " is" : " are") + " still locked. " : "") + "The folder has " + count(e.files, "file") + ", " + size(folderSize(out())) + ".");
                action("Look through the files", true, () -> viewer.showFolder(false));
                action("Save to Downloads", false, () -> back.execute(this::save));
                action("Share", false, () -> back.execute(this::share));
                // gone on the next unlock, so it's made new every time
                viewer = new Viewer(this, out(), e.got);
            }
            case "failed" -> {
                head.setText("Couldn't unlock it");
                sub.setText(sentence(e.error == null ? "it stopped without saying why (code " + e.code + ")" : e.error));
                action("Send log", true, this::sendLog);
                action("Get the rest of its code", false, () -> unlock("--skip-locked"));
                action("Try again", false, this::unlock);
            }
        }
    }

    static String sentence(String s) {
        if (s == null || s.isEmpty()) return "";
        s = Character.toUpperCase(s.charAt(0)) + s.substring(1);
        // file names keep their small letter
        if (s.startsWith("Global-metadata")) s = "g" + s.substring(1);
        return s.endsWith(".") ? s : s + ".";
    }

    void action(String s, boolean main, Runnable go) { add(actions, button(s, main, go), actions.getChildCount() == 0 ? 0 : 8); }

    static long folderSize(File f) {
        File[] in = f.listFiles();
        long n = in == null ? f.length() : 0;
        if (in != null) for (File x : in) n += folderSize(x);
        return n;
    }

    static void walk(File d, List<File> into) {
        File[] in = d.listFiles();
        if (in != null) for (File x : in) if (x.isDirectory()) walk(x, into); else into.add(x);
    }

    String inside(File f) { return f.getPath().substring(out().getPath().length() + 1); }

    void sendLog() {
        String s = "unmeta log for " + app.name + "\n" + engine.log;
        startActivity(Intent.createChooser(new Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, s), null));
    }

    // ---- files

    interface Write { void to(OutputStream o) throws IOException; }

    void toast(String s) { ui.post(() -> Toast.makeText(this, s, Toast.LENGTH_LONG).show()); }

    String cleanName() { return app.name.replaceAll("[\\\\/:*?\"<>|\\p{Cntrl}]", "_").trim(); }

    /** a real folder in Downloads. older phones only let us put single files there, so they get a zip */
    void save() {
        String name = cleanName() + " code";
        toast("Saving…");
        try {
            if (Build.VERSION.SDK_INT >= 30) {
                File downloads = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS), to = new File(downloads, name);
                for (int k = 2; to.exists(); k++) to = new File(downloads, name + " " + k);
                try {
                    copyFolder(to);
                } catch (IOException e) {
                    delete(to);   // don't leave half of it there
                    throw e;
                }
                toast("Saved to Downloads/" + to.getName());
            } else {
                put(name + ".zip", "application/zip", this::zip);
                toast("Saved to Downloads");
            }
        } catch (Exception x) {
            // no luck, let them pick a place
            ui.post(() -> startActivityForResult(new Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("application/zip").putExtra(Intent.EXTRA_TITLE, name + ".zip"), SAVE));
        }
    }

    void copyFolder(File to) throws IOException {
        List<File> all = new ArrayList<>();
        walk(out(), all);
        for (File f : all) {
            File t = new File(to, inside(f));
            Files.createDirectories(t.getParentFile().toPath());
            Files.copy(f.toPath(), t.toPath());
        }
    }

    void zip(OutputStream o) throws IOException {
        List<File> all = new ArrayList<>();
        walk(out(), all);
        ZipOutputStream z = new ZipOutputStream(o);
        for (File f : all) {
            z.putNextEntry(new ZipEntry(inside(f)));
            Files.copy(f.toPath(), z);
            z.closeEntry();
        }
        z.finish();
    }

    /** apps can only take a file, so it goes as a zip */
    void share() {
        toast("Packing it up…");
        try {
            Uri u = put(cleanName() + " code.zip", "application/zip", this::zip);
            ui.post(() -> startActivity(Intent.createChooser(new Intent(Intent.ACTION_SEND).setType("application/zip").putExtra(Intent.EXTRA_STREAM, u).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION), null)));
        } catch (Exception e) {
            toast("Couldn't share it: " + e.getMessage());
        }
    }

    /** the app itself. more than one apk goes in an .apks file, that's just a zip */
    void saveApk() {
        toast("Saving…");
        try {
            boolean one = app.apks.size() == 1;
            put(cleanName() + (one ? ".apk" : ".apks"), "application/octet-stream", o -> {
                if (one) { Files.copy(new File(app.apks.get(0)).toPath(), o); return; }
                ZipOutputStream z = new ZipOutputStream(o);
                z.setLevel(0);
                for (String p : app.apks) {
                    z.putNextEntry(new ZipEntry(new File(p).getName()));
                    Files.copy(new File(p).toPath(), z);
                    z.closeEntry();
                }
                z.finish();
            });
            toast("Saved to Downloads");
        } catch (Exception e) {
            toast("Couldn't save it: " + e.getMessage());
        }
    }

    Uri put(String name, String type, Write w) throws IOException {
        if (Build.VERSION.SDK_INT < 29) throw new IOException("this android version needs the picker");
        ContentValues v = new ContentValues();
        v.put(MediaStore.MediaColumns.DISPLAY_NAME, name);
        v.put(MediaStore.MediaColumns.MIME_TYPE, type);
        v.put(MediaStore.MediaColumns.IS_PENDING, 1);   // nobody sees it until it's all there
        Uri u = getContentResolver().insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, v);
        try {
            try (OutputStream o = getContentResolver().openOutputStream(u)) { w.to(o); }
            v.clear();
            v.put(MediaStore.MediaColumns.IS_PENDING, 0);
            getContentResolver().update(u, v, null, null);
            return u;
        } catch (Exception e) {
            getContentResolver().delete(u, null, null);
            throw new IOException(e.getMessage());
        }
    }

    @Override protected void onActivityResult(int what, int result, Intent data) {
        if (result != RESULT_OK || data == null) return;
        if (what == SAVE) {
            Uri to = data.getData();
            back.execute(() -> {
                try (OutputStream o = getContentResolver().openOutputStream(to, "wt")) {
                    zip(o);
                    toast("Saved");
                } catch (Exception e) {
                    // don't leave half a file behind
                    try { DocumentsContract.deleteDocument(getContentResolver(), to); } catch (Exception ignored) {}
                    toast("Couldn't save it: " + e.getMessage());
                }
            });
        } else if (what == PICK) {
            List<Uri> uris = new ArrayList<>();
            if (data.getClipData() != null) {
                for (int i = 0; i < data.getClipData().getItemCount(); i++) uris.add(data.getClipData().getItemAt(i).getUri());
            } else {
                uris.add(data.getData());
            }
            toast("Copying…");
            new Thread(() -> copy(uris)).start();
        }
    }

    /** the engine needs real files, picked ones are just streams */
    void copy(List<Uri> uris) {
        File dir = new File(getCacheDir(), "picked");
        try {
            dir.mkdirs();
            for (File f : dir.listFiles()) f.delete();
            Apps.Item a = new Apps.Item();
            a.apks = new ArrayList<>();
            a.id = "";
            for (Uri u : uris) {
                File f = new File(dir, a.apks.size() + ".apk");
                try (InputStream i = getContentResolver().openInputStream(u)) { Files.copy(i, f.toPath()); }
                a.apks.add(f.getPath());
                if (a.name == null) {
                    try (android.database.Cursor c = getContentResolver().query(u, new String[]{OpenableColumns.DISPLAY_NAME}, null, null, null)) {
                        if (c != null && c.moveToFirst()) a.name = c.getString(0);
                    }
                }
            }
            if (a.name == null) a.name = "Picked file";
            ui.post(() -> { if (!isDestroyed()) openApp(a); });
        } catch (Exception e) {
            toast("Couldn't open that: " + e.getMessage());
        }
    }
}
