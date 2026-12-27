package org.anyos.axe;

import android.accounts.*;
import android.app.IServiceConnection;
import android.content.ComponentName;
import android.content.Intent;
import android.content.pm.ActivityInfo;
import android.content.pm.PackageManager;
import android.content.pm.ResolveInfo;
import android.content.res.TypedArray;
import android.content.res.XmlResourceParser;
import android.os.*;
import android.util.AtomicFile;
import android.util.Log;
import java.io.File;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.Iterator;
import java.util.List;
import java.util.Map;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/**
 * The accounts of the user. They are kept by the services that all apps share.
 * An app sees an account only after the user chose it for this app, and never
 * its password.
 */
final class Accounts extends IAccountManager.Stub {
    private static final Accounts here = new Accounts();
    private static IBinder there;

    /** The one place that keeps the accounts, as seen from this process. */
    static synchronized IBinder place() {
        if (Gate.here()) return here;
        if (there == null || !there.isBinderAlive()) there = Processes.first() ? Partner.accounts() : Processes.accounts();
        return there;
    }

    /** What the app calls. Without an account chosen for it, it does not start the services just to hear that. */
    static final class Local implements Services.Forward {
        private static final File CHOSEN = new File("/data/.axe-accounts");
        private static boolean idle() { return !Partner.inside() && !CHOSEN.exists(); }
        static void chosen() {
            try { CHOSEN.createNewFile(); } catch (java.io.IOException e) { Log.w("AXE", "accounts", e); }
        }
        Account[] getAccountsForPackage(String pkg, int uid, String op) throws RemoteException {
            return idle() ? new Account[0] : to().getAccountsForPackage(pkg, uid, op);
        }
        Account[] getAccountsByTypeForPackage(String type, String pkg, String op) throws RemoteException {
            return idle() ? new Account[0] : to().getAccountsByTypeForPackage(type, pkg, op);
        }
        Account[] getAccountsAsUser(String type, int user, String op) throws RemoteException {
            return idle() ? new Account[0] : to().getAccountsAsUser(type, user, op);
        }
        /** Also asked on a computer where the services do not run. */
        android.accounts.AuthenticatorDescription[] getAuthenticatorTypes(int user) {
            try {
                return to().getAuthenticatorTypes(user);
            } catch (RemoteException e) {
                return new android.accounts.AuthenticatorDescription[0];
            }
        }
        java.util.Map getAccountsAndVisibilityForPackage(String pkg, String type) throws RemoteException {
            return idle() ? new java.util.HashMap<>() : to().getAccountsAndVisibilityForPackage(pkg, type);
        }
        void invalidateAuthToken(String type, String token) throws RemoteException {
            if (!idle()) to().invalidateAuthToken(type, token);
        }
        void registerAccountListener(String[] types, String op) {}
        void unregisterAccountListener(String[] types, String op) {}
        void onAccountAccessed(String token) {}
        private static IAccountManager to() throws RemoteException {
            IBinder b = place();
            if (b == null) throw new DeadObjectException("no accounts");
            return IAccountManager.Stub.asInterface(b);
        }
        /**
         * A question with a place for the answer does not hold the app up,
         * even if the services have to start first.
         */
        @Override public Object pass(Method m, Object[] args) throws Throwable {
            if (args == null || args.length == 0 || !(args[0] instanceof IAccountManagerResponse)) return now(m, args);
            LATER.execute(() -> {
                try {
                    now(m, args);
                } catch (Throwable e) {
                    Log.w("AXE", "accounts", e);
                    try {
                        ((IAccountManagerResponse) args[0]).onError(AccountManager.ERROR_CODE_REMOTE_EXCEPTION, String.valueOf(e.getMessage()));
                    } catch (RemoteException gone) { }
                }
            });
            return Services.neutral(m.getReturnType());
        }
        private static final java.util.concurrent.ExecutorService LATER = java.util.concurrent.Executors.newSingleThreadExecutor(
                r -> { Thread t = new Thread(r, "axe-accounts"); t.setDaemon(true); return t; });
        private static Object now(Method m, Object[] args) throws Throwable {
            try {
                return m.invoke(to(), args);
            } catch (InvocationTargetException e) {
                if (!(e.getCause() instanceof RemoteException)) throw e.getCause();
            } catch (RemoteException e) {
            }
            // The services do not run. That is like an account server out of reach, not the end of the system.
            if (args != null && args.length > 0 && args[0] instanceof IAccountManagerResponse)
                ((IAccountManagerResponse) args[0]).onError(AccountManager.ERROR_CODE_NETWORK_ERROR, "The accounts cannot be reached.");
            return Services.neutral(m.getReturnType());
        }
    }

