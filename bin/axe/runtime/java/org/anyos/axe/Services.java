package org.anyos.axe;

import android.content.pm.ParceledListSlice;
import android.os.Binder;
import android.os.IBinder;
import android.os.IInterface;
import android.os.IServiceManager;
import android.os.ServiceManager;
import android.util.Log;
import java.lang.reflect.Constructor;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.util.Collections;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Map;
import java.util.Set;

/**
 * Local Android system services. Interfaces are answered by plain objects
 * whose methods match the AIDL name and argument count. Calls without an
 * implementation return a neutral value and are logged once.
 */
final class Services {
    static final String TAG = "AXE";
    private static final Map<String, Object> implementations = new HashMap<>();
    private static final Map<String, IBinder> binders = new HashMap<>();
    private static final Set<String> reported = Collections.synchronizedSet(new HashSet<>());
    /** Services an app must see as absent, as on a device without them. */
    private static final Set<String> absent = new HashSet<>(java.util.Arrays.asList(
            "nfc", "telecom", "phone", "isms", "iphonesubinfo", "simphonebook", "bluetooth_manager",
            "fingerprint", "face", "biometric", "auth", "vibrator", "content_capture", "translation",
            "autofill", "credential", "SurfaceFlinger", "gpu", "cacheinfo", "package_native",
            "android.security.identity", "media.camera", "consumer_ir", "contexthub", "pinner",
            "uwb", "companiondevice", "print", "midi", "serial", "lowpan", "euicc"));

    /** Before the app starts. */
    static void present(String name) { absent.remove(name); }

    static void add(String descriptor, Object implementation) {
        implementations.put(descriptor, implementation);
    }

    /** Interface instance for in-process calls. */
    static <T> T local(Class<T> type) {
        return type.cast(new LocalBinder(type.getName()).queryLocalInterface(type.getName()));
    }

    /** A separate object for one interface, such as a session. */
    static <T extends IInterface> T bind(Class<T> type, Object implementation) {
        return type.cast(new LocalBinder(type.getName(), implementation).queryLocalInterface(type.getName()));
    }

    /** Implementations may take calls they have no method for. */
    interface Fallback { boolean call(Method m, Object[] args) throws Throwable; }

    /** Or pass them on to somebody who answers. */
    interface Forward { Object pass(Method m, Object[] args) throws Throwable; }

    static IBinder service(String name) {
        synchronized (binders) {
            IBinder b = binders.get(name);
            if (b == null && !absent.contains(name)) {
                b = new LocalBinder(name);
                binders.put(name, b);
            }
            return b;
        }
    }

    static final class LocalBinder extends Binder {
        private final String label;
        private final Map<String, IInterface> facets = new HashMap<>();
        private final Object own;
        LocalBinder(String label) { this(label, null); }
        LocalBinder(String label, Object own) { this.label = label; this.own = own; }

        @Override public synchronized IInterface queryLocalInterface(String descriptor) {
            IInterface facet = facets.get(descriptor);
            if (facet == null) {
                try {
                    Class<?> type = Class.forName(descriptor);
                    facet = (IInterface) Proxy.newProxyInstance(type.getClassLoader(),
                            new Class<?>[] {type}, new Endpoint(descriptor, own != null && descriptor.equals(label) ? own : implementations.get(descriptor), this));
                } catch (ClassNotFoundException e) {
                    return null;
                }
                facets.put(descriptor, facet);
            }
            return facet;
        }
        @Override protected boolean onTransact(int code, android.os.Parcel data, android.os.Parcel reply, int flags)
                throws android.os.RemoteException {
            return Wire.answer(this, code, data, reply) || super.onTransact(code, data, reply, flags);
        }
        @Override public String toString() { return "AXE service " + label; }
    }

