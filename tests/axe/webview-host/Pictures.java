import android.graphics.Canvas;
import android.net.LocalSocket;
import org.anyos.axe.WebPage;
import java.io.PipedOutputStream;
import java.util.concurrent.TimeUnit;
import java.util.Arrays;

public class Pictures extends Queued {
    static Runnable picture(int slot) throws Exception {
        inject(report(4,8).putInt(37).putInt(slot));
        Runnable work = view.queue.poll(3, TimeUnit.SECONDS);
        expect(work != null, "missing picture " + slot);
        return work;
    }
    static void ack(int slot) throws Exception {
        byte[] sent = LocalSocket.sent.poll(3, TimeUnit.SECONDS);
        expect(Arrays.equals(sent, report(9,8).putInt(37).putInt(slot).array()), "bad READ "+slot);
    }
    public static void main(String[] args) throws Exception {
        wire = new PipedOutputStream(LocalSocket.in);
        WebPage page = new WebPage(view, link -> { throw new AssertionError(); }, title -> {}, progress -> {}, scroll -> {}, url -> {});
        try {
            request(1);
            inject(report(0x10001,4).putInt(1));
            request(2); request(11);
            page.load("first", BASE, "text/html", true);
            request(4);
            inject(report(3,20).putInt(37).putInt(1).putInt(1).putInt(4).putInt(2));
            wire.write(0);
            Runnable old = picture(0);
            page.load("second", BASE, "text/html", true);
            request(4);
            old.run();
            ack(0);
            Canvas canvas = new Canvas();
            page.draw(canvas);
            expect(canvas.pixel == 0, "old pixel");
            expect(view.changes == 0, "old invalidate");
            picture(1).run();
            ack(1);
            page.draw(canvas);
            expect(canvas.pixel == 0xff000002 && view.changes == 1, "new pixel");
            expect(canvas.top == 0, "initial draw offset");
            view.scrollY = 87;
            page.draw(canvas);
            expect(canvas.top == view.getScrollY(), "bitmap must compensate for view scroll");
            Runnable closed = picture(0);
            page.close();
            closed.run();
            expect(view.changes == 1, "invalidate after close");
            System.out.println("invalidations="+view.changes+" READ(37,0) READ(37,1) latest pixel OK");
        } finally {
            page.close();
            wire.close();
        }
    }
}
