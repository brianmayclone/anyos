package org.anyos.axe;

import android.app.ActivityManager;
import android.app.ContentProviderHolder;
import android.app.IServiceConnection;
import android.content.Intent;
import android.content.pm.ProviderInfo;
import android.content.pm.ServiceInfo;
import android.os.*;
import android.util.Log;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/**
 * The processes of one app. The first one has the window and starts the others
 * when a component of theirs is needed. Requests go to the first process, which
 * hands them to the right one.
 */
final class Processes {
    static final int ATTACH = 1, START = 2, STOP = 3, BIND = 4, UNBIND = 5, PROVIDER = 6, ACTIVITY = 7, NETWORK = 8, CLIENT = 9, GATE = 10, GUEST = 11, TELL = 12, ACCOUNTS = 13, RECEIVE = 14;
    private static final int ISOLATED = 99000;
    private static final String TOKEN = "org.anyos.axe.Processes";

    private static final class Other {
        IBinder control;
        android.app.IApplicationThread thread;
        int number;
        final ArrayList<Parcel> waiting = new ArrayList<>();
        final ArrayList<Integer> codes = new ArrayList<>();
    }
    private static final Map<String, Other> others = new HashMap<>();
    /** Which process a connection leads to. */
    private static final Map<IBinder, String> connections = new HashMap<>();
    private static final String own = System.getenv("AXE_PROCESS");
    private static IBinder parent;

    static boolean first() { return own == null; }
    static String name() { return own != null ? own : Packages.app.processName; }

    static String of(ServiceInfo s, String instance) {
        if (isolated(s)) return s.processName + ":" + s.name + ":" + (instance == null ? "0" : instance);
        return instance == null ? s.processName : s.processName + ":" + instance;
    }

    private static boolean isolated(ServiceInfo s) { return (s.flags & ServiceInfo.FLAG_ISOLATED_PROCESS) != 0; }
    private static boolean isolated(String process) {
        for (ServiceInfo s : Packages.allServices())
            if (isolated(s) && process.startsWith(s.processName + ":" + s.name + ":")) return true;
        return false;
    }

    static void install() {
        if (first()) Host.offer(new Requests());
        else if ((parent = Host.parent()) == null) throw new IllegalStateException("no connection to the app");
    }

    /** This process can take requests. */
    static void attached() {
        if (first()) return;
        Parcel p = parcel(own);
        p.writeStrongBinder(new Requests());
        p.writeStrongBinder(Activities.thread.asBinder());
        send(parent, ATTACH, p);
    }

    private static Parcel parcel(String process) {
        Parcel p = Parcel.obtain();
        p.writeInterfaceToken(TOKEN);
        p.writeString(process);
        return p;
    }
    private static void send(IBinder to, int code, Parcel p) {
        try {
            to.transact(code, p, null, IBinder.FLAG_ONEWAY);
        } catch (RemoteException e) {
            Log.w("AXE", "process ended", e);
        } finally {
            p.recycle();
        }
    }

    /** With the lock held: the process, which is started if needed. */
    private static Other running(String process) {
        Other o = others.get(process);
        if (o != null) return o;
        boolean isolated = isolated(process);
        int number = Host.spawn(process, isolated, !isolated && Packages.shows(process));
        Log.i("AXE", "AXE_PROCESS " + process + " " + number + (isolated ? " isolated" : ""));
        if (number < 0) return null;
        others.put(process, o = new Other());
        o.number = number;
        return o;
    }

    /** Where activities of this process run. Null while it starts. */
    static android.app.IApplicationThread thread(String process) {
        synchronized (others) {
            Other o = running(process);
            return o == null ? null : o.thread;
        }
    }
    static android.app.IApplicationThread existing(String process) {
        synchronized (others) {
            Other o = others.get(process);
            return o == null ? null : o.thread;
        }
    }
    static int number(String process) {
        synchronized (others) {
            Other o = others.get(process);
            return o == null ? 0 : o.number;
        }
    }

    /** Hand a request to a process, which is started if needed. */
    private static boolean pass(String process, int code, Parcel p) {
        if (!first()) { send(parent, code, p); return true; }
        Other o;
        synchronized (others) {
            o = running(process);
            if (o == null) { p.recycle(); return false; }
            if (o.control == null) {
                o.waiting.add(p);
                o.codes.add(code);
                return true;
            }
        }
        send(o.control, code, p);
        return true;
    }

    static void network(int server) {
        List<IBinder> all = new ArrayList<>();
        synchronized (others) { for (Other o : others.values()) if (o.control != null) all.add(o.control); }
        for (IBinder control : all) {
            Parcel p = parcel("");
            p.writeInt(server);
            send(control, NETWORK, p);
        }
    }

