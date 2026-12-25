package org.anyos.axe;

import android.os.*;
import java.util.concurrent.*;

/** Calls between two containers, each with a further process. AXE_PEER_FD is the socket between them. */
public final class PeerTest {
    static final int WHO = 20, CHILD = 21, TELL = 22, WATCH = 23, ENDED = 24, STOP = 25, SELF = 26;
    static final BlockingQueue<IBinder> children = new LinkedBlockingQueue<>();

    /** What a container offers to the other. */
    static final class Offer extends BinderTest.Server {
        volatile IBinder child;
        volatile int ended;
        final java.util.List<IBinder> watched = new java.util.ArrayList<>();
        @Override protected boolean onTransact(int code, Parcel p, Parcel r, int flags) throws RemoteException {
            switch (code) {
                case WHO: r.writeInt(getCallingUid()); r.writeInt(getCallingPid()); return true;
                case CHILD: r.writeStrongBinder(child); return true;
                case TELL: { Parcel s = BinderTest.call(p.readStrongBinder(), WHO, 0, null); r.writeInt(s.readInt()); return true; }
                case WATCH: {
                    IBinder b = p.readStrongBinder();
                    watched.add(b);  // Nobody hears about an object that was collected.
                    b.linkToDeath(() -> ended++, 0);
                    return true;
                }
                case ENDED: r.writeInt(ended); return true;
                case SELF: r.writeStrongBinder(this); return true;
                case STOP: Runtime.getRuntime().halt(0);
            }
            return super.onTransact(code, p, r, flags);
        }
    }
    static final class Root extends Binder {
        @Override protected boolean onTransact(int code, Parcel p, Parcel r, int flags) throws RemoteException {
            children.add(p.readStrongBinder());
            return true;
        }
    }

    public static void main(String[] args) throws Exception {
        Host.install();
        Offer own = new Offer();
        if (System.getenv("AXE_PROCESS") != null) {
            BinderTest.call(Host.parent(), 1, IBinder.FLAG_ONEWAY, p -> p.writeStrongBinder(own));
            Thread.sleep(60_000);
            return;
        }
        Host.offer(new Root());
        Host.offerPeers(own);
        Host.spawn("child", false, false);
        own.child = children.poll(15, TimeUnit.SECONDS);
        boolean server = "1".equals(System.getenv("AXE_PEER_SERVER"));
        IBinder root = Host.peer(Integer.parseInt(System.getenv("AXE_PEER_FD")), server ? 10207 : 10101);
        if (server) { Thread.sleep(50_000); return; }

        // The root has no address yet and cannot be passed on.
        IBinder peer = BinderTest.call(root, SELF, 0, null).readStrongBinder();
        BinderTest.check("the other container answers", root.pingBinder() && peer.pingBinder());
        Parcel r = BinderTest.call(peer, WHO, 0, null);
        BinderTest.check("its user is the one we were given", r.readInt() == 10207 && r.readInt() == 0);
        BinderTest.check("nested calls reach the waiting thread", BinderTest.nest(peer, own, 7, 0) == 8);
        IBinder far = BinderTest.call(peer, CHILD, 0, null).readStrongBinder();
        BinderTest.check("a further process there answers", far.pingBinder());
        BinderTest.check("it can call back", BinderTest.call(far, TELL, 0, p -> p.writeStrongBinder(own)).readInt() == 10101);
        BinderTest.check("a further process here calls one there",
                BinderTest.call(own.child, TELL, 0, p -> p.writeStrongBinder(far)).readInt() == 10207);
        BinderTest.check("and the other way", BinderTest.call(far, TELL, 0, p -> p.writeStrongBinder(own.child)).readInt() == 10101);
        byte[] big = new byte[2 << 20];
        new java.util.Random(2).nextBytes(big);
        BinderTest.check("large data arrive", java.util.Arrays.equals(big,
                BinderTest.call(far, BinderTest.BIG, 0, p -> p.writeByteArray(big)).createByteArray()));
        BinderTest.call(own.child, WATCH, 0, p -> p.writeStrongBinder(far));
        CountDownLatch dead = new CountDownLatch(1);
        far.linkToDeath(dead::countDown, 0);
        try { BinderTest.call(far, BinderTest.DIE, 0, null); } catch (DeadObjectException e) { /* expected */ }
        BinderTest.check("the end of a process there is announced", dead.await(5, TimeUnit.SECONDS));
        BinderTest.check("the rest goes on", peer.pingBinder() && own.child.pingBinder());
        CountDownLatch all = new CountDownLatch(1);
        peer.linkToDeath(all::countDown, 0);
        BinderTest.call(own.child, WATCH, 0, p -> p.writeStrongBinder(peer));
        try { BinderTest.call(peer, STOP, 0, null); } catch (DeadObjectException e) { /* expected */ }
        BinderTest.check("the end of the container is announced", all.await(5, TimeUnit.SECONDS));
        SystemClock.sleep(300);
        BinderTest.check("also to a further process here", BinderTest.call(own.child, ENDED, 0, null).readInt() == 2);
        BinderTest.check("we go on", own.child.pingBinder());
        System.err.println("BINDER_TEST " + (BinderTest.failed == 0 ? "PASSED" : "FAILED"));
        Runtime.getRuntime().halt(BinderTest.failed);
    }
}
