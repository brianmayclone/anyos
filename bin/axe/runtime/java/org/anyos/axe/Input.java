package org.anyos.axe;

import android.content.res.Configuration;
import android.os.SystemClock;
import android.view.InputDevice;
import android.view.KeyCharacterMap;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.ViewRootImpl;
import android.view.inputmethod.EditorInfo;
import com.android.internal.inputmethod.IRemoteInputConnection;
import com.android.internal.inputmethod.InputConnectionCommandHeader;

/** Desktop events. The layout of each record is defined in protocol.h. */
final class Input {
    static final int POINTER = 1, KEY = 2, RESIZE = 3, CLOSE = 4, FOCUS = 5, SCROLL = 6, BACK = 7, TEXT = 8, CLIP = 9, NETWORK = 10, FILE = 11, ANSWER = 12, NEARBY = 14, OPEN = 16, NOTICE = 18;
    static volatile boolean pressing;
    private static Windows.Win captured;
    private static long down;
    static IRemoteInputConnection connection;

    /** Handle events of the desktop until the window is gone. */
    static void start(Runnable gone) {
        Thread t = new Thread(() -> {
            long[] e;
            while ((e = Host.next()) != null) {
                if (e[0] == ANSWER) {
                    // The main thread may be the one that waits for it.
                    Folders.answered((int) e[2], e[3] != 0, words(e), (int) e[4]);
                    continue;
                }
                final long[] event = e;
                while (Activities.main == null) SystemClock.sleep(5);
                Activities.main.post(() -> handle(event));
            }
            while (Activities.main == null) SystemClock.sleep(5);
            gone.run();
        }, "axe-input");
        t.setDaemon(true);
        t.start();
    }

    private static void handle(long[] e) {
        switch ((int) e[0]) {
            case POINTER: pointer((int) e[1], e[2], e[3]); break;
            case SCROLL: scroll(e[1], e[2], e[3]); break;
            case KEY: key((int) e[1], (int) e[2], (int) e[3], (int) e[4]); break;
            case TEXT: text((int) e[1]); break;
            case BACK: back(); break;
            case CLIP:
                Misc.clipboard.desktop(words(e));
                break;
            case FILE: Documents.chosen((int) e[2], (int) e[4], words(e), e[3] != 0); break;
            case OPEN: Documents.expect(e[1] == 2); break;
            case NOTICE: Notices.clicked((int) e[1]); break;
            case FOCUS: Activities.focus(e[1] != 0); break;
            case CLOSE: Activities.close(); break;
            case NEARBY: Wireless.news((int) e[2], e); break;
            case NETWORK: Network_.changed((int) e[1]); break;
            case RESIZE: resize((int) e[1], (int) e[2], Main.density); break;
        }
    }
    static void resize(int width, int height, int density) {
        if (Main.width == width && Main.height == height && Main.density == density) return;
        Main.width = width;
        Main.height = height;
        Main.density = density;
        Display.changed();
        Activities.reconfigured();
        Windows.resized();
    }

    /** The text behind an event. */
    private static String words(long[] e) {
        byte[] text = new byte[e.length - 5];
        for (int i = 0; i < text.length; i++) text[i] = (byte) e[i + 5];
        return new String(text, java.nio.charset.StandardCharsets.UTF_8);
    }

    private static void send(Windows.Win w, android.view.InputEvent e) {
        ViewRootImpl v = w == null ? null : Windows.view(w);
        if (v != null) v.dispatchInputEvent(e);
    }

    private static MotionEvent motion(int action, long at, float x, float y, int source) {
        MotionEvent.PointerProperties p = new MotionEvent.PointerProperties();
        p.id = 0;
        p.toolType = MotionEvent.TOOL_TYPE_FINGER;
        MotionEvent.PointerCoords c = new MotionEvent.PointerCoords();
        c.x = x;
        c.y = y;
        c.pressure = action == MotionEvent.ACTION_UP ? 0 : 1;
        c.size = 0.1f;
        return MotionEvent.obtain(at, SystemClock.uptimeMillis(), action, 1, new MotionEvent.PointerProperties[] {p},
                new MotionEvent.PointerCoords[] {c}, 0, 0, 1, 1, 0, 0, source, 0);
    }

