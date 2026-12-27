package org.anyos.test.look;

import android.app.UiModeManager;
import android.util.Log;

public class Second extends Main {
    @Override void step(boolean again) {
        Log.i("LOOK_TEST", ++starts + " second " + look());
        if (again) finish();
        else getSystemService(UiModeManager.class).setApplicationNightMode(UiModeManager.MODE_NIGHT_YES);
    }
}
