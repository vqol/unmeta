package io.github.vqol.unmeta;

import android.content.*;
import android.content.pm.*;
import android.graphics.drawable.Drawable;
import java.io.File;
import java.util.*;
import java.util.zip.*;

/** what's installed and what each one is made with */
class Apps {
    static class Item {
        String name, id;
        List<String> apks;
        /** null = haven't looked yet */
        String kind;
        ApplicationInfo info;
        Drawable icon;

        /** games often forget to say they're one, but the engine gives it away */
        boolean game() {
            return info.category == ApplicationInfo.CATEGORY_GAME || kind != null && (kind.startsWith("Unity") || List.of("Cocos", "Godot", "Unreal").contains(kind));
        }
    }

    /** a library that gives it away, by how its name starts */
    static final String[][] KINDS = {{"libil2cpp.so", "Unity"}, {"libcocos2d", "Cocos"}, {"libgodot_android.so", "Godot"}, {"libmono", "Unity (mono)"}, {"libunity.so", "Unity"},
        {"libUE4.so", "Unreal"}, {"libUnreal.so", "Unreal"}, {"libflutter.so", "Flutter"}, {"libreactnative", "React Native"}, {"libhermes", "React Native"}, {"libxamarin", ".NET"}};

    static List<Item> list(Context c) {
        PackageManager pm = c.getPackageManager();
        List<Item> out = new ArrayList<>();
        Set<String> seen = new HashSet<>(Set.of(c.getPackageName()));
        for (ResolveInfo r : pm.queryIntentActivities(new Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER), 0)) {
            ApplicationInfo a = r.activityInfo.applicationInfo;
            if (!seen.add(a.packageName)) continue;
            Item i = new Item();
            i.info = a;
            i.id = a.packageName;
            i.name = a.loadLabel(pm).toString();
            i.apks = new ArrayList<>(List.of(a.sourceDir));
            if (a.splitSourceDirs != null) i.apks.addAll(Arrays.asList(a.splitSourceDirs));
            out.add(i);
        }
        out.sort((x, y) -> x.name.compareToIgnoreCase(y.name));
        return out;
    }

    /** opening every apk takes a while, so remember it til the app updates */
    static String kind(Context c, Item i) {
        SharedPreferences known = c.getSharedPreferences("kinds2", 0);
        String version = new File(i.apks.get(0)).lastModified() + " ";
        String old = known.getString(i.id, "");
        if (old.startsWith(version)) return old.substring(version.length());
        Set<String> libs = new HashSet<>();
        for (String p : i.apks) {
            try (ZipFile z = new ZipFile(p)) {
                for (Enumeration<? extends ZipEntry> e = z.entries(); e.hasMoreElements(); ) {
                    String n = e.nextElement().getName();
                    if (n.startsWith("lib/arm64")) libs.add(n.substring(n.lastIndexOf('/') + 1));
                }
            } catch (Exception e) {
                // broken on purpose, usually. what android unpacked still counts
                String[] l = i.info.nativeLibraryDir == null ? null : new File(i.info.nativeLibraryDir).list();
                if (l != null) libs.addAll(Arrays.asList(l));
            }
        }
        String kind = "Java / Kotlin";
        for (int k = KINDS.length - 1; k >= 0; k--) {
            for (String l : libs) if (l.startsWith(KINDS[k][0])) kind = KINDS[k][1];
        }
        known.edit().putString(i.id, version + kind).apply();
        return kind;
    }
}
