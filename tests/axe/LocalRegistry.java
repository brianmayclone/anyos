package org.anyos.axe;

import java.io.File;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.List;

/** Binder services private to the synthetic test process. */
public final class LocalRegistry implements InvocationHandler, Runnable {
    private final Map<Object,Object> networkCallbacks = new java.util.concurrent.ConcurrentHashMap<>();
    private final java.util.concurrent.atomic.AtomicInteger networkId = new java.util.concurrent.atomic.AtomicInteger();
    private final Map<String, Object> services = new LinkedHashMap<>();
    private final Map<String, Integer> componentStates = new java.util.concurrent.ConcurrentHashMap<>();
    // Private to one AXE session. Channel metadata never grants notification access.
    private final Map<String,Object> notificationChannels = new LinkedHashMap<>();
    private Object primaryClip, inputListener;
    private int playerNumber;
    private final Map<Integer,Integer> playerStates = new LinkedHashMap<>();
    private final Map<Integer,Integer> playerDevices = new LinkedHashMap<>();
    private final Map<Integer,Object> players = new LinkedHashMap<>();
    private final Map<Object, Object> receivers = new LinkedHashMap<>();
    private static LocalRegistry activity;
    private static LocalRegistry shortcuts;
    private final Map<String, Object> dynamic = new LinkedHashMap<>();
    private final Object binder;
    private final String descriptor;

    private LocalRegistry(Object binder, String descriptor) {
        this.descriptor = descriptor;
        this.binder = binder;
    }

    public static Object create() throws Exception {
        return endpoint("android.os.IServiceManager");
    }

    private static Object endpoint(String name) throws Exception {
        Class<?> api = Class.forName(name);
        Class<?> base = Class.forName("android.os.Binder");
        Object endpoint = base.getConstructor().newInstance();
        LocalRegistry registry = new LocalRegistry(endpoint, name);
        if (name.equals("android.os.IServiceManager")) {
            if (TWO_FAS || GAME) registry.services.put("legacy_permission", endpoint("android.permission.ILegacyPermissionManager"));
            if (TWO_FAS || GAME) registry.services.put("permissionmgr", endpoint("android.permission.IPermissionManager"));
            if (TWO_FAS || GAME) registry.services.put("content", endpoint("android.content.IContentService"));
            if (TWO_FAS || GAME) registry.services.put("input_method", endpoint("com.android.internal.view.IInputMethodManager"));
            if (TWO_FAS || GAME) registry.services.put("connectivity", endpoint("android.net.IConnectivityManager"));
            if (TWO_FAS || GAME) registry.services.put("jobscheduler", endpoint("android.app.job.IJobScheduler"));
            registry.services.put("uimode", endpoint("android.app.IUiModeManager"));
            registry.services.put("thermalservice", endpoint("android.os.IThermalService"));
            registry.services.put("power", endpoint("android.os.IPowerManager"));
            registry.services.put("appops", endpoint("com.android.internal.app.IAppOpsService"));
            if (GAME) registry.services.put("input", endpoint("android.hardware.input.IInputManager"));
            if (GAME) registry.services.put("clipboard", endpoint("android.content.IClipboard"));
            if (GAME) registry.services.put("audio", endpoint("android.media.IAudioService"));
            if (GAME) registry.services.put("mount", endpoint("android.os.storage.IStorageManager"));
            registry.services.put("notification", endpoint("android.app.INotificationManager"));
            registry.services.put("window", endpoint("android.view.IWindowManager"));
            registry.services.put("display", endpoint("android.hardware.display.IDisplayManager"));
            registry.services.put("activity_task", endpoint("android.app.IActivityTaskManager"));
            registry.services.put("package", endpoint("android.content.pm.IPackageManager"));
            registry.services.put("shortcut", endpoint("android.content.pm.IShortcutService"));
            registry.services.put("user", endpoint("android.os.IUserManager"));
            registry.services.put("activity", endpoint("android.app.IActivityManager"));
        }
        if (name.equals("android.app.IActivityManager")) activity = registry;
        if (name.equals("android.content.pm.IShortcutService")) shortcuts = registry;
        Object owner = Proxy.newProxyInstance(api.getClassLoader(), new Class<?>[]{api}, registry);
        base.getMethod("attachInterface", Class.forName("android.os.IInterface"), String.class)
                .invoke(endpoint, owner, api.getName());
        return endpoint;
    }

    // This profile advertises no optional Android package features.
    private static final Map<String, Integer> features = java.util.Collections.emptyMap();
    private static final boolean FEUDAL = "org.anyos.axe.fdroid.feudal".equals(System.getenv("AXE_PACKAGE"));
    private static final boolean SHATTERED = "org.anyos.axe.fdroid.shattered".equals(System.getenv("AXE_PACKAGE"));
    private static final boolean GAME = FEUDAL || SHATTERED || "org.anyos.axe.fdroid.unciv".equals(System.getenv("AXE_PACKAGE"));
    private static final boolean TWO_FAS = "org.anyos.axe.upstream.twofas".equals(System.getenv("AXE_PACKAGE"));
    private static final String APP_ID = FEUDAL ? "de.sesu8642.feudaltactics" :
            SHATTERED ? "com.shatteredpixel.shatteredpixeldungeon" : GAME ? "com.unciv.app" : TWO_FAS ? "com.twofasapp" : "com.beemdevelopment.aegis";
    private static final String LAUNCHER = (FEUDAL || SHATTERED) ? APP_ID + ".android.AndroidLauncher" :
            GAME ? "com.unciv.app.AndroidLauncher" : TWO_FAS ? "com.twofasapp.ui.main.StartActivity" : "com.beemdevelopment.aegis.ui.MainActivity";
    private static volatile Object appInfo;
    public static void registerApplication(Object app) {
        appInfo = app;
    }

