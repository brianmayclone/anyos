package org.anyos.axe;

import android.app.*;
import android.app.servertransaction.*;
import android.content.*;
import android.content.pm.*;
import android.content.res.CompatibilityInfo;
import android.os.*;
import android.util.Log;
import android.window.ActivityWindowInfo;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/** Activity stack, services, broadcasts and content providers of one app. */
final class Activities {
    enum State { LAUNCHING, RESUMED, PAUSING, STOPPED, DESTROYED }

    static final class Record {
        final IBinder token;
        final ActivityInfo info;
        Intent intent;
        IBinder resultTo;
        String resultWho;
        int request = -1, resultCode;
        Intent resultData;
        ArrayList<ResultInfo> results;
        State state = State.LAUNCHING;
        boolean finishing;
        Bundle saved;
        ActivityOptions options;
        /** In the services that all apps share: who asked for it, and where the result goes. */
        Gate.Client caller;
        String callerClass;
        IBinder reply;
        int orientation, launches;
        /** What it was started with or told since. */
        android.content.res.Configuration config;
        long launched;
        /** The process it runs in, null for the first one. */
        final String process;
        final IBinder assist = new Binder(), shareable = new Binder();
        Record(ActivityInfo info, Intent intent) {
            this.info = info;
            this.intent = intent;
            orientation = info.screenOrientation;
            process = info.processName.equals(Packages.app.processName) ? null : info.processName;
            token = Host.token();
            synchronized (tokens) { tokens.put(token, new java.lang.ref.WeakReference<>(this)); }
        }
    }
    // Android does not restart an activity whose name is a Java object of the same
    // process: it takes it for one inside another activity.
    private static final java.util.WeakHashMap<IBinder, java.lang.ref.WeakReference<Record>> tokens = new java.util.WeakHashMap<>();

    static final ArrayList<Record> stack = new ArrayList<>();
    static IApplicationThread thread;
    static Handler main;
    static final int TASK = 1;
    private static IActivityClientController controller;

    static void install() {
        Services.add("android.app.IActivityManager", new ActivityManagerService());
        Services.add("android.app.IActivityTaskManager", new TaskService());
        Services.add("android.accounts.IAccountManager", new Accounts.Local());
        Services.add("android.app.IActivityClientController", Processes.first() ? new Client() : new Remote());
        controller = Services.local(IActivityClientController.class);
    }

    static Record find(IBinder token) {
        synchronized (tokens) {
            java.lang.ref.WeakReference<Record> r = token == null ? null : tokens.get(token);
            return r == null ? null : r.get();
        }
    }
    static synchronized Record top() {
        for (int i = stack.size(); --i >= 0;) if (!stack.get(i).finishing) return stack.get(i);
        return null;
    }

    private static Record root() {
        for (Record r : stack) if (!r.finishing) return r;
        return null;
    }
    /** Another app that waits for one of them learns that nothing comes. */
    private static void finishAll() {
        for (Record r : stack) {
            if (!r.finishing && r.reply != null) result(r, Activity.RESULT_CANCELED, null);
            r.finishing = true;
        }
    }

    private static void bind() throws RemoteException {
        ArrayList<ProviderInfo> providers = new ArrayList<>();
        for (PackageParser.Provider p : Packages.pkg.providers)
            if (Packages.enabled(p.info) && p.info.processName.equals(Processes.name())) providers.add(p.info);
        providers.sort((a, b) -> Integer.compare(b.initOrder, a.initOrder));
        long now = SystemClock.elapsedRealtime();
        thread.bindApplication(Processes.name(), Packages.code(), null, null, false,
                ProviderInfoList.fromList(providers), null, null, null, null, null, 0, false, false,
                false, false, Display.configuration(), CompatibilityInfo.DEFAULT_COMPATIBILITY_INFO,
                new HashMap<String, IBinder>(), new Bundle(), Build.SERIAL, null, null, Compat.disabled(Packages.app.targetSdkVersion), null,
                now, SystemClock.uptimeMillis());
    }

    static void run(Record r, ActivityLifecycleItem state, ClientTransactionItem... items) {
        try {
            ClientTransaction t = ClientTransaction.obtain(thread);
            for (ClientTransactionItem i : items) t.addTransactionItem(i);
            if (state != null) t.addTransactionItem(state);
            IApplicationThread to = r.process == null ? thread : Processes.existing(r.process);
            if (to != null) to.scheduleTransaction(t);
        } catch (RemoteException e) {
            if (r.process == null) throw e.rethrowAsRuntimeException();
            Log.i("AXE", "process of " + r.info.name + " ended");
        }
    }

    private static List<com.android.internal.content.ReferrerIntent> referrers(Intent i) {
        return new ArrayList<>(Arrays.asList(new com.android.internal.content.ReferrerIntent(i, Packages.app.packageName)));
    }

    private static void launch(Record r) {
        // An activity of another process that ends the app is there to restart it.
        if (!Partner.inside()) Host.restart(r.process != null, Main.width, Main.height, r.process != null ? Restart.pack(r.intent) : null);
        long now = SystemClock.uptimeMillis();
        r.launches = now - r.launched < 60000 ? r.launches + 1 : 1;
        r.launched = now;
        r.state = State.RESUMED;
        ArrayList<ResultInfo> results = r.results;
        r.results = null;
        r.config = Display.configuration();
        run(r, ResumeActivityItem.obtain(r.token, true, false), LaunchActivityItem.obtain(r.token, r.intent, System.identityHashCode(r),
                r.info, r.config, new android.content.res.Configuration(), 0, Packages.app.packageName, null,
                ActivityManager.PROCESS_STATE_TOP, r.saved, null, results, null, r.options == null ? null : r.options.getSceneTransitionInfo(), true, null,
                r.assist, r.process == null ? controller : null, r.shareable, false, null, new Binder(), new ActivityWindowInfo()));
    }

