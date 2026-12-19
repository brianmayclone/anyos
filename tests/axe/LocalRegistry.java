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
    private final Map<String, Object> services = new LinkedHashMap<>();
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
    private static volatile Object appInfo;
    public static void registerApplication(Object app) {
        appInfo = app;
    }

    private Object serviceInfo(Object component) throws Exception {
        Class<?> c = component.getClass();
        String pkg = (String)c.getMethod("getPackageName").invoke(component);
        String name = (String)c.getMethod("getClassName").invoke(component);
        if (!"com.beemdevelopment.aegis".equals(pkg)) return null;
        boolean tile = name.equals(pkg+".services.LaunchAppTileService") ||
                name.equals(pkg+".services.LaunchScannerTileService");
        boolean camera = name.equals("androidx.camera.core.impl.MetadataHolderService");
        boolean room = name.equals("androidx.room.MultiInstanceInvalidationService");
        if (!tile && !camera && !room) return null;
        Class<?> type = Class.forName("android.content.pm.ServiceInfo");
        Object info = type.getConstructor().newInstance();
        type.getField("name").set(info, name);
        type.getField("packageName").set(info, pkg);
        type.getField("applicationInfo").set(info, appInfo);
        type.getField("enabled").setBoolean(info, !camera);
        type.getField("exported").setBoolean(info, tile);
        type.getField("directBootAware").setBoolean(info, room);
        if (tile) type.getField("permission").set(info, "android.permission.BIND_QUICK_SETTINGS_TILE");
        return info;
    }

    private Object controller;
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
    // Android 14's software timer submits an empty VsyncEventData, which
    // FrameData rejects. Drive the pending callbacks from the host refresh
    // instead, with one timeline and a monotonic presentation deadline.
    private static void vsync() throws Exception {
        Class<?> choreographer = Class.forName("android.view.Choreographer");
        Object owner = choreographer.getMethod("getInstance").invoke(null);
        java.lang.reflect.Field field = choreographer.getDeclaredField("mHandler");
        field.setAccessible(true);
        Object handler = field.get(owner);
        Class<?> api = Class.forName("android.os.Handler");
        if (!(Boolean) api.getMethod("hasMessages", int.class).invoke(handler, 0)) return;
        api.getMethod("removeMessages", int.class).invoke(handler, 0);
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
        vsync();
        drained = false;
        if (!(Boolean) post.invoke(frameHandler, activity)) {
            throw new IllegalStateException("Android main Looper stopped");
        }
        for (int i = 0; i < 128 && !drained; i++) {
            if (!(Boolean) loopOnce.invoke(null, mainLooper, identity, -1)) {
                throw new IllegalStateException("Android message queue stopped");
            }
        }
        if (!drained) throw new IllegalStateException("Android main queue limit");
    }
    public static boolean dispatch(Object activity, int kind, int x, int y) throws Exception {
        Class<?> type = Class.forName("android.app.Activity");
        if (kind == 2 || kind == 3) {
            type.getMethod("onWindowFocusChanged", boolean.class).invoke(activity, kind == 2);
            return true;
        }
        if (kind != 4 && kind != 5) throw new IllegalArgumentException("Invalid window event");
        Class<?> motion = Class.forName("android.view.MotionEvent");
        long now = (Long) Class.forName("android.os.SystemClock").getMethod("uptimeMillis").invoke(null);
        if (kind == 4) touchStart = now;
        Object event = motion.getMethod("obtain", long.class, long.class, int.class,
                float.class, float.class, int.class).invoke(null, touchStart, now,
                        kind - 4, (float) x, (float) y, 0);
        try {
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
        bitmap.getMethod("eraseColor", int.class).invoke(frameImage, 0);
        Class.forName("android.view.View").getMethod("draw", canvas).invoke(decor, frameCanvas);
        frameBuffer.clear();
        bitmap.getMethod("copyPixelsToBuffer", java.nio.Buffer.class).invoke(frameImage, frameBuffer);
        return frameBuffer;
    }
    // Detached views have no AttachInfo drawing time. Suppress layout
    // animations on this CPU-only profile so that they cannot remain at t=0.
    private static void reduceMotion(Object node) throws Exception {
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
        Class<?> spec = Class.forName("android.view.View$MeasureSpec");
        Method exact = spec.getMethod("makeMeasureSpec", int.class, int.class);
        int mode = spec.getField("EXACTLY").getInt(null);
        view.getMethod("measure", int.class, int.class)
                .invoke(decor, exact.invoke(null, WIDTH, mode), exact.invoke(null, HEIGHT, mode));
        view.getMethod("layout", int.class, int.class, int.class, int.class)
                .invoke(decor, 0, 0, WIDTH, HEIGHT);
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
    // Android resources are binary XML entries in the two pinned read-only APKs.
    public static byte[] readXml(int cookie, String path) throws java.io.IOException {
        if ((cookie != 1 && cookie != 2) || !path.startsWith("res/") || !path.endsWith(".xml")
                || path.contains("..")) throw new java.io.IOException("Not an XML asset");
        String apk = cookie == 1 ? "/system/framework/framework-res.apk"
                : "org.anyos.axe.fdroid.aegis".equals(System.getenv("AXE_PACKAGE"))
                ? "/system/app/AXEStore/AXEStore.apk" : "/system/app/Aegis/Aegis.apk";
        try (java.util.zip.ZipFile zip = new java.util.zip.ZipFile(apk)) {
            java.util.zip.ZipEntry entry = zip.getEntry(path);
            if (entry == null || entry.getSize() < 8 || entry.getSize() > 262144) {
                throw new java.io.IOException("Invalid XML asset");
            }
            byte[] data = new byte[(int) entry.getSize()];
            try (java.io.DataInputStream in = new java.io.DataInputStream(zip.getInputStream(entry))) {
                in.readFully(data);
                if (in.read() != -1) throw new java.io.IOException("Extra XML data");
            }
            return data;
        }
    }
    public static int taskColor() throws Exception {
        Object detail = taskDescription;
        if (detail == null) throw new IllegalStateException();
        return (Integer) detail.getClass().getMethod("getPrimaryColor").invoke(detail);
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
        if (!"com.beemdevelopment.aegis".equals(args[0]) || args[1] == null ||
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
    @Override public synchronized Object invoke(Object proxy, Method method, Object[] args)
            throws Exception {
        String op = method.getName();
        if (op.equals("asBinder")) return binder;
        if (descriptor.equals("android.app.INotificationManager") && op.equals("enqueueTextToast")) {
            enqueueToast(args);
            return null;
        }
        if (descriptor.equals("android.app.IActivityManager") && op.equals("checkPermission")) {
            // No Android permissions are granted to the synthetic test app.
            // Avoid Android's early-boot grant for root/system numeric UIDs.
            return -1;
        }
        if (descriptor.equals("android.os.IUserManager") &&
                (op.equals("isUserUnlockingOrUnlocked") || op.equals("isUserUnlocked"))) {
            // The test process owns one volatile profile. It is only available
            // after the vault roundtrip in that same private RAM volume.
            File entry = new File("/data/user/0/com.beemdevelopment.aegis/files/axe-session");
            return (Integer) args[0] == 0 && entry.isFile() && entry.canRead();
        }
        if (descriptor.equals("android.app.IActivityManager")) {
            if (op.equals("registerReceiverWithFeature")) {
                if (!"com.beemdevelopment.aegis".equals(args[1]) || args[4] == null ||
                        args[5] == null || ((Integer) args[8] & 4) == 0) {
                    throw new UnsupportedOperationException("Expected private Aegis receiver");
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
            if (!"com.beemdevelopment.aegis".equals(args[0]) || (Integer) args[2] != 0) {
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
        if (descriptor.equals("android.app.IActivityTaskManager") && op.equals("getActivityClientController")) {
            if (controller == null) {
                String type = "android.app.IActivityClientController";
                Object target = endpoint(type);
                controller = target.getClass().getMethod("queryLocalInterface", String.class).invoke(target, type);
            }
            return controller;
        }
        if (descriptor.equals("android.app.IActivityClientController") && op.equals("setTaskDescription")) {
            if (taskToken == null || args[0] != taskToken || args[1] == null) throw new SecurityException();
            taskDescription = args[1];
            return null;
        }
        if (descriptor.equals("android.content.pm.IPackageManager")) {
            if (op.equals("hasSystemFeature")) {
                Integer version = features.get(args[0]);
                return version != null && version >= (Integer) args[1];
            }
            if (op.equals("getServiceInfo")) return serviceInfo(args[0]);
            if (op.equals("getActivityInfo")) {
                Object component = args[0];
                Class<?> c = component.getClass();
                if (!"com.beemdevelopment.aegis".equals(c.getMethod("getPackageName").invoke(component)) ||
                        !"com.beemdevelopment.aegis.ui.MainActivity".equals(c.getMethod("getClassName").invoke(component))) return null;
                return mainActivity;
            }
            if (op.equals("getApplicationInfo")) {
                return "com.beemdevelopment.aegis".equals(args[0]) ? appInfo : null;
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
            if (services.size() >= 16 || services.containsKey(name)) {
                throw new IllegalStateException("Local service unavailable");
            }
            services.put(name, args[1]);
            return null;
        }
        throw new UnsupportedOperationException(op);
    }
}
