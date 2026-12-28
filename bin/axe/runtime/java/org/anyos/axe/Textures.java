package org.anyos.axe;

import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.HardwareRenderer;
import android.graphics.Matrix;
import android.graphics.Paint;
import android.graphics.SurfaceTexture;
import android.graphics.TextureLayer;
import android.view.TextureView;
import android.view.View;
import android.view.ViewGroup;
import android.view.ViewRootImpl;
import android.webkit.WebView;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.WeakHashMap;

/**
 * TextureViews in windows that are drawn in software. Android gives such a view
 * a layer only with a graphics driver. Here the layer is ours (textures.cpp),
 * and the parent draws the picture as the finished drawing of the view. Web pages
 * get their pictures from Pages.
 */
final class Textures {
    private static final int DRAWN = 0x8000; // View.PFLAG_DRAWING_CACHE_VALID
    private static final Map<View, List<View>> found = new WeakHashMap<>();
    private static final Map<TextureView, Picture> pictures = new WeakHashMap<>();
    private static final Paint smooth = new Paint(Paint.FILTER_BITMAP_FLAG);
    private static HardwareRenderer renderer;
    private static Field layer, surface, listener, matrix, updated, cache, flags;
    private static Method window, update;

    /** The frame as it came, and as the view shows it. */
    private static final class Picture { Bitmap frame, shown; }

    static native long create();
    static native long size(long layer);

    static void watch(ViewRootImpl root) {
        final View top = root == null ? null : root.getView();
        if (top == null || found.containsKey(top)) return;
        found.put(top, new ArrayList<>());
        final java.lang.ref.WeakReference<View> ref = new java.lang.ref.WeakReference<>(top);
        top.getViewTreeObserver().addOnGlobalLayoutListener(() -> {
            List<View> list = found.get(ref.get());
            if (list == null) return;
            list.clear();
            collect(ref.get(), list);
            for (View v : list) show(v);
        });
        top.getViewTreeObserver().addOnPreDrawListener(() -> {
            List<View> list = found.get(ref.get());
            if (list != null) for (View v : list.toArray(new View[0])) show(v);
            return true;
        });
    }

    private static void collect(View v, List<View> out) {
        if (v instanceof TextureView || v instanceof WebView) out.add(v);
        if (v instanceof ViewGroup) for (int i = 0; i < ((ViewGroup) v).getChildCount(); i++) collect(((ViewGroup) v).getChildAt(i), out);
    }

    private static Field field(Class<?> c, String name) throws ReflectiveOperationException {
        Field f = c.getDeclaredField(name);
        f.setAccessible(true);
        return f;
    }

    private static void prepare() throws ReflectiveOperationException {
        layer = field(TextureView.class, "mLayer");
        surface = field(TextureView.class, "mSurface");
        listener = field(TextureView.class, "mListener");
        matrix = field(TextureView.class, "mMatrix");
        updated = field(TextureView.class, "mUpdateSurface");
        cache = field(View.class, "mDrawingCache");
        flags = field(View.class, "mPrivateFlags");
        window = TextureView.class.getDeclaredMethod("nCreateNativeWindow", SurfaceTexture.class);
        window.setAccessible(true);
        update = TextureView.class.getDeclaredMethod("applyUpdate");
        update.setAccessible(true);
        // Only the partner in calls about layers. It never draws.
        renderer = (HardwareRenderer) sun.misc.Unsafe.getUnsafe().allocateInstance(HardwareRenderer.class);
    }

    private static void show(View v) {
        int w = v.getWidth(), h = v.getHeight();
        if (w <= 0 || h <= 0 || !v.isAttachedToWindow() || !v.isShown()) return;
        try {
            if (renderer == null) prepare();
            if (v instanceof TextureView) show((TextureView) v, w, h);
            else give(v, Pages.picture((WebView) v, (flags.getInt(v) & DRAWN) == 0));
        } catch (ReflectiveOperationException e) {
            android.util.Log.w("AXE", e);
        }
    }

