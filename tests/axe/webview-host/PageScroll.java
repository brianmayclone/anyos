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
        if (target != null) frame(target, edge);
    }

    static void frame(int target, boolean edge) throws Exception {
        byte[] sent = LocalSocket.sent.poll(3, TimeUnit.SECONDS);
        byte[] expected = report(7, 12).putInt(0).putInt(target).putInt(edge ? 0 : 1).array();
        expect(Arrays.equals(sent, expected), "expected scroll " + target + ", got " + Arrays.toString(sent));
    }

    public static void main(String[] args) throws Exception {
        wire = new PipedOutputStream(LocalSocket.in);
        WebPage[] active = new WebPage[1];
        WebPage page = new WebPage(view, link -> {}, title -> {}, progress -> {}, y -> {
            if (y != 217) return;
            WebPage current = active[0];
            current.scrollTo(517, 300);
            current.scrollTo(217, 300);
            expect(current.verticalOffset(300) == 217, "listener return discarded");
            expect(current.pageScroll(true, false, 300), "listener page step");
            current.scrollTo(y, 300); // outer notification from Android
            expect(current.verticalOffset(300) == 517, "outer echo undid page step");
        }, url -> {});
        active[0] = page;
        try {
            request(1);
            inject(report(0x10001, 4).putInt(1));
            request(2); request(11);
            page.load("first", BASE, "text/html", true);
            request(4);
            expect(page.verticalOffset(317) == 0, "offset before first state");
            expect(page.scrollTo(200, 317) == 0, "scroll before first state");
            move(page, true, false, null);
            position(217, 1200);
            frame(517, true);
            frame(217, true);
            frame(300, false);
            position(0, 1200);
            move(page, false, false, null);
            expect(!page.pageScroll(true, true, 0), "empty viewport");
            move(page, true, false, 317);
            expect(page.verticalOffset(317) == 317, "estimated step");
            // Reverse before the service has reported the first step.
            move(page, false, false, -317);
            expect(page.verticalOffset(317) == 0, "estimated reversal");
            move(page, false, false, null);
            move(page, true, false, 317);
            position(317, 1200);
            move(page, true, true, 883);
            expect(page.verticalOffset(317) == 883, "estimated bottom");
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
            expect(page.verticalOffset(317) == 12, "state replaces estimate");
            move(page, false, false, -317);
            expect(page.verticalOffset(317) == 0, "estimated top clamp");
            move(page, false, false, null);
            position(875, 1200);
            move(page, true, false, 317);
            expect(page.verticalOffset(317) == 883, "estimated bottom clamp");
            move(page, true, false, null);
            position(-1, 1200);
            expect(page.verticalOffset(317) == 0, "negative state offset");
            position(1100, 1200);
            expect(page.verticalOffset(317) == 883 && page.verticalOffset(400) == 800,
                    "state offset beyond viewport limit");
            expect(page.verticalOffset(0) == 0 && page.verticalOffset(-1) == 0, "invalid viewport");
            expect(page.verticalOffset(1200) == 0 && page.verticalOffset(1201) == 0, "content fits");
            position(883, 1200);
            expect(page.pageScroll(false, false, 400), "step after viewport grew");
            request(7);
            expect(page.verticalOffset(400) == 400, "step starts at resized bottom");
            position(0, 300);
            move(page, true, true, null);
            position(0, 317);
            move(page, true, false, null);
            // A no-op must not have queued a frame ahead of this resize.
            page.resize(400, 317);
            request(5);
            position(125, 1200);
            expect(page.scrollTo(125, 317) == 125, "state echo");
            expect(page.scrollTo(451, 317) == 451, "absolute scroll");
            frame(451, true);
            expect(page.verticalOffset(317) == 451 && page.scrollTo(451, 317) == 451, "estimated echo");
            expect(page.scrollTo(Integer.MAX_VALUE, 317) == 883, "absolute bottom");
            frame(883, true);
            position(883, 1200);
            expect(page.scrollTo(999, 317) == 883, "clamped bottom echo");
            expect(page.scrollTo(-10, 317) == 0, "absolute top");
            frame(0, true);
            expect(page.scrollTo(-1, 317) == 0, "clamped top echo");
            page.resize(400, 317);
            request(5);
            position(125, 1200);
            expect(page.verticalOffset(317) == 125, "offset before close");
            page.close();
            expect(page.scrollTo(200, 317) == 0, "scroll after close");
            expect(page.verticalOffset(317) == 0, "closed page offset");
            move(page, true, false, null);
            System.out.println("Page scroll steps, edges and limits OK");
        } finally {
            page.close();
            wire.close();
        }
    }
}