    // Android installs direct-boot content providers before Application.onCreate.
    // Use the packaged provider with its manifest authority, not a Play service.
    private static Object startupProvider, androidxProvider, scannerProvider;
    private static final Map<String,Object> providers = new LinkedHashMap<>();
    // Process-private RAM volume. These are the only user-data directories
    // included in the encrypted profile. Never persist caches or native code.
    private static final String[] DATA_DIRS = {
        "files", "databases", "shared_prefs", "no_backup",
        "device/files", "device/databases", "device/shared_prefs", "device/no_backup"
    };
    private static final String DATA_HOME = "/data/user/0/com.twofasapp";
    private static final int LIMIT = 9 << 20;
    private static void validatePath(String path) throws java.io.IOException {
        boolean allowed = false;
        for (String root : DATA_DIRS) allowed |= path.startsWith(root + "/");
        if (!allowed || path.length()>380 || path.indexOf('\\')>=0 || path.indexOf(0)>=0)
            throw new java.io.IOException("Invalid data path");
        String[] parts = path.split("/",-1);
        if (parts.length > 12) throw new java.io.IOException("Data nesting limit");
        for (String part : parts)
            if (part.isEmpty() || part.equals(".") || part.equals(".."))
                throw new java.io.IOException("Invalid path component");
    }
    private static void writeDir(java.io.DataOutputStream out, String path) throws Exception {
        File dir = new File(DATA_HOME,path);
        if (!dir.exists()) return;
        File[] children = dir.listFiles();
        if (children==null) throw new java.io.IOException("Cannot enumerate application files");
        java.util.Arrays.sort(children);
        for (File file : children) {
            String name = file.getName();
            if (name.endsWith("-shm")) continue; // SQLite recreates its WAL index.
            String relative = path + "/" + name;
            validatePath(relative);
            if (file.isDirectory()) {writeDir(out,relative); continue;}
            long size = file.length();
            if (!file.isFile() || size < 0 || size > (8<<20) || size+out.size()>LIMIT)
                throw new java.io.IOException("Invalid profile file");
            out.writeUTF(relative);
            out.writeInt((int)size);
            try (java.io.FileInputStream in = new java.io.FileInputStream(file)) {
                byte[] buf = new byte[16384];
                for (long left = size; left > 0;) {
                    int n = in.read(buf,0,(int)Math.min(left,buf.length));
                    if (n <= 0) throw new java.io.IOException("Profile file shortened");
                    out.write(buf,0,n);
                    left -= n;
                }
                if (in.read()!=-1) throw new java.io.IOException("Profile file grew");
            }
        }
    }
    private static byte[] snapshot() throws Exception {
        if (!TWO_FAS) throw new IllegalStateException();
        Class.forName("android.app.QueuedWork").getMethod("waitToFinish").invoke(null);
        // Background workers may still exist after onDestroy. Only commit
        // a stable pair of scans. The previous archive survives every error.
        byte[] before = collect();
        for (int attempt=0; attempt<3; ++attempt) {
            byte[] after = collect();
            boolean same = java.util.Arrays.equals(before,after);
            java.util.Arrays.fill(before,(byte)0);
            if (same) return after;
            before = after;
        }
        java.util.Arrays.fill(before,(byte)0);
        throw new java.io.IOException("Profile is still being modified");
    }
    private static byte[] collect() throws Exception {
        java.io.ByteArrayOutputStream data = new java.io.ByteArrayOutputStream();
        java.io.DataOutputStream out = new java.io.DataOutputStream(data);
        out.writeInt(0x41584531);
        SessionKeys.exportProfile(out);
        for (String root : DATA_DIRS) writeDir(out,root);
        out.writeUTF("");
        out.flush();
        if (out.size()>LIMIT) throw new java.io.IOException("Profile size limit");
        return data.toByteArray();
    }
    private static void restore(byte[] data) throws Exception {
        if (data==null || data.length==0) return;
        try (java.io.DataInputStream in = new java.io.DataInputStream(new java.io.ByteArrayInputStream(data))) {
            if (in.readInt()!=0x41584531) throw new java.io.IOException("Unknown profile");
            SessionKeys.importProfile(in);
            for (int i=0; i<=256; ++i) {
                String path=in.readUTF();
                if (path.isEmpty()) {
                    if (in.read()!=-1) throw new java.io.IOException("Unexpected trailing data");
                    return;
                }
                validatePath(path);
                int size = in.readInt();
                if (size<0 || size>8<<20) throw new java.io.IOException("Invalid file length");
                File target = new File(DATA_HOME,path);
                File parent = target.getParentFile();
                if ((!parent.isDirectory() && !parent.mkdirs()) || !target.createNewFile())
                    throw new java.io.IOException("Duplicate profile file");
                try (java.io.FileOutputStream out = new java.io.FileOutputStream(target)) {
                    byte[] buf = new byte[16384];
                    for (int left = size; left > 0;) {
                        int n = Math.min(left,buf.length);
                        in.readFully(buf,0,n);
                        out.write(buf,0,n);
                        left -= n;
                    }
                }
            }
            throw new java.io.IOException("Profile file limit");
        } finally {java.util.Arrays.fill(data,(byte)0);}
    }
    public static void initializeProvider(Object thread, Object app, byte[] snapshot) throws Exception {
        if (!TWO_FAS || startupProvider != null) throw new IllegalStateException();
        SessionKeys.install();
        SessionKeys.verify();
        restore(snapshot);
        registerApplication(Class.forName("android.content.Context")
                .getMethod("getApplicationInfo").invoke(app));
        Class<?> data = Class.forName("android.app.ActivityThread$AppBindData");
        java.lang.reflect.Constructor<?> ctor = data.getDeclaredConstructor();
        ctor.setAccessible(true);
        Object binding = ctor.newInstance();
        java.lang.reflect.Field field = data.getDeclaredField("appInfo");
        field.setAccessible(true);
        field.set(binding, appInfo);
        field = data.getDeclaredField("processName");
        field.setAccessible(true);
        field.set(binding, APP_ID);
        field = thread.getClass().getDeclaredField("mBoundApplication");
        field.setAccessible(true);
        field.set(thread, binding);
        startupProvider = installProvider(app, "com.google.firebase.provider.FirebaseInitProvider",
                ".firebaseinitprovider", 100, true);
        scannerProvider = installProvider(app, "com.google.mlkit.common.internal.MlKitInitProvider",
                ".mlkitinitprovider", 99, false);
        androidxProvider = installProvider(app, "androidx.startup.InitializationProvider",
                ".androidx-startup", 0, false);
    }
    private static Object installProvider(Object app, String name, String suffix, int order,
                                        boolean direct) throws Exception {
        Class<?> pi = Class.forName("android.content.pm.ProviderInfo");
        Object info = pi.getConstructor().newInstance();
        pi.getField("name").set(info, name);
        pi.getField("authority").set(info, APP_ID + suffix);
        pi.getField("packageName").set(info, APP_ID);
        pi.getField("applicationInfo").set(info, appInfo);
        pi.getField("exported").setBoolean(info, false);
        pi.getField("directBootAware").setBoolean(info, direct);
        pi.getField("initOrder").setInt(info, order);
        if (suffix.equals(".androidx-startup")) {
            Class<?> bundle = Class.forName("android.os.Bundle");
            Object metadata = bundle.getConstructor().newInstance();
            Method put = bundle.getMethod("putString", String.class, String.class);
            String[] initializers = {
                "androidx.work.WorkManagerInitializer",
                "androidx.emoji2.text.EmojiCompatInitializer",
                "androidx.lifecycle.ProcessLifecycleInitializer",
                "androidx.profileinstaller.ProfileInstallerInitializer",
                "okhttp3.internal.platform.PlatformInitializer"
            };
            for (String init : initializers) put.invoke(metadata, init, "androidx.startup");
            pi.getField("metaData").set(info, metadata);
        }
        providers.put(name, info);
        Class<?> provider = Class.forName(name, true, app.getClass().getClassLoader());
        Object instance = provider.getConstructor().newInstance();
        provider.getMethod("attachInfo", Class.forName("android.content.Context"), pi)
                .invoke(instance, app, info);
        return instance;
    }
    private Object serviceInfo(Object component) throws Exception {
        Class<?> c = component.getClass();
        String pkg = (String)c.getMethod("getPackageName").invoke(component);
        String name = (String)c.getMethod("getClassName").invoke(component);
        if (!APP_ID.equals(pkg)) return null;
        boolean tile = name.equals(pkg+".services.LaunchAppTileService") ||
                name.equals(pkg+".services.LaunchScannerTileService");
        boolean camera = name.equals("androidx.camera.core.impl.MetadataHolderService");
        boolean room = name.equals("androidx.room.MultiInstanceInvalidationService");
        boolean firebase = TWO_FAS && name.equals("com.google.firebase.components.ComponentDiscoveryService");
        boolean scanner = TWO_FAS && name.equals("com.google.mlkit.common.internal.MlKitComponentDiscoveryService");
        if (!tile && !camera && !room && !firebase && !scanner) return null;
        Class<?> type = Class.forName("android.content.pm.ServiceInfo");
        Object info = type.getConstructor().newInstance();
        type.getField("name").set(info, name);
        type.getField("packageName").set(info, pkg);
        type.getField("applicationInfo").set(info, appInfo);
        type.getField("enabled").setBoolean(info, !camera);
        type.getField("exported").setBoolean(info, tile);
        type.getField("directBootAware").setBoolean(info, room);
        if (firebase || scanner) {
            type.getField("directBootAware").setBoolean(info, true);
            Class<?> bundle = Class.forName("android.os.Bundle");
            Object metadata = bundle.getConstructor().newInstance();
            Method put = bundle.getMethod("putString", String.class, String.class);
            String[] registrars = scanner ? new String[]{
                "com.google.mlkit.vision.barcode.internal.BarcodeRegistrar",
                "com.google.mlkit.vision.common.internal.VisionCommonRegistrar",
                "com.google.mlkit.common.internal.CommonComponentRegistrar",
            } : new String[]{
                "com.google.firebase.messaging.FirebaseMessagingKtxRegistrar",
                "com.google.firebase.messaging.FirebaseMessagingRegistrar",
                "com.google.firebase.crashlytics.FirebaseCrashlyticsKtxRegistrar",
                "com.google.firebase.crashlytics.CrashlyticsRegistrar",
                "com.google.firebase.sessions.FirebaseSessionsRegistrar",
                "com.google.firebase.installations.FirebaseInstallationsKtxRegistrar",
                "com.google.firebase.installations.FirebaseInstallationsRegistrar",
                "com.google.firebase.FirebaseCommonKtxRegistrar",
                "com.google.firebase.datatransport.TransportRegistrar",
            };
            for (String registrar : registrars) {
                put.invoke(metadata, "com.google.firebase.components:" + registrar,
                        "com.google.firebase.components.ComponentRegistrar");
            }
            type.getField("metaData").set(info, metadata);
        }
        if (tile) type.getField("permission").set(info, "android.permission.BIND_QUICK_SETTINGS_TILE");
        return info;
    }

    private final Map<Object,List<String>> settingsObservers = new java.util.IdentityHashMap<>();
    private Object inputClient;
    private Object inputConnection;
    private Object controller;
    private int orientation = -1;
    private int nightMode;
    private final java.util.List<Object> contrastCallbacks = new java.util.ArrayList<>();
    private static volatile boolean interactive = true;
    // One fixed logical display for the software renderer.
    private static final int WIDTH = 360;
    private static final int HEIGHT = 640;
    private static final int DPI = 160;
    private Object displayCallback;
    private long eventMask;
    private static Object displayInfo() throws Exception {
        Class<?> c = Class.forName("android.view.DisplayInfo");
        Object info = c.getConstructor().newInstance();
        c.getField("name").set(info, "AXE");
        c.getField("uniqueId").set(info, "virtual:anyos.axe");
        c.getField("type").setInt(info, 5);
        for (String key : new String[]{"appWidth", "logicalWidth", "smallestNominalAppWidth",
                "largestNominalAppWidth"}) c.getField(key).setInt(info, WIDTH);
        for (String key : new String[]{"appHeight", "logicalHeight", "smallestNominalAppHeight",
                "largestNominalAppHeight"}) c.getField(key).setInt(info, HEIGHT);
        c.getField("logicalDensityDpi").setInt(info, DPI);
        c.getField("physicalXDpi").setFloat(info, DPI);
        c.getField("physicalYDpi").setFloat(info, DPI);
        c.getField("state").setInt(info, 2);
        c.getField("committedState").setInt(info, 2);
        c.getField("modeId").setInt(info, 1);
        c.getField("defaultModeId").setInt(info, 1);
        c.getField("renderFrameRate").setFloat(info, 60f);
        Class<?> type = Class.forName("android.view.Display$Mode");
        Object mode = type.getConstructor(int.class, int.class, int.class, float.class)
                .newInstance(1, WIDTH, HEIGHT, 60f);
        Object modes = java.lang.reflect.Array.newInstance(type, 1);
        java.lang.reflect.Array.set(modes, 0, mode);
        c.getField("supportedModes").set(info, modes);
        return info;
    }

