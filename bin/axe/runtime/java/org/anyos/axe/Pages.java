package org.anyos.axe;

import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.HardwareRenderer;
import android.graphics.Paint;
import android.graphics.PixelFormat;
import android.graphics.PorterDuff;
import android.graphics.PorterDuffXfermode;
import android.graphics.RecordingCanvas;
import android.graphics.RenderNode;
import android.hardware.HardwareBuffer;
import android.media.Image;
import android.media.ImageReader;
import android.view.View;
import android.webkit.WebView;
import java.util.Map;
import java.util.WeakHashMap;

/**
 * Web pages in windows that are drawn in software. The web engine then leaves out everything that
 * a page draws on a surface of its own: WebGL, canvases of workers and those without delay. So
 * Android's renderer draws the page as on a phone, and the window gets the picture.
 */
final class Pages implements View.OnAttachStateChangeListener {
    private static final int LARGEST = 4096;
    private static final Map<WebView, Pages> pages = new WeakHashMap<>();

    private static final Paint copy = new Paint();
    static { copy.setXfermode(new PorterDuffXfermode(PorterDuff.Mode.SRC)); }

    private final RenderNode node = new RenderNode("page");
    private HardwareRenderer renderer;
    private ImageReader reader;
    /** The page, and the buffer as it came if its rows are longer. */
    private Bitmap shown, frame;
    private boolean failed;

    /** The page as it is now, or null if the view has to draw itself. */
    static Bitmap picture(WebView v, boolean changed) {
        int w = v.getWidth(), h = v.getHeight();
        // An app that asks for software gets what it gets on a phone.
        if (w > LARGEST || h > LARGEST || v.getLayerType() == View.LAYER_TYPE_SOFTWARE) return null;
        Pages p = pages.get(v);
        if (p == null) {
            pages.put(v, p = new Pages());
            v.addOnAttachStateChangeListener(p);
        }
        if (p.failed) return null;
        if (!changed && p.shown != null && !p.shown.isRecycled() && p.shown.getWidth() == w && p.shown.getHeight() == h) return p.shown;
        try {
            return p.draw(v, w, h);
        } catch (RuntimeException e) {
            android.util.Log.w("AXE", "AXE_PAGE", e);
            p.failed = true;
            p.close();
            return null;
        }
    }

    private Bitmap draw(WebView v, int w, int h) {
        if (renderer == null) {
            renderer = new HardwareRenderer();
            renderer.setOpaque(false);
            renderer.setContentRoot(node);
        }
        if (reader == null || reader.getWidth() != w || reader.getHeight() != h) {
            ImageReader old = reader;
            reader = ImageReader.newInstance(w, h, PixelFormat.RGBA_8888, 2,
                    HardwareBuffer.USAGE_CPU_READ_OFTEN | HardwareBuffer.USAGE_GPU_COLOR_OUTPUT);
            renderer.setSurface(reader.getSurface());
            renderer.start();
            if (old != null) old.close();
        }
        node.setPosition(0, 0, w, h);
        RecordingCanvas c = node.beginRecording();
        try {
            c.translate(-v.getScrollX(), -v.getScrollY());
            v.draw(c);
        } finally {
            node.endRecording();
        }
        renderer.forceDrawNextFrame();
        int result = renderer.createRenderRequest().setWaitForPresent(true).syncAndDraw();
        try (Image i = reader.acquireLatestImage()) {
            if (i == null) {
                android.util.Log.w("AXE", "AXE_PAGE no picture " + result);
                return shown;
            }
            Image.Plane p = i.getPlanes()[0];
            int wide = p.getRowStride() / p.getPixelStride();
            shown = sized(shown, w, h);
            if (wide == w) {
                shown.copyPixelsFromBuffer(p.getBuffer());
            } else {
                frame = sized(frame, wide, h);
                frame.copyPixelsFromBuffer(p.getBuffer());
                new Canvas(shown).drawBitmap(frame, 0, 0, copy);
            }
            return shown;
        }
    }

    private static Bitmap sized(Bitmap b, int w, int h) {
        return b != null && !b.isRecycled() && b.getWidth() == w && b.getHeight() == h ? b : Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888);
    }

    private void close() {
        if (renderer != null) {
            renderer.setContentRoot(null);
            renderer.destroy();
        }
        if (reader != null) reader.close();
        renderer = null;
        reader = null;
        shown = frame = null;
    }

    @Override public void onViewAttachedToWindow(View v) {}

    @Override public void onViewDetachedFromWindow(View v) { close(); }
}
