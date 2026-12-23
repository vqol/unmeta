package io.github.vqol.unmeta;

import io.github.vqol.unmeta.Draw.Cam;
import io.github.vqol.unmeta.Model.*;
import java.awt.image.BufferedImage;
import java.io.*;
import java.nio.*;
import java.nio.charset.StandardCharsets;
import java.util.*;
import java.util.function.*;
import javax.imageio.ImageIO;

/** the same made-up files as in desktop/src/model.rs, and what only the phone does. started by android/test.sh */
class ModelTest {
    static final String SQUARE = "# hi\nv -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nvn 0 0 1\nf 1//1 2//1 3//1 4//1\n";
    static final Function<String, byte[]> NONE = n -> null;
    static final int BLACK = 0xff000000;
    static int done;

    static void same(Object a, Object b, String what) {
        done++;
        if (!Objects.deepEquals(a, b)) throw new AssertionError(what + ": got " + show(a) + ", wanted " + show(b));
    }

    static void yes(boolean ok, String what) { same(ok, true, what); }

    static String show(Object o) { return o instanceof float[] f ? Arrays.toString(f) : o instanceof Object[] x ? Arrays.deepToString(x) : "" + o; }

    static byte[] bytes(String s) { return s.getBytes(StandardCharsets.UTF_8); }

    static Pic open(byte[] b, int most) {
        try {
            BufferedImage i = ImageIO.read(new ByteArrayInputStream(b));
            if (i == null || (long) i.getWidth() * i.getHeight() > most) return null;
            return new Pic(i.getWidth(), i.getHeight(), i.getRGB(0, 0, i.getWidth(), i.getHeight(), null, 0, i.getWidth()));
        } catch (IOException | RuntimeException e) { return null; }
    }

    static Model read(String name, byte[] b, Function<String, byte[]> beside) throws Bad { return Model.read(name, b, beside, ModelTest::open, () -> false); }

    static Model read(String name, byte[] b) throws Bad { return read(name, b, NONE); }

    static String why(String name, byte[] b) {
        try { read(name, b); } catch (Bad e) { return e.getMessage(); }
        return "nothing";
    }

    static byte[] numbers(Object... all) {
        ByteBuffer o = ByteBuffer.allocate(all.length * 4).order(ByteOrder.LITTLE_ENDIAN);
        for (Object x : all) if (x instanceof Float f) o.putFloat(f); else if (x instanceof Short s) o.putShort(s); else o.putInt((Integer) x);
        return Arrays.copyOf(o.array(), o.position());
    }

    static byte[] join(byte[]... all) {
        ByteArrayOutputStream o = new ByteArrayOutputStream();
        for (byte[] b : all) o.writeBytes(b);
        return o.toByteArray();
    }

    static byte[] glb(String json, byte[] bin) {
        byte[] j = bytes(json + " ".repeat((4 - bytes(json).length % 4) % 4));
        return join(bytes("glTF"), numbers(2, 28 + j.length + bin.length, j.length), bytes("JSON"), j, numbers(bin.length), bytes("BIN\0"), bin);
    }

    static final byte[] ORDER = numbers((short) 0, (short) 1, (short) 2, (short) 0, (short) 2, (short) 3);
    static final byte[] CORNERS = numbers(-1f, -1f, 0f, 1f, -1f, 0f, 1f, 1f, 0f, -1f, 1f, 0f);

    /** the square, half as big, in a node in a node */
    static byte[] squareGlb() {
        return glb("""
            {"asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0]}],"nodes":[{"translation":[5,0,0],"children":[1]},{"mesh":0,"scale":[0.5,0.5,0.5],"name":"a \\" b"}],
            "meshes":[{"primitives":[{"attributes":{"POSITION":1},"indices":0}]}],"accessors":[{"bufferView":0,"componentType":5123,"count":6,"type":"SCALAR"},{"bufferView":1,"componentType":5126,"count":4,"type":"VEC3"}],
            "bufferViews":[{"buffer":0,"byteLength":12},{"buffer":0,"byteOffset":12,"byteLength":48}],"buffers":[{"byteLength":60}]}""", join(ORDER, CORNERS));
    }

    /** corners of the square's two triangles */
    static final float[][] TWO = {{-1, -1, 0, 1, -1, 0, 1, 1, 0}, {-1, -1, 0, 1, 1, 0, -1, 1, 0}};

