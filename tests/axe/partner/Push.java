package org.anyos.test.partner;

import android.app.*;
import android.content.*;
import android.util.Log;

/** Hears messages of the services. */
public final class Push extends BroadcastReceiver {
    @Override public void onReceive(Context c, Intent i) {
        Log.i("PARTNERTEST", "push " + i.getAction() + " " + i.getExtras());
        if (!"com.google.android.c2dm.intent.RECEIVE".equals(i.getAction())) return;
        NotificationManager m = c.getSystemService(NotificationManager.class);
        m.createNotificationChannel(new NotificationChannel("push", "Messages", NotificationManager.IMPORTANCE_DEFAULT));
        m.notify((int) System.currentTimeMillis(), new Notification.Builder(c, "push").setSmallIcon(android.R.drawable.ic_dialog_email)
                .setContentTitle("New message").setContentText("It came through the internet").build());
        // Without a window an app must not open one.
        if (Main.shown == null) c.startActivity(new Intent(c, Main.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
    }
}
