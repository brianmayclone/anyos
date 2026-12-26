package org.anyos.axe;

import android.app.IServiceConnection;
import android.content.AttributionSourceState;
import android.content.Intent;
import android.content.pm.*;
import android.os.*;
import android.util.Log;
import java.io.File;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/**
 * Inside the services that all apps share: the only thing an app can reach.
 * Who asks is not up to the app. The launcher names it before the app runs
 * and passes its package, so that its signature can be read here.
 */
final class Gate extends Binder {
    static final String TOKEN = "org.anyos.axe.Gate";
    static final int HELLO = 1, BIND = 2, UNBIND = 3, START = 4, BROADCAST = 5, PROVIDER = 6, ACTIVITY = 7, SENDER = 8, ACCOUNTS = 9;
    private static final int USERS = 10200;

    static final class Client {
        final int uid;
        final PackageInfo info;
        IBinder guest;
        /** What the user knows it by. */
        String label;
        final List<IServiceConnection> connections = new ArrayList<>();
        Client(int uid, PackageInfo info) { this.uid = uid; this.info = info; }
        boolean requests(String permission) {
            return info.requestedPermissions != null && java.util.Arrays.asList(info.requestedPermissions).contains(permission);
        }
    }
    private static final Map<Integer, Client> clients = new HashMap<>();
    private static int next;

    /** Without apps the services end after this time. The next app starts them again. */
    private static final long IDLE_MS = 120_000;
    private static final Runnable idle = () -> {
        synchronized (clients) { if (!clients.isEmpty() || Push.stays() && !Gate.alone) return; }
        Log.i("AXE", "AXE_SERVICES idle");
        System.exit(0);
    };
    private static volatile boolean alone;
    /** The program that kept the services running has ended. */
    static void alone() {
        alone = true;
        rest();
    }
    static void rest() {
        Activities.main.removeCallbacks(idle);
        Activities.main.postDelayed(idle, IDLE_MS);
    }

    /** This is the first process of the services. */
    static boolean here() { return Partner.inside() && Processes.first(); }

    static void open() {
        rest();
        Host.offerPeers(new Gate());
        Keeper.open();
        Push.begin();
        Thread t = new Thread(() -> {
            for (Object[] news; (news = Host.accept()) != null; ) {
                String name = (String) news[0];
                int[] files = (int[]) news[1];  // the connection, then the package
                if (name.startsWith("!")) { Screen.offered(name.substring(1), files[0], files[1]); continue; }
                try {
                    int uid;
                    synchronized (clients) { uid = USERS + next++ % 9000; }
                    Client c = read(name, uid, files[1]);
                    synchronized (clients) { clients.put(uid, c); }
                    Host.peer(files[0], uid);
                    Log.i("AXE", "AXE_GUEST " + name + " " + uid);
                } catch (Exception e) {
                    Log.w("AXE", "guest " + name, e);
                    Host.close(files[0]);
                }
                Host.close(files[1]);
            }
        }, "axe-gate");
        t.setDaemon(true);
        t.start();
    }

    private static Client read(String name, int uid, int file) throws Exception {
        File apk = new File("/proc/self/fd/" + file);
        PackageParser parser = new PackageParser();
        parser.setDisplayMetrics(Display.metrics());
        PackageParser.Package p = parser.parseMonolithicPackage(apk, 0);
        if (!name.equals(p.packageName)) throw new SecurityException(p.packageName + " is not " + name);
        PackageParser.collectCertificates(p, true);
        p.applicationInfo.uid = uid;
        p.applicationInfo.metaData = p.mAppMetaData;
        PackageInfo i = PackageParser.generatePackageInfo(p, new int[0], Packages.ALL, 0, 0,
                new java.util.HashSet<>(p.requestedPermissions), android.content.pm.pkg.FrameworkPackageUserState.DEFAULT);
        i.applicationInfo = p.applicationInfo;
        Client c = new Client(uid, i);
        c.label = label(i.applicationInfo, apk);
        return c;
    }
    private static String label(ApplicationInfo a, File apk) {
        CharSequence name = a.nonLocalizedLabel;
        if (a.labelRes != 0) try {
            android.content.res.AssetManager assets = new android.content.res.AssetManager.Builder()
                    .addApkAssets(android.content.res.ApkAssets.loadFromPath(apk.getPath())).build();
            name = new android.content.res.Resources(assets, Display.metrics(), Display.configuration()).getText(a.labelRes);
        } catch (java.io.IOException | RuntimeException e) { /* then the package has to do */ }
        String s = String.valueOf(name == null ? a.packageName : name).replaceAll("\\s+", " ").trim();
        return s.length() > 40 ? s.substring(0, 40) : s;
    }

