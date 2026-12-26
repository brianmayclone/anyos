package org.anyos.test.partner;

import android.content.*;
import android.util.Log;

/** Hears messages of the services. */
public final class Push extends BroadcastReceiver {
    @Override public void onReceive(Context c, Intent i) {
        Log.i("PARTNERTEST", "push " + i.getAction() + " " + i.getExtras());
    }
}
