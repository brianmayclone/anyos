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
                android.graphics.BLASTBufferQueue.class, android.view.DisplayEventReceiver.class})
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
    /** Connect to the desktop. Returns false when no window is attached. */
    static native boolean connect();
    /** Block for the next desktop event. Null after the desktop closed. */
    static native long[] next();
    static native void send(int type, byte[] data);
    static native void setRoot(long layer);

    static final int TITLE = 2, TOAST = 3, OPEN_URL = 4, CLIPBOARD = 5, IME = 6, READY = 7, FAILED = 8, ICON = 9, ORIENTATION = 10;

    static void send(int type, String text) {
        send(type, text.getBytes(java.nio.charset.StandardCharsets.UTF_8));
    }
    private Host() {}
}
