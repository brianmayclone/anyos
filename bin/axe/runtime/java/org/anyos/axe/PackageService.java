package org.anyos.axe;

import android.content.ComponentName;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.*;
import android.os.Build;
import android.os.UserHandle;
import android.util.ArrayMap;
import com.android.internal.content.NativeLibraryHelper;
import java.io.File;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

import static org.anyos.axe.Packages.*;

/** Methods exposed to IPackageManager by Services. */
final class PackageService {
    private final Map<String, Object> cache = new ArrayMap<>();

    boolean isSafeMode() { return false; }
    boolean isPackageAvailable(String name, int user) { return mine(name) || "android".equals(name) || other(name) != null; }
    /** The services that all apps share, or inside of them an app that uses them. */
    private PackageInfo other(String name) {
        if (Partner.is(name)) return Partner.info(name);
        Gate.Client c = Partner.inside() ? Gate.client(name) : null;
        return c == null ? null : c.info;
    }
    private <I extends ComponentInfo> I part(I[] all, ComponentName n) {
        if (all != null) for (I i : all) if (i.name.equals(n.getClassName())) return i;
        return null;
    }
    boolean isInstantApp(String name, int user) { return false; }
    boolean canRequestPackageInstalls(String name, int user) { return false; }
    boolean hasSystemFeature(String name, int version) { return features.getOrDefault(name, -1) >= version; }
    ParceledListSlice getSystemAvailableFeatures() {
        ArrayList<FeatureInfo> out = new ArrayList<>();
        features.forEach((name, version) -> {
            FeatureInfo f = new FeatureInfo();
            f.name = name;
            f.version = version;
            out.add(f);
        });
        FeatureInfo gl = new FeatureInfo();
        gl.reqGlEsVersion = 0x30001;
        out.add(gl);
        return new ParceledListSlice<>(out);
    }
    String[] getSystemSharedLibraryNames() { return new String[] {"org.apache.http.legacy", "android.test.base"}; }

