package org.anyos.axe;

import android.app.PendingIntent;
import android.content.pm.ParceledListSlice;
import android.media.*;
import android.media.session.*;
import android.os.*;
import java.lang.reflect.Method;
import java.util.List;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.concurrent.atomic.AtomicInteger;

/** Media sessions and playback identifiers within the app. */
final class Media {
    static void install() {
        Services.add("android.media.session.ISessionManager", new Sessions());
        Services.add("android.media.metrics.IMediaMetricsManager", new Metrics());
        Services.add("android.media.IMediaRouterService", new Router());
    }

    static final class Metrics {
        private final AtomicInteger count = new AtomicInteger();
        private String next() { return "axe" + count.incrementAndGet(); }
        String getPlaybackSessionId(int u) { return next(); }
        String getRecordingSessionId(int u) { return next(); }
        String getTranscodingSessionId(int u) { return next(); }
        String getEditingSessionId(int u) { return next(); }
        String getBundleSessionId(int u) { return next(); }
    }

    static final class Sessions {
        ISession createSession(String pkg, ISessionCallback callback, String tag, Bundle info, int user) {
            Session s = new Session();
            s.name = pkg; s.callback = callback; s.tag = tag; s.info = info;
            s.controller = Services.bind(ISessionController.class, new Controller(s));
            return Services.bind(ISession.class, s);
        }
        List<MediaSession.Token> getSessions(android.content.ComponentName c, int user) { return new java.util.ArrayList<>(); }
        boolean isTrusted(String pkg, int pid, int uid) { return Packages.info.packageName.equals(pkg); }
    }

    private interface Notice { void send(ISessionControllerCallback c) throws RemoteException; }

    static final class Session {
        String name, tag;
        Bundle info, extras;
        ISessionCallback callback;
        ISessionController controller;
        MediaMetadata metadata;
        PlaybackState state;
        List<MediaSession.QueueItem> queue;
        CharSequence title;
        PendingIntent launch;
        long flags;
        int rating;
        MediaController.PlaybackInfo volume = new MediaController.PlaybackInfo(MediaController.PlaybackInfo.PLAYBACK_TYPE_LOCAL,
                2, 15, 15, new AudioAttributes.Builder().setLegacyStreamType(AudioManager.STREAM_MUSIC).build(), null);
        final List<ISessionControllerCallback> watchers = new CopyOnWriteArrayList<>();

        private void tell(Notice n) {
            for (ISessionControllerCallback c : watchers) try { n.send(c); } catch (RemoteException e) { watchers.remove(c); }
        }
        ISessionController getController() { return controller; }
        IBinder getBinderForSetQueue() {
            return new ParcelableListBinder<>(MediaSession.QueueItem.class, l -> {
                queue = l;
                tell(c -> c.onQueueChanged(l == null ? null : new ParceledListSlice<>(l)));
            });
        }
        void resetQueue() { queue = null; tell(c -> c.onQueueChanged(null)); }
        void setQueueTitle(CharSequence t) { title = t; tell(c -> c.onQueueTitleChanged(t)); }
        void setMetadata(MediaMetadata m, long duration, String description) { metadata = m; tell(c -> c.onMetadataChanged(m)); }
        void setPlaybackState(PlaybackState s) { state = s; tell(c -> c.onPlaybackStateChanged(s)); }
        void setExtras(Bundle b) { extras = b; tell(c -> c.onExtrasChanged(b)); }
        void sendEvent(String event, Bundle b) { tell(c -> c.onEvent(event, b)); }
        void setFlags(int f) { flags = f; }
        void setRatingType(int r) { rating = r; }
        void setLaunchPendingIntent(PendingIntent p) { launch = p; }
        void setPlaybackToRemote(int control, int max, String id) {
            volume = new MediaController.PlaybackInfo(MediaController.PlaybackInfo.PLAYBACK_TYPE_REMOTE, control, max,
                    volume.getCurrentVolume(), volume.getAudioAttributes(), id);
            tell(c -> c.onVolumeInfoChanged(volume));
        }
        void destroySession() { tell(ISessionControllerCallback::onSessionDestroyed); watchers.clear(); }
    }

