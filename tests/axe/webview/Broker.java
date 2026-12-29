package org.anyos.test.webview;

import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
import android.webkit.WebView;

/** Fetch one synthetic response from the VM host and read the outcome from the page. */
public class Broker extends Activity {
    private static final String BASE = "http://10.0.2.2:39483/";
    private static final String PAGE =
            "<!doctype html><style>body{margin:0}p{margin:0;padding:16px;font-size:24px}</style>"
            + "<p>Pending</p><script>"
            + "function show(text,color){var p=document.querySelector('p');"
            + "p.textContent=text;p.style.background=color;}"
            + "fetch('item').then(function(response){"
            + "if(response.status!==200){show('HTTP error','#ff0000');return;}"
            + "response.text().then(function(text){"
            + "if(text==='sample')show(text,'#00ff00');else show('Wrong body','#ff0000');"
            + "},function(){show('Read error','#ff0000');});"
            + "},function(){show('Rejected','#ffff00');});"
            + "</script>";
    protected String document() { return PAGE; }
    protected String expected() { return "sample"; }

    private static final String QUERY = "[document.querySelector('p').textContent, location.href]";
    private WebView page;
    private boolean finished;
    private final Runnable timeout = () -> report("WEBVIEW_FAILED broker timeout");

    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        page = new WebView(this);
        page.getSettings().setJavaScriptEnabled(true);
        setContentView(page);
        page.loadDataWithBaseURL(BASE, document(), "text/html", "utf-8", null);
        page.postDelayed(timeout, 20000);
        page.postDelayed(this::inspect, 250);
    }

    private void inspect() {
        if (finished) return;
        page.evaluateJavascript(QUERY, result -> {
            if (finished) return;
            if (("[\"Pending\",\"" + BASE + "\"]").equals(result)) {
                page.postDelayed(this::inspect, 250);
            } else if (("[\"" + expected() + "\",\"" + BASE + "\"]").equals(result)) {
                report("WEBVIEW_BROKER_OK " + result);
            } else if (("[\"Rejected\",\"" + BASE + "\"]").equals(result)) {
                // Check the broker log to distinguish request refusals from script errors.
                report("WEBVIEW_BROKER_DENIED " + result);
            } else {
                report("WEBVIEW_FAILED broker result " + result);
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