    // Everything below runs in the first process of the services.

    private final AtomicFile file = new AtomicFile(new File("/data/axe-accounts.json"));
    private JSONArray all;

    private synchronized JSONArray all() {
        if (all == null) try {
            all = new JSONArray(new String(file.readFully(), StandardCharsets.UTF_8));
        } catch (java.io.IOException | JSONException e) {
            all = new JSONArray();
        }
        return all;
    }
    private void save() {
        java.io.FileOutputStream out = null;
        try {
            out = file.startWrite();
            out.write(all().toString().getBytes(StandardCharsets.UTF_8));
            file.finishWrite(out);
        } catch (java.io.IOException e) {
            if (out != null) file.failWrite(out);
            Log.w("AXE", "accounts", e);
        }
    }
    private synchronized JSONObject find(Account a) {
        for (int i = 0; a != null && i < all().length(); i++) {
            JSONObject o = all().optJSONObject(i);
            if (o.optString("name").equals(a.name) && o.optString("type").equals(a.type)) return o;
        }
        return null;
    }
    private static JSONObject part(JSONObject o, String name) throws JSONException {
        if (!o.has(name)) o.put(name, new JSONObject());
        return o.getJSONObject(name);
    }
    private interface Change { void to(JSONObject o) throws JSONException; }
    private synchronized boolean change(Account a, Change c) {
        JSONObject o = find(a);
        if (o == null) return false;
        try { c.to(o); } catch (JSONException e) { throw new IllegalArgumentException(e); }
        save();
        return true;
    }

    /** The app that calls, null for the services themselves. */
    private static Gate.Client caller() {
        int uid = getCallingUid();
        if (uid == Packages.app.uid) return null;
        Gate.Client c = Gate.client(uid);
        if (c == null) throw new SecurityException("unknown");
        return c;
    }
    private static void own() {
        if (caller() != null) throw new SecurityException("only for the one who keeps the account");
    }
    private static boolean sees(JSONObject o, String pkg) {
        JSONObject v = o.optJSONObject("visible");
        int how = v == null ? 0 : v.optInt(pkg);
        return how == AccountManager.VISIBILITY_VISIBLE || how == AccountManager.VISIBILITY_USER_MANAGED_VISIBLE;
    }
    /** An account that the caller may use. */
    private synchronized JSONObject usable(Account a) {
        Gate.Client c = caller();
        JSONObject o = find(a);
        if (o == null || c != null && !sees(o, c.info.packageName)) throw new SecurityException("no such account");
        return o;
    }
    private synchronized Account[] list(String type, String pkg) {
        Gate.Client c = caller();
        // An app may only ask for itself.
        if (c != null) pkg = c.info.packageName;
        ArrayList<Account> out = new ArrayList<>();
        for (int i = 0; i < all().length(); i++) {
            JSONObject o = all().optJSONObject(i);
            if (type != null && !type.equals(o.optString("type"))) continue;
            if (c != null && !sees(o, pkg)) continue;
            out.add(new Account(o.optString("name"), o.optString("type")));
        }
        return out.toArray(new Account[0]);
    }
    private static void changed(JSONObject o) {
        Components.broadcast(new Intent(AccountManager.LOGIN_ACCOUNTS_CHANGED_ACTION).setPackage(Packages.app.packageName), null, 0, null, null, false);
        JSONObject v = o.optJSONObject("visible");
        for (Iterator<String> i = v == null ? new ArrayList<String>().iterator() : v.keys(); i.hasNext(); ) {
            String pkg = i.next();
            if (sees(o, pkg)) Gate.broadcast(pkg, new Intent(AccountManager.LOGIN_ACCOUNTS_CHANGED_ACTION).setPackage(pkg));
        }
    }

