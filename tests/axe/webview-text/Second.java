package org.anyos.test.webtext;

import android.app.Activity;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Color;
import android.os.Bundle;
import android.os.Handler;
import android.os.Process;
import android.util.Log;
import android.webkit.WebView;

/** Letters of several scripts, emoji and pictures inside the text, in a second process of the app. */
public final class Second extends Activity {
    private static final String[] ROWS = {"Latin <b>bold</b> <i>italic</i>", "\u0416\u0443\u043a \u0394\u03ad\u03bb\u03c4\u03b1",
        "\ud83d\ude00\ud83c\udf4e\ud83d\ude97",
        "<img width=30 height=30 src='data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=='>",
        "<img src='data:image/jpeg;base64,/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAA0JCgsKCA0LCgsODg0PEyAVExISEyccHhcgLikxMC4pLSwzOko+MzZGNywtQFdBRkxOUlNSMj5aYVpQYEpRUk//2wBDAQ4ODhMREyYVFSZPNS01T09PT09PT09PT09PT09PT09PT09PT09PT09PT09PT09PT09PT09PT09PT09PT09PT0//wAARCAAeACgDASIAAhEBAxEB/8QAHwAAAQUBAQEBAQEAAAAAAAAAAAECAwQFBgcICQoL/8QAtRAAAgEDAwIEAwUFBAQAAAF9AQIDAAQRBRIhMUEGE1FhByJxFDKBkaEII0KxwRVS0fAkM2JyggkKFhcYGRolJicoKSo0NTY3ODk6Q0RFRkdISUpTVFVWV1hZWmNkZWZnaGlqc3R1dnd4eXqDhIWGh4iJipKTlJWWl5iZmqKjpKWmp6ipqrKztLW2t7i5usLDxMXGx8jJytLT1NXW19jZ2uHi4+Tl5ufo6erx8vP09fb3+Pn6/8QAHwEAAwEBAQEBAQEBAQAAAAAAAAECAwQFBgcICQoL/8QAtREAAgECBAQDBAcFBAQAAQJ3AAECAxEEBSExBhJBUQdhcRMiMoEIFEKRobHBCSMzUvAVYnLRChYkNOEl8RcYGRomJygpKjU2Nzg5OkNERUZHSElKU1RVVldYWVpjZGVmZ2hpanN0dXZ3eHl6goOEhYaHiImKkpOUlZaXmJmaoqOkpaanqKmqsrO0tba3uLm6wsPExcbHyMnK0tPU1dbX2Nna4uPk5ebn6Onq8vP09fb3+Pn6/9oADAMBAAIRAxEAPwDGooorgPrgooooAKKKKACiiigAooooAKKKKAP/2Q=='>"};

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        WebView view = new WebView(this);
        setContentView(view);
        StringBuilder text = new StringBuilder("<style>body{margin:0}div{height:60px;font-size:30px;line-height:60px;overflow:hidden}</style>");
        for (String row : ROWS) text.append("<div>").append(row).append("</div>");
        view.loadDataWithBaseURL(null, text.toString(), "text/html", "utf-8", null);
        new Handler().postDelayed(() -> report(view), 5000);
    }

    private static void report(WebView view) {
        Bitmap all = Bitmap.createBitmap(view.getWidth(), view.getHeight(), Bitmap.Config.ARGB_8888);
        view.draw(new Canvas(all));
        float density = view.getResources().getDisplayMetrics().density;
        StringBuilder rows = new StringBuilder();
        for (int row = 0; row < ROWS.length; row++) {
            int drawn = 0, colored = 0;
            for (int y = Math.round(row * 60 * density); y < Math.round((row + 1) * 60 * density); y++) {
                for (int x = 0; x < all.getWidth(); x++) {
                    int color = all.getPixel(x, y);
                    int high = Math.max(Color.red(color), Math.max(Color.green(color), Color.blue(color)));
                    int low = Math.min(Color.red(color), Math.min(Color.green(color), Color.blue(color)));
                    if (low < 200) drawn++;
                    if (high - low > 80) colored++;
                }
            }
            rows.append(' ').append(drawn).append('/').append(colored);
        }
        String[] found = rows.toString().trim().split(" ");
        boolean right = Process.myPid() != 1;
        for (int row = 0; row < ROWS.length; row++) {
            String[] counts = found[row].split("/");
            right &= Integer.parseInt(counts[0]) > 150 && (row < 2 || Integer.parseInt(counts[1]) > 150);
        }
        Log.i("WEBTEXT", (right ? "WEBTEXT_SECOND PASS" : "WEBTEXT_SECOND FAIL") + " drawn/colored" + rows);
    }
}