    /** Bring the top record to the foreground and stop the ones it covers. */
    static synchronized void settle() {
        if (Closing.begun()) return;
        Record top = top();
        if (foremost != top) foremost(null);
        for (Record r : new ArrayList<>(stack)) {
            if (r == top) continue;
            if (r.finishing) {
                if (r.state != State.DESTROYED) {
                    r.state = State.DESTROYED;
                    run(r, DestroyActivityItem.obtain(r.token, true, 0));
                }
                stack.remove(r);
            } else if (r.state == State.RESUMED) {
                r.state = State.PAUSING;
                run(r, PauseActivityItem.obtain(r.token, false, true, 0, false, false));
            }
        }
        if (top == null && Gate.here()) { Screen.hide(); return; }
        if (top == null) {
            main.postDelayed(() -> { if (top() == null) quit(0); }, 300);
            return;
        }
        if (Gate.here() && !Screen.shown()) { Screen.expect(); return; }
        shape(top.orientation, top);
        // It continues when the process is there.
        if (top.process != null && Processes.thread(top.process) == null) return;
        Host.front(top.process == null ? 0 : Processes.number(top.process));
        if (top.state == State.LAUNCHING) launch(top);
        else if (top.state != State.RESUMED || top.results != null) {
            ArrayList<ClientTransactionItem> items = new ArrayList<>();
            android.content.res.Configuration now = Display.configuration();
            now.seq = configSeq;
            if (anew(top, now) != 0) items.add(relaunch(top, now));
            if (top.results != null) items.add(ActivityResultItem.obtain(top.token, top.results));
            top.results = null;
            top.state = State.RESUMED;
            run(top, ResumeActivityItem.obtain(top.token, true, false), items.toArray(new ClientTransactionItem[0]));
        }
        if (focused) foremost(top);
        main.removeCallbacks(stopHidden);
        main.postDelayed(stopHidden, 400);
        Windows.refresh();
    }

    private static final Runnable stopHidden = () -> {
        synchronized (Activities.class) {
            Record top = top();
            if (top == null || transparent(top.info)) return;
            for (Record r : stack) if (r != top && r.state == State.PAUSING) {
                r.state = State.STOPPED;
                run(r, StopActivityItem.obtain(r.token, 0));
            }
        }
    };

    /** Another process is ready for its activities. */
    static void attached() {
        Record top = top();
        if (top != null && top.process != null && top.state == State.LAUNCHING) settle();
    }

    private static void giveUp(Record r) {
        r.finishing = true;
        r.state = State.DESTROYED;
        result(r, Activity.RESULT_CANCELED, null);
    }
    /** Pass on what an activity ends with. */
    private static void result(Record r, int code, Intent data) {
        if (r.reply != null) {
            Partner.Reply.send(r.reply, code, data);
            r.reply = null;
            return;
        }
        Record to = find(r.resultTo);
        if (to == null || r.request < 0) return;
        if (to.results == null) to.results = new ArrayList<>();
        to.results.add(new ResultInfo(r.resultWho, r.request, code, data));
    }

    /** In the services: an app asks for an activity. One app at a time has the window. */
    static boolean serve(ActivityInfo info, Intent intent, Gate.Client c, String from, IBinder reply) {
        intent = new Intent(intent);
        intent.setSelector(null);
        intent.setComponent(info.getComponentName());
        intent.setFlags(0);  // They would be about the window of somebody else.
        synchronized (Activities.class) {
            for (Record o : stack) if (!o.finishing && o.caller != null && o.caller.uid != c.uid) return false;
            Record r = new Record(info, intent);
            r.caller = c;
            r.callerClass = from;
            r.reply = reply;
            stack.add(r);
        }
        Log.i("AXE", "AXE_ACTIVITY " + name(info) + " for " + c.info.packageName);
        main.post(Activities::settle);
        return true;
    }
    /** In the services: end what is shown for this app, or everything. */
    static void dismiss(Gate.Client c) {
        synchronized (Activities.class) {
            boolean other = false;
            for (Record r : stack) {
                if (r.caller != null) other = c != null && r.caller.uid != c.uid;
                if (other || r.finishing) continue;
                r.finishing = true;
                result(r, Activity.RESULT_CANCELED, null);
            }
        }
        main.post(Activities::settle);
    }

    /** A process ended. Its activities start again, as on a device, unless they keep failing. */
    static void lost(String process) {
        synchronized (Activities.class) {
            boolean any = false;
            for (Record r : new ArrayList<>(stack)) {
                if (!process.equals(r.process)) continue;
                any = true;
                if (r.finishing) stack.remove(r);
                else if (r.launches < 3) { r.state = State.LAUNCHING; if (r == foremost) foremost = null; }
                else giveUp(r);
            }
            if (!any) return;
        }
        settle();
    }

    /** Requests of activities in other processes. */
    static Bundle client(String process, String what, IBinder token, Bundle b) {
        Bundle out = new Bundle();
        Client c = new Client();
        if (what.equals("crash")) {
            synchronized (Activities.class) {
                Record top = top();
                if (top != null && process.equals(top.process)) giveUp(top);
                if (top() == null) Host.send(Host.FAILED, b.getString("text"));
            }
            return out;
        }
        Record r = find(token);
        if (r == null || !process.equals(r.process)) return out;
        switch (what) {
            case "resumed": c.activityResumed(token, false); break;
            case "stopped": r.saved = b.getBundle("state"); break;
            case "finish": c.finishActivity(token, b.getInt("code"), b.getParcelable("data", Intent.class), b.getInt("task")); break;
            case "affinity": c.finishActivityAffinity(token); break;
            case "orientation": c.setRequestedOrientation(token, b.getInt("value")); break;
            case "state":
                out.putInt("orientation", r.orientation);
                out.putBoolean("top", r == top());
                out.putBoolean("visible", !r.finishing);
                out.putBoolean("last", c.last());
                out.putParcelable("caller", c.getCallingActivity(token));
                out.putString("from", c.getLaunchedFromPackage(token));
                out.putInt("uid", c.getLaunchedFromUid(token));
                break;
        }
        return out;
    }