    PackageInfo getPackageInfo(String name, long flags, int user) {
        if (mine(name)) return info(flags);
        if (WEBVIEW.equals(name)) return webview();
        if (!"android".equals(name)) return other(name);
        PackageInfo p = new PackageInfo();
        p.packageName = name;
        p.versionName = Build.VERSION.RELEASE;
        p.setLongVersionCode(Build.VERSION.SDK_INT);
        p.applicationInfo = system();
        if ((flags & (PackageManager.GET_SIGNATURES | PackageManager.GET_SIGNING_CERTIFICATES)) != 0) {
            SigningDetails s = platform();
            p.signatures = s.getSignatures();
            p.signingInfo = new SigningInfo(s);
        }
        return p;
    }
    private PackageInfo info(long flags) {
        // Apps rely on unrequested sections being null.
        PackageInfo p = new PackageInfo();
        p.packageName = info.packageName;
        p.versionName = info.versionName;
        p.setLongVersionCode(info.getLongVersionCode());
        p.applicationInfo = app;
        p.firstInstallTime = info.firstInstallTime;
        p.lastUpdateTime = info.lastUpdateTime;
        p.sharedUserId = info.sharedUserId;
        p.gids = info.gids;
        p.splitNames = info.splitNames;
        if ((flags & PackageManager.GET_ACTIVITIES) != 0) p.activities = info.activities;
        if ((flags & PackageManager.GET_SERVICES) != 0) p.services = info.services;
        if ((flags & PackageManager.GET_RECEIVERS) != 0) p.receivers = info.receivers;
        if ((flags & PackageManager.GET_PROVIDERS) != 0) p.providers = info.providers;
        if ((flags & PackageManager.GET_CONFIGURATIONS) != 0) {
            p.reqFeatures = info.reqFeatures;
            p.configPreferences = info.configPreferences;
        }
        if ((flags & PackageManager.GET_SIGNATURES) != 0) p.signatures = info.signatures;
        if ((flags & PackageManager.GET_SIGNING_CERTIFICATES) != 0) p.signingInfo = info.signingInfo;
        if ((flags & PackageManager.GET_PERMISSIONS) != 0) {
            p.permissions = info.permissions;
            p.requestedPermissions = info.requestedPermissions;
            if (info.requestedPermissions != null) {
                p.requestedPermissionsFlags = new int[info.requestedPermissions.length];
                for (int i = 0; i < p.requestedPermissionsFlags.length; i++)
                    p.requestedPermissionsFlags[i] = granted.contains(info.requestedPermissions[i])
                            ? PackageInfo.REQUESTED_PERMISSION_GRANTED : 0;
            }
        }
        return p;
    }
    PackageInfo getPackageInfoVersioned(VersionedPackage v, long flags, int user) {
        return getPackageInfo(v.getPackageName(), flags, user);
    }
    ApplicationInfo getApplicationInfo(String name, long flags, int user) {
        if (WEBVIEW.equals(name)) return webview() == null ? null : webview().applicationInfo;
        if (mine(name)) return app;
        if ("android".equals(name)) return system();
        PackageInfo o = other(name);
        return o == null ? null : o.applicationInfo;
    }
    ActivityInfo getActivityInfo(ComponentName n, long flags, int user) {
        if (mine(n.getPackageName())) for (PackageParser.Activity a : pkg.activities)
            if (a.info.name.equals(n.getClassName())) return a.info;
        PackageInfo o = other(n.getPackageName());
        return o == null ? null : part(o.activities, n);
    }
    ActivityInfo getReceiverInfo(ComponentName n, long flags, int user) {
        if (mine(n.getPackageName())) for (PackageParser.Activity a : pkg.receivers)
            if (a.info.name.equals(n.getClassName())) return a.info;
        PackageInfo o = other(n.getPackageName());
        return o == null ? null : part(o.receivers, n);
    }
    ServiceInfo getServiceInfo(ComponentName n, long flags, int user) {
        if (WEBVIEW.equals(n.getPackageName())) {
            List<ResolveInfo> found = services(new Intent().setComponent(n), null);
            return found.isEmpty() ? null : found.get(0).serviceInfo;
        }
        if (mine(n.getPackageName())) for (PackageParser.Service s : pkg.services)
            if (s.info.name.equals(n.getClassName())) return s.info;
        PackageInfo o = other(n.getPackageName());
        return o == null ? null : part(o.services, n);
    }
    ProviderInfo getProviderInfo(ComponentName n, long flags, int user) {
        if (mine(n.getPackageName())) for (PackageParser.Provider p : pkg.providers)
            if (p.info.name.equals(n.getClassName())) return p.info;
        PackageInfo o = other(n.getPackageName());
        return o == null ? null : part(o.providers, n);
    }
    ProviderInfo resolveContentProvider(String name, long flags, int user) {
        ProviderInfo own = authority(name);
        return own != null ? own : Partner.authority(name);
    }
    private List<ResolveInfo> or(List<ResolveInfo> own, List<ResolveInfo> partner) { return partner.isEmpty() ? own : partner; }
    ParceledListSlice queryContentProviders(String process, int uid, long flags, String meta) {
        ArrayList<ProviderInfo> out = new ArrayList<>();
        for (PackageParser.Provider p : pkg.providers) if (enabled(p.info)) out.add(p.info);
        return new ParceledListSlice<>(out);
    }
    ResolveInfo resolveIntent(Intent i, String type, long flags, int user) {
        List<ResolveInfo> l = or(activities(i, type), Partner.activities(i, type));
        return l.isEmpty() ? null : l.get(0);
    }
    ResolveInfo resolveService(Intent i, String type, long flags, int user) {
        List<ResolveInfo> l = or(services(i, type), Partner.services(i, type));
        return l.isEmpty() ? null : l.get(0);
    }
    ParceledListSlice queryIntentActivities(Intent i, String type, long flags, int user) {
        return new ParceledListSlice<>(or(activities(i, type), Partner.activities(i, type)));
    }
    ParceledListSlice queryIntentReceivers(Intent i, String type, long flags, int user) {
        return new ParceledListSlice<>(or(receivers(i, type), Partner.receivers(i, type)));
    }
    ParceledListSlice queryIntentServices(Intent i, String type, long flags, int user) {
        return new ParceledListSlice<>(or(services(i, type), Partner.services(i, type)));
    }
    ParceledListSlice queryIntentContentProviders(Intent i, String type, long flags, int user) {
        List<ResolveInfo> found = providers(i, type);
        if (android.provider.DocumentsContract.PROVIDER_INTERFACE.equals(i.getAction())) {
            found = new ArrayList<>(found);
            for (ProviderInfo p : new ProviderInfo[] {Documents.info(), Folders.info(), Shared.info()}) {
                ResolveInfo r = new ResolveInfo();
                r.providerInfo = p;
                found.add(r);
            }
        }
        return new ParceledListSlice<>(found);
    }
    ParceledListSlice getInstalledPackages(long flags, int user) {
        ArrayList<PackageInfo> out = new ArrayList<>();
        out.add(info(flags));
        return new ParceledListSlice<>(out);
    }
    ParceledListSlice getInstalledApplications(long flags, int user) {
        ArrayList<ApplicationInfo> out = new ArrayList<>();
        out.add(app);
        return new ParceledListSlice<>(out);
    }
    List<String> getAllPackages() { return new ArrayList<>(java.util.Arrays.asList(app.packageName)); }
    int getPackageUid(String name, long flags, int user) {
        if (mine(name) || "android".equals(name)) return mine(name) ? app.uid : 1000;
        PackageInfo o = other(name);
        return o == null ? -1 : o.applicationInfo.uid;
    }
    String[] getPackagesForUid(int uid) {
        String name = getNameForUid(uid);
        return name == null ? null : new String[] {name};
    }
    String getNameForUid(int uid) {
        if (uid == app.uid) return app.packageName;
        if (uid == Partner.UID && !Partner.inside()) return Partner.NAME;
        Gate.Client c = Partner.inside() ? Gate.client(uid) : null;
        return c == null ? null : c.info.packageName;
    }
    int checkPermission(String perm, String name, int user) {
        if (Partner.is(name)) return 0;
        Gate.Client c = Partner.inside() && !mine(name) ? Gate.client(name) : null;
        return (c == null ? granted.contains(perm) : Gate.granted(c.uid, perm)) ? 0 : -1;
    }
    int checkUidPermission(String perm, int uid) {
        return (uid == app.uid ? granted.contains(perm) : Partner.inside() && Gate.granted(uid, perm)) ? 0 : -1;
    }
    int checkSignatures(String a, String b, int user) {
        return a.equals(b) ? PackageManager.SIGNATURE_MATCH : PackageManager.SIGNATURE_NO_MATCH;
    }
    int getComponentEnabledSetting(ComponentName n, int user) { return states.getOrDefault(n, 0); }
    void setComponentEnabledSetting(ComponentName n, int state, int flags, int user, String caller) {
        if (mine(n.getPackageName())) change(java.util.Collections.singletonMap(n, state));
    }
    void setComponentEnabledSettings(List<PackageManager.ComponentEnabledSetting> list, int user, String caller) {
        Map<ComponentName, Integer> all = new HashMap<>();
        for (PackageManager.ComponentEnabledSetting s : list)
            if (mine(s.getComponentName().getPackageName())) all.put(s.getComponentName(), s.getEnabledState());
        change(all);
    }
    int getApplicationEnabledSetting(String name, int user) { return 0; }
    String getInstallerPackageName(String name) { return null; }
    InstallSourceInfo getInstallSourceInfo(String name, int user) {
        return mine(name) ? new InstallSourceInfo(null, null, null, null) : null;
    }
    int getInstallLocation() { return 1; }
    String getPermissionControllerPackageName() { return "org.anyos.axe.permissions"; }
    String getServicesSystemSharedLibraryPackageName() { return "android.ext.services"; }
    String getSharedSystemSharedLibraryPackageName() { return "android.ext.shared"; }
    PackageManager.Property getPropertyAsUser(String name, String p, String cls, int user) {
        return null;
    }
    android.content.pm.InstallSourceInfo getInstallSourceInfo(String name) {
        return new InstallSourceInfo(null, null, null, null);
    }
}
