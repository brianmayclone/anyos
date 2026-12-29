package org.anyos.test.webview;

import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
import android.webkit.WebView;

/** Check a module and its relative import against the VM host's lab server. */
public class Modules extends Activity {
    private static final String BASE = "http://10.0.2.2:39483/";
    private static final String PAGE =
            "<!doctype html><title>Modules</title>"
            + "<style>body{margin:0}p,div{margin:0;padding:16px;font-size:24px}</style>"
            + "<p>Pending</p><div>Pending</div>"
            + "<script type='module' src='js/main.js'"
            + " onload=\"document.querySelector('div').textContent=event.type\""
            + " onerror=\"document.querySelector('div').textContent=event.type\"></script>";
    private static final String QUERY = "[document.title,document.querySelector('p').textContent,"
            + "document.querySelector('div').textContent,location.href]";
    private static final String PENDING = "[\"Modules\",\"Pending\",\"Pending\",\"" + BASE + "\"]";
    private static final String EXPECTED = "[\"module42\",\"module42\",\"load\",\"" + BASE + "\"]";
    private static final String DENIED = "[\"Modules\",\"Pending\",\"error\",\"" + BASE + "\"]";
    private WebView page;
    private boolean finished;
    private final Runnable timeout = () -> report("WEBVIEW_FAILED modules timeout");

    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        page = new WebView(this);
        page.getSettings().setJavaScriptEnabled(true);
        setContentView(page);
        page.loadDataWithBaseURL(BASE, PAGE, "text/html", "utf-8", null);
        page.postDelayed(timeout, 30000);
        page.postDelayed(this::inspect, 250);
    }

    private void inspect() {
        if (finished) return;
        page.evaluateJavascript(QUERY, result -> {
            if (finished) return;
            if (PENDING.equals(result)) {
                page.postDelayed(this::inspect, 250);
            } else if (EXPECTED.equals(result)) {
                report("WEBVIEW_MODULES_OK " + result);
            } else if (DENIED.equals(result)) {
                // Confirm the initial refusal separately in the broker's permission log.
                report("WEBVIEW_MODULES_DENIED " + result);
            } else {
                report("WEBVIEW_FAILED modules result " + result);
            }
        });
    }

    private void report(String message) {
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