    /** An activity was in front. */
    private static volatile boolean shown;

    /** This process cannot go on. The window ends only if nothing else is left. */
    static void failed(String text) {
        if (Processes.first()) {
            // The user is done with it. An error while it cleans up is no news.
            if (shown && (Closing.begun() || top() == null)) quit(0);
            Host.send(Host.FAILED, Misc.WebViews.missed ? Host.NO_WEB_VIEW : text);
            return;
        }
        Bundle b = new Bundle();
        b.putString("text", text);
        Processes.client("crash", null, b);
    }

    static boolean transparent(ActivityInfo info) {
        android.content.res.TypedArray a = null;
        try {
            android.content.res.Resources res = ActivityThread.currentActivityThread().getApplication().getResources();
            android.content.res.Resources.Theme theme = res.newTheme();
            theme.applyStyle(info.getThemeResource(), true);
            a = theme.obtainStyledAttributes(com.android.internal.R.styleable.Window);
            return ActivityInfo.isTranslucentOrFloating(a);
        } catch (RuntimeException e) {
            return false;
        } finally {
            if (a != null) a.recycle();
        }
    }

    /** 1 landscape, -1 portrait, 0 any. */
    static int shape(int orientation) {
        switch (orientation) {
            case ActivityInfo.SCREEN_ORIENTATION_LANDSCAPE:
            case ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE:
            case ActivityInfo.SCREEN_ORIENTATION_REVERSE_LANDSCAPE:
            case ActivityInfo.SCREEN_ORIENTATION_USER_LANDSCAPE: return 1;
            case ActivityInfo.SCREEN_ORIENTATION_PORTRAIT:
            case ActivityInfo.SCREEN_ORIENTATION_SENSOR_PORTRAIT:
            case ActivityInfo.SCREEN_ORIENTATION_REVERSE_PORTRAIT:
            case ActivityInfo.SCREEN_ORIENTATION_USER_PORTRAIT: return -1;
            default: return 0;
        }
    }
    private static int shape;
    static void shape(ActivityInfo first) { shape(first.screenOrientation, null); }

    /** Ask the desktop once for each change, so that the user may still resize the window. */
    private static void shape(int orientation, Record r) {
        int next = shape(orientation);
        if (r != null && transparent(r.info)) return;
        if (next == 0 || next == shape) return;
        if (shape == 0 && next < 0 && Main.width <= Main.height) { shape = next; return; }
        shape = next;
        Host.send(Host.ORIENTATION, next > 0 ? "wide" : "tall");
    }

    static void quit(int status) {
        Log.i("AXE", "AXE_EXIT " + status);
        Host.restart(false, 0, 0, null);
        Runtime.getRuntime().halt(status);
    }

    /** Give the app a chance to save before the window closes. */
    static void close() {
        if (Gate.here()) { main.post(() -> dismiss(null)); return; }
        Closing.begin();
    }

    static void focus(boolean on) {
        main.post(() -> {
            synchronized (Activities.class) {
                focused = on;
                Record top = top();
                foremost(on && top != null && top.state == State.RESUMED ? top : null);
            }
        });
    }

    /** The window has the focus. A new one gets it. */
    private static boolean focused = true;
    /** The activity that was told it is the one the user works with. Some show nothing before. */
    private static Record foremost;
    private static void foremost(Record r) {
        if (r == foremost) return;
        if (foremost != null && foremost.state != State.DESTROYED) run(foremost, null, TopResumedActivityChangeItem.obtain(foremost.token, false));
        foremost = r;
        if (r != null) run(r, null, TopResumedActivityChangeItem.obtain(r.token, true));
    }

    /** Changes that need a new start of the activity: another language or look that it does not handle itself. */
    private static int anew(Record r, android.content.res.Configuration c) {
        return r.config.diff(c) & ~r.info.getRealConfigChanged()
                & (ActivityInfo.CONFIG_LOCALE | ActivityInfo.CONFIG_LAYOUT_DIRECTION | ActivityInfo.CONFIG_UI_MODE);
    }
    private static ClientTransactionItem relaunch(Record r, android.content.res.Configuration c) {
        int changes = anew(r, c);
        r.config = c;
        return android.app.servertransaction.ActivityRelaunchItem.obtain(r.token, null, null, changes,
                new android.util.MergedConfiguration(c, new android.content.res.Configuration()), false, new ActivityWindowInfo());
    }

    /** The size of the window, the language or the look is another one. */
    static void reconfigured() {
        android.content.res.Configuration c = Display.configuration();
        c.seq = ++configSeq;
        try {
            ClientTransaction t = ClientTransaction.obtain(thread);
            t.addTransactionItem(ConfigurationChangeItem.obtain(c, 0));
            thread.scheduleTransaction(t);
            synchronized (Activities.class) {
                for (Record r : stack) if (r.state != State.LAUNCHING && r.state != State.DESTROYED) {
                    int handled = r.info.getRealConfigChanged() | ActivityInfo.CONFIG_WINDOW_CONFIGURATION;
                    if (r == top()) Log.i("AXE", "resize handled=" + Integer.toHexString(handled));
                    if (anew(r, c) == 0) {
                        r.config = c;
                        run(r, null, ActivityConfigurationChangeItem.obtain(r.token, new android.content.res.Configuration(c), new ActivityWindowInfo()));
                    } else if (r.state == State.RESUMED) {
                        run(r, ResumeActivityItem.obtain(r.token, false, false), relaunch(r, c));
                    }  // Others follow when they come to the front.
                }
            }
        } catch (RemoteException e) {
            throw e.rethrowAsRuntimeException();
        }
    }
    private static int configSeq = 1;

