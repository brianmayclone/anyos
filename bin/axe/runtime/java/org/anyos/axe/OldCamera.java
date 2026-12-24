package org.anyos.axe;

import android.hardware.Camera;
import android.view.Surface;
import java.lang.reflect.Method;
import java.util.ArrayDeque;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.WeakHashMap;

/** Android's first camera interface, which many small apps still use. */
@SuppressWarnings("deprecation")
final class OldCamera extends Thread implements Pictures.User {
    private static final int ERROR = 1, SHUTTER = 2, FOCUS = 4, PREVIEW = 0x10, JPEG = 0x100, RAW = 0x80;
    private static final Map<Object, OldCamera> open = new WeakHashMap<>();
    private static final Method POST = post();

    private final Object weak;
    private final Map<String, String> settings = new LinkedHashMap<>();
    private final ArrayDeque<byte[]> buffers = new ArrayDeque<>();
    private Surface surface;
    private android.media.MediaRecorder recorder;
    private boolean ownSurface, running, closed, callbacks, ownBuffers;
    private int photos;

    private static Method post() {
        try {
            Method m = Camera.class.getDeclaredMethod("postEventFromNative", Object.class, int.class, int.class, int.class, Object.class);
            m.setAccessible(true);
            return m;
        } catch (NoSuchMethodException e) { throw new AssertionError(e); }
    }

    private OldCamera(Object weak) {
        super("camera");
        setDaemon(true);
        this.weak = weak;
        StringBuilder sizes = new StringBuilder();
        for (int[] s : Pictures.sizes()) sizes.append(sizes.length() == 0 ? "" : ",").append(s[0]).append('x').append(s[1]);
        String full = Pictures.SIZE[0] + "x" + Pictures.SIZE[1];
        String[] values = {"preview-size", full, "preview-size-values", sizes.toString(), "picture-size", full, "picture-size-values", sizes.toString(),
            "video-size", full, "video-size-values", sizes.toString(), "preferred-preview-size-for-video", full,
            "preview-format", "yuv420sp", "preview-format-values", "yuv420sp,yuv420p", "picture-format", "jpeg", "picture-format-values", "jpeg",
            "preview-frame-rate", "30", "preview-frame-rate-values", "15,30", "preview-fps-range", "15000,30000", "preview-fps-range-values", "(15000,30000),(30000,30000)",
            "jpeg-quality", "92", "jpeg-thumbnail-width", "0", "jpeg-thumbnail-height", "0", "jpeg-thumbnail-size-values", "0x0", "jpeg-thumbnail-quality", "90",
            "focus-mode", "fixed", "focus-mode-values", "fixed", "focal-length", "3.6", "horizontal-view-angle", "60", "vertical-view-angle", "45",
            "focus-distances", "0.5,1,Infinity", "whitebalance", "auto", "whitebalance-values", "auto", "antibanding", "auto", "antibanding-values", "auto",
            "max-num-focus-areas", "0", "max-num-metering-areas", "0", "max-num-detected-faces-hw", "0", "max-num-detected-faces-sw", "0",
            "exposure-compensation", "0", "max-exposure-compensation", "0", "min-exposure-compensation", "0", "exposure-compensation-step", "0",
            "zoom-supported", "false", "smooth-zoom-supported", "false", "video-snapshot-supported", "false", "video-stabilization-supported", "false",
            "auto-exposure-lock-supported", "false", "auto-whitebalance-lock-supported", "false", "recording-hint", "false"};
        for (int i = 0; i < values.length; i += 2) settings.put(values[i], values[i + 1]);
    }

    private static synchronized OldCamera of(Object camera) {
        OldCamera c = open.get(camera);
        if (c == null) throw new RuntimeException("Camera is being used after Camera.release() was called");
        return c;
    }

