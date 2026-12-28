package org.anyos.test.canvas;

import android.app.Activity;
import android.graphics.Bitmap;
import android.graphics.Rect;
import android.os.Bundle;
import android.os.Handler;
import android.os.HandlerThread;
import android.util.Log;
import android.view.PixelCopy;
import android.webkit.WebView;
import android.widget.FrameLayout;

/**
 * The ways in which web games draw: each paints a stripe green, all others remain red. AXE does not
 * show the last two yet (docs/axe/graphics.md).
 */
public class Main extends Activity {
    private static final String[] WAYS = {"2d", "webgl", "webgl desynchronized", "bitmaprenderer", "2d desynchronized", "worker"};
    private static final int SHOWN = 4;
    private static final String PAGE = "<body style='margin:0;background:red'><script>"
            + "const green = c => { c.fillStyle = '#0f0'; c.fillRect(0, 0, 300, 40); };"
            + "const add = () => { const c = document.createElement('canvas'); c.width = 300; c.height = 40; c.style.display = 'block'; document.body.append(c); return c; };"
            + "const gl = o => { const g = add().getContext('webgl', o); if (!g) return; const f = () => { g.clearColor(0, 1, 0, 1); g.clear(g.COLOR_BUFFER_BIT); requestAnimationFrame(f); }; f(); };"
            + "const flat = o => { const c = add().getContext('2d', o); const f = () => { green(c); requestAnimationFrame(f); }; f(); };"
            + "flat({}); gl({}); gl({desynchronized: true});"
            + "const off = new OffscreenCanvas(300, 40); green(off.getContext('2d')); add().getContext('bitmaprenderer').transferFromImageBitmap(off.transferToImageBitmap());"
            + "flat({alpha: false, desynchronized: true});"
            + "const o = add().transferControlToOffscreen();"
            + "new Worker(URL.createObjectURL(new Blob([\"onmessage = e => { const c = e.data.getContext('2d'); const f = () => { c.fillStyle = '#0f0'; c.fillRect(0, 0, 300, 40); requestAnimationFrame(f); }; f(); }\"]))).postMessage(o, [o]);"
            + "</script>";

    @Override public void onCreate(Bundle b) {
        super.onCreate(b);
        WebView w = new WebView(this);
        w.getSettings().setJavaScriptEnabled(true);
        w.loadDataWithBaseURL("https://localhost/", PAGE, "text/html", "utf-8", null);
        // Narrower than the window, by a width that is no multiple of 16.
        FrameLayout all = new FrameLayout(this);
        all.setBackgroundColor(0xff0000ff);
        all.addView(w, new FrameLayout.LayoutParams((int) (310 * getResources().getDisplayMetrics().density) | 1, -1));
        setContentView(all);
        new Handler().postDelayed(() -> {
            Bitmap seen = Bitmap.createBitmap(w.getWidth() + 8, w.getHeight(), Bitmap.Config.ARGB_8888);
            int[] at = new int[2];
            w.getLocationInWindow(at);
            HandlerThread t = new HandlerThread("copy");
            t.start();
            PixelCopy.request(getWindow(), new Rect(at[0], at[1], at[0] + w.getWidth() + 8, at[1] + w.getHeight()), seen, r -> check(seen), new Handler(t.getLooper()));
        }, 4000);
    }

    private void check(Bitmap all) {
        float scale = getResources().getDisplayMetrics().density;
        int bad = 0;
        for (int i = 0; i < WAYS.length; i++) {
            int color = all.getPixel((int) (150 * scale), (int) ((i * 40 + 20) * scale)) & 0xffffff;
            if (color != 0xff00 && i < SHOWN) bad++;
            Log.i("CANVAS", WAYS[i] + (color == 0xff00 ? " ok" : (i < SHOWN ? " MISSING " : " not shown yet ") + Integer.toHexString(color)));
        }
        for (int x = all.getWidth() - 8; x < all.getWidth(); x++) {
            if ((all.getPixel(x, all.getHeight() / 2) & 0xffffff) == 0xff) continue;
            Log.i("CANVAS", "the page reaches beyond its edge");
            bad++;
            break;
        }
        Log.i("CANVAS", bad == 0 ? "CANVAS_OK" : "CANVAS_FAILED " + bad);
    }
}