    /** A drag takes over the pointer, the window sees its touch end. False: nothing is pressed. */
    static boolean release() {
        if (!pressing) return false;
        if (captured != null) send(captured, motion(MotionEvent.ACTION_CANCEL, down, 0, 0, InputDevice.SOURCE_TOUCHSCREEN));
        pressing = false;
        captured = null;
        return true;
    }

    /** Actions: 0 press, 1 release, 2 move. */
    private static void pointer(int action, float x, float y) {
        if (action != 0 && Drag.active()) {
            if (action == 1) Drag.drop(x, y);
            else Drag.move(x, y);
            return;
        }
        if (action == 0) {
            pressing = true;
            captured = Windows.hit(x, y);
            down = SystemClock.uptimeMillis();
            Ripples.pressed(captured);
        } else if (!pressing) return;
        if (captured != null) send(captured, motion(action, down, x - captured.frame.left, y - captured.frame.top,
                InputDevice.SOURCE_TOUCHSCREEN));
        if (action == 1) { pressing = false; captured = null; }
    }

    private static void scroll(float x, float y, float amount) {
        Windows.Win w = Windows.hit(x, y);
        if (w == null) return;
        MotionEvent.PointerProperties p = new MotionEvent.PointerProperties();
        p.id = 0;
        p.toolType = MotionEvent.TOOL_TYPE_MOUSE;
        MotionEvent.PointerCoords c = new MotionEvent.PointerCoords();
        c.x = x - w.frame.left;
        c.y = y - w.frame.top;
        c.setAxisValue(MotionEvent.AXIS_VSCROLL, amount);
        long now = SystemClock.uptimeMillis();
        send(w, MotionEvent.obtain(now, now, MotionEvent.ACTION_SCROLL, 1, new MotionEvent.PointerProperties[] {p},
                new MotionEvent.PointerCoords[] {c}, 0, 0, 1, 1, 0, 0, InputDevice.SOURCE_MOUSE, 0));
    }

    private static void key(int action, int code, int meta, int repeat) {
        long now = SystemClock.uptimeMillis();
        send(Windows.focused(), new KeyEvent(now, now, action, code, repeat, meta, KeyCharacterMap.VIRTUAL_KEYBOARD, 0,
                KeyEvent.FLAG_FROM_SYSTEM | KeyEvent.FLAG_VIRTUAL_HARD_KEY, InputDevice.SOURCE_KEYBOARD));
    }

    static void back() {
        key(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_BACK, 0, 0);
        key(KeyEvent.ACTION_UP, KeyEvent.KEYCODE_BACK, 0, 0);
    }

    private static void text(int point) {
        String s = new String(Character.toChars(point));
        IRemoteInputConnection c = connection;
        if (c != null) try {
            c.commitText(new InputConnectionCommandHeader(session(c)), s, 1);
            return;
        } catch (android.os.RemoteException e) { /* fall through to key events */ }
        KeyEvent[] events = KeyCharacterMap.load(KeyCharacterMap.VIRTUAL_KEYBOARD).getEvents(s.toCharArray());
        if (events != null) for (KeyEvent e : events) send(Windows.focused(), e);
        else send(Windows.focused(), new KeyEvent(SystemClock.uptimeMillis(), s, KeyCharacterMap.VIRTUAL_KEYBOARD, 0));
    }

    /** Stale command sessions are ignored by the framework. */
    private static int session(Object c) {
        try {
            java.lang.reflect.Field f = c.getClass().getDeclaredField("mCurrentSessionId");
            f.setAccessible(true);
            return ((java.util.concurrent.atomic.AtomicInteger) f.get(c)).get();
        } catch (ReflectiveOperationException e) {
            return 0;
        }
    }
    private Input() {}
}