    static byte[] squareStl() {
        byte[] b = join(Arrays.copyOf(bytes("solid but not text"), 80), numbers(2));
        for (float[] t : TWO) {
            b = join(b, new byte[12]);
            // z is up in there
            for (int i = 0; i < 9; i += 3) b = join(b, numbers(t[i], -t[i + 2], t[i + 1]));
            b = join(b, new byte[2]);
        }
        return b;
    }

    /** it gets moved to the middle and made to fit, so all of them end up the same */
    static void square(Model m, String what) {
        same(m.count, 2, what);
        float k = (float) Math.sqrt(.5);
        float[] want = new float[18], look = new float[18];
        for (int i = 0; i < 18; i++) {
            want[i] = TWO[i / 9][i % 9] * k + 0f;
            look[i] = i % 3 == 2 ? 1 : 0;
            m.p[i] += 0f;   // -0 is also 0
            m.look[i] += 0f;
        }
        same(Arrays.copyOf(m.p, 18), want, what);
        same(Arrays.copyOf(m.look, 18), look, what + " normals");
    }

    static void readsAllKinds() throws Bad {
        square(read("a/b.OBJ", bytes(SQUARE)), "obj");
        square(read("a.obj", bytes("v -1 -1 0 1\nv 1 -1 0\r\nv 1 1 0\nv -1 1 0\nf -4/7 -3/7 -2/7 -1/7 # x\n")), "obj from the end");
        square(read("a.obj", bytes("v -1 -1 0\nv +1 -1e0 0\nv 1 1. .0\nv -1 1 0\nvn nan nan nan\nf 1/x/1 2/x/1 3/x/1 4//1\n")), "obj with a bad picture and normals");
        square(read("a.stl", squareStl()), "stl");
        StringBuilder s = new StringBuilder("solid x\n");
        for (float[] t : TWO) {
            s.append("facet normal 0 0 0\nouter loop\n");
            for (int i = 0; i < 9; i += 3) s.append("  vertex " + t[i] + " " + -t[i + 2] + " " + t[i + 1] + "\n");
            s.append("endloop\nendfacet\n");
        }
        square(read("a.stl", bytes(s + "endsolid x\n")), "stl text");
        square(read("a.glb", squareGlb()), "glb");
        yes(Model.is("a.OBJ") && Model.is("x.glb") && !Model.is("a.txt") && !Model.is("obj/a"), "names");
    }

    static void quarterTurn() throws Bad {
        byte[] j = bytes("{\"rotation\":[0,0,0.70710678,0.70710678],\"translation\":[1,2,3]}");
        float[] p = new float[3], want = {1, 3, 3};
        Glb.place(Glb.matrix(new Glb.Json(j, 0, j.length).read(9)), 1, 0, 0, p, 0);
        for (int i = 0; i < 3; i++) yes(Math.abs(p[i] - want[i]) < 1e-5, "quarter turn " + show(p));
    }

    static void brokenOnesSaySo() {
        for (String b : List.of("v 1 2\n", "f 1 2 3\n", "v 0 0 0\nf 1 1 0\n", "v 0 0 nan\nf 1 1 1\n", "v 0 0 0\nf 1//1 1//1 1//1\n", "v 0 0 0\nf -9223372036854775808 1 1\n",
            "v 0 0 0\nf 99999999999999999999999 1 1\n", "v 0 0 1f\nf 1 1 1\n", "v 0 0 0x1p3\nf 1 1 1\n", "v 0 0 1e99\nf 1 1 1\n", "v 0 0 " + "1".repeat(1 << 20) + "\nf 1 1 1\n")) {
            same(why("a.obj", bytes(b)), Model.BROKEN, b.length() > 99 ? "long number" : b);
        }
        same(why("a.obj", bytes("v 0 0 0\n")), "there are no surfaces in it", "nothing in it");
        for (String n : List.of("a.obj", "a.stl", "a.glb")) yes(!why(n, new byte[0]).equals("nothing"), "empty " + n);
        same(why("a.obj", bytes("v 0 0 0\nf" + " 1".repeat(Model.MOST + 3))), "it has over 500 thousand triangles, that's too many for a phone", "too many");
        // goes in circles, or is in two places
        same(why("a.glb", bytes2(squareGlb(), "\"mesh\":0,", "\"children\":[0],")), Model.BROKEN, "circle");
        same(why("a.glb", glb("{\"nodes\":[{\"children\":[1]},{\"children\":[1]}],\"scenes\":[{\"nodes\":[0]}]}", new byte[0])), Model.BROKEN, "circle 2");
        same(why("a.glb", glb("[".repeat(1 << 20), new byte[0])), Model.BROKEN, "deep json");
        same(why("a.glb", glb("[" + "1,".repeat(600_000) + "1]", new byte[0])), Model.BIG, "a lot of json");
        same(why("a.glb", bytes2(squareGlb(), "\"asset\":{\"version\":\"2.0\"}", "\"extensionsRequired\":[\"KHR_draco_mesh_compression\"]")), Model.ODD, "draco");
    }

