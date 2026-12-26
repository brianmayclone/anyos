package org.anyos.test.partner;

import android.app.PendingIntent;
import android.content.*;
import android.os.*;
import android.util.Base64;
import java.net.HttpURLConnection;
import java.net.URL;
import java.security.*;
import java.security.interfaces.ECPublicKey;
import java.security.spec.ECGenParameterSpec;
import java.util.function.Consumer;

/** Registers with a key made up for this run, and sends an empty web push to itself. */
final class Echo {
    static void run(Context c, Consumer<String> say) {
        try {
            KeyPairGenerator g = KeyPairGenerator.getInstance("EC");
            g.initialize(new ECGenParameterSpec("secp256r1"));
            KeyPair keys = g.generateKeyPair();
            ECPublicKey open = (ECPublicKey) keys.getPublic();
            byte[] point = new byte[65];
            point[0] = 4;
            copy(open.getW().getAffineX().toByteArray(), point, 1);
            copy(open.getW().getAffineY().toByteArray(), point, 33);
            String key = text(point);
            Intent i = new Intent("com.google.iid.TOKEN_REQUEST").setPackage("com.google.android.gms");
            i.putExtra("app", PendingIntent.getBroadcast(c, 0, new Intent("nothing").setPackage(c.getPackageName()), PendingIntent.FLAG_IMMUTABLE));
            // Sending to the same made-up name in every run was always refused as "expired".
            String sub = "wp:https://example.invalid/#" + java.util.UUID.randomUUID();
            i.putExtra("sender", key).putExtra("subscription", key).putExtra("X-subscription", key);
            i.putExtra("subtype", sub).putExtra("X-subtype", sub).putExtra("scope", "GCM").putExtra("X-scope", "GCM").putExtra("kid", "|ID|1|");
            i.putExtra("google.messenger", new Messenger(new Handler(Looper.getMainLooper(), m -> {
                Bundle b = m.obj instanceof Intent ? ((Intent) m.obj).getExtras() : m.getData();
                String to = b == null ? null : b.getString("registration_id");
                if (to == null) { say.accept("no registration: " + (b == null ? null : b.getString("error"))); return true; }
                say.accept("registered");
                new Thread(() -> {
                    // A new address can be refused for some seconds.
                    for (int left = 6; ; left--) {
                        String done = send(c, to.substring(to.lastIndexOf('|') + 1).replaceFirst("^:", ""), key, keys.getPrivate());
                        say.accept(done);
                        if (left == 1 || !done.startsWith("refused")) return;
                        SystemClock.sleep(5000);
                    }
                }).start();
                return true;
            })));
            c.sendBroadcast(i);
            say.accept("asked for messages to itself");
        } catch (GeneralSecurityException e) { say.accept("failed " + e); }
    }
    private static String send(Context c, String to, String key, PrivateKey own) {
        try {
            String head = text("{\"typ\":\"JWT\",\"alg\":\"ES256\"}".getBytes()) + "." + text(("{\"aud\":\"https://fcm.googleapis.com\",\"exp\":"
                    + (System.currentTimeMillis() / 1000 + 3600) + ",\"sub\":\"mailto:test@example.invalid\"}").getBytes());
            Signature s = Signature.getInstance("SHA256withECDSA");
            s.initSign(own);
            s.update(head.getBytes());
            byte[] der = s.sign(), raw = new byte[64];  // 30 len 02 len r 02 len s
            int r = der[3];
            copy(java.util.Arrays.copyOfRange(der, 4, 4 + r), raw, 0);
            copy(java.util.Arrays.copyOfRange(der, 6 + r, der.length), raw, 32);
            String may = "vapid t=" + head + "." + text(raw) + ", k=" + key;
            // For a message while the app is closed. Only this app can read it.
            try (java.io.FileOutputStream out = c.openFileOutput("later.txt", 0)) { out.write((to + "\n" + may + "\n").getBytes()); }
            HttpURLConnection h = (HttpURLConnection) new URL("https://fcm.googleapis.com/fcm/send/" + to).openConnection();
            h.setRequestMethod("POST");
            h.setRequestProperty("TTL", "60");
            h.setRequestProperty("Urgency", "high");
            h.setRequestProperty("Authorization", may);
            h.setDoOutput(true);
            h.setFixedLengthStreamingMode(0);
            h.getOutputStream().close();
            int code = h.getResponseCode();
            if (code / 100 == 2) return "sent " + code;
            // Nothing of the address: it would let others send too.
            byte[] why = new byte[300];
            int n = h.getErrorStream() == null ? 0 : Math.max(0, h.getErrorStream().read(why));
            return "refused " + code + " " + new String(why, 0, n).replaceAll("<[^>]*>|\\s+", " ").trim()
                    + " (address of " + to.length() + ", " + to.split(":").length + " parts)";
        } catch (GeneralSecurityException | java.io.IOException e) { return "not sent " + e; }
    }
    /** 32 bytes without a sign, right aligned. */
    private static void copy(byte[] n, byte[] to, int at) {
        int size = Math.min(32, n.length);
        System.arraycopy(n, n.length - size, to, at + 32 - size, size);
    }
    private static String text(byte[] b) { return Base64.encodeToString(b, Base64.URL_SAFE | Base64.NO_WRAP | Base64.NO_PADDING); }
    private Echo() {}
}
