package org.anyos.test.maps;

import android.app.Activity;
import android.graphics.Color;
import android.os.Bundle;
import android.util.Log;
import com.google.android.gms.maps.*;
import com.google.android.gms.maps.internal.*;
import com.google.android.gms.maps.model.*;

/** Shows a map with a marker and a circle as apps do that use Google Maps, and names each step that worked. */
public class Main extends Activity {
    private static final LatLng CENTER = new LatLng(52.5163, 13.3777);
    private MapView view;

    private static void step(String text) { Log.i("MapsTest", "MAPS_TEST " + text); }

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        view = new MapView(this, new GoogleMapOptions().camera(new CameraPosition(CENTER, 13, 0, 0)));
        view.onCreate(state);
        setContentView(view);
        step("view");
        view.getMapAsync(this::ready);
    }

    /** The free library has no public way to these functions, those of Google call the same interface. */
    private void ready(GoogleMap map) {
        step("ready");
        try {
            java.lang.reflect.Field field = GoogleMap.class.getDeclaredField("delegate");
            field.setAccessible(true);
            IGoogleMapDelegate to = (IGoogleMapDelegate) field.get(map);
            to.addMarker(new MarkerOptions().position(CENTER).title("Brandenburg Gate").visible(true).alpha(1));
            to.setOnMarkerClickListener(new IOnMarkerClickListener.Stub() {
                @Override public boolean onMarkerClick(com.google.android.gms.maps.model.internal.IMarkerDelegate m) { step("marker clicked"); return false; }
            });
            to.setOnMapLoadedCallback(new IOnMapLoadedCallback.Stub() {
                @Override public void onMapLoaded() { step("loaded"); }
            });
        } catch (ReflectiveOperationException | android.os.RemoteException e) {
            Log.e("MapsTest", "MAPS_TEST failed", e);
        }
        map.addCircle(new CircleOptions().center(CENTER).radius(400).strokeColor(Color.BLUE).strokeWidth(6).fillColor(0x300000ff));
        map.animateCamera(CameraUpdateFactory.newCameraPosition(new CameraPosition(CENTER, 14, 0, 0)));
        view.postDelayed(() -> step("zoom " + Math.round(map.getCameraPosition().zoom)), 4000);
    }

    @Override protected void onStart() { super.onStart(); view.onStart(); }
    @Override protected void onResume() { super.onResume(); view.onResume(); }
    @Override protected void onPause() { view.onPause(); super.onPause(); }
    @Override protected void onStop() { view.onStop(); super.onStop(); }
    @Override protected void onDestroy() { view.onDestroy(); super.onDestroy(); }
}
