package org.anyos.axe;

import android.content.ClipData;
import android.content.ClipDescription;
import android.os.Binder;
import android.os.IBinder;
import android.view.DragEvent;
import android.view.IWindow;
import android.view.MotionEvent;
import android.view.SurfaceControl;
import android.view.View;
import android.view.ViewRootImpl;
import java.util.List;

/** Drag and drop between the windows of the app. The picture follows the pointer until it is let go. */
final class Drag {
    private static IBinder token;
    private static SurfaceControl picture;
    private static ClipData data;
    private static List<Windows.Win> windows;
    private static Windows.Win over, target;
    private static float left, top;

    static synchronized boolean active() { return token != null; }

    /** The window server takes the pointer away from the window that starts. Null: refused. */
    static synchronized IBinder start(int flags, SurfaceControl shadow, float x, float y, float dx, float dy, ClipData clip) {
        if (token != null || !Input.release()) return null;
        token = new Binder();
        data = clip;
        left = dx;
        top = dy;
        picture = new SurfaceControl(shadow, "AXE");
        windows = Windows.all();
        try (SurfaceControl.Transaction t = new SurfaceControl.Transaction()) {
            t.reparent(picture, Windows.root()).setLayer(picture, Integer.MAX_VALUE)
                    .setAlpha(picture, (flags & View.DRAG_FLAG_OPAQUE) != 0 ? 1 : .7f)
                    .setPosition(picture, x - left, y - top).show(picture).apply();
        }
        for (Windows.Win w : windows) send(w, DragEvent.ACTION_DRAG_STARTED, x, y, null, false);
        return token;
    }

    static synchronized void move(float x, float y) {
        if (token == null || target != null) return;
        try (SurfaceControl.Transaction t = new SurfaceControl.Transaction()) { t.setPosition(picture, x - left, y - top).apply(); }
        Windows.Win w = Windows.hit(x, y);
        if (!windows.contains(w)) w = null;  // Opened later, it never heard of this drag.
        if (over != null && over != w) send(over, DragEvent.ACTION_DRAG_EXITED, 0, 0, null, false);
        over = w;
        if (w != null) send(w, DragEvent.ACTION_DRAG_LOCATION, x, y, null, false);
    }

    static synchronized void drop(float x, float y) {
        if (token == null || target != null) return;
        move(x, y);
        if (over == null || Windows.view(over) == null) { end(false); return; }
        target = over;
        send(target, DragEvent.ACTION_DROP, x, y, data, false);
    }

    /** The answer of a window to the drop. */
    static synchronized void report(IWindow window, boolean taken) {
        if (target != null && target.client.asBinder() == window.asBinder()) end(taken);
    }

    static synchronized void cancel(IBinder which) { if (token != null && token == which) end(false); }

    /** A window is gone. */
    static synchronized void closed(Windows.Win w) {
        if (token == null) return;
        if (over == w) over = null;
        if (target == w) end(false);
    }

    private static void end(boolean taken) {
        List<Windows.Win> all = windows;
        try (SurfaceControl.Transaction t = new SurfaceControl.Transaction()) { t.remove(picture).apply(); }
        token = null;
        picture = null;
        data = null;
        windows = null;
        over = target = null;
        for (Windows.Win w : all) send(w, DragEvent.ACTION_DRAG_ENDED, 0, 0, null, taken);
    }

    private static void send(Windows.Win w, int action, float x, float y, ClipData clip, boolean result) {
        ViewRootImpl v = Windows.view(w);
        if (v == null) return;
        ClipDescription about = action == DragEvent.ACTION_DRAG_STARTED && data != null ? data.getDescription() : null;
        boolean place = action != DragEvent.ACTION_DRAG_ENDED && action != DragEvent.ACTION_DRAG_EXITED;
        v.dispatchDragEvent(DragEvent.obtain(action, place ? x - w.frame.left : 0, place ? y - w.frame.top : 0, 0, 0,
                null, about, clip, null, null, result));
    }
    private Drag() {}
}