    @Override public Account[] getAccountsForPackage(String pkg, int uid, String op) { return list(null, pkg); }
    @Override public Account[] getAccountsByTypeForPackage(String type, String pkg, String op) { return list(type, pkg); }
    @Override public Account[] getAccountsAsUser(String type, int user, String op) { return list(type, op); }
    @Override public boolean addAccountExplicitly(Account a, String password, Bundle data, String op) {
        return addAccountExplicitlyWithVisibility(a, password, data, null, op);
    }
    @Override public boolean addAccountExplicitlyWithVisibility(Account a, String password, Bundle data, Map visible, String op) {
        own();
        JSONObject o = new JSONObject();
        synchronized (this) {
            if (a == null || find(a) != null) return false;
            try {
                o.put("name", a.name).put("type", a.type).put("password", password);
                if (data != null) for (String k : data.keySet()) part(o, "data").put(k, data.getString(k));
                if (visible != null) for (Object e : visible.entrySet())
                    part(o, "visible").put((String) ((Map.Entry<?, ?>) e).getKey(), ((Map.Entry<?, ?>) e).getValue());
            } catch (JSONException e) { throw new IllegalArgumentException(e); }
            all().put(o);
            save();
        }
        changed(o);
        return true;
    }
    @Override public boolean removeAccountExplicitly(Account a) {
        own();
        JSONObject o = null;
        synchronized (this) {
            for (int i = 0; i < all().length(); i++) if (all().opt(i) == find(a)) { o = (JSONObject) all().remove(i); break; }
            if (o == null) return false;
            save();
        }
        changed(o);
        return true;
    }
    @Override public String getPassword(Account a) {
        own();
        synchronized (this) { JSONObject o = find(a); return o == null ? null : o.optString("password", null); }
    }
    @Override public void setPassword(Account a, String password) { own(); change(a, o -> o.put("password", password)); }
    @Override public void clearPassword(Account a) { setPassword(a, null); }
    @Override public String getUserData(Account a, String key) { own(); return get(a, "data", key); }
    @Override public void setUserData(Account a, String key, String value) { own(); change(a, o -> part(o, "data").put(key, value)); }
    @Override public String peekAuthToken(Account a, String type) { own(); return get(a, "tokens", type); }
    @Override public void setAuthToken(Account a, String type, String token) { own(); change(a, o -> part(o, "tokens").put(type, token)); }
    private synchronized String get(Account a, String part, String key) {
        JSONObject o = find(a), p = o == null ? null : o.optJSONObject(part);
        return p == null ? null : p.optString(key, null);
    }
    /** Whoever has a token may say that it is no longer valid. */
    @Override public synchronized void invalidateAuthToken(String type, String token) {
        caller();
        boolean any = false;
        for (int i = 0; token != null && i < all().length(); i++) {
            JSONObject o = all().optJSONObject(i), p = o.optString("type").equals(type) ? o.optJSONObject("tokens") : null;
            if (p == null) continue;
            for (String k : keys(p)) if (token.equals(p.optString(k))) { p.remove(k); any = true; }
        }
        if (any) save();
    }
    private static List<String> keys(JSONObject o) {
        List<String> out = new ArrayList<>();
        for (Iterator<String> i = o.keys(); i.hasNext(); ) out.add(i.next());
        return out;
    }
    @Override public boolean accountAuthenticated(Account a) { own(); return find(a) != null; }
    @Override public String getPreviousName(Account a) { return null; }

