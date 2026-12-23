package io.github.vqol.unmeta;

import io.github.vqol.unmeta.Model.*;
import java.nio.charset.StandardCharsets;
import java.util.*;

/** .glb: a json that says what's in the block of numbers after it. fills in a Model */
class Glb {
    /** how big that json can be, how many things can be in it, and how many pieces the models can have */
    static final int HEAD = 4 << 20, THINGS = 500_000, PIECES = 100_000;

    final Model to;
    final byte[] b;
    /** where the numbers are */
    int bin, end;
    Object j;
    int pieces;
    /** for every material: which list of spots it uses, and how those get moved */
    final List<Object[]> fits = new ArrayList<>();

    Glb(Model to, byte[] b) {
        this.to = to;
        this.b = b;
    }

    // ---- json: maps, lists, strings and doubles. false = true, false or null, nothing in here needs those

    static class Json {
        final byte[] b;
        int at, end, things;

        Json(byte[] b, int at, int end) {
            this.b = b;
            this.at = at;
            this.end = end;
        }

        static Bad bad() { return new Bad(Model.BROKEN); }

        byte next() throws Bad {
            while (at < end && Words.gap(b[at])) at++;
            if (at == end) throw bad();
            return b[at];
        }

        String text() throws Bad {
            if (next() != '"') throw bad();
            int from = ++at;
            while (at < end && b[at] != '"') at += b[at] == '\\' ? 2 : 1;
            if (at >= end) throw bad();
            // names with a \ in them stay like that, nothing gets looked up by those
            return new String(b, from, at++ - from, StandardCharsets.UTF_8);
        }

        /** true = there's another one */
        boolean more(char close) throws Bad {
            byte c = next();
            at++;
            if (c != ',' && c != close) throw bad();
            return c == ',';
        }

        Object read(int deep) throws Bad {
            if (deep == 0) throw bad();
            if (++things > THINGS) throw new Bad(Model.BIG);
            switch (next()) {
                case '"': return text();
                case '[': {
                    List<Object> l = new ArrayList<>();
                    at++;
                    if (next() == ']') { at++; return l; }
                    do l.add(read(deep - 1)); while (more(']'));
                    return l;
                }
                case '{': {
                    Map<String, Object> m = new HashMap<>();
                    at++;
                    if (next() == '}') { at++; return m; }
                    do {
                        String k = text();
                        if (next() != ':') throw bad();
                        at++;
                        m.putIfAbsent(k, read(deep - 1));
                    } while (more('}'));
                    return m;
                }
            }
            int from = at;
            while (at < end && at - from < 100 && "0123456789+-.Etrufalsen".indexOf(b[at]) >= 0) at++;
            String s = new String(b, from, at - from, StandardCharsets.ISO_8859_1);
            if (s.equals("true") || s.equals("false") || s.equals("null")) return false;
            for (int i = 0; i < s.length(); i++) if ("0123456789+-.eE".indexOf(s.charAt(i)) < 0) throw bad();
            try { return Double.parseDouble(s); } catch (NumberFormatException e) { throw bad(); }
        }
    }

    static Object get(Object o, String k) { return o instanceof Map<?, ?> m ? m.get(k) : null; }

    static List<?> list(Object o, String k) { return get(o, k) instanceof List<?> l ? l : List.of(); }

    /** less than 0 = it's not a whole number */
    static long whole(Object o) { return o instanceof Double d && d >= 0 && d < 4e9 && d == Math.rint(d) ? d.longValue() : -1; }

    /** a number that may be missing, but not wrong */
    static long num(Object o, String k, long or) throws Bad {
        Object x = get(o, k);
        long n = x == null ? or : whole(x);
        if (n < 0) throw new Bad(Model.BROKEN);
        return n;
    }

    static float[] floats(Object o, String k, float... or) throws Bad {
        if (get(o, k) == null) return or;
        List<?> l = list(o, k);
        if (l.size() != or.length) throw new Bad(Model.BROKEN);
        float[] f = new float[or.length];
        for (int i = 0; i < f.length; i++) {
            if (!(l.get(i) instanceof Double d)) throw new Bad(Model.BROKEN);
            f[i] = d.floatValue();
        }
        return f;
    }

