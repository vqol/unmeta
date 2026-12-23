package io.github.vqol.unmeta;

import java.nio.charset.StandardCharsets;
import java.util.*;
import java.util.function.*;

/**
 * 3d files: .obj, .stl and .glb (that one's in Glb.java). does the same as desktop/src/model.rs, with lower limits. keep them the same.
 * the files come out of somebody's app, so nothing in them gets believed. nothing in here needs android, so android/test.sh can try it anywhere
 */
class Model {
    /** more triangles than this don't get shown. one is about 100 bytes */
    static final int MOST = 500_000;
    /** all pictures of one model together, in pixels, and how many get tried */
    static final int ROOM = 12 << 20, TRIES = 64;
    static final String BROKEN = "the file is broken", BIG = "it's too big", ODD = "it's packed in a way unmeta can't read yet";
    private static final float[] SAME = {1, 1, 0, 0};

    /** why it can't be shown */
    static class Bad extends Exception {
        Bad(String why) { super(why, null, false, false); }
    }

    /** a picture, and smaller and smaller ones of it for when it's far away. starts at the top */
    static class Pic {
        final List<int[]> px = new ArrayList<>();
        final List<int[]> size = new ArrayList<>();

        Pic(int w, int h, int[] all) {
            px.add(all);
            size.add(new int[]{w, h});
            while (Math.max(w, h) > 1) {
                int nw = Math.max(1, w / 2), nh = Math.max(1, h / 2);
                int[] next = new int[nw * nh];
                for (int i = 0; i < next.length; i++) {
                    int x = i % nw * 2, y = i / nw * 2, x1 = Math.min(x + 1, w - 1), y1 = Math.min(y + 1, h - 1);
                    int a = all[y * w + x], b = all[y * w + x1], c = all[y1 * w + x], d = all[y1 * w + x1], o = 0;
                    for (int s = 0; s < 32; s += 8) o |= ((a >>> s & 255) + (b >>> s & 255) + (c >>> s & 255) + (d >>> s & 255)) / 4 << s;
                    next[i] = o;
                }
                w = nw;
                h = nh;
                px.add(all = next);
                size.add(new int[]{w, h});
            }
        }
    }

    /** opens a png, jpg.. with at most this many pixels. null = it can't */
    interface Pictures { Pic open(byte[] b, int most); }

    /** what a surface is made of */
    static class Stuff {
        float[] color = {1, 1, 1};
        Pic pic;
        /** parts of the picture that are more see-through than this are holes */
        int hole = -1;
    }

    /** how many triangles. each has 3 corners in p, which way the surface looks there in look, and where that is on the picture in spot (null = no pictures) */
    int count;
    float[] p = new float[0], look = p, spot;
    /** what it's made of, less than 0 = it doesn't say */
    int[] of = new int[0];
    final List<Stuff> stuff = new ArrayList<>();
    final List<Pic> pics = new ArrayList<>();
    /** pictures it wants that aren't there or can't be read */
    int missing;
    /** the picture just has the same name */
    boolean guess;

    /** gets a file from where the model is: "../pictures/a.png" */
    final Function<String, byte[]> beside;
    final BooleanSupplier stop;
    private final Pictures open;
    private int room = ROOM, tries;

    Model(Function<String, byte[]> beside, Pictures open, BooleanSupplier stop) {
        this.beside = beside;
        this.open = open;
        this.stop = stop;
    }

    static boolean is(String name) { return Set.of("obj", "stl", "glb").contains(ending(name)); }

    static String ending(String name) { return name.substring(name.lastIndexOf('.') + 1).toLowerCase(Locale.ROOT); }

    static Model read(String name, byte[] b, Function<String, byte[]> beside, Pictures open, BooleanSupplier stop) throws Bad {
        Model m = new Model(beside, open, stop);
        switch (ending(name)) {
            case "obj" -> m.obj(b, name);
            case "stl" -> m.stl(b);
            default -> new Glb(m, b).read();
        }
        if (m.count == 0) throw new Bad("there are no surfaces in it");
        m.fit();
        return m;
    }

