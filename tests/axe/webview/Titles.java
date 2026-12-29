package org.anyos.test.webview;

import android.app.Activity;
import android.os.Bundle;
import android.os.Looper;
import android.util.Log;
import android.webkit.WebChromeClient;
import android.webkit.WebView;
import android.widget.FrameLayout;

/** Check the title reported by the service before and after a DOM change. */
public class Titles extends Activity {
    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        FrameLayout root = new FrameLayout(this);
        root.setBackgroundColor(0xff000000);
        WebView page = new WebView(this);
        page.getSettings().setJavaScriptEnabled(true);
        root.addView(page, new FrameLayout.LayoutParams(400, 300));
        setContentView(root);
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
                Log.i("WEBVIEW_TEST", "WEBVIEW_TITLE_OK " + count + " " + title);
            }
        });
        String html = Main.PAGE.replace("this.style.background", "document.title='Changed';this.style.background");
        page.loadDataWithBaseURL(Main.BASE, html, "text/html", "utf-8", null);
    }
}