    @Override public int getAccountVisibility(Account a, String pkg) {
        own();
        synchronized (this) {
            JSONObject o = find(a), v = o == null ? null : o.optJSONObject("visible");
            return v == null ? AccountManager.VISIBILITY_USER_MANAGED_NOT_VISIBLE
                    : v.optInt(pkg, AccountManager.VISIBILITY_USER_MANAGED_NOT_VISIBLE);
        }
    }
    @Override public boolean setAccountVisibility(Account a, String pkg, int how) {
        own();
        if (!change(a, o -> part(o, "visible").put(pkg, how))) return false;
        synchronized (this) { changed(find(a)); }
        return true;
    }
    @Override public Map getAccountsAndVisibilityForPackage(String pkg, String type) {
        own();
        Map<Account, Integer> out = new HashMap<>();
        for (Account a : list(type, pkg)) out.put(a, getAccountVisibility(a, pkg));
        return out;
    }
    @Override public Map getPackagesAndVisibilityForAccount(Account a) {
        own();
        Map<String, Integer> out = new HashMap<>();
        synchronized (this) {
            JSONObject o = find(a), v = o == null ? null : o.optJSONObject("visible");
            if (v != null) for (String k : keys(v)) out.put(k, v.optInt(k));
        }
        return out;
    }
    @Override public boolean hasAccountAccess(Account a, String pkg, UserHandle user) {
        Gate.Client c = caller();
        synchronized (this) { JSONObject o = find(a); return o != null && sees(o, c == null ? pkg : c.info.packageName); }
    }
    @Override public boolean someUserHasAccount(Account a) { own(); return find(a) != null; }

    /** The kinds of accounts that the services know how to sign in to. */
    @Override public AuthenticatorDescription[] getAuthenticatorTypes(int user) {
        List<AuthenticatorDescription> out = new ArrayList<>();
        PackageManager pm = android.app.ActivityThread.currentApplication().getPackageManager();
        for (ResolveInfo r : Packages.services(new Intent(AccountManager.ACTION_AUTHENTICATOR_INTENT), null))
            try (XmlResourceParser x = r.serviceInfo.loadXmlMetaData(pm, AccountManager.AUTHENTICATOR_META_DATA_NAME)) {
                if (x == null) continue;
                while (x.next() != XmlResourceParser.START_TAG) {}
                TypedArray a = pm.getResourcesForApplication(r.serviceInfo.applicationInfo).obtainAttributes(x, com.android.internal.R.styleable.AccountAuthenticator);
                out.add(new AuthenticatorDescription(a.getString(com.android.internal.R.styleable.AccountAuthenticator_accountType), r.serviceInfo.packageName,
                        a.getResourceId(com.android.internal.R.styleable.AccountAuthenticator_label, 0),
                        a.getResourceId(com.android.internal.R.styleable.AccountAuthenticator_icon, 0),
                        a.getResourceId(com.android.internal.R.styleable.AccountAuthenticator_smallIcon, 0),
                        a.getResourceId(com.android.internal.R.styleable.AccountAuthenticator_accountPreferences, 0),
                        a.getBoolean(com.android.internal.R.styleable.AccountAuthenticator_customTokens, false)));
                a.recycle();
            } catch (java.io.IOException | org.xmlpull.v1.XmlPullParserException | PackageManager.NameNotFoundException e) {
                Log.w("AXE", "account type", e);
            }
        return out.toArray(new AuthenticatorDescription[0]);
    }

    /** The window that any app may open to let the user choose an account. */
    static boolean choice(ComponentName n) {
        return n != null && "android".equals(n.getPackageName()) && "android.accounts.ChooseTypeAndAccountActivity".equals(n.getClassName());
    }

    /**
     * The windows of Android where the user chooses an account. They belong to
     * the system and run in the services.
     */
    static ActivityInfo window(ComponentName n) {
        int theme;
        switch (n.getClassName()) {
            case "android.accounts.ChooseAccountActivity":
            case "android.accounts.ChooseTypeAndAccountActivity": theme = 0x01030132; break;
            case "android.accounts.ChooseAccountTypeActivity": theme = 0x01030134; break;
            default: return null;
        }
        ActivityInfo i = new ActivityInfo();
        i.name = n.getClassName();
        i.packageName = "android";
        i.applicationInfo = Packages.system();
        i.processName = Packages.app.processName + ":ui";
        i.theme = theme;
        i.labelRes = android.content.res.Resources.getSystem().getIdentifier("choose_account_label", "string", "android");
        i.enabled = true;
        i.exported = choice(n);
        i.screenOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED;
        return i;
    }

    private interface Task { void run(IAccountAuthenticator to, IAccountAuthenticatorResponse answer) throws RemoteException; }

