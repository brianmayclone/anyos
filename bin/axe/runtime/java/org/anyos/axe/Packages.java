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

/** Package metadata for the one app in this process, parsed from its APK. */
final class Packages {
    static PackageInfo info;
    static ApplicationInfo app;
    static PackageParser.Package pkg;
    static final Map<ComponentName, Integer> states = new HashMap<>();
    static final java.util.Set<String> granted = new java.util.HashSet<>();
    private static ApplicationInfo system;

    static final int ALL = PackageManager.GET_ACTIVITIES | PackageManager.GET_SERVICES
            | PackageManager.GET_PROVIDERS | PackageManager.GET_RECEIVERS | PackageManager.GET_META_DATA
            | PackageManager.GET_PERMISSIONS | PackageManager.GET_SIGNATURES
            | PackageManager.GET_SIGNING_CERTIFICATES | PackageManager.GET_SHARED_LIBRARY_FILES
            | PackageManager.MATCH_DISABLED_COMPONENTS | PackageManager.GET_CONFIGURATIONS
            // Without these two no component matches.
            | PackageManager.MATCH_DIRECT_BOOT_AWARE | PackageManager.MATCH_DIRECT_BOOT_UNAWARE;

    static void install(File apk) throws Exception {
        PackageParser parser = new PackageParser();
        parser.setDisplayMetrics(Display.metrics());
        parser.setCallback(new PackageParser.Callback() {
            @Override public boolean hasFeature(String feature) { return Packages.hasFeature(feature); }
        });
        // Parts of an app lie beside its first package.
        File[] files = apk.getParentFile().listFiles((dir, name) -> name.endsWith(".apk"));
        File code = files != null && files.length > 1 ? apk.getParentFile() : apk;
        pkg = parser.parsePackage(code, 0);
        try {
            PackageParser.collectCertificates(pkg, true);
        } catch (PackageParser.PackageParserException e) {
            android.util.Log.w("AXE", "certificates", e);
        }
        app = pkg.applicationInfo;
        app.metaData = pkg.mAppMetaData;
        app.uid = android.os.Process.myUid();
        app.sourceDir = app.publicSourceDir = apk.getPath();
        app.setCodePath(code.getPath());
        app.setBaseCodePath(apk.getPath());
        app.splitNames = pkg.splitNames;
        app.splitSourceDirs = app.splitPublicSourceDirs = pkg.splitCodePaths;
        app.setSplitCodePaths(pkg.splitCodePaths);
        app.dataDir = app.credentialProtectedDataDir = "/data/user/0/" + app.packageName;
        app.deviceProtectedDataDir = "/data/user_de/0/" + app.packageName;
        app.seInfo = "default";
        app.targetSandboxVersion = 1;
        app.processName = app.processName == null ? app.packageName : app.processName;
        for (String dir : new String[] {app.dataDir, app.deviceProtectedDataDir}) {
            new File(dir, "cache").mkdirs();
            new File(dir, "code_cache").mkdirs();
            new File(dir, "files").mkdirs();
        }
        // The shared folders that every device has. Once removed, they stay away.
        File shared = new File("/data/media/0");
        if (shared.mkdirs()) for (String name : new String[] {"DCIM", "Documents", "Download", "Movies", "Music", "Pictures"})
            new File(shared, name).mkdir();
        // Many programs know their folder by its older name.
        try {
            if (!new File("/data/data").exists()) android.system.Os.symlink("user/0", "/data/data");
        } catch (android.system.ErrnoException e) {
            android.util.Log.w("AXE", e);
        }
        libraries(code, apk);
        sharedLibraries();
        for (PackageParser.Activity a : pkg.activities) fix(a.info, a.metaData);
        for (PackageParser.Activity a : pkg.receivers) fix(a.info, a.metaData);
        for (PackageParser.Service s : pkg.services) fix(s.info, s.metaData);
        for (PackageParser.Provider p : pkg.providers) fix(p.info, p.metaData);
        // Install-time permissions are granted. Dangerous ones need the user.
        for (String p : pkg.requestedPermissions) if (!Permissions.ask(p)) granted.add(p);
        // The services keep the accounts, which is the task of the system on a device.
        if (Partner.inside()) granted.add("android.permission.ACCOUNT_MANAGER");
        Host.mayRecord(granted.contains("android.permission.RECORD_AUDIO"));
        info = PackageParser.generatePackageInfo(pkg, new int[] {3003}, ALL,
                apk.lastModified(), apk.lastModified(), granted, android.content.pm.pkg.FrameworkPackageUserState.DEFAULT);
        info.applicationInfo = app;
        if (Partner.inside()) Partner.sign(info, pkg);  // They look for this on themselves too.
        Services.add("android.content.pm.IPackageManager", manager);
        Services.add("android.permission.IPermissionManager", new Permissions());
        load();
    }

