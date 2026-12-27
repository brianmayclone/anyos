package org.anyos.test.asks;

import android.app.Activity;
import android.app.PendingIntent;
import android.content.*;
import android.net.Uri;
import android.os.*;
import android.util.Log;
import android.view.View;
import java.lang.reflect.*;
import java.util.*;
import java.util.concurrent.Executor;

/** Asks every service of Android everything that needs no or only simple arguments. An answer may be
 *  "no" or "none", but a question must not end in an exception that no app expects. */
public class Main extends Activity {
    // They change something, wait for a long time or are there to fail.
    private static final List<String> SKIP = Arrays.asList("finalize", "wait", "notify", "notifyAll", "getClass", "hashCode",
            "toString", "clearApplicationUserData", "reboot", "crash", "clearWallpaper", "clear");
    // Whole services and single questions that are only for programs of the system, or for something
    // a computer with anyOS does not have.
    private static final Set<String> SYSTEM = new HashSet<>(Arrays.asList(
            "app_integrity.getCurrentRuleSet", "appops.getPackagesForOps", "autofill", "batterystats.getBatteryUsageStats",
            "blob_store.waitForIdle", "camera.getCameraIdListNoLazy", "color_display.getNightDisplayCustomEndTime",
            "color_display.getNightDisplayCustomStartTime", "companiondevice", "connectivity.startOrGetTestNetworkManager",
            "content_suggestions.isEnabled", "device_policy.getKeyPairGrants", "device_policy.setKeyPairCertificate",
            "device_policy.setPermissionGrantState", "device_state.getSupportedStates", "display.getMinimumBrightnessCurve",
            "healthconnect.getAllBackupFileNames", "incident.deleteIncidentReports", "ipsec.openUdpEncapsulationSocket",
            "layout_inflater.createView", "layout_inflater.onCreateView", "phone.getImsPrivateUserIdentity",
            "phone.getImsPublicUserIdentities", "phone.getImsRegTechnologyForMmTel", "phone.refreshUiccProfile",
            "phone.resetCarrierKeysForImsiEncryption", "print.getPrintServiceRecommendations", "print.getPrintServices",
            "restrictions.getManifestRestrictions", "satellite", "soundtrigger.createManagerForTestModule",
            "search.triggerSearch", "statusbar.getDisableInfo", "storage.benchmark", "test_network", "usagestats.queryBroadcastResponseStats",
            "user.createGuest", "user.createProfile", "user.createRestrictedProfile", "user.getUserBadgeColor",
            "user.getUserBadgeDarkColor", "user.isCredentialSharableWithParent", "user.isMediaSharedWithParent",
            "wallpaper.hasResourceWallpaper", "wallpaper.setResource", "wifinl80211.notifyCountryCodeChanged",
            "wifiscanner.getAvailableChannels", "window"));
    private int asked, wrong;

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        new Thread(() -> {
            Set<String> names = new TreeSet<>();
            for (Field f : Context.class.getFields()) {
                if (!f.getName().endsWith("_SERVICE") || f.getType() != String.class) continue;
                try { names.add((String) f.get(null)); } catch (IllegalAccessException e) { }
            }
            for (String name : names) {
                if (SYSTEM.contains(name)) continue;
                try {
                    Object service = getSystemService(name);
                    if (service == null) Log.i("ASKS", "NONE " + name); else ask(name, service);
                } catch (Throwable e) { report(name + " itself", e); }
            }
            Log.i("ASKS", asked + " questions, " + (wrong == 0 ? "ASKS_TEST_OK" : "ASKS_TEST_FAILED " + wrong));
        }).start();
    }

    private void ask(String name, Object service) {
        for (Method m : service.getClass().getMethods()) {
            if (SKIP.contains(m.getName()) || m.getDeclaringClass() == Object.class || Modifier.isStatic(m.getModifiers())) continue;
            if (SYSTEM.contains(name + "." + m.getName())) continue;
            Object[] with = arguments(m.getParameterTypes());
            if (with == null) continue;
            asked++; Log.v("ASKS", "ASK " + name + "." + m);
            Thread t = new Thread(() -> {
                Looper.prepare();
                try { m.invoke(service, with); }
                catch (InvocationTargetException e) { report(name + "." + m.getName(), e.getCause()); }
                catch (Throwable e) { report(name + "." + m.getName(), e); }
            });
            t.start();
            try { t.join(3000); } catch (InterruptedException e) { }
            if (t.isAlive()) { wrong++; Log.e("ASKS", "WAITS " + name + "." + m.getName() + " " + Arrays.toString(t.getStackTrace())); }
        }
    }

    private Object[] arguments(Class<?>[] types) {
        Object[] r = new Object[types.length];
        for (int i = 0; i < r.length; i++) {
            Class<?> t = types[i];
            if (t == int.class) r[i] = 0;
            else if (t == long.class) r[i] = 0L;
            else if (t == boolean.class) r[i] = false;
            else if (t == float.class) r[i] = 0f;
            else if (t == String.class) r[i] = getPackageName();
            else if (t == String[].class) r[i] = new String[] {getPackageName()};
            else if (t == int[].class) r[i] = new int[0];
            else if (t == Handler.class) r[i] = new Handler(Looper.getMainLooper());
            else if (t == Looper.class) r[i] = Looper.getMainLooper();
            else if (t == Executor.class) r[i] = (Executor) Runnable::run;
            else if (t == Intent.class) r[i] = new Intent("org.anyos.test.NOTHING");
            else if (t == IntentFilter.class) r[i] = new IntentFilter("org.anyos.test.NOTHING");
            else if (t == PendingIntent.class) r[i] = PendingIntent.getBroadcast(this, 0, new Intent("org.anyos.test.NOTHING"), PendingIntent.FLAG_IMMUTABLE);
            else if (t == ComponentName.class) r[i] = new ComponentName(this, Main.class);
            else if (t == Uri.class) r[i] = Uri.parse("content://media/external/images/media/1");
            else if (t == Bundle.class) r[i] = new Bundle();
            else if (t == IBinder.class) r[i] = new Binder();
            else if (t == Activity.class || t == Context.class) r[i] = this;
            else if (t == View.class) r[i] = getWindow().getDecorView();
            else if (t == List.class) r[i] = new ArrayList<>();
            else if (t == Set.class) r[i] = new HashSet<>();
            else if (t == Map.class) r[i] = new HashMap<>();
            else if (t.isInterface() && !t.getName().startsWith("java.") && !android.os.IInterface.class.isAssignableFrom(t))
                r[i] = Proxy.newProxyInstance(t.getClassLoader(), new Class<?>[] {t}, (p, m, a) ->
                        m.getName().equals("hashCode") ? (Object) System.identityHashCode(p) : m.getName().equals("equals") ? (Object) (p == a[0])
                        : m.getName().equals("toString") ? "listener" : m.getReturnType() == boolean.class ? (Object) false
                        : m.getReturnType() == int.class ? (Object) 0 : null);
            else return null;
        }
        return r;
    }

    /** Refusals are answers: a missing right, a wrong value, something this device does not have. */
    private void report(String what, Throwable e) {
        if (e instanceof SecurityException || e instanceof IllegalArgumentException || e instanceof UnsupportedOperationException
                || e instanceof IllegalStateException || e instanceof android.util.AndroidException || e instanceof java.io.IOException) return;
        wrong++;
        StackTraceElement[] s = e.getStackTrace();
        StringBuilder at = new StringBuilder();
        for (int i = 0; i < Math.min(3, s.length); i++) at.append(" ").append(s[i].getClassName()).append(".").append(s[i].getMethodName());
        Log.e("ASKS", "FAILS " + what + ": " + e + " |" + at);
    }
}
