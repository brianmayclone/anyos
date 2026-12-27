package org.anyos.test.terminal;

import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
import android.widget.TextView;

/** Runs the shell of Android in a terminal, as apps with a command line do. */
public class Main extends Activity {
    static { System.loadLibrary("terminal"); }
    /** What went wrong, or null. */
    static native String run();
    @Override public void onCreate(Bundle b) {
        super.onCreate(b);
        TextView view = new TextView(this);
        view.setTextSize(20);
        setContentView(view);
        String wrong = run();
        Log.i("TERMINAL", wrong == null ? "TERMINAL_OK" : "TERMINAL_FAILED " + wrong);
        view.setText(wrong == null ? "The terminal works" : wrong);
    }
}