    /** Requests become callbacks of the session with the caller's identity. */
    static final class Controller implements Services.Fallback {
        private final Session s;
        Controller(Session s) { this.s = s; }
        MediaMetadata getMetadata() { return s.metadata; }
        PlaybackState getPlaybackState() { return s.state; }
        ParceledListSlice getQueue() { return s.queue == null ? null : new ParceledListSlice<>(s.queue); }
        CharSequence getQueueTitle() { return s.title; }
        Bundle getExtras() { return s.extras; }
        Bundle getSessionInfo() { return s.info == null ? new Bundle() : s.info; }
        PendingIntent getLaunchPendingIntent() { return s.launch; }
        String getPackageName() { return s.name; }
        String getTag() { return s.tag; }
        long getFlags() { return s.flags; }
        int getRatingType() { return s.rating; }
        MediaController.PlaybackInfo getVolumeAttributes() { return s.volume; }
        void registerCallback(String p, ISessionControllerCallback c) { s.watchers.add(c); }
        void unregisterCallback(ISessionControllerCallback c) { s.watchers.removeIf(x -> x.asBinder() == c.asBinder()); }
        boolean sendMediaButton(String p, android.view.KeyEvent e) throws RemoteException {
            android.content.Intent i = new android.content.Intent(android.content.Intent.ACTION_MEDIA_BUTTON);
            i.putExtra(android.content.Intent.EXTRA_KEY_EVENT, e);
            s.callback.onMediaButtonFromController(p, android.os.Process.myPid(), android.os.Process.myUid(), i);
            return true;
        }
        @Override public boolean call(Method m, Object[] args) throws Throwable {
            String name = m.getName();
            name = name.equals("sendCommand") ? "onCommand" : name.equals("sendCustomAction") ? "onCustomAction"
                    : name.equals("skipToQueueItem") ? "onSkipToTrack"
                    : "on" + Character.toUpperCase(name.charAt(0)) + name.substring(1);
            for (Method c : ISessionCallback.class.getMethods()) if (c.getName().equals(name) && c.getParameterCount() == args.length + 2) {
                Object[] all = new Object[args.length + 2];
                all[0] = args[0];
                all[1] = android.os.Process.myPid();
                all[2] = android.os.Process.myUid();
                System.arraycopy(args, 1, all, 3, args.length - 1);
                c.invoke(s.callback, all);
                return true;
            }
            return false;
        }
    }
    private Media() {}

    /** Where sound goes: to what the user has chosen in anyOS. Apps see it as the speaker. */
    static final class Router {
        private static final String PROVIDER = "com.android.server.media/.SystemMediaRoute2Provider", NAME = "Speaker";
        java.util.List<android.media.MediaRoute2Info> getSystemRoutes() {
            java.util.List<android.media.MediaRoute2Info> routes = new java.util.ArrayList<>();
            routes.add(new android.media.MediaRoute2Info.Builder(android.media.MediaRoute2Info.ROUTE_ID_DEVICE, NAME)
                    .addFeature(android.media.MediaRoute2Info.FEATURE_LIVE_AUDIO).addFeature(android.media.MediaRoute2Info.FEATURE_LIVE_VIDEO)
                    .addFeature(android.media.MediaRoute2Info.FEATURE_LOCAL_PLAYBACK)
                    .setProviderId(PROVIDER).setSystemRoute(true).setType(android.media.MediaRoute2Info.TYPE_BUILTIN_SPEAKER)
                    .setConnectionState(android.media.MediaRoute2Info.CONNECTION_STATE_CONNECTED).build());
            return routes;
        }
        android.media.RoutingSessionInfo getSystemSessionInfoForPackage(String app) {
            return new android.media.RoutingSessionInfo.Builder("SYSTEM_SESSION", "").setProviderId(PROVIDER).setName(NAME)
                    .setSystemSession(true).addSelectedRoute(android.media.MediaRoute2Info.ROUTE_ID_DEVICE).build();
        }
    }
}
