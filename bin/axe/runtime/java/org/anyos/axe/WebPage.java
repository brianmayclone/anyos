package org.anyos.axe;

import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.net.LocalSocket;
import android.net.LocalSocketAddress;
import android.system.Os;
import android.util.Log;
import android.view.MotionEvent;
import android.view.ViewConfiguration;
import android.webkit.ValueCallback;
import android.webkit.WebView;
import java.io.DataInputStream;
import java.io.FileDescriptor;
import java.io.IOException;
import java.io.OutputStream;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.CharacterCodingException;
import java.nio.charset.StandardCharsets;
import java.util.Base64;
import java.util.LinkedHashMap;
import java.util.concurrent.Executors;
import java.util.concurrent.ExecutorService;

/** One page, drawn by a service of anyOS. Wire format in libs/libwebwire/include/webwire.h. */
public final class WebPage {
    private static final int LIMIT = 1 << 20;
    private static final int HELLO = 1, OPEN = 2, LOAD = 4, RESIZE = 5,
            POINTER = 6, SCROLL = 7, SCRIPT = 8, READ = 9, LOAD_STATIC = 10, WATCH_NAVIGATION = 11;
    private static final int WELCOME = 1, STATE = 2, MEMORY = 3, PICTURE = 4, RESULT = 5,
            UNSUPPORTED = 6, NAVIGATION = 7;
    private static final int WATCH_TASK = 2;
    /** What the owner of a page hears besides what the page itself tells. */
    public interface Owner {
        /** Runs on the main thread. The queue of a view waits until the view is in a window. */
        void post(Runnable work);
        /** Nobody answers. */
        void waiting();
        /** The page is gone although nobody closed it. */
        void lost();
    }
    private final WebView view;
    private final Owner owner;
    /** Pixels of Android for one of the page. */
    private final float density;
    private final String service;
    private final ValueCallback<String> navigation;
    private final ValueCallback<String> titleChanged;
    private final ValueCallback<Integer> progressChanged;
    private final ValueCallback<Integer> scrollChanged;
    private final ValueCallback<String> finished;
    private final ExecutorService writer = Executors.newSingleThreadExecutor();
    // Guarded by this. Cancel outstanding scripts in submission order.
    private final LinkedHashMap<Integer, ValueCallback<String>> pending = new LinkedHashMap<>();
    private volatile LocalSocket socket;
    private OutputStream output;
    private DataInputStream input;
    private volatile boolean closed;
    // The same view and base URL can be reused for a different document.
    private static final class Document {
        String url;
        String title;
        int progress;
        boolean completed;
        int contentHeight;
        int scrollY;
        Document(String url) { this.url = url; }
    }
    private volatile Document document = new Document(null);
    public String url() { return document.url; }
    public String title() { return document.title; }
    public int progress() { return document.progress; }
    /** In pixels of the page, and of Android. */
    public int contentHeight() { return document.contentHeight; }
    public int height() { return large(document.contentHeight); }
    private int large(int length) { return Math.round(length * density); }
    private int small(int length) { return Math.round(length / density); }
    // UI thread only. The high half of the wire's u32 tasks identifies static loads.
    private int reportedY = -1;
    private int staticTask;
    private Document previous;
    private Bitmap deferred;
    private Bitmap image;
    private Paint smooth;
    private int task = WATCH_TASK;
    // Only the reader touches the shared buffers.
    private FileDescriptor fd;
    private int number, width, height, stride;

    public static boolean available() {
        return System.getenv("AXE_WEB") != null;
    }

    /** For text of the app only, without scripts. */
    public static boolean showsText() { return System.getenv("AXE_WEB_TEXT") != null; }

    public WebPage(WebView view, ValueCallback<String> navigation, ValueCallback<String> titleChanged,
                   ValueCallback<Integer> progressChanged, ValueCallback<Integer> scrollChanged,
                   ValueCallback<String> finished) {
        this(view, navigation, titleChanged, progressChanged, scrollChanged, finished, new Owner() {
            @Override public void post(Runnable work) { view.post(work); }
            @Override public void waiting() {}
            @Override public void lost() {}
        }, "AXE_WEB", 1, -1);
    }

