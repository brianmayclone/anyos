package org.anyos.axe;

import android.app.*;
import android.content.Intent;
import android.content.pm.ParceledListSlice;
import android.os.*;
import android.service.notification.StatusBarNotification;
import java.io.File;
import java.io.IOException;
import java.nio.file.Files;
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
        int number = 1 + new java.util.Random().nextInt(0xFFFFFF);
        synchronized (active) { numbers.put(number, key); }
        // This process will have ended when the user clicks.
        if (Wake.unseen()) keep(number, n);
        byte[] words = text.getBytes(java.nio.charset.StandardCharsets.UTF_8);
        Host.send(Host.NOTIFY, java.nio.ByteBuffer.allocate(4 + words.length).order(java.nio.ByteOrder.LITTLE_ENDIAN)
                .putInt(number).put(words).array());
    }

    /** Numbers of what the desktop shows, and which notifications they are. */
    private static final Map<Integer, String> numbers = new LinkedHashMap<Integer, String>() {
        @Override protected boolean removeEldestEntry(Map.Entry<Integer, String> e) { return size() > 32; }
    };

    /** The user has clicked on it. */
    static void clicked(int number) {
        Notification n = null;
        synchronized (active) {
            String key = numbers.remove(number);
            StatusBarNotification s = key == null ? null : active.get(key);
            if (s != null) n = s.getNotification();
            if (n != null && (n.flags & Notification.FLAG_AUTO_CANCEL) != 0) active.remove(key);
        }
        if (n == null) { Activities.main.post(() -> kept(number)); return; }
        if (n.contentIntent == null) return;
        try {
            n.contentIntent.send();
        } catch (PendingIntent.CanceledException e) {
            android.util.Log.i("AXE", "AXE_NOTICE cancelled");
        }
    }

    /** Start the app with a notification it has shown while it had no window. */
    static void begin(String number) {
        int n = 0;
        try { n = Integer.parseInt(number); } catch (NumberFormatException e) { /* start as always */ }
        if (!kept(n)) Activities.begin(java.util.Collections.emptyList(), false);
    }

    private static File kept() { return new File(Packages.app.dataDir, "axe-notices"); }

    private static void keep(int number, Notification n) {
        if (n.contentIntent == null || !(n.contentIntent.getTarget() instanceof Activities.Pending)) return;
        Intent i = ((Activities.Pending) n.contentIntent.getTarget()).window();
        if (i == null) return;
        File dir = kept();
        dir.mkdir();
        File[] old = dir.listFiles();
        if (old != null) for (File f : old)
            if (old.length > 16 || System.currentTimeMillis() - f.lastModified() > 60_000) f.delete();
        try {
            Files.write(new File(dir, Integer.toString(number)).toPath(), Restart.pack(i));
        } catch (IOException | RuntimeException e) {
            android.util.Log.w("AXE", "notification", e);
        }
    }

    /** False if there is nothing to open. */
    private static boolean kept(int number) {
        File f = new File(kept(), Integer.toString(number));
        if (!f.isFile()) return false;
        try {
            return Restart.open(Files.readAllBytes(f.toPath()));
        } catch (IOException e) {
            return false;
        } finally {
            f.delete();
        }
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
