package org.anyos.test.awake;

import android.app.Activity;
import android.graphics.Color;
import android.os.Bundle;
import android.os.PowerManager;
import android.util.Log;
import android.view.KeyEvent;
import android.view.WindowManager;
import android.widget.TextView;

/**
 * Keeps the display on like a player of films without sound. A tap pauses and goes on.
 * The key W holds a wake lock like a download that is never given back.
 */
public class Main extends Activity {
    private boolean playing;
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        TextView v = new TextView(this);
        v.setTextSize(32);
        v.setOnClickListener(w -> play(v, !playing));
        setContentView(v);
        play(v, true);
    }
    @Override public boolean onKeyDown(int code, KeyEvent e) {
        if (code != KeyEvent.KEYCODE_W || e.getRepeatCount() > 0) return super.onKeyDown(code, e);
        getSystemService(PowerManager.class).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "test:work").acquire();
        Log.i("AWAKE_TEST", "WORKING");
        return true;
    }
    private void play(TextView v, boolean on) {
        playing = on;
        if (on) getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        else getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        v.setText(on ? "Playing" : "Paused");
        v.setBackgroundColor(on ? Color.rgb(200, 230, 200) : Color.LTGRAY);
        Log.i("AWAKE_TEST", on ? "PLAYING" : "PAUSED");
    }
}
