package org.anyos.axe;

import android.app.ActivityManager;
import android.app.ActivityThread;
import android.app.IServiceConnection;
import android.app.ServiceStartArgs;
import android.content.*;
import android.content.pm.*;
import android.content.res.CompatibilityInfo;
import android.os.*;
import android.util.Log;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/** Services and broadcasts inside the app process. */
final class Components {
    private static final class Service {
        final Binder token = new Binder();
        final ServiceInfo info;
        boolean started;
        int lastId;
        final Map<Intent.FilterComparison, Binding> bindings = new HashMap<>();
        Service(ServiceInfo i) { info = i; }
    }
    private static final class Binding {
        boolean requested;
        IBinder result;
        boolean ready;
        final List<IServiceConnection> clients = new ArrayList<>();
    }
    private static final Map<String, Service> services = new HashMap<>();
    private static final Map<IBinder, List<IntentFilter>> receivers = new HashMap<>();
    private static final Map<IBinder, IIntentReceiver> receiverObjects = new HashMap<>();

    private static Service service(Intent i) {
        List<ResolveInfo> found = Packages.services(i, null);
        if (found.isEmpty()) return null;
        ServiceInfo info = found.get(0).serviceInfo;
        Service s = services.get(info.name);
        if (s == null) {
            s = new Service(info);
            services.put(info.name, s);
            try {
                Activities.thread.scheduleCreateService(s.token, info, CompatibilityInfo.DEFAULT_COMPATIBILITY_INFO,
                        ActivityManager.PROCESS_STATE_SERVICE);
            } catch (RemoteException e) { throw e.rethrowAsRuntimeException(); }
        }
        return s;
    }

    /** The process a service belongs to. Null if it is this one or there is no such service. */
    private static String elsewhere(Intent i, String instance) {
        List<ResolveInfo> found = Packages.services(i, null);
        if (found.isEmpty()) return null;
        String process = Processes.of(found.get(0).serviceInfo, instance);
        return process.equals(Processes.name()) ? null : process;
    }

    static ComponentName startService(Intent i, boolean foreground) {
        ComponentName partner = Partner.start(i);
        if (partner != null) return partner;
        String other = elsewhere(i, null);
        if (other == null) return startHere(i);
        Processes.call(other, Processes.START, i, null, 0);
        return Packages.services(i, null).get(0).serviceInfo.getComponentName();
    }

    static synchronized ComponentName startHere(Intent i) {
        Service s = service(i);
        if (s == null) return null;
        s.started = true;
        try {
            Activities.thread.scheduleServiceArgs(s.token, new ParceledListSlice<>(new ArrayList<>(Arrays.asList(
                    new ServiceStartArgs(false, ++s.lastId, 0, new Intent(i))))));
        } catch (RemoteException e) { throw e.rethrowAsRuntimeException(); }
        return s.info.getComponentName();
    }

    /** Whether a service still has work that the app gave it. */
    static synchronized boolean working() {
        for (Service s : services.values()) if (s.started) return true;
        return false;
    }

    private static void release(Service s) {
        if (s.started) return;
        for (Binding b : s.bindings.values()) if (!b.clients.isEmpty()) return;
        if (services.remove(s.info.name) != s) return;
        try {
            for (Intent.FilterComparison i : s.bindings.keySet())
                Activities.thread.scheduleUnbindService(s.token, i.getIntent());
            Activities.thread.scheduleStopService(s.token);
        } catch (RemoteException e) { throw e.rethrowAsRuntimeException(); }
    }

    static int stopService(Intent i) {
        String other = elsewhere(i, null);
        if (other == null) return stopHere(i);
        Processes.call(other, Processes.STOP, i, null, 0);
        return 1;
    }

    static synchronized int stopHere(Intent i) {
        List<ResolveInfo> found = Packages.services(i, null);
        Service s = found.isEmpty() ? null : services.get(found.get(0).serviceInfo.name);
        if (s == null) return 0;
        s.started = false;
        release(s);
        return 1;
    }

    static synchronized boolean stopToken(IBinder token, int id) {
        for (Service s : new ArrayList<>(services.values())) if (s.token == token) {
            if (id >= 0 && id != s.lastId) return false;
            s.started = false;
            release(s);
            return true;
        }
        return false;
    }

    static int bind(Intent i, IServiceConnection client, long flags) { return bind(i, null, client, flags); }
    static int bind(Intent i, String instance, IServiceConnection client, long flags) {
        if (Partner.bind(i, client, flags) != 0) return 1;
        String other = elsewhere(i, instance);
        if (other == null) return bindHere(i, client, flags);
        return Processes.bind(other, i, client, flags) ? 1 : 0;
    }

    static synchronized int bindHere(Intent i, IServiceConnection client, long flags) {
        Service s = service(i);
        if (s == null) return 0;
        Intent.FilterComparison key = new Intent.FilterComparison(new Intent(i));
        Binding b = s.bindings.get(key);
        if (b == null) s.bindings.put(key, b = new Binding());
        b.clients.add(client);
        try {
            if (b.ready) client.connected(s.info.getComponentName(), b.result, false);
            else if (!b.requested) {
                b.requested = true;
                Activities.thread.scheduleBindService(s.token, new Intent(i), false,
                        ActivityManager.PROCESS_STATE_SERVICE, 0);
            }
        } catch (RemoteException e) { throw e.rethrowAsRuntimeException(); }
        return 1;
    }

    static synchronized void publish(IBinder token, Intent i, IBinder result) {
        for (Service s : services.values()) if (s.token == token) {
            Binding b = s.bindings.get(new Intent.FilterComparison(i));
            if (b == null) return;
            b.result = result;
            b.ready = true;
            for (IServiceConnection c : new ArrayList<>(b.clients)) try {
                c.connected(s.info.getComponentName(), result, false);
            } catch (RemoteException e) { b.clients.remove(c); }
            return;
        }
    }

