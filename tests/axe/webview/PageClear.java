package org.anyos.test.webview;

import android.os.Looper;
import android.util.Log;
import android.view.MotionEvent;

/** Clear an already scrolled page without destroying its Android view. */
public class PageClear extends Paging {
    private int step;
    private int received;

    private void checkCancellation() {
        // This document was loaded statically. Even a reply that beats
        // clearView must report null because scripts cannot run here.
        page.getSettings().setJavaScriptEnabled(true);
        for (int i = 0; i < 24; i++) {
            final int expected = i;
            page.evaluateJavascript("42", value -> {
                if (Looper.myLooper() != Looper.getMainLooper() || !"null".equals(value)
                        || received != expected || page.getContentHeight() != 0) {
                    Log.e("WEBVIEW_TEST", "WEBVIEW_FAILED callback " + expected + " after " + received);
                    return;
                }
                if (++received == 24) Log.i("WEBVIEW_TEST", "WEBVIEW_CLEAR_OK callbacks 24");
            });
        }
    }

    @Override public boolean dispatchTouchEvent(MotionEvent event) {
        if (event.getActionMasked() != MotionEvent.ACTION_DOWN) return true;
        if (++step == 1) {
            if (page.matches(0) && page.pageDown(true))
                Log.i("WEBVIEW_TEST", "WEBVIEW_CLEAR_OK down");
            else Log.e("WEBVIEW_TEST", "WEBVIEW_FAILED initial page");
        } else if (step == 2) {
            int before = page.getScrollY();
            boolean bottom = page.matches(900);
            checkCancellation();
            page.clearView();
            if (bottom && before == 900 && page.getScrollY() == 0 && page.getContentHeight() == 0
                    && !page.canScrollVertically(-1) && !page.canScrollVertically(1)
                    && !page.pageUp(false) && !page.pageDown(false))
                Log.i("WEBVIEW_TEST", "WEBVIEW_CLEAR_OK 900 0");
            else Log.e("WEBVIEW_TEST", "WEBVIEW_FAILED clear " + before + " " + page.getScrollY());
        }
        return true;
    }
}