    /** An alias shares the class and instances of its target. */
    private static String name(ActivityInfo i) { return i.targetActivity != null ? i.targetActivity : i.name; }

    static int start(Intent intent, String type, IBinder resultTo, String who, int request, Bundle options) {
        intent = new Intent(intent);
        if (!Processes.first()) return Processes.activity(intent, type, resultTo, who, request);
        // Only what the user sees may open windows.
        if (Wake.unseen()) return ActivityManager.START_ABORTED;
        List<ResolveInfo> found = Packages.activities(intent, type);
        Record source = find(resultTo);
        if ("android.content.pm.action.REQUEST_PERMISSIONS".equals(intent.getAction())) {
            deny(source, who, request, intent);
            return ActivityManager.START_SUCCESS;
        }
        if (found.isEmpty() && Partner.activity(intent, type, source, who, request)) return ActivityManager.START_SUCCESS;
        if (found.isEmpty()) return External.start(source, who, request, intent, type);
        ActivityInfo info = found.get(0).activityInfo;
        intent.setComponent(info.getComponentName());
        Record r = new Record(info, intent);
        int flags = intent.getFlags();
        synchronized (Activities.class) {
            boolean multiple = info.launchMode != ActivityInfo.LAUNCH_MULTIPLE;
            Record existing = null;
            for (Record o : stack) if (!o.finishing && name(o.info).equals(name(info))) existing = o;
            boolean clear = (flags & Intent.FLAG_ACTIVITY_CLEAR_TASK) != 0 && (flags & Intent.FLAG_ACTIVITY_NEW_TASK) != 0;
            if (clear) {
                finishAll();
                existing = null;
            }
            boolean atTop = existing != null && existing == top();
            boolean single = info.launchMode == ActivityInfo.LAUNCH_SINGLE_TOP
                    || (flags & Intent.FLAG_ACTIVITY_SINGLE_TOP) != 0;
            boolean unique = info.launchMode == ActivityInfo.LAUNCH_SINGLE_TASK
                    || info.launchMode == ActivityInfo.LAUNCH_SINGLE_INSTANCE;
            if (existing != null && ((atTop && single) || unique
                    || ((flags & Intent.FLAG_ACTIVITY_CLEAR_TOP) != 0 && single))) {
                for (int i = stack.indexOf(existing) + 1; i < stack.size(); i++) stack.get(i).finishing = true;
                existing.intent = intent;
                run(existing, null, NewIntentItem.obtain(existing.token, referrers(intent), atTop));
                main.post(Activities::settle);
                return ActivityManager.START_DELIVERED_TO_TOP;
            }
            if (existing != null && (flags & Intent.FLAG_ACTIVITY_CLEAR_TOP) != 0)
                for (int i = stack.indexOf(existing); i < stack.size(); i++) stack.get(i).finishing = true;
            if (existing != null && (flags & Intent.FLAG_ACTIVITY_REORDER_TO_FRONT) != 0) {
                stack.remove(existing);
                stack.add(existing);
                existing.intent = intent;
                run(existing, null, NewIntentItem.obtain(existing.token, referrers(intent), false));
                main.post(Activities::settle);
                return ActivityManager.START_SUCCESS;
            }
            if (request >= 0) { r.resultTo = resultTo; r.resultWho = who; r.request = request; }
            if (source != null && (flags & Intent.FLAG_ACTIVITY_FORWARD_RESULT) != 0) {
                r.resultTo = source.resultTo; r.resultWho = source.resultWho; r.request = source.request;
                r.reply = source.reply; r.caller = source.caller; r.callerClass = source.callerClass;
                source.resultTo = source.reply = null;
            }
            // Transitions run in the window manager. Keep the bundle readable
            // without promising an animation.
            r.options = null;
            stack.add(r);
        }
        Log.i("AXE", "AXE_ACTIVITY " + name(info));
        if (!Partner.inside()) Host.restart(true, Main.width, Main.height, Restart.pack(intent));
        main.post(Activities::settle);
        return ActivityManager.START_SUCCESS;
    }

    static void deny(Record source, String who, int request, Intent intent) {
        String[] names = intent.getStringArrayExtra("android.content.pm.extra.REQUEST_PERMISSIONS_NAMES");
        if (Wireless.meant(names)) Wireless.ask(names, () -> answer(source, who, request, names));
        else answer(source, who, request, names);
    }
    private static void answer(Record source, String who, int request, String[] names) {
        int[] results = new int[names == null ? 0 : names.length];
        for (int i = 0; i < results.length; i++)
            results[i] = Packages.granted.contains(names[i]) ? 0 : PackageManager.PERMISSION_DENIED;
        if (names != null && !Wireless.meant(names)) Permissions.explain(names);
        Intent reply = new Intent().putExtra("android.content.pm.extra.REQUEST_PERMISSIONS_NAMES", names)
                .putExtra("android.content.pm.extra.REQUEST_PERMISSIONS_RESULTS", results);
        deliver(source, who, request, Activity.RESULT_OK, reply);
    }

    static synchronized void deliver(Record to, String who, int request, int code, Intent data) {
        if (to == null || request < 0) return;
        if (to.results == null) to.results = new ArrayList<>();
        to.results.add(new ResultInfo(who, request, code, data));
        main.postDelayed(Activities::settle, breath());
    }

    private static final int QUICK = 8;
    private static final long[] answered = new long[QUICK];
    private static int answers;