    /** for things that only change how it looks: a wrong one's the same as none */
    static float[] maybe(Object o, String k, float... or) {
        try { return floats(o, k, or); } catch (Bad e) { return or; }
    }

    static Object of(List<?> l, long i) { return i >= 0 && i < l.size() ? l.get((int) i) : null; }

    static Object must(List<?> l, long i) throws Bad {
        Object o = of(l, i);
        if (o == null) throw new Bad(Model.BROKEN);
        return o;
    }

    // ---- places: 12 numbers, where x, y and z go and how far it moves

    static void turn(float[] m, float x, float y, float z, float[] to, int at) {
        for (int i = 0; i < 3; i++) to[at + i] = m[i] * x + m[3 + i] * y + m[6 + i] * z;
    }

    static void place(float[] m, float x, float y, float z, float[] to, int at) {
        turn(m, x, y, z, to, at);
        for (int i = 0; i < 3; i++) to[at + i] += m[9 + i];
    }

    static float[] matrix(Object n) throws Bad {
        if (get(n, "matrix") != null) {
            float[] m = floats(n, "matrix", new float[16]);
            return new float[]{m[0], m[1], m[2], m[4], m[5], m[6], m[8], m[9], m[10], m[12], m[13], m[14]};
        }
        float[] r = floats(n, "rotation", 0, 0, 0, 1), s = floats(n, "scale", 1, 1, 1), t = floats(n, "translation", 0, 0, 0);
        float x = r[0], y = r[1], z = r[2], w = r[3];
        return new float[]{
            (1 - 2 * (y * y + z * z)) * s[0], 2 * (x * y + z * w) * s[0], 2 * (x * z - y * w) * s[0],
            2 * (x * y - z * w) * s[1], (1 - 2 * (x * x + z * z)) * s[1], 2 * (y * z + x * w) * s[1],
            2 * (x * z + y * w) * s[2], 2 * (y * z - x * w) * s[2], (1 - 2 * (x * x + y * y)) * s[2],
            t[0], t[1], t[2]};
    }

    // ---- numbers

    /** a list of numbers that's still in the file. it never gets copied: a thousand small pieces can all use the same big one */
    class Numbers {
        final int from, step, kind;
        final long n;

        Numbers(long i, String what, int wide) throws Bad {
            Object a = must(list(j, "accessors"), i);
            if (get(a, "sparse") != null) throw new Bad(Model.ODD);
            n = num(a, "count", 0);
            kind = (int) num(a, "componentType", 0);
            int one = wide * switch (kind) {
                case 5121 -> 1;
                case 5123 -> 2;
                case 5125, 5126 -> 4;
                default -> throw new Bad(Model.BROKEN);
            };
            if (!what.equals(get(a, "type"))) throw new Bad(Model.BROKEN);
            Object v = must(list(j, "bufferViews"), whole(get(a, "bufferView")));
            if (num(v, "buffer", 0) != 0) throw new Bad("part of it is in another file");
            long size = num(v, "byteLength", 0), start = bin + num(v, "byteOffset", 0), stop = start + size;
            start += num(a, "byteOffset", 0);
            long s = num(v, "byteStride", one);
            if (stop > end || start > stop || s < one || s > 255 || n > 0 && (n - 1) * s + one > stop - start) throw new Bad(Model.BROKEN);
            from = (int) start;
            step = (int) s;
        }

        float real(long i, int k) { return Float.intBitsToFloat(Model.whole(b, from + (int) i * step + k * 4)); }

        long index(long i) {
            int at = from + (int) i * step;
            return kind == 5121 ? b[at] & 255 : kind == 5123 ? b[at] & 255 | (b[at + 1] & 255) << 8 : Model.whole(b, at) & 0xffffffffL;
        }

        float spot(long i, int k) {
            int at = from + (int) i * step;
            return switch (kind) {
                case 5121 -> (b[at + k] & 255) / 255f;
                case 5123 -> (b[at + k * 2] & 255 | (b[at + k * 2 + 1] & 255) << 8) / 65535f;
                case 5125 -> Float.NaN;   // not allowed, gets refused later
                default -> real(i, k);
            };
        }
    }

    Numbers points(Object i) throws Bad {
        Numbers n = new Numbers(whole(i), "VEC3", 3);
        if (n.kind != 5126) throw new Bad(Model.ODD);
        return n;
    }

