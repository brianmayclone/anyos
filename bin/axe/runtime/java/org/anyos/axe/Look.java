package org.anyos.axe;

import android.content.res.Configuration;
import android.os.LocaleList;
import android.util.Log;
import java.io.File;
import java.util.Properties;

/** The language and the dark look an app chose for itself. Both stay until it chooses again. */
final class Look {
    private static final File FILE = new File("/data/.look");
    private static final Properties chosen = new Properties();
    static {
        if (FILE.exists()) try (java.io.FileInputStream in = new java.io.FileInputStream(FILE)) {
            chosen.load(in);
        } catch (java.io.IOException | IllegalArgumentException e) {
            Log.w("AXE", "AXE_LOOK " + e);
        }
    }

    static LocaleList system() {
        return LocaleList.forLanguageTags(android.os.SystemProperties.get("persist.sys.locale", "en-US"));
    }
    static LocaleList locales() { return LocaleList.forLanguageTags(chosen.getProperty("locales", "")); }

    static void locales(LocaleList l) { choose("locales", l == null || l.isEmpty() ? null : l.toLanguageTags()); }
    /** A mode of UiModeManager. "auto" follows anyOS. */
    static void night(int mode) { choose("night", mode == 1 ? "no" : mode == 2 ? "yes" : null); }

    /** The languages of the app come first, those of anyOS follow. */
    static void apply(Configuration c) {
        java.util.LinkedHashSet<java.util.Locale> all = new java.util.LinkedHashSet<>();
        for (LocaleList l : new LocaleList[] {locales(), system()}) for (int i = 0; i < l.size(); i++) all.add(l.get(i));
        c.setLocales(new LocaleList(all.toArray(new java.util.Locale[0])));
        String night = chosen.getProperty("night", android.os.SystemProperties.get("persist.axe.night"));
        c.uiMode = Configuration.UI_MODE_TYPE_NORMAL
                | ("yes".equals(night) ? Configuration.UI_MODE_NIGHT_YES : Configuration.UI_MODE_NIGHT_NO);
    }

    private static void choose(String what, String value) {
        synchronized (chosen) {
            if (java.util.Objects.equals(chosen.getProperty(what), value)) return;
            if (value == null) chosen.remove(what);
            else chosen.setProperty(what, value);
            File fresh = new File(FILE.getPath() + ".new");
            try (java.io.FileOutputStream out = new java.io.FileOutputStream(fresh)) {
                chosen.store(out, null);
                out.getFD().sync();
            } catch (java.io.IOException e) {
                Log.w("AXE", "AXE_LOOK " + e);
            }
            if (!fresh.renameTo(FILE)) Log.w("AXE", "AXE_LOOK is not kept");
        }
        Activities.main.post(Activities::reconfigured);
    }
    private Look() {}
}
