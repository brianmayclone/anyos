package org.anyos.axe;

import android.app.Activity;
import android.app.AlertDialog;
import android.os.Bundle;

/** Asks the user whether apps may get messages through Google. */
public final class Question extends Activity {
    static final String APP = "app";
    static final int YES = RESULT_OK, NO = RESULT_FIRST_USER;

    @Override protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        String app = getIntent().getStringExtra(APP);
        boolean german = "de".equals(getResources().getConfiguration().getLocales().get(0).getLanguage());
        new AlertDialog.Builder(this)
                .setTitle(german ? "Nachrichten für „" + app + "“ empfangen?" : "Receive messages for “" + app + "”?")
                .setMessage(german ? "Dafür wird dieser Computer bei Google angemeldet, ohne Konto. Das gilt dann für alle Android-Apps."
                        : "This registers your computer with Google, without an account. It then applies to all Android apps.")
                .setPositiveButton(german ? "Erlauben" : "Allow", (d, w) -> setResult(YES))
                .setNegativeButton(german ? "Nicht erlauben" : "Don't Allow", (d, w) -> setResult(NO))
                .setOnDismissListener(d -> finish())
                .show();
    }
}
