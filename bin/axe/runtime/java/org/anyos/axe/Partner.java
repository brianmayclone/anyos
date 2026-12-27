package org.anyos.axe;

import android.app.ContentProviderHolder;
import android.app.IServiceConnection;
import android.content.ComponentName;
import android.content.Intent;
import android.content.pm.*;
import android.os.*;
import android.util.Log;
import java.io.File;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * The free services that stand in for those of Google, as an app sees them.
 * They run once for all apps in a container of their own. Here is their
 * description, and the way to them. An app that never asks pays nothing.
 */
final class Partner {
    static final String NAME = "com.google.android.gms", SHOP = "com.android.vending";
    static final int UID = 10101;
    private static final File APK = new File("/product/app/gms/gms.apk"), SHOP_APK = new File("/product/app/gms/shop.apk");

    private static PackageParser.Package pkg;
    private static PackageInfo info, shop;
    private static IBinder gate;
    private static final Set<IBinder> bound = new HashSet<>();

    /** This process belongs to the services themselves. */
    static boolean inside() { return System.getenv("AXE_GATE_FD") != null; }
    static boolean is(String name) { return (NAME.equals(name) || SHOP.equals(name)) && !inside() && APK.exists(); }

    private static PackageParser.Package parse(File apk) {
        try {
            PackageParser parser = new PackageParser();
            parser.setDisplayMetrics(Display.metrics());
            PackageParser.Package p = parser.parsePackage(apk, 0);
            ApplicationInfo a = p.applicationInfo;
            a.uid = UID;
            a.flags |= ApplicationInfo.FLAG_SYSTEM;
            a.metaData = p.mAppMetaData;
            a.sourceDir = a.publicSourceDir = apk.getPath();
            a.setCodePath(apk.getPath());
            a.setBaseCodePath(apk.getPath());
            // Code of the services that runs in an app keeps its files there.
            a.dataDir = a.credentialProtectedDataDir = a.deviceProtectedDataDir = Packages.app.dataDir;
            a.primaryCpuAbi = Packages.SYSTEM_ABI;
            // The library for maps is loaded right from the package.
            a.nativeLibraryDir = apk.getPath() + "!/lib/" + Packages.SYSTEM_ABI;
            for (PackageParser.Activity c : p.activities) fix(c.info, c.metaData, a);
            for (PackageParser.Activity c : p.receivers) fix(c.info, c.metaData, a);
            for (PackageParser.Service c : p.services) fix(c.info, c.metaData, a);
            for (PackageParser.Provider c : p.providers) fix(c.info, c.metaData, a);
            return p;
        } catch (PackageParser.PackageParserException e) {
            Log.w("AXE", "partner", e);
            return null;
        }
    }
    private static void fix(ComponentInfo c, Bundle meta, ApplicationInfo a) { c.metaData = meta; c.applicationInfo = a; }

    private static PackageInfo describe(PackageParser.Package p) {
        PackageInfo i = PackageParser.generatePackageInfo(p, new int[0], Packages.ALL & ~(PackageManager.GET_SIGNATURES
                | PackageManager.GET_SIGNING_CERTIFICATES), 0, 0, new HashSet<>(),
                android.content.pm.pkg.FrameworkPackageUserState.DEFAULT);
        i.applicationInfo = p.applicationInfo;
        sign(i, p);
        return i;
    }
    static void sign(PackageInfo i, PackageParser.Package p) {
        i.signatures = signature(p);
        if (i.signatures != null) try {
            i.signingInfo = new SigningInfo(new SigningDetails(i.signatures, SigningDetails.SignatureSchemeVersion.SIGNING_BLOCK_V2));
        } catch (java.security.cert.CertificateException e) {
            Log.w("AXE", "partner signature", e);
        }
    }
    /** Apps only talk to services with this signature. The package itself names it, for systems that support it. */
    static Signature[] signature(PackageParser.Package p) {
        Object value = p.mAppMetaData == null ? null : p.mAppMetaData.get("fake-signature");
        try {
            if (value instanceof Integer) {
                android.content.res.AssetManager assets = new android.content.res.AssetManager.Builder()
                        .addApkAssets(android.content.res.ApkAssets.loadFromPath(p.applicationInfo.sourceDir)).build();
                value = new android.content.res.Resources(assets, Display.metrics(), Display.configuration()).getString((Integer) value);
            }
            return value instanceof String ? new Signature[] {new Signature((String) value)} : null;
        } catch (java.io.IOException | RuntimeException e) {
            Log.w("AXE", "partner signature", e);
            return null;
        }
    }

