package org.anyos.test.insist;

import android.app.Activity;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.os.Handler;
import android.util.Log;

/** Asks for messages, is refused, opens the settings, comes back and asks again, forever. */
public class Main extends Activity {
    private int asked;
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        new Handler().postDelayed(() -> Log.i("INSIST_TEST", (asked > 3 && asked < 40 ? "INSIST_TEST_OK " : "INSIST_TEST_FAILED ") + asked), 5000);
    }
    @Override protected void onResume() {
        super.onResume();
        asked++;
        requestPermissions(new String[] {"android.permission.READ_SMS"}, 1);
    }
    @Override public void onRequestPermissionsResult(int request, String[] names, int[] results) {
        startActivityForResult(new Intent("android.settings.APPLICATION_DETAILS_SETTINGS",
                Uri.fromParts("package", getPackageName(), null)), 2);
    }
}
