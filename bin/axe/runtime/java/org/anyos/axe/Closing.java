package org.anyos.axe;

import android.app.servertransaction.DestroyActivityItem;
import android.app.servertransaction.PauseActivityItem;
import android.app.servertransaction.StopActivityItem;
import android.os.Process;
import android.os.SystemClock;
import android.util.Log;

/**
 * The end of an app whose window was closed.
 *
 * Its activities are paused at once, and are stopped and destroyed a moment later as on a
 * phone. Games draw on threads of their own and do not wait for them: stopped or destroyed
 * while such a thread still loads, they take away what it works with and crash. An app that
 * does not come to rest soon is stopped, which is when apps save, and ends without being destroyed.
 * Android promises no more than that either.
 */
final class Closing {
    /** Times in milliseconds. The window is gone already, nobody waits for this. */
    private static final int STEP = 50, CALM_FOR = 300, SOON = 1000, AT_MOST = 3000, SAVE = 200, LIMIT = 5000;

    private static boolean begun;
    private static long start, calmSince, work, looked;

    /** Whether the app is ending, so that no activity comes to the front any more. */
    static boolean begun() { synchronized (Activities.class) { return begun; } }

    static void begin() {
        Activities.main.post(() -> {
            synchronized (Activities.class) {
                if (begun) return;
                begun = true;
                for (Activities.Record r : Activities.stack) pause(r);
            }
            start = calmSince = looked = SystemClock.uptimeMillis();
            work = Process.getElapsedCpuTime();
            Activities.main.postDelayed(Closing::look, STEP);
        });
        new Thread(() -> { SystemClock.sleep(LIMIT); Runtime.getRuntime().halt(0); }).start();
    }

    private static void pause(Activities.Record r) {
        if (r.state != Activities.State.RESUMED) return;
        r.state = Activities.State.PAUSING;
        Activities.run(r, PauseActivityItem.obtain(r.token, false, true, 0, false, false));
    }
    private static void stop(Activities.Record r) {
        if (r.state != Activities.State.PAUSING) return;
        r.state = Activities.State.STOPPED;
        Activities.run(r, StopActivityItem.obtain(r.token, 0));
    }
    private static void destroy(Activities.Record r) {
        if (r.state == Activities.State.DESTROYED) return;
        r.finishing = true;
        r.state = Activities.State.DESTROYED;
        Activities.run(r, DestroyActivityItem.obtain(r.token, true, 0));
    }

    /** Go on when the threads of the app have hardly worked for a while. */
    private static void look() {
        long now = SystemClock.uptimeMillis(), used = Process.getElapsedCpuTime();
        if ((used - work) * 4 > now - looked) calmSince = now;
        work = used;
        looked = now;
        boolean calm = now - calmSince >= CALM_FOR;
        if (!calm && now - start < AT_MOST) {
            Activities.main.postDelayed(Closing::look, STEP);
            return;
        }
        // A pause after long work may only be a wait for the drive.
        boolean rested = calm && calmSince - start < SOON;
        Log.i("AXE", "AXE_CLOSING after " + (now - start) + " ms" + (rested ? "" : ", was busy"));
        synchronized (Activities.class) {
            for (Activities.Record r : Activities.stack) {
                stop(r);
                if (rested) destroy(r);
            }
        }
        // One that still draws would soon miss its surface.
        Activities.main.postDelayed(() -> Activities.quit(0), rested ? SAVE : 0);
    }

    private Closing() {}
}
