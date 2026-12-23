package org.anyos.axe;

import android.app.*;
import android.app.servertransaction.*;
import android.content.*;
import android.content.pm.*;
import android.content.res.CompatibilityInfo;
import android.os.*;
import android.util.Log;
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
        int orientation;
        final IBinder assist = new Binder(), shareable = new Binder();
        Record(ActivityInfo info, Intent intent) {
            this.info = info;
            this.intent = intent;
            orientation = info.screenOrientation;
            token = new Token(this);
        }
    }
    private static final class Token extends Binder {
        final Record record;
        Token(Record r) { record = r; }
        @Override public String getInterfaceDescriptor() { return "android.view.IApplicationToken"; }
    }

    static final ArrayList<Record> stack = new ArrayList<>();
    static IApplicationThread thread;
    static Handler main;
    static final int TASK = 1;
    private static IActivityClientController controller;

    static void install() {
        Services.add("android.app.IActivityManager", new ActivityManagerService());
        Services.add("android.app.IActivityTaskManager", new TaskService());
        Services.add("android.app.IActivityClientController", new Client());
        controller = Services.local(IActivityClientController.class);
    }

    static Record find(IBinder token) {
        return token instanceof Token ? ((Token) token).record : null;
    }
    static synchronized Record top() {
        for (int i = stack.size(); --i >= 0;) if (!stack.get(i).finishing) return stack.get(i);
        return null;
    }

    private static void bind() throws RemoteException {
        ArrayList<ProviderInfo> providers = new ArrayList<>();
        for (PackageParser.Provider p : Packages.pkg.providers)
            if (Packages.enabled(p.info) && p.info.processName.equals(Processes.name())) providers.add(p.info);
        providers.sort((a, b) -> Integer.compare(b.initOrder, a.initOrder));
        long now = SystemClock.elapsedRealtime();
        thread.bindApplication(Processes.name(), Packages.code(), null, null,
                ProviderInfoList.fromList(providers), null, null, null, null, null, 0, false, false,
                false, false, Display.configuration(), CompatibilityInfo.DEFAULT_COMPATIBILITY_INFO,
                new HashMap<String, IBinder>(), new Bundle(), Build.SERIAL, null, null, Compat.disabled(Packages.app.targetSdkVersion), null,
                now, SystemClock.uptimeMillis());
    }

    private static void run(Record r, ActivityLifecycleItem state, ClientTransactionItem... items) {
        try {
            ClientTransaction t = ClientTransaction.obtain(thread, r.token);
            for (ClientTransactionItem i : items) t.addCallback(i);
            if (state != null) t.setLifecycleStateRequest(state);
            thread.scheduleTransaction(t);
        } catch (RemoteException e) {
            throw e.rethrowAsRuntimeException();
        }
    }

    private static List<com.android.internal.content.ReferrerIntent> referrers(Intent i) {
        return new ArrayList<>(Arrays.asList(new com.android.internal.content.ReferrerIntent(i, Packages.app.packageName)));
    }

    private static void launch(Record r) {
        // An activity of another process that ends the app is there to restart it.
        Host.restart(!r.info.processName.equals(Packages.app.processName), Main.width, Main.height);
        r.state = State.RESUMED;
        ArrayList<ResultInfo> results = r.results;
        r.results = null;
        run(r, ResumeActivityItem.obtain(true, false), LaunchActivityItem.obtain(r.intent, System.identityHashCode(r),
                r.info, Display.configuration(), new android.content.res.Configuration(), 0, Packages.app.packageName, null,
                ActivityManager.PROCESS_STATE_TOP, r.saved, null, results, null, r.options, true, null,
                r.assist, controller, r.shareable, false, null));
    }

    /** Bring the top record to the foreground and stop the ones it covers. */
    private static synchronized void settle() {
        Record top = top();
        for (Record r : new ArrayList<>(stack)) {
            if (r == top) continue;
            if (r.finishing) {
                if (r.state != State.DESTROYED) {
                    r.state = State.DESTROYED;
                    run(r, DestroyActivityItem.obtain(true, 0));
                }
                stack.remove(r);
            } else if (r.state == State.RESUMED) {
                r.state = State.PAUSING;
                run(r, PauseActivityItem.obtain(false, true, 0, false, false));
            }
        }
        if (top == null) {
            main.postDelayed(() -> { if (top() == null) quit(0); }, 300);
            return;
        }
        shape(top.orientation, top);
        if (top.state == State.LAUNCHING) launch(top);
        else if (top.state != State.RESUMED || top.results != null) {
            ClientTransactionItem[] items = top.results == null ? new ClientTransactionItem[0]
                    : new ClientTransactionItem[] {ActivityResultItem.obtain(top.results)};
            top.results = null;
            top.state = State.RESUMED;
            run(top, ResumeActivityItem.obtain(true, false), items);
        }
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
                run(r, StopActivityItem.obtain(0));
            }
        }
    };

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
        Host.restart(false, 0, 0);
        Runtime.getRuntime().halt(status);
    }

    /** Give the app a chance to save before the window closes. */
    static void close() {
        main.post(() -> {
            synchronized (Activities.class) {
                for (Record r : stack) {
                    if (r.state == State.DESTROYED) continue;
                    r.finishing = true;
                    r.state = State.DESTROYED;
                    run(r, DestroyActivityItem.obtain(true, 0));
                }
            }
            main.postDelayed(() -> quit(0), 200);
        });
        new Thread(() -> { SystemClock.sleep(4000); Runtime.getRuntime().halt(0); }).start();
    }

    static void focus(boolean on) {
        main.post(() -> {
            synchronized (Activities.class) {
                Record top = top();
                if (top != null && top.state == State.RESUMED) run(top, null, TopResumedActivityChangeItem.obtain(on));
            }
        });
    }

    static void resized() {
        android.content.res.Configuration c = Display.configuration();
        c.seq = ++configSeq;
        try {
            ClientTransaction t = ClientTransaction.obtain(thread, null);
            t.addCallback(ConfigurationChangeItem.obtain(c, 0));
            thread.scheduleTransaction(t);
            synchronized (Activities.class) {
                for (Record r : stack) if (r.state != State.LAUNCHING && r.state != State.DESTROYED) {
                    int handled = r.info.getRealConfigChanged() | ActivityInfo.CONFIG_WINDOW_CONFIGURATION;
                    if (r == top()) Log.i("AXE", "resize handled=" + Integer.toHexString(handled));
                    run(r, null, ActivityConfigurationChangeItem.obtain(new android.content.res.Configuration(c)));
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
        if (!Processes.first()) return Processes.activity(intent, type);
        List<ResolveInfo> found = Packages.activities(intent, type);
        Record source = find(resultTo);
        if ("android.content.pm.action.REQUEST_PERMISSIONS".equals(intent.getAction())) {
            deny(source, who, request, intent);
            return ActivityManager.START_SUCCESS;
        }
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
                for (Record o : stack) o.finishing = true;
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
                run(existing, null, NewIntentItem.obtain(referrers(intent), atTop));
                main.post(Activities::settle);
                return ActivityManager.START_DELIVERED_TO_TOP;
            }
            if (existing != null && (flags & Intent.FLAG_ACTIVITY_CLEAR_TOP) != 0)
                for (int i = stack.indexOf(existing); i < stack.size(); i++) stack.get(i).finishing = true;
            if (existing != null && (flags & Intent.FLAG_ACTIVITY_REORDER_TO_FRONT) != 0) {
                stack.remove(existing);
                stack.add(existing);
                existing.intent = intent;
                run(existing, null, NewIntentItem.obtain(referrers(intent), false));
                main.post(Activities::settle);
                return ActivityManager.START_SUCCESS;
            }
            if (request >= 0) { r.resultTo = resultTo; r.resultWho = who; r.request = request; }
            if (source != null && (flags & Intent.FLAG_ACTIVITY_FORWARD_RESULT) != 0) {
                r.resultTo = source.resultTo; r.resultWho = source.resultWho; r.request = source.request;
                source.resultTo = null;
            }
            // Transitions run in the window manager. Keep the bundle readable
            // without promising an animation.
            r.options = null;
            stack.add(r);
        }
        Log.i("AXE", "AXE_ACTIVITY " + name(info));
        Host.restart(true, Main.width, Main.height);
        main.post(Activities::settle);
        return ActivityManager.START_SUCCESS;
    }

    static void deny(Record source, String who, int request, Intent intent) {
        String[] names = intent.getStringArrayExtra("android.content.pm.extra.REQUEST_PERMISSIONS_NAMES");
        int[] results = new int[names == null ? 0 : names.length];
        for (int i = 0; i < results.length; i++)
            results[i] = Packages.granted.contains(names[i]) ? 0 : PackageManager.PERMISSION_DENIED;
        Intent reply = new Intent().putExtra("android.content.pm.extra.REQUEST_PERMISSIONS_NAMES", names)
                .putExtra("android.content.pm.extra.REQUEST_PERMISSIONS_RESULTS", results);
        deliver(source, who, request, Activity.RESULT_OK, reply);
    }

    static synchronized void deliver(Record to, String who, int request, int code, Intent data) {
        if (to == null || request < 0) return;
        if (to.results == null) to.results = new ArrayList<>();
        to.results.add(new ResultInfo(who, request, code, data));
        main.post(Activities::settle);
    }

    static final class Client {
        void activityIdle(IBinder t, android.content.res.Configuration c, boolean stop) { Log.i("AXE", "AXE_IDLE"); }
        void activityResumed(IBinder t, boolean split) {
            Host.send(Host.READY, find(t).info.name);
            Host.describe();
        }
        void activityStopped(IBinder t, Bundle state, PersistableBundle p, CharSequence d) { find(t).saved = state; }
        boolean finishActivity(IBinder t, int code, Intent data, int task) {
            Record r = find(t);
            synchronized (Activities.class) {
                if (r == null || r.finishing) return true;
                r.finishing = true;
                Record to = find(r.resultTo);
                if (to != null && r.request >= 0) {
                    if (to.results == null) to.results = new ArrayList<>();
                    to.results.add(new ResultInfo(r.resultWho, r.request, code, data));
                }
                if (task != 0) for (Record o : stack) o.finishing = true;
            }
            main.post(Activities::settle);
            return true;
        }
        boolean finishActivityAffinity(IBinder t) {
            synchronized (Activities.class) { for (Record o : stack) o.finishing = true; }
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
            return to == null ? null : to.info.getComponentName();
        }
        String getCallingPackage(IBinder t) { return getCallingActivity(t) == null ? null : Packages.app.packageName; }
        int getLaunchedFromUid(IBinder t) { return Packages.app.uid; }
        String getLaunchedFromPackage(IBinder t) { return Packages.app.packageName; }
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
            Record r = find(t);
            int live = 0;
            synchronized (Activities.class) { for (Record o : stack) if (!o.finishing) live++; }
            // The last activity of a desktop window stays open.
            if (live > 1) c.requestFinish();
        }
    }

    static final class TaskService {
        IActivityClientController getActivityClientController() { return controller; }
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
            return s instanceof Pending ? ((Pending) s).start(fill, to, who, request) : ActivityManager.START_CANCELED;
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

    /** Start with the main window, or with a document. */
    static void begin(android.net.Uri document) {
        if (document != null) {
            Intent view = Documents.view(document);
            if (view != null) {
                start(view, view.getType(), null, null, -1, null);
                return;
            }
            Log.w("AXE", "AXE_NO_VIEWER");
            Host.send(Host.TOAST, "This app cannot open the file.");
        }
        ActivityInfo first = Packages.launcher();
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
            // The desktop passes a document to begin with.
            if (System.getenv("AXE_OPEN") != null) Documents.expect();
            else begin(null);
        }
        void finishAttachApplication(long seq) {}
        void handleApplicationCrash(IBinder app, ApplicationErrorReport.ParcelableCrashInfo c) {
            Log.e("AXE", "AXE_CRASH " + c.exceptionClassName + ": " + c.exceptionMessage + " at "
                    + c.throwClassName + "." + c.throwMethodName);
            Host.send(Host.FAILED, c.exceptionClassName + ": " + c.exceptionMessage);
            quit(71);
        }
        int checkPermission(String p, int pid, int uid) {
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
        void serviceDoneExecuting(IBinder t, int type, int start, int result) {}
        void setServiceForeground(ComponentName n, IBinder t, int id, Notification note, int flags, int type) {}
        ContentProviderHolder getContentProvider(IApplicationThread c, String pkg, String name, int user, boolean stable) {
            if ("settings".equals(name)) return Settings.holder();
            if (Documents.AUTHORITY.equals(name)) return Documents.holder();
            ProviderInfo p = Packages.authority(name);
            if (p == null) return External.provider(name);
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
                IIntentReceiver done, String perm, Bundle o) { return ((Pending) s).fire(i, done); }
        ActivityManager.PendingIntentInfo getInfoForIntentSender(IIntentSender s) {
            Pending p = (Pending) s;
            return new ActivityManager.PendingIntentInfo(Packages.app.packageName, Packages.app.uid,
                    (p.flags & PendingIntent.FLAG_IMMUTABLE) != 0, p.kind);
        }
        boolean isIntentSenderAnActivity(IIntentSender s) { return ((Pending) s).kind == ActivityManager.INTENT_SENDER_ACTIVITY; }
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
            Runtime r = Runtime.getRuntime();
            m.totalMem = Math.max(r.maxMemory() * 4, 2L << 30);
            m.advertisedMem = m.totalMem;
            m.availMem = m.totalMem / 2;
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
        ParceledListSlice getUriPermissions(String p, boolean in, boolean own) { return ParceledListSlice.emptyList(); }
        IBinder getUriPermissionOwnerForActivity(IBinder t) { return new Binder(); }
        String getProviderMimeType(android.net.Uri u, int user) { return null; }
    }
    private Activities() {}
}
