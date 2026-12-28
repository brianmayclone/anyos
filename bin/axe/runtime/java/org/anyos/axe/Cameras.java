package org.anyos.axe;

import android.graphics.Rect;
import android.hardware.CameraStatus;
import android.hardware.camera2.CameraCharacteristics;
import android.hardware.camera2.CaptureRequest;
import android.hardware.camera2.CaptureResult;
import android.hardware.camera2.ICameraDeviceCallbacks;
import android.hardware.camera2.ICameraDeviceUser;
import android.hardware.camera2.impl.CameraMetadataNative;
import android.hardware.camera2.impl.CaptureResultExtras;
import android.hardware.camera2.impl.PhysicalCaptureResultInfo;
import android.hardware.camera2.params.OutputConfiguration;
import android.hardware.camera2.params.SessionConfiguration;
import android.hardware.camera2.params.StreamConfiguration;
import android.hardware.camera2.params.StreamConfigurationDuration;
import android.hardware.camera2.utils.SubmitInfo;
import android.os.RemoteException;
import android.util.Range;
import android.util.Size;
import android.view.Surface;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/**
 * The camera of the computer as Android's camera service. Apps look for a lens
 * at the back or at the front, so the one camera has both names.
 */
final class Cameras {
    private static final String[] IDS = {"0", "1"};
    private static final long FRAME = 33_333_333;

    static void install() {
        // Further processes of an app have no connection to the desktop.
        if (Pictures.SIZE == null || !Processes.first()) return;
        Services.present("media.camera");
        Packages.camera();
        Services.add("android.hardware.ICameraService", new Cameras());
        Pictures.replace();
    }

    CameraStatus[] addListener(android.hardware.ICameraServiceListener l) {
        CameraStatus[] out = new CameraStatus[IDS.length];
        for (int i = 0; i < out.length; i++) {
            out[i] = new CameraStatus();
            out[i].cameraId = IDS[i];
            out[i].status = 1;
            out[i].unavailablePhysicalCameras = new String[0];
            out[i].clientPackage = "";
        }
        return out;
    }
    void removeListener(android.hardware.ICameraServiceListener l) {}
    int getNumberOfCameras(int type) { return IDS.length; }
    boolean supportsCameraApi(String id, int version) { return true; }
    boolean isHiddenPhysicalCamera(String id) { return false; }
    android.hardware.camera2.utils.ConcurrentCameraIdCombination[] getConcurrentCameraIds() {
        return new android.hardware.camera2.utils.ConcurrentCameraIdCombination[0];
    }
    boolean isConcurrentSessionConfigurationSupported(android.hardware.camera2.utils.CameraIdAndSessionConfiguration[] c, int sdk) { return false; }

    CameraMetadataNative getCameraCharacteristics(String id, int sdk, boolean portrait) { return describe(id); }
    // The same questions before the camera is open
    CameraMetadataNative getSessionCharacteristics(String id, int sdk, boolean portrait, SessionConfiguration c) { return describe(id); }
    CameraMetadataNative createDefaultRequest(String id, int template) { return request(template); }
    boolean isSessionConfigurationWithParametersSupported(String id, SessionConfiguration c) { return Device.possible(c); }

    ICameraDeviceUser connectDevice(ICameraDeviceCallbacks callbacks, String id, String name, String tag, int uid,
            int offset, int sdk, boolean portrait) {
        if (!Packages.granted.contains("android.permission.CAMERA"))
            throw new android.os.ServiceSpecificException(1, "The app has no permission for the camera");
        Device d = new Device(callbacks, id);
        d.start();
        return Services.bind(ICameraDeviceUser.class, d);
    }

    private static <T> void put(CameraMetadataNative m, CameraCharacteristics.Key<T> key, T value) { m.set(key, value); }

    /** The settings that an app starts from. */
    private static CameraMetadataNative request(int template) {
        CameraMetadataNative m = new CameraMetadataNative();
        m.set(CaptureRequest.CONTROL_CAPTURE_INTENT, template);
        m.set(CaptureRequest.CONTROL_MODE, 1);
        m.set(CaptureRequest.CONTROL_AE_MODE, 1);
        m.set(CaptureRequest.CONTROL_AE_TARGET_FPS_RANGE, new Range<>(15, 30));
        m.set(CaptureRequest.CONTROL_AE_PRECAPTURE_TRIGGER, 0);
        m.set(CaptureRequest.CONTROL_AF_MODE, 0);
        m.set(CaptureRequest.CONTROL_AF_TRIGGER, 0);
        m.set(CaptureRequest.CONTROL_AWB_MODE, 1);
        m.set(CaptureRequest.FLASH_MODE, 0);
        m.set(CaptureRequest.JPEG_ORIENTATION, 0);
        m.set(CaptureRequest.JPEG_QUALITY, (byte) 92);
        m.set(CaptureRequest.SCALER_CROP_REGION, new Rect(0, 0, Pictures.SIZE[0], Pictures.SIZE[1]));
        return m;
    }

