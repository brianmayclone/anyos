package org.anyos.test.media;

import android.app.Service;
import android.content.Intent;
import android.database.Cursor;
import android.os.Bundle;
import android.os.IBinder;
import android.os.Message;
import android.os.Messenger;
import android.os.RemoteException;
import android.provider.MediaStore;

/** Looks into the collection from a second process of the app. */
public class Other extends Service {
    @Override public IBinder onBind(Intent i) { return null; }
    @Override public int onStartCommand(Intent i, int flags, int id) {
        Message m = Message.obtain();
        Bundle b = new Bundle();
        b.putInt("pid", android.os.Process.myPid());
        try (Cursor c = getContentResolver().query(MediaStore.Audio.Media.EXTERNAL_CONTENT_URI, new String[] {"_id"}, "_display_name=?", new String[] {i.getStringExtra("name")}, null)) {
            b.putInt("count", c.getCount());
        }
        m.setData(b);
        try { ((Messenger) i.getParcelableExtra("back")).send(m); } catch (RemoteException e) { throw new RuntimeException(e); }
        return START_NOT_STICKY;
    }
}
