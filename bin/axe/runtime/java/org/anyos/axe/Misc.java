package org.anyos.axe;

import android.app.*;
import android.app.job.JobInfo;
import android.content.*;
import android.content.pm.ParceledListSlice;
import android.content.pm.UserInfo;
import android.database.IContentObserver;
import android.media.*;
import android.net.*;
import android.os.*;
import android.os.storage.StorageVolume;
import android.view.inputmethod.EditorInfo;
import com.android.internal.inputmethod.*;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CopyOnWriteArrayList;

/** The remaining services an ordinary app expects. */
final class Misc {
    static void install() {
        Services.add("com.android.internal.inputmethod.IImeTracker", new ImeRequests());
        Services.add("com.android.internal.view.IInputMethodManager", new InputMethods());
        Services.add("android.content.IClipboard", clipboard);
        Services.add("android.content.IContentService", new Content());
        Services.add("android.media.IAudioService", new Audio());
        Services.add("android.net.IConnectivityManager", new Network_());
        Services.add("android.app.INotificationManager", new Notifications());
        Services.add("android.os.IUserManager", new Users());
        Services.add("android.os.IPowerManager", new Power());
        Services.add("android.app.IAlarmManager", new Alarms());
        Services.add("android.app.job.IJobScheduler", new Jobs());
        Services.add("android.os.storage.IStorageManager", new Storage());
        Services.add("com.android.internal.app.IAppOpsService", new AppOps());
        Services.add("android.hardware.input.IInputManager", new InputDevices());
        Services.add("android.view.accessibility.IAccessibilityManager", new Accessibility());
        Services.add("android.app.IUiModeManager", new UiMode());
        Services.add("android.app.admin.IDevicePolicyManager", new Policy());
        Services.add("com.android.internal.app.IBatteryStats", new Object());
        Services.add("android.app.ILocaleManager", new Locales());
        Services.add("android.webkit.IWebViewUpdateService", new WebViews());
        Services.add("android.os.IDeviceIdentifiersPolicyService", new Identifiers());
        Services.add("android.content.IRestrictionsManager", new Restrictions());
        Services.add("android.app.IWallpaperManager", new Object());
        Services.add("android.app.trust.ITrustManager", new Object());
    }

    static final class Identifiers {
        // What Android tells apps without a special right.
        String getSerial() { return Build.UNKNOWN; }
        String getSerialForPackage(String name, String feature) { return Build.UNKNOWN; }
    }

    static final class Restrictions {
        Bundle getApplicationRestrictions(String name) { return new Bundle(); }
        List<Bundle> getApplicationRestrictionsPerAdminForUser(int user, String name) { return new ArrayList<>(); }
        boolean hasRestrictionsProvider() { return false; }
    }

    static final class InputMethods {
        List<android.view.inputmethod.InputMethodInfo> getInputMethodList(int user, int direct) { return new ArrayList<>(); }
        InputBindResult startInputOrWindowGainedFocus(int reason, com.android.internal.inputmethod.IInputMethodClient c,
                IBinder token, int flags, int soft, int window, EditorInfo e, IRemoteInputConnection ic,
                IRemoteAccessibilityInputConnection a, int sdk, int user, android.window.ImeOnBackInvokedDispatcher d) {
            Input.connection = e != null && e.inputType != 0 ? ic : null;
            Host.send(Host.IME, Input.connection == null ? "0" : "1");
            return InputBindResult.NO_IME;
        }
        boolean showSoftInput(com.android.internal.inputmethod.IInputMethodClient c, IBinder t,
                android.view.inputmethod.ImeTracker.Token s, int flags, int tool, ResultReceiver r, int reason) { return true; }
        boolean hideSoftInput(com.android.internal.inputmethod.IInputMethodClient c, IBinder t,
                android.view.inputmethod.ImeTracker.Token s, int flags, ResultReceiver r, int reason) { return true; }
        boolean isImeTraceEnabled() { return false; }
        private final IImeTracker tracker = Services.local(IImeTracker.class);
        IImeTracker getImeTrackerService() { return tracker; }
    }

    static final class ImeRequests {
        android.view.inputmethod.ImeTracker.Token onRequestShow(String tag, int uid, int origin, int reason) {
            return new android.view.inputmethod.ImeTracker.Token(new Binder(), tag);
        }
        android.view.inputmethod.ImeTracker.Token onRequestHide(String tag, int uid, int origin, int reason) {
            return onRequestShow(tag, uid, origin, reason);
        }
    }

