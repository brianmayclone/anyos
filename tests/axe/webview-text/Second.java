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

/** Letters of several scripts and emoji, in a second process of the app. */
public final class Second extends Activity {
    private static final String[] ROWS = {"Latin <b>bold</b> <i>italic</i>", "\u0416\u0443\u043a \u0394\u03ad\u03bb\u03c4\u03b1",
        "\ud83d\ude00\ud83c\udf4e\ud83d\ude97"};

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
