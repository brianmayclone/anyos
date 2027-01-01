package org.anyos.axe;

import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.HardwareRenderer;
import android.graphics.PixelFormat;
import android.graphics.Rect;
import android.graphics.RecordingCanvas;
import android.graphics.RenderNode;
import android.hardware.HardwareBuffer;
import android.media.Image;
import android.media.ImageReader;
import android.view.Surface;
import android.view.ViewRootImpl;
import java.lang.reflect.Field;
import java.util.Map;
import java.util.WeakHashMap;

/**
 * Recorded layers (RenderNode) and shaders of apps in windows that are drawn in software. Android
 * refuses them there, but some versions of Compose use them without asking, for
 * example while an entry leaves a list. Such a layer is drawn on its own by
 * Android's renderer, and the window gets the picture.
 */
final class Layers extends Canvas {
    private static final Map<Surface, Boolean> known = new WeakHashMap<>();
    private static final int LARGEST = 4096;

    private Layers() {
        // Shaders of the app work in software too, Android only does not allow them.
        setHwFeaturesInSwModeEnabled(true);
    }

    /** Give the window a canvas that knows layers. */
    static void watch(ViewRootImpl root) {
        if (root == null || known.containsKey(root.mSurface)) return;
        known.put(root.mSurface, true);
        try {
            Field f = Surface.class.getDeclaredField("mCanvas");
            f.setAccessible(true);
            f.set(root.mSurface, new Layers());
        } catch (ReflectiveOperationException e) {
            android.util.Log.w("AXE", e);
        }
    }

    // A RecordingCanvas belongs to one view. Software drawing shares the
    // window canvas. Use the bounds that View.draw installs after save and
    // translation, before intersection with damage or application clips.
    private final ViewBounds bounds = new ViewBounds();

    private static boolean viewClip() {
        // View.draw -> clipRect -> viewClip. Other clips only restrict paint.
        return dalvik.system.VMStack.getStackClass2() == android.view.View.class;
    }

    @Override public boolean clipRect(int left, int top, int right, int bottom) {
        boolean visible = super.clipRect(left, top, right, bottom);
        if (viewClip()) bounds.enter(getSaveCount(), right - left, bottom - top);
        return visible;
    }

    @Override public void restoreToCount(int count) {
        super.restoreToCount(count);
        bounds.restore(count);
    }

    @Override public void restore() {
        super.restore();
        bounds.restore(getSaveCount());
    }

    @Override public int getWidth() {
        return bounds.width != 0 ? bounds.width : super.getWidth();
    }

    @Override public int getHeight() {
        return bounds.height != 0 ? bounds.height : super.getHeight();
    }

    @Override public void drawRenderNode(RenderNode node) {
        Rect seen = new Rect();
        if (!node.hasDisplayList() || !getClipBounds(seen)) return;
        // What the layer covers in this canvas, with room for its shadow.
        int room = (int) Math.ceil(node.getElevation()) * 2;
        android.graphics.RectF area = new android.graphics.RectF(-room, -room, node.getWidth() + room, node.getHeight() + room);
        android.graphics.Matrix m = new android.graphics.Matrix();
        node.getMatrix(m);
        m.postTranslate(node.getLeft(), node.getTop());
        m.mapRect(area);
        Rect part = new Rect();
        area.roundOut(part);
        if (node.getClipToBounds() && !part.intersect(seen)) return;
        if (!node.getClipToBounds()) part.set(seen);
        if (part.isEmpty() || part.width() > LARGEST || part.height() > LARGEST) return;
        Bitmap b = picture(node, part);
        if (b == null) return;
        drawBitmap(b, part.left, part.top, null);
        b.recycle();
    }

    // The renderer of the last layer. An animation draws the same size again and again.
    private static HardwareRenderer renderer;
    private static ImageReader reader;

    private static void prepare(int w, int h) {
        if (reader != null && reader.getWidth() == w && reader.getHeight() == h) return;
        if (renderer == null) {
            renderer = new HardwareRenderer();
            renderer.setOpaque(false);
        }
        ImageReader old = reader;
        reader = ImageReader.newInstance(w, h, PixelFormat.RGBA_8888, 2,
                HardwareBuffer.USAGE_CPU_READ_OFTEN | HardwareBuffer.USAGE_GPU_COLOR_OUTPUT);
        renderer.setSurface(reader.getSurface());
        renderer.start();
        if (old != null) old.close();
    }

    private static Bitmap picture(RenderNode node, Rect part) {
        int w = part.width(), h = part.height();
        try {
            prepare(w, h);
            RenderNode top = new RenderNode("layer");
            top.setPosition(0, 0, w, h);
            RecordingCanvas c = top.beginRecording();
            c.translate(-part.left, -part.top);
            c.enableZ();
            c.drawRenderNode(node);
            c.disableZ();
            top.endRecording();
            renderer.setContentRoot(top);
            renderer.forceDrawNextFrame(); // Otherwise a second layer in the same frame is left out.
            int result = renderer.createRenderRequest().setWaitForPresent(true).syncAndDraw();
            try (Image i = reader.acquireNextImage()) {
                if (i == null) {
                    android.util.Log.w("AXE", "AXE_LAYER no picture " + result);
                    return null;
                }
                Image.Plane p = i.getPlanes()[0];
                int wide = p.getRowStride() / p.getPixelStride();
                Bitmap b = Bitmap.createBitmap(wide, h, Bitmap.Config.ARGB_8888);
                b.copyPixelsFromBuffer(p.getBuffer());
                if (wide == w) return b;
                Bitmap cut = Bitmap.createBitmap(b, 0, 0, w, h);
                b.recycle();
                return cut;
            } finally {
                renderer.setContentRoot(null); // Keep nothing of the app.
            }
        } catch (RuntimeException e) {
            android.util.Log.w("AXE", "AXE_LAYER", e);
            return null;
        }
    }
}
