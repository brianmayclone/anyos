package org.anyos.test.webview;

import android.util.Log;
import android.view.MotionEvent;

/** Android app scroll requests, including moves beyond the document edges. */
public class PagePosition extends Paging {
    private int step;
    private static final int[] OFFSETS = {0, 217, 517, 900, 600, 0};

    private boolean at(int offset) {
        return page.fixedWidth() && page.getScrollY() == offset && page.matches(offset);
    }

    @Override public boolean dispatchTouchEvent(MotionEvent event) {
        if (event.getActionMasked() != MotionEvent.ACTION_DOWN || step == OFFSETS.length - 1) return true;
        boolean before = at(OFFSETS[step]);
        switch (++step) {
            case 1: page.scrollTo(45, 217); break;
            case 2: page.scrollBy(-37, 300); break;
            case 3:
                page.scrollBy(80, 0);
                before &= at(517);
                page.scrollTo(0, 1300);
                break;
            case 4: page.scrollBy(0, -300); break;
            case 5: page.scrollTo(0, -50); break;
        }
        if (before && at(OFFSETS[step]))
            Log.i("WEBVIEW_TEST", "WEBVIEW_POSITION_OK " + step + " " + page.getScrollY());
        else Log.e("WEBVIEW_TEST", "WEBVIEW_FAILED position " + step + " " + page.getScrollY());
        return true;
    }
}
