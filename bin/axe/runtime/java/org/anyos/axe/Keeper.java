package org.anyos.axe;

import android.system.Os;
import android.system.OsConstants;
import android.util.Log;
import java.io.FileDescriptor;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;

/** In the services that all apps share: the way to the program that keeps them running. */
final class Keeper {
    private static final int EVENT = 32, MESSAGES = 17, WAKE = 21;
    private static FileDescriptor out;

    private static FileDescriptor file(String name) throws ReflectiveOperationException {
        String number = System.getenv(name);
        if (number == null) return null;
        FileDescriptor f = new FileDescriptor();
        FileDescriptor.class.getDeclaredMethod("setInt$", int.class).invoke(f, Integer.parseInt(number));
        return f;
    }

    static void open() {
        try {
            out = file("AXE_OUT_FD");
            FileDescriptor in = file("AXE_IN_FD");
            if (in == null) return;
            Thread t = new Thread(() -> listen(in), "axe-keeper");
            t.setDaemon(true);
            t.start();
        } catch (ReflectiveOperationException e) {
            Log.w("AXE", "keeper", e);
        }
    }

    private static void listen(FileDescriptor in) {
        ByteBuffer event = ByteBuffer.allocateDirect(EVENT).order(ByteOrder.LITTLE_ENDIAN);
        try {
            while (true) {
                if (Os.read(in, event) <= 0) break;
                if (event.hasRemaining()) continue;
                int type = event.getInt(0), value = event.getInt(4);
                event.clear();
                if (type == Input.NETWORK) Activities.main.post(() -> Network_.changed(value));
                else if (type == MESSAGES) Push.changed(value != 0);
            }
        } catch (android.system.ErrnoException | java.io.InterruptedIOException e) {
            Log.w("AXE", "keeper", e);
        }
        // Nobody starts apps any more, so there is no reason to stay.
        Log.i("AXE", "AXE_KEEPER gone");
        Gate.alone();
    }

    /** A message has arrived for an app that is closed. */
    static synchronized void wake(String app) {
        if (out == null) return;
        byte[] name = app.getBytes(StandardCharsets.UTF_8);
        ByteBuffer b = ByteBuffer.allocateDirect(8 + name.length).order(ByteOrder.LITTLE_ENDIAN);
        b.putInt(WAKE).putInt(name.length).put(name).flip();
        try {
            while (b.hasRemaining()) Os.write(out, b);
        } catch (android.system.ErrnoException | java.io.InterruptedIOException e) {
            Log.w("AXE", "keeper", e);
        }
    }
    private Keeper() {}
}
