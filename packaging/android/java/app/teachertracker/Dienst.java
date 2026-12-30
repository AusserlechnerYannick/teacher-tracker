package app.teachertracker;

import android.app.AlarmManager;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.job.JobInfo;
import android.app.job.JobParameters;
import android.app.job.JobScheduler;
import android.app.job.JobService;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.os.Build;
import android.util.Log;
import java.util.Calendar;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/** Prüft alle 15 Minuten im Hintergrund, auch wenn die App geschlossen ist. */
public class Dienst extends JobService {
    private static final int AUFGABE = 1;
    private static final long ABSTAND = 15 * 60 * 1000; // öfter erlaubt Android nicht
    private static final String KANAL = "schule";

    @Override
    public boolean onStartJob(JobParameters auftrag) {
        new Thread(() -> {
            int stunde = Calendar.getInstance().get(Calendar.HOUR_OF_DAY);
            if (stunde >= 5 && stunde < 22) { // nachts weder WebUntis noch Handy wecken
                zeigeAlle(this, Nativ.holen(this, ordner(this)));
                meldeFaelliges(this);
            }
            jobFinished(auftrag, false);
        }).start();
        return true;
    }

    @Override
    public boolean onStopJob(JobParameters auftrag) {
        return false; // der nächste Lauf kommt ohnehin
    }

    static void einrichten(Context kontext) {
        JobScheduler planer = kontext.getSystemService(JobScheduler.class);
        if (planer.getPendingJob(AUFGABE) == null) {
            planer.schedule(
                    new JobInfo.Builder(AUFGABE, new ComponentName(kontext, Dienst.class))
                            .setPeriodic(ABSTAND)
                            .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
                            .setPersisted(true)
                            .build());
        }
    }

    /** Nur einer zur selben Zeit, sonst käme eine Meldung doppelt. */
    static synchronized void meldeFaelliges(Context kontext) {
        JSONObject antwort = zeigeAlle(kontext, Nativ.faellig(kontext, ordner(kontext)));
        wecker(kontext, antwort.optLong("naechste"));
    }

    private static String ordner(Context kontext) {
        return kontext.getFilesDir().getAbsolutePath();
    }

    private static JSONObject zeigeAlle(Context kontext, String json) {
        try {
            JSONObject antwort = new JSONObject(json);
            JSONArray meldungen = antwort.getJSONArray("meldungen");
            for (int i = 0; i < meldungen.length(); i++) {
                JSONObject m = meldungen.getJSONObject(i);
                zeige(kontext, m.getString("titel"), m.getString("text"));
            }
            return antwort;
        } catch (JSONException e) {
            Log.e("TeacherTracker", "Unerwartete Antwort", e);
            return new JSONObject();
        }
    }

    static void zeige(Context kontext, String titel, String text) {
        NotificationManager verwalter = kontext.getSystemService(NotificationManager.class);
        verwalter.createNotificationChannel(
                new NotificationChannel(
                        KANAL, "Schule und Erinnerungen", NotificationManager.IMPORTANCE_HIGH));
        Intent oeffnen = new Intent(kontext, Haupt.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        Notification meldung =
                new Notification.Builder(kontext, KANAL)
                        .setSmallIcon(R.drawable.meldung)
                        .setContentTitle(titel)
                        .setContentText(text)
                        .setStyle(new Notification.BigTextStyle().bigText(text))
                        .setContentIntent(
                                PendingIntent.getActivity(
                                        kontext, 0, oeffnen, PendingIntent.FLAG_IMMUTABLE))
                        .setAutoCancel(true)
                        .build();
        verwalter.notify((titel + text).hashCode(), meldung);
    }

    /** Stellt den Wecker für die nächste Erinnerung, 0 stellt ihn ab. */
    static void wecker(Context kontext, long zeitpunkt) {
        AlarmManager uhr = kontext.getSystemService(AlarmManager.class);
        PendingIntent wecken =
                PendingIntent.getBroadcast(
                        kontext,
                        0,
                        new Intent(kontext, Wecker.class),
                        PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        if (zeitpunkt <= 0) {
            uhr.cancel(wecken);
        } else if (Build.VERSION.SDK_INT >= 31 && !uhr.canScheduleExactAlarms()) {
            uhr.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, zeitpunkt, wecken);
        } else {
            uhr.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, zeitpunkt, wecken);
        }
    }
}
