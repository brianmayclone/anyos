package org.anyos.test.webview;

import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
import android.view.MotionEvent;
import android.webkit.WebView;
import android.widget.FrameLayout;
import java.nio.charset.StandardCharsets;
import java.util.Base64;

/** A UTF-8 page supplied through loadData without a network or a base address. */
public class Encoded extends Activity {
    private WebView page;

    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        FrameLayout root = new FrameLayout(this);
        root.setBackgroundColor(0xff000000);
        page = new WebView(this);
        page.getSettings().setJavaScriptEnabled(true);
        root.addView(page, new FrameLayout.LayoutParams(400, 300));
        setContentView(root);
        String html = Main.PAGE + "<p id='sample'>\u00e9\u20ac</p>";
        String encoded = Base64.getMimeEncoder().encodeToString(html.getBytes(StandardCharsets.UTF_8));
        page.loadData(encoded, "text/html", "base64");
    }

    @Override public boolean dispatchTouchEvent(MotionEvent event) {
        boolean handled = super.dispatchTouchEvent(event);
        if (event.getActionMasked() == MotionEvent.ACTION_UP) {
            page.post(() -> checkStep(0));
        }
        return handled;
    }

    private static final String[] STEPS = {"clicked", "base64", "utf8", "mime"};

    private void checkStep(int step) {
        switch (step) {
            case 0: break;
            case 1: page.loadData("!bad!", "text/html", "base64"); break;
            case 2: page.loadData("/w==", "text/html", "base64"); break;
            case 3: page.loadData("WA==", "text/plain", "base64"); break;
            default: throw new AssertionError(step);
        }
        String sample = "document.querySelector('#sample').textContent";
        String query = "[document.querySelector('button').textContent,"
                + sample + ".charCodeAt(0)," + sample + ".charCodeAt(1)]";
        page.evaluateJavascript(query, result -> {
            if (!"[\"Pressed\",233,8364]".equals(result) || !"about:blank".equals(page.getUrl())
                    || !"about:blank".equals(page.getOriginalUrl())) {
                Log.e("WEBVIEW_TEST", "WEBVIEW_FAILED " + STEPS[step] + " " + result);
                return;
            }
            Log.i("WEBVIEW_TEST", "WEBVIEW_ENCODED_OK " + STEPS[step] + " " + result);
            if (step + 1 < STEPS.length) checkStep(step + 1);
        });
    }
}