    /**
     * Some apps ask again whenever they are refused. On a phone a page of
     * Android is in between, here the answer comes at once. Nobody chooses
     * eight times in two seconds, so such an app has to wait a little.
     */
    private static long breath() {
        long now = android.os.SystemClock.uptimeMillis(), before = answered[answers % QUICK];
        answered[answers++ % QUICK] = now;
        return before != 0 && now - before < 2000 ? 1000 : 0;
    }

    static final class Client {
        void activityIdle(IBinder t, android.content.res.Configuration c, boolean stop) { Log.i("AXE", "AXE_IDLE"); }
        void activityLocalRelaunch(IBinder t) {}
        void activityRelaunched(IBinder t) {}
        void activityResumed(IBinder t, boolean split) {
            shown = true;
            Host.send(Host.READY, find(t).info.name);
            Host.describe();
        }
        void activityStopped(IBinder t, Bundle state, PersistableBundle p, CharSequence d) { find(t).saved = state; }
        boolean finishActivity(IBinder t, int code, Intent data, int task) {
            Record r = find(t);
            synchronized (Activities.class) {
                if (r == null || r.finishing) return true;
                // Only the first activity takes the others with it, unless all are meant.
                boolean all = task == Activity.FINISH_TASK_WITH_ACTIVITY
                        || task == Activity.FINISH_TASK_WITH_ROOT_ACTIVITY && r == root();
                r.finishing = true;
                result(r, code, data);
                if (all) finishAll();
            }
            main.post(Activities::settle);
            return true;
        }
        boolean finishActivityAffinity(IBinder t) {
            synchronized (Activities.class) { finishAll(); }
            main.post(Activities::settle);
            return true;
        }
        boolean moveActivityTaskToBack(IBinder t, boolean nonRoot) { return true; }
        boolean navigateUpTo(IBinder t, Intent dest, String type, int code, Intent data) {
            finishActivity(t, code, data, 0);
            return true;
        }
        boolean shouldUpRecreateTask(IBinder t, String affinity) { return false; }
        boolean isTopOfTask(IBinder t) { return find(t) == top(); }
        boolean willActivityBeVisible(IBinder t) { return find(t) != null && !find(t).finishing; }
        int getTaskForActivity(IBinder t, boolean root) { return TASK; }
        int getDisplayId(IBinder t) { return 0; }
        ComponentName getCallingActivity(IBinder t) {
            Record r = find(t), to = r == null ? null : find(r.resultTo);
            if (r != null && r.reply != null) return new ComponentName(r.caller.info.packageName, String.valueOf(r.callerClass));
            return to == null ? null : to.info.getComponentName();
        }
        String getCallingPackage(IBinder t) {
            ComponentName n = getCallingActivity(t);
            return n == null ? null : n.getPackageName();
        }
        private Gate.Client caller(IBinder t) {
            Record r = find(t);
            return r == null ? null : r.caller;
        }
        int getLaunchedFromUid(IBinder t) { return caller(t) == null ? Packages.app.uid : caller(t).uid; }
        String getLaunchedFromPackage(IBinder t) {
            return caller(t) == null ? Packages.app.packageName : caller(t).info.packageName;
        }
        void setRequestedOrientation(IBinder t, int o) {
            Record r = find(t);
            if (r == null || r.orientation == o) return;
            r.orientation = o;
            if (r == top()) shape(o, r);
        }
        int getRequestedOrientation(IBinder t) { return find(t) == null ? -1 : find(t).orientation; }
        void setTaskDescription(IBinder t, ActivityManager.TaskDescription d) {
            if (d != null && d.getLabel() != null) Host.send(Host.TITLE, d.getLabel());
        }
        boolean convertToTranslucent(IBinder t, Bundle b) { return true; }
        void onBackPressed(IBinder t, IRequestFinishCallback c) throws RemoteException {
            // The last activity of a desktop window stays open.
            if (!last() || Partner.inside()) c.requestFinish();
        }
        boolean last() {
            int live = 0;
            synchronized (Activities.class) { for (Record o : stack) if (!o.finishing) live++; }
            return live <= 1;
        }
    }

    /** The same for a further process: the first one keeps the activities. */
    static final class Remote {
        private static Bundle state(IBinder t) { return Processes.client("state", t, null); }
        void activityIdle(IBinder t, android.content.res.Configuration c, boolean stop) { Log.i("AXE", "AXE_IDLE"); }
        void activityLocalRelaunch(IBinder t) {}
        void activityRelaunched(IBinder t) {}
        void activityResumed(IBinder t, boolean split) { Processes.client("resumed", t, null); }
        void activityStopped(IBinder t, Bundle state, PersistableBundle p, CharSequence d) {
            Bundle b = new Bundle();
            b.putBundle("state", state);
            Processes.client("stopped", t, b);
        }
        boolean finishActivity(IBinder t, int code, Intent data, int task) {
            Bundle b = new Bundle();
            b.putInt("code", code);
            b.putParcelable("data", data);
            b.putInt("task", task);
            Processes.client("finish", t, b);
            return true;
        }
        boolean finishActivityAffinity(IBinder t) { Processes.client("affinity", t, null); return true; }
        boolean moveActivityTaskToBack(IBinder t, boolean nonRoot) { return true; }
        boolean navigateUpTo(IBinder t, Intent dest, String type, int code, Intent data) { return finishActivity(t, code, data, 0); }
        boolean shouldUpRecreateTask(IBinder t, String affinity) { return false; }
        boolean isTopOfTask(IBinder t) { return state(t).getBoolean("top"); }
        boolean willActivityBeVisible(IBinder t) { return state(t).getBoolean("visible"); }
        int getTaskForActivity(IBinder t, boolean root) { return TASK; }
        int getDisplayId(IBinder t) { return 0; }
        ComponentName getCallingActivity(IBinder t) { return state(t).getParcelable("caller", ComponentName.class); }
        String getCallingPackage(IBinder t) {
            ComponentName n = getCallingActivity(t);
            return n == null ? null : n.getPackageName();
        }
        int getLaunchedFromUid(IBinder t) { return state(t).getInt("uid", Packages.app.uid); }
        String getLaunchedFromPackage(IBinder t) { return state(t).getString("from", Packages.app.packageName); }
        void setRequestedOrientation(IBinder t, int o) {
            Bundle b = new Bundle();
            b.putInt("value", o);
            Processes.client("orientation", t, b);
        }
        int getRequestedOrientation(IBinder t) { return state(t).getInt("orientation", -1); }
        void setTaskDescription(IBinder t, ActivityManager.TaskDescription d) {
            if (d != null && d.getLabel() != null) Host.send(Host.TITLE, d.getLabel());
        }
        boolean convertToTranslucent(IBinder t, Bundle b) { return true; }
        void onBackPressed(IBinder t, IRequestFinishCallback c) throws RemoteException {
            if (!state(t).getBoolean("last") || Partner.inside()) c.requestFinish();
        }
    }

