package org.anyos.test.awake;

import android.app.Activity;
import android.graphics.Color;
import android.os.Bundle;
import android.util.Log;
import android.view.WindowManager;
import android.widget.TextView;

/** Keeps the display on like a player of films without sound. A tap pauses and goes on. */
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
    private void play(TextView v, boolean on) {
        playing = on;
        if (on) getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        else getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        v.setText(on ? "Playing" : "Paused");
        v.setBackgroundColor(on ? Color.rgb(200, 230, 200) : Color.LTGRAY);
        Log.i("AWAKE_TEST", on ? "PLAYING" : "PAUSED");
    }
}
