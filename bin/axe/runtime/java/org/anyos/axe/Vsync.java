package org.anyos.axe;

import android.os.Handler;
import android.os.Looper;
import android.os.Message;
import android.view.DisplayEventReceiver;
import java.lang.ref.WeakReference;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.util.HashMap;
import java.util.Map;

/** Frame clock for Choreographer. Called by the native method overrides. */
final class Vsync {
    static final long INTERVAL = 16666667;
    private static final Map<Long, Vsync> all = new HashMap<>();
    private static long next = 1;
    private static Method dispatch;

    private final WeakReference<DisplayEventReceiver> receiver;
    private final WeakReference<DisplayEventReceiver.VsyncEventData> data;
    private final Handler handler;
    private boolean pending;
    private static long frame = 1;

    private Vsync(WeakReference<DisplayEventReceiver> r, WeakReference<DisplayEventReceiver.VsyncEventData> d, Looper l) {
        receiver = r;
        data = d;
        handler = new Handler(l, null, true);
    }

    static synchronized long create(WeakReference r, WeakReference d) throws Exception {
        if (dispatch == null) {
            dispatch = DisplayEventReceiver.class.getDeclaredMethod("dispatchVsync", long.class, long.class, int.class);
            dispatch.setAccessible(true);
        }
        all.put(next, new Vsync(r, d, Looper.myLooper()));
        return next++;
    }

    static synchronized void destroy(long id) { all.remove(id); }

    static void schedule(long id) {
        Vsync v;
        synchronized (Vsync.class) { v = all.get(id); }
        if (v == null) return;
        synchronized (v) {
            if (v.pending) return;
            v.pending = true;
        }
        long now = System.nanoTime(), at = (now / INTERVAL + 1) * INTERVAL;
        v.handler.sendMessageAtTime(Message.obtain(v.handler, v::fire), at / 1000000);
    }

    private static void fill(DisplayEventReceiver.VsyncEventData d, long now) {
        d.frameInterval = INTERVAL;
        d.preferredFrameTimelineIndex = 0;
        d.frameTimelinesLength = 1;
        d.frameTimelines[0].vsyncId = frame++;
        d.frameTimelines[0].expectedPresentationTime = now + 2 * INTERVAL;
        d.frameTimelines[0].deadline = now + INTERVAL;
    }

    static DisplayEventReceiver.VsyncEventData latest(long id) {
        Vsync v;
        synchronized (Vsync.class) { v = all.get(id); }
        DisplayEventReceiver.VsyncEventData d = v == null ? null : v.data.get();
        if (d != null) fill(d, System.nanoTime());
        return d;
    }

    private void fire() {
        synchronized (this) { pending = false; }
        DisplayEventReceiver r = receiver.get();
        DisplayEventReceiver.VsyncEventData d = data.get();
        if (r == null || d == null) return;
        long now = System.nanoTime();
        fill(d, now);
        try {
            dispatch.invoke(r, now, 0L, (int) frame);
        } catch (java.lang.reflect.InvocationTargetException e) {
            Throwable t = e.getCause();
            if (t instanceof RuntimeException) throw (RuntimeException) t;
            if (t instanceof Error) throw (Error) t;
            throw new RuntimeException(t);
        } catch (IllegalAccessException e) {
            throw new RuntimeException(e);
        }
    }
}