    /** One question to the authenticator, which is a service of its own. */
    private final class Session extends IServiceConnection.Stub {
        private final IAccountManagerResponse to;
        private final Task task;
        private boolean done;
        Session(IAccountManagerResponse to, Task task) { this.to = to; this.task = task; }

        void start(String type) {
            for (AuthenticatorDescription d : getAuthenticatorTypes(0)) if (d.type.equals(type)) {
                long id = clearCallingIdentity();
                try {
                    if (Components.bind(new Intent(AccountManager.ACTION_AUTHENTICATOR_INTENT).setPackage(Packages.app.packageName), this, 0) != 0) return;
                } finally { restoreCallingIdentity(id); }
            }
            // The code of Android for it. Apps do not expect to hear that they asked wrongly.
            fail(AccountManager.ERROR_CODE_REMOTE_EXCEPTION, "no accounts of this type");
        }
        @Override public void connected(ComponentName name, IBinder service, boolean dead) {
            if (dead || service == null) { fail(AccountManager.ERROR_CODE_REMOTE_EXCEPTION, "ended"); return; }
            try {
                task.run(IAccountAuthenticator.Stub.asInterface(service), new IAccountAuthenticatorResponse.Stub() {
                    @Override public void onResult(Bundle b) { result(b); }
                    @Override public void onRequestContinued() {}
                    @Override public void onError(int code, String text) { fail(code, text); }
                });
            } catch (RemoteException e) { fail(AccountManager.ERROR_CODE_REMOTE_EXCEPTION, "ended"); }
        }
        private synchronized boolean end() {
            if (done) return false;
            done = true;
            Activities.main.post(() -> Components.unbind(this));
            return true;
        }
        void result(Bundle b) {
            if (!end()) return;
            if (b == null) b = new Bundle();
            try { if (to != null) to.onResult(b); } catch (RemoteException e) { /* it does not wait any more */ }
        }
        void fail(int code, String text) {
            if (!end()) return;
            try { if (to != null) to.onError(code, text); } catch (RemoteException e) { /* it does not wait any more */ }
        }
    }

    /** The authenticator has to know for whom it works. What the app says about that does not count. */
    private static Bundle options(Bundle b) {
        Gate.Client c = caller();
        b = b == null ? new Bundle() : new Bundle(b);
        b.putInt(AccountManager.KEY_CALLER_UID, getCallingUid());
        b.putInt(AccountManager.KEY_CALLER_PID, getCallingPid());
        if (c != null) b.putString(AccountManager.KEY_ANDROID_PACKAGE_NAME, c.info.packageName);
        return b;
    }

