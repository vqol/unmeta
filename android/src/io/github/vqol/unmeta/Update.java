package io.github.vqol.unmeta;

import java.io.IOException;
import java.net.*;

/** is there a newer unmeta? same as update.rs: github sends whoever asks for "latest" on to the newest one, its number is in that address */
class Update {
    static final String PAGE = "https://github.com/vqol/unmeta/releases/latest";

    /** the number of a newer one, null = this is the newest */
    static String check(String page, String mine) throws IOException {
        HttpURLConnection c = (HttpURLConnection) new URL(page).openConnection();
        try {
            c.setInstanceFollowRedirects(false);
            c.setConnectTimeout(10000);
            c.setReadTimeout(10000);
            c.setRequestProperty("User-Agent", "unmeta");   // or java says what phone this is
            String to = c.getHeaderField("Location");
            if (to == null) throw new IOException("no answer");
            if (to.endsWith("/releases")) return null;   // nothing's out yet
            int at = to.indexOf("/releases/tag/v");
            if (at < 0) throw new IOException("no version in it");
            String tag = to.substring(at + 15);
            int[] n = number(tag), m = number(mine);
            for (int i = 0; i < 3; i++) if (n[i] != m[i]) return n[i] > m[i] ? tag : null;
            return null;
        } finally { c.disconnect(); }
    }

    static int[] number(String s) throws IOException {
        if (!s.matches("\\d{1,6}\\.\\d{1,6}\\.\\d{1,6}")) throw new IOException("no version in it");
        String[] p = s.split("\\.");
        return new int[]{Integer.parseInt(p[0]), Integer.parseInt(p[1]), Integer.parseInt(p[2])};
    }
}