    // ---- what it's made of

    /** the number of the picture that belongs to this texture, less than 0 = there's none */
    long picture(long texture) {
        Object t = of(list(j, "textures"), texture), webp = get(get(get(t, "extensions"), "EXT_texture_webp"), "source");
        return whole(webp != null ? webp : get(t, "source"));
    }

    byte[] open(long picture) {
        Object p = of(list(j, "images"), picture);
        if (get(p, "uri") instanceof String s) return s.startsWith("data:") ? null : to.beside.apply(s);
        Object v = of(list(j, "bufferViews"), whole(get(p, "bufferView")));
        if (v == null) return null;
        try {
            long from = bin + num(v, "byteOffset", 0), stop = from + num(v, "byteLength", 0);
            return num(v, "buffer", 0) != 0 || stop > end ? null : Arrays.copyOfRange(b, (int) from, (int) stop);
        } catch (Bad e) { return null; }
    }

    void stuff() throws Bad {
        Map<Long, Pic> had = new HashMap<>();
        for (Object m : list(j, "materials")) {
            Object pbr = get(m, "pbrMetallicRoughness"), t = get(pbr, "baseColorTexture");
            Stuff s = new Stuff();
            long i = whole(get(t, "index"));
            if (i >= 0) {
                long p = picture(i), key = p < 0 ? -1 - i : p;
                if (!had.containsKey(key)) had.put(key, to.pic(() -> open(p)));
                s.pic = had.get(key);
            }
            Object cut = get(m, "alphaCutoff");
            if ("MASK".equals(get(m, "alphaMode"))) s.hole = (int) Math.max(0, Math.min(255, (cut instanceof Double d ? d : 0.5) * 255));
            if ("BLEND".equals(get(m, "alphaMode"))) s.hole = 127;
            // colors are written down as light, not as what a screen shows
            float[] c = maybe(pbr, "baseColorFactor", 1, 1, 1, 1), fit = {1, 0, 0, 1, 0, 0};
            for (int k = 0; k < 3; k++) s.color[k] = (float) Math.pow(Math.max(0, Math.min(1, c[k])), 1 / 2.2);
            long set = get(t, "texCoord") == null ? 0 : Math.max(0, whole(get(t, "texCoord")));
            Object move = get(get(t, "extensions"), "KHR_texture_transform");
            if (move != null) {
                float[] o = maybe(move, "offset", 0, 0), k = maybe(move, "scale", 1, 1);
                double r = get(move, "rotation") instanceof Double d ? d : 0;
                float sin = (float) Math.sin(r), cos = (float) Math.cos(r);
                fit = new float[]{cos * k[0], sin * k[1], -sin * k[0], cos * k[1], o[0], o[1]};
                if (whole(get(move, "texCoord")) >= 0) set = whole(get(move, "texCoord"));
            }
            to.stuff.add(s);
            fits.add(new Object[]{"TEXCOORD_" + set, fit});
        }
    }

    // ---- the shape