    private static void fix(ComponentInfo c, android.os.Bundle meta) {
        c.metaData = meta;
        c.applicationInfo = app;
        if (c.processName == null) c.processName = app.processName;
    }

    private static void sharedLibraries() {
        ArrayList<String> files = new ArrayList<>();
        ArrayList<SharedLibraryInfo> infos = new ArrayList<>();
        ArrayList<String> names = new ArrayList<>();
        if (pkg.usesLibraries != null) names.addAll(pkg.usesLibraries);
        if (pkg.usesOptionalLibraries != null) names.addAll(pkg.usesOptionalLibraries);
        if (app.targetSdkVersion < Build.VERSION_CODES.P) names.add("org.apache.http.legacy");
        if (app.targetSdkVersion < Build.VERSION_CODES.R) names.add("android.test.base");
        for (String name : names) {
            String path = "/system/framework/" + name + ".jar";
            if (files.contains(path) || !new File(path).exists()) continue;
            files.add(path);
            infos.add(new SharedLibraryInfo(path, null, null, name, 0L, SharedLibraryInfo.TYPE_BUILTIN,
                    new VersionedPackage("android", 0L), null, null, false));
        }
        if (files.isEmpty()) return;
        app.sharedLibraryFiles = files.toArray(new String[0]);
        app.sharedLibraryInfos = infos;
    }

    private static void libraries(File code, File apk) throws Exception {
        String root = "/data/app/" + app.packageName + "/lib";
        try (NativeLibraryHelper.Handle handle = NativeLibraryHelper.Handle.create(code)) {
            String[] abis = "1".equals(System.getenv("AXE_ARM64")) ? new String[] {"arm64-v8a"} : Build.SUPPORTED_ABIS;
            int abi = NativeLibraryHelper.findSupportedAbi(handle, abis);
            app.primaryCpuAbi = abi >= 0 ? abis[abi] : null;
            app.nativeLibraryRootDir = root;
            app.nativeLibraryRootRequiresIsa = true;
            String isa = abi >= 0 && abis[abi].startsWith("arm64") ? "arm64" : "x86_64";
            app.nativeLibraryDir = root + "/" + isa;
            if (abi < 0) return;
            File dir = new File(app.nativeLibraryDir), stamp = new File(dir, ".source");
            String identity = apk.length() + ":" + apk.lastModified();
            if (app.splitSourceDirs != null) for (String part : app.splitSourceDirs) identity += ":" + new File(part).length();
            boolean extract = (app.flags & ApplicationInfo.FLAG_EXTRACT_NATIVE_LIBS) != 0;
            // The question before an installation must not touch the files of the version that is installed.
            if (System.getenv("AXE_DESCRIBE") != null) return;
            dir.mkdirs();
            if (!extract || (stamp.exists() && identity.equals(android.os.FileUtils.readTextFile(stamp, 0, null)))) return;
            // If this ends half way, the next start begins again and removes what was left.
            stamp.delete();
            File[] left = dir.listFiles((d, name) -> name.startsWith("tmp."));
            if (left != null) for (File f : left) f.delete();
            int status = NativeLibraryHelper.copyNativeBinaries(handle, dir, abis[abi]);
            if (status != PackageManager.INSTALL_SUCCEEDED) throw new IllegalStateException("native libraries " + status);
            android.os.FileUtils.stringToFile(stamp, identity);
        }
    }

    private static final String WEBVIEW_FILE = "/product/app/webview/webview.apk";

