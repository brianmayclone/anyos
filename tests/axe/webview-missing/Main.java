package org.anyos.test.noweb;

import android.app.Activity;
import android.graphics.Bitmap;
import android.os.Bundle;
import android.os.Handler;
import android.os.SystemClock;
import android.util.Log;
import android.webkit.CookieManager;
import android.webkit.GeolocationPermissions;
import android.webkit.ServiceWorkerController;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceError;
import android.webkit.WebResourceRequest;
import android.webkit.WebStorage;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.webkit.WebViewDatabase;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import java.util.ArrayList;
import java.util.List;

/** An app with web pages on an anyOS that cannot show them. It has to stay open and hear why. */
public final class Main extends Activity {
    private static final int WATCH = 5000;
    private final List<String> failed = new ArrayList<>();
    private final List<String> events = new ArrayList<>();
    private int answers, errors;
    private long last, shortest = Long.MAX_VALUE;
    private WebView page, blank;
    /** Apps load pages ahead, or run a script, in a view that is never in a window. */
    private WebView unseen;
    private final List<String> unseenEvents = new ArrayList<>();

    private void check(String what, boolean right) {
        Log.i("NOWEB", (right ? "NOWEB_OK " : "NOWEB_BAD ") + what);
        if (!right) failed.add(what);
    }

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        check("the device lists no web view", !getPackageManager().hasSystemFeature("android.software.webview"));
        check("no package before", WebView.getCurrentWebViewPackage() == null);
        // Android refuses this once a web view is there. Apps with several processes do it first.
        try {
            WebView.setDataDirectorySuffix("second");
            check("settings before the first view", true);
        } catch (IllegalStateException e) {
            check("settings before the first view", false);
        }

        LinearLayout all = new LinearLayout(this);
        all.setOrientation(LinearLayout.VERTICAL);
        TextView own = new TextView(this);
        own.setText("Text of the app");
        all.addView(own);
        page = new WebView(this);
        check("no package after", WebView.getCurrentWebViewPackage() == null);
        // As tall as its page, inside something that scrolls.
        all.addView(page, new LinearLayout.LayoutParams(-1, -2));
        blank = new WebView(this);
        all.addView(blank, new LinearLayout.LayoutParams(-1, 100));
        ScrollView scroll = new ScrollView(this);
        scroll.addView(all);
        setContentView(scroll);

        CookieManager cookies = CookieManager.getInstance();
        cookies.setAcceptCookie(true);
        cookies.setCookie("https://example.test/", "a=b", set -> answers += set ? 100 : 1);
        cookies.removeAllCookies(any -> answers++);
        WebStorage.getInstance().getOrigins(map -> answers += map.isEmpty() ? 1 : 100);
        GeolocationPermissions.getInstance().getAllowed("https://example.test", yes -> answers += yes ? 100 : 1);
        check("no cookie", cookies.getCookie("https://example.test/") == null);
        check("no password", !WebViewDatabase.getInstance(this).hasHttpAuthUsernamePassword());
        check("workers", ServiceWorkerController.getInstance().getServiceWorkerWebSettings().getBlockNetworkLoads());

        page.getSettings().setJavaScriptEnabled(true);
        page.addJavascriptInterface(this, "app");
        page.evaluateJavascript("6*7", value -> answers += "null".equals(value) ? 1 : 100);
        page.postVisualStateCallback(7, new WebView.VisualStateCallback() {
            @Override public void onComplete(long id) { answers += id == 7 ? 1 : 100; }
        });
        check("no history", page.copyBackForwardList().getSize() == 0 && !page.canGoBack());
        check("nothing hit", page.getHitTestResult().getType() == WebView.HitTestResult.UNKNOWN_TYPE);
        check("two ports", page.createWebMessageChannel().length == 2);

        page.setWebChromeClient(new WebChromeClient() {
            @Override public void onProgressChanged(WebView v, int percent) { events.add("progress " + percent); }
        });
        page.setWebViewClient(new WebViewClient() {
            @Override public void onPageStarted(WebView v, String url, Bitmap icon) { events.add("start " + url); }
            @Override public void onReceivedError(WebView v, WebResourceRequest request, WebResourceError error) {
                events.add("error " + request.getUrl() + " " + request.isForMainFrame());
                long now = SystemClock.uptimeMillis();
                if (errors++ > 0) shortest = Math.min(shortest, now - last);
                last = now;
                // Many apps have a page for this, which cannot be shown either.
                v.loadUrl("file:///android_asset/error.html");
            }
            @Override public void onPageFinished(WebView v, String url) { events.add("end " + url); }
        });
        page.loadUrl("https://example.test/page");
        page.loadUrl("javascript:document.title='x'");

        blank.setWebViewClient(new WebViewClient() {
            @Override public void onReceivedError(WebView v, WebResourceRequest request, WebResourceError error) {
                check("an empty page is no error", false);
            }
            @Override public void onPageFinished(WebView v, String url) { answers += "about:blank".equals(url) ? 1 : 100; }
        });
        blank.loadUrl("about:blank");

        unseen = new WebView(this);
        unseen.setWebViewClient(new WebViewClient() {
            @Override public void onReceivedError(WebView v, WebResourceRequest request, WebResourceError error) {
                unseenEvents.add("error");
            }
            @Override public void onPageFinished(WebView v, String url) { unseenEvents.add("end"); }
        });
        unseen.loadUrl("https://example.test/unseen");
        unseen.postVisualStateCallback(8, new WebView.VisualStateCallback() {
            @Override public void onComplete(long id) { unseenEvents.add("drawn"); }
        });
        new Handler().postDelayed(this::report, WATCH);
    }

    private void report() {
        check("every question answered: " + answers, answers == 7);
        List<String> first = events.subList(0, Math.min(4, events.size()));
        check("told of the failure: " + first, first.toString().equals("[start https://example.test/page, "
                + "error https://example.test/page true, progress 100, end https://example.test/page]"));
        check("no hurry with " + errors + " errors, " + shortest + " ms apart", errors >= 2 && shortest >= 900);
        check("a place for the reason: " + page.getHeight(), page.getHeight() > 50);
        unseenEvents.sort(null);
        check("told without a window: " + unseenEvents, unseenEvents.toString().equals("[drawn, end, error]"));
        page.destroy();
        Log.i("NOWEB", failed.isEmpty() ? "NOWEB_DONE PASS" : "NOWEB_DONE FAIL " + failed);
    }
}