    private static void show(TextureView v, int w, int h) {
        try {
            TextureLayer l = (TextureLayer) layer.get(v);
            if (l == null) {
                long own = create();
                if (own == 0) return;
                Method adopt = TextureLayer.class.getDeclaredMethod("adoptTextureLayer", HardwareRenderer.class, long.class);
                adopt.setAccessible(true);
                l = (TextureLayer) adopt.invoke(null, renderer, own);
                layer.set(v, l);
                boolean fresh = surface.get(v) == null;
                if (fresh) {
                    surface.set(v, new SurfaceTexture(false));
                    window.invoke(v, surface.get(v));
                }
                attach(v, l, w, h);
                TextureView.SurfaceTextureListener listening = (TextureView.SurfaceTextureListener) listener.get(v);
                if (fresh && listening != null) listening.onSurfaceTextureAvailable((SurfaceTexture) surface.get(v), w, h);
            } else if (updated.getBoolean(v)) {
                attach(v, l, w, h);
            }
            update.invoke(v);
            draw(v, l, w, h);
        } catch (java.lang.reflect.InvocationTargetException e) {
            if (e.getCause() instanceof RuntimeException) throw (RuntimeException) e.getCause(); // From the app itself.
            android.util.Log.w("AXE", e);
        } catch (ReflectiveOperationException e) {
            android.util.Log.w("AXE", e);
        }
    }

    private static void attach(TextureView v, TextureLayer l, int w, int h) throws ReflectiveOperationException {
        SurfaceTexture t = (SurfaceTexture) surface.get(v);
        updated.setBoolean(v, false);
        if (t == null || t.isReleased()) return;
        l.setSurfaceTexture(t);
        t.setDefaultBufferSize(w, h);
        t.setOnFrameAvailableListener((SurfaceTexture.OnFrameAvailableListener) field(TextureView.class, "mUpdateListener").get(v), v.getHandler());
        // A frame may have come before.
        Method again = TextureView.class.getDeclaredMethod("updateLayer");
        again.setAccessible(true);
        again.invoke(v);
    }

    private static void draw(TextureView v, TextureLayer l, int w, int h) throws ReflectiveOperationException {
        Method handle = TextureLayer.class.getDeclaredMethod("getDeferredLayerUpdater");
        handle.setAccessible(true);
        long size = size((long) handle.invoke(l));
        Picture p = pictures.get(v);
        // Android recycles the drawing when the view leaves its window.
        if (p == null || p.shown != null && p.shown.isRecycled()) pictures.put(v, p = new Picture());
        if (size == 0) {
            // Nothing yet. An empty drawing keeps Android from making a large one.
            if (p.shown == null) p.shown = Bitmap.createBitmap(1, 1, Bitmap.Config.ARGB_8888);
        } else {
            int fw = (int) (size >> 32), fh = (int) size;
            if (p.frame == null || p.frame.getWidth() != fw || p.frame.getHeight() != fh) p.frame = Bitmap.createBitmap(fw, fh, Bitmap.Config.ARGB_8888);
            if (!l.copyInto(p.frame)) return;
            Matrix own = (Matrix) matrix.get(v);
            if (fw == w && fh == h && own.isIdentity()) {
                p.shown = p.frame;
            } else {
                if (p.shown == null || p.shown == p.frame || p.shown.getWidth() != w || p.shown.getHeight() != h)
                    p.shown = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888);
                else p.shown.eraseColor(0);
                Matrix m = new Matrix();
                m.setScale((float) w / fw, (float) h / fh);
                m.postConcat(own);
                new Canvas(p.shown).drawBitmap(p.frame, m, smooth);
            }
        }
        give(v, p.shown);
    }

    /** Let the parent draw this picture in place of the view. Without one the view draws itself. */
    private static void give(View v, Bitmap picture) throws ReflectiveOperationException {
        if (picture != null) picture.setDensity(v.getResources().getDisplayMetrics().densityDpi);
        cache.set(v, picture);
        if (picture == null) return;
        flags.setInt(v, flags.getInt(v) | DRAWN);
    }
}
