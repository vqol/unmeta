package io.github.vqol.unmeta;

import java.util.Arrays;
import java.util.function.BooleanSupplier;

/**
 * draws a Model without the graphics card, like the desktop app does. looks the same on every phone, no driver to crash, and it can be tried without a phone.
 * keeps its memory for the next picture, so it's one per view and only for one thread
 */
class Draw {
    /** how many pixels all triangles of one picture may touch. more = a smaller picture, never a slower one */
    static final double WORK = 24e6;
    /** how far away the camera is. the model always fits in a ball of 1, so nothing's ever behind the camera */
    static final float AWAY = 4;

    /** from where it's seen. x and y = how far it got pushed aside, 1 = half of the picture */
    record Cam(float yaw, float pitch, float zoom, float x, float y) {
        static final Cam START = new Cam(.6f, .4f, 1, 0, 0);

        static float in(float v, float lo, float hi) { return v >= lo ? Math.min(v, hi) : lo; }

        /** a finger that goes over half of the picture is 1 */
        Cam turn(float dx, float dy) { return new Cam((yaw + dx * 1.6f) % (float) (Math.PI * 2), in(pitch + dy * 1.6f, -1.57f, 1.57f), zoom, x, y); }

        /** what was between the fingers stays there: they were at a, b, now they're at c, d and by times as far apart */
        Cam pinch(float a, float b, float c, float d, float by) {
            float to = in(zoom * by, .2f, 40), k = to / zoom;
            return new Cam(yaw, pitch, to, in(c - (a - x) * k, -40, 40), in(d - (b - y) * k, -40, 40));
        }
    }

    /** what came out, w * h of them. can be smaller than asked for. see-through where nothing is */
    int[] px = new int[0];
    int w, h;

    private int[] out = new int[0], small = new int[0];
    private float[] near = new float[0], dots = new float[0];
    private final float[] q = new float[9], lit = new float[3], spot = new float[6];
    private final float[] texel = new float[4];

    /** plain = the color of what doesn't say any, fine = smooth edges. false = got told to stop, there's no picture */
    boolean paint(Model m, Cam cam, int w, int h, boolean fine, int plain, BooleanSupplier stop) {
        int k = fine ? 2 : 1;
        if (!draw(m, cam, w * k, h * k, plain, stop)) return false;
        px = out;
        // one pixel can't be cut in two
        if (k == 1 || this.w < 2 || this.h < 2) return true;
        int row = this.w;
        this.w /= 2;
        this.h /= 2;
        if (small.length < this.w * this.h) small = new int[this.w * this.h];
        for (int i = 0; i < this.w * this.h; i++) {
            int at = i / this.w * 2 * row + i % this.w * 2, n = 0, r = 0, g = 0, b = 0;
            for (int j = 0; j < 4; j++) {
                int c = out[at + j / 2 * row + j % 2];
                if (c == 0) continue;
                n++;
                r += c >> 16 & 255;
                g += c >> 8 & 255;
                b += c & 255;
            }
            small[i] = n == 0 ? 0 : 255 * n / 4 << 24 | r / n << 16 | g / n << 8 | b / n;
        }
        px = small;
        return true;
    }

    private static float min(float a, float b, float c) { return Math.min(a, Math.min(b, c)); }

    private static float max(float a, float b, float c) { return Math.max(a, Math.max(b, c)); }

