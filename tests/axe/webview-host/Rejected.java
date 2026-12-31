import android.graphics.Canvas;
import android.net.LocalSocket;
import org.anyos.axe.WebPage;
import java.io.PipedOutputStream;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.concurrent.TimeUnit;

/** An older service keeps the previous document when it rejects LoadStatic. */
public class Rejected extends Pictures {
    static int pixel(WebPage page) {
        Canvas canvas = new Canvas();
        page.draw(canvas);
        return canvas.pixel;
    }

    static int staticRequest() throws Exception {
        byte[] sent = LocalSocket.sent.poll(3, TimeUnit.SECONDS);
        expect(sent != null && sent[4] == 10, "missing LoadStatic");
        return ByteBuffer.wrap(sent).order(ByteOrder.LITTLE_ENDIAN).getInt(12);
    }

    public static void main(String[] args) throws Exception {
        String mode = args.length == 0 ? "current" : args[0];
        boolean twice = mode.equals("twice");
        boolean pictureInFlight = mode.equals("picture");
        boolean late = mode.equals("late") || mode.equals("static");
        wire = new PipedOutputStream(LocalSocket.in);
        boolean[] drained = {false};
        WebPage page = new WebPage(view, link -> drained[0] = link.equals(BASE + "barrier"), title -> {}, progress -> {}, scroll -> {}, url -> {});
        try {
            request(1);
            inject(report(0x10001,4).putInt(1));
            request(2); request(11);
            page.load("first", BASE, "text/html", true);
            request(4);
            inject(report(3,20).putInt(37).putInt(1).putInt(1).putInt(4).putInt(2));
            wire.write(0);
            Runnable first = picture(0);
            page.load("static", BASE+"static/", "text/html", false);
            int task = staticRequest();
            first.run();
            ack(0);
            expect(pixel(page) == 0 && view.changes == 0, "premature picture");
            if (pictureInFlight) {
                picture(1).run();
                ack(1);
            }
            int second = 0;
            if (twice) {
                page.load("again", BASE+"again/", "text/html", false);
                second = staticRequest();
                expect(second != task, "reused static task");
            }
            if (late) {
                boolean scripts = mode.equals("late");
                page.load("third", BASE+"third/", "text/html", scripts);
                request(scripts ? 4 : 10);
            }
            inject(report(0x10006,0).putInt(12,task));
            if (twice) inject(report(0x10006,0).putInt(12,second));
            // The navigation callback follows any restoration work in the UI queue.
            event("barrier").run();
            while (!drained[0]) {
                Runnable next = view.queue.poll(3, TimeUnit.SECONDS);
                expect(next != null, "missing UI barrier");
                next.run();
            }
            expect((late ? BASE+"third/" : BASE).equals(page.url()), "wrong URL after rejection");
            expect(pixel(page) == (late ? 0 : pictureInFlight ? 0xff000002 : 0xff000001), "wrong picture after rejection");
            expect(view.changes == (late ? 0 : 1), "wrong invalidation count");
            page.resize(2, 2);
            request(5); // No executable fallback or duplicate READ before this request.
            System.out.println("LoadStatic task=" + task + " mode=" + mode + " READ, URL and picture OK");
        } finally {
            page.close();
            wire.close();
        }
    }
}