    static void call(String process, int code, Intent i, IBinder client, long flags) {
        request(process, code, i, client, flags);
    }
    private static boolean request(String process, int code, Intent i, IBinder client, long flags) {
        Parcel p = parcel(process);
        p.writeTypedObject(i, 0);
        p.writeStrongBinder(client);
        p.writeLong(flags);
        return pass(process, code, p);
    }

    static boolean bind(String process, Intent i, IServiceConnection client, long flags) {
        synchronized (connections) { connections.put(client.asBinder(), process); }
        return request(process, BIND, i, client.asBinder(), flags);
    }
    static boolean unbind(IServiceConnection client) {
        String process;
        synchronized (connections) { process = connections.remove(client.asBinder()); }
        if (process == null) return false;
        synchronized (others) { if (first() && !others.containsKey(process)) return true; }
        request(process, UNBIND, null, client.asBinder(), 0);
        return true;
    }

    /** The first process keeps the activities of all, and has the window. */
    static int activity(Intent i, String type, IBinder resultTo, String who, int request) {
        Parcel p = parcel(name()), r = Parcel.obtain();
        try {
            p.writeTypedObject(i, 0);
            p.writeString(type);
            p.writeStrongBinder(resultTo);
            p.writeString(who);
            p.writeInt(request);
            parent.transact(ACTIVITY, p, r, 0);
            return r.readInt();
        } catch (RemoteException e) {
            return ActivityManager.START_CANCELED;
        } finally {
            p.recycle();
            r.recycle();
        }
    }

    /** Tell the first process about an activity, or ask about one. */
    static Bundle client(String what, IBinder activity, Bundle more) {
        Parcel p = parcel(name()), r = Parcel.obtain();
        try {
            if (parent == null) return new Bundle();
            p.writeString(what);
            p.writeStrongBinder(activity);
            p.writeBundle(more);
            parent.transact(CLIENT, p, r, 0);
            Bundle b = r.readBundle(Processes.class.getClassLoader());
            return b == null ? new Bundle() : b;
        } catch (RemoteException e) {
            return new Bundle();
        } finally {
            p.recycle();
            r.recycle();
        }
    }

    static ContentProviderHolder provider(ProviderInfo info) {
        IBinder to = parent;
        if (first()) {
            synchronized (others) {
                Other o = others.get(info.processName);
                to = o == null ? null : o.control;
            }
        }
        if (to == null) { Log.w("AXE", "AXE_UNIMPLEMENTED provider of " + info.processName); return null; }
        Parcel p = parcel(info.processName), r = Parcel.obtain();
        try {
            p.writeString(info.authority.split(";")[0]);
            to.transact(PROVIDER, p, r, 0);
            IBinder b = r.readStrongBinder();
            if (b == null) return null;
            ContentProviderHolder h = new ContentProviderHolder(info);
            h.provider = android.content.ContentProviderNative.asInterface(b);
            h.noReleaseNeeded = true;
            return h;
        } catch (RemoteException e) {
            return null;
        } finally {
            p.recycle();
            r.recycle();
        }
    }

    /** The way to the services that all apps share, which only the first process has. */
    static IBinder gate() {
        Parcel p = parcel(name()), r = Parcel.obtain();
        try {
            parent.transact(GATE, p, r, 0);
            return r.readStrongBinder();
        } catch (RemoteException e) {
            return null;
        } finally {
            p.recycle();
            r.recycle();
        }
    }

    /** Who keeps the accounts. */
    static IBinder accounts() {
        Parcel p = parcel(name()), r = Parcel.obtain();
        try {
            parent.transact(ACCOUNTS, p, r, 0);
            return r.readStrongBinder();
        } catch (RemoteException e) {
            return null;
        } finally {
            p.recycle();
            r.recycle();
        }
    }

    /** In the services that all apps share: who a user or a package is. */
    static Gate.Client guest(int uid, String name) {
        Parcel p = parcel(name()), r = Parcel.obtain();
        try {
            p.writeInt(uid);
            p.writeString(name);
            parent.transact(GUEST, p, r, 0);
            int found = r.readInt();
            return found == 0 ? null : new Gate.Client(found, r.readTypedObject(android.content.pm.PackageInfo.CREATOR));
        } catch (RemoteException e) {
            return null;
        } finally {
            p.recycle();
            r.recycle();
        }
    }
    /** Pass a broadcast to the app of that name. */
    static boolean tell(String name, Intent i) {
        Parcel p = parcel(name()), r = Parcel.obtain();
        try {
            p.writeTypedObject(i, 0);
            p.writeString(name);
            parent.transact(TELL, p, r, 0);
            return r.readInt() != 0;
        } catch (RemoteException e) {
            return false;
        } finally {
            p.recycle();
            r.recycle();
        }
    }

