package org.anyos.test.webview;

import android.app.Activity;
import android.os.Bundle;
import android.os.Looper;
import android.util.Log;
import android.view.MotionEvent;
import android.webkit.WebChromeClient;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.FrameLayout;

/** Check the title reported by the service before and after a DOM change. */
public class Titles extends Activity {
    private WebView page;

    private void checkHeight(String phase, int expected) {
        int content = page.getContentHeight();
        int viewport = page.getHeight();
        String result = phase + " " + content + " " + viewport;
        if (content == expected && viewport == 300) {
            Log.i("WEBVIEW_TEST", "WEBVIEW_HEIGHT_OK " + result);
        } else {
            Log.e("WEBVIEW_TEST", "WEBVIEW_FAILED height " + result);
        }
    }

    // The script result can precede the next layout report.
    private void checkGrowth(int remaining) {
        if (page.getContentHeight() != 1560 && remaining > 0) {
            page.postDelayed(() -> checkGrowth(remaining - 1), 50);
            return;
        }
        if (!"Changed".equals(page.getTitle()) || page.getProgress() != 100) {
            Log.e("WEBVIEW_TEST", "WEBVIEW_FAILED state after growth");
            return;
        }
        checkHeight("grown", 1560);
    }

    @Override public boolean dispatchTouchEvent(MotionEvent event) {
        if (event.getActionMasked() == MotionEvent.ACTION_DOWN) checkHeight("before", 1200);
        return super.dispatchTouchEvent(event);
    }

    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        FrameLayout root = new FrameLayout(this);
        root.setBackgroundColor(0xff000000);
        page = new WebView(this);
        page.getSettings().setJavaScriptEnabled(true);
        root.addView(page, new FrameLayout.LayoutParams(400, 300));
        setContentView(root);
        page.setWebViewClient(new WebViewClient() {
            private boolean finished;

            @Override public void onPageFinished(WebView view, String url) {
                if (finished || view != page || Looper.myLooper() != Looper.getMainLooper()
                        || !Main.BASE.equals(url) || !url.equals(view.getUrl())
                        || !"Page of a program".equals(view.getTitle()) || view.getProgress() != 100) {
                    Log.e("WEBVIEW_TEST", "WEBVIEW_FAILED completion");
                    return;
                }
                finished = true;
                Log.i("WEBVIEW_TEST", "WEBVIEW_FINISHED_OK initial");
            }
        });
        page.setWebChromeClient(new WebChromeClient() {
            private int count;
            private int completions;

            @Override public void onProgressChanged(WebView view, int progress) {
                if (view != page || Looper.myLooper() != Looper.getMainLooper()
                        || progress != view.getProgress() || progress != 100 || ++completions != 1
                        || !Main.BASE.equals(view.getUrl())) {
                    Log.e("WEBVIEW_TEST", "WEBVIEW_FAILED progress " + progress);
                    return;
                }
                Log.i("WEBVIEW_TEST", "WEBVIEW_PROGRESS_OK " + progress);
            }

            @Override public void onReceivedTitle(WebView view, String title) {
                String expected = count++ == 0 ? "Page of a program" : "Changed";
                if (count > 2 || completions != 1 || view.getProgress() != 100
                        || view != page || Looper.myLooper() != Looper.getMainLooper()
                        || !expected.equals(title) || !expected.equals(view.getTitle())
                        || !Main.BASE.equals(view.getUrl())) {
                    Log.e("WEBVIEW_TEST", "WEBVIEW_FAILED title " + count);
                    return;
                }
                if (count == 2) checkHeight("after", 1200);
                Log.i("WEBVIEW_TEST", "WEBVIEW_TITLE_OK " + count + " " + title);
                if (count == 2) {
                    view.evaluateJavascript("document.body.style.height='1560px';document.body.style.height", result -> {
                        if ("\"1560px\"".equals(result)) checkGrowth(100);
                        else Log.e("WEBVIEW_TEST", "WEBVIEW_FAILED height script " + result);
                    });
                }
            }
        });
        String html = Main.PAGE.replace("this.style.background", "document.title='Changed';this.style.background");
        page.loadDataWithBaseURL(Main.BASE, html, "text/html", "utf-8", null);
    }
}
