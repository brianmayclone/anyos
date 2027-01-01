package org.anyos.test.webtext;

import android.app.Activity;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Color;
import android.os.Bundle;
import android.os.Handler;
import android.os.SystemClock;
import android.util.Log;
import android.view.MotionEvent;
import android.webkit.WebResourceError;
import android.webkit.WebResourceRequest;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.LinearLayout;
import java.util.ArrayList;
import java.util.List;

/** An app that shows its own text in web views, as players do with the notes of an episode. */
public final class Main extends Activity {
    private static final String STYLE = "<style>body{margin:0;background:#008000}a{display:block;height:40px;background:#0000ff}</style>";
    private static final String NOTES = STYLE + "<a href='player://time/5'>1:00</a><p>Notes</p><div style='height:3000px'></div>End";
    private final List<String> failed = new ArrayList<>();
    private final List<String> events = new ArrayList<>();
    private final Handler main = new Handler();
    private WebView notes, tall, clear, scripts, later;
    private String followed = "";

    private void check(String what, boolean right) {
        Log.i("WEBTEXT", (right ? "WEBTEXT_OK " : "WEBTEXT_BAD ") + what);
        if (!right) failed.add(what);
    }

    private WebView view(LinearLayout all, String name, int height) {
        WebView view = new WebView(this);
        view.setWebViewClient(new WebViewClient() {
            @Override public void onPageStarted(WebView v, String url, Bitmap icon) { events.add(name + " start " + url); }
            @Override public void onReceivedError(WebView v, WebResourceRequest request, WebResourceError error) { events.add(name + " error"); }
            @Override public void onPageFinished(WebView v, String url) { events.add(name + " end " + url); }
            @Override public boolean shouldOverrideUrlLoading(WebView v, WebResourceRequest request) {
                followed += request.getUrl();
                return true;
            }
        });
        all.addView(view, new LinearLayout.LayoutParams(-1, height));
        return view;
    }

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        LinearLayout all = new LinearLayout(this);
        all.setOrientation(LinearLayout.VERTICAL);
        all.setBackgroundColor(Color.RED);
        setContentView(all);
        notes = view(all, "notes", 200);
        notes.loadDataWithBaseURL("https://example.test", NOTES, "text/html", "utf-8", "about:blank");
        tall = view(all, "tall", LinearLayout.LayoutParams.WRAP_CONTENT);
        tall.loadData("%3Cbody style='margin:0'%3E%3Cdiv style='height:120px'%3EText", "text/html", "utf-8");
        clear = view(all, "clear", 60);
        clear.setBackgroundColor(Color.TRANSPARENT);
        clear.loadDataWithBaseURL(null, "<p>Clear</p>", "text/html", "utf-8", null);
        scripts = view(all, "scripts", 90);
        scripts.getSettings().setJavaScriptEnabled(true);
        scripts.loadDataWithBaseURL("https://example.test", "<p>Page</p><script>draw()</script>", "text/html", "utf-8", null);
        main.postDelayed(this::look, 7000);
    }

    private static int pixel(WebView view, int x, int y) {
        Bitmap all = Bitmap.createBitmap(view.getWidth(), view.getHeight(), Bitmap.Config.ARGB_8888);
        Canvas canvas = new Canvas(all);
        canvas.translate(-view.getScrollX(), -view.getScrollY());
        view.draw(canvas);
        return all.getPixel(x, y);
    }

    private void touch(float... places) {
        long start = SystemClock.uptimeMillis();
        for (int i = 0; i < places.length; i++) {
            int action = i == 0 ? MotionEvent.ACTION_DOWN : i == places.length - 1 ? MotionEvent.ACTION_UP : MotionEvent.ACTION_MOVE;
            MotionEvent event = MotionEvent.obtain(start, start + i * 10, action, 150, places[i], 0);
            notes.dispatchTouchEvent(event);
            event.recycle();
        }
    }

    private void look() {
        float density = getResources().getDisplayMetrics().density;
        int right = notes.getWidth() - 5;
        check("the app hears of its text", events.contains("notes start https://example.test") && events.contains("notes end https://example.test"));
        check("no failure of a text", !events.contains("notes error") && !events.contains("tall error") && !events.contains("clear error"));
        check("a link and the page have their colors", pixel(notes, right, 5) == Color.BLUE && pixel(notes, right, 150) == 0xFF008000);
        check("as tall as its text: " + tall.getHeight(), Math.abs(tall.getHeight() - 120 * density) < 3);
        check("clear shows what is behind", pixel(clear, right, 50) == Color.RED);
        check("a page with scripts keeps the notice", events.contains("scripts error"));
        touch(10 * density, 10 * density);
        main.postDelayed(() -> {
            check("a link: " + followed, followed.equals("player://time/5"));
            touch(180, 150, 100, 60, 60);
            main.postDelayed(this::again, 700);
        }, 700);
    }

    private void again() {
        check("dragged to " + notes.getScrollY(), notes.getScrollY() > 60 && followed.equals("player://time/5"));
        check("the page moved", pixel(notes, notes.getWidth() - 5, 5) == 0xFF008000);
        for (WebView view : new WebView[] {notes, tall, clear, scripts}) view.destroy();
        // The service ends with the last view. The next text starts it again.
        main.postDelayed(() -> {
            LinearLayout all = new LinearLayout(this);
            setContentView(all);
            later = view(all, "later", 300);
            later.loadDataWithBaseURL(null, STYLE + "<p>Later", "text/html", "utf-8", null);
            main.postDelayed(() -> {
                check("a text after a pause", pixel(later, later.getWidth() - 5, 250) == 0xFF008000);
                String url = "data:text/html;charset=utf-8,%3Cstyle%3Ebody{background:%230000ff}%3C/style%3EHello#top";
                later.loadUrl(url);
                main.postDelayed(() -> {
                    check("local data URL", url.equals(later.getUrl()) && events.contains("later end " + url)
                            && !events.contains("later error") && pixel(later, later.getWidth() - 5, 250) == Color.BLUE);
                    // Another process of the app, while this one still shows its text.
                    startActivity(new android.content.Intent(this, Second.class));
                    Log.i("WEBTEXT", failed.isEmpty() ? "WEBTEXT_DONE PASS" : "WEBTEXT_DONE FAIL " + failed + events);
                }, 3000);
            }, 5000);
        }, 1500);
    }
}
