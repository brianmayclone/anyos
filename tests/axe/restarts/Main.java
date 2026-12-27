package org.anyos.test.restarts;

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;
import android.os.Handler;
import android.os.Process;
import android.widget.TextView;

/**
 * Ends like an app with its own report of errors: a page in another process, then the end of this one.
 * It does so after a moment, or when its window closes before that. Then it must stay closed.
 */
public class Main extends Activity {
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        TextView t = new TextView(this);
        t.setText("Main");
        setContentView(t);
        new Handler().postDelayed(this::fail, 4000);
    }
    @Override protected void onPause() {
        super.onPause();
        fail();
    }
    private void fail() {
        startActivity(new Intent(this, Report.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_CLEAR_TASK));
        Process.killProcess(Process.myPid());
    }
}
