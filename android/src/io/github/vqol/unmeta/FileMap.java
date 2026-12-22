package io.github.vqol.unmeta;

import android.content.Context;
import android.graphics.*;
import android.view.View;
import java.util.*;
import java.util.regex.*;

/** the metadata file as little squares. grey = still encrypted, two shades of the accent = its sections, taking turns */
class FileMap extends View {
    static final int COLS = 26, ROWS = 11;
    final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
    final int[] colors = new int[COLS * ROWS];

    FileMap(Context c) {
        super(c);
        setContentDescription("Map of the metadata file");
        int[] grey = {0xff2b3240, 0xff4c5566, 0xff8a93a3, 0xff3a4252};
        for (int i = 0; i < colors.length; i++) colors[i] = grey[(i * 7 + i / 8 * 5 + i * i % 11) % 4];
    }

    void show(String log, int accent, long size) {
        List<long[]> parts = new ArrayList<>();
        Matcher m = Pattern.compile("(?m)^  \\w+ +0x([0-9a-f]+) +0x([0-9a-f]+)$").matcher(log);
        while (m.find()) if (!m.group(2).equals("0")) parts.add(new long[]{Long.parseLong(m.group(1), 16)});
        for (int i = 0; i < colors.length; i++) {
            long at = size * i / colors.length;
            int k = 0;
            while (k < parts.size() && parts.get(k)[0] <= at) k++;
            colors[i] = k % 2 == 0 ? accent : Main.mix(accent, 0xffffffff, .5f);
        }
        invalidate();
    }

    @Override protected void onMeasure(int w, int h) {
        int width = MeasureSpec.getSize(w);
        setMeasuredDimension(width, width * ROWS / COLS);
    }

    @Override protected void onDraw(Canvas c) {
        float s = getWidth() / (float) COLS, gap = s * .16f;
        for (int i = 0; i < colors.length; i++) {
            paint.setColor(colors[i]);
            float x = i % COLS * s, y = i / COLS * s;
            c.drawRoundRect(x, y, x + s - gap, y + s - gap, s * .2f, s * .2f, paint);
        }
    }
}
