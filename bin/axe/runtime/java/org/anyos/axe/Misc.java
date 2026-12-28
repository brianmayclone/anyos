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
import android.net.connectivity.android.net.nsd.INsdManagerCallback;
import android.net.connectivity.android.net.nsd.INsdServiceConnector;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CopyOnWriteArrayList;

/** The remaining services an ordinary app expects. */
final class Misc {
    static void install() {
        Services.add("com.android.internal.inputmethod.IImeTracker", new ImeRequests());
        Services.add("android.app.IUriGrantsManager", new Folders.Grants());
        Services.add("com.android.internal.view.IInputMethodManager", new InputMethods());
        Services.add("android.content.IClipboard", clipboard);
        Services.add("android.content.IContentService", new Content());
        Services.add("android.media.IAudioService", new Audio());
        Services.add("android.net.IConnectivityManager", Network_.install());
        Wireless.install();
        Services.add("android.app.INotificationManager", new Notices());
        Services.add("android.os.IUserManager", new Users());
        Services.add("android.os.IPowerManager", new Power());
        Services.add("android.os.IDeviceIdleController", new Idle());
        Services.add("android.app.IAlarmManager", new Alarms());
        Services.add("android.app.job.IJobScheduler", new Jobs());
        Services.add("android.os.storage.IStorageManager", new Storage());
        Services.add("com.android.internal.app.IAppOpsService", new AppOps());
        Services.add("android.hardware.input.IInputManager", new InputDevices());
        Services.add("android.view.accessibility.IAccessibilityManager", new Accessibility());
        Services.add("android.app.IUiModeManager", new UiMode());
        Services.add("android.app.admin.IDevicePolicyManager", new Policy());
        Services.add("com.android.internal.app.IBatteryStats", new Usage());
        Services.add("android.net.ITetheringConnector", new Hotspot());
        Services.add("android.hardware.biometrics.IAuthService", new Fingers());
        Services.add("android.net.nsd.INsdManager", new Neighbours());
        Services.add("android.content.pm.IShortcutService", new Shortcuts.Service());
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

    /** What the app has used: nothing is counted. */
    static final class Usage {
        private static android.os.health.HealthStatsParceler none() {
            return new android.os.health.HealthStatsParceler(new android.os.health.HealthStatsWriter(
                    new android.os.health.HealthKeys.Constants(android.os.health.UidHealthStats.class)));
        }
        android.os.health.HealthStatsParceler takeUidSnapshot(int uid) { return none(); }
        android.os.health.HealthStatsParceler[] takeUidSnapshots(int[] uids) {
            android.os.health.HealthStatsParceler[] r = new android.os.health.HealthStatsParceler[uids.length];
            for (int i = 0; i < r.length; i++) r[i] = none();
            return r;
        }
    }

    /** Finding devices in the network by name. AXE cannot do that yet, and says so instead of leaving the app waiting. */
    static final class Neighbours {
        INsdServiceConnector connect(INsdManagerCallback to, boolean newWay) {
            return Services.bind(INsdServiceConnector.class, new Finder(to));
        }
        private static final class Finder {
            private static final int NO = android.net.nsd.NsdManager.FAILURE_INTERNAL_ERROR;
            private final INsdManagerCallback to;
            Finder(INsdManagerCallback to) { this.to = to; }
            void discoverServices(int key, android.net.nsd.DiscoveryRequest i) throws android.os.RemoteException { to.onDiscoverServicesFailed(key, NO); }
            void registerService(int key, Object request) throws android.os.RemoteException { to.onRegisterServiceFailed(key, NO); }
            void resolveService(int key, android.net.nsd.NsdServiceInfo i) throws android.os.RemoteException { to.onResolveServiceFailed(key, NO); }
            void registerServiceInfoCallback(int key, android.net.nsd.NsdServiceInfo i) throws android.os.RemoteException {
                to.onServiceInfoCallbackRegistrationFailed(key, NO);
            }
        }
    }

    /** No sensor for fingers or faces, and apps hear that at once. */
    static final class Fingers {
        private static final int NONE = android.hardware.biometrics.BiometricConstants.BIOMETRIC_ERROR_HW_NOT_PRESENT;
        int canAuthenticate(String pkg, int user, int kinds) { return NONE; }
        long authenticate(IBinder token, long operation, int user, android.hardware.biometrics.IBiometricServiceReceiver to,
                String pkg, android.hardware.biometrics.PromptInfo p) throws android.os.RemoteException {
            to.onError(0, NONE, 0);
            return 0;
        }
        List<Object> getSensorProperties(String pkg) { return new ArrayList<>(); }
        long[] getAuthenticatorIds(int user) { return new long[0]; }
    }

    /** Sharing the connection is a matter of anyOS. Without an answer apps wait for seconds. */
    static final class Hotspot implements Services.Fallback {
        void registerTetheringEventCallback(android.net.ITetheringEventCallback c, String pkg) throws android.os.RemoteException {
            android.net.TetheringCallbackStartedParcel p = new android.net.TetheringCallbackStartedParcel();
            p.config = new android.net.TetheringConfigurationParcel();
            p.config.tetherableUsbRegexs = p.config.tetherableWifiRegexs = p.config.tetherableBluetoothRegexs =
                    p.config.legacyDhcpRanges = p.config.provisioningApp = new String[0];
            p.states = new android.net.TetherStatesParcel();
            p.states.availableList = p.states.tetheredList = p.states.localOnlyList = p.states.erroredIfaceList =
                    new android.net.TetheringInterface[0];
            p.states.lastErrorList = new int[0];
            p.tetheredClients = new ArrayList<>();
            c.onCallbackStarted(p);
        }
        @Override public boolean call(java.lang.reflect.Method m, Object[] args) throws Throwable {
            Object last = args == null || args.length == 0 ? null : args[args.length - 1];
            if (!(last instanceof android.net.IIntResultListener)) return false;
            ((android.net.IIntResultListener) last).onResult(android.net.TetheringManager.TETHER_ERROR_UNSUPPORTED);
            return true;
        }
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
        android.view.inputmethod.ImeTracker.Token onStart(String tag, int uid, int type, int origin, int reason, boolean user) {
            return new android.view.inputmethod.ImeTracker.Token(new Binder(), tag);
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
        boolean isWakeLockLevelSupported(int l) { return Awake.kinds(l) != 0; }
        void acquireWakeLock(android.os.IBinder l, int flags, String tag, String pkg, WorkSource w, String history, int display,
                android.os.IWakeLockCallback c) { Awake.acquire(l, flags); }
        void acquireWakeLockAsync(android.os.IBinder l, int flags, String tag, String pkg, WorkSource w, String history) { Awake.acquire(l, flags); }
        void releaseWakeLock(android.os.IBinder l, int flags) { Awake.release(l); }
        void releaseWakeLockAsync(android.os.IBinder l, int flags) { Awake.release(l); }
        boolean isIgnoringBatteryOptimizations(String p) { return true; }
        PowerSaveState getPowerSaveState(int s) { return new PowerSaveState.Builder().build(); }
        float getBrightnessConstraint(int c) { return c == PowerManager.BRIGHTNESS_CONSTRAINT_TYPE_MINIMUM ? 0f : 1f; }
    }

    /** anyOS does not slow down apps to save the battery. */
    static final class Idle {
        boolean isPowerSaveWhitelistApp(String p) { return true; }
        boolean isPowerSaveWhitelistExceptIdleApp(String p) { return true; }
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
        /** The app wanted to show web pages, but this Android has nothing for that. */
        static volatile boolean missed;

        /** Pages run in an isolated process. */
        boolean isMultiProcessEnabled() { return true; }
        android.webkit.WebViewProviderResponse waitForAndGetProvider() {
            android.content.pm.PackageInfo p = Packages.webview();
            missed |= p == null;
            return new android.webkit.WebViewProviderResponse(p, p == null
                    ? android.webkit.WebViewFactory.LIBLOAD_FAILED_LISTING_WEBVIEW_PACKAGES : android.webkit.WebViewFactory.LIBLOAD_SUCCESS);
        }
        android.content.pm.PackageInfo getCurrentWebViewPackage() { return Packages.webview(); }
        String getCurrentWebViewPackageName() { return Packages.webview() == null ? null : Packages.WEBVIEW; }
        android.webkit.WebViewProviderInfo[] getValidWebViewPackages() { return new android.webkit.WebViewProviderInfo[0]; }
        android.webkit.WebViewProviderInfo[] getAllWebViewPackages() { return getValidWebViewPackages(); }
    }

    static final class Storage {
        boolean isCeStorageUnlocked(int u) { return true; }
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
        SyncNotedAppOp noteProxyOperation(int op, android.content.AttributionSource s, boolean a, String m, boolean x, boolean y) {
            return new SyncNotedAppOp(mode(op), op, null, s.getPackageName());
        }
        SyncNotedAppOp startProxyOperation(IBinder b, int op, android.content.AttributionSource s, boolean d, boolean a, String m,
                boolean x, boolean y, int f, int g, int c) { return new SyncNotedAppOp(mode(op), op, null, s.getPackageName()); }
        int checkOperation(int op, int uid, String p) { return mode(op); }
        int checkOperationRaw(int op, int uid, String p, String t) { return mode(op); }
        int checkOperationForDevice(int op, int uid, String p, int device) { return mode(op); }
        int checkOperationRawForDevice(int op, int uid, String p, String t, int device) { return mode(op); }
        SyncNotedAppOp noteOperationForDevice(int op, int uid, String p, String t, int device, boolean a, String m, boolean s) {
            return noteOperation(op, uid, p, t, a, m, s);
        }
        SyncNotedAppOp startOperationForDevice(IBinder b, int op, int uid, String p, String t, int device, boolean d, boolean a,
                String m, boolean s, int f, int c) { return startOperation(b, op, uid, p, t, d, a, m, s, f, c); }
        SyncNotedAppOp noteProxyOperationWithState(int op, android.content.AttributionSourceState s, boolean a, String m,
                boolean x, boolean y) { return new SyncNotedAppOp(mode(op), op, null, s.packageName); }
        SyncNotedAppOp startProxyOperationWithState(IBinder b, int op, android.content.AttributionSourceState s, boolean d,
                boolean a, String m, boolean x, boolean y, int f, int g, int c) {
            return new SyncNotedAppOp(mode(op), op, null, s.packageName);
        }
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
        long getRecommendedTimeoutMillis() { return 0; }
        int getFocusStrokeWidth() { return 4; }
        int getFocusColor() { return 0xff000000; }
    }
    static final class UiMode {
        int getCurrentModeType() { return android.content.res.Configuration.UI_MODE_TYPE_NORMAL; }
        int getNightMode() { return "yes".equals(SystemProperties.get("persist.axe.night")) ? 2 : 1; }
        float getContrast() { return 0f; }
        void setApplicationNightMode(int mode) { Look.night(mode); }
    }
    static final class Policy {
        int getStorageEncryptionStatus(String p, int u) { return 5; }
    }
    static final class Locales {
        LocaleList getApplicationLocales(String p, int u) { return Look.locales(); }
        void setApplicationLocales(String p, int u, LocaleList l, boolean delegate) { Look.locales(l); }
        LocaleList getSystemLocales() { return Look.system(); }
    }
    private Misc() {}
}
