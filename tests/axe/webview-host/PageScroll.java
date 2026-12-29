import android.net.LocalSocket;
import org.anyos.axe.WebPage;
import java.io.PipedOutputStream;
import java.util.Arrays;
import java.util.concurrent.TimeUnit;

public class PageScroll extends Queued {
    static void position(int y, int height) throws Exception {
        Titles.state(BASE, "Scrolling", y, 1000, height);
        Titles.next().run();
    }

    static void move(WebPage page, boolean down, boolean edge, Integer target) throws Exception {
        expect(page.pageScroll(down, edge, 317) == (target != null), "unexpected scroll result for " + target);
        if (target == null) return;
        byte[] sent = LocalSocket.sent.poll(3, TimeUnit.SECONDS);
        byte[] expected = report(7, 12).putInt(0).putInt(target).putInt(edge ? 0 : 1).array();
        expect(Arrays.equals(sent, expected), "expected scroll " + target + ", got " + Arrays.toString(sent));
    }

    public static void main(String[] args) throws Exception {
        wire = new PipedOutputStream(LocalSocket.in);
        WebPage page = new WebPage(view, link -> {}, title -> {}, progress -> {});
        try {
            request(1);
            inject(report(0x10001, 4).putInt(1));
            request(2); request(11);
            page.load("first", BASE, "text/html", true);
            request(4);
            move(page, true, false, null);
            position(0, 1200);
            move(page, false, false, null);
            expect(!page.pageScroll(true, true, 0), "empty viewport");
            move(page, true, false, 317);
            // Reverse before the service has reported the first step.
            move(page, false, false, -317);
            move(page, false, false, null);
            move(page, true, false, 317);
            position(317, 1200);
            move(page, true, true, 883);
            position(883, 1200);
            move(page, true, true, null);
            move(page, false, false, -317);
            move(page, true, false, 317);
            move(page, true, false, null);
            move(page, false, false, -317);
            position(566, 1200);
            move(page, false, true, 0);
            move(page, false, false, null);
            move(page, true, true, 883);
            move(page, true, false, null);
            position(12, 1200);
            move(page, false, false, -317);
            move(page, false, false, null);
            position(875, 1200);
            move(page, true, false, 317);
            move(page, true, false, null);
            position(0, 300);
            move(page, true, true, null);
            position(0, 317);
            move(page, true, false, null);
            // A no-op must not have queued a frame ahead of this resize.
            page.resize(400, 317);
            request(5);
            position(0, 1200);
            page.close();
            move(page, true, false, null);
            System.out.println("Page scroll steps, edges and limits OK");
        } finally {
            page.close();
            wire.close();
        }
    }
}
