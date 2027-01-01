package org.anyos.test.webview;

import android.os.Bundle;
import android.util.Log;
import android.view.MotionEvent;

/** Return to the reported position inside the first matching listener call. */
public class PageListener extends ShortPage {
    private int step;

    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        page.setOnScrollChangeListener((view, x, y, oldX, oldY) -> {
            if (y != 217) return;
            page.setOnScrollChangeListener(null);
            page.scrollTo(0, 517);
            boolean moved = page.getScrollY() == 517 && page.matches(517);
            page.scrollTo(0, 217);
            if (moved && page.getScrollY() == 217 && page.matches(217))
                Log.i("WEBVIEW_TEST", "WEBVIEW_NESTED_OK 217 517 217");
            else Log.e("WEBVIEW_TEST", "WEBVIEW_FAILED nested return");
        });
    }

    @Override public boolean dispatchTouchEvent(MotionEvent event) {
        if (event.getActionMasked() != MotionEvent.ACTION_DOWN) return true;
        if (++step == 1) {
            if (!page.pageDown(true) || !page.pageUp(false) || !page.pageUp(false))
                Log.e("WEBVIEW_TEST", "WEBVIEW_FAILED initial steps");
        } else if (step == 2) {
            if (page.getScrollY() == 217 && page.matches(217) && page.pageUp(false))
                Log.i("WEBVIEW_TEST", "WEBVIEW_NESTED_OK top");
            else Log.e("WEBVIEW_TEST", "WEBVIEW_FAILED nested position");
        }
        return true;
    }
}
