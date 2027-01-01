package org.anyos.axe;

import android.graphics.Rect;
import android.view.Surface;

/** Native side of the desktop connection. */
final class Host {
    static { System.load("/system/lib64/libaxe.so"); }

    private static native void bind();
    private static native void stub(Class<?> type, String name, String signature);
    static native void size(int width, int height);

    static void install() {
        for (Class<?> c : new Class<?>[] {android.view.SurfaceControl.class, android.view.SurfaceSession.class,
                android.graphics.BLASTBufferQueue.class})
            for (java.lang.reflect.Method m : c.getDeclaredMethods()) {
                if (!java.lang.reflect.Modifier.isNative(m.getModifiers())) continue;
                StringBuilder s = new StringBuilder("(");
                for (Class<?> p : m.getParameterTypes()) s.append(dalvik(p));
                stub(c, m.getName(), s.append(')').append(dalvik(m.getReturnType())).toString());
            }
        bind();
    }
    private static String dalvik(Class<?> c) {
        return java.lang.invoke.MethodType.methodType(c).toMethodDescriptorString().substring(2);
    }
    /** Whether the code of Android that was translated in advance is in use. */
    static native boolean prepared();
    /** Connect to the desktop. Returns false when no window is attached. */
    static native boolean connect();
    /** In the services that all apps share: use this window from now on, or none. */
    static native void attach(int window);
    static native void detach();
    /** Ask the desktop for a window of those services. */
    static native boolean partnerWindow();
    /** Block for the next desktop event. Null after the desktop closed. */
    static native long[] next();
    static native void send(int type, byte[] data);
    static native void setRoot(long layer);
    /** An object that is only a name. Java sees it like one of another process. */
    static native android.os.IBinder token();
    /** Offer an object to the other processes of the app. */
    static native void offer(android.os.IBinder object);
    /** What the first process of the app offers. Null in that one. */
    static native android.os.IBinder parent();
    /** Offer an object to other containers. */
    static native void offerPeers(android.os.IBinder object);
    /** What the container at the other end of a socket offers. Its calls arrive as this user. */
    static native android.os.IBinder peer(int socket, int user);
    /** A new connection to the services that all apps share, or -1. */
    static native int partner();
    /** In those services: the next app. Its name, and as files the connection and the package. */
    static native Object[] accept();
    static native void close(int file);
    /** Start another process of the app, with a stream for its windows if wanted. */
    static native int spawn(String process, boolean isolated, boolean window);
    /** Show the windows of this process, 0 for the first one. */
    static native void front(int process);
    /** Use this name server, 0 for none. */
    static native void network(int server);
    /** Whether the app may ask for the microphone. */
    static native void mayRecord(boolean yes);
    /** If the app ends now, it wants to start again: it has asked for an activity that is not there yet. */
    static native void restart(boolean wanted, int width, int height, byte[] request);
    /** A further process made this request. True if it has ended the app to start it with that. */
    static native boolean order(byte[] request);
    /** The request that led to this start. Null for a normal start. */
    static native byte[] ordered();

    static final int TITLE = 2, TOAST = 3, OPEN_URL = 4, CLIPBOARD = 5, IME = 6, READY = 7, FAILED = 8, ICON = 9, ORIENTATION = 10,
            PICK = 12, OPENS = 13, FOLDER = 15, NEARBY = 17, NOTIFY = 18, SHARED = 19, AWAKE = 22, WEB_TEXT = 24;
    /** The text of FAILED when only the web view was missing. */
    static final String NO_WEB_VIEW = "no web view";

    static void send(int type, String text) {
        send(type, text.getBytes(java.nio.charset.StandardCharsets.UTF_8));
    }
    /** Keep oversized clips local. The desktop rejects oversized messages by
     * closing the connection, and a partial UTF-8 payload is never a copy. */
    static boolean copyToDesktop(CharSequence text) {
        final int limit = 1 << 20;
        if (text.length() > limit) return false;
        byte[] bytes = text.toString().getBytes(java.nio.charset.StandardCharsets.UTF_8);
        if (bytes.length > limit) return false;
        send(CLIPBOARD, bytes);
        return true;
    }

    private static boolean described;
    /** Name and icon for the window and the Dock. */
    /** For the installer: also the kinds of files the app can open. */
    static void introduce(android.content.Context app) {
        describe(app);
        accepted();
    }
    static void accepted() {
        send(OPENS, Documents.viewable() + "\n" + Documents.takes(android.content.Intent.ACTION_SEND) + "\n" + Documents.takes(android.content.Intent.ACTION_SEND_MULTIPLE)
                + "\n" + Documents.viewableTypes());
    }
    static void describe() {
        if (described) return;
        described = true;
        describe(android.app.ActivityThread.currentApplication());
    }
    static void describe(android.content.Context app) {
        send(TITLE, String.valueOf(app.getApplicationInfo().loadLabel(app.getPackageManager())));
        if (app.getApplicationInfo().icon == 0) return; // Android's picture for "no icon" tells nobody anything
        try {
            final int edge = 128;
            android.graphics.Bitmap b = android.graphics.Bitmap.createBitmap(edge, edge, android.graphics.Bitmap.Config.ARGB_8888);
            android.graphics.drawable.Drawable d = app.getApplicationInfo().loadIcon(app.getPackageManager());
            d.setBounds(0, 0, edge, edge);
            d.draw(new android.graphics.Canvas(b));
            int[] p = new int[edge * edge];
            b.getPixels(p, 0, edge, 0, 0, edge, edge);
            java.nio.ByteBuffer bytes = java.nio.ByteBuffer.allocate(p.length * 4).order(java.nio.ByteOrder.LITTLE_ENDIAN);
            bytes.asIntBuffer().put(p);
            send(ICON, bytes.array());
        } catch (RuntimeException e) {
            android.util.Log.w("AXE", "AXE_NO_ICON", e);
        }
    }
    private Host() {}
}
