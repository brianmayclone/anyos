package org.anyos.test.restarts;

import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
import android.widget.TextView;

public class Report extends Activity {
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        TextView t = new TextView(this);
        t.setText("Report");
        setContentView(t);
    }
    @Override protected void onResume() { super.onResume(); Log.i("RESTARTS", "report shown"); }
    @Override protected void onPause() { super.onPause(); Log.i("RESTARTS", "report closes"); }
}