    /** What this device has, with the version where one is defined. */
    private static final java.util.Map<String, Integer> features = new java.util.TreeMap<>();
    static {
        for (String n : new String[] {"android.hardware.touchscreen", "android.hardware.touchscreen.multitouch",
                "android.hardware.touchscreen.multitouch.distinct", "android.hardware.faketouch",
                "android.hardware.screen.portrait", "android.hardware.screen.landscape", "android.hardware.wifi",
                "android.hardware.ethernet", "android.hardware.audio.output", "android.hardware.microphone", "android.hardware.ram.normal",
                "android.hardware.type.pc", "android.software.input_methods",
                "android.software.activities_on_secondary_displays", "android.software.freeform_window_management"})
            features.put(n, 0);
        if (new File(WEBVIEW_FILE).exists() || (WebPage.available() && org.anyos.axe.web.Provider.install()))
            features.put("android.software.webview", 0);
        else org.anyos.axe.web.Missing.announce(() -> Host.send(Host.WEB_TEXT, "1"));
        features.put("android.hardware.vulkan.version", 0x403000);
        features.put("android.hardware.vulkan.level", 1);
        features.put("android.hardware.vulkan.compute", 0);
    }

    static void camera() {
        for (String n : new String[] {"android.hardware.camera", "android.hardware.camera.any", "android.hardware.camera.front"}) features.put(n, 0);
    }

    static boolean hasFeature(String name) { return features.containsKey(name); }

    static boolean mine(String name) { return app.packageName.equals(name); }

    /** The launcher activity, or the first enabled activity. */
    static ActivityInfo launcher() {
        for (String category : new String[] {Intent.CATEGORY_LAUNCHER, Intent.CATEGORY_LEANBACK_LAUNCHER, Intent.CATEGORY_INFO}) {
            Intent intent = new Intent(Intent.ACTION_MAIN).addCategory(category);
            List<ResolveInfo> found = activities(intent, null);
            if (!found.isEmpty()) return found.get(0).activityInfo;
        }
        return null;
    }

    private static final File STATES = new File("/data/misc/axe/components");
    private static final Runnable accepted = Host::accepted;

    /** What the app has turned on and off, also in earlier runs. */
    static void load() {
        try {
            for (String line : new String(java.nio.file.Files.readAllBytes(STATES.toPath()), java.nio.charset.StandardCharsets.UTF_8).split("\n")) {
                String[] part = line.split(" ");
                if (part.length == 2) states.put(new ComponentName(app.packageName, part[0]), Integer.parseInt(part[1]));
            }
        } catch (java.io.IOException | NumberFormatException e) { /* Nothing changed yet. */ }
    }

    /** Forget these changes. False if there are none. */
    static synchronized boolean reset() {
        boolean some = !states.isEmpty();
        states.clear();
        STATES.delete();
        return some;
    }

    private static synchronized void change(Map<ComponentName, Integer> news) {
        load(); // Another process of the app may have changed something.
        Map<ComponentName, Integer> old = new HashMap<>(states);
        states.putAll(news);
        if (old.equals(states)) return;
        StringBuilder text = new StringBuilder();
        for (Map.Entry<ComponentName, Integer> e : states.entrySet())
            text.append(e.getKey().getClassName()).append(' ').append(e.getValue()).append('\n');
        File next = new File(STATES.getParentFile(), "components." + android.os.Process.myPid());
        next.getParentFile().mkdirs();
        try {
            java.nio.file.Files.write(next.toPath(), text.toString().getBytes(java.nio.charset.StandardCharsets.UTF_8));
            if (!next.renameTo(STATES)) next.delete();
        } catch (java.io.IOException e) { android.util.Log.w("AXE", "component states", e); }
        // The desktop learns which files the app takes now.
        if (Processes.first() && Activities.main != null) {
            Activities.main.removeCallbacks(accepted);
            Activities.main.postDelayed(accepted, 1000);
        }
    }

    static boolean enabled(ComponentInfo c) {
        Integer state = states.get(c.getComponentName());
        if (state == null || state == 0) return c.enabled && app.enabled;
        return state == PackageManager.COMPONENT_ENABLED_STATE_ENABLED;
    }

    private static int match(Intent intent, String type, IntentFilter f) {
        return f.match(intent.getAction(), type != null ? type : intent.getType(), intent.getScheme(),
                intent.getData(), intent.getCategories(), "AXE");
    }

    interface Fill<I extends ComponentInfo> { void set(ResolveInfo r, I info); }

