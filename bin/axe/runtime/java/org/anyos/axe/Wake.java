package org.anyos.axe;

import android.content.Intent;
import android.os.IBinder;
import android.os.SystemClock;
import android.util.Log;

/**
 * Messages from the internet for this app. If one arrives while the app is
 * closed, the app starts without a window, handles it and ends again.
 */
final class Wake {
    private static final boolean here = System.getenv("AXE_WAKE") != null;
    /** The app has this time after a message, and somewhat more while one of its services works. */
    private static final long REST_MS = 15_000, WORK_MS = 60_000, LIMIT_MS = 120_000;
    private static volatile long last;

    /** The app runs without a window and cannot open one. */
    static boolean unseen() { return here; }

    /** The application is there. */
    static void begin() {
        boolean wanted = here || System.getenv("AXE_MESSAGES") != null
                && !Packages.receivers(new Intent("com.google.android.c2dm.intent.RECEIVE").setPackage(Packages.app.packageName), null).isEmpty();
        if (!wanted) return;
        last = SystemClock.elapsedRealtime();
        // What has waited follows on this connection.
        Thread t = new Thread(Wake::stay, "axe-messages");
        t.setDaemon(true);
        t.start();
        if (here) check(last);
    }
    /** Stay connected, also when the services start again. */
    private static void stay() {
        for (long wait = 2000; ; wait = Math.min(wait * 2, 300_000)) {
            IBinder to = Partner.gate();
            Log.i("AXE", "AXE_MESSAGES " + (to != null));
            if (to != null) wait = 2000;
            while (to != null && to.isBinderAlive()) SystemClock.sleep(3000);
            SystemClock.sleep(wait);
        }
    }
    /** A message has arrived. */
    static void heard() { last = SystemClock.elapsedRealtime(); }

    private static void check(long start) {
        long now = SystemClock.elapsedRealtime(), quiet = now - last;
        if (quiet > WORK_MS || now - start > LIMIT_MS || quiet > REST_MS && !Components.working()) {
            Activities.close();
            return;
        }
        Activities.main.postDelayed(() -> check(start), 1000);
    }
    private Wake() {}
}
