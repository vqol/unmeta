package io.github.vqol.unmeta;

import android.content.*;
import android.graphics.*;
import android.graphics.drawable.GradientDrawable;
import android.text.*;
import android.text.style.*;
import android.view.*;
import android.widget.*;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.util.*;
import java.util.regex.*;

/** the files that came out. phones are small, so it's one thing at a time: a folder, and a file fills the whole screen. only for reading */
class Viewer {
    /** more than this of one file doesn't get loaded, phones don't have the memory */
    static final int MOST = 16 << 20;
    /** longer lines get cut into pieces. minified js is one line of a megabyte, drawing that takes forever */
    static final int CUT = 300;

    final Main m;
    final File root;
    /** the ones that were locked */
    final Set<String> got;
    /** the folders you went through to get here, and how far each was scrolled */
    final Deque<File> way = new ArrayDeque<>();
    final Map<File, android.os.Parcelable> spots = new HashMap<>();
    List<File> all;
    String query = "";
    ListView list;
    /** the thread that reads looks at it too */
    volatile File file;
    Doc doc;

    Viewer(Main m, File root, Collection<String> got) {
        this.m = m;
        this.root = root;
        this.got = new HashSet<>(got);
        way.push(root);
    }

    // ---- folders

    /** a folder with only a folder in it isn't worth a tap */
    static File squash(File d) {
        for (File[] in; (in = d.listFiles()) != null && in.length == 1 && in[0].isDirectory(); ) d = in[0];
        return d;
    }

    static String under(File from, File f) { return f.getPath().substring(from.getPath().length() + 1); }

    boolean unlocked(File f) {
        String s = under(root, f);
        // from a split app they're in a folder for every apk
        for (int i = 0; i >= 0; i = s.indexOf('/', i + 1)) if (got.contains(i == 0 ? s : s.substring(i + 1))) return true;
        return false;
    }

    void showFolder(boolean goingBack) {
        m.page = Main.Page.FILES;
        m.hideKeyboard();
        file = null;
        doc = shown = null;
        File here = way.peek();
        LinearLayout v = m.col(0, 0, 0);
        v.addView(top(here == root ? m.app.name : here.getName(), here == root ? "Everything that came out" : under(root, here), null));
        LinearLayout pad = m.col(16, 6, 0);
        TextView empty = m.text("Nothing with that name", 16, 450, m.dim);
        List<File> in = new ArrayList<>();
        BaseAdapter rows = new BaseAdapter() {
            public int getCount() { return in.size(); }
            public Object getItem(int i) { return in.get(i); }
            public long getItemId(int i) { return i; }
            public View getView(int i, View old, ViewGroup p) { return row(in.get(i), here, (LinearLayout) old); }
        };
        Runnable fill = () -> {
            in.clear();
            in.addAll(query.isEmpty() ? inside(here) : search(query));
            empty.setVisibility(in.isEmpty() ? View.VISIBLE : View.GONE);
            rows.notifyDataSetChanged();
        };
        pad.addView(m.search("Find a file", query, s -> { query = s.trim(); fill.run(); }, null));
        v.addView(pad);
        empty.setPadding(m.dp(24), m.dp(24), 0, 0);
        v.addView(empty);
        v.addView(list = list(rows), new LinearLayout.LayoutParams(-1, 0, 1));
        fill.run();
        if (spots.get(here) != null) list.onRestoreInstanceState(spots.get(here));
        m.show(v, goingBack);
    }

    ListView list(BaseAdapter rows) {
        ListView l = new ListView(m);
        l.setDivider(null);
        l.setSelector(android.R.color.transparent);
        l.setClipToPadding(false);
        l.setPadding(0, m.dp(8), 0, m.dp(24));
        l.setFastScrollEnabled(true);
        l.setAdapter(rows);
        return l;
    }

    /** folders first */
    static List<File> inside(File d) {
        File[] in = d.listFiles();
        List<File> l = new ArrayList<>(in == null ? List.of() : List.of(in));
        l.sort(Comparator.comparing((File f) -> !f.isDirectory()).thenComparing(f -> f.getName().toLowerCase()));
        return l;
    }

