package org.anyos.axe;

import android.content.Intent;
import android.net.wifi.*;
import android.os.RemoteException;
import android.os.SystemClock;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

/**
 * The wireless networks around, as anyOS sees them. The desktop asks the user
 * before it tells anything. Android ties this to the permission for the
 * location, which such apps ask for.
 */
final class Wireless {
    private static final int ENTRY = 48;
    private static final int NO_ADAPTER = 0, REFUSED = 1, FOUND = 3;
    private static final String[] SECURITY = {"", "[WPA2-PSK-CCMP]", "[WPA-PSK-TKIP]", "[RSN-SAE-CCMP]",
            "[WPA2-PSK-CCMP][RSN-PSK+SAE-CCMP]", "[WPA-EAP-TKIP]", "[WPA2-EAP-CCMP]", "[RSN-EAP_SUITE_B_192-GCMP-256]",
            "[RSN-OWE-CCMP]"};

    private static final boolean adapter = "1".equals(System.getenv("AXE_WIFI")) && Processes.first();
    private static final List<Runnable> waiting = new ArrayList<>();
    private static final List<IScanResultsCallback> callbacks = new ArrayList<>();
    private static volatile List<ScanResult> results = new ArrayList<>();
    private static volatile WifiInfo connection = new WifiInfo.Builder().build();
    private static boolean refused;

    static void install() {
        Services.add("android.net.wifi.IWifiManager", new Wireless());
        Services.add("android.location.ILocationManager", new Location());
    }

    /** Whether these permissions are about networks. Other apps want the real location. */
    static boolean meant(String[] names) {
        if (names == null || !Processes.first() || !Packages.granted.contains("android.permission.ACCESS_WIFI_STATE")
                || !Packages.granted.contains("android.permission.CHANGE_WIFI_STATE")) return false;
        for (String n : names) if (reveals(n) && !Packages.granted.contains(n)) return true;
        return false;
    }
    private static boolean reveals(String name) {
        return name.endsWith(".ACCESS_FINE_LOCATION") || name.endsWith(".ACCESS_COARSE_LOCATION")
                || name.endsWith(".NEARBY_WIFI_DEVICES");
    }

    /** Ask the user, then go on. */
    static void ask(String[] names, Runnable then) {
        synchronized (waiting) {
            if (!refused) {
                waiting.add(() -> {
                    if (!refused) for (String n : names) if (reveals(n)) Packages.granted.add(n);
                    then.run();
                });
                if (waiting.size() == 1) Host.send(Host.NEARBY, "ask");
                return;
            }
        }
        then.run();
    }

    /** On the main thread. */
    static void news(int state, long[] event) {
        if (state != FOUND) {
            List<Runnable> all;
            synchronized (waiting) {
                refused = state == REFUSED;
                all = new ArrayList<>(waiting);
                waiting.clear();
            }
            if (state == NO_ADAPTER) Host.send(Host.TOAST, "This computer has no wireless adapter that anyOS can use.");
            for (Runnable r : all) r.run();
            return;
        }
        List<ScanResult> found = new ArrayList<>();
        WifiInfo current = new WifiInfo.Builder().build();
        for (int at = 5; at + ENTRY <= event.length; at += ENTRY) {
            byte[] e = new byte[ENTRY];
            for (int i = 0; i < ENTRY; i++) e[i] = (byte) event[at + i];
            ScanResult r = result(e);
            found.add(r);
            if (e[42] == 0) continue;
            current = new WifiInfo.Builder().setBssid(r.BSSID).setSsid(name(e)).setRssi(r.level).setNetworkId(0).build();
            current.setSupplicantState(SupplicantState.COMPLETED);
            current.setFrequency(r.frequency);
        }
        results = found;
        connection = current;
        List<IScanResultsCallback> all;
        synchronized (callbacks) { all = new ArrayList<>(callbacks); }
        for (IScanResultsCallback c : all)
            try { c.onScanResultsAvailable(); } catch (RemoteException e) { /* gone */ }
        Components.broadcast(new Intent(WifiManager.SCAN_RESULTS_AVAILABLE_ACTION)
                .putExtra(WifiManager.EXTRA_RESULTS_UPDATED, true), null, 0, null, null, false);
    }

    private static byte[] name(byte[] e) { return Arrays.copyOfRange(e, 6, 6 + Math.min(Math.max(e[38], 0), 32)); }

    private static ScanResult result(byte[] e) {
        ScanResult r = new ScanResult();
        r.setWifiSsid(WifiSsid.fromBytes(name(e)));
        r.SSID = new String(name(e), StandardCharsets.UTF_8);
        r.BSSID = String.format("%02x:%02x:%02x:%02x:%02x:%02x", e[0], e[1], e[2], e[3], e[4], e[5]);
        int channel = e[39] & 0xff;
        r.frequency = Math.max(0, ScanResult.convertChannelToFrequencyMhzIfSupported(channel,
                channel <= 14 ? ScanResult.WIFI_BAND_24_GHZ : ScanResult.WIFI_BAND_5_GHZ));
        r.level = e[40];
        int kind = e[41] & 0xff;
        r.capabilities = (kind < SECURITY.length ? SECURITY[kind] : "[WEP]") + "[ESS]";
        // anyOS does not know the width of a channel.
        r.channelWidth = ScanResult.CHANNEL_WIDTH_20MHZ;
        r.centerFreq0 = r.frequency;
        r.timestamp = SystemClock.elapsedRealtimeNanos() / 1000;
        r.informationElements = new ScanResult.InformationElement[0];
        return r;
    }

    int getWifiEnabledState() { return adapter ? WifiManager.WIFI_STATE_ENABLED : WifiManager.WIFI_STATE_DISABLED; }
    boolean is24GHzBandSupported() { return adapter; }
    boolean is5GHzBandSupported() { return adapter; }
    /** The desktop refuses it as long as the user has not agreed. */
    boolean startScan(String who, String tag) {
        if (!adapter) return false;
        Host.send(Host.NEARBY, "scan");
        return true;
    }
    List<ScanResult> getScanResults(String who, String tag) { return new ArrayList<>(results); }
    WifiInfo getConnectionInfo(String who, String tag) { return connection; }
    void registerScanResultsCallback(IScanResultsCallback c) { synchronized (callbacks) { callbacks.add(c); } }
    void unregisterScanResultsCallback(IScanResultsCallback c) {
        synchronized (callbacks) { callbacks.removeIf(o -> o.asBinder() == c.asBinder()); }
    }

    /** Switched on, but nothing here knows the location. Apps wait for an answer, so there is one. */
    static final class Location {
        boolean isLocationEnabledForUser(int user) {
            return Packages.granted.contains("android.permission.ACCESS_FINE_LOCATION")
                    || Packages.granted.contains("android.permission.ACCESS_COARSE_LOCATION");
        }
        // Nobody here knows addresses. Without an answer an app waits for a minute.
        void getFromLocation(double x, double y, int most, android.location.GeocoderParams p, android.location.IGeocodeListener to)
                throws RemoteException { to.onResults("Service not Available", new java.util.ArrayList<>()); }
        void getFromLocationName(String name, double a, double b, double c, double d, int most, android.location.GeocoderParams p,
                android.location.IGeocodeListener to) throws RemoteException { to.onResults("Service not Available", new java.util.ArrayList<>()); }
        android.os.ICancellationSignal getCurrentLocation(String provider, android.location.LocationRequest request,
                android.location.ILocationCallback done, String who, String tag, String listener) throws RemoteException {
            done.onLocation(null);
            return null;
        }
    }
}