    private boolean draw(Model m, Cam cam, int w, int h, int plain, BooleanSupplier stop) {
        float sy = (float) Math.sin(cam.yaw), cy = (float) Math.cos(cam.yaw), sp = (float) Math.sin(cam.pitch), cp = (float) Math.cos(cam.pitch);
        float size = cam.zoom * (float) Math.sqrt(AWAY * AWAY - 1) * .92f;
        if (dots.length < m.count * 9) dots = new float[m.count * 9];
        float r = Math.min(w, h) / 2f, hw = w / 2f, hh = h / 2f;
        double work = 0;
        for (int i = 0; i < m.count * 9; i += 9) {
            if (i % 9216 == 0 && stop.getAsBoolean()) return false;
            // on a picture that's 2 high, nearer = bigger last number
            for (int k = i; k < i + 9; k += 3) {
                float x = m.p[k] * cy + m.p[k + 2] * sy, z = m.p[k + 2] * cy - m.p[k] * sy, y = m.p[k + 1];
                float by = 1 / (AWAY - (y * sp + z * cp));
                dots[k] = x * size * by + cam.x;
                dots[k + 1] = (z * sp - y * cp) * size * by + cam.y;
                dots[k + 2] = by;
            }
            float dx = Math.min(max(dots[i], dots[i + 3], dots[i + 6]), hw / r) - Math.max(min(dots[i], dots[i + 3], dots[i + 6]), -hw / r);
            float dy = Math.min(max(dots[i + 1], dots[i + 4], dots[i + 7]), hh / r) - Math.max(min(dots[i + 1], dots[i + 4], dots[i + 7]), -hh / r);
            if (dx >= 0 && dy >= 0) work += (dx * r + 1.0) * (dy * r + 1.0);
        }
        double less = Math.min(1, Math.sqrt(WORK / Math.max(work, 1)));
        this.w = w = Math.max(1, (int) (w * less));
        this.h = h = Math.max(1, (int) (h * less));
        r = Math.min(w, h) / 2f;
        hw = w / 2f;
        hh = h / 2f;
        if (out.length < w * h) { out = new int[w * h]; near = new float[w * h]; }
        Arrays.fill(out, 0, w * h, 0);
        Arrays.fill(near, 0, w * h, 0);
        float[] base = {plain >> 16 & 255, plain >> 8 & 255, plain & 255};
        for (int i = 0; i < m.count; i++) {
            if (i % 64 == 0 && stop.getAsBoolean()) return false;
            int d = i * 9;
            float x0 = Math.max(min(dots[d], dots[d + 3], dots[d + 6]), -hw / r), x1 = Math.min(max(dots[d], dots[d + 3], dots[d + 6]), hw / r);
            float y0 = Math.max(min(dots[d + 1], dots[d + 4], dots[d + 7]), -hh / r), y1 = Math.min(max(dots[d + 1], dots[d + 4], dots[d + 7]), hh / r);
            if (!(x1 >= x0 && y1 >= y0)) continue;
            for (int k = 0; k < 9; k += 3) {
                q[k] = dots[d + k] * r + hw;
                q[k + 1] = dots[d + k + 1] * r + hh;
                q[k + 2] = dots[d + k + 2];
            }
            float area = (q[3] - q[0]) * (q[7] - q[1]) - (q[4] - q[1]) * (q[6] - q[0]);
            if (area == 0 || !Model.finite(area)) continue;
            // the light comes from the left, above the camera. both sides of a surface get it
            for (int k = 0; k < 3; k++) {
                float nx = m.look[d + k * 3], ny = m.look[d + k * 3 + 1], nz = m.look[d + k * 3 + 2];
                float x = nx * cy + nz * sy, z = nz * cy - nx * sy, y = ny * cp - z * sp;
                z = ny * sp + z * cp;
                lit[k] = .25f + .75f * Math.max(0, (x * -.35f + y * .5f + z * .79f) * (z < 0 ? -1 : 1));
            }
            Model.Stuff s = m.of[i] >= 0 && m.of[i] < m.stuff.size() ? m.stuff.get(m.of[i]) : null;
            float cr = s == null ? base[0] : s.color[0] * 255, cg = s == null ? base[1] : s.color[1] * 255, cb = s == null ? base[2] : s.color[2] * 255;
            int[] pic = null;
            int pw = 0, ph = 0;
            if (s != null && s.pic != null) {
                // how many of the picture's pixels go into one on the screen. every level has a quarter of them
                float dots = 0;
                if (m.spot != null) {
                    float[] t = m.spot;
                    int k = i * 6;
                    dots = Math.abs((t[k + 2] - t[k]) * (t[k + 5] - t[k + 1]) - (t[k + 3] - t[k + 1]) * (t[k + 4] - t[k])) * s.pic.px.get(0).length;
                    // over z they change in a straight line, that's what makes it look right on something that goes away from you
                    for (int c = 0; c < 6; c++) spot[c] = t[k + c] * q[c / 2 * 3 + 2];
                } else Arrays.fill(spot, 0);
                int level = (int) Math.min(s.pic.px.size() - 1, Math.round(Math.log(Math.max(1, dots / Math.abs(area))) / Math.log(4)));
                pic = s.pic.px.get(level);
                pw = s.pic.size.get(level)[0];
                ph = s.pic.size.get(level)[1];
            }
            int from = (int) (x0 * r + hw), to = Math.min((int) (x1 * r + hw), w - 1), last = Math.min((int) (y1 * r + hh), h - 1);
            // how much of each corner is in a pixel only depends on x and y in a straight line
            float ax = -(q[7] - q[4]) / area, ay = (q[6] - q[3]) / area, bx = -(q[1] - q[7]) / area, by = (q[0] - q[6]) / area;
            for (int y = (int) (y0 * r + hh); y <= last; y++) {
                float py = y + .5f, ra = ay * (py - q[4]), rb = by * (py - q[7]);
                for (int x = from; x <= to; x++) {
                    float a = ra + ax * (x + .5f - q[3]), b = rb + bx * (x + .5f - q[6]), c = 1 - a - b;
                    if (a < 0 || b < 0 || c < 0) continue;
                    float z = a * q[2] + b * q[5] + c * q[8];
                    if (!(z > near[y * w + x])) continue;
                    float red = cr, green = cg, blue = cb;
                    if (pic != null) {
                        look(pic, pw, ph, (a * spot[0] + b * spot[2] + c * spot[4]) / z, (a * spot[1] + b * spot[3] + c * spot[5]) / z);
                        if (texel[3] < s.hole) continue;
                        red *= texel[0] / 255;
                        green *= texel[1] / 255;
                        blue *= texel[2] / 255;
                    }
                    near[y * w + x] = z;
                    float v = Math.max(0, Math.min(1, a * lit[0] + b * lit[1] + c * lit[2])), n = 1 - v;
                    out[y * w + x] = 0xff000000 | (int) (red * v + 16 * n) << 16 | (int) (green * v + 20 * n) << 8 | (int) (blue * v + 32 * n);
                }
            }
        }
        return true;
    }

    /** the color there, between the 4 nearest ones. past the edge it starts over */
    private void look(int[] px, int w, int h, float u, float v) {
        float x = (u - (float) Math.floor(u)) * w - .5f, y = (v - (float) Math.floor(v)) * h - .5f;
        float ox = (float) Math.floor(x), oy = (float) Math.floor(y), fx = x - ox, fy = y - oy;
        int x0 = ((int) ox + w) % w, y0 = ((int) oy + h) % h, x1 = (x0 + 1) % w, y1 = (y0 + 1) % h;
        int a = px[y0 * w + x0], b = px[y0 * w + x1], c = px[y1 * w + x0], d = px[y1 * w + x1];
        for (int i = 0; i < 4; i++) {
            int s = i == 3 ? 24 : 16 - i * 8;
            texel[i] = ((a >>> s & 255) * (1 - fx) + (b >>> s & 255) * fx) * (1 - fy) + ((c >>> s & 255) * (1 - fx) + (d >>> s & 255) * fx) * fy;
        }
    }
}
