package org.anyos.test.partner;

import android.app.*;
import android.content.*;
import android.util.Log;

/** Hears messages of the services. */
public final class Push extends BroadcastReceiver {
    @Override public void onReceive(Context c, Intent i) {
        Log.i("PARTNERTEST", "push " + i.getAction() + " " + i.getExtras());
        if (!"com.google.android.c2dm.intent.RECEIVE".equals(i.getAction())) return;
        notice(c, "It came through the internet");
        // Without a window an app must not open one.
        if (Main.shown == null) c.startActivity(new Intent(c, Main.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
    }
    private static int count;
    /** A click on it opens the window, which says the text. */
    static void notice(Context c, String text) {
        NotificationManager m = c.getSystemService(NotificationManager.class);
        m.createNotificationChannel(new NotificationChannel("push", "Messages", NotificationManager.IMPORTANCE_DEFAULT));
        Intent open = new Intent(c, Main.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_SINGLE_TOP).putExtra("said", text);
        m.notify((int) System.currentTimeMillis() + count, new Notification.Builder(c, "push").setSmallIcon(android.R.drawable.ic_dialog_email)
                .setContentTitle("New message").setContentText(text).setAutoCancel(true)
                .setContentIntent(PendingIntent.getActivity(c, ++count, open, PendingIntent.FLAG_IMMUTABLE)).build());
    }
}