    public WebPage(WebView view, ValueCallback<String> navigation, ValueCallback<String> titleChanged,
                   ValueCallback<Integer> progressChanged, ValueCallback<Integer> scrollChanged,
                   ValueCallback<String> finished, Owner owner, String service, float density, int background) {
        this.owner = owner;
        this.service = System.getenv(service);
        this.density = density;
        this.navigation = navigation;
        this.titleChanged = titleChanged;
        this.progressChanged = progressChanged;
        this.scrollChanged = scrollChanged;
        this.finished = finished;
        this.view = view;
        writer.execute(() -> {
            try {
                if (!connect()) return;
                output = socket.getOutputStream();
                input = new DataInputStream(socket.getInputStream());
                output.write(frame(HELLO, 0, 1));
                receive(true);
                new Thread(this::read, "AXE web pictures").start();
            } catch (Exception e) {
                fail(e);
            }
        });
        send(frame(OPEN, 0, 1, 1, 1000, background));
        send(frame(WATCH_NAVIGATION, WATCH_TASK, 1));
    }

    // The launcher does not wait for the service either.
    private boolean connect() throws IOException, InterruptedException {
        LocalSocketAddress address = new LocalSocketAddress(service,
                LocalSocketAddress.Namespace.ABSTRACT);
        for (int attempt = 0; !closed; attempt++) {
            LocalSocket next = new LocalSocket();
            try {
                next.connect(address);
            } catch (IOException e) {
                next.close();
                if (attempt >= 200) throw e;
                // The service may just have ended with its last page.
                if (attempt % 10 == 0) owner.waiting();
                Thread.sleep(50);
                continue;
            }
            synchronized (this) {
                if (!closed) {
                    socket = next;
                    return true;
                }
            }
            next.close();
        }
        return false;
    }

    private static ByteBuffer buffer(int size) {
        return ByteBuffer.allocate(size).order(ByteOrder.LITTLE_ENDIAN);
    }

    private static byte[] frame(int kind, int task, Object... fields) {
        int length = 0;
        for (int i = 0; i < fields.length; i++) {
            if (fields[i] instanceof String) {
                String s = (String) fields[i];
                if (s.length() > LIMIT) return null;
                fields[i] = s.getBytes(StandardCharsets.UTF_8);
                length += ((byte[]) fields[i]).length;
            }
            length += 4;
            if (length > LIMIT) return null;
        }
        ByteBuffer b = buffer(16 + length);
        b.putInt(length).putInt(kind).putInt(1).putInt(task);
        for (Object value : fields) {
            if (value instanceof Integer) b.putInt((int) value);
            else {
                byte[] text = (byte[]) value;
                b.putInt(text.length).put(text);
            }
        }
        return b.array();
    }

    private synchronized void send(byte[] bytes) {
        if (closed || bytes == null) return;
        writer.execute(() -> {
            try {
                if (!closed) output.write(bytes);
            } catch (IOException e) {
                fail(e);
            }
        });
    }

    public boolean isClosed() { return closed; }

    /** Decode local loadData input before changing the active page. */
    public static String decodeHtml(String encoded) {
        if (encoded == null || encoded.length() > 2 * LIMIT) return null;
        try {
            String compact = encoded.replace(" ", "").replace("\t", "")
                    .replace("\r", "").replace("\n", "");
            byte[] bytes = Base64.getDecoder().decode(compact);
            if (bytes.length > LIMIT) return null;
            return StandardCharsets.UTF_8.newDecoder().decode(ByteBuffer.wrap(bytes)).toString();
        } catch (IllegalArgumentException | CharacterCodingException invalid) {
            return null;
        }
    }

