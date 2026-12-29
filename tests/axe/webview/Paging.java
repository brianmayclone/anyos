package org.anyos.test.webview;

import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
import android.view.MotionEvent;
import android.webkit.WebView;
import android.widget.FrameLayout;

/** Each tap starts a sequence after the previous picture is visible. */
public class Paging extends Activity {
    protected class Probe extends WebView {
        Probe() { super(Paging.this); }

        boolean fixedWidth() {
            return getScrollX() == 0 && computeHorizontalScrollOffset() == 0
                    && computeHorizontalScrollRange() == getWidth()
                    && computeHorizontalScrollExtent() == getWidth()
                    && !canScrollHorizontally(-1) && !canScrollHorizontally(1);
        }

        boolean matches(int offset) {
            int height = 900 + lastHeight();
            return computeVerticalScrollRange() == height && computeVerticalScrollExtent() == getHeight()
                    && computeVerticalScrollOffset() == offset
                    && canScrollVertically(-1) == (offset > 0)
                    && canScrollVertically(1) == (offset < height - getHeight());
        }
    }

    protected Probe page;
    private int[] offsets;
    private int step;

    protected int viewportHeight() { return 300; }
    protected int lastHeight() { return 300; }

    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        FrameLayout root = new FrameLayout(this);
        root.setBackgroundColor(0xff000000);
        page = new Probe();
        int end = 600 + lastHeight();
        offsets = new int[]{0, 300, end, end - 300, 0, end - 600, end, 600, 0,
                300, 600, end, end - 300, end - 600, 0};
        root.addView(page, new FrameLayout.LayoutParams(400, viewportHeight()));
        setContentView(root);
        String html = "<!doctype html><style>body{margin:0}div{height:300px}"
                + "button{display:block;width:200px;height:60px;border:0}</style>";
        for (String color : new String[]{"#ff0000", "#00ff00", "#0000ff"}) {
            html += "<div><button style='background:" + color + "'>Page</button></div>";
        }
        html += "<div style='height:" + lastHeight() + "px'><button style='background:#ffff00'>Page</button></div>";
        page.loadDataWithBaseURL(Main.BASE, html, "text/html", "utf-8", null);
    }

    @Override public boolean dispatchTouchEvent(MotionEvent event) {
        if (event.getActionMasked() != MotionEvent.ACTION_DOWN) return true;
        if (step >= offsets.length - 1) return true;
        if (!page.matches(offsets[step])) {
            Log.e("WEBVIEW_TEST", "WEBVIEW_FAILED prior scroll metrics " + step);
            return true;
        }
        boolean ok;
        switch (++step) {
            case 1: ok = !page.pageUp(false) && page.pageDown(false); break;
            case 2: ok = page.pageDown(true); break;
            case 3: ok = !page.pageDown(false) && page.pageUp(false); break;
            case 4: ok = page.pageUp(true); break;
            // All three calls run before the UI thread can apply another STATE.
            // End on a different section from either intermediate picture.
            case 5:
                ok = page.pageDown(true) && page.pageUp(false) && page.pageUp(false);
                break;
            case 6: ok = page.pageDown(true); break;
            case 7:
                ok = page.pageUp(true) && page.pageDown(false) && page.pageDown(false);
                break;
            case 8: ok = page.pageUp(true); break;
            case 9:
            case 10:
            case 11: ok = page.pageDown(false); break;
            case 12: ok = !page.pageDown(false) && page.pageUp(false); break;
            case 13:
            case 14: ok = page.pageUp(false); break;
            default: ok = false;
        }
        if (ok && page.matches(offsets[step]) && page.getContentHeight() == 900 + lastHeight() && page.getHeight() == 300)
            Log.i("WEBVIEW_TEST", "WEBVIEW_PAGING_OK " + step);
        else Log.e("WEBVIEW_TEST", "WEBVIEW_FAILED paging " + step + " " + page.getContentHeight());
        return true;
    }
}