    String about() {
        String s = String.format(Locale.ROOT, "%,d triangle%s", count, count == 1 ? "" : "s");
        if (guess) s += ", the picture's just the one with the same name";
        else if (!pics.isEmpty()) s += ", " + many(pics.size());
        return missing > 0 ? s + ", " + many(missing) + " missing" : s;
    }

    private static String many(int n) { return n + " picture" + (n == 1 ? "" : "s"); }

    void check() throws Bad { if (stop.getAsBoolean()) throw new Bad("stopped"); }

    /** null = it's missing */
    Pic pic(Supplier<byte[]> get) throws Bad {
        check();
        byte[] b = tries++ < TRIES && room > 0 ? get.get() : null;
        Pic p = b == null ? null : open.open(b, room);
        if (p == null || p.px.get(0).length > room) {
            missing++;
            return null;
        }
        room -= p.px.get(0).length;
        pics.add(p);
        return p;
    }

    /** one more triangle. 3 corners each, normals and spots can be null */
    void put(float[] at, float[] n, float[] t, int what) throws Bad {
        if (count == MOST) throw new Bad("it has over 500 thousand triangles, that's too many for a phone");
        if (count % 1024 == 0) check();
        for (float x : at) if (!finite(x)) throw new Bad(BROKEN);
        if (t != null) for (float x : t) if (!finite(x)) throw new Bad(BROKEN);
        if (count == of.length) {
            int more = Math.min(MOST, Math.max(256, count + count / 2));
            p = Arrays.copyOf(p, more * 9);
            look = Arrays.copyOf(look, more * 9);
            of = Arrays.copyOf(of, more);
            if (spot != null) spot = Arrays.copyOf(spot, more * 6);
        }
        System.arraycopy(at, 0, p, count * 9, 9);
        float ax = at[3] - at[0], ay = at[4] - at[1], az = at[5] - at[2], bx = at[6] - at[0], by = at[7] - at[1], bz = at[8] - at[2];
        for (int i = 0; i < 9; i += 3) {
            // one that doesn't point anywhere gets the way the triangle looks
            if (n == null || !unit(n[i], n[i + 1], n[i + 2], count * 9 + i)) unit(ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx, count * 9 + i);
        }
        if (t != null) {
            if (spot == null) spot = new float[of.length * 6];
            System.arraycopy(t, 0, spot, count * 6, 6);
        }
        of[count++] = what;
    }

    static boolean finite(float x) { return Math.abs(x) <= Float.MAX_VALUE; }

    private boolean unit(float x, float y, float z, int to) {
        float big = Math.max(Math.abs(x), Math.max(Math.abs(y), Math.abs(z)));
        boolean ok = big > 0 && finite(big);
        if (ok) { x /= big; y /= big; z /= big; }
        float n = ok ? (float) Math.sqrt(x * x + y * y + z * z) : 1;
        look[to] = ok ? x / n : 0;
        look[to + 1] = ok ? y / n : 0;
        look[to + 2] = ok ? z / n : 0;
        return ok;
    }

    /** moved to the middle, and everything fits in a ball of 1 */
    private void fit() {
        double[] mid = new double[3];
        double size = 0;
        for (int k = 0; k < 3; k++) {
            double lo = p[k], hi = p[k];
            for (int i = k; i < count * 9; i += 3) { lo = Math.min(lo, p[i]); hi = Math.max(hi, p[i]); }
            mid[k] = (lo + hi) / 2;
            size += (hi - lo) * (hi - lo) / 4;
        }
        size = Math.sqrt(size);
        for (int i = 0; i < count * 9; i++) p[i] = size > 0 ? (float) ((p[i] - mid[i % 3]) / size) : 0;
    }

    // ---- text

    /** goes through a file line by line and word by word, without making a string of all of it */
    static class Words {
        final byte[] b;
        /** the line, and the word */
        int start, end = -1, from, to;

        Words(byte[] b) { this.b = b; }

