package org.anyos.axe;

import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.util.LinkedHashMap;
import java.util.Map;

/** Binder services private to the synthetic test process. */
public final class LocalRegistry implements InvocationHandler {
    private final Map<String, Object> services = new LinkedHashMap<>();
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
            registry.services.put("activity", endpoint("android.app.IActivityManager"));
        }
        Object owner = Proxy.newProxyInstance(api.getClassLoader(), new Class<?>[]{api}, registry);
        base.getMethod("attachInterface", Class.forName("android.os.IInterface"), String.class)
                .invoke(endpoint, owner, api.getName());
        return endpoint;
    }

    @Override public synchronized Object invoke(Object proxy, Method method, Object[] args) {
        String op = method.getName();
        if (op.equals("asBinder")) return binder;
        if (descriptor.equals("android.app.IActivityManager") && op.equals("checkPermission")) {
            // No Android permissions are granted to the synthetic test app.
            // Avoid Android's early-boot grant for root/system numeric UIDs.
            return -1;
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