    /** looks in every folder, not just this one */
    List<File> search(String q) {
        if (all == null) {
            Main.walk(root, all = new ArrayList<>());
            all.sort(Comparator.comparing(f -> f.getPath().toLowerCase()));
        }
        List<File> l = new ArrayList<>();
        for (File f : all) if (under(root, f).toLowerCase().contains(q.toLowerCase())) l.add(f);
        return l;
    }

    View row(File f, File here, LinearLayout r) {
        if (r == null) {
            r = m.line();
            r.setPadding(m.dp(20), m.dp(8), m.dp(16), m.dp(8));
            r.setMinimumHeight(m.dp(56));
            LinearLayout t = m.col(0, 0, 0);
            t.addView(m.oneLine(m.text("", 16, 500, m.ink)));
            t.addView(m.oneLine(m.text("", 13, 420, m.dim)));
            r.addView(t, m.rest(-2));
            View dot = new View(m);
            GradientDrawable d = new GradientDrawable();
            d.setShape(GradientDrawable.OVAL);
            d.setColor(m.accentText());
            dot.setBackground(d);
            dot.setContentDescription("Was locked");
            LinearLayout.LayoutParams p = new LinearLayout.LayoutParams(m.dp(9), m.dp(9));
            p.setMargins(m.dp(12), 0, m.dp(8), 0);
            r.addView(dot, p);
            r.addView(m.icon(R.drawable.next, m.dim, null, null), m.dp(24), m.dp(24));
        }
        boolean folder = f.isDirectory();
        File to = folder ? squash(f) : f;
        LinearLayout t = (LinearLayout) r.getChildAt(0);
        ((TextView) t.getChildAt(0)).setText(query.isEmpty() ? under(here, to) : f.getName());
        String[] in = folder ? to.list() : null;
        String about = folder ? Main.count(in == null ? 0 : in.length, "thing") : Main.size(f.length());
        String of = query.isEmpty() || f.getParentFile().equals(root) ? "" : "  in " + under(root, f.getParentFile());
        ((TextView) t.getChildAt(1)).setText(about + of);
        r.getChildAt(1).setVisibility(!folder && unlocked(f) ? View.VISIBLE : View.GONE);
        r.getChildAt(2).setVisibility(folder ? View.VISIBLE : View.GONE);
        r.setBackground(m.round(m.bg, 0));
        r.setOnClickListener(v -> {
            spots.put(here, list.onSaveInstanceState());
            if (folder) { way.push(to); showFolder(false); } else open(f);
        });
        return r;
    }

    /** false = there's nothing left to go back to in here */
    boolean goBack() {
        if (file != null) { showFolder(true); return true; }
        if (!query.isEmpty()) { query = ""; showFolder(true); return true; }
        if (way.size() == 1) return false;
        spots.remove(way.pop());
        showFolder(true);
        return true;
    }

    LinearLayout top(String title, String about, View more) {
        LinearLayout l = m.line();
        l.setPadding(m.dp(8), m.dp(8), m.dp(8), 0);
        l.addView(m.icon(R.drawable.back, m.ink, "Back", m::goBack), m.dp(48), m.dp(48));
        LinearLayout t = m.col(0, 0, 0);
        t.setPadding(m.dp(8), 0, m.dp(8), 0);
        t.addView(m.oneLine(m.text(title, 20, 620, m.ink)));
        TextView a = m.oneLine(m.text(about, 13, 430, m.dim));
        // the end of a path says more than the start
        a.setEllipsize(TextUtils.TruncateAt.START);
        t.addView(a);
        l.addView(t, m.rest(-2));
        if (more != null) l.addView(more, m.dp(48), m.dp(48));
        return l;
    }

    // ---- one file

    static class Doc {
        byte[] b;
        /** where every row starts, and its line number. 0 = still the line from before. null = not text */
        int[] rows, lines;
        Bitmap image;
        String find = "", error;
        boolean finding;
        int hit = -1, spot;
        /** a 3d file, or why it can't be shown. raw = what's in the file instead */
        Model model;
        String why;
        boolean raw;
        Draw.Cam cam = Draw.Cam.START;
        /** something to listen to, and how far it is */
        boolean sound;
        int at;

        int count() { return rows == null ? (b.length + 7) / 8 : rows.length; }

        int end(int row) { return row + 1 < rows.length ? rows[row + 1] : b.length; }

