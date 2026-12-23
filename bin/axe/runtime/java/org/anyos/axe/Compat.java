package org.anyos.axe;

import android.util.Log;
import java.io.File;
import java.io.FileInputStream;
import org.xmlpull.v1.XmlPullParser;

/** Changes in Android's behavior that do not apply to an app made for an older version. */
final class Compat {
    static long[] disabled(int target) {
        android.util.LongArray ids = new android.util.LongArray();
        for (String dir : new String[] {"/system/etc/compatconfig", "/apex/com.android.art/etc/compatconfig"}) {
            File[] files = new File(dir).listFiles((d, name) -> name.endsWith(".xml"));
            if (files != null) for (File f : files) read(f, target, ids);
        }
        long[] out = ids.toArray();
        java.util.Arrays.sort(out);
        return out;
    }

    private static void read(File f, int target, android.util.LongArray ids) {
        try (FileInputStream in = new FileInputStream(f)) {
            XmlPullParser p = android.util.Xml.newPullParser();
            p.setInput(in, null);
            for (int e; (e = p.next()) != XmlPullParser.END_DOCUMENT;) {
                if (e != XmlPullParser.START_TAG || !p.getName().equals("compat-change")) continue;
                String since = p.getAttributeValue(null, "enableSinceTargetSdk");
                String after = p.getAttributeValue(null, "enableAfterTargetSdk");
                int first = since != null ? Integer.parseInt(since) : after != null ? Integer.parseInt(after) + 1 : 0;
                if ("true".equals(p.getAttributeValue(null, "disabled")) || target < first)
                    ids.add(Long.parseLong(p.getAttributeValue(null, "id")));
            }
        } catch (java.io.IOException | org.xmlpull.v1.XmlPullParserException | NumberFormatException e) {
            Log.w("AXE", "compatibility " + f, e);
        }
    }
    private Compat() {}
}