    static final Clipboard clipboard = new Clipboard();
    static final class Clipboard {
        private ClipData clip;
        private final List<IOnPrimaryClipChangedListener> listeners = new CopyOnWriteArrayList<>();
        void setPrimaryClip(ClipData c, String p, String a, int u, int d) {
            clip = c;
            if (c.getItemCount() > 0 && c.getItemAt(0).getText() != null)
                Host.send(Host.CLIPBOARD, c.getItemAt(0).getText().toString());
            changed();
        }
        /** Text copied in another desktop program. */
        void desktop(String text) {
            if (clip != null && clip.getItemCount() > 0 && text.contentEquals(String.valueOf(clip.getItemAt(0).getText()))) return;
            clip = text.isEmpty() ? null : ClipData.newPlainText("", text);
            changed();
        }
        private void changed() {
            for (IOnPrimaryClipChangedListener l : listeners) try { l.dispatchPrimaryClipChanged(); }
            catch (RemoteException e) { listeners.remove(l); }
        }
        void clearPrimaryClip(String p, String a, int u, int d) { clip = null; }
        ClipData getPrimaryClip(String p, String a, int u, int d) { return clip; }
        ClipDescription getPrimaryClipDescription(String p, String a, int u, int d) { return clip == null ? null : clip.getDescription(); }
        boolean hasPrimaryClip(String p, String a, int u, int d) { return clip != null; }
        boolean hasClipboardText(String p, String a, int u, int d) {
            return clip != null && clip.getItemCount() > 0 && clip.getItemAt(0).getText() != null;
        }
        void addPrimaryClipChangedListener(IOnPrimaryClipChangedListener l, String p, String a, int u, int d) { listeners.add(l); }
        void removePrimaryClipChangedListener(IOnPrimaryClipChangedListener l, String p, String a, int u, int d) {
            listeners.removeIf(x -> x.asBinder() == l.asBinder());
        }
    }

    static final class Content {
        private static final class Watch { Uri uri; boolean children; IContentObserver target; }
        private final List<Watch> watches = new CopyOnWriteArrayList<>();
        void registerContentObserver(Uri u, boolean d, IContentObserver o, int user, int sdk) {
            Watch w = new Watch();
            w.uri = u; w.children = d; w.target = o;
            watches.add(w);
        }
        void unregisterContentObserver(IContentObserver o) { watches.removeIf(w -> w.target.asBinder() == o.asBinder()); }
        void notifyChange(Uri[] uris, IContentObserver from, boolean self, int flags, int user, int sdk, String pkg) {
            for (Watch w : watches) {
                ArrayList<Uri> hit = new ArrayList<>();
                for (Uri u : uris) if (java.util.Objects.equals(u.getAuthority(), w.uri.getAuthority())
                        && (u.equals(w.uri) || w.uri.toString().startsWith(u.toString())
                        || w.children && u.toString().startsWith(w.uri.toString()))) hit.add(u);
                if (hit.isEmpty()) continue;
                boolean own = from != null && from.asBinder() == w.target.asBinder();
                if (own && !self) continue;
                try { w.target.onChangeEtc(own, hit.toArray(new Uri[0]), flags, user); }
                catch (RemoteException e) { watches.remove(w); }
            }
        }
    }

    static final class Audio {
        private int players = 1;
        private final Map<Integer, Integer> volume = new HashMap<>();
        int trackPlayer(PlayerBase.PlayerIdCard c) { return ++players; }
        int trackRecorder(IBinder b) { return ++players; }
        int getStreamVolume(int s) { return volume.getOrDefault(s, 15); }
        void setStreamVolume(int s, int v, int flags, String pkg) { volume.put(s, v); }
        int getStreamMaxVolume(int s) { return 15; }
        int getRingerModeExternal() { return AudioManager.RINGER_MODE_NORMAL; }
        int getRingerModeInternal() { return AudioManager.RINGER_MODE_NORMAL; }
        int requestAudioFocus(AudioAttributes a, int hint, IBinder b, IAudioFocusDispatcher d, String id, String pkg,
                String tag, int flags, android.media.audiopolicy.IAudioPolicyCallback p, int sdk) { return AudioManager.AUDIOFOCUS_REQUEST_GRANTED; }
        int abandonAudioFocus(IAudioFocusDispatcher d, String id, AudioAttributes a, String pkg) { return AudioManager.AUDIOFOCUS_REQUEST_GRANTED; }
    }

