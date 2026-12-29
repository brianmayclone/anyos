package org.anyos.test.webview;

import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
import android.view.MotionEvent;
import android.webkit.WebView;
import android.widget.FrameLayout;

/** Check rejection without a second client keeping the service alive. */
public class Single extends Activity {
    private WebView page;

    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        FrameLayout root = new FrameLayout(this);
        root.setBackgroundColor(0xff000000);
        page = new WebView(this);
        root.addView(page, new FrameLayout.LayoutParams(400, 300));
        setContentView(root);
        root.setOnClickListener(v -> {
            page.getSettings().setJavaScriptEnabled(true);
            page.loadDataWithBaseURL(Main.BASE, Main.PAGE, "text/html", "utf-8", null);
        });
        page.loadDataWithBaseURL(Main.BASE + "static/", Main.STATIC_PAGE, "text/html", "utf-8", null);
    }

    @Override public boolean dispatchTouchEvent(MotionEvent event) {
        boolean handled = super.dispatchTouchEvent(event);
        if (event.getActionMasked() == MotionEvent.ACTION_UP && event.getY() < page.getHeight()) {
            page.post(() -> page.evaluateJavascript(Main.QUERY, result ->
                    Log.i("WEBVIEW_TEST", (Main.EXPECTED.equals(result)
                            ? "WEBVIEW_OK " : "WEBVIEW_FAILED ") + result)));
        }
        return handled;
    }
}
