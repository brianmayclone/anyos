package org.anyos.axe;

import android.content.ContentProvider;
import android.content.ContentValues;
import android.content.pm.ProviderInfo;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;
import android.os.Bundle;
import java.util.HashMap;
import java.util.Map;

/** Settings of the private app profile. Values start at framework defaults. */
final class Settings extends ContentProvider {
    private static final Map<String, String> values = new HashMap<>();
    private static Settings instance;

    static void install() {
        values.put("global/device_provisioned", "1");
        values.put("secure/user_setup_complete", "1");
        values.put("secure/android_id", android.os.SystemProperties.get("ro.axe.android_id", "0000000000000000"));
        values.put("global/device_name", "anyOS");
        values.put("global/airplane_mode_on", "0");
        values.put("global/adb_enabled", "0");
        values.put("global/development_settings_enabled", "0");
        // The clock follows the network, the time zone is chosen by the user.
        values.put("global/auto_time", "1");
        values.put("global/auto_time_zone", "0");
        for (String scale : new String[] {"window_animation_scale", "transition_animation_scale", "animator_duration_scale"})
            values.put("global/" + scale, "1.0");
        values.put("system/font_scale", "1.0");
        values.put("system/accelerometer_rotation", "0");
        values.put("system/screen_brightness", "255");
        values.put("system/screen_off_timeout", "2147483647");
        values.put("secure/default_input_method", "org.anyos.axe/.Input");
        values.put("secure/location_mode", "0");
        values.put("secure/show_ime_with_hard_keyboard", "0");
        instance = new Settings();
    }

    static android.app.ContentProviderHolder holder() {
        ProviderInfo info = new ProviderInfo();
        info.authority = "settings";
        info.name = "org.anyos.axe.Settings";
        info.packageName = "android";
        info.exported = true;
        info.applicationInfo = Packages.system();
        if (instance.getContext() == null) instance.attachInfo(
                android.app.ActivityThread.currentActivityThread().getSystemContext(), info);
        android.app.ContentProviderHolder h = new android.app.ContentProviderHolder(info);
        h.provider = instance.getIContentProvider();
        h.noReleaseNeeded = true;
        return h;
    }

    @Override public boolean onCreate() { return true; }
    @Override public Bundle call(String method, String key, Bundle extras) {
        Bundle out = new Bundle();
        int split = method.indexOf('_');
        if (split < 0) return out;
        String verb = method.substring(0, split), table = method.substring(split + 1);
        synchronized (values) {
            if (verb.equals("GET")) out.putString("value", values.get(table + "/" + key));
            else if (verb.equals("PUT") && table.equals("system") && extras != null)
                values.put(table + "/" + key, extras.getString("value"));
            else if (verb.equals("LIST")) out.putSerializable("value", new HashMap<String, String>());
        }
        return out;
    }
    @Override public Cursor query(Uri uri, String[] p, String s, String[] a, String o) {
        MatrixCursor c = new MatrixCursor(new String[] {"_id", "name", "value"});
        java.util.List<String> path = uri.getPathSegments();
        String name = path.size() > 1 ? path.get(1) : a != null && a.length == 1 ? a[0] : null;
        synchronized (values) {
            String v = path.isEmpty() || name == null ? null : values.get(path.get(0) + "/" + name);
            if (v != null) c.addRow(new Object[] {1, name, v});
        }
        return c;
    }
    @Override public String getType(Uri uri) { return "vnd.android.cursor.dir/setting"; }
    @Override public Uri insert(Uri uri, ContentValues v) { return null; }
    @Override public int delete(Uri uri, String s, String[] a) { return 0; }
    @Override public int update(Uri uri, ContentValues v, String s, String[] a) { return 0; }
}
