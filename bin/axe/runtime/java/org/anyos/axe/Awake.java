package org.anyos.axe;

import android.os.IBinder;
import android.os.PowerManager;
import java.util.HashMap;
import java.util.Map;

/**
 * What an app keeps awake: the display through a visible window, or the display
 * or only the computer through a wake lock. The desktop hears every change.
 */
final class Awake {
    static final int DISPLAY = 1, SYSTEM = 2;
    private static final Map<IBinder, Integer> locks = new HashMap<>();
    private static boolean window;
    private static int told;

    /** Whether a visible window wants the display to stay on. */
    static synchronized void window(boolean on) {
        window = on;
        tell();
    }

    /** What a wake lock of this level keeps awake. */
    static int kinds(int level) {
        switch (level & PowerManager.WAKE_LOCK_LEVEL_MASK) {
            case PowerManager.PARTIAL_WAKE_LOCK: return SYSTEM;
            case PowerManager.SCREEN_DIM_WAKE_LOCK:
            case PowerManager.SCREEN_BRIGHT_WAKE_LOCK:
            case PowerManager.FULL_WAKE_LOCK: return DISPLAY | SYSTEM;
            default: return 0;
        }
    }

    static synchronized void acquire(IBinder lock, int flags) {
        locks.put(lock, kinds(flags));
        tell();
    }

    static synchronized void release(IBinder lock) {
        if (locks.remove(lock) != null) tell();
    }

    static synchronized int now() {
        int all = window ? DISPLAY | SYSTEM : 0;
        for (int k : locks.values()) all |= k;
        return all;
    }

    private static void tell() {
        int all = now();
        // One window with the desktop, so only its process speaks for the app.
        if (all == told || !Processes.first()) return;
        told = all;
        android.util.Log.i("AXE", "AXE_AWAKE " + all);
        Host.send(Host.AWAKE, String.valueOf(all));
    }
    private Awake() {}
}