    public void resize(int w, int h) {
        send(frame(RESIZE, 0, Math.max(1, small(w)), Math.max(1, small(h)), 1000));
    }
    public void load(String text, String base, String mime, boolean scripts) {
        // Older services reject LoadStatic. Never retry it as executable HTML.
        int id = scripts ? 0 : (staticTask - 1) | Integer.MIN_VALUE;
        byte[] request = frame(scripts ? LOAD : LOAD_STATIC, id, text, base, mime);
        if (request == null || closed) return;
        // The provider sends only text/html. A legacy service rejects every
        // static load, so a burst must keep the page preceding the entire burst.
        if (scripts) {
            previous = null;
            deferred = null;
        } else {
            staticTask = id;
            if (previous == null) previous = document;
        }
        document = new Document(base);
        send(request);
    }
    public void draw(Canvas canvas) {
        // Surf has already scrolled this viewport. Cancel Android's canvas offset.
        if (image == null) return;
        if (density == 1) {
            canvas.drawBitmap(image, 0, view.getScrollY(), null);
            return;
        }
        if (smooth == null) smooth = new Paint(Paint.FILTER_BITMAP_FLAG);
        canvas.save();
        canvas.translate(0, view.getScrollY());
        canvas.scale(density, density);
        canvas.drawBitmap(image, 0, 0, smooth);
        canvas.restore();
    }

    public int verticalOffset(int viewportHeight) {
        if (closed || viewportHeight <= 0) return 0;
        return Math.max(0, Math.min(large(document.scrollY), height() - viewportHeight));
    }

    // The delegate also receives Android's notification for a Surf STATE.
    // In that case the document already holds this position.
    public int scrollTo(int y, int viewportHeight) {
        if (closed || viewportHeight <= 0) return 0;
        if (reportedY >= 0 && y == reportedY) return y;
        int target = Math.max(0, Math.min(y, height() - viewportHeight));
        // A nested scroll invalidates the previous echo. A listener may
        // return to the original value before the outer notification runs.
        if (reportedY >= 0) reportedY = target;
        if (target != verticalOffset(viewportHeight)) {
            document.scrollY = small(target);
            send(frame(SCROLL, 0, 0, document.scrollY, 0));
        }
        return target;
    }

    // In pixels of the page.
    public boolean pageScroll(boolean down, boolean edge, int viewportHeight) {
        if (closed || viewportHeight <= 0 || height() <= viewportHeight) return false;
        viewportHeight = small(viewportHeight);
        int bottom = document.contentHeight - viewportHeight;
        int offset = Math.max(0, Math.min(document.scrollY, bottom));
        if (down ? offset >= bottom : offset <= 0) return false;
        int y = edge ? (down ? bottom : 0) : (down ? viewportHeight : -viewportHeight);
        send(frame(SCROLL, 0, 0, y, edge ? 0 : 1));
        // A second call on this UI turn may reverse direction before STATE arrives.
        // Each new report replaces the estimate, including after layout changes.
        long target = edge ? y : (long) offset + y;
        document.scrollY = (int) Math.max(0L, Math.min(bottom, target));
        return true;
    }

    public boolean scroll(MotionEvent event) {
        if (closed || event.getActionMasked() != MotionEvent.ACTION_SCROLL) return false;
        float factor = ViewConfiguration.get(view.getContext()).getScaledVerticalScrollFactor() / density;
        int dy = Math.round(-event.getAxisValue(MotionEvent.AXIS_VSCROLL) * factor);
        if (dy == 0) return false;
        send(frame(SCROLL, 0, 0, dy, 1));
        return true;
    }

    public boolean touch(MotionEvent event) {
        int action;
        switch (event.getActionMasked()) {
            case MotionEvent.ACTION_MOVE: action = 0; break;
            case MotionEvent.ACTION_DOWN: action = 1; break;
            case MotionEvent.ACTION_UP: action = 2; break;
            case MotionEvent.ACTION_CANCEL: action = 3; break;
            default: return false;
        }
        int x = (int) (event.getX() * 1000 / density), y = (int) (event.getY() * 1000 / density);
        int time = (int) event.getEventTime();
        if (action == 1) send(frame(POINTER, 0, 0, 0, x, y, time));
        send(frame(POINTER, 0, action, 0, x, y, time));
        return true;
    }