    /** One network that mirrors the desktop connection when it is allowed. */
    static final class Network_ {
        private int id = 1;
        private static final int NET = 100;
        private boolean online() { return Packages.granted.contains("android.permission.INTERNET") && SystemProperties.getBoolean("axe.online", false); }
        private NetworkCapabilities caps() {
            return new NetworkCapabilities.Builder().addTransportType(NetworkCapabilities.TRANSPORT_WIFI)
                    .addCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
                    .addCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED)
                    .addCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED)
                    .addCapability(NetworkCapabilities.NET_CAPABILITY_NOT_SUSPENDED).build();
        }
        private LinkProperties link() {
            LinkProperties l = new LinkProperties();
            l.setInterfaceName("eth0");
            return l;
        }
        private NetworkInfo info() {
            NetworkInfo i = new NetworkInfo(ConnectivityManager.TYPE_WIFI, 0, "WIFI", "");
            i.setDetailedState(NetworkInfo.DetailedState.CONNECTED, null, null);
            i.setIsAvailable(true);
            return i;
        }
        Network getActiveNetwork() { return online() ? new Network(NET) : null; }
        NetworkInfo getActiveNetworkInfo() { return online() ? info() : null; }
        NetworkInfo getNetworkInfo(int type) { return online() && type == ConnectivityManager.TYPE_WIFI ? info() : null; }
        NetworkInfo getNetworkInfoForUid(Network n, int uid, boolean b) { return online() ? info() : null; }
        NetworkInfo[] getAllNetworkInfo() { return online() ? new NetworkInfo[] {info()} : new NetworkInfo[0]; }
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
        private NetworkRequest offer(NetworkCapabilities c, int legacy, NetworkRequest.Type type, Messenger m) {
            NetworkRequest r = new NetworkRequest(c == null ? new NetworkCapabilities() : c, legacy, ++id, type);
            if (online() && m != null) {
                Bundle b = new Bundle();
                b.putParcelable("NetworkRequest", r);
                b.putParcelable("Network", new Network(NET));
                b.putParcelable("NetworkCapabilities", caps());
                b.putParcelable("LinkProperties", link());
                Message msg = Message.obtain(null, ConnectivityManager.CALLBACK_AVAILABLE, 0, 0);
                msg.setData(b);
                // The caller registers the returned request under its own lock
                // before the handler can process this message.
                try { m.send(msg); } catch (RemoteException e) { /* closed */ }
            }
            return r;
        }
    }

    static final class Notifications {
        private final Map<String, NotificationChannel> channels = new HashMap<>();
        private final Map<String, NotificationChannelGroup> groups = new HashMap<>();
        void enqueueTextToast(String pkg, IBinder token, CharSequence text, int duration, boolean ui, int display,
                ITransientNotificationCallback c) { Host.send(Host.TOAST, text.toString()); }
        void enqueueToast(String pkg, IBinder token, ITransientNotification t, int duration, boolean ui, int display) {
            try {
                t.show(new Binder());
                Activities.main.postDelayed(() -> { try { t.hide(); } catch (RemoteException e) { /* gone */ } },
                        duration == 1 ? 3500 : 2000);
            } catch (RemoteException e) { /* gone */ }
        }
        boolean areNotificationsEnabled(String p) { return Packages.granted.contains("android.permission.POST_NOTIFICATIONS"); }
        void createNotificationChannels(String p, ParceledListSlice l) {
            for (Object o : l.getList()) channels.put(((NotificationChannel) o).getId(), (NotificationChannel) o);
        }
        void createNotificationChannelGroups(String p, ParceledListSlice l) {
            for (Object o : l.getList()) groups.put(((NotificationChannelGroup) o).getId(), (NotificationChannelGroup) o);
        }
        NotificationChannel getNotificationChannel(String c, int u, String p, String id) { return channels.get(id); }
        NotificationChannelGroup getNotificationChannelGroup(String p, String id) { return groups.get(id); }
        ParceledListSlice getNotificationChannels(String c, String p, int u) { return new ParceledListSlice<>(new ArrayList<>(channels.values())); }
        ParceledListSlice getNotificationChannelGroups(String p) { return new ParceledListSlice<>(new ArrayList<>(groups.values())); }
        void deleteNotificationChannel(String p, String id) { channels.remove(id); }
        void deleteNotificationChannelGroup(String p, String id) { groups.remove(id); }
        NotificationManager.Policy getNotificationPolicy(String p) { return new NotificationManager.Policy(0, 0, 0); }
        int getZenMode() { return 0; }
    }

    static final class Users {
        boolean isUserUnlocked(int u) { return true; }
        boolean isUserUnlockingOrUnlocked(int u) { return true; }
        boolean isUserRunning(int u) { return true; }
        boolean isUserForeground(int u) { return true; }
        boolean isUserVisible(int u) { return true; }
        UserInfo getUserInfo(int u) { return new UserInfo(0, "User", UserInfo.FLAG_PRIMARY | UserInfo.FLAG_ADMIN); }
        UserInfo getPrimaryUser() { return getUserInfo(0); }
        List<UserInfo> getUsers(boolean a, boolean b, boolean c) { ArrayList<UserInfo> l = new ArrayList<>(); l.add(getUserInfo(0)); return l; }
        List<UserInfo> getProfiles(int u, boolean e) { return getUsers(true, true, true); }
        int[] getProfileIds(int u, boolean e) { return new int[] {0}; }
        String getProfileType(int u) { return ""; }
        Bundle getUserRestrictions(int u) { return new Bundle(); }
        Bundle getApplicationRestrictions(String p) { return new Bundle(); }
        Bundle getApplicationRestrictionsForUser(String p, int u) { return new Bundle(); }
        int getCredentialOwnerProfile(int u) { return 0; }
    }

    static final class Power {
        boolean isInteractive() { return true; }
        boolean isDisplayInteractive(int d) { return true; }
        boolean isWakeLockLevelSupported(int l) { return l == PowerManager.PARTIAL_WAKE_LOCK; }
        boolean isIgnoringBatteryOptimizations(String p) { return true; }
        PowerSaveState getPowerSaveState(int s) { return new PowerSaveState.Builder().build(); }
        float getBrightnessConstraint(int c) { return c == PowerManager.BRIGHTNESS_CONSTRAINT_TYPE_MINIMUM ? 0f : 1f; }
    }

    static final class Alarms {
        private final Map<Object, Runnable> armed = new HashMap<>();
        synchronized void set(String pkg, int type, long at, long window, long interval, int flags, PendingIntent p,
                IAlarmListener l, String tag, WorkSource w, AlarmManager.AlarmClockInfo c) {
            remove(p, l);
            Object key = p != null ? p : l.asBinder();
            long wait = Math.max(0, at - (type == AlarmManager.RTC || type == AlarmManager.RTC_WAKEUP
                    ? System.currentTimeMillis() : SystemClock.elapsedRealtime()));
            Runnable r = new Runnable() {
                @Override public void run() {
                    synchronized (Alarms.this) {
                        if (armed.get(key) != this) return;
                        if (interval > 0) Activities.main.postDelayed(this, interval);
                        else armed.remove(key);
                    }
                    try {
                        if (p != null) p.send();
                        else l.doAlarm(new IAlarmCompleteListener.Stub() { @Override public void alarmComplete(IBinder who) {} });
                    } catch (PendingIntent.CanceledException | RemoteException e) { /* cancelled */ }
                }
            };
            armed.put(key, r);
            Activities.main.postDelayed(r, wait);
        }
        synchronized void remove(PendingIntent p, IAlarmListener l) {
            Runnable r = armed.remove(p != null ? p : l == null ? null : l.asBinder());
            if (r != null) Activities.main.removeCallbacks(r);
        }
        boolean canScheduleExactAlarms(String p) { return true; }
        boolean hasScheduleExactAlarm(String p, int u) { return true; }
    }

    /** Jobs are recorded but only run while the window is open. */
    static final class Jobs {
        private final Map<String, Map<Integer, JobInfo>> jobs = new HashMap<>();
        private Map<Integer, JobInfo> of(String ns) { return jobs.computeIfAbsent(String.valueOf(ns), k -> new HashMap<>()); }
        synchronized int schedule(String ns, JobInfo j) { of(ns).put(j.getId(), j); return 1; }
        synchronized int enqueue(String ns, JobInfo j, android.app.job.JobWorkItem w) { return schedule(ns, j); }
        synchronized void cancel(String ns, int id) { of(ns).remove(id); }
        synchronized void cancelAll() { jobs.clear(); }
        synchronized void cancelAllInNamespace(String ns) { jobs.remove(String.valueOf(ns)); }
        synchronized JobInfo getPendingJob(String ns, int id) { return of(ns).get(id); }
        synchronized ParceledListSlice getAllPendingJobsInNamespace(String ns) { return new ParceledListSlice<>(new ArrayList<>(of(ns).values())); }
    }

    static final class WebViews {
        android.webkit.WebViewProviderResponse waitForAndGetProvider() {
            android.content.pm.PackageInfo p = Packages.webview();
            return new android.webkit.WebViewProviderResponse(p, p == null
                    ? android.webkit.WebViewFactory.LIBLOAD_FAILED_LISTING_WEBVIEW_PACKAGES : android.webkit.WebViewFactory.LIBLOAD_SUCCESS);
        }
        android.content.pm.PackageInfo getCurrentWebViewPackage() { return Packages.webview(); }
        String getCurrentWebViewPackageName() { return Packages.webview() == null ? null : Packages.WEBVIEW; }
        android.webkit.WebViewProviderInfo[] getValidWebViewPackages() { return new android.webkit.WebViewProviderInfo[0]; }
        android.webkit.WebViewProviderInfo[] getAllWebViewPackages() { return getValidWebViewPackages(); }
    }

    static final class Storage {
        StorageVolume[] getVolumeList(int user, String pkg, int flags) {
            java.io.File root = new java.io.File("/data/media/0");
            return new StorageVolume[] {new StorageVolume("emulated;0", root, root, "Storage", true, false, true, false,
                    false, 0, new UserHandle(0), java.util.UUID.fromString("41217664-9172-527a-b3d5-edabb50a7d69"), null,
                    Environment.MEDIA_MOUNTED)};
        }
        long getCacheQuotaBytes(String uuid, int uid) { return 256L << 20; }
        long getAllocatableBytes(String uuid, int flags, String pkg) { return new java.io.File("/data").getUsableSpace(); }
        void mkdirs(String pkg, String path) { new java.io.File(path).mkdirs(); }
    }

    static final class AppOps {
        SyncNotedAppOp noteOperation(int op, int uid, String p, String t, boolean a, String m, boolean s) { return new SyncNotedAppOp(mode(op), op, null, p); }
        SyncNotedAppOp startOperation(IBinder b, int op, int uid, String p, String t, boolean d, boolean a, String m,
                boolean s, int f, int c) { return new SyncNotedAppOp(mode(op), op, null, p); }
        int checkOperation(int op, int uid, String p) { return mode(op); }
        int checkOperationRaw(int op, int uid, String p, String t) { return mode(op); }
        int checkPackage(int uid, String p) { return 0; }
        com.android.internal.app.MessageSamplingConfig reportRuntimeAppOpAccessMessageAndGetConfig(String p, SyncNotedAppOp o, String m) {
            return new com.android.internal.app.MessageSamplingConfig(-1, 0, 0);
        }
        private int mode(int op) {
            String perm = AppOpsManager.opToPermission(op);
            return perm == null || Packages.granted.contains(perm) ? AppOpsManager.MODE_ALLOWED : AppOpsManager.MODE_IGNORED;
        }
    }
    static final class InputDevices {
        int[] getInputDeviceIds() { return new int[] {android.view.KeyCharacterMap.VIRTUAL_KEYBOARD}; }
        android.view.InputDevice getInputDevice(int id) {
            return id == android.view.KeyCharacterMap.VIRTUAL_KEYBOARD ? Keys.device() : null;
        }
        boolean hasKeys(int device, int source, int[] codes, boolean[] present) {
            java.util.Arrays.fill(present, true);
            return true;
        }
        String getVelocityTrackerStrategy() { return "default"; }
        android.hardware.input.HostUsiVersion getHostUsiVersionFromDisplayConfig(int d) { return null; }
    }
    static final class Accessibility {
        long addClient(android.view.accessibility.IAccessibilityManagerClient c, int user) { return 0; }
        android.accessibilityservice.IAccessibilityServiceClient unused() { return null; }
        int getRecommendedTimeoutMillis() { return 0; }
        int getFocusStrokeWidth() { return 4; }
        int getFocusColor() { return 0xff000000; }
    }
    static final class UiMode {
        int getCurrentModeType() { return android.content.res.Configuration.UI_MODE_TYPE_NORMAL; }
        int getNightMode() { return "yes".equals(SystemProperties.get("persist.axe.night")) ? 2 : 1; }
        float getContrast() { return 0f; }
    }
    static final class Policy {
        int getStorageEncryptionStatus(String p, int u) { return 5; }
    }
    static final class Locales {
        LocaleList getApplicationLocales(String p, int u) { return LocaleList.getEmptyLocaleList(); }
        LocaleList getSystemLocales() { return Display.configuration().getLocales(); }
    }
    private Misc() {}
}
