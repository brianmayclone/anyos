package org.anyos.axe;

import android.content.res.Configuration;
import android.graphics.Point;
import android.graphics.Rect;
import android.os.Bundle;
import android.os.IBinder;
import android.util.MergedConfiguration;
import android.view.*;
import android.window.ClientWindowFrames;
import android.window.WindowContextInfo;
import java.util.ArrayList;
import java.util.List;

/** Window placement for the one app on this display. */
final class Windows {
    static final class Win {
        final IWindow client;
        final IBinder token;
        WindowManager.LayoutParams attrs;
        SurfaceControl surface, dim;
        final Rect frame = new Rect();
        int visibility = View.VISIBLE, width, height;
        boolean shown;
        final long order = ++sequence;
        Win(IWindow c, WindowManager.LayoutParams a) {
            client = c;
            token = a.token;
            attrs = new WindowManager.LayoutParams();
            attrs.copyFrom(a);
        }
    }
    private static long sequence;
    private static final ArrayList<Win> windows = new ArrayList<>();
    private static final SurfaceSession session = new SurfaceSession();
    private static SurfaceControl root;
    /** Behind a dialog of the services, which have no window of an app below it. */
    private static SurfaceControl backdrop;
    private static final WindowLayout layout = new WindowLayout();
    private static Win focused;
    private static java.lang.reflect.Field windowField, rootsField;

    static void install() {
        // Windows draw in software until a graphics driver is connected.
        android.view.ThreadedRenderer.sRendererEnabled = false;
        root = new SurfaceControl.Builder(session).setName("desktop").setContainerLayer().setCallsite("AXE").build();
        Host.setRoot(root.mNativeObject);
        try (SurfaceControl.Transaction t = new SurfaceControl.Transaction()) { t.show(root).apply(); }
        Services.add("android.view.IWindowSession", new Session());
        Services.add("android.view.IWindowManager", new Manager());
    }

    static synchronized Win find(IWindow w) {
        for (Win x : windows) if (x.client.asBinder() == w.asBinder()) return x;
        return null;
    }

    static InsetsState insets() {
        InsetsState s = new InsetsState();
        s.setDisplayFrame(new Rect(0, 0, Main.width, Main.height));
        return s;
    }

    /** The window that this one belongs to, or itself. */
    private static Win parent(Win w) {
        for (Win p : windows) if (p != w && p.client.asBinder() == w.token) return p;
        return w;
    }

    /**
     * Order by window type, then by activity, then by creation. The main window
     * of an activity is below its dialogs, also if one was opened first. Popups
     * are right above the window that they belong to, videos below it.
     */
    private static long rank(Win w) {
        int type = w.attrs.type;
        if (type >= WindowManager.LayoutParams.FIRST_SYSTEM_WINDOW) return (1L << 60) + w.order;
        Win main = w;
        for (int depth = 0; depth < 8 && parent(main) != main; depth++) main = parent(main);
        Activities.Record r = Activities.find(main.token);
        long index = r == null ? 1000 : Activities.stack.indexOf(r) + 1;
        long place = main.attrs.type == WindowManager.LayoutParams.TYPE_BASE_APPLICATION ? 0 : main.order;
        long part = main == w ? 1L << 24 : type == WindowManager.LayoutParams.TYPE_APPLICATION_MEDIA ? 0
                : type == WindowManager.LayoutParams.TYPE_APPLICATION_MEDIA_OVERLAY ? 1L << 23 : 1L << 25;
        return (index << 50) + (place << 26) + part + (main == w ? 0 : w.order);
    }