    static Client client(int uid) {
        if (uid < USERS || uid >= USERS + 9000) return null;
        synchronized (clients) {
            Client c = clients.get(uid);
            if (c != null || Processes.first()) return c;
        }
        return remember(Processes.guest(uid, null));
    }
    /** Further processes of the services ask the first one. */
    private static Client remember(Client c) {
        if (c != null) synchronized (clients) { clients.put(c.uid, c); }
        return c;
    }
    static Client client(String name) {
        if (!Processes.first()) return remember(Processes.guest(0, name));
        synchronized (clients) {
            Client found = null;
            for (Client c : clients.values()) if (c.info.packageName.equals(name) && (found == null || c.guest != null)) found = c;
            return found;
        }
    }

    /** Pass a broadcast on to the app it names. Messages for a closed app wait. False if nobody gets it. */
    static boolean broadcast(String name, Intent i) {
        if (!Processes.first()) return Processes.tell(name, i);
        if (Mailbox.takes(i) && !Mailbox.fresh(i)) {
            Log.i("AXE", "AXE_MESSAGE again for " + name);
            return true;
        }
        Client c = client(name);
        IBinder to = c == null ? null : c.guest;
        if (deliver(to, i)) return true;
        if (!Mailbox.takes(i) || !Push.stays()) return false;
        Mailbox.put(name, i);
        // It may have come in between, and found nothing.
        c = client(name);
        if (c != null && c.guest != null) hand(c);
        return true;
    }
    /** Give an app what has waited for it. */
    private static void hand(Client c) {
        for (Intent i : Mailbox.take(c.info.packageName)) if (!deliver(c.guest, i)) Mailbox.keep(c.info.packageName, i);
    }
    private static boolean deliver(IBinder to, Intent i) {
        if (to == null) return false;
        Parcel p = Partner.parcel();
        try {
            i = new Intent(i);
            i.prepareToLeaveProcess(true);
            p.writeTypedObject(i, 0);
            return to.transact(BROADCAST, p, null, FLAG_ONEWAY);
        } catch (RemoteException e) {
            return false;
        } finally {
            p.recycle();
        }
    }

    /** Only the launcher of an app can open the window of the services. */
    static void window(Client c) {
        IBinder to = c.guest;
        Parcel p = Partner.parcel();
        try {
            if (to != null) to.transact(ACTIVITY, p, null, FLAG_ONEWAY);
        } catch (RemoteException e) { /* it has just ended */
        } finally {
            p.recycle();
        }
    }

    /** Whether an app has a permission, as far as the services know. */
    static boolean granted(int uid, String permission) {
        Client c = client(uid);
        if (c == null || !c.requests(permission)) return false;
        for (PackageParser.Permission p : Packages.pkg.permissions) if (p.info.name.equals(permission))
            return p.info.getProtection() == PermissionInfo.PROTECTION_NORMAL;
        // An app may list what it likes. Only what Android gives to everyone counts:
        // the rest belongs to the system, or the user would have to grant it.
        return Permissions.everyone(permission);
    }

    private static void gone(Client c) {
        List<IServiceConnection> left;
        synchronized (clients) {
            clients.remove(c.uid);
            left = new ArrayList<>(c.connections);
        }
        for (IServiceConnection s : left) Components.unbind(s);
        Activities.dismiss(c);
        rest();
        Log.i("AXE", "AXE_GUEST_LEFT " + c.info.packageName);
    }

    /** The component must be open to other apps, and to this one if it asks for a permission. */
    private static void allow(ComponentInfo info, String permission, Client c) {
        if (!info.exported) throw new SecurityException(info.name + " is not exported");
        if (permission != null && !granted(c.uid, permission)) throw new SecurityException(info.name + " needs " + permission);
    }

