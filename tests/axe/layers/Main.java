package org.anyos.test.layers;

import android.app.Activity;
import android.graphics.*;
import android.media.Image;
import android.media.ImageReader;
import android.os.Bundle;
import android.util.Log;
import android.view.PixelCopy;
import android.view.View;

/**
 * Draws a recorded layer and a shader straight into the window, as Compose does, and looks
 * at the picture. Then it draws with the graphics driver into a surface of its own.
 */
public class Main extends Activity {
    private static final int BACK = 0xff202020, LAYER = 0xffe03030, INNER = 0xff30a0e0;
    private int frames;
    private long began;
    private final RuntimeShader shader = new RuntimeShader("half4 main(float2 p) { return p.x < 200 ? half4(0, 1, 0, 1) : half4(0, 0, 1, 1); }");

    @Override protected void onCreate(Bundle b) {
        super.onCreate(b);
        final RenderNode inner = new RenderNode("inner"), layer = new RenderNode("layer");
        inner.setPosition(20, 20, 60, 60);
        Canvas c = inner.beginRecording();
        c.drawColor(INNER);
        inner.endRecording();
        layer.setPosition(100, 200, 300, 300);
        View v = new View(this) {
            @Override protected void onDraw(Canvas canvas) {
                canvas.drawColor(BACK);
                Canvas r = layer.beginRecording();
                r.drawColor(LAYER);
                ((RecordingCanvas) r).drawRenderNode(inner);
                layer.endRecording();
                layer.setAlpha(1f);
                layer.setTranslationX(frames % 2 == 0 ? 0 : 10);
                canvas.drawRenderNode(layer);
                canvas.save();
                canvas.translate(0, 200);
                layer.setTranslationX(0);
                layer.setAlpha(.5f);
                canvas.drawRenderNode(layer);
                canvas.restore();
                Paint p = new Paint();
                p.setShader(shader);
                canvas.drawRect(100, 550, 300, 600, p);
                if (frames++ == 0) began = System.nanoTime();
                if (frames < 60) invalidate();
                else if (frames == 60) post(this::look);
            }
            private void look() {
                Log.i("LAYER_TEST", "frame " + (System.nanoTime() - began) / 59 / 1000 + " us");
                View all = Main.this.getWindow().getDecorView();
                int[] at = new int[2];
                getLocationInWindow(at);
                final int y = at[1]; // Below the title.
                Bitmap out = Bitmap.createBitmap(all.getWidth(), all.getHeight(), Bitmap.Config.ARGB_8888);
                PixelCopy.request(Main.this.getWindow(), out, result -> {
                    // 60 frames: the last one is shifted by 10.
                    int half = 0xff802828;
                    boolean ok = result == 0 && near(out, 105, y + 250, BACK) && near(out, 305, y + 250, LAYER) && near(out, 140, y + 240, INNER)
                            && near(out, 250, y + 450, half) && near(out, 250, y + 350, BACK)
                            && near(out, 150, y + 570, 0xff00ff00) && near(out, 250, y + 570, 0xff0000ff) && driver();
                    Log.i("LAYER_TEST", ok ? "LAYER_TEST_OK" : "LAYER_TEST_FAILED " + result);
                }, getHandler());
            }
        };
        setContentView(v);
    }

    private static boolean driver() {
        try (ImageReader r = ImageReader.newInstance(64, 64, PixelFormat.RGBA_8888, 2)) {
            Canvas c = r.getSurface().lockHardwareCanvas();
            c.drawColor(LAYER);
            r.getSurface().unlockCanvasAndPost(c);
            for (int i = 0; i < 100; i++) {
                try (Image m = r.acquireNextImage()) {
                    if (m == null) {
                        android.os.SystemClock.sleep(20);
                        continue;
                    }
                    int is = m.getPlanes()[0].getBuffer().order(java.nio.ByteOrder.LITTLE_ENDIAN).getInt(0);
                    Log.i("LAYER_TEST", "surface " + Integer.toHexString(is));
                    return is == 0xff3030e0;
                }
            }
        }
        Log.i("LAYER_TEST", "nothing in the surface");
        return false;
    }

    private static boolean near(Bitmap b, int x, int y, int want) {
        int is = b.getPixel(x, y), off = 0;
        for (int s = 0; s < 32; s += 8) off = Math.max(off, Math.abs((is >> s & 255) - (want >> s & 255)));
        if (off > 3) Log.i("LAYER_TEST", x + "," + y + " is " + Integer.toHexString(is) + ", not " + Integer.toHexString(want));
        return off <= 3;
    }
}
