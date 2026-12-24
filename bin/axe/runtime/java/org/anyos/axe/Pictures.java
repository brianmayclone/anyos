package org.anyos.axe;

import android.graphics.ImageFormat;
import android.graphics.Rect;
import android.view.Surface;
import java.util.ArrayList;
import java.util.List;

/** The pictures of the camera. One user at a time, as with a real camera. */
final class Pictures {
    static final int REFUSED = -1, ENDED = -2, NONE = -3;
    static final int BLOB = 0x21, YUV = 0x23;
    /** The size of the pictures, null without a camera. */
    static final int[] SIZE = size();

    interface User { /** Somebody else uses the camera now. */ void evicted(); }

    private static User user;
    private static boolean on;
    private static int turn;

    static native void want(boolean on);
    /** Wait for a picture after the given one: its number, 0 if there is none yet, or why there is none. */
    static native long next(long after, int ms);
    static native byte[] bytes(int w, int h, boolean yv12);
    static native long open(Surface s);
    static native void close(long window);
    static native int format(long window);
    static native long size(long window);
    static native boolean paint(long window, int w, int h, int format, long time);
    static native boolean photo(long window, byte[] jpeg, int room, long time);
    /** A MediaRecorder runs. */
    static native boolean recording();
    static native void replace();
    static native void replaceRecorder(Class<?> recorder);

    private static int[] size() {
        String text = System.getenv("AXE_CAMERA");
        if (text == null || !text.matches("[1-9][0-9]{1,3}x[1-9][0-9]{1,3}")) return null;
        String[] parts = text.split("x");
        return new int[] {Integer.parseInt(parts[0]) & ~1, Integer.parseInt(parts[1]) & ~1};
    }

    static void take(User next) {
        User before;
        synchronized (Pictures.class) {
            before = user == next ? null : user;
            user = next;
            turn++;
            if (!on) want(on = true);
        }
        if (before != null) before.evicted();
    }

    /** The camera stays on for a moment. Apps close and open it when they turn or change the lens. */
    static synchronized void release(User who) {
        if (user != who) return;
        user = null;
        final int mine = ++turn;
        Thread t = new Thread(() -> {
            android.os.SystemClock.sleep(1500);
            synchronized (Pictures.class) { if (turn == mine && on) want(on = false); }
        }, "camera off");
        t.setDaemon(true);
        t.start();
    }

    /** After a refusal the next user asks again. */
    static synchronized void over() { on = false; }

    /** Sizes that apps look for, up to the size of the camera. */
    static List<int[]> sizes() {
        List<int[]> out = new ArrayList<>();
        out.add(SIZE);
        for (int[] s : new int[][] {{1920, 1080}, {1280, 960}, {1280, 720}, {960, 720}, {800, 600}, {640, 480}, {640, 360}, {352, 288}, {320, 240}, {176, 144}})
            if (s[0] <= Math.max(640, SIZE[0]) && s[1] <= Math.max(480, SIZE[1]) && !(s[0] == SIZE[0] && s[1] == SIZE[1])) out.add(s);
        return out;
    }

    static int room() { return Math.max(1 << 20, SIZE[0] * SIZE[1] * 3); }

    static byte[] jpeg(int w, int h, int quality) {
        byte[] nv21 = bytes(w, h, false);
        if (nv21 == null) return null;
        java.io.ByteArrayOutputStream out = new java.io.ByteArrayOutputStream();
        boolean ok = new android.graphics.YuvImage(nv21, ImageFormat.NV21, w, h, null)
                .compressToJpeg(new Rect(0, 0, w, h), Math.max(1, Math.min(100, quality)), out);
        return ok ? out.toByteArray() : null;
    }
}
