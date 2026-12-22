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
    /** the steps it goes through, which one it's on (from 0), how much of that is done, and that in words */
    String[] steps = {};
    int step, furthest;
    float part;
    String doing = "";
    String version;
    boolean plain;
    /** versions it can't tell apart */
    String[] which;
    /** -1 = still going */
    int code = -1;
    private java.lang.Process process;
    private volatile boolean stopped;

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
            case "stages" -> steps = l.substring(8).split("\\|");
            case "at" -> {
                String[] p = w[2].split(" ", 2);
                step = Integer.parseInt(w[1]) - 1;
                furthest = Math.max(furthest, step);
                part = Integer.parseInt(p[0]) / 1000f;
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