    /** the json can get longer or shorter */
    static byte[] bytes2(byte[] glb, String from, String to) {
        int n = Model.whole(glb, 12);
        String j = new String(glb, 20, n, StandardCharsets.UTF_8);
        yes(j.contains(from), "test");
        return glb(j.replace(from, to), Arrays.copyOfRange(glb, 28 + n, glb.length));
    }

    /** small files that ask for a lot of work. none may take long */
    static void smallButALotOfWork() throws Bad {
        long t = System.nanoTime();
        // very many pieces that all use the same big list, but none has a triangle
        String many = String.join(",", Collections.nCopies(90_000, "{\"attributes\":{\"POSITION\":1},\"indices\":0}"));
        String j = "{\"nodes\":[{\"mesh\":0},{\"mesh\":0}],\"meshes\":[{\"primitives\":[" + many + "]}],\"accessors\":[{\"bufferView\":0,\"componentType\":5123,\"count\":2,\"type\":\"SCALAR\"},"
            + "{\"bufferView\":1,\"componentType\":5126,\"count\":1000000,\"type\":\"VEC3\"}],\"bufferViews\":[{\"byteLength\":12},{\"byteLength\":12000000}]}";
        String w = why("a.glb", glb(j, new byte[12_000_000]));
        yes(w.equals(Model.BIG), "many pieces: " + w);
        // options without an end, and a lot of pictures
        String mtl = "newmtl a\nmap_Kd " + "- ".repeat(500_000) + "\n";
        for (int i = 0; i < 200; i++) mtl += "map_Kd " + i + ".png\n";
        String m = mtl;
        int[] asked = {0};
        Model x = read("a.obj", bytes("mtllib a\n" + SQUARE), n -> n.equals("a") ? bytes(m) : asked[0]++ < 1000 ? four() : null);
        yes(asked[0] <= Model.TRIES && x.pics.size() <= Model.TRIES && x.missing > 100, "tries");
        yes((System.nanoTime() - t) / 1e9 < 20, "took too long");
        // stops when it's told to
        boolean[] on = {false};
        try {
            Model.read("a.obj", bytes(SQUARE.repeat(5000)), NONE, ModelTest::open, () -> { boolean was = on[0]; on[0] = true; return was; });
            yes(false, "didn't stop");
        } catch (Bad e) { same(e.getMessage(), "stopped", "stop"); }
    }

    /**
     * red green
     * blue white, and that last one's see-through
     */
    static byte[] four() {
        int[] c = {0xffff0000, 0xff00ff00, 0xff0000ff, 0x00ffffff};
        BufferedImage i = new BufferedImage(16, 16, BufferedImage.TYPE_INT_ARGB);
        for (int k = 0; k < 256; k++) i.setRGB(k % 16, k / 16, c[k / 16 / 8 * 2 + k % 16 / 8]);
        ByteArrayOutputStream o = new ByteArrayOutputStream();
        try { ImageIO.write(i, "png", o); } catch (IOException e) { throw new UncheckedIOException(e); }
        return o.toByteArray();
    }

    static final Cam FRONT = new Cam(0, 0, 1, 0, 0);

    static Draw paint(Model m, Cam c, int w, int h, boolean fine, int plain) {
        Draw d = new Draw();
        yes(d.paint(m, c, w, h, fine, plain, () -> false), "painted");
        return d;
    }