    private static volatile Object taskToken;
    private static volatile Object mainActivity;
    private static volatile Object taskDescription;
    private static Object frameImage, frameCanvas;
    private static java.nio.ByteBuffer frameBuffer;
    private static long touchStart;
    // Bound a host frame to the messages ahead of an asynchronous marker.
    // The marker is deliverable even in the presence of a sync barrier.
    private static Object frameHandler;
    private static Method post, loopOnce;
    private static Object mainLooper;
    private static long identity;
    private static boolean drained;
    @Override public void run() { drained = true; }
    private static int frameIndex;
    private static Object timer;
    private static boolean nextFrame;
    private static void collectFrame() throws Exception {
        Class<?> api = Class.forName("android.os.Handler");
        if ((Boolean) api.getMethod("hasMessages", int.class).invoke(timer, 0)) {
            api.getMethod("removeMessages", int.class).invoke(timer, 0);
            nextFrame = true;
        }
    }
    // Android 14's software timer submits an empty VsyncEventData, which
    // FrameData rejects. Drive the pending callbacks from the host refresh
    // instead, with one timeline and a monotonic presentation deadline.
    private static void vsync() throws Exception {
        Class<?> choreographer = Class.forName("android.view.Choreographer");
        Object owner = choreographer.getMethod("getInstance").invoke(null);
        java.lang.reflect.Field field = choreographer.getDeclaredField("mHandler");
        field.setAccessible(true);
        timer = field.get(owner);
        collectFrame();
        if (!nextFrame) return;
        nextFrame = false;
        Class<?> data = Class.forName("android.view.DisplayEventReceiver$VsyncEventData");
        java.lang.reflect.Constructor<?> create = data.getDeclaredConstructor();
        create.setAccessible(true);
        Object event = create.newInstance();
        long interval = 1_000_000_000L / 60;
        data.getField("frameInterval").setLong(event, interval);
        data.getField("frameTimelinesLength").setInt(event, 1);
        Object timeline = java.lang.reflect.Array.get(data.getField("frameTimelines").get(event), 0);
        Class<?> type = timeline.getClass();
        type.getField("vsyncId").setLong(timeline, ++frameIndex);
        Method run = choreographer.getDeclaredMethod("doFrame", long.class, int.class, data);
        run.setAccessible(true);
        long now = System.nanoTime();
        type.getField("expectedPresentationTime").setLong(timeline, now + 2 * interval);
        type.getField("deadline").setLong(timeline, now + interval);
        run.invoke(owner, now, frameIndex, event);
    }
    public static void pump() throws Exception {
        if (frameHandler == null) {
            Class<?> looper = Class.forName("android.os.Looper");
            Class<?> handler = Class.forName("android.os.Handler");
            mainLooper = looper.getMethod("getMainLooper").invoke(null);
            frameHandler = handler.getMethod("createAsync", looper).invoke(null, mainLooper);
            post = handler.getMethod("post", Runnable.class);
            loopOnce = looper.getDeclaredMethod("loopOnce", looper, long.class, int.class);
            loopOnce.setAccessible(true);
            // Match Looper.loop() before comparing subsequent dispatch identities.
            Class.forName("android.os.Binder").getMethod("clearCallingIdentity").invoke(null);
            identity = (Long) Class.forName("android.os.Binder")
                    .getMethod("clearCallingIdentity").invoke(null);
        }
        if (permissionReply != null) {
            Object reply = permissionReply;
            permissionReply = null;
            Method dispatch = Class.forName("android.app.Activity").getDeclaredMethod("dispatchActivityResult",
                String.class,int.class,int.class,Class.forName("android.content.Intent"),String.class);
            dispatch.setAccessible(true);
            dispatch.invoke(currentActivity,PERMISSION_REQUEST,permissionRequestCode,-1,reply,"AXE restricted permissions");
        }
        for (Layer layer : layers) layer.suppressTraversal();
        vsync();
        drained = false;
        if (!(Boolean) post.invoke(frameHandler, activity)) {
            throw new IllegalStateException("Android main Looper stopped");
        }
        for (int i = 0; i < 128 && !drained; i++) {
            // Dispatch at most one frame per host refresh. Composition can
            // schedule another software timer while handling the current one.
            collectFrame();
            if (!(Boolean) loopOnce.invoke(null, mainLooper, identity, -1)) {
                throw new IllegalStateException("Android message queue stopped");
            }
        }
        if (!drained) throw new IllegalStateException("Android main queue limit");
    }
    // Android Dialog.show() publishes a separate DecorView via WindowManagerGlobal.
    // Keep input and focus with the topmost software window until remove().
    private static final java.util.ArrayList<Layer> layers = new java.util.ArrayList<>();
    private static long channelId;
    private static Object field(Object owner, String name) throws Exception {
        java.lang.reflect.Field f = owner.getClass().getDeclaredField(name);
        f.setAccessible(true);
        return f.get(owner);
    }
    private static final class Layer {
        final Object token, root, decor, channel, params;
        Object backCallback;
        long receiver;
        int drawnSequence;
        Layer(Object[] args) throws Exception {
            token = args[0];
            params = args[1];
            channel = args[6];
            root = ((java.lang.ref.Reference<?>)field(token, "mViewAncestor")).get();
            decor = field(root, "mView");
            if (decor == null || channel == null) throw new IllegalStateException("Missing software window");
            suppressTraversal();
        }
        void suppressTraversal() throws Exception {
            Method cancel = root.getClass().getDeclaredMethod("unscheduleTraversals");
            cancel.setAccessible(true);
            cancel.invoke(root);
        }
        void layout(boolean focused) throws Exception {
            suppressTraversal();
            Class<?> view = Class.forName("android.view.View");
            Object info = field(root, "mAttachInfo");
            set(info, "mHasWindowFocus", focused);
            if (!(Boolean)view.getMethod("isAttachedToWindow").invoke(decor)) {
                set(info, "mWindowVisibility", 0);
                set(root, "mWidth", WIDTH);
                set(root, "mHeight", HEIGHT);
                Method attach = view.getDeclaredMethod("dispatchAttachedToWindow", info.getClass(), int.class);
                attach.setAccessible(true);
                attach.invoke(decor, info, 0);
            }
            int exact = 1 << 30;
            view.getMethod("measure", int.class, int.class).invoke(decor, WIDTH | exact, HEIGHT | exact);
            view.getMethod("layout", int.class, int.class, int.class, int.class)
                .invoke(decor, 0, 0, WIDTH, HEIGHT);
            reduceMotion(decor);
            suppressTraversal();
        }
    }
    private static Layer topLayer() {
        return layers.isEmpty() ? null : layers.get(layers.size()-1);
    }
    public static synchronized long bindInput(Object channel) {
        for (Layer l : layers) if (l.channel == channel && l.receiver == 0) return l.receiver = ++channelId;
        throw new IllegalStateException("Unknown channel");
    }
    public static synchronized void unbindInput(long id) {
        for (Layer l : layers) if (l.receiver == id) { l.receiver = 0; break; }
    }
    private static Object session() throws Exception {
        String api = "android.view.IWindowSession";
        Object binder = endpoint(api);
        return binder.getClass().getMethod("queryLocalInterface",String.class).invoke(binder, api);
    }
    private static Object windowCall(String op, Object[] args) throws Exception {
        if (op.equals("addToDisplayAsUser") && (Integer)args[3] == 0 && layers.size() < 4) {
            Layer layer = new Layer(args);
            Class<?> rect = Class.forName("android.graphics.Rect");
            Object bounds = rect.getConstructor(int.class,int.class,int.class,int.class)
                .newInstance(0,0,WIDTH,HEIGHT);
            args[7].getClass().getMethod("setDisplayFrame", rect).invoke(args[7], bounds);
            rect.getMethod("set",int.class,int.class,int.class,int.class).invoke(args[9],0,0,-1,-1);
            ((float[])args[10])[0] = 1f;
            layers.add(layer);
            return 3; // ADD_FLAG_IN_TOUCH_MODE | ADD_FLAG_APP_VISIBLE
        }
        for (Layer l : layers) if (args != null && args.length != 0 && l.token == args[0]) {
            if (op.equals("relayout")) {
                Object frames = args[8];
                Class<?> rect = Class.forName("android.graphics.Rect");
                for (String name : new String[]{"frame","displayFrame","parentFrame"}) {
                    Object r = field(frames,name);
                    rect.getMethod("set",int.class,int.class,int.class,int.class)
                        .invoke(r,0,0,WIDTH,HEIGHT);
                }
                set(frames,"compatScale",1f);
                Object config = field(l.root,"mLastReportedMergedConfiguration");
                Class<?> merged = config.getClass();
                args[9].getClass().getMethod("setTo",merged).invoke(args[9],config);
                Object bounds = field(frames,"displayFrame");
                args[11].getClass().getMethod("setDisplayFrame", rect).invoke(args[11], bounds);
                return 0; // No surface or configuration change.
            }
            if (op.equals("onRectangleOnScreenRequested") && args[1] != null) {
                Class.forName("android.view.View").getMethod("invalidate",Class.forName("android.graphics.Rect"))
                    .invoke(l.decor,args[1]);
                return null;
            }
            if (op.equals("cancelDraw")) return l != topLayer();
            if (op.equals("finishDrawing") && args[1] == null) {
                l.drawnSequence = (Integer)args[2];
                return null;
            }
            if (op.equals("remove")) {
                layers.remove(l);
                activeEditor = editorConnection = null;
                return null;
            }
            if (op.equals("setOnBackInvokedCallbackInfo")) { l.backCallback = args[1]; return null; }
        }
        throw new UnsupportedOperationException("Window session " + op);
    }
    // Forward text to the active editor using InputConnection. No global
    // input service, clipboard access, or key logging in the runtime.
    private static Object activeEditor, editorConnection;
    private static boolean keyInput(Object owner, int cp, int command) throws Exception {
        if (!interactive || owner != currentActivity) return false;
        Class<?> view = Class.forName("android.view.View");
        Layer layer = topLayer();
        Object root = layer == null ? field(viewRoot,"mView") : layer.decor;
        if (command == 3) {
            Class<?> key = Class.forName("android.view.KeyEvent");
            Method dispatch = view.getMethod("dispatchKeyEvent",key);
            boolean handled = false;
            for (int action : new int[]{0,1}) {
                Object event = key.getConstructor(int.class,int.class).newInstance(action,4);
                handled |= (Boolean)dispatch.invoke(root,event);
            }
            return handled;
        }
        Object focus = view.getMethod("findFocus").invoke(root);
        if (focus == null) return false;
        if (activeEditor != focus || editorConnection == null) {
            Class<?> info = Class.forName("android.view.inputmethod.EditorInfo");
            activeEditor = focus;
            editorConnection = view.getMethod("onCreateInputConnection",info)
                .invoke(focus,info.getConstructor().newInstance());
        }
        if (editorConnection == null) return false;
        Class<?> connection = Class.forName("android.view.inputmethod.InputConnection");
        if (command == 1) return (Boolean)connection.getMethod("deleteSurroundingText",int.class,int.class)
            .invoke(editorConnection,1,0);
        if (command == 2) return (Boolean)connection.getMethod("performEditorAction",int.class)
            .invoke(editorConnection,6);
        if (command != 0 || !Character.isValidCodePoint(cp) || Character.isISOControl(cp)
                || (cp >= 0xd800 && cp <= 0xdfff)) return false;
        return (Boolean)connection.getMethod("commitText",CharSequence.class,int.class)
            .invoke(editorConnection,new String(Character.toChars(cp)),1);
    }
    public static boolean dispatch(Object activity, int kind, int x, int y) throws Exception {
        Class<?> type = Class.forName("android.app.Activity");
        if (kind == 4 || kind == 3) {
            activeEditor = null;
            editorConnection = null;
        }
        if (kind == 2 || kind == 3) {
            interactive = kind == 2;
            type.getMethod("onWindowFocusChanged", boolean.class).invoke(activity, kind == 2);
            return true;
        }
        if (kind == 8) return TWO_FAS && keyInput(activity,x,y);
        if (kind != 4 && kind != 5) throw new IllegalArgumentException("Invalid window event");
        Class<?> motion = Class.forName("android.view.MotionEvent");
        long now = (Long) Class.forName("android.os.SystemClock").getMethod("uptimeMillis").invoke(null);
        if (kind == 4) touchStart = now;
        Object event = motion.getMethod("obtain", long.class, long.class, int.class,
                float.class, float.class, int.class).invoke(null, touchStart, now,
                        kind - 4, (float) x, (float) y, 0);
        try {
            Layer layer = topLayer();
            if (layer != null) {
                if (layer.receiver == 0) return false;
                return (Boolean)Class.forName("android.view.View").getMethod("dispatchTouchEvent", motion)
                    .invoke(layer.decor, event);
            }
            return (Boolean) type.getMethod("dispatchTouchEvent", motion).invoke(activity, event);
        } finally {
            motion.getMethod("recycle").invoke(event);
        }
    }
    public static java.nio.ByteBuffer render(Object activity) throws Exception {
        Class<?> activityClass = Class.forName("android.app.Activity");
        Object window = activityClass.getMethod("getWindow").invoke(activity);
        Object decor = Class.forName("android.view.Window").getMethod("getDecorView").invoke(window);
        Class<?> bitmap = Class.forName("android.graphics.Bitmap");
        Class<?> canvas = Class.forName("android.graphics.Canvas");
        if (frameBuffer == null) {
            Class<?> config = Class.forName("android.graphics.Bitmap$Config");
            frameImage = bitmap.getMethod("createBitmap", int.class, int.class, config)
                    .invoke(null, WIDTH, HEIGHT, config.getField("ARGB_8888").get(null));
            frameCanvas = canvas.getConstructor(bitmap).newInstance(frameImage);
            frameBuffer = java.nio.ByteBuffer.allocateDirect(WIDTH * HEIGHT * 4);
        }
        if (viewRoot != null)
            set(field(viewRoot,"mAttachInfo"),"mHasWindowFocus",interactive && layers.isEmpty());
        bitmap.getMethod("eraseColor", int.class).invoke(frameImage, 0);
        Class.forName("android.view.View").getMethod("draw", canvas).invoke(decor, frameCanvas);
        for (Layer layer : new java.util.ArrayList<>(layers)) {
            layer.layout(interactive && layer == topLayer());
            int flags = layer.params.getClass().getField("flags").getInt(layer.params);
            if ((flags & 2) != 0) {
                float dim = layer.params.getClass().getField("dimAmount").getFloat(layer.params);
                canvas.getMethod("drawColor",int.class).invoke(frameCanvas, Math.round(255*dim)<<24);
            }
            Class.forName("android.view.View").getMethod("draw",canvas).invoke(layer.decor,frameCanvas);
        }
        frameBuffer.clear();
        bitmap.getMethod("copyPixelsToBuffer", java.nio.Buffer.class).invoke(frameImage, frameBuffer);
        return frameBuffer;
    }
    // Detached views have no AttachInfo drawing time. Suppress layout
    // animations on this CPU-only profile so that they cannot remain at t=0.
    private static void reduceMotion(Object node) throws Exception {
        if (TWO_FAS) {
            // Software display has neither an audio route nor a vibrator.
            Class<?> view = Class.forName("android.view.View");
            view.getMethod("setSoundEffectsEnabled", boolean.class).invoke(node, false);
            view.getMethod("setHapticFeedbackEnabled", boolean.class).invoke(node, false);
        }
        Class<?> group = Class.forName("android.view.ViewGroup");
        if (!group.isInstance(node)) return;
        // RecyclerView defers item transitions until its first attached
        // traversal. End pending transitions via its public API.
        if (node.getClass().getName().equals("androidx.recyclerview.widget.RecyclerView")) {
            Object animator = node.getClass().getMethod("getItemAnimator").invoke(node);
            if (animator != null) animator.getClass().getMethod("endAnimations").invoke(animator);
        }
        if (group.getMethod("getLayoutAnimation").invoke(node) != null) {
            group.getMethod("setLayoutAnimation", Class.forName("android.view.animation.LayoutAnimationController"))
                    .invoke(node, new Object[]{null});
        }
        int count = (Integer) group.getMethod("getChildCount").invoke(node);
        Method child = group.getMethod("getChildAt", int.class);
        for (int i = 0; i < count; i++) reduceMotion(child.invoke(node, i));
    }
    private static Object viewRoot;
    private static void set(Object owner, String name, Object value) throws Exception {
        java.lang.reflect.Field field = owner.getClass().getDeclaredField(name);
        field.setAccessible(true);
        field.set(owner, value);
    }
    private static void attachView(Object activity, Object decor) throws Exception {
        Class<?> context = Class.forName("android.content.Context");
        Class<?> display = Class.forName("android.view.Display");
        Class<?> session = Class.forName("android.view.IWindowSession");
        Class<?> layout = Class.forName("android.view.WindowLayout");
        Class<?> root = Class.forName("android.view.ViewRootImpl");
        Object binder = endpoint(session.getName());
        Object windowSession = binder.getClass().getMethod("queryLocalInterface", String.class)
            .invoke(binder, session.getName());
        Object screen = context.getMethod("getDisplay").invoke(activity);
        viewRoot = root.getConstructor(context, display, session, layout)
            .newInstance(activity, screen, windowSession, layout.getConstructor().newInstance());
        set(viewRoot, "mView", decor);
        set(viewRoot, "mWidth", WIDTH);
        set(viewRoot, "mHeight", HEIGHT);
        java.lang.reflect.Field field = root.getDeclaredField("mAttachInfo");
        field.setAccessible(true);
        Object info = field.get(viewRoot);
        set(info, "mRootView", decor);
        set(info, "mWindowVisibility", 0);
        set(info, "mHasWindowFocus", interactive);
        Class<?> view = Class.forName("android.view.View");
        Method attach = view.getDeclaredMethod("dispatchAttachedToWindow", info.getClass(), int.class);
        attach.setAccessible(true);
        attach.invoke(decor, info, 0);
        if (!(Boolean)view.getMethod("isAttachedToWindow").invoke(decor)) throw new IllegalStateException();
    }
    private static Object surfaceTexture, gameView, frameSurface;
    private static Object findGlView(Object item) throws Exception {
        if (Class.forName("android.opengl.GLSurfaceView").isInstance(item)) return item;
        Class<?> group = Class.forName("android.view.ViewGroup");
        if (!group.isInstance(item)) return null;
        int n=(Integer) group.getMethod("getChildCount").invoke(item);
        for(int i=0;i<n;++i){
            Object result=findGlView(group.getMethod("getChildAt",int.class).invoke(item,i));
            if(result!=null)return result;
        }
        return null;
    }
    public static void attachGameSurface() throws Exception {
        if (!GAME || gameView == null || surfaceTexture != null) throw new IllegalStateException();
        Class<?> texture = Class.forName("android.graphics.SurfaceTexture");
        surfaceTexture = texture.getConstructor(boolean.class).newInstance(false);
        texture.getMethod("setDefaultBufferSize",int.class,int.class).invoke(surfaceTexture,WIDTH,HEIGHT);
        Class<?> surface = Class.forName("android.view.Surface");
        Class<?> holder = Class.forName("android.view.SurfaceHolder");
        Class<?> sv = Class.forName("android.opengl.GLSurfaceView");
        Object owner = sv.getMethod("getHolder").invoke(gameView);
        frameSurface = holder.getMethod("getSurface").invoke(owner);
        Object source = surface.getConstructor(texture).newInstance(surfaceTexture);
        surface.getMethod("transferFrom",surface).invoke(frameSurface,source);
        if (!(Boolean) surface.getMethod("isValid").invoke(frameSurface)) throw new IllegalStateException();
        System.out.println("AXE_EGL_SURFACE_ATTACHED");
        sv.getMethod("surfaceCreated",holder).invoke(gameView,owner);
        sv.getMethod("surfaceChanged",holder,int.class,int.class,int.class).invoke(gameView,owner,1,WIDTH,HEIGHT);
        System.out.println("AXE_EGL_SURFACE_CHANGED");
    }
    public static boolean checkDecor(Object activity) throws Exception {
        Class<?> activityClass = Class.forName("android.app.Activity");
        Object window = activityClass.getMethod("getWindow").invoke(activity);
        Class<?> windowClass = Class.forName("android.view.Window");
        Object decor = windowClass.getMethod("getDecorView").invoke(window);
        if (!Class.forName("com.android.internal.policy.DecorView").isInstance(decor) ||
                decor != windowClass.getMethod("peekDecorView").invoke(window)) return false;
        Class<?> view = Class.forName("android.view.View");
        int contentId = Class.forName("android.R$id").getField("content").getInt(null);
        Object content = view.getMethod("findViewById", int.class).invoke(decor, contentId);
        if (!Class.forName("android.view.ViewGroup").isInstance(content)) return false;
        if ((GAME || (TWO_FAS && SECONDARY.equals(activity.getClass().getName())))) currentActivity = activity;
        if ((GAME || (TWO_FAS && SECONDARY.equals(activity.getClass().getName()))) && viewRoot == null)
            attachView(activity, decor);
        Class<?> spec = Class.forName("android.view.View$MeasureSpec");
        Method exact = spec.getMethod("makeMeasureSpec", int.class, int.class);
        int mode = spec.getField("EXACTLY").getInt(null);
        view.getMethod("measure", int.class, int.class)
                .invoke(decor, exact.invoke(null, WIDTH, mode), exact.invoke(null, HEIGHT, mode));
        view.getMethod("layout", int.class, int.class, int.class, int.class)
                .invoke(decor, 0, 0, WIDTH, HEIGHT);
        if (GAME && gameView==null) gameView=findGlView(decor);
        reduceMotion(decor);
        return (Integer) view.getMethod("getWidth").invoke(decor) == WIDTH &&
                (Integer) view.getMethod("getHeight").invoke(decor) == HEIGHT;
    }
    public static boolean loadFonts() throws Exception {
        Class<?> typeface = Class.forName("android.graphics.Typeface");
        typeface.getMethod("loadPreinstalledSystemFontMap").invoke(null);
        if (typeface.getField("DEFAULT").get(null) == null) return false;
        Class<?> paint = Class.forName("android.graphics.Paint");
        Object brush = paint.getConstructor().newInstance();
        paint.getMethod("setTextSize", float.class).invoke(brush, 16f);
        float width = (Float) paint.getMethod("measureText", String.class).invoke(brush, "Aegis");
        return width > 0 && width < WIDTH;
    }
    public static boolean checkDisplay(Object activity) throws Exception {
        Class<?> context = Class.forName("android.content.Context");
        Object display = context.getMethod("getDisplay").invoke(activity);
        if (display == null) return false;
        Class<?> d = Class.forName("android.view.Display");
        Class<?> metrics = Class.forName("android.util.DisplayMetrics");
        Object dimensions = metrics.getConstructor().newInstance();
        d.getMethod("getRealMetrics", metrics).invoke(display, dimensions);
        return (Integer) d.getMethod("getDisplayId").invoke(display) == 0 &&
                metrics.getField("widthPixels").getInt(dimensions) == WIDTH &&
                metrics.getField("heightPixels").getInt(dimensions) == HEIGHT &&
                metrics.getField("densityDpi").getInt(dimensions) == DPI;
    }
    // AppCompat inflates this exact vector as its compatibility test.
    public static boolean checkDrawable(Object activity) throws Exception {
        Class<?> context = Class.forName("android.content.Context");
        Object icon = context.getMethod("getDrawable", int.class).invoke(activity, 0x7f080076);
        Class<?> drawable = Class.forName("android.graphics.drawable.VectorDrawable");
        if (!drawable.isInstance(icon)) return false;
        Class<?> bitmap = Class.forName("android.graphics.Bitmap");
        Class<?> config = Class.forName("android.graphics.Bitmap$Config");
        Class<?> canvas = Class.forName("android.graphics.Canvas");
        Object image = bitmap.getMethod("createBitmap", int.class, int.class, config)
                .invoke(null, 24, 24, config.getField("ARGB_8888").get(null));
        Object surface = canvas.getConstructor(bitmap).newInstance(image);
        drawable.getMethod("setBounds", int.class, int.class, int.class, int.class)
                .invoke(icon, 0, 0, 24, 24);
        drawable.getMethod("draw", canvas).invoke(icon, surface);
        Method pixel = bitmap.getMethod("getPixel", int.class, int.class);
        return (Integer) pixel.invoke(image, 0, 0) == 0 &&
                (Integer) pixel.invoke(image, 12, 12) == 0xffffffff;
    }
    public static boolean checkInput() throws Exception {
        Class<?> motion = Class.forName("android.view.MotionEvent");
        Object event = motion.getMethod("obtain", long.class, long.class, int.class,
                float.class, float.class, int.class).invoke(null, 10L, 15L, 2, 17.5f, 27.0f, 0);
        try {
            if ((Integer) motion.getMethod("getAction").invoke(event) != 2 ||
                    (Float) motion.getMethod("getX").invoke(event) != 17.5f ||
                    (Float) motion.getMethod("getY").invoke(event) != 27.0f ||
                    (Long) motion.getMethod("getEventTime").invoke(event) != 15L) return false;
        } finally {
            motion.getMethod("recycle").invoke(event);
        }
        Class<?> key = Class.forName("android.view.KeyEvent");
        Object down = key.getConstructor(int.class, int.class).newInstance(0, 66);
        return (Integer) key.getMethod("getAction").invoke(down) == 0 &&
                (Integer) key.getMethod("getKeyCode").invoke(down) == 66;
    }
    // Exercise Android's software Canvas on a mutable ARGB_8888 Bitmap.
    public static boolean checkCanvas() throws Exception {
        Class<?> bitmap = Class.forName("android.graphics.Bitmap");
        Class<?> config = Class.forName("android.graphics.Bitmap$Config");
        Class<?> canvas = Class.forName("android.graphics.Canvas");
        Class<?> paint = Class.forName("android.graphics.Paint");
        Object image = bitmap.getMethod("createBitmap", int.class, int.class, config)
                .invoke(null, 8, 8, config.getField("ARGB_8888").get(null));
        Object surface = canvas.getConstructor(bitmap).newInstance(image);
        Object brush = paint.getConstructor().newInstance();
        paint.getMethod("setColor", int.class).invoke(brush, 0xff336699);
        canvas.getMethod("drawRect", float.class, float.class, float.class, float.class, paint)
                .invoke(surface, 1f, 1f, 7f, 7f, brush);
        int[] pixels = new int[64];
        bitmap.getMethod("getPixels", int[].class, int.class, int.class, int.class, int.class,
                int.class, int.class).invoke(image, pixels, 0, 8, 0, 0, 8, 8);
        for (int i = 0; i < pixels.length; i++) {
            boolean inside = i % 8 > 0 && i % 8 < 7 && i / 8 > 0 && i / 8 < 7;
            if (pixels[i] != (inside ? 0xff336699 : 0)) return false;
        }
        return true;
    }
    public static boolean checkLayout(Object activity) throws Exception {
        Object resources = activity.getClass().getMethod("getResources").invoke(activity);
        Object parser = resources.getClass().getMethod("getLayout", int.class).invoke(resources, 0x7f0c0023);
        Class<?> api = Class.forName("android.content.res.XmlResourceParser");
        try {
            int starts = 0, ends = 0;
            boolean toolbar = false, fragment = false;
            for (int count = 0; count < 128; count++) {
                int event = (Integer) api.getMethod("next").invoke(parser);
                if (event == 1) return starts == 8 && ends == starts && toolbar && fragment;
                if (event == 3) ends++;
                if (event != 2) continue;
                String name = (String) api.getMethod("getName").invoke(parser);
                if (starts == 0 && !"androidx.coordinatorlayout.widget.CoordinatorLayout".equals(name)) return false;
                if ("com.google.android.material.appbar.MaterialToolbar".equals(name)) toolbar = true;
                if ("fragment".equals(name)) fragment = true;
                starts++;
            }
            return false;
        } finally {
            api.getMethod("close").invoke(parser);
        }
    }
    public static byte[] readXml(int cookie, String path) throws java.io.IOException {
        if ((cookie != 1 && cookie != 2) || !path.startsWith("res/") || !path.endsWith(".xml")
                || path.contains("..")) throw new java.io.IOException("Not an XML asset");
        return readZip(cookie, path, 262144);
    }
    private static String packagePath(int cookie) {
        return cookie == 1 ? "/system/framework/framework-res.apk"
                : FEUDAL ? "/system/app/AXEStore4/AXEStore4.apk"
                : SHATTERED ? "/system/app/AXEStore5/AXEStore5.apk"
                : GAME ? "/system/app/AXEStore3/AXEStore3.apk" : TWO_FAS ? "/system/app/AXEStore2/AXEStore2.apk"
                : "org.anyos.axe.fdroid.aegis".equals(System.getenv("AXE_PACKAGE"))
                ? "/system/app/AXEStore/AXEStore.apk" : "/system/app/Aegis/Aegis.apk";
    }
    // The pinned APK is immutable for the lifetime of this process. Android
    // returns direct children, including implicit ZIP directories, in name order.
    private static Map<String,String[]> assetDirectories;
    public static synchronized String[] listAssets(String dir) throws java.io.IOException {
        if (dir == null || dir.startsWith("/") || dir.contains("\\") || dir.indexOf(0) >= 0)
            throw new java.io.IOException("Invalid asset directory");
        if (assetDirectories == null) {
            Map<String,java.util.TreeSet<String>> tree = new LinkedHashMap<>();
            try (java.util.zip.ZipFile zip = new java.util.zip.ZipFile(packagePath(2))) {
                java.util.Enumeration<? extends java.util.zip.ZipEntry> entries = zip.entries();
                int remaining = 4 * 1024 * 1024;
                while (entries.hasMoreElements()) {
                    String name = entries.nextElement().getName();
                    if (!name.startsWith("assets/")) continue;
                    String path = name.substring(7);
                    int start = 0;
                    while (start < path.length()) {
                        int end = path.indexOf('/', start);
                        if (end < 0) end = path.length();
                        String component = path.substring(start, end);
                        if (component.isEmpty() || component.equals(".") || component.equals(".."))
                            throw new java.io.IOException("Invalid asset path");
                        remaining -= end + 1;
                        if (remaining < 0) throw new java.io.IOException("Asset index too large");
                        String parent = start == 0 ? "" : path.substring(0, start - 1);
                        tree.computeIfAbsent(parent, key -> new java.util.TreeSet<String>()).add(component);
                        start = end + 1;
                    }
                }
            }
            Map<String,String[]> index = new LinkedHashMap<>();
            for (Map.Entry<String,java.util.TreeSet<String>> entry : tree.entrySet())
                index.put(entry.getKey(), entry.getValue().toArray(new String[0]));
            assetDirectories = index;
        }
        while (dir.endsWith("/")) dir = dir.substring(0, dir.length() - 1);
        String[] result = assetDirectories.get(dir);
        return result == null ? new String[0] : result.clone();
    }
    public static Object assetFd(String name, long[] range) throws Exception {
        if (range == null || range.length < 2 || name.isEmpty() || name.length() > 512
                || name.startsWith("/") || name.contains("..") || name.contains("\\") || name.indexOf(0) >= 0)
            throw new java.io.FileNotFoundException("Invalid asset");
        File apk = new File(packagePath(2));
        try (java.util.zip.ZipFile zip = new java.util.zip.ZipFile(apk)) {
            java.util.zip.ZipEntry entry = zip.getEntry("assets/" + name);
            if (entry == null || entry.isDirectory() || entry.getMethod() != java.util.zip.ZipEntry.STORED)
                throw new java.io.FileNotFoundException("Missing or compressed asset");
            long offset = (Long)entry.getClass().getMethod("getDataOffset").invoke(entry);
            if (offset < 0 || entry.getSize() < 0 || entry.getSize() > apk.length() - offset)
                throw new java.io.FileNotFoundException("Invalid package offset");
            range[0] = offset;
            range[1] = entry.getSize();
            Class<?> type = Class.forName("android.os.ParcelFileDescriptor");
            return type.getMethod("open", File.class, int.class).invoke(null, apk, type.getField("MODE_READ_ONLY").getInt(null));
        }
    }
    private static byte[] readZip(int cookie, String path, int limit) throws java.io.IOException {
        String apk = packagePath(cookie);
        try (java.util.zip.ZipFile zip = new java.util.zip.ZipFile(apk)) {
            java.util.zip.ZipEntry entry = zip.getEntry(path);
            if (entry == null) throw new java.io.FileNotFoundException(path);
            if (entry.isDirectory() || entry.getSize() < 0 || entry.getSize() > limit) {
                throw new java.io.IOException("Invalid package asset");
            }
            byte[] data = new byte[(int) entry.getSize()];
            try (java.io.DataInputStream in = new java.io.DataInputStream(zip.getInputStream(entry))) {
                in.readFully(data);
                if (in.read() != -1) throw new java.io.IOException("Extra package data");
            }
            return data;
        }
    }
    public static int taskColor() throws Exception {
        Object detail = taskDescription;
        if (detail == null) throw new IllegalStateException();
        return (Integer) detail.getClass().getMethod("getPrimaryColor").invoke(detail);
    }
    private static final String SECONDARY = "com.twofasapp.ui.main.MainActivity";
    private static final String PERMISSIONS = "org.anyos.axe.permissions";
    private static final String PERMISSION_REQUEST = "@android:requestPermissions:";
    private static Object currentActivity;
    private static Object permissionReply;
    private static int permissionRequestCode;
    private static Object nextIntent;
    private static boolean finishing;
    public static Object[] nextActivity(Object old, Object instrumentation) throws Exception {
        if (!TWO_FAS || nextIntent == null || !finishing || !LAUNCHER.equals(old.getClass().getName()))
            throw new IllegalStateException("Expected a finished launcher and an explicit intent");
        Class<?> api = Class.forName("android.app.Instrumentation");
        Class<?> activity = Class.forName("android.app.Activity");
        api.getMethod("callActivityOnPause", activity).invoke(instrumentation, old);
        api.getMethod("callActivityOnStop", activity).invoke(instrumentation, old);
        api.getMethod("callActivityOnDestroy", activity).invoke(instrumentation, old);
        Object target = api.getMethod("newActivity", ClassLoader.class, String.class, Class.forName("android.content.Intent"))
                .invoke(instrumentation, old.getClass().getClassLoader(), SECONDARY, nextIntent);
        Object intent = nextIntent;
        nextIntent = null;
        taskToken = null;
        mainActivity = null;
        taskDescription = null;
        finishing = false;
        return new Object[]{target, intent};
    }
    public static void registerTask(Object token, Object info) {
        if (token == null || taskToken != null) throw new IllegalStateException();
        taskToken = token;
        mainActivity = info;
    }