    public synchronized void evaluate(String script, ValueCallback<String> callback) {
        if (task == Integer.MAX_VALUE) task = WATCH_TASK;
        byte[] bytes = frame(SCRIPT, ++task, script);
        if (closed || bytes == null) {
            if (callback != null) owner.post(() -> callback.onReceiveValue("null"));
            return;
        }
        if (callback != null) pending.put(task, callback);
        send(bytes);
    }

    private static String text(ByteBuffer b) throws IOException {
        int size = b.getInt();
        if (size < 0 || size > b.remaining()) throw new IOException("Invalid text");
        byte[] bytes = new byte[size];
        b.get(bytes);
        return new String(bytes, StandardCharsets.UTF_8);
    }

    private void read() {
        try {
            while (!closed) receive(false);
        } catch (Exception e) {
            fail(e);
        } finally {
            release(fd);
        }
    }

    private void receive(boolean greeting) throws Exception {
        ByteBuffer head = buffer(16);
        input.readFully(head.array());
        // Invalidate queued UI work on load. The wire has no document ID
        // for older reports whose headers have not yet reached this reader.
        Document loaded = document;
        int length = head.getInt(), kind = head.getShort(), flags = head.getShort();
        if (length < 0 || length > LIMIT || head.getInt() != 1 || greeting != (kind == WELCOME)
                || flags != (kind == WELCOME || kind == RESULT || kind == UNSUPPORTED ? 1 : 0))
            throw new IOException("Invalid web report");
        int id = head.getInt();
        ByteBuffer b = buffer(length);
        input.readFully(b.array());
        switch (kind) {
            case WELCOME:
                if (length != 4 || b.getInt() != 1) throw new IOException("Unsupported web version");
                break;
            case NAVIGATION: {
                String address = text(b);
                if (id != 0 || b.remaining() != 4 || (b.getInt() & ~1) != 0)
                    throw new IOException("Invalid navigation report");
                // History replacement is not an HTTP redirect.
                owner.post(() -> {
                    if (!closed && loaded == document) navigation.onReceiveValue(address);
                });
                break;
            }
            case UNSUPPORTED:
                if (id == WATCH_TASK) break; // Older services cannot report links.
                if (id >= 0) throw new IOException("Unsupported web request");
                // Only this request failed. Keep the service alive even if this
                // is its last client. Only the app can request another load.
                Log.w("AXE", "AXE_WEB_UNSUPPORTED LoadStatic");
                owner.post(() -> {
                    if (closed || id != staticTask || previous == null) return;
                    // The service kept the old page. Never replay queued links.
                    document.url = previous.url;
                    document.title = previous.title;
                    document.progress = previous.progress;
                    document.completed = previous.completed;
                    document.contentHeight = previous.contentHeight;
                    document.scrollY = previous.scrollY;
                    previous = null;
                    if (deferred != null) {
                        image = deferred;
                        deferred = null;
                        view.invalidate();
                    }
                });
                break;
            case STATE: {
                String address = text(b), title = text(b);
                // Progress, history flags, scroll offsets and content size.
                if (id != 0 || b.remaining() != 7 * 4) throw new IOException("Invalid web state");
                int progress = b.getInt();
                if (progress < 0 || progress > 1000 || (b.getInt() & ~1) != 0 || (b.getInt() & ~1) != 0)
                    throw new IOException("Invalid web state");
                // At the supported scale (1000), Surf's document height is in CSS pixels.
                int scrollY = b.getInt(b.limit() - 12);
                int height = b.getInt(b.limit() - 4);
                if (height < 0) throw new IOException("Invalid web content height");
                owner.post(() -> {
                    if (closed || loaded != document || !address.equals(loaded.url)) return;
                    loaded.contentHeight = height;
                    loaded.scrollY = scrollY;
                    reportedY = verticalOffset(view.getHeight());
                    try {
                        scrollChanged.onReceiveValue(reportedY);
                    } finally {
                        reportedY = -1;
                    }
                    // An app scroll listener can replace the document synchronously.
                    if (closed || loaded != document) return;
                    boolean changed = !title.equals(loaded.title);
                    loaded.title = title;
                    // Report completion only at 1000 thousandths.
                    int percent = progress / 10;
                    if (loaded.progress != percent) {
                        loaded.progress = percent;
                        progressChanged.onReceiveValue(percent);
                    }
                    // A client may load another document or destroy the view here.
                    if (changed && !closed && loaded == document) titleChanged.onReceiveValue(title);
                    // Open also reports about:blank before any load request.
                    if (!closed && loaded == document && !loaded.completed && progress == 1000
                            && !"about:blank".equalsIgnoreCase(address) && !address.isEmpty()) {
                        loaded.completed = true;
                        finished.onReceiveValue(address);
                    }
                });
                break;
            }
            case MEMORY: memory(b); break;
            case PICTURE: picture(b.getInt(), b.getInt(), loaded); break;
            case RESULT:
                String value = text(b);
                String result = text(b).isEmpty() ? value : "null";
                // Keep close() from posting cancellations between removal
                // of a completed request and enqueueing its result.
                synchronized (this) {
                    ValueCallback<String> callback = pending.remove(id);
                    if (callback != null) owner.post(() -> callback.onReceiveValue(result));
                }
                break;
            default: throw new IOException("Unsupported web report " + kind);
        }
    }

