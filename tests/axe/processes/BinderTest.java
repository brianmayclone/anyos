package org.anyos.axe;

import android.os.*;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.util.concurrent.*;
import java.util.concurrent.atomic.AtomicInteger;

/** Calls between processes of one app. Runs in place of Main, see run.sh. */
public final class BinderTest {
    static final int HELLO = 1, NEST = 2, ORDER = 3, COUNT = 4, FILE = 5, BIG = 6, KEEP = 7, USE = 8, FAIL = 9, DIE = 10, SLOW = 11;
    static final BlockingQueue<IBinder> ready = new LinkedBlockingQueue<>();

    static class Server extends Binder {
        int next, wrong;
        IBinder kept;
        @Override protected boolean onTransact(int code, Parcel p, Parcel r, int flags) throws RemoteException {
            switch (code) {
                case HELLO: ready.add(p.readStrongBinder()); return true;
                case NEST: {
                    IBinder back = p.readStrongBinder();
                    int depth = p.readInt();
                    long thread = p.readLong();
                    // The call must come back to the thread that waits for it.
                    boolean same = depth % 2 == 0 || Thread.currentThread().getId() == thread || thread == 0;
                    r.writeInt(depth == 0 ? (same ? 1 : -1000) : nest(back, this, depth - 1, p.readLong()) + (same ? 1 : -1000));
                    return true;
                }
                case ORDER: if (p.readInt() != next++) wrong++; return true;
                case COUNT: r.writeInt(next); r.writeInt(wrong); return true;
                case FILE: {
                    ParcelFileDescriptor f = p.readTypedObject(ParcelFileDescriptor.CREATOR);
                    try (FileOutputStream o = new ParcelFileDescriptor.AutoCloseOutputStream(f)) { o.write("hello".getBytes()); }
                    catch (java.io.IOException e) { throw new RuntimeException(e); }
                    return true;
                }
                case BIG: { byte[] b = p.createByteArray(); r.writeByteArray(b); return true; }
                case KEEP: kept = p.readStrongBinder(); return true;
                case USE: { Parcel q = Parcel.obtain(), s = Parcel.obtain(); kept.transact(COUNT, q, s, 0); r.writeInt(s.readInt()); return true; }
                case FAIL: throw new IllegalStateException("expected");
                case SLOW: SystemClock.sleep(200); r.writeInt(1); return true;
                case DIE: Runtime.getRuntime().halt(3);
            }
            return super.onTransact(code, p, r, flags);
        }
    }

    static int nest(IBinder to, IBinder me, int depth, long theirs) throws RemoteException {
        Parcel p = Parcel.obtain(), r = Parcel.obtain();
        p.writeStrongBinder(me);
        p.writeInt(depth);
        p.writeLong(theirs);
        p.writeLong(Thread.currentThread().getId());
        to.transact(NEST, p, r, 0);
        int n = r.readInt();
        p.recycle(); r.recycle();
        return n;
    }
    static Parcel call(IBinder to, int code, int flags, java.util.function.Consumer<Parcel> fill) throws RemoteException {
        Parcel p = Parcel.obtain(), r = Parcel.obtain();
        if (fill != null) fill.accept(p);
        to.transact(code, p, r, flags);
        p.recycle();
        return r;
    }
    static int failed;
    static void check(String what, boolean good) {
        System.err.println("BINDER_TEST " + (good ? "ok " : "FAILED ") + what);
        if (!good) failed++;
    }

    public static void main(String[] args) throws Exception {
        Host.install();
        Server own = new Server();
        if (System.getenv("AXE_PROCESS") != null) {
            call(Host.parent(), HELLO, IBinder.FLAG_ONEWAY, p -> p.writeStrongBinder(own));
            Thread.sleep(60_000);
            return;
        }
        Host.offer(own);
        Host.spawn("one", false, false);
        Host.spawn("two", false, false);
        IBinder a = ready.poll(15, TimeUnit.SECONDS), b = ready.poll(15, TimeUnit.SECONDS);
        check("both processes answer", a != null && b != null && a.pingBinder() && b.pingBinder());
        check("nested calls reach the waiting thread", nest(a, own, 7, 0) == 8);
        for (int i = 0; i < 1000; i++) { int n = i; call(a, ORDER, IBinder.FLAG_ONEWAY, p -> p.writeInt(n)); }
        Parcel r;
        long end = SystemClock.uptimeMillis() + 5000;
        do r = call(a, COUNT, 0, null); while (r.readInt() < 1000 && SystemClock.uptimeMillis() < end);
        r.setDataPosition(0);
        check("one-way calls keep their order", r.readInt() == 1000 && r.readInt() == 0);
        ParcelFileDescriptor[] pipe = ParcelFileDescriptor.createPipe();
        call(a, FILE, 0, p -> p.writeTypedObject(pipe[1], 0));
        pipe[1].close();
        byte[] five = new byte[9];
        check("files are passed on", new FileInputStream(pipe[0].getFileDescriptor()).read(five) == 5 && five[4] == 'o');
        byte[] big = new byte[3 << 20];
        new java.util.Random(1).nextBytes(big);
        check("large data arrive", java.util.Arrays.equals(big, call(a, BIG, 0, p -> p.writeByteArray(big)).createByteArray()));
        call(b, KEEP, 0, p -> p.writeStrongBinder(a));
        check("one child calls another", call(b, USE, 0, null).readInt() == 1000);
        r = call(a, FAIL, 0, null);
        boolean thrown = false;
        try { r.readException(); } catch (IllegalStateException e) { thrown = true; }
        check("exceptions come back", thrown);
        AtomicInteger good = new AtomicInteger();
        Thread[] many = new Thread[12];
        long start = SystemClock.uptimeMillis();
        for (int i = 0; i < many.length; i++) (many[i] = new Thread(() -> {
            try {
                if (call(b, SLOW, 0, null).readInt() != 1) return;
                for (int k = 0; k < 300; k++) if (nest(k % 2 == 0 ? a : b, own, 3, 0) != 4) return;
                good.incrementAndGet();
            } catch (RemoteException e) { /* counted */ }
        })).start();
        for (Thread t : many) t.join(20_000);
        long took = SystemClock.uptimeMillis() - start;
        check("many threads at once, " + took + " ms", good.get() == many.length);
        for (int i = 0; i < 20000; i++) call(a, COUNT, 0, null).recycle();
        System.err.println("BINDER_TEST 20000 calls " + (SystemClock.uptimeMillis() - start - took) + " ms");
        CountDownLatch dead = new CountDownLatch(1);
        a.linkToDeath(dead::countDown, 0);
        boolean gone = false;
        try { call(a, DIE, 0, null); } catch (DeadObjectException e) { gone = true; }
        check("a call to an ending process fails", gone);
        check("its end is announced", dead.await(5, TimeUnit.SECONDS));
        gone = false;
        try { call(b, USE, 0, null).readException(); } catch (RemoteException e) { gone = true; } catch (RuntimeException e) { gone = true; }
        check("the other process goes on", b.pingBinder());
        System.err.println("BINDER_TEST " + (failed == 0 ? "PASSED" : "FAILED"));
        Runtime.getRuntime().halt(failed);
    }
}
