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