        /** wide enough to be useful, narrow enough for a phone */
        String text(int row) {
            if (rows != null) return new String(b, rows[row], end(row) - rows[row], StandardCharsets.UTF_8).replaceAll("[\r\n]+$", "");
            StringBuilder h = new StringBuilder(), t = new StringBuilder();
            for (int i = row * 8; i < row * 8 + 8; i++) {
                h.append(i < b.length ? String.format("%02x ", b[i]) : "   ");
                if (i < b.length) t.append(b[i] >= 32 && b[i] < 127 ? (char) b[i] : '.');
            }
            return h + " " + t;
        }

        /** the next one after the last one, then from the top again */
        void next(String what) {
            byte[] w = what.getBytes(StandardCharsets.UTF_8);
            int from = what.equals(find) ? hit + 1 : 0;
            find = what;
            hit = w.length == 0 ? -1 : at(w, from, b.length);
            if (hit < 0 && w.length > 0) hit = at(w, 0, Math.min(b.length, from + w.length));
        }

        private int at(byte[] w, int from, int to) {
            next:
            for (int i = from; i + w.length <= to; i++) {
                for (int k = 0; k < w.length; k++) if (small(b[i + k]) != small(w[k])) continue next;
                return i;
            }
            return -1;
        }

        static int small(byte c) { return c >= 'A' && c <= 'Z' ? c + 32 : c; }

        int hitRow() {
            if (hit < 0 || rows == null) return hit < 0 ? -1 : hit / 8;
            int i = Arrays.binarySearch(rows, hit);
            return i < 0 ? -i - 2 : i;
        }
    }

    static Doc read(File f) {
        Doc d = new Doc();
        try (InputStream i = new FileInputStream(f)) {
            d.b = new byte[(int) Math.min(f.length(), MOST)];
            new DataInputStream(i).readFully(d.b);
        } catch (IOException e) {
            d.b = new byte[0];
            d.error = "Couldn't open it: " + e.getMessage();
            return d;
        }
        BitmapFactory.Options o = new BitmapFactory.Options();
        o.inJustDecodeBounds = true;
        BitmapFactory.decodeFile(f.getPath(), o);
        if (o.outWidth > 0) {
            // a tiny file can claim to be huge
            o.inSampleSize = Math.max(1, Integer.highestOneBit(Math.max(o.outWidth, o.outHeight) / 1024));
            o.inJustDecodeBounds = false;
            d.image = BitmapFactory.decodeFile(f.getPath(), o);
        }
        if (d.image == null) split(d);
        return d;
    }

    /** a 3d file. only ones that are all there, and anything it needs from other files has to be one that came out of the app too */
    void solid(File f, Doc d) {
        if (!Model.is(f.getName()) || d.error != null) return;
        List<File> files = new ArrayList<>();
        Main.walk(root, files);
        List<String> names = new ArrayList<>();
        for (File x : files) names.add(under(root, x));
        String name = under(root, f);
        try {
            if (d.b.length < f.length()) throw new Model.Bad(Model.BIG);
            d.model = Model.read(name, d.b, to -> {
                String at = Model.beside(names, name, to);
                File x = at == null ? null : new File(root, at);
                // the ones that say the colors are text, they're never this big
                if (x == null || x.length() > (at.endsWith(".mtl") ? 1 << 20 : MOST)) return null;
                try { return java.nio.file.Files.readAllBytes(x.toPath()); } catch (IOException e) { return null; }
            }, Viewer::picture, () -> file != f || Thread.currentThread().isInterrupted());
        } catch (Model.Bad e) {
            d.why = "Can't show this one in 3d, " + e.getMessage();
        } catch (OutOfMemoryError e) {
            d.why = "Can't show this one in 3d, there isn't enough memory for it";
        }
    }

