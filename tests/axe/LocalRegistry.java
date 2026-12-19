package org.anyos.axe;

import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.util.LinkedHashMap;
import java.util.Map;

/** Private to one test process. No system-server services are synthesized. */
public final class LocalRegistry implements InvocationHandler {
    private final Map<String, Object> services = new LinkedHashMap<>();
    private final Object binder;

    private LocalRegistry(Object binder) {
        this.binder = binder;
    }

    public static Object create() throws Exception {
        Class<?> api = Class.forName("android.os.IServiceManager");
        Class<?> base = Class.forName("android.os.Binder");
        Object endpoint = base.getConstructor().newInstance();
        Object owner = Proxy.newProxyInstance(api.getClassLoader(), new Class<?>[]{api},
                new LocalRegistry(endpoint));
        base.getMethod("attachInterface", Class.forName("android.os.IInterface"), String.class)
                .invoke(endpoint, owner, api.getName());
        return endpoint;
    }

    @Override public synchronized Object invoke(Object proxy, Method method, Object[] args) {
        String op = method.getName();
        if (op.equals("asBinder")) return binder;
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
        if (op.equals("equals")) return proxy == args[0];
        if (op.equals("hashCode")) return System.identityHashCode(proxy);
        if (op.equals("toString")) return "AXE local service registry";
        throw new UnsupportedOperationException(op);
    }
}
