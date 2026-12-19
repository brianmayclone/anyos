package org.anyos.axe;

import java.io.File;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.List;

/** Binder services private to the synthetic test process. */
public final class LocalRegistry implements InvocationHandler {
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
        String apk = cookie == 1 ? "/system/framework/framework-res.apk" : "/system/app/Aegis/Aegis.apk";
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

    @Override public synchronized Object invoke(Object proxy, Method method, Object[] args)
            throws Exception {
        String op = method.getName();
        if (op.equals("asBinder")) return binder;
        if (descriptor.equals("android.app.IActivityManager") && op.equals("checkPermission")) {
            // No Android permissions are granted to the synthetic test app.
            // Avoid Android's early-boot grant for root/system numeric UIDs.
            return -1;
        }
        if (descriptor.equals("android.os.IUserManager") &&
                (op.equals("isUserUnlockingOrUnlocked") || op.equals("isUserUnlocked"))) {
            // The test process owns one volatile profile. It is only available
            // after the vault roundtrip in that same private RAM volume.
            File entry = new File("/data/user/0/com.beemdevelopment.aegis/files/axe-synthetic");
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
                "settings".equals(args[1]) && ("GET_global".equals(args[2]) ||
                        "GET_secure".equals(args[2]) || "GET_system".equals(args[2]))) {
            // No overrides in the fresh local profile. Settings uses the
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