    /** small enough for a phone. colors stay the way they are where it's see-through, models use that for other things */
    static Model.Pic picture(byte[] b, int most) {
        BitmapFactory.Options o = new BitmapFactory.Options();
        o.inJustDecodeBounds = true;
        BitmapFactory.decodeByteArray(b, 0, b.length, o);
        // a tiny file can claim to be huge
        if (o.outWidth <= 0 || o.outHeight <= 0 || Math.max(o.outWidth, o.outHeight) > 8192) return null;
        for (o.inSampleSize = 1; Math.max(o.outWidth, o.outHeight) / o.inSampleSize > 1024; ) o.inSampleSize *= 2;
        if ((long) (o.outWidth / o.inSampleSize) * (o.outHeight / o.inSampleSize) > most) return null;
        o.inJustDecodeBounds = false;
        o.inPremultiplied = false;
        o.inPreferredConfig = Bitmap.Config.ARGB_8888;
        Bitmap i = BitmapFactory.decodeByteArray(b, 0, b.length, o);
        if (i == null) return null;
        int w = i.getWidth(), h = i.getHeight();
        int[] px = new int[w * h];
        i.getPixels(px, 0, w, 0, 0, w, h);
        i.recycle();
        return new Model.Pic(w, h, px);
    }

    static void split(Doc d) {
        byte[] b = d.b;
        int odd = 0, look = Math.min(b.length, 1 << 16);
        for (int i = 0; i < look; i++) {
            if (b[i] == 0) return;
            if (b[i] >= 0 && b[i] < 32 && b[i] != '\n' && b[i] != '\r' && b[i] != '\t') odd++;
        }
        for (char c : new String(b, 0, look, StandardCharsets.UTF_8).toCharArray()) if (c == '\ufffd') odd++;
        if (odd * 50L > look) return;
        int[] rows = new int[1024], lines = new int[1024];
        int n = 0, line = 1;
        for (int at = 0; ; line++) {
            int stop = at;
            while (stop < b.length && b[stop] != '\n') stop++;
            for (int from = at, number = line; ; number = 0) {
                if (n == rows.length) { rows = Arrays.copyOf(rows, n * 2); lines = Arrays.copyOf(lines, n * 2); }
                rows[n] = from;
                lines[n++] = number;
                int to = Math.min(stop, from + CUT);
                // not in the middle of a letter
                while (to < stop && to > from + CUT - 4 && (b[to] & 0xc0) == 0x80) to--;
                from = to;
                if (to == stop) break;
            }
            if (stop == b.length) break;
            at = stop + 1;
        }
        d.rows = Arrays.copyOf(rows, n);
        d.lines = Arrays.copyOf(lines, n);
    }

    void open(File f) {
        m.hideKeyboard();
        file = f;
        doc = null;
        showFile();
        m.back.execute(() -> {
            // already gone back
            if (file != f) return;
            Doc d = read(f);
            solid(f, d);
            d.sound = d.error == null && d.image == null && SoundView.is(f.getName());
            m.ui.post(() -> {
                if (file != f || m.isDestroyed()) return;
                doc = d;
                showFile();
            });
        });
    }

    Doc shown;

    void showFile() {
        // turning the phone makes the page again, stay where it was
        if (doc != null && doc == shown && list != null && list.isAttachedToWindow()) doc.spot = list.getFirstVisiblePosition();
        shown = doc;
        boolean same = m.page == Main.Page.FILE;
        m.page = Main.Page.FILE;
        Doc d = doc;
        LinearLayout v = m.col(0, 0, 0);
        String about = Main.size(file.length());
        if (d != null && d.b.length < file.length() && d.error == null) about += ", this is the first " + Main.size(d.b.length);
        boolean solid = d != null && d.model != null && !d.raw, song = d != null && d.sound && !d.raw;
        if (song) about = Main.size(file.length());
        if (d != null && d.rows == null && d.image == null && d.error == null && !solid && !song) {
            about = file.getName().endsWith(".dex") ? new File(file + ".txt").exists() ? "The readable one is right next to it" : "Turn on readable code in settings to read this" : about + ", not text so it's raw bytes";
        }
        LinearLayout box = m.col(16, 6, 0);
        View glass = d == null || solid || song || d.image != null || d.error != null ? null : m.icon(R.drawable.search, m.ink, "Find in here", () -> {
            d.finding = !d.finding;
            if (!d.finding) d.hit = -1;
            showFile();
            if (d.finding) type();
        });
        v.addView(top(file.getName(), about, glass));
        if (d == null) {
            m.add(v, middle(m.text("Opening…", 16, 450, m.dim)), 24);
        } else if (d.error != null) {
            m.add(v, middle(m.text(d.error, 16, 450, m.dim)), 24);
        } else if (solid) {
            v.addView(model(d), new LinearLayout.LayoutParams(-1, 0, 1));
        } else if (song) {
            v.addView(new SoundView(m, file, d, why -> {
                if (doc != d) return;
                d.sound = false;
                d.why = why;
                showFile();
            }), new LinearLayout.LayoutParams(-1, 0, 1));
        } else if (d.image != null) {
            ImageView i = new ImageView(m);
            i.setImageBitmap(d.image);
            i.setPadding(m.dp(16), m.dp(16), m.dp(16), m.dp(16));
            i.setContentDescription(file.getName());
            v.addView(i, new LinearLayout.LayoutParams(-1, 0, 1));
        } else {
            Lines rows = new Lines(d);
            if (d.finding) {
                box.addView(field = m.search("Find in here", d.find, null, s -> {
                    d.next(s);
                    rows.notifyDataSetChanged();
                    if (d.hit < 0) m.toast("Not in here"); else list.setSelectionFromTop(d.hitRow(), m.dp(120));
                }));
                v.addView(box);
            }
            v.addView(list = list(rows), new LinearLayout.LayoutParams(-1, 0, 1));
            list.setSelection(d.spot);
        }
        if (d != null && (d.model != null || d.sound || d.why != null)) v.addView(about(d));
        m.show(v, false);
        if (same) {   // still the same page, so don't slide it in again
            v.animate().cancel();
            v.setAlpha(1);
            v.setTranslationX(0);
        }
    }

