package org.anyos.test.front;

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;
import android.util.Log;
import java.util.ArrayList;
import java.util.Arrays;

/** Opens a second page and comes back. Each page learns when it is the one in front. */
public class Main extends Activity {
    static final ArrayList<String> seen = new ArrayList<>();
    String name() { return "first"; }
    @Override protected void onResume() {
        super.onResume();
        seen.add(name() + " resumed");
    }
    @Override protected void onPause() {
        super.onPause();
        seen.add(name() + " paused");
    }
    @Override public void onTopResumedActivityChanged(boolean top) {
        super.onTopResumedActivityChanged(top);
        seen.add(name() + (top ? " in front" : " behind"));
        if (top) getWindow().getDecorView().postDelayed(this::next, 700);
    }
    private int fronts;
    void next() {
        if (fronts++ == 0) { startActivity(new Intent(this, Second.class)); return; }
        ArrayList<String> want = new ArrayList<>(Arrays.asList("first resumed", "first in front", "first behind", "first paused",
                "second resumed", "second in front", "second behind", "second paused", "first resumed", "first in front"));
        Log.i("FRONT_TEST", seen.equals(want) ? "FRONT_TEST_OK" : "FRONT_TEST_FAILED " + seen);
    }
}