    /** what's in the four corners from the front: up left, up right, down left, down right */
    static String corners(Model m) {
        Draw d = paint(m, FRONT, 40, 40, true, BLACK);
        StringJoiner s = new StringJoiner(" ");
        for (int[] at : new int[][]{{12, 12}, {27, 12}, {12, 27}, {27, 27}}) {
            int p = d.px[at[1] * 40 + at[0]];
            int k = ((p >> 16 & 255) > 150 ? 4 : 0) + ((p >> 8 & 255) > 150 ? 2 : 0) + ((p & 255) > 150 ? 1 : 0);
            s.add(p == 0 ? "nothing" : k == 4 ? "red" : k == 2 ? "green" : k == 1 ? "blue" : k == 7 ? "white" : "dark");
        }
        return s.toString();
    }

    static final String SPOTS = "mtllib my things.mtl\nv -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nusemtl the wall\nf 1/1 2/2 3/3 4/4\n";

    static Model withMtl(String mtl, String obj) throws Bad {
        return read("m/a.obj", bytes(obj), n -> n.equals("my things.mtl") ? bytes(mtl) : n.equals("../p/b c.png") || n.equals("a.png") ? four() : null);
    }

    static void picturesOnAnObj() throws Bad {
        String all = "red green blue white";
        same(corners(withMtl("newmtl x\nKd 1 0 0\nnewmtl the wall\nKd 0 0 0\nmap_Kd ../p/b c.png\n", SPOTS)), all, "obj picture");
        // moved by half a picture, and options nobody needs
        same(corners(withMtl("newmtl the wall\r\nmap_Kd -clamp off -bm 1 -mm 0 1 -o 0.5 0 ../p/b c.png\r\n", SPOTS)), "green red white blue", "moved");
        // twice as many of them, so every corner has all four
        Model m = withMtl("newmtl the wall\nmap_Kd -s 2 2 2 ../p/b c.png\n", SPOTS);
        same(Arrays.copyOf(m.spot, 6), new float[]{0, 1, 2, 1, 2, -1}, "twice");
        same(corners(withMtl("newmtl the wall\nKd 0 1 0\n", SPOTS)), "green green green green", "only a color");
        // one that isn't there: no color for it, and it says so
        m = withMtl("newmtl the wall\nmap_Kd nope.png\n", SPOTS);
        same(m.about(), "2 triangles, 1 picture missing", "missing");
        same(withMtl("", SPOTS.replace("my things", "other")).missing, 1, "no mtl");
        // says nothing at all, but there's one with the same name
        m = withMtl("", SPOTS.replace("mtllib", "#"));
        same(corners(m), all, "same name");
        same(m.about(), "2 triangles, the picture's just the one with the same name", "same name");
        yes(!withMtl("", SQUARE).guess, "no spots, no guess");
        same(withMtl("newmtl the wall\nmap_Kd a.png", SPOTS).about(), "2 triangles, 1 picture", "about");
    }

    static byte[] glbWith(String material, float... uv) {
        byte[] p = four(), spots = {};
        for (float x : uv) spots = join(spots, numbers(x));
        return glb("""
            {"nodes":[{"mesh":0}],"materials":[{"name":"no"},{MATERIAL}],"textures":[{"source":0}],"images":[{"bufferView":3,"mimeType":"image/png"}],
            "meshes":[{"primitives":[{"attributes":{"POSITION":1,"TEXCOORD_0":2},"indices":0,"material":1}]}],"accessors":[{"bufferView":0,"componentType":5123,"count":6,"type":"SCALAR"},
            {"bufferView":1,"componentType":5126,"count":4,"type":"VEC3"},{"bufferView":2,"componentType":5126,"count":4,"type":"VEC2"}],
            "bufferViews":[{"byteLength":12},{"byteOffset":12,"byteLength":48},{"byteOffset":60,"byteLength":32},{"byteOffset":92,"byteLength":SIZE}]}""".replace("MATERIAL", material).replace("SIZE", "" + p.length),
            join(ORDER, CORNERS, spots, p, new byte[(4 - p.length % 4) % 4]));
    }

    static Model inGlb(String material) throws Bad { return read("a.glb", glbWith(material, 0, 1, 1, 1, 1, 0, 0, 0)); }

