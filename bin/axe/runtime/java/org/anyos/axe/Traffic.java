package org.anyos.axe;

import android.net.INetworkStatsSession;
import android.net.NetworkStats;
import android.net.NetworkStatsHistory;
import android.net.NetworkTemplate;

/** Statistics of the network. anyOS does not count per app, so nothing was counted. */
final class Traffic {
    static void install() { Services.add("android.net.INetworkStatsService", new Traffic()); }

    INetworkStatsSession openSession() { return Services.bind(INetworkStatsSession.class, new Session()); }
    INetworkStatsSession openSessionForUsageStats(int flags, String who) { return openSession(); }
    NetworkStats getDataLayerSnapshotForUid(int uid) { return none(); }
    NetworkStats getUidStatsForTransport(int transport) { return none(); }
    String[] getMobileIfaces() { return new String[0]; }

    private static NetworkStats none() { return new NetworkStats(0, 0); }
    private static NetworkStatsHistory never() { return new NetworkStatsHistory(3600_000L); }

    private static final class Session {
        NetworkStats getDeviceSummaryForNetwork(NetworkTemplate t, long start, long end) { return none(); }
        NetworkStats getSummaryForNetwork(NetworkTemplate t, long start, long end) { return none(); }
        NetworkStatsHistory getHistoryForNetwork(NetworkTemplate t, int fields) { return never(); }
        NetworkStatsHistory getHistoryIntervalForNetwork(NetworkTemplate t, int fields, long start, long end) { return never(); }
        NetworkStats getSummaryForAllUid(NetworkTemplate t, long start, long end, boolean tags) { return none(); }
        NetworkStats getTaggedSummaryForAllUid(NetworkTemplate t, long start, long end) { return none(); }
        NetworkStatsHistory getHistoryForUid(NetworkTemplate t, int uid, int set, int tag, int fields) { return never(); }
        NetworkStatsHistory getHistoryIntervalForUid(NetworkTemplate t, int uid, int set, int tag, int fields, long start, long end) { return never(); }
        int[] getRelevantUids() { return new int[0]; }
    }
}
