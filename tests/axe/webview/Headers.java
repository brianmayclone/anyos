package org.anyos.test.webview;

import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
import android.webkit.WebView;

/** Exercise script MIME enforcement and a same-origin redirect on the lab server. */
public class Headers extends Activity {
    private static final String BASE = "http://10.0.2.2:39483/";
    private static final String PAGE =
            "<!doctype html><title>Headers</title>"
            + "<style>body{margin:0}p,div{margin:0;padding:16px;font-size:24px}</style>"
            + "<p>Pending</p><div>Pending</div>"
            + "<script src='plain.js' onerror=\"document.querySelector('p').textContent=event.type\""
            + " onload=\"document.querySelector('p').textContent=event.type\"></script>"
            + "<script>"
            + "function show(text){var result=document.querySelector('div');"
            + "result.textContent=text;result.style.background=text==='sample'?'#00ff00':'#ff0000';}"
            + "fetch('start').then(function(response){"
            + "if(response.status!==200){show('HTTP error');return;}"
            + "response.text().then(function(text){show(text==='sample'?text:'Wrong body');},"
            + "function(){show('Read error');});"
            + "},function(){show('Rejected');});"
            + "</script>";
    private static final String QUERY = "[document.title,document.querySelector('p').textContent,"
            + "document.querySelector('div').textContent,location.href]";
    private static final String EXPECTED = "[\"Headers\",\"error\",\"sample\",\"" + BASE + "\"]";
    private static final String PENDING = "[\"Headers\",\"error\",\"Pending\",\"" + BASE + "\"]";
    private WebView page;
    private boolean finished;
    private final Runnable timeout = () -> report("WEBVIEW_FAILED headers timeout");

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
                report("WEBVIEW_HEADERS_OK " + result);
            } else {
                report("WEBVIEW_FAILED headers result " + result);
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
