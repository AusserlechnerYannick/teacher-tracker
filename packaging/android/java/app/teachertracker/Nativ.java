package app.teachertracker;

import android.content.Context;

/** Der Rust-Teil, siehe src/android.rs. Beide Antworten sind JSON. */
final class Nativ {
    static {
        System.loadLibrary("teacher_tracker");
    }

    /** Holt Neues aus dem Internet. */
    static native String holen(Context kontext, String ordner);

    /** Was jetzt zu melden ist und wann die nächste Erinnerung fällig wird. */
    static native String faellig(Context kontext, String ordner);

    private Nativ() {}
}
