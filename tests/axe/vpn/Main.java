package org.anyos.test.vpn;

import android.app.Activity;
import android.content.Intent;
import android.net.VpnService;
import android.os.Bundle;
import android.util.Log;

/** Asks for a VPN as every such app does. The answer is no, and the app goes on. */
public class Main extends Activity {
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        Intent ask = VpnService.prepare(this);
        Log.i("VPN_TEST", "asks with " + ask);
        startActivityForResult(ask, 7);
    }
    @Override protected void onActivityResult(int request, int result, Intent data) {
        Log.i("VPN_TEST", request == 7 && result == RESULT_CANCELED ? "VPN_TEST_OK" : "VPN_TEST_FAILED " + result);
    }
}