    static CameraMetadataNative describe(String id) {
        CameraMetadataNative m = new CameraMetadataNative();
        List<StreamConfiguration> streams = new ArrayList<>();
        List<StreamConfigurationDuration> shortest = new ArrayList<>(), stalls = new ArrayList<>();
        for (int format : new int[] {Pictures.BLOB, 0x22, Pictures.YUV})
            for (int[] s : Pictures.sizes()) {
                streams.add(new StreamConfiguration(format, s[0], s[1], false));
                shortest.add(new StreamConfigurationDuration(format, s[0], s[1], FRAME));
                stalls.add(new StreamConfigurationDuration(format, s[0], s[1], format == Pictures.BLOB ? FRAME : 0));
            }
        Rect all = new Rect(0, 0, Pictures.SIZE[0], Pictures.SIZE[1]);
        put(m, CameraCharacteristics.SCALER_AVAILABLE_STREAM_CONFIGURATIONS, streams.toArray(new StreamConfiguration[0]));
        put(m, CameraCharacteristics.SCALER_AVAILABLE_MIN_FRAME_DURATIONS, shortest.toArray(new StreamConfigurationDuration[0]));
        put(m, CameraCharacteristics.SCALER_AVAILABLE_STALL_DURATIONS, stalls.toArray(new StreamConfigurationDuration[0]));
        put(m, CameraCharacteristics.SCALER_AVAILABLE_MAX_DIGITAL_ZOOM, 1f);
        put(m, CameraCharacteristics.SCALER_CROPPING_TYPE, 0);
        put(m, CameraCharacteristics.INFO_SUPPORTED_HARDWARE_LEVEL, 2);
        put(m, CameraCharacteristics.REQUEST_AVAILABLE_CAPABILITIES, new int[] {0});
        put(m, CameraCharacteristics.REQUEST_MAX_NUM_OUTPUT_STREAMS, new int[] {0, 3, 1});
        put(m, CameraCharacteristics.REQUEST_MAX_NUM_INPUT_STREAMS, 0);
        put(m, CameraCharacteristics.REQUEST_PIPELINE_MAX_DEPTH, (byte) 4);
        put(m, CameraCharacteristics.REQUEST_PARTIAL_RESULT_COUNT, 1);
        put(m, CameraCharacteristics.SYNC_MAX_LATENCY, -1);
        put(m, CameraCharacteristics.LENS_FACING, id.equals("1") ? 0 : 1);
        put(m, CameraCharacteristics.LENS_INFO_AVAILABLE_FOCAL_LENGTHS, new float[] {3.6f});
        put(m, CameraCharacteristics.LENS_INFO_AVAILABLE_APERTURES, new float[] {2.4f});
        put(m, CameraCharacteristics.LENS_INFO_MINIMUM_FOCUS_DISTANCE, 0f);
        put(m, CameraCharacteristics.SENSOR_ORIENTATION, 0);
        put(m, CameraCharacteristics.SENSOR_INFO_ACTIVE_ARRAY_SIZE, all);
        put(m, CameraCharacteristics.SENSOR_INFO_PRE_CORRECTION_ACTIVE_ARRAY_SIZE, all);
        put(m, CameraCharacteristics.SENSOR_INFO_PIXEL_ARRAY_SIZE, new Size(all.right, all.bottom));
        put(m, CameraCharacteristics.SENSOR_INFO_PHYSICAL_SIZE, new android.util.SizeF(4.8f, 4.8f * all.bottom / all.right));
        put(m, CameraCharacteristics.SENSOR_INFO_TIMESTAMP_SOURCE, 0);
        put(m, CameraCharacteristics.FLASH_INFO_AVAILABLE, false);
        put(m, CameraCharacteristics.JPEG_AVAILABLE_THUMBNAIL_SIZES, new Size[] {new Size(0, 0)});
        put(m, new CameraCharacteristics.Key<>("android.jpeg.maxSize", int.class), Pictures.room());
        @SuppressWarnings({"unchecked", "rawtypes"}) Range<Integer>[] rates = new Range[] {new Range<>(15, 30), new Range<>(30, 30)};
        put(m, CameraCharacteristics.CONTROL_AE_AVAILABLE_TARGET_FPS_RANGES, rates);
        put(m, CameraCharacteristics.CONTROL_AE_AVAILABLE_MODES, new int[] {1});
        put(m, CameraCharacteristics.CONTROL_AE_AVAILABLE_ANTIBANDING_MODES, new int[] {3});
        put(m, CameraCharacteristics.CONTROL_AE_COMPENSATION_RANGE, new Range<>(0, 0));
        put(m, CameraCharacteristics.CONTROL_AE_COMPENSATION_STEP, new android.util.Rational(0, 1));
        put(m, CameraCharacteristics.CONTROL_AE_LOCK_AVAILABLE, false);
        put(m, CameraCharacteristics.CONTROL_AWB_LOCK_AVAILABLE, false);
        put(m, CameraCharacteristics.CONTROL_AF_AVAILABLE_MODES, new int[] {0});
        put(m, CameraCharacteristics.CONTROL_AWB_AVAILABLE_MODES, new int[] {1});
        put(m, CameraCharacteristics.CONTROL_AVAILABLE_MODES, new int[] {1});
        put(m, CameraCharacteristics.CONTROL_AVAILABLE_EFFECTS, new int[] {0});
        put(m, CameraCharacteristics.CONTROL_AVAILABLE_SCENE_MODES, new int[] {0});
        put(m, CameraCharacteristics.CONTROL_AVAILABLE_VIDEO_STABILIZATION_MODES, new int[] {0});
        put(m, CameraCharacteristics.CONTROL_MAX_REGIONS, new int[] {0, 0, 0});
        put(m, CameraCharacteristics.STATISTICS_INFO_AVAILABLE_FACE_DETECT_MODES, new int[] {0});
        put(m, CameraCharacteristics.STATISTICS_INFO_MAX_FACE_COUNT, 0);
        put(m, CameraCharacteristics.REQUEST_AVAILABLE_REQUEST_KEYS, tags(CaptureRequest.CONTROL_CAPTURE_INTENT, CaptureRequest.CONTROL_MODE,
                CaptureRequest.CONTROL_AE_MODE, CaptureRequest.CONTROL_AE_TARGET_FPS_RANGE, CaptureRequest.CONTROL_AE_PRECAPTURE_TRIGGER,
                CaptureRequest.CONTROL_AF_MODE, CaptureRequest.CONTROL_AF_TRIGGER, CaptureRequest.CONTROL_AWB_MODE, CaptureRequest.FLASH_MODE,
                CaptureRequest.JPEG_ORIENTATION, CaptureRequest.JPEG_QUALITY, CaptureRequest.SCALER_CROP_REGION));
        put(m, CameraCharacteristics.REQUEST_AVAILABLE_RESULT_KEYS, tags(CaptureResult.SENSOR_TIMESTAMP, CaptureResult.CONTROL_MODE,
                CaptureResult.CONTROL_AE_MODE, CaptureResult.CONTROL_AE_STATE, CaptureResult.CONTROL_AF_MODE, CaptureResult.CONTROL_AF_STATE,
                CaptureResult.CONTROL_AWB_MODE, CaptureResult.CONTROL_AWB_STATE, CaptureResult.FLASH_MODE, CaptureResult.FLASH_STATE,
                CaptureResult.JPEG_ORIENTATION, CaptureResult.JPEG_QUALITY, CaptureResult.SCALER_CROP_REGION));
        put(m, CameraCharacteristics.REQUEST_AVAILABLE_CHARACTERISTICS_KEYS, tags(CameraCharacteristics.LENS_FACING,
                CameraCharacteristics.SENSOR_ORIENTATION, CameraCharacteristics.INFO_SUPPORTED_HARDWARE_LEVEL, CameraCharacteristics.FLASH_INFO_AVAILABLE,
                CameraCharacteristics.SENSOR_INFO_ACTIVE_ARRAY_SIZE, CameraCharacteristics.CONTROL_AF_AVAILABLE_MODES,
                CameraCharacteristics.CONTROL_AE_AVAILABLE_MODES, CameraCharacteristics.REQUEST_AVAILABLE_CAPABILITIES));
        return m;
    }