    private static final class Endpoint implements InvocationHandler {
        private final String descriptor;
        private final Object target;
        private final IBinder binder;
        private final Map<Method, Method> methods = new java.util.concurrent.ConcurrentHashMap<>();
        private final Set<Method> missing = Collections.synchronizedSet(new HashSet<>());

        Endpoint(String descriptor, Object target, IBinder binder) {
            this.descriptor = descriptor;
            this.target = target;
            this.binder = binder;
        }

        private Method find(Method m) {
            if (target == null || missing.contains(m)) return null;
            Method found = methods.get(m);
            if (found == null) {
                for (Method c : target.getClass().getDeclaredMethods()) {
                    if (c.getName().equals(m.getName()) && c.getParameterCount() == m.getParameterCount()
                            && !c.isSynthetic()) {
                        c.setAccessible(true);
                        methods.put(m, c);
                        return c;
                    }
                }
                missing.add(m);
            }
            return found;
        }

        @Override public Object invoke(Object proxy, Method m, Object[] args) throws Throwable {
            String name = m.getName();
            int count = args == null ? 0 : args.length;
            if (count == 0 && name.equals("asBinder")) return binder;
            if (m.getDeclaringClass() == Object.class) {
                if (name.equals("equals")) return proxy == args[0];
                if (name.equals("hashCode")) return System.identityHashCode(proxy);
                return "AXE " + descriptor;
            }
            Method call = find(m);
            if (call == null) {
                if (target instanceof Forward) return ((Forward) target).pass(m, args);
                if (target instanceof Fallback && ((Fallback) target).call(m, args)) return neutral(m.getReturnType());
                String key = descriptor + "." + name;
                if (reported.add(key)) Log.i(TAG, "AXE_UNIMPLEMENTED " + key);
                // Registrations succeed: the event they wait for never happens.
                if (m.getReturnType() == boolean.class && name.matches("(un)?(register|add|remove|set|start|stop).*")) return true;
                return neutral(m.getReturnType());
            }
            try {
                return call.invoke(target, args);
            } catch (InvocationTargetException e) {
                Log.w(TAG, "AXE_ERROR " + descriptor + "." + name, e.getCause());
                throw e.getCause();
            }
        }
    }

    static Object neutral(Class<?> type) {
        if (type == void.class || !type.isPrimitive()) {
            if (type == ParceledListSlice.class) return ParceledListSlice.emptyList();
            if (type == java.util.List.class) return new java.util.ArrayList<>();
            if (type == Map.class) return new HashMap<>();
            if (type.isArray()) return java.lang.reflect.Array.newInstance(type.getComponentType(), 0);
            if (IInterface.class.isAssignableFrom(type) && type.isInterface())
                return new LocalBinder(type.getName()).queryLocalInterface(type.getName());
            if (type.getName().equals("com.android.internal.infra.AndroidFuture")) {
                com.android.internal.infra.AndroidFuture<Object> f = new com.android.internal.infra.AndroidFuture<>();
                f.complete(null);
                return f;
            }
            return null;
        }
        if (type == boolean.class) return false;
        if (type == long.class) return 0L;
        if (type == float.class) return 0f;
        if (type == double.class) return 0d;
        if (type == byte.class) return (byte) 0;
        if (type == char.class) return (char) 0;
        if (type == short.class) return (short) 0;
        return 0;
    }

    static final class Registry {
        IBinder getService(String name) { return service(name); }
        IBinder checkService(String name) { return service(name); }
        boolean isDeclared(String name) { return false; }
        void addService(String name, IBinder b, boolean isolated, int priority) {
            synchronized (binders) { binders.put(name, b); }
        }
        String[] listServices(int flags) { return binders.keySet().toArray(new String[0]); }
    }

    static void install() throws Exception {
        add("android.os.IServiceManager", new Registry());
        java.lang.reflect.Field f = ServiceManager.class.getDeclaredField("sServiceManager");
        f.setAccessible(true);
        f.set(null, local(IServiceManager.class));
    }

    private Services() {}
}
