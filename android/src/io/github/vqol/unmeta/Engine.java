package io.github.vqol.unmeta;

import android.content.Context;
import android.os.*;
import java.io.*;
import java.util.*;

/** one run of the command line tool. everything it says ends up in here, on the ui thread */
class Engine {
    final StringBuilder log = new StringBuilder();
    /** what it's made with, last normal line, why it failed */
    String made = "", last = "", error;
    /** kind of file -> how many are locked */
    final Map<String, Integer> locked = new LinkedHashMap<>();
    final List<String> got = new ArrayList<>();
    long bytes;
    int left, files;
    /** the steps it goes through, which one it's on (from 0), and what it's doing there */
    Step[] steps = {};
    int step, furthest;
    /** when it last said something about that */
    private long since;
    String doing = "";
    String version;
    boolean plain;
    /** versions it can't tell apart */
    String[] which;
    /** -1 = still going */
    int code = -1;
    private java.lang.Process process;
    private volatile boolean stopped;

    /** one step, and how long every little part of it took. that's what the squares are made of. same as in the desktop app */
    static class Step {
        /** how finely the time gets kept. there are never more squares than this in one step */
        static final int SHARES = 120;
        final String name, what;
        /** how much of it is done */
        float part;
        /** seconds, in equal shares from the start of the step to its end */
        final float[] took = new float[SHARES];

        Step(String s) {
            String[] w = s.split("=", 2);
            name = w[0];
            what = w.length > 1 ? w[1] : "the work";
        }

        /** that much time went into getting from here to there. no further than before = it's all from the share it's stuck on */
        void add(float from, float to, float secs) {
            int a = Math.max(0, Math.min(SHARES - 1, (int) (from * SHARES))), b = a + 1;
            if (to > from) b = Math.max(b, Math.min(SHARES, (int) Math.ceil(to * SHARES)));
            for (int i = a; i < b; i++) took[i] += secs / (b - a);
        }

        /** seconds that went into square i out of n */
        float took(int i, int n) {
            float t = 0;
            for (int k = i * SHARES / n; k < (i + 1) * SHARES / n; k++) t += took[k];
            return t;
        }
    }

    /** seconds since it last said something */
    float quiet() { return code >= 0 || since == 0 ? 0 : (SystemClock.uptimeMillis() - since) / 1000f; }

    /** seconds in the step it's on */
    int inStep() { return step < steps.length ? (int) (steps[step].took(0, 1) + quiet()) : 0; }

    /** it got to here */
    private void moved(int to, float part) {
        if (step < steps.length) steps[step].add(steps[step].part, to == step ? part : steps[step].part, quiet());
        since = SystemClock.uptimeMillis();
        if (to > furthest) {
            // only gets this far when everything before it worked out. squares it didn't need stay light
            for (int i = 0; i < to && i < steps.length; i++) steps[i].part = 1;
            furthest = to;
        }
        if (to < steps.length) steps[to].part = part;
        step = to;
    }

    int lockedFiles() { return locked.values().stream().mapToInt(x -> x).sum(); }

    /** changed runs after every line, and once more when it's done */
    void start(Context c, List<String> args, String hide, Runnable changed) {
        Handler ui = new Handler(Looper.getMainLooper());
        new Thread(() -> {
            int end = 1;
            try {
                List<String> cmd = new ArrayList<>(List.of(c.getApplicationInfo().nativeLibraryDir + "/libunmeta.so"));
                cmd.addAll(args);
                cmd.add("--ui");
                java.lang.Process p = new ProcessBuilder(cmd).redirectErrorStream(true).start();
                process = p;
                if (stopped) p.destroyForcibly();
                try (BufferedReader r = new BufferedReader(new InputStreamReader(p.getInputStream()))) {
                    for (String l; (l = r.readLine()) != null; ) {
                        String s = l.replace(hide, "it");
                        ui.post(() -> { if (!stopped) { line(s); changed.run(); } });
                    }
                }
                end = p.waitFor();
            } catch (Exception e) {
                ui.post(() -> line("error: " + e.getMessage()));
            }
            int x = end;
            ui.post(() -> { if (!stopped) { code = x; changed.run(); } });
        }).start();
    }

    void stop() {
        stopped = true;
        if (process != null) process.destroyForcibly();
    }

    private void line(String l) {
        if (!l.startsWith("@")) {
            log.append(l.replaceAll("(\\S) {2,}", "$1  ")).append('\n');
            if (l.startsWith("error: ")) error = l.substring(7);
            else last = l.trim();
            return;
        }
        String[] w = l.substring(1).split(" ", 3);
        switch (w[0]) {
            case "made" -> made = l.substring(6);
            case "locked" -> locked.put(w[2], Integer.parseInt(w[1]));
            case "stages" -> steps = Arrays.stream(l.substring(8).split("\\|")).map(Step::new).toArray(Step[]::new);
            case "at" -> {
                String[] p = w[2].split(" ", 2);
                moved(Integer.parseInt(w[1]) - 1, Integer.parseInt(p[0]) / 1000f);
                doing = p[1];
            }
            case "left" -> left = Integer.parseInt(w[1]);
            case "files" -> files = Integer.parseInt(w[1]);
            case "plain" -> plain = true;
            case "which" -> which = l.substring(7).split(" ");
            case "got" -> {
                bytes += Long.parseLong(w[1]);
                // more than anybody scrolls through
                if (w[2].startsWith("global-metadata.dat v")) version = w[2].substring(21);
                got.add(w[2].replaceFirst("^(global-metadata\\.dat) v.*", "$1"));
            }
        }
    }
}
