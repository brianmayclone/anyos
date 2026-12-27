package org.anyos.test.look;

import android.app.Activity;
import android.app.LocaleManager;
import android.app.UiModeManager;
import android.content.Intent;
import android.content.res.Configuration;
import android.os.Bundle;
import android.os.LocaleList;
import android.util.Log;
import android.widget.TextView;

/** Chooses German here and the dark look on a second page. Both pages start anew for it. */
public class Main extends Activity {
    static int starts;
    @Override protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        TextView t = new TextView(this);
        t.setText(look());
        t.setTextSize(30);
        setContentView(t);
        t.postDelayed(() -> step(saved != null), 700);
    }
    String look() {
        Configuration c = getResources().getConfiguration();
        boolean dark = (c.uiMode & Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES;
        return c.getLocales().get(0).getLanguage() + " " + java.util.Locale.getDefault().getLanguage() + (dark ? " dark" : " light");
    }
    void step(boolean again) {
        LocaleManager languages = getSystemService(LocaleManager.class);
        String now = ++starts + (again ? " again " : " first ") + look();
        Log.i("LOOK_TEST", now);
        switch (now) {
            case "1 first en en light":
                languages.setApplicationLocales(LocaleList.forLanguageTags("de-DE"));
                break;
            case "2 again de de light":
                startActivity(new Intent(this, Second.class));
                break;
            case "5 again de de dark":
                boolean good = languages.getApplicationLocales().toLanguageTags().equals("de-DE")
                        && languages.getSystemLocales().get(0).getLanguage().equals("en");
                Log.i("LOOK_TEST", good ? "LOOK_TEST_OK" : "LOOK_TEST_FAILED");
                break;
            case "1 first de de dark":
                // The next start of the app. Back to what the system says.
                languages.setApplicationLocales(LocaleList.getEmptyLocaleList());
                getSystemService(UiModeManager.class).setApplicationNightMode(UiModeManager.MODE_NIGHT_AUTO);
                Log.i("LOOK_TEST", "LOOK_TEST_KEPT");
                break;
            default:
                if (!now.endsWith("en en light")) Log.i("LOOK_TEST", "LOOK_TEST_FAILED");
        }
    }
}