    static void picturesInAGlb() throws Bad {
        same(corners(inGlb("\"pbrMetallicRoughness\":{\"baseColorTexture\":{\"index\":0}}")), "red green blue white", "glb picture");
        // only red gets through, and the see-through part is a hole
        same(corners(inGlb("\"alphaMode\":\"MASK\",\"alphaCutoff\":0.3,\"pbrMetallicRoughness\":{\"baseColorTexture\":{\"index\":0},\"baseColorFactor\":[1,0,0,1]}")), "red dark dark nothing", "hole");
        same(corners(inGlb("\"pbrMetallicRoughness\":{\"baseColorTexture\":{\"index\":0,\"extensions\":{\"KHR_texture_transform\":{\"offset\":[0.5,0]}}}}")), "green red white blue", "moved");
        same(corners(inGlb("\"pbrMetallicRoughness\":{\"baseColorFactor\":[0,0,1,1]}")), "blue blue blue blue", "only a color");
        same(inGlb("\"pbrMetallicRoughness\":{\"baseColorTexture\":{\"index\":7}}").about(), "2 triangles, 1 picture missing", "missing");
    }

    /** change, cut and mix up good files. none of it may crash or hang */
    static void brokenInEveryWay(int times) {
        Random r = new Random(1);
        Map<String, byte[]> good = new LinkedHashMap<>();
        good.put("a.obj", bytes(SQUARE));
        good.put("b/a.obj", bytes(SPOTS));
        good.put("a.stl", squareStl());
        good.put("a.glb", squareGlb());
        good.put("b/a.glb", glbWith("\"pbrMetallicRoughness\":{\"baseColorTexture\":{\"index\":0}}", new float[8]));
        byte[] mtl = bytes("newmtl the wall\nKd 1 0 0\nmap_Kd -s 2 2 2 -o 1 ../p/b c.png\n");
        Draw d = new Draw();
        int fine = 0, bad = 0;
        for (Map.Entry<String, byte[]> g : good.entrySet()) {
            for (int i = 0; i < g.getValue().length + times; i++) {
                boolean cut = i < g.getValue().length;
                byte[] b = cut ? Arrays.copyOf(g.getValue(), i) : g.getValue().clone(), t = mtl.clone();
                if (!cut) for (int k = r.nextInt(4); k >= 0; k--) {
                    b[r.nextInt(b.length)] = r.nextBoolean() ? (byte) r.nextInt(256) : (byte) "0123456789-/ e.".charAt(r.nextInt(15));
                    t[r.nextInt(t.length)] = (byte) r.nextInt(256);
                }
                try {
                    Model m = read(g.getKey(), b, n -> n.endsWith("l") ? t : n.endsWith("png") ? four() : null);
                    for (int k = 0; k < m.count * 9; k++) if (!(Math.abs(m.p[k]) < 1.001)) throw new AssertionError("too far away: " + new String(b, StandardCharsets.ISO_8859_1));
                    d.paint(m, new Cam(r.nextInt(7), 1, 1 + r.nextInt(40), r.nextInt(40) - 20, .5f), 16, 9, r.nextBoolean(), -1, () -> false);
                    fine++;
                } catch (Bad e) { bad++; }
            }
        }
        yes(fine > 1000 && bad > 1000, "fine " + fine + ", broken " + bad);
    }

    static Model model(int count, float[] p, float[] look) {
        Model m = new Model(NONE, ModelTest::open, () -> false);
        m.count = count;
        m.p = p;
        m.look = look;
        m.of = new int[count];
        Arrays.fill(m.of, -1);
        return m;
    }