    static synchronized void refresh() {
        ArrayList<Win> order = new ArrayList<>(windows);
        order.sort((a, b) -> Long.compare(rank(a), rank(b)));
        try (SurfaceControl.Transaction t = new SurfaceControl.Transaction()) {
            int z = 10;
            Win top = null;
            boolean awake = false;
            if (Partner.inside()) {
                if (backdrop == null) backdrop = new SurfaceControl.Builder(session).setName("backdrop").setColorLayer()
                        .setParent(root).setCallsite("AXE").build();
                float shade = Display.configuration().isNightModeActive() ? 0.13f : 0.8f;
                t.setLayer(backdrop, 1).setColor(backdrop, new float[] {shade, shade, shade})
                        .setWindowCrop(backdrop, Main.width, Main.height).show(backdrop);
            }
            for (Win w : order) {
                if (w.surface == null) continue;
                Activities.Record r = Activities.find(w.token);
                boolean visible = w.visibility == View.VISIBLE
                        && (r == null || r.state == Activities.State.RESUMED || r.state == Activities.State.PAUSING);
                z += 10;
                // The surface of a raised window also holds its shadow around the frame.
                Rect shadow = w.attrs.surfaceInsets;
                t.setLayer(w.surface, z).setPosition(w.surface, w.frame.left - shadow.left, w.frame.top - shadow.top)
                        .setAlpha(w.surface, w.attrs.alpha).setVisibility(w.surface, visible);
                awake |= visible && (w.attrs.flags & WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON) != 0;
                boolean dim = visible && (w.attrs.flags & WindowManager.LayoutParams.FLAG_DIM_BEHIND) != 0;
                if (dim && w.dim == null) w.dim = new SurfaceControl.Builder(session).setName("dim").setColorLayer()
                        .setParent(root).setCallsite("AXE").build();
                if (w.dim != null) t.setLayer(w.dim, z - 1).setColor(w.dim, new float[] {0, 0, 0})
                        .setAlpha(w.dim, w.attrs.dimAmount).setWindowCrop(w.dim, Main.width, Main.height)
                        .setVisibility(w.dim, dim);
                if (visible && (w.attrs.flags & WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE) == 0
                        && w.attrs.type != WindowManager.LayoutParams.TYPE_TOAST) top = w;
            }
            t.apply();
            Awake.window(awake);
            if (top != focused) {
                Win old = focused;
                focused = top;
                if (old != null) focus(old, false);
                if (top != null) focus(top, true);
            }
        }
    }

    private static void focus(Win w, boolean on) {
        ViewRootImpl v = view(w);
        if (v != null) v.windowFocusChanged(on);
    }

    static ViewRootImpl view(Win w) {
        try {
            if (windowField == null) {
                windowField = ViewRootImpl.class.getDeclaredField("mWindow");
                rootsField = WindowManagerGlobal.class.getDeclaredField("mRoots");
                windowField.setAccessible(true);
                rootsField.setAccessible(true);
            }
            for (Object v : ((ArrayList<?>) rootsField.get(WindowManagerGlobal.getInstance())).toArray())
                if (((IWindow) windowField.get(v)).asBinder() == w.client.asBinder()) return (ViewRootImpl) v;
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException(e);
        }
        return null;
    }

    static synchronized Win focused() { return focused; }
    static synchronized List<Win> all() { return new ArrayList<>(windows); }
    static SurfaceControl root() { return root; }

    /** The topmost touchable window at a point. Modal windows take all input. */
    static synchronized Win hit(float x, float y) {
        ArrayList<Win> order = new ArrayList<>(windows);
        order.sort((a, b) -> Long.compare(rank(b), rank(a)));
        for (Win w : order) {
            if (w.surface == null || w.visibility != View.VISIBLE) continue;
            if ((w.attrs.flags & WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE) != 0) continue;
            if (w.frame.contains((int) x, (int) y)) return w;
            if ((w.attrs.flags & WindowManager.LayoutParams.FLAG_WATCH_OUTSIDE_TOUCH) != 0) outside(w, x, y);
            if ((w.attrs.flags & (WindowManager.LayoutParams.FLAG_NOT_TOUCH_MODAL
                    | WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE)) == 0) return w;
        }
        return null;
    }

    private static void outside(Win w, float x, float y) {
        if (!Input.pressing) return;
        ViewRootImpl v = view(w);
        long now = android.os.SystemClock.uptimeMillis();
        if (v != null) v.dispatchInputEvent(MotionEvent.obtain(now, now, MotionEvent.ACTION_OUTSIDE,
                x - w.frame.left, y - w.frame.top, 0));
    }

    static void resized() {
        ArrayList<Win> all;
        synchronized (Windows.class) { all = new ArrayList<>(windows); }
        for (Win w : all) try {
            ClientWindowFrames f = new ClientWindowFrames();
            place(w, f);
            Configuration c = Display.configuration();
            w.client.resized(f, true, new MergedConfiguration(c, new Configuration()), insets(), true, false, 0, 0, false);
        } catch (android.os.RemoteException e) { /* closed */ }
    }