    static <C extends PackageParser.Component<? extends PackageParser.IntentInfo>, I extends ComponentInfo>
            List<ResolveInfo> query(List<C> components, java.util.function.Function<C, I> get, Fill<I> fill,
            Intent intent, String type) {
        ArrayList<ResolveInfo> out = new ArrayList<>();
        ComponentName target = intent.getComponent();
        if (target == null && intent.getSelector() != null) {
            intent = intent.getSelector();
            target = intent.getComponent();
        }
        String only = target != null ? target.getPackageName() : intent.getPackage();
        if (only != null && !mine(only) && !Partner.is(only)) return out;
        for (C c : components) {
            I info = get.apply(c);
            if (only != null && !only.equals(info.packageName)) break;  // All of them are from one package.
            if (!enabled(info)) continue;
            ResolveInfo r = new ResolveInfo();
            if (target != null) {
                if (!target.getClassName().equals(info.name)) continue;
            } else {
                PackageParser.IntentInfo best = null;
                int score = 0;
                for (PackageParser.IntentInfo f : c.intents) {
                    int m = match(intent, type, f);
                    if (m > score) { score = m; best = f; }
                }
                if (best == null) continue;
                r.filter = best;
                r.match = score;
                r.priority = best.getPriority();
                r.isDefault = best.hasDefault;
                r.labelRes = best.labelRes;
                r.nonLocalizedLabel = best.nonLocalizedLabel;
                r.icon = best.icon;
            }
            r.resolvePackageName = info.packageName;
            fill.set(r, info);
            out.add(r);
        }
        out.sort((a, b) -> Integer.compare(b.priority, a.priority));
        return out;
    }

    static List<ResolveInfo> activities(Intent i, String type) {
        ComponentName n = i.getComponent();
        ActivityInfo choice = n != null && Partner.inside() && "android".equals(n.getPackageName()) ? Accounts.window(n) : null;
        if (choice != null) {
            ResolveInfo r = new ResolveInfo();
            r.activityInfo = choice;
            return new ArrayList<>(java.util.Arrays.asList(r));
        }
        return query(pkg.activities, c -> c.info, (r, c) -> r.activityInfo = c, i, type);
    }
    static List<ResolveInfo> receivers(Intent i, String type) {
        return query(pkg.receivers, c -> c.info, (r, c) -> r.activityInfo = c, i, type);
    }
    static List<ResolveInfo> services(Intent i, String type) {
        ComponentName n = i.getComponent();
        if (n != null && WEBVIEW.equals(n.getPackageName())) {
            ArrayList<ResolveInfo> out = new ArrayList<>();
            for (ServiceInfo s : engineServices()) if (s.name.equals(n.getClassName())) {
                ResolveInfo r = new ResolveInfo();
                r.serviceInfo = s;
                out.add(r);
            }
            return out;
        }
        return query(pkg.services, c -> c.info, (r, c) -> r.serviceInfo = c, i, type);
    }
    static List<ResolveInfo> providers(Intent i, String type) {
        return query(pkg.providers, c -> c.info, (r, c) -> r.providerInfo = c, i, type);
    }

    static ProviderInfo authority(String name) {
        for (PackageParser.Provider p : pkg.providers) {
            if (p.info.authority == null || !enabled(p.info)) continue;
            for (String a : p.info.authority.split(";")) if (a.equals(name)) return p.info;
        }
        return null;
    }

    static ApplicationInfo system() {
        if (system == null) {
            system = new ApplicationInfo(((android.content.Context) android.app.ActivityThread
                    .currentActivityThread().getSystemContext()).getApplicationInfo());
            system.targetSdkVersion = Build.VERSION.SDK_INT;
            system.flags |= ApplicationInfo.FLAG_SYSTEM;
        }
        return system;
    }

    /** Android's own package in the place of a web view: the stand-in is part of the system. */
    static PackageInfo standIn() {
        ApplicationInfo a = system();
        a.flags |= ApplicationInfo.FLAG_INSTALLED;
        // Android accepts no web view without the name of a library. This one has none.
        a.metaData = new android.os.Bundle();
        a.metaData.putString("com.android.webview.WebViewLibrary", "");
        return new Manager().getPackageInfo("android", PackageManager.GET_SIGNATURES, 0);
    }

    private static SigningDetails platform;

