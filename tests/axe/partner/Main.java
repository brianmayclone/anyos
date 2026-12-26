package org.anyos.test.partner;

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;
import android.util.Log;
import android.widget.*;

/** Opens windows of the shared services and shows what comes back. No account is needed. */
public final class Main extends Activity {
    private TextView text;
    private int left;

    @Override protected void onCreate(Bundle b) {
        super.onCreate(b);
        LinearLayout l = new LinearLayout(this);
        l.setOrientation(LinearLayout.VERTICAL);
        l.addView(text = new TextView(this));
        text.setTextSize(20);
        say("ready");
        add(l, "Choose an account", 1, new Intent("com.google.android.gms.common.account.CHOOSE_ACCOUNT")
                .setPackage("com.google.android.gms").putExtra("allowableAccountTypes", new String[] {"com.google"}));
        add(l, "Settings", 2, new Intent().setClassName("com.google.android.gms", "org.microg.gms.ui.SettingsActivity"));
        add(l, "Again and again", 4, new Intent("com.google.android.gms.common.account.CHOOSE_ACCOUNT").setPackage("com.google.android.gms"));
        add(l, "Not for apps", 3, new Intent().setClassName("com.google.android.gms", "org.microg.gms.ui.AskPushPermission"));
        setContentView(l);
    }
    private void add(LinearLayout l, String name, int request, Intent i) {
        Button b = new Button(this);
        b.setText(name);
        b.setOnClickListener(v -> {
            try {
                left = 3;
                startActivityForResult(i, request);
                say("asked " + request);
            } catch (RuntimeException e) { say("refused " + request + " " + e.getClass().getSimpleName()); }
        });
        l.addView(b, new LinearLayout.LayoutParams(-1, 100));
    }
    @Override protected void onActivityResult(int request, int code, Intent data) {
        say("result " + request + " " + code + " " + (data == null ? "nothing" : String.valueOf(data.getExtras())));
        again(request);
    }
    /** Asks for the next one at once, as apps do between an account and a consent. */
    private void again(int request) {
        if (request != 4 || left-- <= 0) return;
        startActivityForResult(new Intent("com.google.android.gms.common.account.CHOOSE_ACCOUNT").setPackage("com.google.android.gms"), 4);
    }
    private void say(String s) { text.setText(s); Log.i("PARTNERTEST", s); }
}