    private static void place(Win w, ClientWindowFrames out) {
        Rect bounds = new Rect(0, 0, Main.width, Main.height);
        for (Win p : windows) if (p.client.asBinder() == w.token) out.attachedFrame = new Rect(p.frame);
        layout.computeFrames(w.attrs, insets(), new Rect(-100000, -100000, 100000, 100000), bounds,
                android.app.WindowConfiguration.WINDOWING_MODE_FULLSCREEN, w.width, w.height,
                WindowInsets.Type.defaultVisible(), 1f, out);
        w.frame.set(out.frame);
    }

    static final class Session {
        private final java.util.Map<IBinder, IWindowId> ids = new java.util.WeakHashMap<>();
        synchronized IWindowId getWindowId(IBinder window) {
            return ids.computeIfAbsent(window, w -> Services.bind(IWindowId.class, new Object()));
        }
        int addToDisplayAsUser(IWindow c, WindowManager.LayoutParams a, int visibility, int display, int user, int types,
                InputChannel input, InsetsState state, InsetsSourceControl.Array controls, Rect attached, float[] scale) {
            Win w = new Win(c, a);
            w.visibility = visibility;
            synchronized (Windows.class) {
                windows.add(w);
                attached.set(0, 0, -1, -1);
                for (Win p : windows) if (p.client.asBinder() == a.token) attached.set(p.frame);
            }
            if (input != null) {
                // Events arrive through dispatchInputEvent. The view root still
                // expects a connected channel.
                InputChannel[] pair = InputChannel.openInputChannelPair("AXE");
                pair[1].copyTo(input);
                pair[1].dispose();
            }
            state.set(insets());
            scale[0] = 1f;
            return WindowManagerGlobal.ADD_OKAY | WindowManagerGlobal.ADD_FLAG_IN_TOUCH_MODE
                    | WindowManagerGlobal.ADD_FLAG_APP_VISIBLE;
        }
        int addToDisplayWithoutInputChannel(IWindow c, WindowManager.LayoutParams a, int visibility, int display,
                InsetsState state, Rect attached, float[] scale) {
            return addToDisplayAsUser(c, a, visibility, display, 0, 0, null, state, null, attached, scale);
        }
        int relayout(IWindow c, WindowManager.LayoutParams a, int width, int height, int visibility, int flags, int seq,
                int sync, ClientWindowFrames frames, MergedConfiguration config, SurfaceControl out, InsetsState state,
                InsetsSourceControl.Array controls, Bundle bundle) {
            Win w = find(c);
            if (w == null) throw new IllegalArgumentException("window is not attached");
            int result = 0;
            synchronized (Windows.class) {
                if (a != null) w.attrs.copyFrom(a);
                w.width = width;
                w.height = height;
                w.visibility = visibility;
                int oldWidth = w.frame.width(), oldHeight = w.frame.height();
                place(w, frames);
                if (visibility == View.VISIBLE) {
                    if (!w.shown) {
                        result |= WindowManagerGlobal.RELAYOUT_RES_FIRST_TIME;
                        Textures.watch(view(w));
                        Layers.watch(view(w));
                        calmFocus(view(w));
                    }
                    w.shown = true;
                    Point size = new Point();
                    WindowLayout.computeSurfaceSize(w.attrs, new Rect(0, 0, Main.width, Main.height), width, height,
                            w.frame, false, size);
                    if (w.surface == null || oldWidth != w.frame.width() || oldHeight != w.frame.height()) {
                        if (w.surface != null) drop(w.surface);
                        w.surface = new SurfaceControl.Builder(session).setName(String.valueOf(w.attrs.getTitle()))
                                .setBLASTLayer().setParent(root).setFormat(w.attrs.format)
                                .setBufferSize(size.x, size.y).setCallsite("AXE").build();
                        result |= WindowManagerGlobal.RELAYOUT_RES_SURFACE_CHANGED;
                    }
                    out.copyFrom(w.surface, "AXE");
                } else {
                    w.shown = false;
                    if (w.surface != null) drop(w.surface);
                    w.surface = null;
                    out.release();
                }
            }
            config.setConfiguration(Display.configuration(), new Configuration());
            state.set(insets());
            refresh();
            return result;
        }
        void relayoutAsync(IWindow c, WindowManager.LayoutParams a, int width, int height, int visibility, int flags,
                int seq, int sync) {
            Win w = find(c);
            if (w == null) return;
            synchronized (Windows.class) {
                if (a != null) w.attrs.copyFrom(a);
                w.width = width;
                w.height = height;
                w.visibility = visibility;
                place(w, new ClientWindowFrames());
            }
            refresh();
        }
        void finishDrawing(IWindow c, SurfaceControl.Transaction t, int seq) { if (t != null) t.apply(); }
        void remove(IBinder token) {
            Win w = find(IWindow.Stub.asInterface(token));
            if (w == null) return;
            synchronized (Windows.class) {
                windows.remove(w);
                if (w.surface != null) drop(w.surface);
                if (w.dim != null) drop(w.dim);
                w.surface = null;
                if (focused == w) focused = null;
            }
            refresh();
            Drag.closed(w);
        }
        IBinder performDrag(IWindow c, int flags, SurfaceControl shadow, int source, int device, int pointer, float x, float y, float dx, float dy,
                android.content.ClipData data) {
            return Drag.start(flags, shadow, x, y, dx, dy, data);
        }
        void reportDropResult(IWindow c, boolean taken) { Drag.report(c, taken); }
        void cancelDragAndDrop(IBinder token, boolean skipAnimation) { Drag.cancel(token); }
        void dragRecipientEntered(IWindow c) {}
        void dragRecipientExited(IWindow c) {}
        boolean cancelDraw(IWindow c) { return false; }
        boolean outOfMemory(IWindow c) { return false; }
        boolean performHapticFeedback(int effect, boolean always, boolean ime) { return false; }
        void performHapticFeedbackAsync(int effect, boolean always, boolean ime) {}
    }