    /** Who signed the system. Read when an app first asks. */
    static synchronized SigningDetails platform() {
        if (platform != null) return platform;
        android.content.pm.parsing.result.ParseResult<SigningDetails> r = android.util.apk.ApkSignatureVerifier.verify(
                android.content.pm.parsing.result.ParseTypeImpl.forDefaultParsing().reset(),
                "/system/framework/framework-res.apk", SigningDetails.SignatureSchemeVersion.JAR);
        if (r.isError()) android.util.Log.w("AXE", "system signature: " + r.getErrorMessage());
        return platform = r.isError() ? SigningDetails.UNKNOWN : r.getResult();
    }

    static final String WEBVIEW = "com.android.webview";
    private static PackageInfo webview;

    /** The browser engine package, read when an app first asks for it. */
    static synchronized PackageInfo webview() {
        File apk = new File(WEBVIEW_FILE);
        if (webview != null || !apk.exists()) return webview;
        try {
            PackageParser parser = new PackageParser();
            parser.setDisplayMetrics(Display.metrics());
            PackageParser.Package p = parser.parsePackage(apk, 0);
            ApplicationInfo a = p.applicationInfo;
            a.uid = 10001;
            a.flags |= ApplicationInfo.FLAG_SYSTEM;
            a.metaData = p.mAppMetaData;
            a.sourceDir = a.publicSourceDir = apk.getPath();
            a.setCodePath(apk.getPath());
            a.setBaseCodePath(apk.getPath());
            a.dataDir = a.credentialProtectedDataDir = a.deviceProtectedDataDir = app.dataDir;
            a.primaryCpuAbi = "x86_64";
            a.nativeLibraryDir = apk.getParent() + "/lib/x86_64";
            a.processName = a.packageName;
            for (PackageParser.Service s : p.services) { s.info.applicationInfo = a; s.info.metaData = s.metaData; }
            webview = PackageParser.generatePackageInfo(p, new int[0], PackageManager.GET_META_DATA
                    | PackageManager.GET_SERVICES | PackageManager.MATCH_DIRECT_BOOT_AWARE
                    | PackageManager.MATCH_DIRECT_BOOT_UNAWARE, 0, 0, new java.util.HashSet<>(),
                    android.content.pm.pkg.FrameworkPackageUserState.DEFAULT);
            webview.applicationInfo = a;
        } catch (PackageParser.PackageParserException e) {
            android.util.Log.w("AXE", "webview", e);
        }
        return webview;
    }

    private static List<ServiceInfo> engine;

    /** Services of the browser engine that run on behalf of the app, under its name. */
    static synchronized List<ServiceInfo> engineServices() {
        if (engine != null) return engine;
        engine = new ArrayList<>();
        PackageInfo p = webview();
        if (p == null || p.services == null) return engine;
        ApplicationInfo a = new ApplicationInfo(p.applicationInfo);
        a.packageName = app.packageName;
        a.uid = app.uid;
        for (ServiceInfo from : p.services) {
            if ((from.flags & ServiceInfo.FLAG_EXTERNAL_SERVICE) == 0) continue;
            ServiceInfo s = new ServiceInfo(from);
            s.applicationInfo = a;
            s.packageName = app.packageName;
            engine.add(s);
        }
        return engine;
    }

    /** The app has activities for this process. */
    static boolean shows(String process) {
        for (PackageParser.Activity a : pkg.activities) if (a.info.processName.equals(process)) return true;
        return false;
    }

    static List<ServiceInfo> allServices() {
        ArrayList<ServiceInfo> out = new ArrayList<>();
        for (PackageParser.Service s : pkg.services) out.add(s.info);
        if (webview != null) out.addAll(engineServices());
        return out;
    }

    /** What runs in this process: the app, or the browser engine for it. */
    static ApplicationInfo code() {
        if (Processes.first() || !Processes.name().startsWith(WEBVIEW + ":")) return app;
        List<ServiceInfo> all = engineServices();
        if (all.isEmpty()) return app;
        // The engine has the name of the app, not its resources. Android would
        // look there for the fonts that the app wants loaded early, and fail.
        if (app.metaData != null) app.metaData.remove(ApplicationInfo.METADATA_PRELOADED_FONTS);
        return all.get(0).applicationInfo;
    }

    static final Manager manager = new Manager();
    static final class Manager {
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

    private Packages() {}
}
