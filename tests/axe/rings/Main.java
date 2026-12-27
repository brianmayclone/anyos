package org.anyos.test.rings;

import android.app.Activity;
import android.os.Bundle;

/** 100 threads build pipelines at the same time, more than there are command rings. */
public class Main extends Activity {
    static { System.loadLibrary("rings"); }
    static native void run();
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        // Its alarm would still go off later in a process that stays.
        new Thread(() -> { run(); System.exit(0); }).start();
    }
}