    static boolean unbind(IServiceConnection c) { return Partner.unbind(c) || Processes.unbind(c) || unbindHere(c); }
    static synchronized boolean unbindHere(IServiceConnection c) {
        for (Service s : new ArrayList<>(services.values())) for (Binding b : s.bindings.values())
            if (b.clients.removeIf(o -> o.asBinder() == c.asBinder())) { release(s); return true; }
        return false;
    }

    static Intent register(IIntentReceiver r, IntentFilter f) {
        if (r != null) synchronized (receivers) {
            receivers.computeIfAbsent(r.asBinder(), k -> new ArrayList<>()).add(f);
            receiverObjects.put(r.asBinder(), r);
        }
        if (f != null && f.hasAction(Intent.ACTION_BATTERY_CHANGED)) return battery();
        return null;
    }

    static Intent battery() {
        return new Intent(Intent.ACTION_BATTERY_CHANGED).putExtra(BatteryManager.EXTRA_LEVEL, 100)
                .putExtra(BatteryManager.EXTRA_SCALE, 100).putExtra(BatteryManager.EXTRA_PRESENT, true)
                .putExtra(BatteryManager.EXTRA_STATUS, BatteryManager.BATTERY_STATUS_FULL)
                .putExtra(BatteryManager.EXTRA_HEALTH, BatteryManager.BATTERY_HEALTH_GOOD)
                .putExtra(BatteryManager.EXTRA_PLUGGED, BatteryManager.BATTERY_PLUGGED_AC);
    }

    static void unregister(IIntentReceiver r) {
        synchronized (receivers) { receivers.remove(r.asBinder()); receiverObjects.remove(r.asBinder()); }
    }

    private static final class Delivery {
        final ArrayList<Object> targets = new ArrayList<>();
        Intent intent;
        IIntentReceiver done;
        int code;
        String data;
        Bundle extras;
        boolean ordered;
    }
    private static final ArrayList<Delivery> queue = new ArrayList<>();
    private static Delivery current;

    static void broadcast(Intent i, IIntentReceiver done, int code, String data, Bundle extras, boolean ordered) {
        i = new Intent(i);
        String only = i.getPackage() != null ? i.getPackage()
                : i.getComponent() != null ? i.getComponent().getPackageName() : null;
        if (Partner.broadcast(i) || Partner.inside() && only != null && Gate.broadcast(only, i)) only = "";
        Delivery d = new Delivery();
        d.intent = i;
        d.done = done;
        d.code = code;
        d.data = data;
        d.extras = extras;
        d.ordered = ordered;
        if (only == null || Packages.mine(only)) {
            if (i.getComponent() == null) synchronized (receivers) {
                for (Map.Entry<IBinder, List<IntentFilter>> e : receivers.entrySet()) for (IntentFilter f : e.getValue())
                    if (f.match(i.getAction(), i.getType(), i.getScheme(), i.getData(), i.getCategories(), "AXE") >= 0) {
                        d.targets.add(receiverObjects.get(e.getKey()));
                        break;
                    }
            }
            // An implicit broadcast reaches manifest receivers of the same app
            // only when addressed to the package, as on Android 8 and later.
            if (only != null || i.getAction() == null) for (ResolveInfo r : Packages.receivers(i, null)) {
                String process = r.activityInfo.processName;
                if (process.equals(Processes.name())) d.targets.add(r.activityInfo);
                else Processes.call(process, Processes.RECEIVE, new Intent(i).setComponent(r.activityInfo.getComponentName()), null, 0);
            }
        }
        synchronized (queue) { queue.add(d); }
        Activities.main.post(Components::pump);
    }

    private static void pump() {
        while (true) {
            Object target;
            Delivery d;
            synchronized (queue) {
                if (current == null) {
                    if (queue.isEmpty()) return;
                    current = queue.remove(0);
                }
                d = current;
                target = d.targets.isEmpty() ? null : d.targets.remove(0);
                if (target == null) current = null;
            }
            try {
                if (target == null) {
                    if (d.done != null) Activities.thread.scheduleRegisteredReceiver(d.done, d.intent, d.code, d.data,
                            d.extras, false, false, true, 0, ActivityManager.PROCESS_STATE_TOP, Packages.app.uid,
                            Packages.app.packageName);
                } else if (target instanceof IIntentReceiver) {
                    Activities.thread.scheduleRegisteredReceiver((IIntentReceiver) target, new Intent(d.intent), d.code,
                            d.data, d.extras, d.ordered, false, true, 0, ActivityManager.PROCESS_STATE_TOP,
                            Packages.app.uid, Packages.app.packageName);
                    if (d.ordered) return;
                } else {
                    ActivityInfo info = (ActivityInfo) target;
                    Intent i = new Intent(d.intent).setComponent(info.getComponentName());
                    Activities.thread.scheduleReceiver(i, info, CompatibilityInfo.DEFAULT_COMPATIBILITY_INFO, d.code,
                            d.data, d.extras, d.ordered, true, 0, ActivityManager.PROCESS_STATE_TOP,
                            Packages.app.uid, Packages.app.packageName);
                    return; // Continued by finishReceiver.
                }
            } catch (RemoteException e) {
                Log.w("AXE", "broadcast", e);
            }
        }
    }

    static void finishReceiver(IBinder who, int code, String data, Bundle extras, boolean abort) {
        synchronized (queue) {
            if (current == null) return;
            if (current.ordered) {
                current.code = code;
                current.data = data;
                current.extras = extras;
                if (abort) current.targets.clear();
            }
        }
        Activities.main.post(Components::pump);
    }
    private Components() {}
}
