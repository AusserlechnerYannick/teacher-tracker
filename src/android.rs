// Verbindung zum Java-Teil in packaging/android/java: Meldungen und der Dienst, der auch bei geschlossener App läuft.

use std::path::Path;
use std::sync::Once;

use jni::objects::{JClass, JObject, JString, JValue};
use jni::{JNIEnv, JavaVM};
use serde_json::json;

use crate::schule::{self, Meldung};

/// Ruft eine Methode der laufenden Activity auf. Fehler dort dürfen die App nicht beenden.
fn activity<T>(
    f: impl FnOnce(&mut JNIEnv, &JObject) -> Result<T, jni::errors::Error>,
) -> Result<T, String> {
    let app = crate::ANDROID.get().ok_or("App noch nicht bereit.")?;
    // SAFETY: Beide Zeiger liefert android-activity, sie gelten, solange die App läuft.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }.map_err(|e| e.to_string())?;
    let haupt = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
    let mut env = vm.attach_current_thread().map_err(|e| e.to_string())?;
    let ergebnis = env.with_local_frame(8, |env| f(env, &haupt));
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_describe();
        let _ = env.exception_clear();
    }
    ergebnis.map_err(|e| e.to_string())
}

/// Zeitpunkt der nächsten Erinnerung in Millisekunden seit 1970, 0 = keine.
pub fn wecker(zeitpunkt: i64) -> Result<(), String> {
    activity(|env, haupt| {
        env.call_method(haupt, "wecker", "(J)V", &[JValue::Long(zeitpunkt)])?;
        Ok(())
    })
}

pub fn melde(m: &Meldung) -> Result<(), String> {
    activity(|env, haupt| {
        let (titel, text) = (env.new_string(&m.titel)?, env.new_string(&m.text)?);
        env.call_method(
            haupt,
            "melde",
            "(Ljava/lang/String;Ljava/lang/String;)V",
            &[JValue::Object(&titel), JValue::Object(&text)],
        )?;
        Ok(())
    })
}

pub fn schluesselbund_oeffnen() -> Result<(), String> {
    let store = android_native_keyring_store::Store::new_with_configuration(
        &std::collections::HashMap::new(),
    )
    .map_err(|e| e.to_string())?;
    keyring_core::set_default_store(store);
    Ok(())
}

/// Der Dienst läuft in einem eigenen Prozess, dort hat niemand sonst Android vorbereitet.
fn dienst_vorbereiten(env: &JNIEnv, kontext: &JObject) {
    static EINMAL: Once = Once::new();
    EINMAL.call_once(|| {
        android_logger::init_once(
            android_logger::Config::default().with_max_level(log::LevelFilter::Info),
        );
        let (Ok(vm), Ok(kontext)) = (env.get_java_vm(), env.new_global_ref(kontext)) else {
            return;
        };
        // SAFETY: Läuft genau einmal je Prozess. Der Verweis wird nie freigegeben.
        unsafe {
            ndk_context::initialize_android_context(
                vm.get_java_vm_pointer().cast(),
                kontext.as_obj().as_raw().cast(),
            );
        }
        std::mem::forget(kontext);
        if let Err(e) = schluesselbund_oeffnen() {
            log::error!("Schlüsselbund: {e}");
        }
    });
}

fn als_json(meldungen: &[Meldung]) -> serde_json::Value {
    meldungen
        .iter()
        .map(|m| json!({"titel": m.titel, "text": m.text}))
        .collect()
}

/// Mit Internet: Neues von WebUntis holen.
#[no_mangle]
extern "system" fn Java_app_teachertracker_Nativ_holen<'a>(
    mut env: JNIEnv<'a>,
    _: JClass<'a>,
    kontext: JObject<'a>,
    ordner: JString<'a>,
) -> JString<'a> {
    dienst_vorbereiten(&env, &kontext);
    let ordner: String = env.get_string(&ordner).map(Into::into).unwrap_or_default();
    let meldungen = std::panic::catch_unwind(|| crate::hintergrund_holen(Path::new(&ordner)))
        .unwrap_or_default();
    let aus = json!({"meldungen": als_json(&meldungen)}).to_string();
    env.new_string(aus).unwrap_or_default()
}

/// Ohne Internet: was jetzt zu melden ist und wann die nächste Erinnerung fällig wird.
#[no_mangle]
extern "system" fn Java_app_teachertracker_Nativ_faellig<'a>(
    mut env: JNIEnv<'a>,
    _: JClass<'a>,
    kontext: JObject<'a>,
    ordner: JString<'a>,
) -> JString<'a> {
    dienst_vorbereiten(&env, &kontext);
    let ordner: String = env.get_string(&ordner).map(Into::into).unwrap_or_default();
    let ordner = Path::new(&ordner);
    let ergebnis = std::panic::catch_unwind(|| crate::hintergrund_meldungen(ordner))
        .unwrap_or_else(|_| Err("Prüfung abgestürzt".into()));
    let aus = match ergebnis {
        Ok((meldungen, gemeldet, naechste)) => {
            if let Err(e) = schule::speichere(ordner, schule::GEMELDET, &gemeldet) {
                log::error!("{e}");
            }
            json!({"meldungen": als_json(&meldungen), "naechste": crate::millis(naechste)})
        }
        Err(e) => {
            log::error!("{e}");
            json!({"meldungen": [], "naechste": 0})
        }
    };
    env.new_string(aus.to_string()).unwrap_or_default()
}
