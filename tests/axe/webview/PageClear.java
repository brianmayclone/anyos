package org.anyos.test.webview;

import android.util.Log;
import android.view.MotionEvent;

/** Clear an already scrolled page without destroying its Android view. */
public class PageClear extends Paging {
    private int step;

    @Override public boolean dispatchTouchEvent(MotionEvent event) {
        if (event.getActionMasked() != MotionEvent.ACTION_DOWN) return true;
        if (++step == 1) {
            if (page.matches(0) && page.pageDown(true))
                Log.i("WEBVIEW_TEST", "WEBVIEW_CLEAR_OK down");
            else Log.e("WEBVIEW_TEST", "WEBVIEW_FAILED initial page");
        } else if (step == 2) {
            int before = page.getScrollY();
            boolean bottom = page.matches(900);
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
