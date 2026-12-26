package org.anyos.axe;

import android.app.ActivityManager;
import android.app.PendingIntent;
import android.content.IIntentSender;
import android.os.*;
import android.util.Log;
import java.util.WeakHashMap;

/**
 * Who made a prepared request. An app shows the services with one who it is, so
 * its word does not count: the services ask the request itself, and whoever made
 * it answers. The answer comes under the identity that the launcher gave to that
 * app, and has to bring the same request, so nobody can pass off that of another.
 */
final class Creator extends Binder {
    private static final int ASK = 0x415801, ANSWER = 0x415802;
    private static final String TOKEN = "org.anyos.axe.Creator";
    private static final WeakHashMap<IBinder, ActivityManager.PendingIntentInfo> known = new WeakHashMap<>();
    private static final ActivityManager.PendingIntentInfo NOBODY = new ActivityManager.PendingIntentInfo(null, -1, false, 0);

    private final IBinder asked;
    private ActivityManager.PendingIntentInfo found = NOBODY;
    private Creator(IBinder asked) { this.asked = asked; }

    /** For a request of another program. */
    static ActivityManager.PendingIntentInfo of(IIntentSender s) {
        IBinder b = s == null ? null : s.asBinder();
        if (b == null || !Partner.inside()) return NOBODY;
        synchronized (known) {
            ActivityManager.PendingIntentInfo i = known.get(b);
            if (i != null) return i;
        }
        Creator c = new Creator(b);
        Parcel p = Parcel.obtain(), r = Parcel.obtain();
        try {
            p.writeInterfaceToken(TOKEN);
            p.writeStrongBinder(c);
            b.transact(ASK, p, r, 0);
        } catch (RemoteException | RuntimeException e) {
            Log.w("AXE", "creator", e);
        } finally {
            p.recycle();
            r.recycle();
        }
        ActivityManager.PendingIntentInfo i;
        synchronized (c) { i = c.found; }
        if (i != NOBODY) synchronized (known) { known.put(b, i); }
        Log.i("AXE", "AXE_CREATOR " + i.getCreatorPackage());
        return i;
    }

    @Override protected boolean onTransact(int code, Parcel p, Parcel reply, int flags) throws RemoteException {
        if (code != ANSWER) return super.onTransact(code, p, reply, flags);
        p.enforceInterface(TOKEN);
        Gate.Client c = Gate.client(getCallingUid());
        if (c == null || p.readStrongBinder() != asked) throw new SecurityException("not the one that was asked");
        int kind = p.readInt();
        boolean fixed = p.readBoolean();
        synchronized (this) {
            if (found == NOBODY) found = new ActivityManager.PendingIntentInfo(c.info.packageName, c.uid, fixed, kind);
        }
        reply.writeNoException();
        return true;
    }

    /** The other side: this process made the request. False if it was asked something else. */
    static boolean answer(Activities.Pending own, int code, Parcel p) throws RemoteException {
        if (code != ASK) return false;
        p.enforceInterface(TOKEN);
        IBinder to = p.readStrongBinder();
        Parcel q = Parcel.obtain(), r = Parcel.obtain();
        try {
            q.writeInterfaceToken(TOKEN);
            q.writeStrongBinder(own);
            q.writeInt(own.kind);
            q.writeBoolean((own.flags & PendingIntent.FLAG_IMMUTABLE) != 0);
            to.transact(ANSWER, q, r, 0);
        } finally {
            q.recycle();
            r.recycle();
        }
        return true;
    }
}
