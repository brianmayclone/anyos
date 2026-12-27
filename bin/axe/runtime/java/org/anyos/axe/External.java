package org.anyos.axe;

import android.app.ActivityManager;
import android.app.ContentProviderHolder;
import android.content.Intent;
import android.util.Log;

/** Requests that leave the app. Only plain web and mail links and what the user shares go to anyOS. */
final class External {
    private static final java.util.Set<String> SYSTEM = new java.util.HashSet<>(java.util.Arrays.asList(
            Intent.ACTION_OPEN_DOCUMENT, Intent.ACTION_OPEN_DOCUMENT_TREE, Intent.ACTION_CREATE_DOCUMENT,
            Intent.ACTION_GET_CONTENT, Intent.ACTION_PICK, "android.provider.action.PICK_IMAGES",
            "android.media.action.IMAGE_CAPTURE", "android.media.action.VIDEO_CAPTURE", Intent.ACTION_DIAL,
            Intent.ACTION_SENDTO, Intent.ACTION_SEND, Intent.ACTION_SEND_MULTIPLE, Intent.ACTION_INSERT,
            Intent.ACTION_DELETE, Intent.ACTION_UNINSTALL_PACKAGE, Intent.ACTION_INSTALL_PACKAGE,
            Intent.ACTION_CREATE_SHORTCUT, "android.intent.action.RINGTONE_PICKER", "android.app.action.ADD_DEVICE_ADMIN",
            "android.speech.action.RECOGNIZE_SPEECH", "android.speech.tts.engine.CHECK_TTS_DATA",
            "android.speech.tts.engine.INSTALL_TTS_DATA", "android.intent.action.SET_ALARM", "android.intent.action.SET_TIMER",
            "android.intent.action.SHOW_ALARMS", "android.media.action.STILL_IMAGE_CAMERA", "android.media.action.VIDEO_CAMERA",
            "android.bluetooth.adapter.action.REQUEST_ENABLE", "android.bluetooth.adapter.action.REQUEST_DISCOVERABLE", "android.intent.action.MAIN"));
    static int start(Activities.Record source, String who, int request, Intent i, String type) {
        String scheme = i.getScheme(), action = i.getAction();
        if (Intent.ACTION_CHOOSER.equals(action)) {
            Intent inner = i.getParcelableExtra(Intent.EXTRA_INTENT, Intent.class);
            if (inner != null) return start(source, who, request, inner, inner.getType());
        }
        if (Intent.ACTION_VIEW.equals(action) && ("https".equals(scheme) || "http".equals(scheme) || "mailto".equals(scheme))) {
            Host.send(Host.OPEN_URL, i.getDataString());
            return ActivityManager.START_SUCCESS;
        }
        if (Share.start(source, who, request, i, type)) return ActivityManager.START_SUCCESS;
        if (Documents.ask(source, who, request, i, type)) return ActivityManager.START_SUCCESS;
        Log.i("AXE", "AXE_NO_ACTIVITY " + action);
        // The page of Android that asks whether the app may record the screen. An
        // app in its window has nothing to record, so the answer is no.
        // The same goes for the page that asks whether it may carry all traffic of the device.
        android.content.ComponentName page = i.getComponent();
        boolean vpn = page != null && page.getPackageName().equals("com.android.vpndialogs");
        if (vpn) Permissions.explainVpn();
        if (vpn || page != null && (page.getPackageName().equals("com.android.settings") || page.getClassName().endsWith(".MediaProjectionPermissionActivity"))) {
            Activities.deliver(source, who, request, android.app.Activity.RESULT_CANCELED, null);
            return ActivityManager.START_SUCCESS;
        }
        // The page that asks which certificate of the device the app may use. There is none.
        if ("com.android.keychain.CHOOSER".equals(action)) {
            android.security.IKeyChainAliasCallback asks = android.security.IKeyChainAliasCallback.Stub.asInterface(i.getExtras().getBinder("response"));
            // The app may wait in its answer, so not on this thread.
            if (asks != null) new Thread(() -> {
                try { asks.alias(null); } catch (android.os.RemoteException e) { /* It is gone. */ }
            }, "axe-keychain").start();
            return ActivityManager.START_SUCCESS;
        }
        // Android always has these pages. Here the request ends as if the user
        // had gone back without a choice.
        if (action != null && (action.startsWith("android.settings.") || SYSTEM.contains(action))) {
            Activities.deliver(source, who, request, android.app.Activity.RESULT_CANCELED, null);
            return ActivityManager.START_SUCCESS;
        }
        return ActivityManager.START_INTENT_NOT_RESOLVED;
    }
    static ContentProviderHolder provider(String name) {
        Log.i("AXE", "AXE_NO_PROVIDER " + name);
        return null;
    }
    private External() {}
}
