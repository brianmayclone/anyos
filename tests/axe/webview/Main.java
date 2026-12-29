package org.anyos.test.webview;

import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
import android.view.MotionEvent;
import android.webkit.WebView;
import android.widget.FrameLayout;

/** Tap the red button on the local page from tests/compat/web_view.c. It should turn green. */
public class Main extends Activity {
    static final String BASE = "https://example.test/app/";
    static final String PAGE =
            "<!doctype html><title>Page of a program</title><style>body{margin:0;height:1200px;"
            + "background:linear-gradient(#ffffff,#8899ff) fixed;font-family:sans-serif}"
            + "button{display:block;width:200px;height:60px;border:0;background:#ff0000;color:white;font-size:20px}"
            + "p{margin:12px}</style>"
            + "<button onclick=\"this.style.background='#00ff00';this.textContent='Pressed'\">Press</button>"
            + "<p>This text comes from an <b>app</b>, the picture from the service of anyOS.</p>";
    static final String STATIC_PAGE =
            "<!doctype html><style>body{margin:0}button{display:block;width:200px;height:60px;"
            + "border:0;background:#ffff00;color:black;font-size:20px}</style>"
            + "<button onclick=\"this.style.background='#ff0000'\">Static</button>"
            + "<script>document.querySelector('button').style.background='#ff0000'</script>";
    static final String QUERY = "[document.querySelector('button').textContent, location.href, 6 * 7]";
    static final String EXPECTED = "[\"Pressed\",\"" + BASE + "\",42]";
    private WebView page;
    private WebView staticPage;

    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        page = new WebView(this);
        page.getSettings().setJavaScriptEnabled(true);
        FrameLayout root = new FrameLayout(this);
        root.setBackgroundColor(0xff000000);
        root.addView(page, new FrameLayout.LayoutParams(400, 300));
        // Keep the default JavaScript setting on this second view.
        staticPage = new WebView(this);
        FrameLayout.LayoutParams lower = new FrameLayout.LayoutParams(400, 120);
        lower.topMargin = 340;
        root.addView(staticPage, lower);
        setContentView(root);
        // Tap the empty area below the page to grow it without clicking the button again.
        root.setOnClickListener(v -> {
            if (page.getWidth() == 417) {
                // A new document requested explicitly after the static load.
                staticPage.getSettings().setJavaScriptEnabled(true);
                staticPage.loadDataWithBaseURL(BASE + "next/", PAGE, "text/html", "utf-8", null);
                return;
            }
            // Unsupported data must leave both documents and their base URLs alone.
            String other = "https://example.test/other/";
            for (WebView target : new WebView[] { page, staticPage }) {
                target.loadDataWithBaseURL(other, "<body style='background:red'>Other",
                        "text/plain", "utf-8", null);
                if (!BASE.equals(target.getUrl())) {
                    Log.e("WEBVIEW_TEST", "WEBVIEW_FAILED replaced URL");
                    return;
                }
            }
            Log.i("WEBVIEW_TEST", "WEBVIEW_URLS_PRESERVED");
            page.addOnLayoutChangeListener(new android.view.View.OnLayoutChangeListener() {
                @Override public void onLayoutChange(android.view.View v, int l, int t, int r, int b,
                        int oldL, int oldT, int oldR, int oldB) {
                    if (r - l != 417 || b - t != 317) return;
                    v.removeOnLayoutChangeListener(this);
                    page.evaluateJavascript("document.body.style.background = '#0000ff'", ignored ->
                            page.evaluateJavascript(QUERY, result ->
                                    Log.i("WEBVIEW_TEST", (EXPECTED.equals(result)
                                            ? "WEBVIEW_RESIZED " : "WEBVIEW_FAILED ") + result)));
                }
            });
            page.setLayoutParams(new FrameLayout.LayoutParams(417, 317));
        });
        page.loadDataWithBaseURL(BASE, PAGE, " Text/HTML ; charset=UTF-8", "utf-8", null);
        staticPage.loadDataWithBaseURL(BASE, STATIC_PAGE, "", "utf-8", null);
    }

    @Override public boolean dispatchTouchEvent(MotionEvent event) {
        boolean handled = super.dispatchTouchEvent(event);
        if (event.getActionMasked() == MotionEvent.ACTION_UP && event.getY() < 300) {
            // Ask the page after the WebView has processed the release.
            page.post(() -> page.evaluateJavascript(QUERY, result ->
                    Log.i("WEBVIEW_TEST", (EXPECTED.equals(result) ? "WEBVIEW_OK " : "WEBVIEW_FAILED ") + result)));
        } else if (event.getActionMasked() == MotionEvent.ACTION_UP) {
            int[] origin = new int[2];
            staticPage.getLocationInWindow(origin);
            float x = event.getX() - origin[0], y = event.getY() - origin[1];
            if (x >= 0 && x < staticPage.getWidth() && y >= 0 && y < staticPage.getHeight()) {
                if (staticPage.getSettings().getJavaScriptEnabled()) {
                    String next = EXPECTED.replace(BASE, BASE + "next/");
                    staticPage.post(() -> staticPage.evaluateJavascript(QUERY, result ->
                            Log.i("WEBVIEW_TEST", (next.equals(result)
                                    ? "WEBVIEW_RELOADED " : "WEBVIEW_FAILED ") + result)));
                    return handled;
                }
                staticPage.post(() -> staticPage.evaluateJavascript("6*7", result ->
                        Log.i("WEBVIEW_TEST", ("null".equals(result)
                                ? "WEBVIEW_STATIC_OK " : "WEBVIEW_FAILED ") + result)));
            }
        }
        return handled;
    }
}
