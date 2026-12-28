package org.anyos.test.pictures;

import android.app.Activity;
import android.graphics.ImageFormat;
import android.graphics.Rect;
import android.hardware.HardwareBuffer;
import android.media.Image;
import android.media.ImageReader;
import android.media.ImageWriter;
import android.os.Bundle;
import android.util.Log;

/** Gives pictures as decoders and cameras make them to Vulkan, as Flutter does with videos. */
public class Main extends Activity {
    static { System.loadLibrary("pictures"); }
    /** What went wrong, or null. */
    static native String run();
    /** The same for a buffer of this app. */
    static native String show(HardwareBuffer b);
    /** The rows of a decoder are longer than the video is wide. An app must not get to see the rest. */
    private static String padding() {
        try (ImageReader reader = ImageReader.newInstance(384, 64, ImageFormat.YUV_420_888, 3,
                     HardwareBuffer.USAGE_GPU_SAMPLED_IMAGE | HardwareBuffer.USAGE_CPU_READ_OFTEN | HardwareBuffer.USAGE_CPU_WRITE_OFTEN);
             ImageWriter writer = ImageWriter.newInstance(reader.getSurface(), 2)) {
            for (int width : new int[] {360, 384, 360}) {
                Image in = writer.dequeueInputImage();
                in.setCropRect(new Rect(0, 0, width, 64));
                writer.queueInputImage(in);
                try (Image out = reader.acquireNextImage(); HardwareBuffer b = out.getHardwareBuffer()) {
                    if (b.getWidth() != width || b.getHeight() != 64)
                        return "a picture " + width + " wide came as " + b.getWidth() + "x" + b.getHeight();
                    String wrong = show(b);
                    if (wrong != null) return width + " wide: " + wrong;
                }
            }
            return null;
        } catch (RuntimeException e) {
            return e.toString();
        }
    }
    @Override public void onCreate(Bundle b) {
        super.onCreate(b);
        String wrong = run();
        if (wrong == null) wrong = padding();
        Log.i("PICTURES", wrong == null ? "PICTURES_OK" : "PICTURES_FAILED " + wrong);
    }
}
