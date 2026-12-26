package org.anyos.axe;

import android.content.Intent;
import android.content.pm.ActivityInfo;
import android.content.pm.ResolveInfo;
import android.os.Parcel;
import android.util.Log;
import java.util.List;

/**
 * An app starts itself again by asking for an activity and ending. The activity
 * and its extras reach the new start this way. Some apps let a further process
 * ask, after it has ended the first one.
 */
final class Restart {
    /** Null if the request holds something that cannot outlive the process. */
    static byte[] pack(Intent i) {
        Parcel p = Parcel.obtain();
        try {
            i.writeToParcel(p, 0);
            return p.marshall();
        } catch (RuntimeException e) {
            Log.w("AXE", "AXE_RESTART without its request: " + e);
            return null;
        } finally {
            p.recycle();
        }
    }

    /** A further process asks for an activity. True if the app is about to end and starts with it. */
    static boolean takes(Intent intent, String type) {
        List<ResolveInfo> found = Packages.activities(intent, type);
        if (found.isEmpty()) return false;
        ActivityInfo info = found.get(0).activityInfo;
        Intent i = new Intent(intent).setComponent(info.getComponentName());
        return Host.order(pack(i));
    }

    /** Begin with what was asked for before the restart. False if there is nothing. */
    static boolean begin() {
        byte[] data = Host.ordered();
        return data != null && open(data);
    }

    /** Open what `pack` has kept. False if that is not possible. */
    static boolean open(byte[] data) {
        Parcel p = Parcel.obtain();
        try {
            p.unmarshall(data, 0, data.length);
            p.setDataPosition(0);
            Intent i = Intent.CREATOR.createFromParcel(p);
            if (Packages.activities(i, i.getType()).isEmpty()) return false;
            return Activities.start(i, i.getType(), null, null, -1, null) >= 0;
        } catch (RuntimeException e) {
            Log.w("AXE", "AXE_RESTART with a broken request", e);
            return false;
        } finally {
            p.recycle();
        }
    }
    private Restart() {}
}