    // Called from camera.cpp
    static int count() { return 2; }
    static void info(int id, Object info) {
        if (id < 0 || id > 1) throw new RuntimeException("Fail to get camera info");
        Camera.CameraInfo i = (Camera.CameraInfo) info;
        i.facing = id;
        i.orientation = 0;
        i.canDisableShutterSound = true;
    }
    static int setup(Object camera, Object weak, int id) {
        if (id < 0 || id > 1) return -22;
        if (!Packages.granted.contains("android.permission.CAMERA")) return -13;
        try {
            // Its library brings its own functions as soon as the class is used.
            Pictures.replaceRecorder(Class.forName("android.media.MediaRecorder"));
        } catch (ClassNotFoundException e) { throw new AssertionError(e); }
        OldCamera c = new OldCamera(weak);
        synchronized (OldCamera.class) { open.put(camera, c); }
        c.start();
        return 0;
    }
    static void release(Object camera) {
        OldCamera c;
        synchronized (OldCamera.class) { c = open.remove(camera); }
        if (c != null) c.finish();
    }
    static void surface(Object camera, Object target) {
        OldCamera c = of(camera);
        synchronized (c) {
            if (c.ownSurface && c.surface != null) c.surface.release();
            c.ownSurface = target instanceof android.graphics.SurfaceTexture;
            c.surface = c.ownSurface ? new Surface((android.graphics.SurfaceTexture) target) : (Surface) target;
        }
    }
    static void preview(Object camera, boolean on) {
        OldCamera c = of(camera);
        synchronized (c) { c.running = on; c.notifyAll(); }
    }
    static int previewing(Object camera) { return of(camera).running ? 1 : 0; }
    static void callback(Object camera, boolean on, boolean own) {
        OldCamera c = of(camera);
        synchronized (c) { c.callbacks = on; c.ownBuffers = own; if (!own) c.buffers.clear(); }
    }
    static void buffer(Object camera, byte[] b, int type) {
        OldCamera c = of(camera);
        if (type == PREVIEW) synchronized (c) { c.buffers.add(b); }
    }
    static void record(Object camera, Object recorder) {
        if (camera == null) return;
        OldCamera c = of(camera);
        synchronized (c) { c.recorder = (android.media.MediaRecorder) recorder; }
    }
    static void focus(Object camera) { of(camera).tell(FOCUS, 1, null); }
    static void picture(Object camera, int what) {
        OldCamera c = of(camera);
        synchronized (c) { c.photos++; c.notifyAll(); }
    }
    static void set(Object camera, String text) {
        OldCamera c = of(camera);
        Map<String, String> next = new LinkedHashMap<>();
        for (String part : text.split(";")) {
            int at = part.indexOf('=');
            if (at > 0) next.put(part.substring(0, at), part.substring(at + 1));
        }
        synchronized (c) {
            for (String key : new String[] {"preview-size", "picture-size", "preview-format"}) {
                String value = next.get(key), all = c.settings.get(key + "-values");
                if (value != null && !("," + all + ",").contains("," + value + ",")) throw new RuntimeException("setParameters failed");
            }
            c.settings.putAll(next);
        }
    }
    static String parameters(Object camera) {
        OldCamera c = of(camera);
        StringBuilder out = new StringBuilder();
        synchronized (c) { for (Map.Entry<String, String> e : c.settings.entrySet()) out.append(out.length() == 0 ? "" : ";").append(e.getKey()).append('=').append(e.getValue()); }
        return out.toString();
    }

    private void tell(int what, int arg, Object data) {
        try { POST.invoke(null, weak, what, arg, 0, data); } catch (ReflectiveOperationException e) { android.util.Log.w("AXE", e); }
    }
    private synchronized void finish() { closed = true; notifyAll(); }
    @Override public void evicted() {
        synchronized (this) { if (closed) return; }
        finish();
        tell(ERROR, Camera.CAMERA_ERROR_EVICTED, null);
    }
    private synchronized int[] size(String key) {
        String[] parts = settings.get(key).split("x");
        return new int[] {Integer.parseInt(parts[0]), Integer.parseInt(parts[1])};
    }

    @Override public void run() {
        Pictures.take(this);
        long number = 0, window = 0, film = 0;
        Surface shown = null;
        while (true) {
            Surface target;
            boolean give, own, photo;
            synchronized (this) {
                while (!closed && !running && photos == 0) {
                    // A recorder that starts turns the preview on.
                    if (recorder != null && Pictures.recording()) running = true;
                    else try { wait(recorder != null ? 30 : 0); } catch (InterruptedException e) { closed = true; }
                }
                if (closed) break;
                target = surface;
                give = callbacks && running;
                own = ownBuffers;
            }
            long next = Pictures.next(number, 100);
            if (next < 0) {
                Pictures.over();
                boolean mine;
                synchronized (this) { mine = !closed; }
                finish();
                if (mine) tell(ERROR, next == Pictures.REFUSED ? Camera.CAMERA_ERROR_DISABLED : Camera.CAMERA_ERROR_SERVER_DIED, null);
                break;
            }
            if (next == 0) continue;
            number = next;
            int[] size = size("preview-size");
            if (target != shown) {
                Pictures.close(window);
                window = target == null || !target.isValid() ? 0 : Pictures.open(target);
                shown = target;
            }
            if (window != 0) Pictures.paint(window, size[0], size[1], 1, System.nanoTime());
            if (Pictures.recording() != (film != 0)) film = film(film);
            if (film != 0) Pictures.paint(film, (int) (Pictures.size(film) >> 32) & ~1, (int) Pictures.size(film) & ~1, 1, System.nanoTime());
            if (give) frame(size, own);
            synchronized (this) {
                photo = photos > 0;
                if (photo) { photos--; running = false; }
            }
            if (photo) {
                int[] full = size("picture-size");
                tell(SHUTTER, 0, null);
                tell(RAW, 0, null);
                int quality;
                try { quality = Integer.parseInt(settings.get("jpeg-quality")); } catch (NumberFormatException e) { quality = 92; }
                tell(JPEG, 0, Pictures.jpeg(full[0], full[1], quality));
            }
        }
        Pictures.close(film);
        Pictures.close(window);
        synchronized (this) { if (ownSurface && surface != null) surface.release(); }
        Pictures.release(this);
    }

    /** Open the surface of a recorder that runs, or let go of it. */
    private long film(long before) {
        Pictures.close(before);
        android.media.MediaRecorder to;
        synchronized (this) { to = recorder; }
        if (before != 0 || to == null) return 0;
        try { return Pictures.open(to.getSurface()); } catch (IllegalStateException e) { return 0; }
    }

    private void frame(int[] size, boolean own) {
        byte[] data = null;
        if (own) synchronized (this) { if ((data = buffers.poll()) == null) return; }
        byte[] now = Pictures.bytes(size[0], size[1], "yuv420p".equals(settings.get("preview-format")));
        if (now == null) return;
        if (data == null) data = now;
        else if (data.length >= now.length) System.arraycopy(now, 0, data, 0, now.length);
        else return;
        tell(PREVIEW, 0, data);
    }
}
