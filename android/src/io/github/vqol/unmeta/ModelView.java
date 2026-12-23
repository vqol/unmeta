package io.github.vqol.unmeta;

import android.content.Context;
import android.graphics.*;
import android.view.*;

/** a 3d model: one finger turns it, two make it bigger and move it, a double tap starts over. it's drawn on its own thread, so the app never waits for it */
class ModelView extends View {
    /** a picture has at most this many pixels, screens have more than anybody sees. with smooth edges it's 4 times as many while drawing */
    static final int MOST = 900_000;

    /** what to draw */
    private record Want(Draw.Cam cam, int w, int h, boolean moving) {}

    final Model model;
    final int plain;
    /** gets every new place to look from, so it's still there after turning the phone */
    final java.util.function.Consumer<Draw.Cam> moved;
    Draw.Cam cam;
    private Bitmap shown;
    private final Paint smooth = new Paint(Paint.FILTER_BITMAP_FLAG);
    private final RectF all = new RectF();
    private final GestureDetector taps;
    /** which fingers it was, where they were and how far apart */
    private int fingers;
    private float x, y, apart;
    private boolean moving;

    private final Object lock = new Object();
    // these are for both threads, only with the lock
    private Want want;
    private Thread drawing;

    ModelView(Context c, Model model, int plain, Draw.Cam cam, java.util.function.Consumer<Draw.Cam> moved) {
        super(c);
        this.model = model;
        this.plain = plain;
        this.cam = cam;
        this.moved = moved;
        taps = new GestureDetector(c, new GestureDetector.SimpleOnGestureListener() {
            @Override public boolean onDown(MotionEvent e) { return true; }
            @Override public boolean onDoubleTap(MotionEvent e) {
                look(Draw.Cam.START);
                return true;
            }
        });
        taps.setIsLongpressEnabled(false);
    }

    private void look(Draw.Cam to) {
        cam = to;
        moved.accept(to);
        ask();
    }

    private void ask() {
        if (getWidth() == 0 || getHeight() == 0) return;
        double less = Math.min(1, Math.sqrt(MOST / ((double) getWidth() * getHeight())));
        synchronized (lock) {
            want = new Want(cam, Math.max(1, (int) (getWidth() * less)), Math.max(1, (int) (getHeight() * less)), moving);
            lock.notifyAll();
        }
    }

    @Override protected void onSizeChanged(int w, int h, int oldW, int oldH) { ask(); }

    @Override public boolean onTouchEvent(MotionEvent e) {
        int what = e.getActionMasked(), left = what == MotionEvent.ACTION_POINTER_UP ? e.getActionIndex() : -1;
        // the first two that are still down
        int a = left == 0 ? 1 : 0, b = -1;
        for (int i = a + 1; i < e.getPointerCount() && b < 0; i++) if (i != left) b = i;
        float nx = e.getX(a), ny = e.getY(a), far = 0;
        int which = e.getPointerId(a) + 1;
        if (b >= 0) {
            far = (float) Math.hypot(e.getX(b) - nx, e.getY(b) - ny);
            nx = (nx + e.getX(b)) / 2;
            ny = (ny + e.getY(b)) / 2;
            which |= e.getPointerId(b) + 1 << 8;
        }
        if (what == MotionEvent.ACTION_UP || what == MotionEvent.ACTION_CANCEL) {
            moving = false;
            fingers = 0;
            ask();   // once more with smooth edges
        } else {
            // other fingers than before = don't jump over to them
            if (what == MotionEvent.ACTION_MOVE && which == fingers && (nx != x || ny != y || far != apart)) {
                float half = Math.max(1, Math.min(getWidth(), getHeight()) / 2f), mx = getWidth() / 2f, my = getHeight() / 2f;
                moving = true;
                look(b < 0 ? cam.turn((nx - x) / half, (ny - y) / half)
                    : cam.pinch((x - mx) / half, (y - my) / half, (nx - mx) / half, (ny - my) / half, Math.max(far, 1) / Math.max(apart, 1)));
            }
            fingers = which;
            x = nx;
            y = ny;
            apart = far;
        }
        taps.onTouchEvent(e);
        return true;
    }

    @Override protected void onDraw(Canvas c) {
        all.set(0, 0, getWidth(), getHeight());
        if (shown != null) c.drawBitmap(shown, null, all, smooth);
    }

    // ---- the thread

    @Override protected void onAttachedToWindow() {
        super.onAttachedToWindow();
        Thread t = new Thread(this::work, "model");
        t.setPriority(Thread.NORM_PRIORITY - 1);
        synchronized (lock) { drawing = t; }
        t.start();
        ask();
    }

    @Override protected void onDetachedFromWindow() {
        super.onDetachedFromWindow();
        synchronized (lock) {
            drawing = null;
            lock.notifyAll();
        }
    }

    private void work() {
        Thread me = Thread.currentThread();
        Draw d = new Draw();
        // how much smaller it is while moving, 1 = not at all. depends on how fast the phone is
        float coarse = .5f;
        boolean first = true;
        Want done = null;
        while (true) {
            Want w;
            synchronized (lock) {
                while (drawing == me && (want == null || want.equals(done))) {
                    try { lock.wait(); } catch (InterruptedException e) { return; }
                }
                if (drawing != me) return;
                w = want;
            }
            // the very first one is a quick one too
            boolean quick = w.moving || first;
            float less = quick ? coarse : 1;
            long start = System.nanoTime();
            Bitmap b;
            try {
                // a smooth one can take a moment, so that one stops when there's something newer. a quick one never does, or nothing would move
                boolean ok = d.paint(model, w.cam, Math.max(1, (int) (w.w * less)), Math.max(1, (int) (w.h * less)), !quick, plain, () -> {
                    synchronized (lock) { return drawing != me || !quick && !w.equals(want); }
                });
                if (!ok) continue;
                b = Bitmap.createBitmap(d.px, d.w, d.h, Bitmap.Config.ARGB_8888);
            } catch (OutOfMemoryError e) {
                // the rough one stays, that's better than no app
                done = w;
                first = false;
                continue;
            }
            if (quick) {
                float took = (System.nanoTime() - start) / 1e6f;
                // 60 pictures a second would be 16
                coarse = Math.max(.2f, Math.min(1, coarse * Math.max(.7f, Math.min(1.1f, (float) Math.sqrt(14 / Math.max(took, 1))))));
            }
            if (!first || w.moving) done = w;
            first = false;
            post(() -> {
                shown = b;
                invalidate();
            });
        }
    }
}