    static final class TaskService {
        IActivityClientController getActivityClientController() { return controller; }
        android.graphics.Point getAppTaskThumbnailSize() { return new android.graphics.Point(256, 256); }
        int startActivity(IApplicationThread c, String pkg, String feature, Intent i, String type, IBinder to,
                String who, int request, int flags, ProfilerInfo p, Bundle o) {
            return start(i, type, to, who, request, o);
        }
        int startActivityAsUser(IApplicationThread c, String pkg, String feature, Intent i, String type, IBinder to,
                String who, int request, int flags, ProfilerInfo p, Bundle o, int user) {
            return start(i, type, to, who, request, o);
        }
        int startActivities(IApplicationThread c, String pkg, String feature, Intent[] list, String[] types,
                IBinder to, Bundle o, int user) {
            for (int i = 0; i < list.length; i++) start(list[i], types == null ? null : types[i], to, null, -1, o);
            return ActivityManager.START_SUCCESS;
        }
        int startActivityIntentSender(IApplicationThread c, IIntentSender s, IBinder allow, Intent fill, String type,
                IBinder to, String who, int request, int mask, int flags, Bundle o) {
            return s instanceof Pending ? ((Pending) s).start(fill, to, who, request)
                    : Partner.start(s, fill, find(to), who, request) ? ActivityManager.START_SUCCESS : ActivityManager.START_CANCELED;
        }
        List<ActivityManager.RunningTaskInfo> getTasks(int n, boolean f, boolean e, int d) {
            ActivityManager.RunningTaskInfo t = new ActivityManager.RunningTaskInfo();
            Record top = top();
            t.taskId = t.id = TASK;
            t.numActivities = stack.size();
            if (top != null) {
                t.topActivity = top.info.getComponentName();
                t.baseActivity = stack.get(0).info.getComponentName();
                t.baseIntent = stack.get(0).intent;
            }
            return new ArrayList<>(Arrays.asList(t));
        }
        ParceledListSlice getRecentTasks(int n, int flags, int user) { return ParceledListSlice.emptyList(); }
        List<IBinder> getAppTasks(String pkg) { return new ArrayList<>(); }
        ConfigurationInfo getDeviceConfigurationInfo() {
            ConfigurationInfo c = new ConfigurationInfo();
            c.reqGlEsVersion = 0x20000;
            c.reqTouchScreen = android.content.res.Configuration.TOUCHSCREEN_FINGER;
            c.reqKeyboardType = android.content.res.Configuration.KEYBOARD_QWERTY;
            return c;
        }
        int getLockTaskModeState() { return 0; }
    }

    /** A PendingIntent owned by this process. */
    static final class Pending extends IIntentSender.Stub {
        final int kind, flags;
        final Intent[] intents;
        final String[] types;
        boolean cancelled;
        int request;
        Pending(int kind, Intent[] i, String[] t, int flags) { this.kind = kind; intents = i; types = t; this.flags = flags; }
        @Override public boolean onTransact(int code, android.os.Parcel p, android.os.Parcel reply, int flags) throws RemoteException {
            return Creator.answer(this, code, p) || super.onTransact(code, p, reply, flags);
        }
        /** The activity it stands for, or null. It stays valid. */
        Intent window() {
            return cancelled || kind != ActivityManager.INTENT_SENDER_ACTIVITY ? null : new Intent(intents[intents.length - 1]);
        }
        /** The activity it stands for, or null. */
        Intent activity(Intent fill) {
            if (cancelled || kind != ActivityManager.INTENT_SENDER_ACTIVITY) return null;
            Intent i = new Intent(intents[intents.length - 1]);
            if (fill != null && (flags & PendingIntent.FLAG_IMMUTABLE) == 0) i.fillIn(fill, 0);
            if ((flags & PendingIntent.FLAG_ONE_SHOT) != 0) cancelled = true;
            return i;
        }
        int start(Intent fill, IBinder to, String who, int request) {
            Intent i = new Intent(intents[intents.length - 1]);
            if (fill != null && (flags & PendingIntent.FLAG_IMMUTABLE) == 0) i.fillIn(fill, 0);
            return Activities.start(i, types == null ? null : types[types.length - 1], to, who, request, null);
        }
        int fire(Intent fill, IIntentReceiver done) {
            if (cancelled) return ActivityManager.START_CANCELED;
            Intent i = new Intent(intents[intents.length - 1]);
            if (fill != null && (flags & PendingIntent.FLAG_IMMUTABLE) == 0) i.fillIn(fill, 0);
            if ((flags & PendingIntent.FLAG_ONE_SHOT) != 0) cancelled = true;
            switch (kind) {
                case ActivityManager.INTENT_SENDER_ACTIVITY: Activities.start(i, null, null, null, -1, null); break;
                case ActivityManager.INTENT_SENDER_BROADCAST: Components.broadcast(i, null, 0, null, null, false); break;
                default: Components.startService(i, kind == ActivityManager.INTENT_SENDER_FOREGROUND_SERVICE);
            }
            if (done != null) try { done.performReceive(i, 0, null, null, false, false, 0); } catch (RemoteException e) { /* local */ }
            return 0;
        }
        @Override public void send(int code, Intent i, String type, IBinder allow, IIntentReceiver done, String perm, Bundle o) {
            fire(i, done);
        }
    }

