package org.anyos.test.pictures;

import android.app.Activity;
import android.os.Bundle;
import android.util.Log;

/** Gives pictures as decoders and cameras make them to Vulkan, as Flutter does with videos. */
public class Main extends Activity {
    static { System.loadLibrary("pictures"); }
    /** What went wrong, or null. */
    static native String run();
    @Override public void onCreate(Bundle b) {
        super.onCreate(b);
        String wrong = run();
        Log.i("PICTURES", wrong == null ? "PICTURES_OK" : "PICTURES_FAILED " + wrong);
    }
}
