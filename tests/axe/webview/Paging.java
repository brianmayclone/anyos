package org.anyos.test.webview;

import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
import android.view.MotionEvent;
import android.webkit.WebView;
import android.widget.FrameLayout;

/** Each tap requests the next move after the previous picture is visible. */
public class Paging extends Activity {
    private WebView page;
    private int step;

    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        FrameLayout root = new FrameLayout(this);
        root.setBackgroundColor(0xff000000);
        page = new WebView(this);
        root.addView(page, new FrameLayout.LayoutParams(400, 300));
        setContentView(root);
        String html = "<!doctype html><style>body{margin:0}div{height:300px}"
                + "button{display:block;width:200px;height:60px;border:0}</style>";
        for (String color : new String[]{"#ff0000", "#00ff00", "#0000ff", "#ffff00"}) {
            html += "<div><button style='background:" + color + "'>Page</button></div>";
        }
        page.loadDataWithBaseURL(Main.BASE, html, "text/html", "utf-8", null);
    }

    @Override public boolean dispatchTouchEvent(MotionEvent event) {
        if (event.getActionMasked() != MotionEvent.ACTION_DOWN) return true;
        boolean ok;
        switch (++step) {
            case 1: ok = !page.pageUp(false) && page.pageDown(false); break;
            case 2: ok = page.pageDown(true); break;
            case 3: ok = !page.pageDown(false) && page.pageUp(false); break;
            case 4: ok = page.pageUp(true); break;
            default: ok = false;
        }
        if (ok && page.getContentHeight() == 1200 && page.getHeight() == 300)
            Log.i("WEBVIEW_TEST", "WEBVIEW_PAGING_OK " + step);
        else Log.e("WEBVIEW_TEST", "WEBVIEW_FAILED paging " + step + " " + page.getContentHeight());
        return true;
    }
}
