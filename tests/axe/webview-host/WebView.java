package android.webkit;
import java.util.concurrent.*;
public class WebView {
    public final BlockingQueue<Runnable> queue = new LinkedBlockingQueue<>();
    public boolean post(Runnable work) { return queue.add(work); }
    public android.content.Context getContext() { throw new AssertionError(); }
    public int changes;
    public int scrollY;
    public int getHeight() { return 300; }
    public int getScrollY() { return scrollY; }
    public void invalidate() { changes++; }
}
