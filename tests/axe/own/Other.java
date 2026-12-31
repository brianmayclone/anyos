package org.anyos.test.own;

import android.app.Service;
import android.content.Intent;
import android.os.IBinder;
import java.io.File;

/** The same files from another process of the app. */
public class Other extends Service {
    @Override public int onStartCommand(Intent i, int flags, int id) {
        try {
            File there = new File(Main.PICTURES, "Own/first.txt"), mine = new File(Main.PICTURES, "Own/other.txt");
            Main.check("other process reads", Main.read(there).equals("one two") && there.length() == 7);
            Main.write(mine, "other", false);
            Main.check("other process writes", mine.length() == 5);
        } catch (Exception e) {
            Main.check("other process " + e, false);
        }
        Main.done("OTHER");
        return START_NOT_STICKY;
    }
    @Override public IBinder onBind(Intent i) { return null; }
}
