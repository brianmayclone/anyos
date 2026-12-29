package org.anyos.test.webview;

import android.util.Log;
import android.view.MotionEvent;
import android.widget.FrameLayout;

/** Grow a bottom-aligned viewport, then take a single step back. */
public class PageResize extends Paging {
    private int step;
    private int reported;

    @Override public void onCreate(android.os.Bundle state) {
        super.onCreate(state);
        int[] positions = {0, 883, 800, 400, 0};
        page.setOnScrollChangeListener((view, x, y, oldX, oldY) -> {
            if (++reported >= positions.length || reported != step || view != page
                    || oldY != positions[reported - 1] || y != positions[reported]
                    || y != view.getScrollY() || !page.matches(y)) {
                Log.e("WEBVIEW_TEST", "WEBVIEW_FAILED scroll " + oldY + " " + y);
                return;
            }
            Log.i("WEBVIEW_TEST", "WEBVIEW_SCROLL_OK " + oldY + " " + y);
        });
    }

    @Override protected int viewportHeight() { return 317; }

    private void report(boolean ok, int height, int offset) {
        String result = step + " " + height + " " + offset;
        if (ok && page.getHeight() == height && page.matches(offset))
            Log.i("WEBVIEW_TEST", "WEBVIEW_RESIZE_OK " + result);
        else Log.e("WEBVIEW_TEST", "WEBVIEW_FAILED resize " + result);
    }

    @Override public boolean dispatchTouchEvent(MotionEvent event) {
        if (event.getActionMasked() != MotionEvent.ACTION_DOWN) return true;
        switch (++step) {
            case 1:
                report(page.matches(0) && page.pageDown(true), 317, 883);
                break;
            case 2:
                boolean bottom = page.matches(883);
                page.addOnLayoutChangeListener((v, l, t, r, b, oldL, oldT, oldR, oldB) -> {
                    if (b - t == 400 && oldB - oldT == 317) report(bottom, 400, 800);
                });
                page.setLayoutParams(new FrameLayout.LayoutParams(400, 400));
                break;
            case 3:
                report(page.matches(800) && !page.pageDown(false) && page.pageUp(false), 400, 400);
                break;
            case 4:
                report(page.matches(400) && page.pageUp(false) && !page.pageUp(false), 400, 0);
                break;
        }
        return true;
    }
}
