package org.anyos.axe;

import android.content.ContentValues;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.ActivityInfo;
import android.database.Cursor;
import android.net.Uri;
import android.os.Binder;
import android.os.Parcel;
import android.os.SystemClock;
import android.util.Log;
import java.io.File;
import java.util.ArrayList;
import java.util.List;

/**
 * Messages from the internet reach an app only if this device is registered with
 * Google. The services ask the user before that, in their own window, when the
 * first app wants messages. The app does not see the question and cannot answer it.
 */
final class Push {
    private static final String ASKED = "axe-push";
    private static final List<Runnable> waiting = new ArrayList<>();
    private static String asking;

    private static boolean about(Intent i) {
        String a = i == null ? null : i.getAction();
        return "com.google.iid.TOKEN_REQUEST".equals(a) || "com.google.android.c2dm.intent.REGISTER".equals(a);
    }

    /** Do this now, or after the user has answered. */
    static void when(Intent i, Gate.Client c, Runnable then) {
        if (about(i)) try {
            synchronized (waiting) {
                // One question at a time. Without an answer the request goes on and fails, and the app tries again.
                if (c.info.packageName.equals(asking)) { waiting.add(then); return; }
                if (asking == null && answer() != '0' && !on() && !refused(c.info.packageName) && ask(c)) {
                    asking = c.info.packageName;
                    waiting.add(then);
                    return;
                }
            }
        } catch (RuntimeException e) {
            Log.w("AXE", "push", e);
        }
        then.run();
    }

    private static boolean ask(Gate.Client c) {
        ActivityInfo i = new ActivityInfo();
        i.name = Question.class.getName();
        i.packageName = "android";
        i.applicationInfo = Packages.system();
        i.processName = Packages.app.processName;
        i.theme = 0x01030132;
        i.enabled = true;
        i.screenOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED;
        if (!Activities.serve(i, new Intent().putExtra(Question.APP, c.label), c, null, new Answer())) return false;
        Gate.window(c);
        return true;
    }
    /** Comes also if the window was closed or never opened. */
    private static final class Answer extends Binder {
        @Override protected boolean onTransact(int code, Parcel p, Parcel reply, int flags) {
            p.enforceInterface(Gate.TOKEN);
            int result = p.readInt();
            Activities.main.post(() -> answered(result == Question.YES ? Boolean.TRUE : result == Question.NO ? Boolean.FALSE : null));
            return true;
        }
    }

    /** Null without an answer. */
    private static void answered(Boolean yes) {
        List<Runnable> all;
        synchronized (waiting) {
            if (asking == null) return;
            if (yes != null && !yes) {
                asked().edit().putBoolean(asking, true).apply();
                if (answer() == 0) answer('?');
            }
            Log.i("AXE", "AXE_PUSH " + yes);
            asking = null;
            all = new ArrayList<>(waiting);
            waiting.clear();
        }
        new Thread(() -> {
            if (yes != null && yes) { answer('1'); allow(); }
            Activities.main.post(() -> { for (Runnable r : all) r.run(); });
        }, "axe-push").start();
    }

    private static android.content.Context context() { return android.app.ActivityThread.currentApplication(); }
    private static SharedPreferences asked() { return context().getSharedPreferences(ASKED, 0); }
    private static boolean refused(String app) { return asked().getBoolean(app, false); }

    private static final String CHECKIN = "check-in", CHECKIN_ON = "checkin_enable_service",
            CLOUD = "gcm", CLOUD_ON = "gcm_enable_mcs_service";
    private static Uri setting(String part) { return Uri.parse("content://" + Partner.NAME + ".microg.settings/" + part); }

    private static boolean on(String part, String key) {
        try (Cursor c = context().getContentResolver().query(setting(part), new String[] {key}, null, null, null)) {
            return c != null && c.moveToNext() && c.getInt(0) != 0;
        }
    }
    private static boolean on() { return on(CHECKIN, CHECKIN_ON) && on(CLOUD, CLOUD_ON); }
    private static void turn(String part, String key, boolean on) {
        ContentValues v = new ContentValues();
        v.put(key, on);
        context().getContentResolver().update(setting(part), v, null, null);
    }
    private static void allow() {
        stays = true;
        turn(CHECKIN, CHECKIN_ON, true);
        turn(CLOUD, CLOUD_ON, true);
        // This registers the device. The services give up on that sooner than it can take.
        Components.startService(new Intent().setClassName(Partner.NAME, "org.microg.gms.checkin.CheckinService").putExtra("force", true), false);
        long end = SystemClock.elapsedRealtime() + 45_000;
        while (!registered() && SystemClock.elapsedRealtime() < end) SystemClock.sleep(250);
        connect();
    }
    private static void forbid() {
        stays = false;
        turn(CLOUD, CLOUD_ON, false);
        turn(CHECKIN, CHECKIN_ON, false);
        Components.stopService(new Intent().setClassName(Partner.NAME, "org.microg.gms.gcm.McsService"));
        Gate.rest();
    }

    /** What the user has said, for the desktop, too: 1 yes, 0 not any more, ? only no for single apps. */
    private static final File ANSWER = new File("/data/axe-messages");
    private static volatile boolean stays;
    /** The services run all the time, because messages can arrive. */
    static boolean stays() { return stays; }
    private static char answer() {
        try (java.io.FileInputStream in = new java.io.FileInputStream(ANSWER)) {
            return (char) Math.max(in.read(), 0);
        } catch (java.io.IOException e) {
            return 0;
        }
    }
    private static void answer(char c) {
        try (java.io.FileOutputStream out = new java.io.FileOutputStream(ANSWER)) {
            out.write(c);
        } catch (java.io.IOException e) {
            Log.w("AXE", "push", e);
        }
    }
    /** The user has used the switch in the settings of the desktop. */
    static void changed(boolean yes) {
        new Thread(() -> {
            try { follow(yes); } catch (RuntimeException e) { Log.w("AXE", "push", e); }
        }, "axe-push").start();
    }
    private static synchronized void follow(boolean yes) {
        if (yes == on()) { stays = yes; return; }
        Log.i("AXE", "AXE_PUSH switch " + yes);
        if (yes) { asked().edit().clear().apply(); allow(); }
        else forbid();
    }

    private static boolean registered() {
        try (Cursor c = context().getContentResolver().query(setting(CHECKIN), new String[] {"lastCheckin"}, null, null, null)) {
            return c != null && c.moveToNext() && c.getLong(0) > 0;
        }
    }
    /** The services have just started. A device connects when it starts, so they do it now. */
    static void begin() {
        new Thread(() -> {
            try {
                char said = answer();
                if (said == 0 && on()) answer(said = '1');  // from before this file
                if (said != '1' && said != '0') return;
                boolean before = on();
                follow(said == '1');
                if (before && said == '1') connect();
            } catch (RuntimeException e) { Log.w("AXE", "push", e); }
        }, "axe-push").start();
    }
    private static void connect() {
        Components.broadcast(new Intent("org.microg.gms.gcm.FORCE_TRY_RECONNECT").setClassName(Partner.NAME, "org.microg.gms.gcm.TriggerReceiver"), null, 0, null, null, false);
    }
    private Push() {}
}
