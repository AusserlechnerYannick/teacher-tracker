package app.teachertracker;

import android.Manifest;
import android.app.NativeActivity;
import android.content.pm.PackageManager;
import android.os.Build;
import android.os.Bundle;

/** Das App-Fenster. Die Oberfläche zeichnet Rust, hier steht nur, was allein Java kann. */
public class Haupt extends NativeActivity {
    @Override
    protected void onCreate(Bundle zustand) {
        super.onCreate(zustand);
        Dienst.einrichten(this);
        String recht = Manifest.permission.POST_NOTIFICATIONS;
        if (Build.VERSION.SDK_INT >= 33
                && checkSelfPermission(recht) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(new String[] {recht}, 1);
        }
    }

    // Ab hier ruft Rust auf.

    public void wecker(long zeitpunkt) {
        Dienst.wecker(this, zeitpunkt);
    }

    public void melde(String titel, String text) {
        Dienst.zeige(this, titel, text);
    }
}