    private static synchronized boolean load() {
        if (pkg == null && !inside() && APK.exists() && (pkg = parse(APK)) != null) info = describe(pkg);
        return pkg != null;
    }
    static synchronized PackageInfo info(String name) {
        if (SHOP.equals(name)) {
            // Its presence is all that apps need. It sells nothing and vouches for nothing.
            PackageParser.Package p = shop == null && SHOP_APK.exists() ? parse(SHOP_APK) : null;
            if (p != null) {
                shop = describe(p);
                shop.activities = shop.receivers = null;
                shop.services = null;
                shop.providers = null;
            }
            return shop;
        }
        return load() ? info : null;
    }

    private static boolean addressed(Intent i) {
        if (i.getSelector() != null && i.getComponent() == null) i = i.getSelector();
        ComponentName n = i.getComponent();
        return is(n != null ? n.getPackageName() : i.getPackage()) && NAME.equals(n != null ? n.getPackageName() : i.getPackage());
    }
    private static <C extends PackageParser.Component<? extends PackageParser.IntentInfo>, I extends ComponentInfo> List<ResolveInfo>
            query(List<C> all, java.util.function.Function<C, I> get, Packages.Fill<I> fill, Intent i, String type) {
        ArrayList<ResolveInfo> out = new ArrayList<>();
        for (ResolveInfo r : Packages.query(all, get, fill, i, type)) if (r.getComponentInfo().exported) out.add(r);
        return out;
    }
    static List<ResolveInfo> services(Intent i, String type) {
        if (!addressed(i) || !load()) return new ArrayList<>();
        return query(pkg.services, c -> c.info, (r, c) -> r.serviceInfo = c, i, type);
    }
    static List<ResolveInfo> activities(Intent i, String type) {
        if (!addressed(i) || !load()) return new ArrayList<>();
        return query(pkg.activities, c -> c.info, (r, c) -> r.activityInfo = c, i, type);
    }
    static List<ResolveInfo> receivers(Intent i, String type) {
        if (!addressed(i) || !load()) return new ArrayList<>();
        return query(pkg.receivers, c -> c.info, (r, c) -> r.activityInfo = c, i, type);
    }
    static ProviderInfo authority(String name) {
        // Only a few names are asked for in vain, so do not read the package for the others.
        if (name == null || !name.startsWith("com.google.") || inside() || !load()) return null;
        for (PackageParser.Provider p : pkg.providers) if (p.info.exported && p.info.authority != null)
            for (String a : p.info.authority.split(";")) if (a.equals(name)) return p.info;
        return null;
    }