    private static int[] tags(Object... keys) {
        int[] out = new int[keys.length];
        for (int i = 0; i < out.length; i++)
            out[i] = (keys[i] instanceof CaptureRequest.Key ? ((CaptureRequest.Key<?>) keys[i]).getNativeKey()
                    : keys[i] instanceof CaptureResult.Key ? ((CaptureResult.Key<?>) keys[i]).getNativeKey()
                    : ((CameraCharacteristics.Key<?>) keys[i]).getNativeKey()).getTag();
        return out;
    }

    /** Where pictures go: a view, a texture, or a reader of the app. */
    private static final class Target {
        final long window;
        final int w, h, format;
        Target(Surface s) {
            window = Pictures.open(s);
            long size = window == 0 ? 0 : Pictures.size(window);
            w = (int) (size >> 32) & ~1;
            h = (int) size & ~1;
            format = window == 0 ? 0 : Pictures.format(window);
        }
    }

    private static final class Shot {
        int request, index;
        CaptureRequest settings;
        List<Surface> targets;
    }

    private static final class Device extends Thread implements Pictures.User {
        private final ICameraDeviceCallbacks callbacks;
        private final String id;
        private final Map<Integer, List<Surface>> streams = new HashMap<>();
        private final Map<Surface, Target> targets = new HashMap<>();
        private final ArrayDeque<Shot> once = new ArrayDeque<>();
        private List<Shot> always = new ArrayList<>();
        private int turn, requests, nextStream;
        private long frame;
        private boolean closed, busy;