    /** Start with the main window, or with documents that are opened or shared. */
    static void begin(List<android.net.Uri> documents, boolean share) {
        if (!documents.isEmpty()) {
            Intent view = share ? Documents.share(documents) : Documents.view(documents.get(0));
            if (view != null) {
                start(view, view.getType(), null, null, -1, null);
                return;
            }
            Log.w("AXE", "AXE_NO_VIEWER");
            Host.send(Host.TOAST, "This app cannot open the file.");
        }
        synchronized (Activities.class) {
            // It already runs and stays as it is.
            if (!stack.isEmpty()) return;
        }
        ActivityInfo first = Packages.launcher();
        if (first == null && Packages.reset()) first = Packages.launcher();
        if (first == null) throw new IllegalStateException("The app has no window");
        start(new Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK).setComponent(first.getComponentName()), null, null, null, -1, null);
    }

    static final class ActivityManagerService {
        private final List<Pending> pending = new ArrayList<>();

        void attachApplication(IApplicationThread t, long seq) throws RemoteException {
            thread = t;
            main = new Handler(Looper.getMainLooper());
            bind();
            if (!Processes.first()) { Processes.attached(); return; }
            if (System.getenv("AXE_GATE_FD") != null) main.post(Gate::open);  // once the application is there
            // The desktop passes a document to begin with.
            else if (System.getenv("AXE_OPEN") != null) Documents.expect("share".equals(System.getenv("AXE_OPEN")));
            else if (System.getenv("AXE_NOTICE") != null) Notices.begin(System.getenv("AXE_NOTICE"));
            else if (!Wake.unseen() && !Restart.begin()) begin(java.util.Collections.emptyList(), false);
            main.post(Wake::begin);
        }
        void finishAttachApplication(long seq) {}
        void handleApplicationCrash(IBinder app, ApplicationErrorReport.ParcelableCrashInfo c) {
            Log.e("AXE", "AXE_CRASH " + c.exceptionClassName + ": " + c.exceptionMessage + " at "
                    + c.throwClassName + "." + c.throwMethodName);
            String text = c.exceptionClassName + ": " + c.exceptionMessage;
            failed(text);
            quit(71);
        }
        int checkPermission(String p, int pid, int uid) {
            if (Partner.inside() && uid != Packages.app.uid && Gate.client(uid) != null) return Gate.granted(uid, p) ? 0 : -1;
            return uid == 0 || uid == 1000 && uid != Packages.app.uid || Packages.granted.contains(p) ? 0 : -1;
        }
        int startActivityWithFeature(IApplicationThread c, String pkg, String feature, Intent i, String type, IBinder to,
                String who, int request, int flags, ProfilerInfo p, Bundle o) { return start(i, type, to, who, request, o); }
        Intent registerReceiverWithFeature(IApplicationThread c, String pkg, String feature, String id,
                IIntentReceiver r, IntentFilter f, String perm, int user, int flags) {
            return Components.register(r, f);
        }
        void unregisterReceiver(IIntentReceiver r) { Components.unregister(r); }
        int broadcastIntentWithFeature(IApplicationThread c, String feature, Intent i, String type, IIntentReceiver done,
                int code, String data, Bundle extras, String[] p, String[] ep, String[] epk, int op, Bundle o,
                boolean ordered, boolean sticky, int user) {
            Components.broadcast(i, done, code, data, extras, ordered);
            return ActivityManager.BROADCAST_SUCCESS;
        }
        void finishReceiver(IBinder who, int code, String data, Bundle m, boolean abort, int flags) {
            Components.finishReceiver(who, code, data, m, abort);
        }
        ComponentName startService(IApplicationThread c, Intent i, String type, boolean fg, String pkg, String f, int user) {
            return Components.startService(i, fg);
        }
        int stopService(IApplicationThread c, Intent i, String type, int user) { return Components.stopService(i); }
        boolean stopServiceToken(ComponentName n, IBinder t, int id) { return Components.stopToken(t, id); }
        int bindService(IApplicationThread c, IBinder t, Intent i, String type, IServiceConnection s, long flags,
                String pkg, int user) { return Components.bind(i, s, flags); }
        int bindServiceInstance(IApplicationThread c, IBinder t, Intent i, String type, IServiceConnection s, long flags,
                String name, String pkg, int user) { return Components.bind(i, name, s, flags); }
        boolean unbindService(IServiceConnection s) { return Components.unbind(s); }
        void publishService(IBinder t, Intent i, IBinder s) { Components.publish(t, i, s); }
        void unbindFinished(IBinder t, Intent i, boolean rebind) {}
        void serviceDoneExecuting(IBinder t, int type, int start, int result, Intent i) {}
        int checkPermissionForDevice(String p, int pid, int uid, int device) { return checkPermission(p, pid, uid); }
        void setServiceForeground(ComponentName n, IBinder t, int id, Notification note, int flags, int type) {
            if (note != null && id != 0) Notices.post(null, id, note, true);
        }
        ContentProviderHolder getContentProvider(IApplicationThread c, String pkg, String name, int user, boolean stable) {
            if ("settings".equals(name)) return Settings.holder();
            if (Documents.AUTHORITY.equals(name))
                return Processes.first() ? Documents.holder() : Processes.provider(Documents.holder().info);
            if (Shared.AUTHORITY.equals(name)) return Shared.holder();
            if (Gallery.AUTHORITY.equals(name)) return Processes.first() ? Gallery.holder() : Processes.provider(Gallery.info());
            if (Downloads.AUTHORITY.equals(name)) return Processes.first() ? Downloads.holder() : Processes.provider(Downloads.info());
            if (Folders.AUTHORITY.equals(name))
                return Processes.first() ? Folders.holder() : Processes.provider(Folders.holder().info);
            ProviderInfo p = Packages.authority(name);
            if (p == null) {
                ProviderInfo partner = Partner.authority(name);
                if (partner != null) return Partner.provider(partner);
                ContentProviderHolder phone = Phone.holder(name);
                return phone != null ? phone : External.provider(name);
            }
            if (!p.processName.equals(Processes.name()) && !p.multiprocess) return Processes.provider(p);
            ContentProviderHolder h = new ContentProviderHolder(p);
            h.noReleaseNeeded = true;
            h.mLocal = true;
            return h;
        }
        boolean refContentProvider(IBinder c, int s, int u) { return true; }
        IIntentSender getIntentSenderWithFeature(int kind, String pkg, String feature, IBinder t, String who, int request,
                Intent[] intents, String[] types, int flags, Bundle o, int user) {
            synchronized (pending) {
                for (Pending p : pending) if (p.kind == kind && !p.cancelled && p.intents.length == intents.length
                        && p.request == request && p.intents[intents.length - 1].filterEquals(intents[intents.length - 1])) {
                    if ((flags & PendingIntent.FLAG_CANCEL_CURRENT) != 0) { p.cancelled = true; break; }
                    if ((flags & PendingIntent.FLAG_UPDATE_CURRENT) != 0)
                        p.intents[intents.length - 1].replaceExtras(intents[intents.length - 1]);
                    return p;
                }
                if ((flags & PendingIntent.FLAG_NO_CREATE) != 0) return null;
                Pending p = new Pending(kind, intents, types, flags);
                p.request = request;
                pending.add(p);
                return p;
            }
        }
        void cancelIntentSender(IIntentSender s) { if (s instanceof Pending) ((Pending) s).cancelled = true; }
        int sendIntentSender(IApplicationThread c, IIntentSender s, IBinder allow, int code, Intent i, String type,
                IIntentReceiver done, String perm, Bundle o) throws RemoteException {
            if (s instanceof Pending) return ((Pending) s).fire(i, done);
            // It belongs to the services or to an app, which carry it out themselves.
            if (Partner.inside() || !Partner.start(s, i, null, null, -1)) s.send(code, i, type, null, done, perm, null);
            return 0;
        }
        ActivityManager.PendingIntentInfo getInfoForIntentSender(IIntentSender s) {
            if (!(s instanceof Pending)) return Creator.of(s);
            Pending p = (Pending) s;
            return new ActivityManager.PendingIntentInfo(Packages.app.packageName, Packages.app.uid,
                    (p.flags & PendingIntent.FLAG_IMMUTABLE) != 0, p.kind);
        }
        boolean isIntentSenderAnActivity(IIntentSender s) { return s instanceof Pending && ((Pending) s).kind == ActivityManager.INTENT_SENDER_ACTIVITY; }
        List<ActivityManager.RunningAppProcessInfo> getRunningAppProcesses() {
            ActivityManager.RunningAppProcessInfo i = new ActivityManager.RunningAppProcessInfo(
                    Processes.name(), android.os.Process.myPid(), new String[] {Packages.app.packageName});
            i.uid = Packages.app.uid;
            i.importance = ActivityManager.RunningAppProcessInfo.IMPORTANCE_FOREGROUND;
            return new ArrayList<>(Arrays.asList(i));
        }
        void getMyMemoryState(ActivityManager.RunningAppProcessInfo i) {
            i.pid = android.os.Process.myPid();
            i.uid = Packages.app.uid;
            i.importance = ActivityManager.RunningAppProcessInfo.IMPORTANCE_FOREGROUND;
        }
        void getMemoryInfo(ActivityManager.MemoryInfo m) {
            m.totalMem = android.os.Process.getTotalMemory();
            m.advertisedMem = m.totalMem;
            m.availMem = android.os.Process.getFreeMemory();
            m.threshold = m.totalMem / 16;
        }
        List<ActivityManager.RunningServiceInfo> getServices(int n, int flags) { return new ArrayList<>(); }
        ParceledListSlice getHistoricalProcessExitReasons(String p, int pid, int n, int u) { return ParceledListSlice.emptyList(); }
        UserInfo getCurrentUser() { return new UserInfo(0, "User", UserInfo.FLAG_PRIMARY); }
        int getCurrentUserId() { return 0; }
        boolean isUserRunning(int user, int flags) { return user == 0; }
        android.content.res.Configuration getConfiguration() { return Display.configuration(); }
        int getPackageProcessState(String p, String c) { return ActivityManager.PROCESS_STATE_TOP; }
        int getUidProcessState(int uid, String c) { return ActivityManager.PROCESS_STATE_TOP; }
        int checkUriPermission(android.net.Uri u, int pid, int uid, int mode, int user, IBinder t) { return 0; }
        int checkContentUriPermissionFull(android.net.Uri u, int pid, int uid, int mode, int user) { return 0; }
        ParceledListSlice getUriPermissions(String p, boolean in, boolean own) { return ParceledListSlice.emptyList(); }
        IBinder getUriPermissionOwnerForActivity(IBinder t) { return new Binder(); }
        String getProviderMimeType(android.net.Uri u, int user) { return null; }
    }
    private Activities() {}
}
