package org.anyos.axe;

import android.os.Binder;
import android.os.IBinder;
import android.os.IInterface;
import android.os.Parcel;
import android.os.Parcelable;
import android.util.Log;
import java.lang.reflect.Field;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.ParameterizedType;
import java.lang.reflect.Type;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/**
 * Answers packed calls of system services. Apps mostly call these as plain
 * methods, but some wrap the Binder object and send the messages themselves.
 * The layout follows what the AIDL compiler generates.
 */
final class Wire {
    /** The methods of each interface by transaction code. */
    private static final Map<Class<?>, Map<Integer, Method>> codes = new ConcurrentHashMap<>();
    private static final int HEADER = 'S' << 24 | 'Y' << 16 | 'S' << 8 | 'T';

    /** False if this is no call that a service of this process can answer. */
    static boolean answer(IBinder service, int code, Parcel data, Parcel reply) {
        // Other processes, such as those of web pages, are kept from the services.
        if (Binder.getCallingPid() != android.os.Process.myPid()) return false;
        if (code < IBinder.FIRST_CALL_TRANSACTION || code > IBinder.LAST_CALL_TRANSACTION) return false;
        int start = data.dataPosition();
        data.readInt();
        data.readInt();
        String name = data.readInt() == HEADER ? data.readString() : null;
        IInterface target = name == null ? null : service.queryLocalInterface(name);
        Method m = target == null ? null : method(target.getClass().getInterfaces()[0], code);
        if (m == null) {
            data.setDataPosition(start);
            return false;
        }
        try {
            Class<?>[] types = m.getParameterTypes();
            Type[] generic = m.getGenericParameterTypes();
            Object[] args = new Object[types.length];
            for (int i = 0; i < args.length; i++) args[i] = read(data, types[i], generic[i]);
            // Parameters that only return something are not told apart here.
            if (data.dataAvail() > 0) throw new UnsupportedOperationException("unexpected arguments");
            Object result = m.invoke(target, args);
            if (reply != null) {
                int at = reply.dataPosition();
                reply.writeNoException();
                try {
                    write(reply, m.getReturnType(), result);
                } catch (RuntimeException e) {
                    reply.setDataSize(at);
                    reply.setDataPosition(at);
                    throw e;
                }
            }
        } catch (InvocationTargetException e) {
            fail(reply, e.getCause());
        } catch (ReflectiveOperationException | RuntimeException e) {
            Log.w(Services.TAG, "AXE_WIRE " + name + "." + m.getName(), e);
            fail(reply, new UnsupportedOperationException(m.getName()));
        }
        return true;
    }

    private static void fail(Parcel reply, Throwable e) {
        if (reply == null) return;
        if (e instanceof Error) throw (Error) e;
        try {
            reply.writeException((Exception) e);
        } catch (RuntimeException other) {
            // Exceptions of an unknown kind do not fit into a message.
            reply.writeException(new IllegalStateException(e.toString()));
        }
    }

    private static Method method(Class<?> type, int code) {
        return codes.computeIfAbsent(type, t -> {
            Map<String, Method> names = new HashMap<>();
            for (Method m : t.getMethods()) names.put(m.getName(), m);
            Map<Integer, Method> found = new HashMap<>();
            try {
                for (Field f : Class.forName(t.getName() + "$Stub", false, t.getClassLoader()).getDeclaredFields()) {
                    if (f.getType() != int.class || !f.getName().startsWith("TRANSACTION_")) continue;
                    f.setAccessible(true);
                    Method m = names.get(f.getName().substring(12));
                    if (m != null) found.put(f.getInt(null), m);
                }
            } catch (ReflectiveOperationException e) {
                Log.w(Services.TAG, e);
            }
            return found;
        }).get(code);
    }

    private static Parcelable.Creator<?> creator(Class<?> type) throws ReflectiveOperationException {
        if (type == CharSequence.class) return android.text.TextUtils.CHAR_SEQUENCE_CREATOR;
        return (Parcelable.Creator<?>) type.getField("CREATOR").get(null);
    }

