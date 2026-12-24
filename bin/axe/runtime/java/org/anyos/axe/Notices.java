package org.anyos.axe;

import android.app.*;
import android.content.pm.ParceledListSlice;
import android.os.*;
import android.service.notification.StatusBarNotification;
import java.util.*;

/** Notifications of the app. Those that a phone shows with a banner appear on the desktop. */
final class Notices {
    private static final Map<String, NotificationChannel> channels = new HashMap<>();
    private static final Map<String, NotificationChannelGroup> groups = new HashMap<>();
    private static final Map<String, StatusBarNotification> active = new LinkedHashMap<>();

    void enqueueTextToast(String pkg, IBinder token, CharSequence text, int duration, boolean ui, int display,
            ITransientNotificationCallback c) { Host.send(Host.TOAST, text.toString()); }
    void enqueueToast(String pkg, IBinder token, ITransientNotification t, int duration, boolean ui, int display) {
        try {
            t.show(new Binder());
            Activities.main.postDelayed(() -> { try { t.hide(); } catch (RemoteException e) { /* gone */ } },
                    duration == 1 ? 3500 : 2000);
        } catch (RemoteException e) { /* gone */ }
    }

    /** `service`: belongs to a service in the foreground, which is no news for the user. */
    static void post(String tag, int id, Notification n, boolean service) {
        String key = tag + "/" + id;
        StatusBarNotification before;
        NotificationChannel channel;
        synchronized (active) {
            before = active.put(key, new StatusBarNotification(Packages.app.packageName, Packages.app.packageName, id, tag,
                    Packages.app.uid, android.os.Process.myPid(), n, android.os.Process.myUserHandle(), null, System.currentTimeMillis()));
            channel = channels.get(n.getChannelId());
        }
        int quiet = Notification.FLAG_ONGOING_EVENT | Notification.FLAG_FOREGROUND_SERVICE | Notification.FLAG_GROUP_SUMMARY;
        if (service || (n.flags & quiet) != 0 || n.extras.containsKey(Notification.EXTRA_MEDIA_SESSION)
                || n.extras.getInt(Notification.EXTRA_PROGRESS_MAX) > 0) return;
        if (channel != null && channel.getImportance() < NotificationManager.IMPORTANCE_DEFAULT) return;
        String text = words(n);
        if (text.isEmpty() || before != null && ((n.flags & Notification.FLAG_ONLY_ALERT_ONCE) != 0
                || text.equals(words(before.getNotification())))) return;
        Host.send(Host.NOTIFY, text);
    }
    private static String words(Notification n) {
        CharSequence title = n.extras.getCharSequence(Notification.EXTRA_TITLE), text = n.extras.getCharSequence(Notification.EXTRA_TEXT);
        if (text == null || text.length() == 0) text = n.extras.getCharSequence(Notification.EXTRA_BIG_TEXT);
        if (title == null || title.length() == 0) return text == null ? "" : text.toString();
        return text == null || text.length() == 0 ? title.toString() : title + ": " + text;
    }

    void enqueueNotificationWithTag(String pkg, String op, String tag, int id, Notification n, int user) { post(tag, id, n, false); }
    void cancelNotificationWithTag(String pkg, String op, String tag, int id, int user) {
        synchronized (active) { active.remove(tag + "/" + id); }
    }
    void cancelAllNotifications(String pkg, int user) { synchronized (active) { active.clear(); } }
    ParceledListSlice getAppActiveNotifications(String pkg, int user) {
        synchronized (active) { return new ParceledListSlice<>(new ArrayList<>(active.values())); }
    }

    boolean areNotificationsEnabled(String p) { return Packages.granted.contains("android.permission.POST_NOTIFICATIONS"); }
    boolean areNotificationsEnabledForPackage(String p, int uid) { return areNotificationsEnabled(p); }
    void createNotificationChannels(String p, ParceledListSlice l) {
        synchronized (active) { for (Object o : l.getList()) channels.put(((NotificationChannel) o).getId(), (NotificationChannel) o); }
    }
    void createNotificationChannelGroups(String p, ParceledListSlice l) {
        synchronized (active) { for (Object o : l.getList()) groups.put(((NotificationChannelGroup) o).getId(), (NotificationChannelGroup) o); }
    }
    NotificationChannel getNotificationChannel(String c, int u, String p, String id) { synchronized (active) { return channels.get(id); } }
    NotificationChannelGroup getNotificationChannelGroup(String p, String id) { synchronized (active) { return groups.get(id); } }
    ParceledListSlice getNotificationChannels(String c, String p, int u) {
        synchronized (active) { return new ParceledListSlice<>(new ArrayList<>(channels.values())); }
    }
    ParceledListSlice getNotificationChannelGroups(String p) {
        synchronized (active) { return new ParceledListSlice<>(new ArrayList<>(groups.values())); }
    }
    void deleteNotificationChannel(String p, String id) { synchronized (active) { channels.remove(id); } }
    void deleteNotificationChannelGroup(String p, String id) { synchronized (active) { groups.remove(id); } }
    NotificationManager.Policy getNotificationPolicy(String p) { return new NotificationManager.Policy(0, 0, 0); }
    int getZenMode() { return 0; }
}
