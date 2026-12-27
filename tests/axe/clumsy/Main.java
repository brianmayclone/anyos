package org.anyos.test.clumsy;

import android.app.Activity;
import android.os.Bundle;
import android.os.Handler;

/** Ends, and fails while it cleans up. The app has to end without a message: exit code 0. */
public class Main extends Activity {
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        new Handler().postDelayed(this::finish, 2000);
    }
    @Override protected void onDestroy() {
        super.onDestroy();
        throw new IllegalStateException("clumsy");
    }
}