    @Override public void getAuthToken(IAccountManagerResponse r, Account a, String type, boolean notify, boolean windows, Bundle more) {
        usable(a);
        Bundle b = options(more);
        new Session(r, (to, answer) -> to.getAuthToken(answer, a, type, b)).start(a.type);
    }
    @Override public void addAccount(IAccountManagerResponse r, String type, String token, String[] features, boolean windows, Bundle more) {
        Bundle b = options(more);
        new Session(r, (to, answer) -> to.addAccount(answer, type, token, features, b)).start(type);
    }
    @Override public void addAccountAsUser(IAccountManagerResponse r, String type, String token, String[] features, boolean windows, Bundle more, int user) {
        addAccount(r, type, token, features, windows, more);
    }
    @Override public void updateCredentials(IAccountManagerResponse r, Account a, String token, boolean windows, Bundle more) {
        usable(a);
        Bundle b = options(more);
        new Session(r, (to, answer) -> to.updateCredentials(answer, a, token, b)).start(a.type);
    }
    @Override public void confirmCredentialsAsUser(IAccountManagerResponse r, Account a, Bundle more, boolean windows, int user) {
        usable(a);
        Bundle b = options(more);
        new Session(r, (to, answer) -> to.confirmCredentials(answer, a, b)).start(a.type);
    }
    @Override public void getAuthTokenLabel(IAccountManagerResponse r, String type, String token) {
        own();
        new Session(r, (to, answer) -> to.getAuthTokenLabel(answer, token)).start(type);
    }
    @Override public void editProperties(IAccountManagerResponse r, String type, boolean windows) {
        own();
        new Session(r, (to, answer) -> to.editProperties(answer, type)).start(type);
    }
    @Override public void hasFeatures(IAccountManagerResponse r, Account a, String[] features, int user, String op) {
        usable(a);
        new Session(r, (to, answer) -> to.hasFeatures(answer, a, features)).start(a.type);
    }
    @Override public void removeAccountAsUser(IAccountManagerResponse r, Account a, boolean windows, int user) throws RemoteException {
        own();
        Bundle b = new Bundle();
        b.putBoolean(AccountManager.KEY_BOOLEAN_RESULT, removeAccountExplicitly(a));
        r.onResult(b);
    }
    @Override public void getAccountsByFeatures(IAccountManagerResponse r, String type, String[] features, String op) throws RemoteException {
        features(list(type, op), features, found -> {
            Bundle b = new Bundle();
            b.putParcelableArray(AccountManager.KEY_ACCOUNTS, found.toArray(new Account[0]));
            r.onResult(b);
        });
    }
    @Override public void getAccountByTypeAndFeatures(IAccountManagerResponse r, String type, String[] features, String op) throws RemoteException {
        features(list(type, op), features, found -> {
            Bundle b = new Bundle();
            if (found.size() == 1) {
                b.putString(AccountManager.KEY_ACCOUNT_NAME, found.get(0).name);
                b.putString(AccountManager.KEY_ACCOUNT_TYPE, found.get(0).type);
            }
            r.onResult(b);
        });
    }
    private interface Found { void are(List<Account> found) throws RemoteException; }
    /** Ask the authenticator about one account after the other. */
    private void features(Account[] left, String[] features, Found then) throws RemoteException {
        if (features == null || features.length == 0 || left.length == 0) { then.are(Arrays.asList(left)); return; }
        next(left, 0, features, new ArrayList<>(), then);
    }
    private void next(Account[] all, int i, String[] features, List<Account> found, Found then) throws RemoteException {
        if (i == all.length) { then.are(found); return; }
        new Session(new IAccountManagerResponse.Stub() {
            @Override public void onResult(Bundle b) throws RemoteException {
                if (b.getBoolean(AccountManager.KEY_BOOLEAN_RESULT)) found.add(all[i]);
                next(all, i + 1, features, found, then);
            }
            @Override public void onError(int code, String text) throws RemoteException { next(all, i + 1, features, found, then); }
        }, (to, answer) -> to.hasFeatures(answer, all[i], features)).start(all[i].type);
    }

    // Not offered: several users, moving accounts between devices, and renaming.
    private static void refuse(IAccountManagerResponse r) throws RemoteException {
        r.onError(AccountManager.ERROR_CODE_UNSUPPORTED_OPERATION, "not supported");
    }
    @Override public void renameAccount(IAccountManagerResponse r, Account a, String name) throws RemoteException { refuse(r); }
    @Override public void copyAccountToUser(IAccountManagerResponse r, Account a, int from, int to) throws RemoteException { refuse(r); }
    @Override public void startAddAccountSession(IAccountManagerResponse r, String type, String token, String[] f, boolean w, Bundle b) throws RemoteException { refuse(r); }
    @Override public void startUpdateCredentialsSession(IAccountManagerResponse r, Account a, String token, boolean w, Bundle b) throws RemoteException { refuse(r); }
    @Override public void finishSessionAsUser(IAccountManagerResponse r, Bundle s, boolean w, Bundle b, int user) throws RemoteException { refuse(r); }
    @Override public void isCredentialsUpdateSuggested(IAccountManagerResponse r, Account a, String token) throws RemoteException { refuse(r); }
    @Override public void addSharedAccountsFromParentUser(int from, int to, String op) {}
    @Override public void updateAppPermission(Account a, String token, int uid, boolean yes) {}
    @Override public android.content.IntentSender createRequestAccountAccessIntentSenderAsUser(Account a, String pkg, UserHandle user) { return null; }
    @Override public void registerAccountListener(String[] types, String op) {}
    @Override public void unregisterAccountListener(String[] types, String op) {}
    @Override public void onAccountAccessed(String token) {}
}