    /** The way to the services, which start if needed. Null if they cannot be reached. */
    static synchronized IBinder gate() {
        if (gate != null && gate.isBinderAlive()) return gate;
        gate = null;
        if (!Processes.first()) return gate = Processes.gate();
        // The services may just be ending. The next try reaches new ones.
        for (int left = 3; connect() && --left > 0; ) android.os.SystemClock.sleep(300);
        return gate;
    }
    /** Whether they were there but ended before they answered. */
    private static boolean connect() {
        int socket = Host.partner();
        IBinder root = socket < 0 ? null : Host.peer(socket, UID);
        if (root == null) { Log.w("AXE", "AXE_NO_PARTNER"); return false; }
        Parcel p = parcel(), r = Parcel.obtain();
        try {
            p.writeStrongBinder(new Guest());
            root.transact(Gate.HELLO, p, r, 0);
            r.readException();
            gate = r.readStrongBinder();
            Log.i("AXE", "AXE_PARTNER ready");
            return false;
        } catch (android.os.DeadObjectException e) {
            Log.i("AXE", "AXE_PARTNER ended");
            return true;
        } catch (RemoteException | RuntimeException e) {
            Log.w("AXE", "partner", e);
            return false;
        } finally {
            p.recycle();
            r.recycle();
        }
    }
    /** Who keeps the accounts. Null if the services cannot be reached. */
    static IBinder accounts() {
        IBinder to = gate();
        if (to == null) return null;
        Parcel p = parcel(), r = Parcel.obtain();
        try {
            to.transact(Gate.ACCOUNTS, p, r, 0);
            r.readException();
            return r.readStrongBinder();
        } catch (RemoteException | RuntimeException e) {
            Log.w("AXE", "partner", e);
            return null;
        } finally {
            p.recycle();
            r.recycle();
        }
    }
    static Parcel parcel() {
        Parcel p = Parcel.obtain();
        p.writeInterfaceToken(Gate.TOKEN);
        return p;
    }
    private static boolean ask(int code, Intent i, IBinder client, long flags, String more) {
        return ask(code, i, client, flags, more, null);
    }
    private static boolean ask(int code, Intent i, IBinder client, long flags, String more, IBinder reply) {
        try {
            return pass(code, i, client, flags, more, reply);
        } catch (android.os.DeadObjectException e) {
            Log.i("AXE", "AXE_PARTNER ended");
        }
        // They ended before this request. What they knew of the app is gone, so only a new request makes sense.
        if (code == Gate.UNBIND) return false;
        try {
            return pass(code, i, client, flags, more, reply);
        } catch (android.os.DeadObjectException e) {
            Log.w("AXE", "partner", e);
            return false;
        }
    }
    private static boolean pass(int code, Intent i, IBinder client, long flags, String more, IBinder reply)
            throws android.os.DeadObjectException {
        IBinder to = gate();
        if (to == null) return false;
        Parcel p = parcel(), r = Parcel.obtain();
        try {
            i = i == null ? null : new Intent(i);
            if (i != null) i.prepareToLeaveProcess(true);
            p.writeTypedObject(i, 0);
            p.writeStrongBinder(client);
            p.writeLong(flags);
            p.writeString(more);
            p.writeStrongBinder(reply);
            to.transact(code, p, r, 0);
            r.readException();
            return r.readInt() != 0;
        } catch (android.os.DeadObjectException e) {
            throw e;
        } catch (RemoteException | RuntimeException e) {
            Log.w("AXE", "partner", e);
            return false;
        } finally {
            p.recycle();
            r.recycle();
        }
    }

    static int bind(Intent i, IServiceConnection client, long flags) {
        List<ResolveInfo> found = services(i, null);
        if (found.isEmpty()) return 0;
        if (!ask(Gate.BIND, target(i, found), client.asBinder(), flags, null)) return 0;
        synchronized (bound) { bound.add(client.asBinder()); }
        return 1;
    }
    static boolean unbind(IServiceConnection client) {
        synchronized (bound) { if (!bound.remove(client.asBinder())) return false; }
        ask(Gate.UNBIND, null, client.asBinder(), 0, null);
        return true;
    }
    private static Intent target(Intent i, List<ResolveInfo> found) {
        return new Intent(i).setComponent(found.get(0).getComponentInfo().getComponentName());
    }
    static ComponentName start(Intent i) {
        List<ResolveInfo> found = services(i, null);
        if (found.isEmpty()) return null;
        Intent to = target(i, found);
        return ask(Gate.START, to, null, 0, null) ? to.getComponent() : null;
    }
    /** Where a result of the services arrives, once. */
    static final class Reply extends Binder implements IBinder.DeathRecipient {
        private Activities.Record source;
        private final String who;
        private final int request;
        Reply(Activities.Record source, String who, int request) { this.source = source; this.who = who; this.request = request; }

