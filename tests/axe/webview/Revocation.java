package org.anyos.test.webview;

import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
import android.webkit.WebView;

/** Keep one document alive while Settings withdraws the bundle's network grant. */
public class Revocation extends Activity {
    private static final String PAGE =
            "<!doctype html><p>Pending</p><script>"
            + "function show(value){document.querySelector('p').textContent=value;}"
            + "function request(){show('Pending');fetch('item').then(function(response){"
            + "response.text().then(function(text){show(text);});"
            + "},function(){show('Rejected');});}request();</script>";
    private WebView page;
    private int successes;
    private int refusals;
    private boolean finished;
    private final Runnable timeout = () -> finish("WEBVIEW_FAILED revocation timeout");

    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        page = new WebView(this);
        page.getSettings().setJavaScriptEnabled(true);
        setContentView(page);
        page.loadDataWithBaseURL("http://10.0.2.2:39483/", PAGE, "text/html", "utf-8", null);
        page.postDelayed(timeout, 120000);
        page.postDelayed(this::inspect, 500);
    }

    private void inspect() {
        if (finished) return;
        page.evaluateJavascript("document.querySelector('p').textContent", result -> {
            if (finished) return;
            if ("\"Pending\"".equals(result)) {
                page.postDelayed(this::inspect, 250);
                return;
            }
            if ("\"sample\"".equals(result) && refusals == 0) {
                if (++successes == 1) Log.i("WEBVIEW_TEST", "WEBVIEW_FIRST_SAMPLE");
            } else if ("\"Rejected\"".equals(result)) {
                if (successes == 0) {
                    finish("WEBVIEW_INITIAL_DENIAL");
                    return;
                }
                if (++refusals == 2) {
                    finish("WEBVIEW_REVOKED " + successes);
                    return;
                }
            } else {
                finish("WEBVIEW_FAILED unexpected response " + result);
                return;
            }
            page.evaluateJavascript("request()", ignored -> page.postDelayed(this::inspect, 250));
        });
    }

    private void finish(String message) {
        finished = true;
        page.removeCallbacks(timeout);
        Log.i("WEBVIEW_TEST", message);
    }

    @Override protected void onDestroy() {
        finished = true;
        page.removeCallbacks(timeout);
        super.onDestroy();
    }
}
