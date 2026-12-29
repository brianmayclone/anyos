package org.anyos.test.webview;

import android.app.Activity;
import android.os.Bundle;
import android.os.Looper;
import android.util.Log;
import android.webkit.WebResourceRequest;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.FrameLayout;
import java.util.Arrays;

/** The offline service reports a link click but cannot fetch its destination. */
public class Navigation extends Activity {
    private static final String BASE = "https://example.test/app/";
    private static final String NEXT = BASE + "next";
    private static final String PAGE =
            "<!doctype html><style>body{margin:0;background:white}"
            + "a{display:block;width:200px;height:60px;background:#ff0000;color:white;"
            + "font-size:20px;line-height:60px;text-align:center}</style>"
            + "<a href='next'>Next</a>";
    private static final String QUERY = "[document.querySelector('a').textContent, location.href]";
    private static final String EXPECTED = "[\"Next\",\"" + BASE + "\"]";

    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        FrameLayout root = new FrameLayout(this);
        root.setBackgroundColor(0xff000000);
        WebView page = new WebView(this);
        root.addView(page, new FrameLayout.LayoutParams(400, 300));
        setContentView(root);
        page.getSettings().setJavaScriptEnabled(true);
        page.setWebViewClient(new WebViewClient() {
            private int requests;

            @Override public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
                if (Looper.myLooper() != Looper.getMainLooper() || view != page || ++requests != 1
                        || request == null || !NEXT.equals(String.valueOf(request.getUrl()))) {
                    Log.e("WEBVIEW_TEST", "WEBVIEW_FAILED unexpected link callback");
                    return false;
                }
                // Query after returning false so the provider has processed the decision.
                view.post(() -> view.evaluateJavascript(QUERY, result -> {
                    if (EXPECTED.equals(result) && BASE.equals(view.getUrl()) && requests == 1) {
                        Log.i("WEBVIEW_TEST", "WEBVIEW_NAVIGATION_OK " + NEXT + " " + result);
                        checkOversize(view);
                    } else {
                        Log.e("WEBVIEW_TEST", "WEBVIEW_FAILED changed page " + result);
                    }
                }));
                return false;
            }
        });
        page.loadDataWithBaseURL(BASE, PAGE, "text/html", "utf-8", null);
    }

    private void checkOversize(WebView view) {
        // The text alone uses 1 MiB in UTF-8, leaving no room for the other fields.
        char[] text = new char[1 << 19];
        Arrays.fill(text, '\u00e9');
        view.loadDataWithBaseURL(NEXT, new String(text), "text/html", "utf-8", null);
        view.evaluateJavascript(QUERY, result -> {
            if (EXPECTED.equals(result) && BASE.equals(view.getUrl()) && BASE.equals(view.getOriginalUrl())) {
                Log.i("WEBVIEW_TEST", "WEBVIEW_OVERSIZE_PRESERVED");
            } else {
                Log.e("WEBVIEW_TEST", "WEBVIEW_FAILED oversized load changed page");
            }
        });
    }
}