    private static void release(FileDescriptor file) {
        if (file != null) try { Os.close(file); } catch (Exception ignored) {}
    }

    private void memory(ByteBuffer b) throws Exception {
        number = b.getInt();
        width = b.getInt();
        height = b.getInt();
        stride = b.getInt();
        if (width <= 0 || height <= 0 || width > 16384 || height > 16384 ||
                stride < width * 4 || stride % 4 != 0 || b.getInt() != 2 ||
                (long) stride * height * 2 > (64 << 20)) throw new IOException("Invalid web size");
        int marker = input.read();
        FileDescriptor[] files = socket.getAncillaryFileDescriptors();
        if (marker != 0 || files == null || files.length != 1) {
            if (files != null) for (FileDescriptor file : files) release(file);
            throw new IOException("Missing web memory");
        }
        release(fd);
        fd = files[0];
        if (Os.fstat(fd).st_size < 2L * stride * height) throw new IOException("Short web memory");
    }

    private void picture(int memory, int slot, Document loaded) throws Exception {
        if (fd == null || memory != number || slot < 0 || slot > 1)
            throw new IOException("Unexpected web picture");
        int size = stride * height;
        ByteBuffer bytes = buffer(size);
        for (int at = 0; at < size;) {
            int n = Os.pread(fd, bytes.array(), at, size - at, (long) slot * size + at);
            if (n <= 0) throw new IOException("Short web picture");
            at += n;
        }
        int[] pixels = new int[size / 4];
        bytes.asIntBuffer().get(pixels);
        Bitmap copy = Bitmap.createBitmap(pixels, 0, stride / 4, width, height, Bitmap.Config.ARGB_8888);
        owner.post(() -> {
            if (closed) return;
            if (loaded == document) {
                // A picture has no task ID and cannot confirm a load.
                deferred = null;
                image = copy;
                view.invalidate();
            } else if (loaded == previous) {
                deferred = copy;
            }
            // Even a discarded picture occupies a slot until acknowledged.
            send(frame(READ, 0, memory, slot));
        });
    }

    private void fail(Exception e) {
        boolean ended = !closed;
        if (ended) Log.w("AXE", "Web page disconnected", e);
        close();
        if (ended) owner.post(owner::lost);
    }

    public synchronized void close() {
        if (closed) return;
        closed = true;
        writer.shutdown();
        try { if (socket != null) socket.close(); } catch (IOException ignored) {}
        for (ValueCallback<String> callback : pending.values()) {
            owner.post(() -> callback.onReceiveValue("null"));
        }
        pending.clear();
    }
}
