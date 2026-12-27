package org.anyos.test.partner;

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;
import android.util.Log;
import android.widget.*;

/** Opens windows of the shared services and shows what comes back. No account is needed. */
public final class Main extends Activity {
    /** Null while the app runs without a window. */
    static Main shown;
    private TextView text;
    private int left;

    @Override protected void onCreate(Bundle b) {
        super.onCreate(b);
        shown = this;
        LinearLayout l = new LinearLayout(this);
        l.setOrientation(LinearLayout.VERTICAL);
        l.addView(text = new TextView(this));
        text.setTextSize(14);
        text.setLines(2);
        say("ready");
        opened(getIntent());
        add(l, "Choose an account", 1, new Intent("com.google.android.gms.common.account.CHOOSE_ACCOUNT")
                .setPackage("com.google.android.gms").putExtra("allowableAccountTypes", new String[] {"com.google"}));
        add(l, "Choose in Android's list", 6, android.accounts.AccountManager.newChooseAccountIntent(
                null, null, new String[] {"com.google"}, null, null, null, null));
        add(l, "Settings", 2, new Intent().setClassName("com.google.android.gms", "org.microg.gms.ui.SettingsActivity"));
        Button which = button(l, "Which accounts?");
        which.setOnClickListener(v -> new Thread(() -> {
            android.accounts.AccountManager m = android.accounts.AccountManager.get(this);
            StringBuilder s = new StringBuilder("sees");
            for (android.accounts.Account a : m.getAccountsByType("com.google")) {
                s.append(' ').append(a.name).append(' ');
                try { s.append("password ").append(m.getPassword(a)); } catch (SecurityException e) { s.append("keeps its password"); }
            }
            // It lists the right of the system in its package, which must not help.
            Intent keeper = new Intent("android.accounts.AccountAuthenticator").setPackage("com.google.android.gms");
            boolean bound = bindService(keeper, new android.content.ServiceConnection() {
                @Override public void onServiceConnected(android.content.ComponentName n, android.os.IBinder b) {
                    android.os.Parcel p = android.os.Parcel.obtain(), r = android.os.Parcel.obtain();
                    try {
                        p.writeInterfaceToken("android.accounts.IAccountAuthenticator");
                        p.writeStrongBinder(new android.os.Binder());
                        p.writeString("com.google");
                        b.transact(5, p, r, 0);  // editProperties
                        r.readException();
                        Log.i("PARTNERTEST", "FAILED: reached the keeper of the accounts");
                    } catch (SecurityException e) { Log.i("PARTNERTEST", "the keeper refuses");
                    } catch (android.os.RemoteException e) { Log.i("PARTNERTEST", "the keeper ended"); }
                }
                @Override public void onServiceDisconnected(android.content.ComponentName n) {}
            }, BIND_AUTO_CREATE);
            Log.i("PARTNERTEST", "bound " + bound);
            runOnUiThread(() -> say(s.toString()));
        }).start());
        // Asks for messages. The services have to find out by themselves who asks.
        for (boolean honest : new boolean[] {true, false}) button(l, honest ? "Messages" : "Messages for nobody").setOnClickListener(v -> {
            Intent i = new Intent("com.google.iid.TOKEN_REQUEST").setPackage("com.google.android.gms");
            android.app.PendingIntent own = android.app.PendingIntent.getBroadcast(this, 0, new Intent("nothing").setPackage(getPackageName()),
                    android.app.PendingIntent.FLAG_IMMUTABLE);
            if (!honest) {  // one that nobody made
                android.os.Parcel q = android.os.Parcel.obtain();
                q.writeStrongBinder(new android.os.Binder());
                q.setDataPosition(0);
                own = android.app.PendingIntent.readPendingIntentOrNullFromParcel(q);
                q.recycle();
            }
            i.putExtra("app", own);
            i.putExtra("sender", "0").putExtra("scope", "GCM").putExtra("kid", "|ID|1|");
            i.putExtra("google.messenger", new android.os.Messenger(new android.os.Handler(getMainLooper(), m -> {
                android.os.Bundle got = m.obj instanceof Intent ? ((Intent) m.obj).getExtras() : m.getData();
                StringBuilder s = new StringBuilder("answer");
                if (got != null) for (String k : got.keySet()) s.append(' ').append(k).append('=').append(got.get(k));
                say(s.toString());
                return true;
            })));
            sendBroadcast(i);
            say("asked for messages");
        });
        // Needs a network, and registers the device with Google.
        button(l, "Message to itself").setOnClickListener(v -> Echo.run(this, s -> runOnUiThread(() -> say(s))));
        button(l, "Three notifications").setOnClickListener(v -> { for (String s : new String[] {"First", "Second", "Third"}) Push.notice(this, s); });
        add(l, "Again and again", 4, new Intent("com.google.android.gms.common.account.CHOOSE_ACCOUNT").setPackage("com.google.android.gms"));
        add(l, "Not for apps", 3, new Intent().setClassName("com.google.android.gms", "org.microg.gms.ui.AskPushPermission"));
        setContentView(l);
    }
    private void add(LinearLayout l, String name, int request, Intent i) {
        button(l, name).setOnClickListener(v -> {
            try {
                left = 3;
                startActivityForResult(i, request);
                say("asked " + request);
            } catch (RuntimeException e) { say("refused " + request + " " + e.getClass().getSimpleName()); }
        });
    }
    private Button button(LinearLayout l, String name) {
        Button b = new Button(this);
        b.setText(name);
        l.addView(b, new LinearLayout.LayoutParams(-1, 80));
        return b;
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
    @Override protected void onNewIntent(Intent i) { opened(i); }
    /** Which notification the user has clicked on. */
    private void opened(Intent i) { if (i.hasExtra("said")) say("clicked " + i.getStringExtra("said")); }
    private void say(String s) { text.setText(s); Log.i("PARTNERTEST", s); }
}