    private static void ended(String process) {
        Log.i("AXE", "AXE_PROCESS_LOST " + process);
        synchronized (others) { others.remove(process); }
        synchronized (connections) { connections.values().removeIf(process::equals); }
        if (Activities.main != null) Activities.main.post(() -> Activities.lost(process));
    }

    private static final class Requests extends Binder {
        @Override protected boolean onTransact(int code, Parcel p, Parcel reply, int flags) throws RemoteException {
            if (code < ATTACH || code > RECEIVE) return super.onTransact(code, p, reply, flags);
            p.enforceInterface(TOKEN);
            String process = p.readString();
            int user = getCallingUid();
            // An isolated process can report that it is ready, nothing else.
            if (first() && user >= ISOLATED) synchronized (others) {
                Other o = others.get(process);
                if (code != ATTACH || o == null || o.control != null || ISOLATED + o.number % 1000 != user)
                    throw new SecurityException("not for isolated processes");
            }
            if (code == ATTACH) {
                IBinder control = p.readStrongBinder();
                android.app.IApplicationThread thread = android.app.IApplicationThread.Stub.asInterface(p.readStrongBinder());
                control.linkToDeath(() -> ended(process), 0);
                synchronized (others) {
                    Other o = others.get(process);
                    if (o == null) return true;
                    for (int i = 0; i < o.waiting.size(); i++) send(control, o.codes.get(i), o.waiting.get(i));
                    o.waiting.clear();
                    o.codes.clear();
                    o.control = control;
                    if (user < ISOLATED) o.thread = thread;
                }
                Activities.main.post(Activities::attached);
                return true;
            }
            if (code == NETWORK) {
                int server = p.readInt();
                Activities.main.post(() -> Network_.changed(server));
                return true;
            }
            if (code == PROVIDER) {
                android.content.IContentProvider c = android.app.ActivityThread.currentApplication().getContentResolver()
                        .acquireProvider(p.readString());
                reply.writeStrongBinder(c == null ? null : c.asBinder());
                return true;
            }
            if (code == GUEST) {
                int uid = p.readInt();
                String name = p.readString();
                Gate.Client c = !Partner.inside() ? null : name == null ? Gate.client(uid) : Gate.client(name);
                reply.writeInt(c == null ? 0 : c.uid);
                if (c != null) reply.writeTypedObject(c.info, 0);
                return true;
            }
            if (code == ACCOUNTS) {
                reply.writeStrongBinder(Accounts.place());
                return true;
            }
            if (code == GATE) {
                reply.writeStrongBinder(Partner.gate());
                return true;
            }
            if (code == CLIENT) {
                String what = p.readString();
                IBinder activity = p.readStrongBinder();
                reply.writeBundle(Activities.client(process, what, activity, p.readBundle(Processes.class.getClassLoader())));
                return true;
            }
            Intent i = p.readTypedObject(Intent.CREATOR);
            if (i != null) i.prepareToEnterProcess(true, android.content.AttributionSource.myAttributionSource());
            if (code == TELL) {
                reply.writeInt(Partner.inside() && Gate.broadcast(p.readString(), i) ? 1 : 0);
                return true;
            }
            if (code == ACTIVITY) {
                String type = p.readString();
                IBinder to = p.readStrongBinder();
                String who = p.readString();
                reply.writeInt(Restart.takes(i, type) ? ActivityManager.START_SUCCESS
                        : Activities.start(i, type, to, who, p.readInt(), null));
                return true;
            }
            IBinder client = p.readStrongBinder();
            long bind = p.readLong();
            boolean here = process.equals(name());
            if (!here) {
                if (code == BIND) bind(process, i, IServiceConnection.Stub.asInterface(client), bind);
                else if (code == UNBIND) unbind(IServiceConnection.Stub.asInterface(client));
                else call(process, code, i, null, 0);
                return true;
            }
            switch (code) {
                case RECEIVE: Components.broadcast(i, null, 0, null, null, false); break;
                case START: Components.startHere(i); break;
                case STOP: Components.stopHere(i); break;
                case BIND: Components.bindHere(i, IServiceConnection.Stub.asInterface(client), bind); break;
                case UNBIND: Components.unbindHere(IServiceConnection.Stub.asInterface(client)); break;
            }
            return true;
        }
    }
    private Processes() {}
}
