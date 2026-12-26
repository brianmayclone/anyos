package org.anyos.axe;

import android.util.Log;

/**
 * The window of the services that all apps share. It belongs to the desktop and
 * not to the app that asks: what the user types there is not for the app.
 * It comes when there is something to show, and goes after that.
 */
final class Screen {
    private static final long WAIT_MS = 20_000;
    private static boolean shown;
    /** While this file is open, the window stays. */
    private static int life = -1;
    private static final Runnable late = () -> {
        if (shown()) return;
        Log.w("AXE", "AXE_NO_SCREEN");
        Activities.dismiss(null);
    };

    /** Apps often ask for the next step right after a result, so the window waits a moment for it. */
    private static final long REST_MS = 700;
    private static boolean ending;
    private static final Runnable end = () -> {
        if (Activities.top() != null || life < 0) return;
        ending = true;
        leave();
    };

    static boolean shown() { return shown && !ending; }

    /** On the main thread: there is something to show. */
    static void expect() {
        Activities.main.removeCallbacks(late);
        Activities.main.postDelayed(late, WAIT_MS);
    }

    /** The desktop has a window. `size` is width, height and density. */
    static void offered(String size, int window, int stays) {
        Activities.main.post(() -> {
            if (shown || Activities.top() == null) {
                Host.close(stays);
                Host.close(window);
                return;
            }
            String[] n = size.split("x");
            Activities.main.removeCallbacks(late);
            shown = true;
            life = stays;
            Input.resize(Integer.parseInt(n[0]), Integer.parseInt(n[1]), Integer.parseInt(n[2]));
            Host.size(Main.width, Main.height);
            Host.attach(window);
            Host.describe(android.app.ActivityThread.currentApplication());
            Input.start(() -> {
                Host.detach();
                Activities.main.post(Screen::gone);
            });
            Log.i("AXE", "AXE_SCREEN " + size);
            Activities.settle();
        });
    }

    /** Nothing is left to show. The launcher ends, and the window with it. */
    static void hide() {
        Activities.main.removeCallbacks(end);
        Activities.main.postDelayed(end, REST_MS);
    }
    private static void leave() {
        if (life >= 0) Host.close(life);
        life = -1;
    }

    private static void gone() {
        boolean closed = !ending;
        shown = ending = false;
        leave();
        Log.i("AXE", "AXE_SCREEN gone");
        // What came while it was closing gets the next window.
        if (closed) Activities.dismiss(null);
        else if (Activities.top() != null) Activities.settle();
    }
    private Screen() {}
}