    /**
     * With a keyboard Android frames the view that has the focus. A view that
     * fills the whole window, as in Flutter apps and games, needs no frame: it
     * would be drawn around the window as soon as somebody types.
     */
    private static void calmFocus(android.view.ViewRootImpl root) {
        View top = root == null ? null : root.getView();
        if (top == null) return;
        top.getViewTreeObserver().addOnGlobalFocusChangeListener((before, now) -> {
            View all = now == null ? null : now.getRootView();
            if (all != null && now.getWidth() >= all.getWidth() && now.getHeight() >= all.getHeight())
                now.setDefaultFocusHighlightEnabled(false);
        });
    }

    private static void drop(SurfaceControl s) {
        try (SurfaceControl.Transaction t = new SurfaceControl.Transaction()) { t.remove(s).apply(); }
    }

    static final class Manager {
        private final IWindowSession local = Services.local(IWindowSession.class);
        IWindowSession openSession(IWindowSessionCallback c) { return local; }
        boolean isInTouchMode(int display) { return true; }
        boolean hasNavigationBar(int display) { return false; }
        boolean getWindowInsets(int display, IBinder token, InsetsState out) { out.set(insets()); return false; }
        WindowContextInfo attachWindowContextToDisplayArea(android.app.IApplicationThread a, IBinder t, int type, int display, Bundle o) {
            return attachWindowContextToDisplayContent(a, t, display);
        }
        WindowContextInfo attachWindowContextToDisplayContent(android.app.IApplicationThread a, IBinder t, int display) {
            return new WindowContextInfo(Display.configuration(), display);
        }
        WindowContextInfo attachWindowContextToWindowToken(android.app.IApplicationThread a, IBinder t, IBinder window) {
            return attachWindowContextToDisplayContent(a, t, 0);
        }
        void getInitialDisplaySize(int d, Point p) { p.set(Main.width, Main.height); }
        void getBaseDisplaySize(int d, Point p) { p.set(Main.width, Main.height); }
        int getInitialDisplayDensity(int d) { return Main.density; }
        int getBaseDisplayDensity(int d) { return Main.density; }
        float getAnimationScale(int which) { return 1f; }
        float[] getAnimationScales() { return new float[] {1f, 1f, 1f}; }
        float getCurrentAnimatorScale() { return 1f; }
    }
    private Windows() {}
}
