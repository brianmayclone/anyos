package org.anyos.axe;

import android.app.ActivityManager;
import android.app.ContentProviderHolder;
import android.content.Intent;
import android.util.Log;

/** Requests that leave the app. Only plain web and mail links go to anyOS. */
final class External {
    static int start(Activities.Record source, String who, int request, Intent i, String type) {
        String scheme = i.getScheme(), action = i.getAction();
        if (Intent.ACTION_CHOOSER.equals(action)) {
            Intent inner = i.getParcelableExtra(Intent.EXTRA_INTENT, Intent.class);
            if (inner != null) return start(source, who, request, inner, inner.getType());
        }
        if (Intent.ACTION_VIEW.equals(action) && ("https".equals(scheme) || "http".equals(scheme) || "mailto".equals(scheme))) {
            Host.send(Host.OPEN_URL, i.getDataString());
            return ActivityManager.START_SUCCESS;
        }
        if (Intent.ACTION_SEND.equals(action) && i.getStringExtra(Intent.EXTRA_TEXT) != null) {
            Host.send(Host.CLIPBOARD, i.getStringExtra(Intent.EXTRA_TEXT));
            return ActivityManager.START_SUCCESS;
        }
        Log.i("AXE", "AXE_NO_ACTIVITY " + action);
        return ActivityManager.START_INTENT_NOT_RESOLVED;
    }
    static ContentProviderHolder provider(String name) {
        Log.i("AXE", "AXE_NO_PROVIDER " + name);
        return null;
    }
    private External() {}
}