    /** the model, and how it works for as long as nobody touched it */
    View model(Doc d) {
        FrameLayout l = new FrameLayout(m);
        TextView how = m.text("Drag to turn, two fingers to zoom and move, double tap to start over", 13, 430, m.dim);
        how.setGravity(Gravity.CENTER);
        how.setPadding(m.dp(24), 0, m.dp(24), m.dp(8));
        how.setVisibility(d.cam.equals(Draw.Cam.START) ? View.VISIBLE : View.INVISIBLE);
        ModelView view = new ModelView(m, d.model, Look.mix(0xffd8d8d8, m.accent, .3f), d.cam, c -> {
            d.cam = c;
            how.setVisibility(c.equals(Draw.Cam.START) ? View.VISIBLE : View.INVISIBLE);
        });
        view.setContentDescription("3d model, " + d.model.about());
        l.addView(view, new FrameLayout.LayoutParams(-1, -1));
        l.addView(how, new FrameLayout.LayoutParams(-1, -2, Gravity.BOTTOM));
        return l;
    }

    /** what's in the model or why it can't be shown, and the switch between it and the file */
    View about(Doc d) {
        LinearLayout l = m.line();
        l.setPadding(m.dp(20), m.dp(8), m.dp(16), m.dp(12));
        l.addView(m.text(d.model != null ? d.model.about() : d.sound ? "Stops when you leave this page" : d.why, 13, 450, m.dim), m.rest(-2));
        if (d.model == null && !d.sound) return l;
        TextView b = (TextView) m.chip(d.raw && d.sound ? "Listen to it" : d.raw ? "See it in 3d" : "What's in the file", false, () -> {
            d.raw = !d.raw;
            d.finding = false;
            d.hit = -1;
            showFile();
        });
        LinearLayout.LayoutParams p = new LinearLayout.LayoutParams(-2, m.dp(48));
        p.leftMargin = m.dp(12);
        l.addView(b, p);
        return l;
    }

    View field;

    /** ready to type */
    void type() {
        EditText e = field.findViewWithTag("text");
        e.requestFocus();
        e.post(() -> m.getSystemService(android.view.inputmethod.InputMethodManager.class).showSoftInput(e, 0));
    }

    View middle(TextView t) {
        t.setGravity(Gravity.CENTER);
        return t;
    }

    static final String WORDS = "abstract|and|as|async|await|base|bool|boolean|break|byte|case|catch|char|class|const|continue|def|default|do|double|elif|else|elseif|end|enum|export|extends|extern"
        + "|false|final|finally|float|for|foreach|from|func|function|goto|if|implements|import|in|instanceof|int|interface|internal|is|let|local|long|namespace|native|new|nil|not|null|object|operator"
        + "|or|out|override|package|private|protected|public|readonly|ref|repeat|return|sbyte|sealed|self|short|signal|static|string|struct|super|switch|then|this|throw|throws|true|try|typeof|uint"
        + "|ulong|until|ushort|using|var|virtual|void|volatile|while|with|yield";

