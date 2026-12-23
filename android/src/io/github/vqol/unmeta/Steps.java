package io.github.vqol.unmeta;

import android.animation.ValueAnimator;
import android.graphics.*;
import android.os.SystemClock;
import android.view.View;

/** a block of squares for every step. a square is an equal share of that step, and the longer it took the darker it is */
class Steps extends View {
    static final int ROWS = 8;
    private static final int RED = 0xffd2452d;
    final Look look;
    final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG), words = new Paint(Paint.ANTI_ALIAS_FLAG);
    Engine engine = new Engine();
    Engine.Step[] steps = {};
    /** from 0. steps.length = all done */
    int step;
    boolean busy, failed;
    /** how full every block looks right now, it slides to where it should be */
    float[] shown = {};
    long last;

    Steps(Look c) {
        super(c);
        look = c;
    }

    void show(Engine e, int step, boolean busy, boolean failed) {
        if (e.steps.length != steps.length) requestLayout();
        if (e.steps != steps) shown = new float[e.steps.length];
        engine = e;
        steps = e.steps;
        this.step = step;
        this.busy = busy;
        this.failed = failed;
        if (step < steps.length) setContentDescription("Step " + (step + 1) + " of " + steps.length + ", " + steps[step].name + (failed ? ", failed" : "") + ". Darker squares took longer");
        else setContentDescription("All steps done");
        invalidate();
    }

    /** how dark a square is that took this long. 0.05 seconds or less is the lightest, a minute the darkest */
    static float hard(float secs) {
        return (float) Math.max(0, Math.min(1, Math.log(Math.max(secs, .001) / .05) / Math.log(60 / .05)));
    }

    int shade(float hard) {
        int easy = Look.mix(look.accent, 0xffffffff, .62f), dark = Look.mix(look.accent, 0xff000000, .55f);
        return hard < .5f ? Look.mix(easy, look.accent, hard * 2) : Look.mix(look.accent, dark, hard * 2 - 1);
    }

    /** squares across in one block */
    int cols() { return Math.max(3, Math.round(24f / Math.max(1, steps.length))); }

    float gap() { return look.dp(9); }

    float cell(int w) { return (w - gap() * (steps.length - 1)) / Math.max(1, cols() * steps.length); }

    float size(float sp) { return sp * getResources().getDisplayMetrics().scaledDensity; }

    @Override protected void onMeasure(int w, int h) {
        int full = MeasureSpec.getSize(w);
        setMeasuredDimension(full, steps.length == 0 ? 0 : Math.round(cell(full) * ROWS + size(13) * 1.9f + size(12) * 2f));
    }

    @Override protected void onDraw(Canvas c) {
        if (steps.length == 0) return;
        float cell = cell(getWidth()), space = cell * .16f;
        int cols = cols(), all = cols * ROWS;
        boolean move = ValueAnimator.areAnimatorsEnabled(), moving = false;
        long now = SystemClock.uptimeMillis();
        float slide = !move ? 1 : last == 0 ? 0 : Math.min(1, Math.min(now - last, 60) / 100f);
        last = now;
        for (int b = 0; b < steps.length; b++) {
            Engine.Step s = steps[b];
            float left = b * (cols * cell + gap());
            boolean here = b == step;
            float want = step >= steps.length ? 1 : s.part;
            // the block it's on has a blinking square right behind the full ones, so that can't lag
            if (here && busy) shown[b] = want;
            shown[b] += (want - shown[b]) * slide;
            moving |= Math.abs(want - shown[b]) > .002f;
            float full = shown[b] * all + .01f;
            int current = here && busy ? Math.min(all - 1, (int) (s.part * all)) : all;
            for (int i = 0; i < all; i++) {
                // fills up from the bottom, like water
                int x = i % cols, y = ROWS - 1 - i / cols;
                float lit = Math.max(0, Math.min(1, full - i));
                int own = shade(hard(s.took(i, all) + (i == current ? engine.quiet() : 0)));
                int color = Look.mix(look.high, own, lit);
                if (here && failed) color = Look.mix(look.high, RED, .45f + .55f * lit);
                else if (i == current) {
                    // blinks slowly, and gets darker the longer it takes
                    color = Look.mix(look.high, own, move ? .65f + .35f * (float) Math.sin(now / 200.0) : 1);
                } else if (here && busy && lit < 1) {
                    // the rest of the block breathes, so you can tell it's alive when the numbers don't move
                    double wave = move ? (Math.sin(now / 320.0 - y * .7 - x * .4) + 1) / 2 : .5;
                    color = Look.mix(color, look.accent, (float) wave * .2f);
                }
                square(c, left + x * cell + space / 2, y * cell + space / 2, cell - space, color);
            }
            say(c, s.name, left + cols * cell / 2, ROWS * cell + size(13) * 1.5f, 13, here, Paint.Align.CENTER);
        }
        // what it all means
        float y = getHeight() - size(12) * .4f, box = size(10), right = getWidth();
        say(c, "1 square = 1/" + all + " of " + steps[Math.min(step, steps.length - 1)].what, 0, y, 12, false, Paint.Align.LEFT);
        say(c, "hard", right, y, 12, false, Paint.Align.RIGHT);
        right -= words.measureText("hard") + box * .5f;
        for (int i = 4; i >= 0; i--) square(c, right -= box * 1.2f, y - box * .9f, box, shade(i / 4f));
        say(c, "easy", right - box * .5f, y, 12, false, Paint.Align.RIGHT);
        // 30 a second is plenty, the engine needs the cpu more
        if (move && busy || moving) postInvalidateDelayed(33); else last = 0;
    }

    private void square(Canvas c, float x, float y, float size, int color) {
        paint.setColor(color);
        c.drawRoundRect(x, y, x + size, y + size, size * .26f, size * .26f, paint);
    }

    private void say(Canvas c, String s, float x, float y, int sp, boolean loud, Paint.Align side) {
        words.setTextSize(size(sp));
        words.setTextAlign(side);
        words.setTypeface(look.font(loud ? 650 : 450));
        words.setColor(loud ? look.ink : look.dim);
        c.drawText(s, x, y, words);
    }
}
