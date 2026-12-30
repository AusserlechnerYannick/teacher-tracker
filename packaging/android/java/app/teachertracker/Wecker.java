package app.teachertracker;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;

/** Läuft zur Uhrzeit einer Erinnerung, nach dem Einschalten und nach einem Update der App. */
public class Wecker extends BroadcastReceiver {
    @Override
    public void onReceive(Context kontext, Intent intent) {
        PendingResult fertig = goAsync();
        Context app = kontext.getApplicationContext();
        new Thread(() -> {
            try {
                Dienst.einrichten(app);
                Dienst.meldeFaelliges(app);
            } finally {
                fertig.finish();
            }
        }).start();
    }
}