    private Object settingsHolder;
    private static Object settingsProvider() throws Exception {
        Class<?> infoType = Class.forName("android.content.pm.ProviderInfo");
        Object info = infoType.getConstructor().newInstance();
        infoType.getField("authority").set(info, "settings");
        infoType.getField("packageName").set(info, "android");
        infoType.getField("name").set(info, "org.anyos.axe.Settings");
        Class<?> appType = Class.forName("android.content.pm.ApplicationInfo");
        Object app = appType.getConstructor().newInstance();
        appType.getField("packageName").set(app, "android");
        infoType.getField("applicationInfo").set(info, app);
        Object provider = endpoint("android.content.IContentProvider");
        Class<?> holderType = Class.forName("android.app.ContentProviderHolder");
        Object holder = holderType.getConstructor(infoType).newInstance(info);
        Object owner = provider.getClass().getMethod("queryLocalInterface", String.class)
                .invoke(provider, "android.content.IContentProvider");
        holderType.getField("provider").set(holder, owner);
        holderType.getField("noReleaseNeeded").setBoolean(holder, true);
        return holder;
    }

    public static boolean startupRegistered() throws Exception {
        synchronized (activity) {
            for (Object filter : activity.receivers.values()) {
                if ((Boolean) filter.getClass().getMethod("hasAction", String.class)
                        .invoke(filter, "android.intent.action.SCREEN_OFF")) {
                    synchronized (shortcuts) {
                        return shortcuts.dynamic.containsKey("shortcut_new");
                    }
                }
            }
        }
        return false;
    }

