package io.github.vqol.unmeta;

import android.content.res.ColorStateList;
import android.media.*;
import android.view.*;
import android.widget.*;
import java.io.*;
import java.util.function.Consumer;

/** plays one sound, with the player every phone already has. leaving the page or the app stops it */
class SoundView extends LinearLayout {
    final Look m;
    final Viewer.Doc d;
    final File file;
    final Consumer<String> broken;
    final ImageView button;
    final SeekBar bar;
    final TextView now, all;
    /** null = not on the screen, or it couldn't be played */
    MediaPlayer p;
    boolean ready;
    final Runnable tick = this::tick;

    /** broken gets told why it doesn't work */
    SoundView(Look m, File file, Viewer.Doc d, Consumer<String> broken) {
        super(m);
        this.m = m;
        this.d = d;
        this.file = file;
        this.broken = broken;
        setOrientation(VERTICAL);
        setGravity(Gravity.CENTER);
        setPadding(m.dp(24), 0, m.dp(24), 0);
        button = m.icon(R.drawable.play, 0xffffffff, "Play", this::press);
        button.setBackground(m.round(m.accent, 36));
        button.setEnabled(false);
        addView(button, m.dp(72), m.dp(72));
        bar = new SeekBar(m);
        bar.setContentDescription("Where it is");
        bar.setProgressTintList(ColorStateList.valueOf(m.accentText()));
        bar.setThumbTintList(ColorStateList.valueOf(m.accentText()));
        bar.setEnabled(false);
        LayoutParams wide = new LayoutParams(-1, m.dp(48));
        wide.topMargin = m.dp(24);
        addView(bar, wide);
        LinearLayout times = m.line();
        times.setPadding(m.dp(16), 0, m.dp(16), 0);
        times.addView(now = m.text("", 13, 450, m.ink), m.rest(-2));
        times.addView(all = m.text("", 13, 450, m.dim));
        addView(times, -1, -2);
        bar.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener() {
            public void onStartTrackingTouch(SeekBar b) {}
            public void onStopTrackingTouch(SeekBar b) {}
            public void onProgressChanged(SeekBar b, int at, boolean finger) {
                if (!finger || !ready) return;
                d.at = at;
                p.seekTo(at, MediaPlayer.SEEK_CLOSEST);
                now.setText(clock(at));
            }
        });
    }

    static String clock(int ms) { return String.format("%d:%02d", ms / 60000, ms / 1000 % 60); }

    static boolean is(String name) {
        return switch (name.substring(name.lastIndexOf('.') + 1).toLowerCase()) {
            case "ogg", "oga", "opus", "wav", "mp3", "m4a", "aac", "flac", "mid" -> true;
            default -> false;
        };
    }

    @Override protected void onAttachedToWindow() {
        super.onAttachedToWindow();
        MediaPlayer p = this.p = new MediaPlayer();
        // the file isn't somewhere the phone's own player is allowed to look, but it can have an open one
        try (FileInputStream i = new FileInputStream(file)) {
            p.setAudioAttributes(new AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build());
            p.setDataSource(i.getFD());
        } catch (IOException | RuntimeException e) {
            // not while the page is still being put together
            post(this::fail);
            return;
        }
        p.setOnErrorListener((x, what, more) -> { if (x == this.p) fail(); return true; });
        p.setOnPreparedListener(x -> {
            if (x != this.p) return;
            ready = true;
            int end = Math.max(0, x.getDuration());
            bar.setMax(end);
            bar.setEnabled(true);
            button.setEnabled(true);
            all.setText(clock(end));
            if (d.at > 0) x.seekTo(d.at, MediaPlayer.SEEK_CLOSEST);
            show(d.at);
        });
        p.setOnCompletionListener(x -> {
            if (x != this.p || !ready) return;
            d.at = 0;
            x.seekTo(0);
            show(0);
        });
        p.prepareAsync();
    }

    @Override protected void onDetachedFromWindow() {
        stop();
        super.onDetachedFromWindow();
    }

    /** the app isn't on the screen anymore */
    @Override protected void onWindowVisibilityChanged(int how) {
        super.onWindowVisibilityChanged(how);
        if (how != VISIBLE && ready && p.isPlaying()) press();
    }

    void stop() {
        removeCallbacks(tick);
        if (p == null) return;
        if (ready && p.isPlaying()) d.at = p.getCurrentPosition();
        ready = false;
        p.release();
        p = null;
    }

    void fail() {
        if (p == null) return;
        stop();
        broken.accept("Can't play this one. It's broken, or a kind of sound this phone doesn't know");
    }

    void press() {
        if (!ready) return;
        if (p.isPlaying()) {
            p.pause();
            d.at = p.getCurrentPosition();
        } else p.start();
        show(d.at);
    }

    void show(int at) {
        boolean on = ready && p.isPlaying();
        button.setImageResource(on ? R.drawable.pause : R.drawable.play);
        button.setContentDescription(on ? "Pause" : "Play");
        bar.setProgress(at);
        now.setText(clock(at));
        // screen stays on while something plays
        setKeepScreenOn(on);
        removeCallbacks(tick);
        if (on) postDelayed(tick, 100);
    }

    void tick() {
        if (!ready || !p.isPlaying()) return;
        d.at = p.getCurrentPosition();
        show(d.at);
    }
}