    private static Object read(Parcel p, Class<?> t, Type generic) throws ReflectiveOperationException {
        if (t == int.class) return p.readInt();
        if (t == long.class) return p.readLong();
        if (t == boolean.class) return p.readInt() != 0;
        if (t == float.class) return p.readFloat();
        if (t == double.class) return p.readDouble();
        if (t == byte.class) return p.readByte();
        if (t == char.class) return (char) p.readInt();
        if (t == String.class) return p.readString();
        if (t == IBinder.class) return p.readStrongBinder();
        if (IInterface.class.isAssignableFrom(t)) return Class.forName(t.getName() + "$Stub", true, t.getClassLoader())
                .getMethod("asInterface", IBinder.class).invoke(null, p.readStrongBinder());
        if (t.isArray()) {
            Class<?> c = t.getComponentType();
            if (c == int.class) return p.createIntArray();
            if (c == long.class) return p.createLongArray();
            if (c == boolean.class) return p.createBooleanArray();
            if (c == float.class) return p.createFloatArray();
            if (c == double.class) return p.createDoubleArray();
            if (c == byte.class) return p.createByteArray();
            if (c == char.class) return p.createCharArray();
            if (c == String.class) return p.createStringArray();
            if (c == IBinder.class) return p.createBinderArray();
            return p.createTypedArray(creator(c));
        }
        if (t == List.class) {
            Class<?> c = generic instanceof ParameterizedType
                    && ((ParameterizedType) generic).getActualTypeArguments()[0] instanceof Class
                    ? (Class<?>) ((ParameterizedType) generic).getActualTypeArguments()[0] : null;
            if (c == String.class) return p.createStringArrayList();
            if (c == IBinder.class) return p.createBinderArrayList();
            if (c != null && Parcelable.class.isAssignableFrom(c)) return p.createTypedArrayList(creator(c));
            return p.readArrayList(Services.class.getClassLoader());
        }
        if (t == Map.class) return p.readHashMap(Services.class.getClassLoader());
        return p.readTypedObject(creator(t));
    }

    @SuppressWarnings("unchecked")
    private static void write(Parcel p, Class<?> t, Object v) {
        if (t == void.class) return;
        if (t == int.class) p.writeInt((Integer) v);
        else if (t == long.class) p.writeLong((Long) v);
        else if (t == boolean.class) p.writeInt((Boolean) v ? 1 : 0);
        else if (t == float.class) p.writeFloat((Float) v);
        else if (t == double.class) p.writeDouble((Double) v);
        else if (t == byte.class) p.writeByte((Byte) v);
        else if (t == char.class) p.writeInt((Character) v);
        else if (t == String.class) p.writeString((String) v);
        else if (t == IBinder.class) p.writeStrongBinder((IBinder) v);
        else if (IInterface.class.isAssignableFrom(t)) p.writeStrongInterface((IInterface) v);
        else if (t == CharSequence.class) {
            p.writeInt(v == null ? 0 : 1);
            if (v != null) android.text.TextUtils.writeToParcel((CharSequence) v, p, Parcelable.PARCELABLE_WRITE_RETURN_VALUE);
        } else if (t.isArray()) array(p, t.getComponentType(), v);
        else if (t == List.class) {
            List<?> list = (List<?>) v;
            Object first = list == null || list.isEmpty() ? null : list.get(0);
            if (first instanceof String) p.writeStringList((List<String>) list);
            else if (first instanceof IBinder) p.writeBinderList((List<IBinder>) list);
            else if (first instanceof Parcelable) p.writeTypedList((List<Parcelable>) list, Parcelable.PARCELABLE_WRITE_RETURN_VALUE);
            else p.writeList(list);
        } else if (t == Map.class) p.writeMap((Map<?, ?>) v);
        else p.writeTypedObject((Parcelable) v, Parcelable.PARCELABLE_WRITE_RETURN_VALUE);
    }

    private static void array(Parcel p, Class<?> c, Object v) {
        if (c == int.class) p.writeIntArray((int[]) v);
        else if (c == long.class) p.writeLongArray((long[]) v);
        else if (c == boolean.class) p.writeBooleanArray((boolean[]) v);
        else if (c == float.class) p.writeFloatArray((float[]) v);
        else if (c == double.class) p.writeDoubleArray((double[]) v);
        else if (c == byte.class) p.writeByteArray((byte[]) v);
        else if (c == char.class) p.writeCharArray((char[]) v);
        else if (c == String.class) p.writeStringArray((String[]) v);
        else if (c == IBinder.class) p.writeBinderArray((IBinder[]) v);
        else p.writeTypedArray((Parcelable[]) v, Parcelable.PARCELABLE_WRITE_RETURN_VALUE);
    }

    private Wire() {}
}