    @Override protected boolean onTransact(int code, Parcel p, Parcel reply, int flags) throws RemoteException {
        if (code < HELLO || code > ACCOUNTS) return super.onTransact(code, p, reply, flags);
        p.enforceInterface(TOKEN);
        Client c = client(getCallingUid());
        if (c == null) throw new SecurityException("unknown");
        if (code == HELLO) {
            IBinder guest = p.readStrongBinder();
            guest.linkToDeath(() -> gone(c), 0);
            c.guest = guest;
            reply.writeNoException();
            reply.writeStrongBinder(this);
            hand(c);
            return true;
        }
        if (code == ACCOUNTS) {
            reply.writeNoException();
            reply.writeStrongBinder(Accounts.place());
            return true;
        }
        if (code == PROVIDER) {
            String name = p.readString();
            ProviderInfo info = Packages.authority(name);
            if (info == null) throw new SecurityException("no provider " + name);
            if (!info.exported) throw new SecurityException(name + " is not exported");  // The rest it checks itself.
            android.content.IContentProvider to = android.app.ActivityThread.currentApplication().getContentResolver().acquireProvider(name);
            reply.writeNoException();
            reply.writeStrongBinder(to == null ? null : new Provider(to.asBinder()));
            return true;
        }
        Intent i = p.readTypedObject(Intent.CREATOR);
        if (i != null) i.prepareToEnterProcess(true, android.content.AttributionSource.myAttributionSource());
        IBinder client = p.readStrongBinder();
        long how = p.readLong();
        String more = p.readString();
        IBinder answer = p.readStrongBinder();
        int done = 0;
        if (code == ACTIVITY) {
            List<ResolveInfo> found = Packages.activities(i, i.getType());
            if (!found.isEmpty()) {
                ActivityInfo info = found.get(0).activityInfo;
                allow(info, info.permission, c);
                done = Activities.serve(info, i, c, more, answer) ? 1 : 0;
            }
        } else if (code == SENDER) {
            // One the services made themselves, so it may lead to what is not open to others.
            Intent to = client instanceof Activities.Pending ? ((Activities.Pending) client).activity(i) : null;
            List<ResolveInfo> found = to == null ? new ArrayList<>() : Packages.activities(to, to.getType());
            if (!found.isEmpty()) done = Activities.serve(found.get(0).activityInfo, to, c, more, answer) ? 1 : 0;
        } else if (code == UNBIND) {
            IServiceConnection s = IServiceConnection.Stub.asInterface(client);
            synchronized (clients) { c.connections.removeIf(o -> o.asBinder() == client); }
            done = Components.unbind(s) ? 1 : 0;
        } else if (code == BROADCAST) {
            List<ResolveInfo> found = Packages.receivers(i, null);
            for (ResolveInfo r : found) allow(r.activityInfo, r.activityInfo.permission, c);
            // Those that code registers cannot say who may call them, so only the declared ones hear apps.
            Push.when(i, c, () -> {
                for (ResolveInfo r : found) Components.broadcast(new Intent(i).setComponent(r.activityInfo.getComponentName()), null, 0, null, null, false);
            });
            done = found.size();
        } else {
            List<ResolveInfo> found = Packages.services(i, null);
            if (!found.isEmpty()) {
                ServiceInfo info = found.get(0).serviceInfo;
                allow(info, info.permission, c);
                if (code == START) {
                    done = 1;
                    Push.when(i, c, () -> Components.startService(i, false));
                }
                else {
                    IServiceConnection s = IServiceConnection.Stub.asInterface(client);
                    synchronized (clients) { c.connections.add(s); }
                    int[] bound = {1};
                    Push.when(i, c, () -> {
                        // The app may have given up while the user was asked.
                        synchronized (clients) { if (!c.connections.contains(s)) return; }
                        bound[0] = Components.bind(i, s, how);
                        if (bound[0] == 0) synchronized (clients) { c.connections.remove(s); }
                    });
                    done = bound[0];
                }
            }
        }
        reply.writeNoException();
        reply.writeInt(done);
        return true;
    }

    /** A provider for apps. Every request says who sends it: that is replaced by what we know. */
    private static final class Provider extends Binder {
        private final IBinder to;
        Provider(IBinder to) { this.to = to; }
        @Override public String getInterfaceDescriptor() { return android.content.IContentProvider.descriptor; }
        @Override protected boolean onTransact(int code, Parcel p, Parcel reply, int flags) throws RemoteException {
            if (code == INTERFACE_TRANSACTION) { reply.writeString(getInterfaceDescriptor()); return true; }
            Client c = client(getCallingUid());
            if (c == null || code < FIRST_CALL_TRANSACTION || code > LAST_CALL_TRANSACTION) return false;
            Parcel q = Parcel.obtain();
            try {
                if (code == android.content.IContentProvider.CREATE_CANCELATION_SIGNAL_TRANSACTION) {
                    q.appendFrom(p, 0, p.dataSize());
                } else {
                    p.enforceInterface(getInterfaceDescriptor());
                    AttributionSourceState s = AttributionSourceState.CREATOR.createFromParcel(p);
                    AttributionSourceState own = new AttributionSourceState();
                    own.pid = -1;
                    own.uid = c.uid;
                    own.packageName = c.info.packageName;
                    own.attributionTag = s.attributionTag;
                    own.token = new Binder();
                    own.next = new AttributionSourceState[0];
                    q.writeInterfaceToken(getInterfaceDescriptor());
                    own.writeToParcel(q, 0);
                    q.appendFrom(p, p.dataPosition(), p.dataAvail());
                }
                q.setDataPosition(0);
                return to.transact(code, q, reply, flags);
            } finally {
                q.recycle();
            }
        }
    }
}