    /** good enough for any language: 1 comment, 2 string, 3 number, 4 word that means something. null = leave it alone */
    static Pattern colors(String name) {
        String ext = name.substring(name.lastIndexOf('.') + 1).toLowerCase();
        String note = switch (ext) {
            case "log", "md" -> null;
            case "lua" -> "--.*";
            case "gd", "py", "sh", "cfg", "txt", "yml", "yaml", "tres", "tscn" -> "#.*";
            case "json", "xml", "html" -> "(?!)";
            default -> "//.*";
        };
        if (note == null) return null;
        // move-result-object is one word in a java listing
        String in = ext.equals("txt") ? "[\\w-]" : "\\w";
        return Pattern.compile("(" + note + ")|(\"(?:\\\\.|[^\"\\\\])*\"?|'(?:\\\\.|[^'\\\\])*'?|`(?:\\\\.|[^`\\\\])*`?)|(?<!" + in + ")(\\d[\\w.]*)|(?<!" + in + ")(" + WORDS + ")(?!" + in + ")");
    }

    class Lines extends BaseAdapter {
        final Doc d;
        final Pattern colors = Viewer.colors(file.getName());
        final int wide;

        Lines(Doc d) {
            this.d = d;
            int digits = d.rows == null ? 7 : Math.max(3, ("" + (d.lines.length)).length());
            wide = m.dp(digits * 6.7f + 10);
        }

        public int getCount() { return d.count(); }
        public Object getItem(int i) { return i; }
        public long getItemId(int i) { return i; }

        TextView mono(float size, int color) {
            TextView t = m.text("", size, 400, color);
            t.setTypeface(Typeface.MONOSPACE);
            return t;
        }

        public View getView(int i, View old, ViewGroup p) {
            LinearLayout r = (LinearLayout) old;
            if (r == null) {
                r = new LinearLayout(m);
                r.setPadding(m.dp(6), m.dp(1), m.dp(12), m.dp(1));
                TextView n = mono(11, Look.mix(m.bg, m.dim, .7f));
                n.setGravity(Gravity.END);
                n.setPadding(0, m.dp(1), m.dp(10), 0);
                r.addView(n, wide, -2);
                r.addView(mono(12, m.ink), m.rest(-2));
            }
            String s = d.text(i);
            ((TextView) r.getChildAt(0)).setText(d.rows == null ? String.format("%x", i * 8) : d.lines[i] == 0 ? "" : "" + d.lines[i]);
            TextView t = (TextView) r.getChildAt(1);
            t.setMaxLines(d.rows == null ? 1 : Integer.MAX_VALUE);
            t.setText(d.rows == null || colors == null ? s : paint(s));
            r.setBackgroundColor(d.hitRow() == i ? Look.mix(m.bg, m.accent, .25f) : 0);
            r.setOnLongClickListener(v -> {
                m.getSystemService(android.content.ClipboardManager.class).setPrimaryClip(ClipData.newPlainText("line", line(i)));
                m.toast("Line copied");
                return true;
            });
            return r;
        }

        /** all of it, also when it got cut */
        String line(int i) {
            if (d.rows == null) return d.text(i);
            int from = i, to = i + 1;
            while (d.lines[from] == 0) from--;
            while (to < d.lines.length && d.lines[to] == 0) to++;
            // android falls over when more than a megabyte gets copied
            int n = Math.min(d.end(to - 1) - d.rows[from], 200_000);
            return new String(d.b, d.rows[from], n, StandardCharsets.UTF_8).replaceAll("[\r\n]+$", "");
        }

        CharSequence paint(String s) {
            SpannableString o = new SpannableString(s);
            int[] c = {m.dim, m.dark ? 0xff9cd08f : 0xff2b732f, m.dark ? 0xffe8b06c : 0xff9a5500, m.accentText()};
            for (Matcher x = colors.matcher(s); x.find(); ) {
                for (int g = 1; g <= 4; g++) if (x.group(g) != null) o.setSpan(new ForegroundColorSpan(c[g - 1]), x.start(), x.end(), 0);
            }
            return o;
        }
    }
}