    static void drawsWhatIsInFront() throws Bad {
        Model m = read("a.obj", bytes(SQUARE));
        Draw d = paint(m, FRONT, 40, 20, false, -1);
        yes(d.w == 40 && d.h == 20, "size");
        // in the middle, nothing around it, no hole where the two triangles meet
        for (int i = 6; i < 14; i++) yes(d.px[i * 40 + i + 10] != 0 && d.px[i * 40 + 29 - i] != 0, "hole " + i);
        yes(d.px[10 * 40] == 0 && d.px[10 * 40 + 39] == 0 && d.px[20] == 0 && d.px[19 * 40 + 20] == 0, "around it");
        // one that's lit from the front and one behind it that looks away from the light: only the front one's there, whatever the order
        String front = "vn 0 0 1\nvn 1 0 0.01\nv -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nv -1 -1 -1\nv 1 -1 -1\nv 1 1 -1\nv -1 1 -1\n", a = "f 1//1 2//1 3//1 4//1\n", b = "f 5//2 6//2 7//2 8//2\n";
        int one = paint(read("a.obj", bytes(front + a + b)), FRONT, 20, 20, false, -1).px[210], two = paint(read("a.obj", bytes(front + b + a)), FRONT, 20, 20, false, -1).px[210];
        same(one, two, "order");
        yes((one >> 16 & 255) > 200, "lit");
        d = paint(m, FRONT, 20, 20, true, 0xffff0000);
        int mid = d.px[210];
        yes(d.w == 20 && d.h == 20 && (mid >> 16 & 255) > 200 && (mid >> 8 & 255) < 20 && d.px[0] == 0, "red");
        yes(!new Draw().paint(m, FRONT, 20, 20, false, -1, () -> true), "stops");
    }

    /** so many big ones that it'd take minutes: gets smaller instead */
    static void neverTakesForever() throws Bad {
        Model one = read("a.obj", bytes(SQUARE));
        float[] p = new float[Model.MOST * 9], look = new float[p.length];
        for (int i = 0; i < p.length; i++) { p[i] = one.p[i % 18]; look[i] = one.look[i % 18]; }
        long t = System.nanoTime();
        Draw d = paint(model(Model.MOST, p, look), new Cam(.6f, .4f, 40, 0, 0), 1080, 1800, true, -1);
        yes(d.w < 40 && d.h < 40, d.w + " " + d.h);
        yes((System.nanoTime() - t) / 1e9 < 20, "took too long");
    }

    static void fingers() {
        Cam c = Cam.START.pinch(.5f, .2f, .5f, .2f, 2);
        // what was under them is still there: (spot - moved) / zoom didn't change
        yes(Math.abs((.5f - c.x()) / c.zoom() - .5f) < 1e-6 && Math.abs((.2f - c.y()) / c.zoom() - .2f) < 1e-6, "pinch " + c);
        c = Cam.START.pinch(0, 0, .25f, -.5f, 1);
        same(c, new Cam(.6f, .4f, 1, .25f, -.5f), "moved with two fingers");
        same(Cam.START.pinch(0, 0, 0, 0, 1e9f).zoom(), 40f, "most");
        same(Cam.START.pinch(0, 0, 0, 0, 0).zoom(), .2f, "least");
        same(Cam.START.turn(0, 99).pitch(), 1.57f, "not over the top");
        Cam odd = Cam.START.pinch(Float.NaN, 0, 0, 0, Float.NaN).turn(0, Float.NaN);
        yes(Model.finite(odd.zoom()) && Model.finite(odd.x()) && Model.finite(odd.pitch()), "odd numbers " + odd);
    }

    static void filesThatBelongToAnotherOne() {
        List<String> all = List.of("u/models/a.obj", "u/models/a.mtl", "u/pictures/b c.png", "u/pictures/x.png", "v/x.png");
        String[] ask = {"a.mtl", "../pictures/b c.png", "../pictures/x.png", "..\\pictures\\x.png", "C:\\art\\B C.PNG", "/art/x.png", "x.png", "../../../../etc/passwd", "", "..", "/", "\\"};
        String[] got = Arrays.stream(ask).map(s -> Model.beside(all, "u/models/a.obj", s)).toArray(String[]::new);
        same(got, new String[]{all.get(1), all.get(2), all.get(3), all.get(3), all.get(2), null, null, null, null, null, null, null}, "beside");
        same(Model.beside(List.of("a.obj", "a.png"), "a.obj", "a.png"), "a.png", "next to it at the top");
    }

    public static void main(String[] args) throws Exception {
        readsAllKinds();
        quarterTurn();
        brokenOnesSaySo();
        smallButALotOfWork();
        picturesOnAnObj();
        picturesInAGlb();
        brokenInEveryWay(args.length > 0 ? Integer.parseInt(args[0]) : 20_000);
        drawsWhatIsInFront();
        neverTakesForever();
        fingers();
        filesThatBelongToAnotherOne();
        System.out.println("ok, " + done + " checks");
    }
}