        static Reply to(Activities.Record source, String who, int request) {
            IBinder from = source == null || request < 0 ? null : gate();
            if (from == null) return null;
            Reply r = new Reply(source, who, request);
            try { from.linkToDeath(r, 0); } catch (RemoteException e) { /* asking them fails as well */ }
            return r;
        }
        private void end(int code, Intent data) {
            Activities.Record to;
            synchronized (this) { to = source; source = null; }
            // It may be the account that the user chose for this app.
            if (data != null && data.hasExtra(android.accounts.AccountManager.KEY_ACCOUNT_NAME)) Accounts.Local.chosen();
            if (to != null) Activities.deliver(to, who, request, code, data);
        }
        @Override public void binderDied() { end(android.app.Activity.RESULT_CANCELED, null); }
        @Override protected boolean onTransact(int code, Parcel p, Parcel reply, int flags) throws RemoteException {
            if (code != Gate.ACTIVITY) return super.onTransact(code, p, reply, flags);
            p.enforceInterface(Gate.TOKEN);
            int result = p.readInt();
            Intent i = p.readTypedObject(Intent.CREATOR);
            if (i != null) i.prepareToEnterProcess(true, android.content.AttributionSource.myAttributionSource());
            end(result, i);
            return true;
        }
        static void send(IBinder to, int code, Intent data) {
            Parcel p = parcel();
            try {
                data = data == null ? null : new Intent(data);
                if (data != null) data.prepareToLeaveProcess(true);
                p.writeInt(code);
                p.writeTypedObject(data, 0);
                to.transact(Gate.ACTIVITY, p, null, IBinder.FLAG_ONEWAY);
            } catch (RemoteException | RuntimeException e) {
                Log.w("AXE", "result", e);
            } finally {
                p.recycle();
            }
        }
    }
    private static String name(Activities.Record source) { return source == null ? null : source.info.name; }

    /** Show an activity of the services. False if it is none of theirs. */
    static boolean activity(Intent i, String type, Activities.Record source, String who, int request) {
        List<ResolveInfo> found = activities(i, type);
        // The list of accounts belongs to the system, and the services keep it.
        boolean accounts = !inside() && Accounts.choice(i.getComponent());
        if (found.isEmpty() && !accounts) return false;
        Reply r = Reply.to(source, who, request);
        if (!ask(Gate.ACTIVITY, accounts ? i : target(i, found), null, 0, name(source), r) || !Host.partnerWindow()) {
            if (r != null) r.binderDied();  // The services may still answer, but only once.
            else if (accounts) Activities.deliver(source, who, request, android.app.Activity.RESULT_CANCELED, null);
        }
        return true;
    }
    /** The same for one that they have prepared. */
    static boolean start(android.content.IIntentSender s, Intent fill, Activities.Record source, String who, int request) {
        return s != null && ask(Gate.SENDER, fill, s.asBinder(), 0, name(source), Reply.to(source, who, request))
                && Host.partnerWindow();
    }
    /** True if the broadcast was meant for the services. */
    static boolean broadcast(Intent i) {
        if (!addressed(i)) return false;
        ask(Gate.BROADCAST, i, null, 0, null);
        return true;
    }

    private static final Map<String, IBinder> providers = new HashMap<>();
    static ContentProviderHolder provider(ProviderInfo info) {
        String name = info.authority.split(";")[0];
        IBinder b;
        synchronized (providers) { b = providers.get(name); }
        if (b == null || !b.isBinderAlive()) {
            IBinder to = gate();
            if (to == null) return null;
            Parcel p = parcel(), r = Parcel.obtain();
            try {
                p.writeString(name);
                to.transact(Gate.PROVIDER, p, r, 0);
                r.readException();
                b = r.readStrongBinder();
            } catch (RemoteException | RuntimeException e) {
                Log.w("AXE", "partner", e);
                return null;
            } finally {
                p.recycle();
                r.recycle();
            }
            if (b == null) return null;
            synchronized (providers) { providers.put(name, b); }
        }
        ContentProviderHolder h = new ContentProviderHolder(info);
        h.provider = android.content.ContentProviderNative.asInterface(b);
        h.noReleaseNeeded = true;
        return h;
    }

    /** What the services may ask of the app. */
    private static final class Guest extends Binder {
        @Override protected boolean onTransact(int code, Parcel p, Parcel reply, int flags) throws RemoteException {
            if (code != Gate.BROADCAST && code != Gate.ACTIVITY) return super.onTransact(code, p, reply, flags);
            p.enforceInterface(Gate.TOKEN);
            if (code == Gate.ACTIVITY) { if (!Wake.unseen()) Host.partnerWindow(); return true; }
            Wake.heard();
            Intent i = p.readTypedObject(Intent.CREATOR);
            i.prepareToEnterProcess(true, android.content.AttributionSource.myAttributionSource());
            Components.broadcast(i.setPackage(i.getComponent() == null ? Packages.app.packageName : null), null, 0, null, null, false);
            return true;
        }
    }
    private Partner() {}
}