        boolean line() {
            if (end >= b.length) return false;
            start = to = end + 1;
            for (end = start; end < b.length && b[end] != '\n'; ) end++;
            return true;
        }

        static boolean gap(byte c) { return c == ' ' || c >= 9 && c <= 13 && c != 11; }

        boolean word() {
            for (from = to; from < end && gap(b[from]); ) from++;
            for (to = from; to < end && !gap(b[to]); ) to++;
            return to > from;
        }

        boolean is(String s) {
            if (to - from != s.length()) return false;
            for (int i = from; i < to; i++) if (b[i] != s.charAt(i - from)) return false;
            return true;
        }

        /** everything after the word. names can have spaces in them */
        String rest() { return new String(b, to, end - to, StandardCharsets.UTF_8).trim(); }

        float number() throws Bad {
            // nobody writes a longer one
            if (!word() || to - from > 100) throw new Bad(BROKEN);
            return Model.number(new String(b, from, to - from, StandardCharsets.ISO_8859_1));
        }

        /** the next number of a corner like 1/2/3, 0 = there isn't one */
        long corner() throws Bad {
            if (from >= to) return 0;
            int i = from;
            boolean minus = b[i] == '-';
            if (minus || b[i] == '+') i++;
            int digits = i;
            long n = 0;
            for (; i < to && b[i] != '/'; i++) {
                if (b[i] < '0' || b[i] > '9' || (n = n * 10 + b[i] - '0') > 1L << 40) throw new Bad(BROKEN);
            }
            boolean none = i == from;
            if (!none && (i == digits || n == 0)) throw new Bad(BROKEN);
            from = i + 1;
            return none ? 0 : minus ? -n : n;
        }
    }

    /** java also reads things like 1f and 0x1p3, those aren't numbers in here */
    static float number(String s) throws Bad {
        boolean plain = !s.isEmpty();
        for (int i = 0; i < s.length(); i++) if ("0123456789+-.eE".indexOf(s.charAt(i)) < 0) plain = false;
        String name = s.startsWith("-") || s.startsWith("+") ? s.substring(1) : s;
        if (name.equalsIgnoreCase("nan") || name.equalsIgnoreCase("inf")) return Float.NaN;
        if (!plain) throw new Bad(BROKEN);
        try { return Float.parseFloat(s); } catch (NumberFormatException e) { throw new Bad(BROKEN); }
    }

    /** a list of numbers that grows */
    private static class Floats {
        float[] all = new float[1024];
        int n;

        void add(float x) {
            if (n == all.length) all = Arrays.copyOf(all, n * 2);
            all[n++] = x;
        }

        /** counted from 1, less than 0 = from the end. -1 = there isn't one */
        int find(long i, int wide) throws Bad {
            if (i == 0) return -1;
            long at = i < 0 ? n / wide + i : i - 1;
            if (at < 0 || at >= n / wide) throw new Bad(BROKEN);
            return (int) at;
        }
    }

    /** a material, and how much smaller and how far aside its picture is */
    private record Named(int stuff, float[] fit) {}

