package org.anyos.axe;

import android.content.pm.ParceledListSlice;
import android.content.pm.ShortcutInfo;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * The entries that an app adds to its icon. anyOS does not show them yet. The
 * app can add, read and remove them as long as it runs, and hears how many it may have.
 */
final class Shortcuts {
    /** As on most phones */
    private static final int MOST = 15, ICON = 192, CALLS = 10;

    /** What `ShortcutManager` asks. */
    static final class Service {
        private final Map<String, ShortcutInfo> all = new LinkedHashMap<>();

        private synchronized boolean put(ParceledListSlice list, boolean instead) {
            List<ShortcutInfo> added = list.getList();
            Map<String, ShortcutInfo> next = new LinkedHashMap<>();
            if (!instead) next.putAll(all);
            for (ShortcutInfo s : added) next.put(s.getId(), kept(s));
            if (next.size() > MOST) throw new IllegalArgumentException("Max number of dynamic shortcuts exceeded");
            all.clear();
            all.putAll(next);
            return true;
        }
        private static ShortcutInfo kept(ShortcutInfo s) {
            s.addFlags(ShortcutInfo.FLAG_DYNAMIC);
            return s;
        }
        boolean setDynamicShortcuts(String pkg, ParceledListSlice list, int user) { return put(list, true); }
        boolean addDynamicShortcuts(String pkg, ParceledListSlice list, int user) { return put(list, false); }
        synchronized boolean updateShortcuts(String pkg, ParceledListSlice list, int user) {
            List<ShortcutInfo> changed = list.getList();
            for (ShortcutInfo s : changed) if (all.containsKey(s.getId())) all.put(s.getId(), kept(s));
            return true;
        }
        /** Takes the place of the oldest one if there are too many. */
        synchronized void pushDynamicShortcut(String pkg, ShortcutInfo s, int user) {
            all.remove(s.getId());
            if (all.size() >= MOST) all.remove(all.keySet().iterator().next());
            all.put(s.getId(), kept(s));
        }
        synchronized void removeDynamicShortcuts(String pkg, List<String> ids, int user) { all.keySet().removeAll(ids); }
        void removeLongLivedShortcuts(String pkg, List<String> ids, int user) { removeDynamicShortcuts(pkg, ids, user); }
        void disableShortcuts(String pkg, List<String> ids, CharSequence why, int whyRes, int user) { removeDynamicShortcuts(pkg, ids, user); }
        void enableShortcuts(String pkg, List<String> ids, int user) { }
        synchronized void removeAllDynamicShortcuts(String pkg, int user) { all.clear(); }
        synchronized ParceledListSlice getShortcuts(String pkg, int kinds, int user) {
            boolean dynamic = (kinds & android.content.pm.ShortcutManager.FLAG_MATCH_DYNAMIC) != 0;
            List<ShortcutInfo> found = new ArrayList<>();
            // Apps get them without icon and intents that they did not ask to see.
            if (dynamic) for (ShortcutInfo s : all.values()) found.add(s.clone(ShortcutInfo.CLONE_REMOVE_FOR_CREATOR));
            return new ParceledListSlice<>(found);
        }
        int getMaxShortcutCountPerActivity(String pkg, int user) { return MOST; }
        int getRemainingCallCount(String pkg, int user) { return CALLS; }
        long getRateLimitResetTime(String pkg, int user) { return System.currentTimeMillis() + 86_400_000; }
        int getIconMaxDimensions(String pkg, int user) { return ICON; }
        boolean isRequestPinItemSupported(int user, int kind) { return false; }
        void requestPinShortcut(String pkg, ShortcutInfo s, android.content.IntentSender to, int user,
                com.android.internal.infra.AndroidFuture<String> done) { done.complete("false"); }
        void reportShortcutUsed(String pkg, String id, int user) { }
    }
    private Shortcuts() {}
}