        Device(ICameraDeviceCallbacks callbacks, String id) {
            super("camera " + id);
            setDaemon(true);
            this.callbacks = callbacks;
            this.id = id;
        }

        // Setting up
        void beginConfigure() {}
        int[] endConfigure(int mode, CameraMetadataNative settings, long time) { return new int[0]; }
        boolean isSessionConfigurationSupported(SessionConfiguration c) { return possible(c); }
        static boolean possible(SessionConfiguration c) {
            for (OutputConfiguration o : c.getOutputConfigurations())
                for (Surface s : o.getSurfaces()) if (s != null && !s.isValid()) return false;
            return c.getInputConfiguration() == null;
        }
        synchronized int createStream(OutputConfiguration c) {
            int stream = nextStream++;
            streams.put(stream, new ArrayList<>());
            updateOutputConfiguration(stream, c);
            return stream;
        }
        void finalizeOutputConfigurations(int stream, OutputConfiguration c) { updateOutputConfiguration(stream, c); }
        synchronized void updateOutputConfiguration(int stream, OutputConfiguration c) {
            List<Surface> before = streams.get(stream), now = new ArrayList<>();
            for (Surface s : c.getSurfaces()) if (s != null) now.add(s);
            for (Surface s : now) if (!targets.containsKey(s)) targets.put(s, new Target(s));
            streams.put(stream, now);
            if (before != null) drop(before);
        }
        synchronized void deleteStream(int stream) {
            List<Surface> gone = streams.remove(stream);
            if (gone != null) drop(gone);
        }
        private void drop(List<Surface> surfaces) {
            for (Surface s : surfaces) {
                boolean used = false;
                for (List<Surface> l : streams.values()) used |= l.contains(s);
                Target t = used ? null : targets.remove(s);
                if (t != null) Pictures.close(t.window);
            }
        }
        void prepare(int stream) throws RemoteException { callbacks.onPrepared(stream); }
        void prepare2(int max, int stream) throws RemoteException { callbacks.onPrepared(stream); }
        void tearDown(int stream) {}
        CameraMetadataNative getCameraInfo() { return describe(id); }
        void setCameraAudioRestriction(int mode) {}
        int getGlobalAudioRestriction() { return 0; }

        CameraMetadataNative createDefaultRequest(int template) { return request(template); }

        // Requests
        SubmitInfo submitRequest(CaptureRequest r, boolean repeat) { return submitRequestList(new CaptureRequest[] {r}, repeat); }
        synchronized SubmitInfo submitRequestList(CaptureRequest[] list, boolean repeat) {
            if (closed) throw new android.os.ServiceSpecificException(4, "The camera is closed");
            int request = requests++;
            List<Shot> shots = new ArrayList<>();
            for (CaptureRequest r : list) {
                Shot s = new Shot();
                s.request = request;
                s.index = shots.size();
                s.settings = r;
                s.targets = new ArrayList<>(r.getTargets());
                shots.add(s);
            }
            long last;
            if (repeat) {
                last = stopRepeating();
                always = shots;
            } else {
                once.addAll(shots);
                last = frame + once.size() - 1; // These come before anything that repeats.
            }
            notifyAll();
            return new SubmitInfo(request, last);
        }
        private long stopRepeating() {
            boolean any = !always.isEmpty() && turn > 0;
            always = new ArrayList<>();
            turn = 0;
            return any ? frame - 1 : -1;
        }
        synchronized long cancelRequest(int request) {
            return !always.isEmpty() && always.get(0).request == request ? stopRepeating() : -1;
        }
        long flush() {
            long last;
            synchronized (this) { last = stopRepeating(); }
            waitUntilIdle();
            synchronized (this) { return Math.max(last, frame - 1); }
        }
        synchronized void waitUntilIdle() {
            long end = android.os.SystemClock.uptimeMillis() + 3000;
            while (!closed && (busy || !once.isEmpty()) && android.os.SystemClock.uptimeMillis() < end)
                try { wait(100); } catch (InterruptedException e) { return; }
        }
        void disconnect() { finish(); }
        @Override public void evicted() {
            if (finish()) error(0);
        }
        private synchronized boolean finish() {
            if (closed) return false;
            closed = true;
            once.clear();
            always.clear();
            notifyAll();
            return true;
        }
        private void error(int code) {
            try { callbacks.onDeviceError(code, extras(null, 0)); } catch (RemoteException e) { }
        }