    // Keep at most one pending text toast for this private foreground
    // profile. Android still denies the POST_NOTIFICATIONS permission.
    private static byte[] pendingToast;
    private static long nextToast;
    private static synchronized void enqueueToast(Object[] args) {
        if (!APP_ID.equals(args[0]) || args[1] == null ||
                !(args[2] instanceof CharSequence) || (Integer) args[5] != 0) {
            throw new SecurityException("Invalid Android toast");
        }
        long now = System.nanoTime();
        if (pendingToast != null || now < nextToast) return;
        int duration = (Integer) args[3];
        byte[] text = args[2].toString().getBytes(java.nio.charset.StandardCharsets.UTF_8);
        if (text.length == 0 || text.length > 128 || (duration != 0 && duration != 1)) return;
        byte[] packet = new byte[256];
        packet[0] = (byte)duration;
        packet[1] = (byte)text.length;
        System.arraycopy(text, 0, packet, 2, text.length);
        pendingToast = packet;
        nextToast = now + 2_000_000_000L;
    }
    public static synchronized byte[] takeToast() {
        byte[] packet = pendingToast;
        pendingToast = null;
        return packet;
    }
    public static void testToast(Object context) throws Exception {
        Class<?> toast = Class.forName("android.widget.Toast");
        Object item = toast.getMethod("makeText", Class.forName("android.content.Context"),
                CharSequence.class, int.class).invoke(null, context, "Android text toast", 1);
        toast.getMethod("show").invoke(item);
    }
    private static Object copyChannel(Object channel) throws Exception {
        Class<?> type = Class.forName("android.app.NotificationChannel");
        Class<?> parcel = Class.forName("android.os.Parcel");
        Object data = parcel.getMethod("obtain").invoke(null);
        try {
            type.getMethod("writeToParcel", parcel, int.class).invoke(channel, data, 0);
            parcel.getMethod("setDataPosition", int.class).invoke(data, 0);
            return Class.forName("android.os.Parcelable$Creator").getMethod("createFromParcel", parcel)
                    .invoke(type.getField("CREATOR").get(null), data);
        } finally {
            parcel.getMethod("recycle").invoke(data);
        }
    }