    private void obj(byte[] b, String name) throws Bad {
        Floats at = new Floats(), looks = new Floats(), spots = new Floats();
        Map<String, Named> names = new HashMap<>();
        Named on = null;
        boolean says = false;
        int[] c = new int[9];
        float[] tp = new float[9], tn = new float[9], tt = new float[6];
        Words w = new Words(b);
        for (int lines = 0; w.line(); lines++) {
            if (lines % 1024 == 0) check();
            if (!w.word()) continue;
            if (w.is("v")) for (int i = 0; i < 3; i++) at.add(w.number());
            else if (w.is("vn")) for (int i = 0; i < 3; i++) looks.add(w.number());
            else if (w.is("vt")) {
                spots.add(w.number());
                float y = 0;
                try { y = w.number(); } catch (Bad e) { /* that one can be left out */ }
                spots.add(y);
            } else if (w.is("mtllib") && !says) {
                // every one of them costs time, and a real one has one
                says = true;
                byte[] m = beside.apply(w.rest());
                if (m == null) missing++; else mtl(m, names);
            } else if (w.is("usemtl")) on = names.get(w.rest());
            else if (w.is("f")) {
                float[] fit = on == null ? SAME : on.fit;
                for (int n = 0; w.word() && b[w.from] != '#'; n++) {
                    // the first corner, the one before and this one
                    if (n > 2) System.arraycopy(c, 6, c, 3, 3);
                    int k = Math.min(n, 2) * 3;
                    int end = w.to;
                    c[k] = at.find(w.corner(), 3);
                    if (c[k] < 0) throw new Bad(BROKEN);
                    // a wrong spot on the picture doesn't change the shape
                    int next = w.from;
                    try { c[k + 1] = spots.find(w.corner(), 2); } catch (Bad e) {
                        c[k + 1] = -1;
                        for (w.from = next; w.from < end && b[w.from] != '/'; ) w.from++;
                        w.from++;
                    }
                    c[k + 2] = looks.find(w.corner(), 3);
                    if (n < 2) continue;
                    boolean lit = c[2] >= 0 && c[5] >= 0 && c[8] >= 0, there = c[1] >= 0 && c[4] >= 0 && c[7] >= 0;
                    for (int i = 0; i < 3; i++) {
                        System.arraycopy(at.all, c[i * 3] * 3, tp, i * 3, 3);
                        if (lit) System.arraycopy(looks.all, c[i * 3 + 2] * 3, tn, i * 3, 3);
                        if (!there) continue;
                        int s = c[i * 3 + 1] * 2;
                        tt[i * 2] = spots.all[s] * fit[0] + fit[2];
                        // 0 is at the bottom of the picture in these
                        tt[i * 2 + 1] = 1 - (spots.all[s + 1] * fit[1] + fit[3]);
                    }
                    put(tp, lit ? tn : null, there ? tt : null, on == null ? -1 : on.stuff);
                }
            }
        }
        // it doesn't say anything, but there's a picture with its name
        if (says || spots.n == 0) return;
        String file = name.substring(name.lastIndexOf('/') + 1), stem = file.substring(0, file.lastIndexOf('.'));
        List<byte[]> all = new ArrayList<>();
        for (String e : List.of("png", "jpg", "jpeg", "webp", "tga", "bmp")) {
            byte[] x = beside.apply(stem + "." + e);
            if (x != null) all.add(x);
        }
        if (all.size() != 1) return;
        Stuff s = new Stuff();
        s.pic = pic(() -> all.get(0));
        guess = s.pic != null;
        stuff.add(s);
        Arrays.fill(of, 0, count, 0);
    }

    private static int skip(String s, int at) {
        while (at < s.length() && s.charAt(at) > ' ') at++;
        while (at < s.length() && s.charAt(at) <= ' ') at++;
        return at;
    }

    private static String word(String s, int at) {
        int to = at;
        while (to < s.length() && s.charAt(to) > ' ') to++;
        return s.substring(at, to);
    }

