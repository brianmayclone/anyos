package org.anyos.axe;

import android.content.pm.PermissionInfo;

/** Runtime permission state. Nothing sensitive is granted by default. */
final class Permissions {
    private static final java.util.Set<String> DANGEROUS = new java.util.HashSet<>(java.util.Arrays.asList(
            "READ_CALENDAR", "WRITE_CALENDAR", "CAMERA", "READ_CONTACTS", "WRITE_CONTACTS", "GET_ACCOUNTS",
            "ACCESS_FINE_LOCATION", "ACCESS_COARSE_LOCATION", "ACCESS_BACKGROUND_LOCATION", "RECORD_AUDIO",
            "READ_PHONE_STATE", "READ_PHONE_NUMBERS", "CALL_PHONE", "ANSWER_PHONE_CALLS", "READ_CALL_LOG",
            "WRITE_CALL_LOG", "USE_SIP", "PROCESS_OUTGOING_CALLS", "BODY_SENSORS", "SEND_SMS", "RECEIVE_SMS",
            "READ_SMS", "RECEIVE_WAP_PUSH", "RECEIVE_MMS", "READ_EXTERNAL_STORAGE", "WRITE_EXTERNAL_STORAGE",
            "ACCESS_MEDIA_LOCATION", "ACTIVITY_RECOGNITION", "BLUETOOTH_SCAN", "BLUETOOTH_CONNECT",
            "BLUETOOTH_ADVERTISE", "NEARBY_WIFI_DEVICES", "POST_NOTIFICATIONS", "READ_MEDIA_IMAGES",
            "READ_MEDIA_VIDEO", "READ_MEDIA_AUDIO", "READ_MEDIA_VISUAL_USER_SELECTED", "UWB_RANGING",
            "SYSTEM_ALERT_WINDOW", "WRITE_SETTINGS", "MANAGE_EXTERNAL_STORAGE", "REQUEST_INSTALL_PACKAGES",
            "PACKAGE_USAGE_STATS", "SCHEDULE_EXACT_ALARM"));

    /** Shared storage is a private folder of this app, so access needs no question. */
    private static final java.util.Set<String> STORAGE = new java.util.HashSet<>(java.util.Arrays.asList(
            "READ_EXTERNAL_STORAGE", "WRITE_EXTERNAL_STORAGE", "MANAGE_EXTERNAL_STORAGE", "READ_MEDIA_IMAGES",
            "READ_MEDIA_VIDEO", "READ_MEDIA_AUDIO", "READ_MEDIA_VISUAL_USER_SELECTED", "ACCESS_MEDIA_LOCATION"));
    /** The microphone needs none here either: anyOS itself asks the user at every recording. */
    static boolean ask(String name) {
        // The desktop shows the name of the app with each notification and limits their number.
        if (name.endsWith(".POST_NOTIFICATIONS")) return false;
        // The desktop asks before it opens the microphone or the camera.
        if (name.endsWith(".CAMERA") && Packages.hasFeature("android.hardware.camera")) return false;
        return dangerous(name) && !STORAGE.contains(name.substring(19)) && !name.endsWith(".RECORD_AUDIO");
    }

    static boolean dangerous(String name) {
        return name.startsWith("android.permission.") && DANGEROUS.contains(name.substring(19));
    }

    private static java.util.Set<String> everyone;

    /** Whether Android gives this permission to every app that lists it. */
    static synchronized boolean everyone(String name) {
        if (everyone == null) {
            java.util.Set<String> found = new java.util.HashSet<>();
            try (android.content.res.XmlResourceParser x = new android.content.res.AssetManager.Builder().addApkAssets(
                    android.content.res.ApkAssets.loadFromPath("/system/framework/framework-res.apk")).build()
                    .openXmlResourceParser("AndroidManifest.xml")) {
                for (int e; (e = x.next()) != org.xmlpull.v1.XmlPullParser.END_DOCUMENT; ) {
                    if (e != org.xmlpull.v1.XmlPullParser.START_TAG || !x.getName().equals("permission")) continue;
                    String own = null;
                    int level = 0;
                    for (int i = 0; i < x.getAttributeCount(); i++) {
                        if (x.getAttributeNameResource(i) == android.R.attr.name) own = x.getAttributeValue(i);
                        if (x.getAttributeNameResource(i) == android.R.attr.protectionLevel) level = x.getAttributeIntValue(i, -1);
                    }
                    if (own != null && level == PermissionInfo.PROTECTION_NORMAL) found.add(own);
                }
            } catch (java.io.IOException | org.xmlpull.v1.XmlPullParserException | RuntimeException e) {
                android.util.Log.w("AXE", "permissions", e);  // Then nobody has any.
                found.clear();
            }
            everyone = found;
        }
        return everyone.contains(name);
    }

    private static final java.util.Set<String> explained = new java.util.HashSet<>();

    /** Some apps close when they are refused something. Tell the user once what it was. */
    static synchronized void explain(String[] names) {
        java.util.Set<String> things = new java.util.LinkedHashSet<>();
        for (String name : names) {
            if (Packages.granted.contains(name)) continue;
            if (name.endsWith(".CAMERA")) {
                if (explained.add(name)) Host.send(Host.TOAST, "This app asked for a camera, but there is none.");
                continue;
            }
            String thing = name.endsWith("_LOCATION") && !name.endsWith("MEDIA_LOCATION") ? "your location"
                    : name.endsWith("_CONTACTS") ? "your contacts" : name.endsWith("_CALENDAR") ? "your calendar" : null;
            if (thing != null && explained.add(thing)) things.add(thing);
        }
        if (!things.isEmpty()) Host.send(Host.TOAST, "This app asked for " + String.join(" and ", things)
                + ". Android apps cannot use " + (things.size() == 1 ? "it" : "them") + " yet.");
    }

    static synchronized void explainVpn() {
        if (explained.add("vpn")) Host.send(Host.TOAST, "This app wants to set up a VPN. Android apps cannot do that yet.");
    }

    PermissionInfo getPermissionInfo(String name, String caller, int flags) {
        if (!name.startsWith("android.permission.")) return null;
        PermissionInfo p = new PermissionInfo();
        p.name = name;
        p.packageName = "android";
        p.protectionLevel = dangerous(name) ? PermissionInfo.PROTECTION_DANGEROUS : PermissionInfo.PROTECTION_NORMAL;
        return p;
    }
    int checkPermission(String name, String permission, String device, int user) {
        return Packages.manager.checkPermission(permission, name, user);
    }
    int checkUidPermission(int uid, String permission, int device) { return Packages.manager.checkUidPermission(permission, uid); }
    int getPermissionFlags(String name, String permission, String device, int user) { return 0; }
    boolean shouldShowRequestPermissionRationale(String name, String permission, int device, int user) { return false; }
    boolean isPermissionRevokedByPolicy(String name, String permission, int device, int user) { return false; }
}
