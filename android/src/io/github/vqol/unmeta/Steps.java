package io.github.vqol.unmeta;

import android.animation.ValueAnimator;
import android.graphics.*;
import android.os.SystemClock;
import android.view.View;

/** progress as squares, one block for every step. they fill up as the step gets done, and the block it died in goes red */
class Steps extends View {
    static final int ROWS = 8;
    private static final int RED = 0xffd2452d;
    final Look look;
    final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG), words = new Paint(Paint.ANTI_ALIAS_FLAG);
    String[] names = {};
    /** from 0. names.length = all done */
    int step;
    float part, shown;
    boolean busy, failed;
    long last;

    Steps(Look c) {
        super(c);
        look = c;
        words.setTextAlign(Paint.Align.CENTER);
        words.setTextSize(13 * c.getResources().getDisplayMetrics().scaledDensity);
    }

    void show(String[] names, int step, float part, boolean busy, boolean failed) {
        if (names.length != this.names.length) requestLayout();
        if (step != this.step) shown = 0;
        this.names = names;
        this.step = step;
        this.part = part;
        this.busy = busy;
        this.failed = failed;
        if (step < names.length) setContentDescription("Step " + (step + 1) + " of " + names.length + ", " + names[step] + (failed ? ", failed" : ""));
        else setContentDescription("All steps done");
        invalidate();
    }

    /** squares across in one block */
    int cols() { return Math.max(3, Math.round(24f / Math.max(1, names.length))); }

    float gap() { return look.dp(9); }

    float cell(int w) { return (w - gap() * (names.length - 1)) / Math.max(1, cols() * names.length); }

    @Override protected void onMeasure(int w, int h) {
        int full = MeasureSpec.getSize(w);
        setMeasuredDimension(full, names.length == 0 ? 0 : Math.round(cell(full) * ROWS + words.getTextSize() * 1.9f));
    }

    @Override protected void onDraw(Canvas c) {
        float cell = cell(getWidth()), space = cell * .16f;
        int cols = cols(), all = cols * ROWS;
        boolean move = ValueAnimator.areAnimatorsEnabled();
        long now = SystemClock.uptimeMillis();
        shown = move && part > shown ? Math.min(part, shown + (last == 0 ? 0 : Math.min(now - last, 60) / 500f)) : part;
        last = now;
        for (int b = 0; b < names.length; b++) {
            float left = b * (cols * cell + gap());
            boolean here = b == step;
            float full = b < step ? all : here ? shown * all : 0;
            for (int i = 0; i < all; i++) {
                // fills up from the bottom, like water
                int x = i % cols, y = ROWS - 1 - i / cols;
                float lit = Math.max(0, Math.min(1, full - i));
                int color = Look.mix(look.high, look.accent, lit);
                if (here && failed) color = Look.mix(look.high, RED, .45f + .55f * lit);
                else if (here && busy && lit < 1) {
                    // the rest of the block breathes, so you can tell it's alive when the numbers don't move
                    double wave = move ? (Math.sin(now / 320.0 - y * .7 - x * .4) + 1) / 2 : .5;
                    color = Look.mix(color, look.accent, (float) wave * .3f);
                }
                paint.setColor(color);
                float px = left + x * cell, py = y * cell;
                c.drawRoundRect(px + space / 2, py + space / 2, px + cell - space / 2, py + cell - space / 2, cell * .22f, cell * .22f, paint);
            }
            words.setTypeface(look.font(here ? 650 : 450));
            words.setColor(here ? look.ink : look.dim);
            c.drawText(names[b], left + cols * cell / 2, ROWS * cell + words.getTextSize() * 1.5f, words);
        }
        // 30 a second is plenty, the engine needs the cpu more
        if (move && busy || shown < part) postInvalidateDelayed(33); else last = 0;
    }
}