    /** the file next to an .obj that says what's made of what. one that's broken only costs the colors */
    private void mtl(byte[] b, Map<String, Named> names) throws Bad {
        Map<String, Pic> had = new HashMap<>();
        Named on = null;
        Words w = new Words(b);
        while (w.line()) {
            check();
            if (!w.word()) continue;
            if (w.is("newmtl")) {
                names.put(w.rest(), on = new Named(stuff.size(), SAME.clone()));
                stuff.add(new Stuff());
            }
            if (on == null) continue;
            Stuff s = stuff.get(on.stuff);
            if (w.is("Kd")) {
                try {
                    float[] c = new float[3];
                    for (int i = 0; i < 3; i++) c[i] = Math.max(0, Math.min(1, w.number()));
                    s.color = c;
                } catch (Bad e) { /* stays white */ }
            } else if (w.is("map_Kd")) {
                String l = w.rest();
                int at = 0;
                while (l.startsWith("-", at)) {
                    String what = word(l, at);
                    at = skip(l, at);
                    float[] x = new float[3];
                    int n = 0;
                    boolean two = what.equals("-mm"), many = what.equals("-s") || what.equals("-o") || what.equals("-t");
                    // -s and -o have up to 3 numbers, -mm has 2, the others have one word
                    for (int next; n < (many ? 3 : two ? 2 : 1) && (next = skip(l, at)) < l.length(); at = next) {
                        if (many || two) {
                            try { x[n] = number(word(l, at)); } catch (Bad e) { break; }
                            if (!finite(x[n])) break;
                        }
                        n++;
                    }
                    if (what.equals("-s")) { on.fit[0] = n > 0 ? x[0] : 1; on.fit[1] = n > 1 ? x[1] : 1; }
                    if (what.equals("-o")) { on.fit[2] = n > 0 ? x[0] : 0; on.fit[3] = n > 1 ? x[1] : 0; }
                }
                String file = l.substring(at);
                if (!had.containsKey(file)) had.put(file, pic(() -> beside.apply(file)));
                s.pic = had.get(file);
            }
        }
        // black times a picture is black. some programs write that when there's a picture
        for (Stuff s : stuff) if (s.pic != null && s.color[0] == 0 && s.color[1] == 0 && s.color[2] == 0) s.color = new float[]{1, 1, 1};
    }

    static int whole(byte[] b, int at) { return b[at] & 255 | (b[at + 1] & 255) << 8 | (b[at + 2] & 255) << 16 | b[at + 3] << 24; }

    /** up is z in these */
    private static void up(float[] t, int i, float x, float y, float z) {
        t[i] = x;
        t[i + 1] = z;
        t[i + 2] = -y;
    }

    private void stl(byte[] b) throws Bad {
        float[] t = new float[9];
        // the ones that aren't text can start with "solid" too, but only they have exactly this size
        if (b.length >= 84 && (whole(b, 80) & 0xffffffffL) * 50 + 84 == b.length) {
            for (int at = 84; at < b.length; at += 50) {
                for (int i = 0; i < 3; i++) {
                    int k = at + 12 + i * 12;
                    up(t, i * 3, Float.intBitsToFloat(whole(b, k)), Float.intBitsToFloat(whole(b, k + 4)), Float.intBitsToFloat(whole(b, k + 8)));
                }
                put(t, null, null, -1);
            }
            return;
        }
        Words w = new Words(b);
        int n = 0;
        boolean solid = false;
        while (w.line()) {
            if (!w.word()) continue;
            if (!solid && !new String(b, w.from, Math.min(5, w.to - w.from), StandardCharsets.ISO_8859_1).equals("solid")) throw new Bad(BROKEN);
            solid = true;
            if (w.is("vertex")) {
                if (n == 3) throw new Bad(BROKEN);
                up(t, n++ * 3, w.number(), w.number(), w.number());
            } else if (w.is("endfacet")) {
                if (n != 3) throw new Bad(BROKEN);
                put(t, null, null, -1);
                n = 0;
            }
        }
        if (!solid) throw new Bad(BROKEN);
    }

    /** which file "../pictures/a.png" is when that's in from. often it's a path on somebody's computer, then the name has to do, but only when just one file has it */
    static String beside(List<String> all, String from, String to) {
        to = to.replace('\\', '/');
        Deque<String> path = new ArrayDeque<>(List.of(from.split("/")));
        path.pollLast();
        for (String p : to.split("/")) {
            if (p.equals("..")) path.pollLast(); else if (!p.isEmpty() && !p.equals(".")) path.addLast(p);
        }
        String exact = String.join("/", path), name = to.substring(to.lastIndexOf('/') + 1), found = null;
        if (all.contains(exact)) return exact;
        // same name = in the same folder, no need to look further
        if (name.isEmpty() || !to.contains("/")) return null;
        for (String a : all) {
            if (!a.substring(a.lastIndexOf('/') + 1).equalsIgnoreCase(name)) continue;
            if (found != null) return null;
            found = a;
        }
        return found;
    }
}