        private static CaptureResultExtras extras(Shot s, long frame) {
            return new CaptureResultExtras(s == null ? -1 : s.request, s == null ? 0 : s.index, 0, 0, frame, 1, -1, null, -1, -1, -1, false, 0);
        }

        @Override public void run() {
            Pictures.take(this);
            try { film(); } catch (RemoteException e) { finish(); }
            synchronized (this) {
                for (Target t : targets.values()) Pictures.close(t.window);
                targets.clear();
            }
            Pictures.release(this);
        }

        private void film() throws RemoteException {
            long number = 0;
            boolean idle = true;
            while (true) {
                synchronized (this) {
                    while (!closed && once.isEmpty() && always.isEmpty() && idle)
                        try { wait(); } catch (InterruptedException e) { return; }
                    if (closed) return;
                }
                long next = Pictures.next(number, 100);
                if (next < 0) {
                    Pictures.over();
                    if (finish()) error(next == Pictures.REFUSED ? 6 : next == Pictures.ENDED ? 0 : 1);
                    return;
                }
                if (next == 0) continue;
                number = next;
                Shot shot;
                long mine;
                synchronized (this) {
                    if (closed) return;
                    shot = !once.isEmpty() ? once.poll() : always.isEmpty() ? null : always.get(turn++ % always.size());
                    busy = shot != null;
                    mine = shot == null ? 0 : frame++;
                }
                if (shot == null) {
                    if (!idle) callbacks.onDeviceIdle();
                    idle = true;
                    continue;
                }
                idle = false;
                try { capture(shot, mine); }
                finally { synchronized (this) { busy = false; notifyAll(); } }
            }
        }

        private void capture(Shot shot, long mine) throws RemoteException {
            long time = System.nanoTime();
            CaptureResultExtras extras = extras(shot, mine);
            callbacks.onCaptureStarted(extras, time);
            Byte quality = shot.settings.get(CaptureRequest.JPEG_QUALITY);
            synchronized (this) {
                for (Surface s : shot.targets) {
                    Target t = targets.get(s);
                    if (t == null || t.window == 0) continue;
                    if (t.format == Pictures.BLOB) {
                        byte[] file = Pictures.jpeg(t.w, t.h, quality == null ? 92 : quality);
                        if (file != null) Pictures.photo(t.window, file, Pictures.room(), time);
                    } else {
                        Pictures.paint(t.window, t.w, t.h, t.format, time);
                    }
                }
            }
            CameraMetadataNative m = new CameraMetadataNative(shot.settings.getNativeCopy());
            Integer trigger = shot.settings.get(CaptureRequest.CONTROL_AE_PRECAPTURE_TRIGGER);
            m.set(CaptureResult.SENSOR_TIMESTAMP, time);
            m.set(CaptureResult.SENSOR_FRAME_DURATION, FRAME);
            m.set(CaptureResult.REQUEST_PIPELINE_DEPTH, (byte) 1);
            m.set(CaptureResult.CONTROL_AE_STATE, trigger != null && trigger == 1 ? 5 : 2);
            m.set(CaptureResult.CONTROL_AF_STATE, 0);
            m.set(CaptureResult.CONTROL_AWB_STATE, 2);
            m.set(CaptureResult.FLASH_STATE, 0);
            m.set(CaptureResult.LENS_STATE, 0);
            m.set(CaptureResult.STATISTICS_FACE_DETECT_MODE, 0);
            callbacks.onResultReceived(m, extras, new PhysicalCaptureResultInfo[0]);
        }
    }
}