    void mesh(long i, float[] m) throws Bad {
        // normals of something that got stretched need this one instead
        float[] side = new float[12], tp = new float[9], tn = new float[9], tt = new float[6];
        for (int k = 0; k < 3; k++) {
            int x = (k + 1) % 3 * 3, y = (k + 2) % 3 * 3;
            side[k * 3] = m[x + 1] * m[y + 2] - m[x + 2] * m[y + 1];
            side[k * 3 + 1] = m[x + 2] * m[y] - m[x] * m[y + 2];
            side[k * 3 + 2] = m[x] * m[y + 1] - m[x + 1] * m[y];
        }
        for (Object p : list(must(list(j, "meshes"), i), "primitives")) {
            if (++pieces > PIECES) throw new Bad(Model.BIG);
            to.check();
            long mode = num(p, "mode", 4);
            // lines and points
            if (mode < 4) continue;
            if (mode > 6) throw new Bad(Model.BROKEN);
            Object a = get(p, "attributes"), n = get(a, "NORMAL"), order = get(p, "indices");
            Numbers at = points(get(a, "POSITION")), look = n == null ? null : points(n), spot = null;
            long of = whole(get(p, "material"));
            if (of >= fits.size()) of = -1;
            float[] f = null;
            if (of >= 0) {
                Object t = get(a, (String) fits.get((int) of)[0]);
                f = (float[]) fits.get((int) of)[1];
                if (t != null) spot = new Numbers(whole(t), "VEC2", 2);
            }
            if (look != null && look.n != at.n || spot != null && spot.n != at.n) throw new Bad(Model.BROKEN);
            Numbers by = order == null ? null : new Numbers(whole(order), "SCALAR", 1);
            long all = by == null ? at.n : by.n;
            for (long k = 0; k < (mode == 4 ? all / 3 : all - 2); k++) {
                for (int c = 0; c < 3; c++) {
                    // a strip: every second one is the other way around
                    long v = mode == 4 ? k * 3 + c : mode == 6 ? c == 0 ? 0 : k + c : c == 2 ? k + 2 : c == 0 ? k + k % 2 : k + 1 - k % 2;
                    if (by != null) v = by.index(v);
                    if (v >= at.n) throw new Bad(Model.BROKEN);
                    place(m, at.real(v, 0), at.real(v, 1), at.real(v, 2), tp, c * 3);
                    if (look != null) turn(side, look.real(v, 0), look.real(v, 1), look.real(v, 2), tn, c * 3);
                    if (spot == null) continue;
                    float x = spot.spot(v, 0), y = spot.spot(v, 1);
                    tt[c * 2] = f[0] * x + f[1] * y + f[4];
                    tt[c * 2 + 1] = f[2] * x + f[3] * y + f[5];
                }
                to.put(tp, look == null ? null : tn, spot == null ? null : tt, (int) of);
            }
        }
    }

    private record Todo(long node, float[] up) {}

    void read() throws Bad {
        if (b.length < 20 || Model.whole(b, 0) != 0x46546c67 || Model.whole(b, 4) != 2 || Model.whole(b, 16) != 0x4e4f534a) throw new Bad(Model.BROKEN);
        long n = Model.whole(b, 12) & 0xffffffffL;
        if (20 + n > b.length) throw new Bad(Model.BROKEN);
        if (n > HEAD) throw new Bad(Model.BIG);
        int at = 20 + (int) n;
        if (b.length > at + 8 && Model.whole(b, at + 4) == 0x004e4942) {
            bin = at + 8;
            long stop = bin + (Model.whole(b, at) & 0xffffffffL);
            if (stop > b.length) throw new Bad(Model.BROKEN);
            end = (int) stop;
        }
        j = new Json(b, 20, at).read(64);
        // what it can't be read without. these only change colors
        for (Object e : list(j, "extensionsRequired")) {
            if (!(e instanceof String s && (s.startsWith("KHR_materials_") || s.startsWith("KHR_texture_") || s.equals("EXT_texture_webp")))) throw new Bad(Model.ODD);
        }
        stuff();
        List<?> nodes = list(j, "nodes");
        Object scene = of(list(j, "scenes"), num(j, "scene", 0));
        Set<Long> kids = new HashSet<>(), seen = new HashSet<>();
        Deque<Todo> todo = new ArrayDeque<>();
        float[] same = {1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0};
        if (scene != null) {
            for (Object k : list(scene, "nodes")) if (whole(k) >= 0) todo.push(new Todo(whole(k), same));
        } else {
            for (Object x : nodes) for (Object k : list(x, "children")) kids.add(whole(k));
            for (long i = 0; i < nodes.size(); i++) if (!kids.contains(i)) todo.push(new Todo(i, same));
        }
        while (!todo.isEmpty()) {
            Todo t = todo.pop();
            // everything's only allowed to be in one place, so this also can't go in circles
            if (!seen.add(t.node)) throw new Bad(Model.BROKEN);
            Object x = must(nodes, t.node);
            float[] own = matrix(x), m = new float[12];
            for (int k = 0; k < 9; k += 3) turn(t.up, own[k], own[k + 1], own[k + 2], m, k);
            place(t.up, own[9], own[10], own[11], m, 9);
            if (get(x, "mesh") != null) mesh(whole(get(x, "mesh")), m);
            for (Object k : list(x, "children")) if (whole(k) >= 0) todo.push(new Todo(whole(k), m));
        }
    }
}