    @Override public synchronized Object invoke(Object proxy, Method method, Object[] args)
            throws Exception {
        String op = method.getName();
        if (op.equals("asBinder")) return binder;
        if (descriptor.equals("android.os.IPowerManager") && op.equals("isInteractive")) return interactive;
        if (descriptor.equals("android.app.IUiModeManager")) {
            if (op.equals("addCallback")) {
                if (args[0] == null || contrastCallbacks.size() > 32) throw new IllegalStateException();
                contrastCallbacks.add(args[0]);
                return null;
            }
            if (op.equals("getContrast")) return 0f;
            if (op.equals("getNightMode")) return nightMode;
            if (op.equals("setApplicationNightMode")) {
                int mode = (Integer) args[0];
                if (mode < 0 || mode > 3) throw new IllegalArgumentException();
                Class<?> res = Class.forName("android.content.res.Resources");
                Class<?> conf = Class.forName("android.content.res.Configuration");
                Object app = Class.forName("android.app.ActivityThread").getMethod("currentApplication").invoke(null);
                Object source = Class.forName("android.content.Context").getMethod("getResources").invoke(app);
                Object original = res.getMethod("getConfiguration").invoke(source);
                Object config = conf.getConstructor(conf).newInstance(original);
                java.lang.reflect.Field ui = conf.getField("uiMode");
                int night = mode == 2 ? 0x20 : 0x10;
                if ((ui.getInt(config) & 0x30) != night) {
                    ui.setInt(config, (ui.getInt(config) & ~0x30) | night);
                    res.getMethod("updateConfiguration", conf, Class.forName("android.util.DisplayMetrics"))
                            .invoke(source, config, null);
                }
                nightMode = mode;
                return null;
            }
        }
        if (descriptor.equals("android.hardware.input.IInputManager")) {
            // AXE dispatches touch events directly. No gamepad is attached.
            if (op.equals("getVelocityTrackerStrategy")) return "default";
            if (op.equals("getInputDeviceIds")) return new int[0];
            if (op.equals("getInputDevice")) return null;
            if (op.equals("registerInputDevicesChangedListener")) {
                if (args[0] == null || inputListener != null) throw new IllegalStateException();
                inputListener = args[0];
                return null;
            }
        }
        if (descriptor.equals("android.content.IClipboard")) {
            int pkg = op.equals("setPrimaryClip") ? 1 : 0;
            if (pkg < args.length && APP_ID.equals(args[pkg])) {
                if (op.equals("getPrimaryClip")) return primaryClip;
                if (op.equals("hasPrimaryClip")) return primaryClip != null;
                if (op.equals("setPrimaryClip")) {
                    if (args[0]==null) throw new IllegalArgumentException();
                    primaryClip=args[0];
                    return null;
                }
                if (op.equals("clearPrimaryClip")) {primaryClip=null;return null;}
            }
        }
        if (descriptor.equals("android.media.IAudioService")) {
            if (op.equals("trackPlayer")) {
                if (args[0] == null || players.size() >= 64 || playerNumber == Integer.MAX_VALUE)
                    throw new IllegalStateException("Audio player limit");
                int id = ++playerNumber;
                players.put(id, args[0]);
                playerStates.put(id,1);
                return id;
            }
            if (op.equals("playerEvent")) {
                int id = (Integer)args[0], event = (Integer)args[1], device = (Integer)args[2];
                if (!players.containsKey(id)) throw new IllegalArgumentException("Unknown player");
                playerStates.put(id,event);
                if (device >= 0) playerDevices.put(id,device);
                return null;
            }
            if (op.equals("releasePlayer")) {
                // Android finalizes partially constructed players without a registered id.
                if ((Integer) args[0] <= 0) return null;
                playerStates.remove(args[0]);
                playerDevices.remove(args[0]);
                if (players.remove(args[0]) == null) throw new IllegalArgumentException("Unknown player");
                return null;
            }
        }
        if (descriptor.equals("android.os.storage.IStorageManager") && op.equals("getVolumeList")) {
            if (!APP_ID.equals(args[1])) throw new SecurityException();
            return java.lang.reflect.Array.newInstance(Class.forName("android.os.storage.StorageVolume"), 0);
        }
        if (descriptor.equals("android.app.INotificationManager")) {
            if (op.equals("enqueueTextToast")) {
                enqueueToast(args);
                return null;
            }
            if (op.equals("createNotificationChannels")) {
                if (!APP_ID.equals(args[0])) throw new SecurityException();
                Class<?> channel = Class.forName("android.app.NotificationChannel");
                List<?> entries = (List<?>) args[1].getClass().getMethod("getList").invoke(args[1]);
                if (entries.size() > 128) throw new IllegalArgumentException();
                Map<String,Object> next = new LinkedHashMap<>(notificationChannels);
                for (Object item : entries) {
                    String id = (String) channel.getMethod("getId").invoke(item);
                    CharSequence name = (CharSequence) channel.getMethod("getName").invoke(item);
                    int importance = (Integer) channel.getMethod("getImportance").invoke(item);
                    if (id == null || id.isEmpty() || id.length() > 1000 || "miscellaneous".equals(id)
                            || name == null || name.length() == 0 || importance < 0 || importance > 5)
                        throw new IllegalArgumentException("Invalid notification channel");
                    next.put(id, copyChannel(item));
                }
                if (next.size() > 128) throw new IllegalStateException("Channel limit");
                notificationChannels.clear();
                notificationChannels.putAll(next);
                System.out.println("AXE_NOTIFICATION_CHANNELS " + next.size());
                return null;
            }
            if (op.equals("getNotificationChannel")) {
                if (!APP_ID.equals(args[0]) || !APP_ID.equals(args[2]) || (Integer) args[1] != 0)
                    throw new SecurityException();
                Object channel = notificationChannels.get(args[3]);
                return channel == null ? null : copyChannel(channel);
            }
            if (op.equals("deleteNotificationChannel")) {
                if (!APP_ID.equals(args[0])) throw new SecurityException();
                notificationChannels.remove(args[1]);
                return null;
            }
        }
        if (descriptor.equals("android.permission.IPermissionManager") &&
                op.equals("shouldShowRequestPermissionRationale") && APP_ID.equals(args[0])) {
            // No camera or permission-grant activity in this software display.
            return false;
        }
        if (descriptor.equals("android.app.IActivityManager") && op.equals("checkPermission")) {
            // No Android permissions are granted to the synthetic test app.
            // Avoid Android's early-boot grant for root/system numeric UIDs.
            return -1;
        }
        if (descriptor.equals("android.os.IUserManager") &&
                (op.equals("isUserUnlockingOrUnlocked") || op.equals("isUserUnlocked"))) {
            if (TWO_FAS || GAME) {
                File data = new File("/data/user/0/" + APP_ID);
                return (Integer) args[0] == 0 && data.isDirectory() && data.canRead();
            }
            // The test process owns one volatile profile. It is only available
            // after the vault roundtrip in that same private RAM volume.
            File entry = new File("/data/user/0/com.beemdevelopment.aegis/files/axe-session");
            return (Integer) args[0] == 0 && entry.isFile() && entry.canRead();
        }
        if (descriptor.equals("android.app.IActivityManager")) {
            if (TWO_FAS && op.equals("getIntentSenderWithFeature") && APP_ID.equals(args[1])
                    && ((Integer) args[8] & 0x20000000) != 0) {
                return null; // FLAG_NO_CREATE and no pending local intents.
            }
            if (TWO_FAS && op.equals("getHistoricalProcessExitReasons")
                    && (args[0] == null || APP_ID.equals(args[0]))) {
                return Class.forName("android.content.pm.ParceledListSlice")
                    .getMethod("emptyList").invoke(null);
            }
            if (TWO_FAS && op.equals("getMemoryInfo")) {
                Runtime runtime = Runtime.getRuntime();
                long total = runtime.maxMemory(), available = total - runtime.totalMemory() + runtime.freeMemory();
                Class<?> info = args[0].getClass();
                info.getField("totalMem").setLong(args[0], total);
                info.getField("availMem").setLong(args[0], available);
                info.getField("threshold").setLong(args[0], total / 8);
                info.getField("lowMemory").setBoolean(args[0], available < total / 8);
                return null;
            }
            if (op.equals("getMyMemoryState") || op.equals("getRunningAppProcesses")) {
                Class<?> type = Class.forName("android.app.ActivityManager$RunningAppProcessInfo");
                Class<?> process = Class.forName("android.os.Process");
                boolean list = op.equals("getRunningAppProcesses");
                Object info = list ? type.getConstructor().newInstance() : args[0];
                type.getField("processName").set(info, APP_ID);
                type.getField("pkgList").set(info, new String[]{APP_ID});
                type.getField("pid").set(info, process.getMethod("myPid").invoke(null));
                type.getField("uid").set(info, process.getMethod("myUid").invoke(null));
                type.getField("importance").set(info, type.getField("IMPORTANCE_FOREGROUND").get(null));
                return list ? java.util.Collections.singletonList(info) : null;
            }
            if (op.equals("registerReceiverWithFeature")) {
                if (APP_ID.equals(args[1]) && args[4] == null && args[5] != null) {
                    return null; // Queries for sticky broadcasts do not register receivers.
                }
                if (!APP_ID.equals(args[1]) || args[4] == null ||
                        args[5] == null || ((Integer) args[8] & 4) == 0) {
                    throw new UnsupportedOperationException("Expected private application receiver");
                }
                if (receivers.size() >= 16) throw new IllegalStateException("Receiver limit");
                receivers.put(args[4], args[5]);
                return null; // No sticky broadcasts in this process.
            }
            if (op.equals("unregisterReceiver")) {
                if (receivers.remove(args[0]) == null) {
                    throw new IllegalArgumentException("Unregistered receiver");
                }
                return null;
            }
        }
        if (descriptor.equals("android.content.pm.IShortcutService") &&
                op.equals("setDynamicShortcuts")) {
            if (!APP_ID.equals(args[0]) || (Integer) args[2] != 0) {
                throw new SecurityException("Unknown caller");
            }
            List<?> entries = (List<?>) args[1].getClass().getMethod("getList").invoke(args[1]);
            if (entries.size() > 5) return false;
            Map<String, Object> next = new LinkedHashMap<>();
            for (Object entry : entries) {
                Class<?> type = entry.getClass();
                String key = (String) type.getMethod("getId").invoke(entry);
                if (!args[0].equals(type.getMethod("getPackage").invoke(entry)) ||
                        key == null || key.isEmpty() || next.put(key, entry) != null) {
                    throw new IllegalArgumentException("Invalid shortcut");
                }
            }
            dynamic.clear();
            dynamic.putAll(next);
            return true;
        }
        if ((TWO_FAS || GAME) && descriptor.equals("android.view.IWindowManager") && op.equals("openSession")) return session();
        if ((TWO_FAS || GAME) && descriptor.equals("android.view.IWindowManager")
                && op.equals("isInTouchMode") && (Integer)args[0] == 0) return true;
        if ((TWO_FAS || GAME) && descriptor.equals("android.view.IWindowSession")) return windowCall(op,args);
        if (descriptor.equals("android.view.IWindowManager") && op.equals("useBLAST")) {
            // Software Canvas uses no SurfaceFlinger buffer queue.
            return false;
        }
        if (descriptor.equals("android.view.IWindowManager") && op.equals("getCurrentAnimatorScale")) {
            return Class.forName("android.animation.ValueAnimator").getMethod("getDurationScale").invoke(null);
        }
        if (descriptor.equals("android.view.IWindowManager") && op.equals("hasNavigationBar") && (Integer)args[0] == 0) {
            // No system navigation bar is attached to the software display.
            return false;
        }
        if (descriptor.equals("android.hardware.display.IDisplayManager")) {
            if (op.equals("getPreferredWideGamutColorSpaceId")) {
                Class<?> named = Class.forName("android.graphics.ColorSpace$Named");
                return ((Enum<?>) named.getField("SRGB").get(null)).ordinal();
            }
            if (op.equals("getOverlaySupport")) return null;
            if (op.equals("getDisplayInfo")) return (Integer)args[0] == 0 ? displayInfo() : null;
            if (op.equals("getDisplayIds")) return new int[]{0};
            if (op.equals("registerCallbackWithEventMask")) {
                displayCallback = args[0];
                eventMask = ((Number)args[1]).longValue();
                return null;
            }
        }
        if (TWO_FAS && descriptor.equals("android.app.IActivityTaskManager") && op.equals("startActivity")) {
            Class<?> type = Class.forName("android.content.Intent");
            Class<?> name = Class.forName("android.content.ComponentName");
            Object component = type.getMethod("getComponent").invoke(args[3]);
            if (currentActivity != null && permissionReply == null && APP_ID.equals(args[1])
                    && args[5] == taskToken && PERMISSION_REQUEST.equals(args[6])
                    && PERMISSIONS.equals(type.getMethod("getPackage").invoke(args[3]))
                    && "android.content.pm.action.REQUEST_PERMISSIONS".equals(type.getMethod("getAction").invoke(args[3]))) {
                String extra = "android.content.pm.extra.REQUEST_PERMISSIONS_NAMES";
                String[] requested = (String[])type.getMethod("getStringArrayExtra",String.class)
                    .invoke(args[3],extra);
                if (requested == null || requested.length == 0 || requested.length > 32)
                    throw new IllegalArgumentException("Invalid permissions");
                int[] results = new int[requested.length];
                java.util.Arrays.fill(results,-1); // PERMISSION_DENIED
                Object reply = type.getConstructor().newInstance();
                type.getMethod("putExtra",String.class,String[].class).invoke(reply,extra,requested);
                type.getMethod("putExtra",String.class,int[].class)
                    .invoke(reply,"android.content.pm.extra.REQUEST_PERMISSIONS_RESULTS",results);
                permissionRequestCode = (Integer)args[7];
                permissionReply = reply;
                return 0;
            }
            if (component == null || !APP_ID.equals(args[1]) || args[5] != taskToken ||
                    !APP_ID.equals(name.getMethod("getPackageName").invoke(component)) ||
                    !SECONDARY.equals(name.getMethod("getClassName").invoke(component)) ||
                    !LAUNCHER.equals(mainActivity.getClass().getField("name").get(mainActivity)) ||
                    nextIntent != null || (Integer)args[7] != -1) {
                throw new SecurityException("Unsupported activity destination");
            }
            nextIntent = type.getConstructor(type).newInstance(args[3]);
            return 0; // START_SUCCESS, dispatched after the current lifecycle callback.
        }
        if (TWO_FAS && descriptor.equals("android.app.IActivityClientController") && op.equals("finishActivity")
                && args[0] == taskToken && nextIntent != null) {
            finishing = true;
            return true;
        }
        if (descriptor.equals("android.app.IActivityTaskManager") && op.equals("getActivityClientController")) {
            if (controller == null) {
                String type = "android.app.IActivityClientController";
                Object target = endpoint(type);
                controller = target.getClass().getMethod("queryLocalInterface", String.class).invoke(target, type);
            }
            return controller;
        }
        if ((TWO_FAS || GAME) && descriptor.equals("android.app.IActivityClientController") && args.length > 0 && args[0] == taskToken) {
            if (op.equals("getRequestedOrientation")) return orientation;
            if (op.equals("setRequestedOrientation")) {
                int requested = (Integer)args[1];
                if (requested < -1 || requested > 14) throw new IllegalArgumentException("Invalid orientation");
                orientation = requested;
                return null;
            }
        }
        if (descriptor.equals("android.app.IActivityClientController") && op.equals("getActivityOptions")
                && args[0] == taskToken) return null;
        if (descriptor.equals("android.app.IActivityClientController") && op.equals("setTaskDescription")) {
            if (taskToken == null || args[0] != taskToken || args[1] == null) throw new SecurityException();
            taskDescription = args[1];
            return null;
        }
        if (descriptor.equals("android.content.IContentService")) {
            // The profile's settings provider is read-only. Track subscriptions
            // and release them at lifecycle end, without publishing any changes.
            synchronized (settingsObservers) {
                if (op.equals("registerContentObserver") && args[2] != null &&
                        (Integer)args[3] == 0 && args[0].toString().startsWith("content://settings/")) {
                    List<String> list = settingsObservers.get(args[2]);
                    if (list == null) {
                        if (settingsObservers.size() >= 32) throw new IllegalStateException("Observer limit");
                        list = new java.util.ArrayList<>();
                        settingsObservers.put(args[2], list);
                    }
                    if (list.size() >= 16) throw new IllegalStateException("Subscription limit");
                    list.add(args[0].toString());
                    return null;
                }
                if (op.equals("unregisterContentObserver")) {
                    settingsObservers.remove(args[0]);
                    return null;
                }
            }
        }
        if (descriptor.equals("com.android.internal.view.IInputMethodManager")) {
            if (op.equals("addClient") && args[0] != null && (Integer)args[2] == 0) {
                if (inputClient != null) throw new IllegalStateException("Duplicate input client");
                inputClient = args[0];
                inputConnection = args[1];
                return null;
            }
            if (op.equals("getInputMethodList") || op.equals("getEnabledInputMethodList"))
                return java.util.Collections.emptyList();
            if (op.equals("getImeTrackerService")) return null; // No IME telemetry service.
            if (op.equals("isImeTraceEnabled")) return false;
            if (op.equals("getCurrentInputMethodInfoAsUser")) return null;
            if (op.equals("isStylusHandwritingAvailableAsUser") || op.equals("showSoftInput")
                    || op.equals("hideSoftInput")) return false;
            if (op.equals("startInputOrWindowGainedFocus") && args[1] == inputClient)
                return Class.forName("com.android.internal.inputmethod.InputBindResult")
                        .getField("NO_IME").get(null);
        }
        if (descriptor.equals("android.net.IConnectivityManager")) {
            if (op.equals("requestNetwork") && APP_ID.equals(args[8])) {
                Class<?> type = Class.forName("android.net.NetworkRequest$Type");
                Object kind = type.getField("TRACK_DEFAULT").get(null);
                Class<?> caps = Class.forName("android.net.NetworkCapabilities");
                if ((Integer)args[2] == ((Enum<?>)kind).ordinal() && args[1] == null &&
                        (Integer)args[4] == 0 && networkCallbacks.size() < 32) {
                    Object request = Class.forName("android.net.NetworkRequest")
                        .getConstructor(caps, int.class, int.class, type)
                        .newInstance(caps.getConstructor().newInstance(), args[6], networkId.incrementAndGet(), kind);
                    networkCallbacks.put(request, args[3]);
                    return request;
                }
            }
            if (op.equals("releaseNetworkRequest") && networkCallbacks.remove(args[0]) != null) return null;
            // The sandbox has no network namespace or default route.
            if (op.equals("getActiveNetwork") || op.equals("getActiveNetworkInfo")
                    || op.equals("getNetworkCapabilities") || op.equals("getLinkProperties")) return null;
            if (op.equals("getAllNetworks")) {
                return java.lang.reflect.Array.newInstance(Class.forName("android.net.Network"), 0);
            }
        }
        if (descriptor.equals("android.app.job.IJobScheduler")) {
            // Foreground-only runtime. No deferred work survives the activity.
            if (op.equals("schedule") || op.equals("enqueue")) return 0; // RESULT_FAILURE
            if (op.equals("getAllPendingJobs")) return java.util.Collections.emptyMap();
            if (op.equals("getAllPendingJobsInNamespace")) {
                return Class.forName("android.content.pm.ParceledListSlice")
                    .getMethod("emptyList").invoke(null);
            }
            if (op.equals("getPendingJob") || op.equals("cancel") || op.equals("cancelAll")
                    || op.equals("cancelAllInNamespace")) return null;
            if (op.equals("canRunUserInitiatedJobs")) return false;
        }
        if (descriptor.equals("android.content.pm.IPackageManager")) {
            if (TWO_FAS && op.equals("getPermissionControllerPackageName")) return PERMISSIONS;
            if (TWO_FAS && op.equals("queryProperty")
                    && "android.window.PROPERTY_COMPAT_ALLOW_SANDBOXING_VIEW_BOUNDS_APIS".equals(args[0]))
                return Class.forName("android.content.pm.ParceledListSlice")
                    .getMethod("emptyList").invoke(null);
            if (TWO_FAS && (op.equals("getComponentEnabledSetting") || op.equals("setComponentEnabledSetting"))) {
                Object component = args[0];
                Class<?> c = component.getClass();
                String cls = (String)c.getMethod("getClassName").invoke(component);
                if (!APP_ID.equals(c.getMethod("getPackageName").invoke(component)) ||
                        !(cls.equals("androidx.work.impl.background.systemjob.SystemJobService") ||
                        cls.equals("androidx.work.impl.background.systemalarm.RescheduleReceiver"))) {
                    throw new IllegalArgumentException("Unknown component");
                }
                if (op.equals("getComponentEnabledSetting")) return componentStates.getOrDefault(cls, 0);
                int state = (Integer)args[1];
                if (state < 0 || state > 2) throw new IllegalArgumentException("Bad component state");
                componentStates.put(cls, state);
                return null;
            }
            if (op.equals("hasSystemFeature")) {
                Integer version = features.get(args[0]);
                return version != null && version >= (Integer) args[1];
            }
            if (TWO_FAS && op.equals("getProviderInfo")) {
                Object component = args[0];
                Class<?> c = component.getClass();
                if (!APP_ID.equals(c.getMethod("getPackageName").invoke(component))) return null;
                return providers.get(c.getMethod("getClassName").invoke(component));
            }
            if (op.equals("getServiceInfo")) return serviceInfo(args[0]);
            if (op.equals("getActivityInfo")) {
                Object component = args[0];
                Class<?> c = component.getClass();
                if (!APP_ID.equals(c.getMethod("getPackageName").invoke(component)) ||
                        !mainActivity.getClass().getField("name").get(mainActivity).equals(c.getMethod("getClassName").invoke(component))) return null;
                return mainActivity;
            }
            if ((GAME || TWO_FAS) && op.equals("getInstallerPackageName") && APP_ID.equals(args[0])) {
                return null; // No Android installer-of-record for a directly staged release.
            }
            if ((GAME || TWO_FAS) && op.equals("getPackageInfo")) {
                if (!APP_ID.equals(args[0]) || (Integer)args[2] != 0) return null;
                Class<?> pi = Class.forName("android.content.pm.PackageInfo");
                Object info = pi.getConstructor().newInstance();
                pi.getField("packageName").set(info, APP_ID);
                pi.getField("applicationInfo").set(info, appInfo);
                String version = TWO_FAS ? "6.1.0" : FEUDAL ? "1.5.5" : SHATTERED ? "4.0.3" : "5.0.6";
                long code = TWO_FAS ? 5000041L : FEUDAL ? 20L : SHATTERED ? 931L : 1291L;
                pi.getField("versionName").set(info, version);
                pi.getMethod("setLongVersionCode", long.class).invoke(info, code);
                return info;
            }
            if (op.equals("getApplicationInfo")) {
                return APP_ID.equals(args[0]) ? appInfo : null;
            }
        }
        if (descriptor.equals("android.app.IActivityManager") && op.equals("getContentProvider")) {
            if (!"settings".equals(args[2]) || (Integer) args[3] != 0) return null;
            if (settingsHolder == null) settingsHolder = settingsProvider();
            return settingsHolder;
        }
        if (descriptor.equals("android.content.IContentProvider") && op.equals("call") &&
                "settings".equals(args[1]) && "LIST_config".equals(args[2])) {
            // No DeviceConfig overrides in the private SDK profile.
            Class<?> bundle = Class.forName("android.os.Bundle");
            Object result = bundle.getConstructor().newInstance();
            bundle.getMethod("putSerializable", String.class, java.io.Serializable.class)
                    .invoke(result, "value", new java.util.HashMap<String, String>());
            return result;
        }
        if (descriptor.equals("android.content.IContentProvider") && op.equals("call") &&
                "settings".equals(args[1]) && ("GET_global".equals(args[2]) ||
                        "GET_secure".equals(args[2]) || "GET_system".equals(args[2]))) {
            // The software display has no ViewRootImpl drawing clock.
            // Use Android's reduced-motion preference for layout animations.
            if ("GET_global".equals(args[2]) &&
                    ("animator_duration_scale".equals(args[3]) ||
                     "transition_animation_scale".equals(args[3]))) {
                Class<?> bundle = Class.forName("android.os.Bundle");
                Object result = bundle.getConstructor().newInstance();
                bundle.getMethod("putString", String.class, String.class).invoke(result, "value", "0");
                return result;
            }
            // No other overrides in the fresh local profile. Settings uses the
            // default supplied by the framework for an absent value.
            return Class.forName("android.os.Bundle").getConstructor().newInstance();
        }
        if (op.equals("equals")) return proxy == args[0];
        if (op.equals("hashCode")) return System.identityHashCode(proxy);
        if (op.equals("toString")) return descriptor;
        if (!descriptor.equals("android.os.IServiceManager")) {
            throw new UnsupportedOperationException(op);
        }
        if (op.equals("getService") || op.equals("checkService")) {
            return services.get((String) args[0]);
        }
        if (op.equals("addService")) {
            String name = (String) args[0];
            if (name == null || name.isEmpty() || args[1] == null) {
                throw new IllegalArgumentException("Invalid local service");
            }
            if ((Boolean) args[2]) throw new UnsupportedOperationException("Isolated services");
            if (services.size() >= 32 || services.containsKey(name)) {
                throw new IllegalStateException("Local service unavailable");
            }
            services.put(name, args[1]);
            return null;
        }
        throw new UnsupportedOperationException(op);
    }
}
