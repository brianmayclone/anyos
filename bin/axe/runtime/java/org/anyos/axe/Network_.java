package org.anyos.axe;

import android.content.Intent;
import android.net.*;
import android.os.*;
import android.util.Log;
import java.net.InetAddress;
import java.util.ArrayList;
import java.util.List;

/** One network that mirrors the connection of the desktop. */
final class Network_ {
    private static final int NET = 100;
    private static final class Request { NetworkRequest what; Messenger to; }
    private static final List<Request> requests = new ArrayList<>();
    /** Address of the name server, 0 without a connection. */
    private static volatile int server;
    private static int id = 1;

    static Network_ install() {
        String s = System.getenv("AXE_NETWORK");
        try { server = s == null ? 0 : Integer.parseInt(s); } catch (NumberFormatException e) { server = 0; }
        if (server != 0) Host.network(server);
        return new Network_();
    }

    /** The desktop went online or offline or uses another name server. */
    static void changed(int now) {
        boolean before = online();
        server = now;
        Host.network(now);
        Processes.network(now);
        if (before && online()) return;
        if (before != online()) tell();
    }

    private static void tell() {
        List<Request> all;
        synchronized (requests) { all = new ArrayList<>(requests); }
        for (Request r : all)
            if (online()) available(r); else send(r, ConnectivityManager.CALLBACK_LOST, false);
        try {
            Components.broadcast(new Intent(ConnectivityManager.CONNECTIVITY_ACTION)
                    .putExtra(ConnectivityManager.EXTRA_NETWORK_INFO, info(online()))
                    .putExtra(ConnectivityManager.EXTRA_NETWORK_TYPE, ConnectivityManager.TYPE_WIFI)
                    .putExtra(ConnectivityManager.EXTRA_NO_CONNECTIVITY, !online()), null, 0, null, null, false);
        } catch (RuntimeException e) { Log.w("AXE", "connectivity", e); }
    }

    private static boolean online() { return server != 0 && Packages.granted.contains("android.permission.INTERNET"); }
    private static NetworkCapabilities caps() {
        return new NetworkCapabilities.Builder().addTransportType(NetworkCapabilities.TRANSPORT_WIFI)
                .addCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
                .addCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED)
                .addCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED)
                .addCapability(NetworkCapabilities.NET_CAPABILITY_NOT_ROAMING)
                .addCapability(NetworkCapabilities.NET_CAPABILITY_FOREGROUND)
                .addCapability(NetworkCapabilities.NET_CAPABILITY_NOT_CONGESTED)
                .addCapability(NetworkCapabilities.NET_CAPABILITY_NOT_SUSPENDED).build();
    }
    private static LinkProperties link() {
        LinkProperties l = new LinkProperties();
        l.setInterfaceName("eth0");
        int s = server;
        try {
            l.addDnsServer(InetAddress.getByAddress(new byte[] {(byte) s, (byte) (s >> 8), (byte) (s >> 16), (byte) (s >> 24)}));
        } catch (java.net.UnknownHostException e) { /* four bytes are always an address */ }
        return l;
    }
    private static NetworkInfo info(boolean connected) {
        NetworkInfo i = new NetworkInfo(ConnectivityManager.TYPE_WIFI, 0, "WIFI", "");
        i.setDetailedState(connected ? NetworkInfo.DetailedState.CONNECTED : NetworkInfo.DetailedState.DISCONNECTED, null, null);
        i.setIsAvailable(connected);
        return i;
    }

    Network getActiveNetwork() { return online() ? new Network(NET) : null; }
    NetworkInfo getActiveNetworkInfo() { return online() ? info(true) : null; }
    NetworkInfo getNetworkInfo(int type) { return type == ConnectivityManager.TYPE_WIFI ? info(online()) : null; }
    NetworkInfo getNetworkInfoForUid(Network n, int uid, boolean b) { return online() ? info(true) : null; }
    NetworkInfo[] getAllNetworkInfo() { return new NetworkInfo[] {info(online())}; }
    Network[] getAllNetworks() { return online() ? new Network[] {new Network(NET)} : new Network[0]; }
    NetworkCapabilities getNetworkCapabilities(Network n, String p, String a) { return online() ? caps() : null; }
    LinkProperties getLinkProperties(Network n) { return online() ? link() : null; }
    LinkProperties getActiveLinkProperties() { return online() ? link() : null; }
    ProxyInfo getProxyForNetwork(Network n) { return null; }
    NetworkRequest requestNetwork(int uid, NetworkCapabilities c, int type, Messenger m, int timeout, IBinder b,
            int legacy, int flags, String p, String a) { return offer(c, legacy, NetworkRequest.Type.values()[type], m); }
    NetworkRequest listenForNetwork(NetworkCapabilities c, Messenger m, IBinder b, int flags, String p, String a) {
        return offer(c, -1, NetworkRequest.Type.LISTEN, m);
    }
    void releaseNetworkRequest(NetworkRequest r) {
        synchronized (requests) { requests.removeIf(q -> q.what.requestId == r.requestId); }
    }

    private static NetworkRequest offer(NetworkCapabilities c, int legacy, NetworkRequest.Type type, Messenger m) {
        Request r = new Request();
        synchronized (requests) {
            r.what = new NetworkRequest(c == null ? new NetworkCapabilities() : c, legacy, ++id, type);
            r.to = m;
            // A request for a mobile or private network is never met.
            if (m == null || c != null && !c.satisfiedByNetworkCapabilities(caps())) return r.what;
            requests.add(r);
        }
        // The caller registers the returned request under its own lock
        // before the handler can process this message.
        if (online()) available(r);
        return r.what;
    }
    private static void available(Request r) { send(r, ConnectivityManager.CALLBACK_AVAILABLE, true); }
    private static void send(Request r, int what, boolean details) {
        Bundle b = new Bundle();
        b.putParcelable("NetworkRequest", r.what);
        b.putParcelable("Network", new Network(NET));
        if (details) {
            b.putParcelable("NetworkCapabilities", caps());
            b.putParcelable("LinkProperties", link());
        }
        Message m = Message.obtain(null, what, 0, 0);
        m.setData(b);
        try { r.to.send(m); } catch (RemoteException e) { /* closed */ }
    }
}
