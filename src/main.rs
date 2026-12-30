#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "ios")]
mod iphone;
mod raster;
mod schule;
mod seiten;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use base64::{engine::general_purpose::STANDARD, Engine as _};
use chrono::{Datelike, Duration as ChronoDuration, Local, NaiveDate, NaiveDateTime, Weekday};
use eframe::egui::{
    self, Align2, Color32, FontFamily, FontId, Frame, Margin, Rect, RichText, Rounding, Sense,
    Stroke, TextStyle, Ui,
};
use serde_json::{json, Value};

use schule::{Daten, Teacher, Untis};

#[cfg(not(target_os = "android"))]
use keyring::{Entry as CredentialEntry, Error as CredentialError};
#[cfg(target_os = "android")]
use keyring_core::{Entry as CredentialEntry, Error as CredentialError};

// ==================================================
// KONFIGURATION
// ==================================================

const MAX_WORKERS: usize = 8;

// So viel vom Tag ist immer zu sehen, mit früherem oder späterem Unterricht mehr (in Minuten).
const TAG_START: i64 = 8 * 60;
const TAG_ENDE: i64 = 17 * 60;
// Ganztägige Einträge würden den Plan sonst auf 24 Stunden strecken.
const FRUEHESTENS: i64 = 6 * 60;
const SPAETESTENS: i64 = 22 * 60;

// Wochentabelle
const PX_PER_MIN: f32 = 1.4;
const TIME_COL: f32 = 52.0;
const HEAD_H: f32 = 48.0;

const USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64; rv:128.0) Gecko/20100101 Firefox/128.0";

// ==================================================
// FARBEN
// ==================================================

#[cfg(not(handy))]
const BG: Color32 = Color32::from_rgb(15, 17, 23);
#[cfg(handy)]
const BG: Color32 = Color32::from_rgb(243, 246, 250);
#[cfg(not(handy))]
const PANEL: Color32 = Color32::from_rgb(22, 26, 35);
#[cfg(handy)]
const PANEL: Color32 = Color32::from_rgb(255, 255, 255);
#[cfg(not(handy))]
const CARD: Color32 = Color32::from_rgb(28, 33, 44);
#[cfg(handy)]
const CARD: Color32 = Color32::from_rgb(255, 255, 255);
#[cfg(not(handy))]
const CARD2: Color32 = Color32::from_rgb(35, 41, 55);
#[cfg(handy)]
const CARD2: Color32 = Color32::from_rgb(246, 248, 251);
#[cfg(not(handy))]
const BORDER: Color32 = Color32::from_rgb(44, 51, 68);
#[cfg(handy)]
const BORDER: Color32 = Color32::from_rgb(215, 223, 232);
#[cfg(not(handy))]
const GRID_LINE: Color32 = Color32::from_rgb(38, 44, 58);
#[cfg(handy)]
const GRID_LINE: Color32 = Color32::from_rgb(226, 231, 237);
#[cfg(not(handy))]
const TEXT: Color32 = Color32::from_rgb(230, 233, 239);
#[cfg(handy)]
const TEXT: Color32 = Color32::from_rgb(31, 41, 55);
#[cfg(not(handy))]
const SOFT: Color32 = Color32::from_rgb(190, 198, 214);
#[cfg(handy)]
const SOFT: Color32 = Color32::from_rgb(76, 91, 108);
#[cfg(not(handy))]
const MUTED: Color32 = Color32::from_rgb(139, 147, 165);
#[cfg(handy)]
const MUTED: Color32 = Color32::from_rgb(111, 125, 143);
#[cfg(not(handy))]
const ACCENT: Color32 = Color32::from_rgb(108, 140, 255);
#[cfg(handy)]
const ACCENT: Color32 = Color32::from_rgb(22, 105, 186);
#[cfg(not(handy))]
const RED: Color32 = Color32::from_rgb(255, 107, 107);
#[cfg(handy)]
const RED: Color32 = Color32::from_rgb(190, 48, 58);
#[cfg(not(handy))]
const GREEN: Color32 = Color32::from_rgb(94, 214, 140);
#[cfg(handy)]
const GREEN: Color32 = Color32::from_rgb(38, 132, 85);
#[cfg(not(handy))]
const AMBER: Color32 = Color32::from_rgb(244, 190, 90);
#[cfg(handy)]
const AMBER: Color32 = Color32::from_rgb(168, 111, 17);

/// Marke für Tests und Schularbeiten, gut lesbar mit weißer Schrift.
const PRUEFUNG: Color32 = Color32::from_rgb(196, 52, 84);

#[cfg(not(handy))]
const PALETTE: [Color32; 8] = [
    Color32::from_rgb(108, 140, 255),
    Color32::from_rgb(86, 204, 170),
    Color32::from_rgb(255, 159, 90),
    Color32::from_rgb(200, 120, 255),
    Color32::from_rgb(255, 115, 150),
    Color32::from_rgb(240, 200, 80),
    Color32::from_rgb(110, 200, 120),
    Color32::from_rgb(90, 190, 230),
];
#[cfg(handy)]
const PALETTE: [Color32; 8] = [
    Color32::from_rgb(55, 125, 200),
    Color32::from_rgb(43, 139, 111),
    Color32::from_rgb(204, 120, 45),
    Color32::from_rgb(138, 88, 176),
    Color32::from_rgb(195, 78, 112),
    Color32::from_rgb(166, 128, 26),
    Color32::from_rgb(85, 142, 63),
    Color32::from_rgb(45, 133, 158),
];

// ==================================================
// DATENMODELL
// ==================================================

#[derive(Clone)]
struct Config {
    server: String,
    school: String,
    user: String,
    password: String,
    kuerzel: String, // klein geschrieben
    klasse: String,  // optional, nur für "Mein Stundenplan"
    von: NaiveDate,
    bis: NaiveDate,
}

#[derive(Clone)]
struct Lesson {
    start: i64,
    ende: i64,
    fach: Vec<String>,
    klassen: Vec<String>,
    lehrer: Vec<String>,
    raum: Vec<String>,
    hinweis: Vec<String>, // z. B. "Raum statt 12"
    entfaellt: bool,
}

#[derive(Clone)]
enum PlanItem {
    Pause(i64, i64),
    Frei(i64, i64),
    Lesson(Lesson),
}

struct DayPlan {
    datum: NaiveDate,
    items: Vec<PlanItem>,
}

struct Report {
    kuerzel: String,
    von: NaiveDate,
    bis: NaiveDate,
    days: Vec<DayPlan>,
    klassen_total: usize,
    fehler: Vec<String>,
}

enum Msg {
    Status(String),
    Done(Result<Report, String>),
}

fn teacher_matches(teacher: &Teacher, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return false;
    }
    teacher.kuerzel.to_lowercase().starts_with(&query)
        || teacher.vorname.to_lowercase().starts_with(&query)
        || teacher.nachname.to_lowercase().starts_with(&query)
        || format!("{} {}", teacher.vorname, teacher.nachname)
            .to_lowercase()
            .starts_with(&query)
}

fn resolve_teacher<'a>(teachers: &'a [Teacher], input: &str) -> Option<&'a Teacher> {
    let query = input.trim();
    teachers.iter().find(|teacher| {
        teacher.kuerzel.eq_ignore_ascii_case(query)
            || format!("{} {}", teacher.vorname, teacher.nachname).eq_ignore_ascii_case(query)
    })
}

const KEYRING_SERVICE: &str = "TeacherTracker-WebUntis";
const KEYRING_USER: &str = "saved-login";

struct SavedLogin {
    server: String,
    school: String,
    user: String,
    password: String,
}

fn load_saved_login() -> (Option<SavedLogin>, Option<String>) {
    let entry = match CredentialEntry::new(KEYRING_SERVICE, KEYRING_USER) {
        Ok(entry) => entry,
        Err(err) => return (None, Some(err.to_string())),
    };

    let raw = match entry.get_password() {
        Ok(raw) => raw,
        Err(CredentialError::NoEntry) => return (None, None),
        Err(err) => return (None, Some(err.to_string())),
    };

    let data: Value = match serde_json::from_str(&raw) {
        Ok(data) => data,
        Err(err) => {
            return (
                None,
                Some(format!("Gespeicherte Anmeldung ist ungültig: {err}")),
            )
        }
    };

    let get = |key: &str| data[key].as_str().unwrap_or_default().to_string();
    let saved = SavedLogin {
        server: get("server"),
        school: get("school"),
        user: get("user"),
        password: get("password"),
    };

    if saved.server.is_empty()
        || saved.school.is_empty()
        || saved.user.is_empty()
        || saved.password.is_empty()
    {
        return (
            None,
            Some("Gespeicherte Anmeldung ist unvollständig.".into()),
        );
    }

    (Some(saved), None)
}

fn save_login(server: &str, school: &str, user: &str, password: &str) -> Result<(), String> {
    let entry = CredentialEntry::new(KEYRING_SERVICE, KEYRING_USER)
        .map_err(|err| format!("System-Schlüsselbund: {err}"))?;
    let value = json!({
        "server": server,
        "school": school,
        "user": user,
        "password": password,
    });
    entry
        .set_password(&value.to_string())
        .map_err(|err| format!("System-Schlüsselbund: {err}"))
}

// ==================================================
// WEBUNTIS RPC
// ==================================================

fn url_quote(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

struct Api {
    client: reqwest::blocking::Client,
    basis: String,
    url: String,
    cookie: String,
}

impl Api {
    fn new(server: &str, school: &str) -> Result<Self, String> {
        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(20))
            .user_agent(USER_AGENT)
            .build()
            .map_err(|e| e.to_string())?;

        Ok(Self {
            client,
            basis: format!("https://{server}/WebUntis/api"),
            url: format!(
                "https://{}/WebUntis/jsonrpc.do?school={}",
                server,
                url_quote(school)
            ),
            cookie: format!("schoolname=_{}", STANDARD.encode(school.as_bytes())),
        })
    }

    fn rpc(&self, method: &str, params: Value) -> Result<Value, String> {
        let body = json!({
            "id": "1",
            "method": method,
            "params": params,
            "jsonrpc": "2.0"
        });

        let response = self
            .client
            .post(&self.url)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json")
            .header("Cookie", &self.cookie)
            .body(body.to_string())
            .send()
            .map_err(|e| format!("Verbindungsfehler bei {method}: {e}"))?;

        let status = response.status();
        if !status.is_success() {
            let text = response.text().unwrap_or_default();
            let snippet: String = text.chars().take(200).collect();
            return Err(format!(
                "HTTP {} bei {method}: {}",
                status.as_u16(),
                snippet.trim()
            ));
        }

        let data: Value = response
            .json()
            .map_err(|e| format!("Verbindungsfehler bei {method}: {e}"))?;

        if let Some(err) = data.get("error") {
            let message = err["message"].as_str().unwrap_or_default();
            if method == "authenticate"
                && message.eq_ignore_ascii_case("bad credentials")
                && err["code"].as_i64() == Some(-8504)
            {
                return Err(
                    "WebUntis weist den API-Login zurück (bad credentials, -8504). Wenn dieselben Daten im WebUntis-Formular funktionieren, muss die Schule den API-Zugriff für dieses Konto prüfen. Eine Neuinstallation ändert diese Serverfreigabe nicht.".into(),
                );
            }
            return Err(format!("WebUntis-Fehler bei {method}: {err}"));
        }

        data.get("result")
            .cloned()
            .ok_or_else(|| format!("Keine Antwort (result) bei {method}"))
    }

    // Tests und Hausübungen gibt es für Schüler nur über die Web-Schnittstelle.
    fn get(&self, pfad: &str) -> Result<Value, String> {
        let response = self
            .client
            .get(format!("{}{pfad}", self.basis))
            .header("Accept", "application/json")
            .header("Cookie", &self.cookie)
            .send()
            .map_err(|e| format!("Verbindungsfehler: {e}"))?;
        let status = response.status();
        if !status.is_success() {
            return Err(format!("WebUntis antwortet mit HTTP {}", status.as_u16()));
        }
        response
            .json()
            .map_err(|e| format!("Unerwartete Antwort von WebUntis: {e}"))
    }
}

// ==================================================
// HILFSFUNKTIONEN
// ==================================================

fn minuten(untis_zeit: i64) -> i64 {
    (untis_zeit / 100) * 60 + untis_zeit % 100
}

fn zeit(mins: i64) -> String {
    format!("{:02}:{:02}", mins / 60, mins % 60)
}

fn dauer(m: i64) -> String {
    if m >= 60 {
        if m % 60 == 0 {
            format!("{} Std.", m / 60)
        } else {
            format!("{} Std. {} Min.", m / 60, m % 60)
        }
    } else {
        format!("{} Min.", m)
    }
}

fn datum_int(d: NaiveDate) -> i64 {
    d.format("%Y%m%d").to_string().parse::<i64>().unwrap_or(0)
}

fn montag(d: NaiveDate) -> NaiveDate {
    d - ChronoDuration::days(d.weekday().num_days_from_monday() as i64)
}

fn is_weekend(d: NaiveDate) -> bool {
    matches!(d.weekday(), Weekday::Sat | Weekday::Sun)
}

fn weekday_de(d: NaiveDate) -> &'static str {
    match d.weekday() {
        Weekday::Mon => "Montag",
        Weekday::Tue => "Dienstag",
        Weekday::Wed => "Mittwoch",
        Weekday::Thu => "Donnerstag",
        Weekday::Fri => "Freitag",
        Weekday::Sat => "Samstag",
        Weekday::Sun => "Sonntag",
    }
}

fn name_oder_id(v: &Value) -> String {
    match v["name"].as_str() {
        Some(n) if !n.is_empty() => n.to_string(),
        _ => format!(
            "#{}",
            v["id"]
                .as_i64()
                .map(|i| i.to_string())
                .unwrap_or_else(|| "?".to_string())
        ),
    }
}

fn name_oder_strich(v: &Value) -> String {
    match v["name"].as_str() {
        Some(n) if !n.is_empty() => n.to_string(),
        _ => "-".to_string(),
    }
}

fn subject_color(fach: &[String]) -> Color32 {
    let sum: usize = fach
        .first()
        .map(|f| schule::fach_kurz(f).bytes().map(|b| b as usize).sum())
        .unwrap_or(0);
    PALETTE[sum % PALETTE.len()]
}

fn gap_item(von: i64, bis: i64) -> PlanItem {
    if bis - von <= 25 {
        PlanItem::Pause(von, bis)
    } else {
        PlanItem::Frei(von, bis)
    }
}

fn to_text(r: &Report) -> String {
    let mut s = String::new();
    let _ = writeln!(
        s,
        "Stundenplan {} ({} - {})",
        r.kuerzel.to_uppercase(),
        r.von.format("%d.%m.%Y"),
        r.bis.format("%d.%m.%Y")
    );

    for day in &r.days {
        let _ = writeln!(
            s,
            "\n{}, {}",
            weekday_de(day.datum),
            day.datum.format("%d.%m.%Y")
        );
        for item in &day.items {
            match item {
                PlanItem::Lesson(l) => {
                    let join = |v: &Vec<String>| {
                        if v.is_empty() {
                            "-".to_string()
                        } else {
                            v.join(", ")
                        }
                    };
                    let _ = writeln!(
                        s,
                        "  {} - {}  {} | {} | {}{}",
                        zeit(l.start),
                        zeit(l.ende),
                        join(&l.fach),
                        join(&l.klassen),
                        join(&l.raum),
                        if l.entfaellt { " [ENTFÄLLT]" } else { "" }
                    );
                }
                PlanItem::Frei(a, b) => {
                    let _ = writeln!(s, "  {} - {}  FREI", zeit(*a), zeit(*b));
                }
                PlanItem::Pause(a, b) => {
                    let _ = writeln!(s, "  {} - {}  PAUSE", zeit(*a), zeit(*b));
                }
            }
        }
    }
    s
}

// ==================================================
// LOGIN
// ==================================================

fn login(cfg: &Config) -> Result<(Arc<Api>, Value), String> {
    let mut api = Api::new(&cfg.server, &cfg.school)?;

    let auth = api.rpc(
        "authenticate",
        json!({
            "user": cfg.user,
            "password": cfg.password,
            "client": "stundenplan-reader"
        }),
    )?;

    let session_id = auth["sessionId"]
        .as_str()
        .ok_or_else(|| "Login fehlgeschlagen: keine sessionId erhalten.".to_string())?
        .to_string();

    api.cookie = format!("{}; JSESSIONID={}", api.cookie, session_id);
    Ok((Arc::new(api), auth))
}

// ==================================================
// STUNDENPLAN-ABFRAGE (generisch)
// ==================================================

// typ: 1 = Klasse, 2 = Lehrer, 5 = Schüler
fn timetable(
    api: &Api,
    typ: i64,
    id: &Value,
    von: NaiveDate,
    bis: NaiveDate,
) -> Result<Vec<Value>, String> {
    let result = api.rpc(
        "getTimetable",
        json!({
            "options": {
                "element": { "id": id, "type": typ },
                "startDate": datum_int(von),
                "endDate": datum_int(bis),
                "klasseFields": ["id", "name"],
                "subjectFields": ["id", "name"],
                "teacherFields": ["id", "name"],
                "roomFields": ["id", "name"],
                "showLsNumber": true
            }
        }),
    )?;

    Ok(result.as_array().cloned().unwrap_or_default())
}

fn klassenplan(api: &Api, cfg: &Config, klasse_id: &Value) -> Result<Vec<Value>, String> {
    timetable(api, 1, klasse_id, cfg.von, cfg.bis)
}

// ==================================================
// EINTRÄGE SAMMELN & TAGESPLÄNE BAUEN
// ==================================================

#[derive(Clone, Default)]
struct Entry {
    start: i64,
    ende: i64,
    fach: BTreeSet<String>,
    raum: BTreeSet<String>,
    klassen: BTreeSet<String>,
    lehrer: BTreeSet<String>,
    hinweis: BTreeSet<String>,
    entfaellt: bool,
    hat_aktive_periode: bool,
    abgesagt: BTreeSet<String>, // Fächer, die durch die aktive Stunde ersetzt wurden
}

type Treffer = BTreeMap<(NaiveDate, i64, i64), Entry>;

// Trägt eine einzelne Unterrichtsstunde (JSON von WebUntis) ein.
// fallback_klasse: wird verwendet, wenn die Stunde keine Klasse enthält.
fn eintragen(treffer: &mut Treffer, p: &Value, fallback_klasse: Option<&Value>) {
    let datum = match p["date"]
        .as_i64()
        .and_then(|d| NaiveDate::parse_from_str(&d.to_string(), "%Y%m%d").ok())
    {
        Some(d) => d,
        None => return,
    };

    let (Some(st), Some(en)) = (p["startTime"].as_i64(), p["endTime"].as_i64()) else {
        return;
    };

    let mut start = minuten(st);
    let mut ende = minuten(en);

    // Außerhalb des Tagesbereichs ignorieren
    if ende <= FRUEHESTENS || start >= SPAETESTENS {
        return;
    }

    start = start.max(FRUEHESTENS);
    ende = ende.min(SPAETESTENS);

    // Gleiche Uhrzeit zusammenfassen
    let eintrag = treffer
        .entry((datum, start, ende))
        .or_insert_with(|| Entry {
            start,
            ende,
            ..Default::default()
        });

    // Wird eine Stunde ersetzt, liefert WebUntis die abgesagte und die neue für dasselbe
    // Zeitfenster, in beliebiger Reihenfolge. Angezeigt wird nur die neue.
    let abgesagt = p["code"].as_str() == Some("cancelled");
    if abgesagt && eintrag.hat_aktive_periode {
        let faecher = p["su"].as_array().into_iter().flatten();
        eintrag.abgesagt.extend(faecher.map(name_oder_strich));
        eintrag.entfaellt = true;
        return;
    }
    if !abgesagt && eintrag.entfaellt && !eintrag.hat_aktive_periode {
        eintrag.abgesagt = std::mem::take(&mut eintrag.fach);
        eintrag.raum.clear();
        eintrag.lehrer.clear();
        eintrag.klassen.clear();
    }

    if !abgesagt {
        for (feld, was) in [("ro", "Raum"), ("te", "Vertretung")] {
            if let Some((_, alt)) = schule::ersetzt(p, feld) {
                eintrag.hinweis.insert(format!("{was} statt {alt}"));
            }
        }
    }

    // Fächer
    if let Some(su) = p["su"].as_array() {
        for fach in su {
            eintrag.fach.insert(name_oder_strich(fach));
        }
    }

    // Räume
    if let Some(ro) = p["ro"].as_array() {
        for raum in ro {
            eintrag.raum.insert(name_oder_strich(raum));
        }
    }

    // Lehrer
    if let Some(te) = p["te"].as_array() {
        for t in te {
            eintrag.lehrer.insert(name_oder_strich(t));
        }
    }

    // Klassen (Fallback: übergebene Klasse)
    match p["kl"].as_array() {
        Some(kl) if !kl.is_empty() => {
            for k in kl {
                eintrag.klassen.insert(name_oder_id(k));
            }
        }
        _ => {
            if let Some(k) = fallback_klasse {
                eintrag.klassen.insert(name_oder_id(k));
            }
        }
    }

    // Status nicht von der Reihenfolge der API-Einträge abhängig machen:
    // Ein aktiver Eintrag am selben Zeitfenster (z.B. eine hineingeschobene
    // Stunde) hat Vorrang vor dem abgesagten Grundeintrag.
    if p["code"].as_str() == Some("cancelled") {
        eintrag.entfaellt = true;
    } else {
        eintrag.hat_aktive_periode = true;
    }
}

// Verschobene Stunden liefert WebUntis als abgesagten Ursprungseintrag plus
// neuen Eintrag am Zieltermin. Die IDs der beiden Perioden sind je nach
// WebUntis-Version unter unterschiedlichen Feldnamen verknüpft.
fn verschoben_zu_anderem_termin(p: &Value, alle: &[Value]) -> bool {
    if p["code"].as_str() != Some("cancelled") {
        return false;
    }
    let id = |v: &Value| {
        v.as_i64()
            .map(|n| n.to_string())
            .or_else(|| v.as_str().map(str::to_owned))
            .or_else(|| v["id"].as_i64().map(|n| n.to_string()))
    };
    let anderer_zeitpunkt = |other: &Value| {
        other["date"] != p["date"]
            || other["startTime"] != p["startTime"]
            || other["endTime"] != p["endTime"]
    };
    for field in [
        "relatedPeriod",
        "relatedPeriodId",
        "sourcePeriod",
        "destinationPeriod",
    ] {
        let related = id(&p[field]);
        if let Some(related) = related {
            if alle.iter().any(|other| {
                other["code"].as_str() != Some("cancelled")
                    && anderer_zeitpunkt(other)
                    && id(&other["id"]).as_deref() == Some(related.as_str())
            }) {
                return true;
            }
        }
    }
    if let Some(own_id) = id(&p["id"]) {
        for other in alle
            .iter()
            .filter(|other| other["code"].as_str() != Some("cancelled") && anderer_zeitpunkt(other))
        {
            for field in [
                "relatedPeriod",
                "relatedPeriodId",
                "sourcePeriod",
                "destinationPeriod",
            ] {
                if id(&other[field]).as_deref() == Some(own_id.as_str()) {
                    return true;
                }
            }
        }
    }
    // Manche ältere JSON-RPC-Server liefern keine Periodenverknüpfung. In
    // diesem Fall kombinieren wir Unterrichtsnummer mit einem eindeutigen
    // Verschiebungshinweis oder einer Verschiebung um genau ein Zeitfenster
    // am selben Tag. Die Nummer allein reicht nicht, weil ein Fach mehrfach
    // pro Woche vorkommen kann.
    let nennt_verschiebung = |period: &Value| {
        ["substText", "periodText", "lessonText", "info"]
            .iter()
            .filter_map(|key| period[*key].as_str())
            .map(str::to_lowercase)
            .any(|text| {
                ["verleg", "verschob", "verschieb", "moved", "shifted"]
                    .iter()
                    .any(|marker| text.contains(marker))
            })
    };
    if let Some(lsnumber) = p["lsnumber"].as_str().filter(|s| !s.trim().is_empty()) {
        return alle.iter().any(|other| {
            let zeitfenster_vorverschoben = match (
                p["startTime"].as_i64(),
                p["endTime"].as_i64(),
                other["startTime"].as_i64(),
                other["endTime"].as_i64(),
            ) {
                (Some(start), Some(ende), Some(other_start), Some(other_ende)) => {
                    p["date"] == other["date"]
                        && (minuten(start) - minuten(other_start)).abs() == 60
                        && minuten(ende) - minuten(start)
                            == minuten(other_ende) - minuten(other_start)
                }
                _ => false,
            };
            other["code"].as_str() != Some("cancelled")
                && anderer_zeitpunkt(other)
                && other["lsnumber"].as_str() == Some(lsnumber)
                && (nennt_verschiebung(p) || nennt_verschiebung(other) || zeitfenster_vorverschoben)
                && p["su"].as_array().is_some_and(|a| !a.is_empty())
                && p["su"] == other["su"]
                && (p["kl"] == other["kl"]
                    || p["kl"].as_array().is_none_or(Vec::is_empty)
                    || other["kl"].as_array().is_none_or(Vec::is_empty))
        });
    }
    false
}

fn build_days(treffer: &Treffer, von: NaiveDate, bis: NaiveDate) -> Vec<DayPlan> {
    let mut days: Vec<DayPlan> = Vec::new();
    let mut aktuell = von;
    let tag_start = treffer.values().map(|e| e.start).fold(TAG_START, i64::min);
    let tag_ende = treffer.values().map(|e| e.ende).fold(TAG_ENDE, i64::max);

    while aktuell <= bis {
        let tag = aktuell;

        // Unterricht dieses Tages
        let mut unterricht: Vec<&Entry> = treffer
            .iter()
            .filter(|(k, _)| k.0 == tag)
            .map(|(_, e)| e)
            .collect();
        unterricht.sort_by_key(|e| (e.start, e.ende));

        let mut position = tag_start;
        let mut items: Vec<PlanItem> = Vec::new();

        for stunde in &unterricht {
            let ende = stunde.ende;

            // Bereits vollständig vergangene überlappende Einträge überspringen
            if ende <= position {
                continue;
            }

            let start = stunde.start.max(position);

            // Lücke zwischen Stunden
            if start > position {
                items.push(gap_item(position, start));
            }

            items.push(PlanItem::Lesson(Lesson {
                start,
                ende,
                fach: stunde.fach.iter().cloned().collect(),
                klassen: stunde.klassen.iter().cloned().collect(),
                lehrer: stunde.lehrer.iter().cloned().collect(),
                raum: stunde.raum.iter().cloned().collect(),
                hinweis: stunde
                    .abgesagt
                    .difference(&stunde.fach)
                    .map(|f| format!("statt {f}"))
                    .chain(stunde.hinweis.iter().cloned())
                    .collect(),
                entfaellt: stunde.entfaellt && !stunde.hat_aktive_periode,
            }));

            position = position.max(ende);
        }

        if unterricht.is_empty() {
            items.push(PlanItem::Frei(tag_start, tag_ende));
        } else if position < tag_ende {
            items.push(gap_item(position, tag_ende));
        }

        days.push(DayPlan { datum: tag, items });
        aktuell += ChronoDuration::days(1);
    }

    days
}

// ==================================================
// LEHRER-SUCHE (alle Klassen)
// ==================================================

fn run(cfg: &Config, tx: &Sender<Msg>, ctx: &egui::Context) -> Result<Report, String> {
    let send = |m: Msg| {
        let _ = tx.send(m);
        ctx.request_repaint();
    };

    send(Msg::Status("Melde bei WebUntis an...".into()));

    let (api, _auth) = login(cfg)?;

    let result = suche(&api, cfg, &send);

    // Logout (Fehler egal)
    let _ = api.rpc("logout", json!({}));

    result
}

fn suche(api: &Arc<Api>, cfg: &Config, send: &dyn Fn(Msg)) -> Result<Report, String> {
    // --------------------------------------------------
    // KLASSEN LADEN
    // --------------------------------------------------

    send(Msg::Status("Lade Klassenliste...".into()));

    let klassen_val = api.rpc("getKlassen", json!({}))?;
    let klassen: Vec<Value> = klassen_val.as_array().cloned().unwrap_or_default();

    // --------------------------------------------------
    // ALLE KLASSEN PARALLEL ABFRAGEN
    // --------------------------------------------------

    let total = klassen.len();
    let queue: Arc<Mutex<VecDeque<Value>>> = Arc::new(Mutex::new(klassen.into_iter().collect()));
    let (rtx, rrx) = channel::<(Value, Result<Vec<Value>, String>)>();

    for _ in 0..MAX_WORKERS.min(total) {
        let queue = Arc::clone(&queue);
        let api = Arc::clone(api);
        let cfg = cfg.clone();
        let rtx = rtx.clone();

        thread::spawn(move || loop {
            let next = queue.lock().unwrap().pop_front();
            let Some(klasse) = next else { break };
            let res = klassenplan(&api, &cfg, &klasse["id"]);
            if rtx.send((klasse, res)).is_err() {
                break;
            }
        });
    }
    drop(rtx);

    let mut treffer: Treffer = BTreeMap::new();
    let mut fehler: Vec<String> = Vec::new();
    let mut fertig = 0usize;

    for (klasse, res) in rrx {
        fertig += 1;
        send(Msg::Status(format!("Lade Klassen... {fertig}/{total}")));

        let stunden = match res {
            Ok(s) => s,
            Err(e) => {
                fehler.push(format!("{}: {}", klasse["name"].as_str().unwrap_or("?"), e));
                continue;
            }
        };

        // ------------------------------------------
        // JEDE EINZELNE STUNDE PRÜFEN
        // ------------------------------------------

        for p in &stunden {
            if verschoben_zu_anderem_termin(p, &stunden) {
                continue;
            }
            let lehrer_gefunden = p["te"]
                .as_array()
                .map(|te| {
                    te.iter().any(|t| {
                        t["name"].as_str().unwrap_or("").trim().to_lowercase() == cfg.kuerzel
                    })
                })
                .unwrap_or(false);

            if !lehrer_gefunden {
                continue;
            }

            eintragen(&mut treffer, p, Some(&klasse));
        }
    }

    Ok(Report {
        kuerzel: cfg.kuerzel.clone(),
        von: cfg.von,
        bis: cfg.bis,
        days: build_days(&treffer, cfg.von, cfg.bis),
        klassen_total: total,
        fehler,
    })
}

// ==================================================
// EIGENER STUNDENPLAN
// ==================================================

fn run_own(cfg: &Config, tx: &Sender<Msg>, ctx: &egui::Context) -> Result<Report, String> {
    let send = |m: Msg| {
        let _ = tx.send(m);
        ctx.request_repaint();
    };

    send(Msg::Status("Melde bei WebUntis an...".into()));

    let (api, auth) = login(cfg)?;

    let result = eigener_plan(&api, cfg, &auth, &send);

    // Logout (Fehler egal)
    let _ = api.rpc("logout", json!({}));

    result
}

fn eigener_plan(
    api: &Api,
    cfg: &Config,
    auth: &Value,
    send: &dyn Fn(Msg),
) -> Result<Report, String> {
    send(Msg::Status("Lade deinen Stundenplan...".into()));
    let stunden = eigene_stunden(api, cfg, auth)?;

    Ok(eigener_bericht(&stunden, &cfg.user, cfg.von, cfg.bis))
}

fn eigener_bericht(stunden: &[Value], user: &str, von: NaiveDate, bis: NaiveDate) -> Report {
    let mut treffer: Treffer = BTreeMap::new();
    for p in stunden {
        if !verschoben_zu_anderem_termin(p, stunden) {
            eintragen(&mut treffer, p, None);
        }
    }
    Report {
        kuerzel: user.to_string(),
        von,
        bis,
        days: build_days(&treffer, von, bis),
        klassen_total: 0,
        fehler: Vec::new(),
    }
}

fn eigene_stunden(api: &Api, cfg: &Config, auth: &Value) -> Result<Vec<Value>, String> {
    // Kandidaten: (Elementtyp, Element-ID), werden der Reihe nach probiert
    let mut kandidaten: Vec<(i64, Value)> = Vec::new();
    let wunsch = cfg.klasse.trim().to_lowercase();

    if !wunsch.is_empty() {
        // Klasse wurde manuell angegeben
        let klassen = api.rpc("getKlassen", json!({}))?;
        let gefunden = klassen.as_array().and_then(|a| {
            a.iter().find(|k| {
                k["name"]
                    .as_str()
                    .map(|n| n.trim().to_lowercase() == wunsch)
                    .unwrap_or(false)
            })
        });
        match gefunden {
            Some(k) => kandidaten.push((1, k["id"].clone())),
            None => {
                return Err(format!(
                    "Klasse '{}' wurde nicht gefunden.",
                    cfg.klasse.trim()
                ))
            }
        }
    } else {
        // Automatisch: eigene Person aus dem Login, danach eigene Klasse
        if let (Some(t), Some(id)) = (auth["personType"].as_i64(), auth["personId"].as_i64()) {
            if id > 0 {
                kandidaten.push((t, json!(id)));
            }
        }
        if let Some(k) = auth["klasseId"].as_i64() {
            if k > 0 {
                kandidaten.push((1, json!(k)));
            }
        }
    }

    if kandidaten.is_empty() {
        return Err(
            "Dein Stundenplan konnte nicht automatisch bestimmt werden.\n\
             Trage in den Einstellungen bei 'Meine Klasse' deine Klasse ein."
                .to_string(),
        );
    }

    let mut stunden: Option<Vec<Value>> = None;
    let mut letzter_fehler = String::new();

    for (typ, id) in &kandidaten {
        match timetable(api, *typ, id, cfg.von, cfg.bis) {
            Ok(s) => {
                stunden = Some(s);
                break;
            }
            Err(e) => letzter_fehler = e,
        }
    }

    stunden.ok_or_else(|| {
        format!("{letzter_fehler}\nTipp: Trage in den Einstellungen bei 'Meine Klasse' deine Klasse ein.")
    })
}

// ==================================================
// ABGLEICH: PLAN, TESTS UND HAUSÜBUNGEN
// ==================================================

/// So viele Tage ab dem Wochenbeginn werden auf Änderungen geprüft.
const VORSCHAU_TAGE: i64 = 27;

/// Schlägt nur ein Teil fehl, bleiben dafür die alten Daten samt Hinweis stehen.
fn abgleich(cfg: &Config, alt: Untis) -> Result<Untis, String> {
    let (api, auth) = login(cfg)?;
    let ergebnis = abgleich_mit(&api, cfg, &auth, alt);
    let _ = api.rpc("logout", json!({}));
    ergebnis
}

fn abgleich_mit(api: &Api, cfg: &Config, auth: &Value, alt: Untis) -> Result<Untis, String> {
    let plan = eigene_stunden(api, cfg, auth)?;

    let heute = Local::now().date_naive();
    let (von, bis) = match api.rpc("getCurrentSchoolyear", json!({})) {
        Ok(jahr) if jahr["startDate"].is_i64() && jahr["endDate"].is_i64() => (
            jahr["startDate"].as_i64().unwrap_or_default(),
            jahr["endDate"].as_i64().unwrap_or_default(),
        ),
        _ => (
            datum_int(heute - ChronoDuration::days(150)),
            datum_int(heute + ChronoDuration::days(150)),
        ),
    };
    let person = auth["personId"].as_i64().unwrap_or(-1);

    let mut hinweise = Vec::new();
    let pruefungen = api
        .get(&format!(
            "/exams?studentId={person}&klasseId=-1&startDate={von}&endDate={bis}&withGrades=false"
        ))
        .and_then(|v| schule::lies_pruefungen(&v))
        .unwrap_or_else(|e| {
            hinweise.push(format!("Tests nicht aktualisiert: {e}"));
            alt.pruefungen
        });
    let hausuebungen = api
        .get(&format!("/homeworks/lessons?startDate={von}&endDate={bis}"))
        .and_then(|v| schule::lies_hausuebungen(&v))
        .unwrap_or_else(|e| {
            hinweise.push(format!("Hausübungen nicht aktualisiert: {e}"));
            alt.hausuebungen
        });
    // Beides geben manche Schulen nicht frei. Die App kommt auch ohne aus.
    let stunden = api
        .rpc("getTimegridUnits", json!({}))
        .map(|v| schule::lies_stunden(&v))
        .unwrap_or(alt.stunden);
    let lehrer = api
        .rpc("getTeachers", json!({}))
        .map(|v| schule::lies_lehrer(&v))
        .unwrap_or(alt.lehrer);

    Ok(Untis {
        stand: Some(Local::now().naive_local()),
        pruefungen,
        hausuebungen,
        plan,
        stunden,
        lehrer,
        hinweise,
    })
}

// ==================================================
// STYLE
// ==================================================

fn setup_style(ctx: &egui::Context) {
    // Sonst ersetzt egui unser Aussehen, sobald das System hell statt dunkel ist.
    ctx.set_theme(if cfg!(handy) {
        egui::Theme::Light
    } else {
        egui::Theme::Dark
    });

    #[cfg(handy)]
    let mut v = egui::Visuals::light();
    #[cfg(not(handy))]
    let mut v = egui::Visuals::dark();

    v.panel_fill = BG;
    v.window_fill = PANEL;
    #[cfg(handy)]
    {
        v.extreme_bg_color = Color32::WHITE;
        v.selection.bg_fill = Color32::from_rgb(205, 226, 246);
        v.widgets.hovered.bg_fill = Color32::from_rgb(233, 241, 249);
        v.widgets.hovered.weak_bg_fill = Color32::from_rgb(233, 241, 249);
        v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT);
        v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT);
    }
    #[cfg(not(handy))]
    {
        v.extreme_bg_color = Color32::from_rgb(11, 13, 18);
        v.selection.bg_fill = Color32::from_rgb(64, 88, 190);
        v.widgets.hovered.bg_fill = Color32::from_rgb(46, 54, 72);
        v.widgets.hovered.weak_bg_fill = Color32::from_rgb(46, 54, 72);
        v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(72, 84, 110));
        v.widgets.hovered.fg_stroke = Stroke::new(1.5_f32, Color32::WHITE);
    }
    v.faint_bg_color = CARD;

    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);

    v.widgets.inactive.bg_fill = CARD2;
    v.widgets.inactive.weak_bg_fill = CARD2;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);

    // egui nimmt diese Farbe auch für hervorgehobenen Text, also nie weiß auf hellem Grund.
    let kraeftig = if cfg!(handy) { TEXT } else { Color32::WHITE };
    v.widgets.active.fg_stroke = Stroke::new(1.5_f32, kraeftig);

    v.widgets.noninteractive.rounding = Rounding::same(8.0);
    v.widgets.inactive.rounding = Rounding::same(8.0);
    v.widgets.hovered.rounding = Rounding::same(8.0);
    v.widgets.active.rounding = Rounding::same(8.0);
    v.widgets.open.rounding = Rounding::same(8.0);

    ctx.set_visuals(v);

    ctx.style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.spacing.button_padding = egui::vec2(12.0, 7.0);
        s.spacing.interact_size.y = 32.0;

        s.text_styles.insert(
            TextStyle::Heading,
            FontId::new(26.0, FontFamily::Proportional),
        );
        s.text_styles
            .insert(TextStyle::Body, FontId::new(14.5, FontFamily::Proportional));
        s.text_styles.insert(
            TextStyle::Button,
            FontId::new(14.5, FontFamily::Proportional),
        );
        s.text_styles.insert(
            TextStyle::Monospace,
            FontId::new(14.0, FontFamily::Monospace),
        );

        #[cfg(handy)]
        {
            s.spacing.item_spacing = egui::vec2(10.0, 10.0);
            s.spacing.button_padding = egui::vec2(14.0, 11.0);
            s.spacing.interact_size.y = 48.0;
            s.text_styles
                .insert(TextStyle::Body, FontId::new(16.0, FontFamily::Proportional));
            s.text_styles.insert(
                TextStyle::Button,
                FontId::new(16.0, FontFamily::Proportional),
            );
        }
    });
}

// ==================================================
// UI-BAUSTEINE
// ==================================================

fn field(ui: &mut Ui, label: &str, value: &mut String, hint: &str, password: bool) -> bool {
    #[cfg(handy)]
    let label_size = 14.0;
    #[cfg(not(handy))]
    let label_size = 12.5;
    ui.label(RichText::new(label).size(label_size).color(SOFT));
    let resp = ui.add(
        egui::TextEdit::singleline(value)
            .password(password)
            .hint_text(hint)
            .margin(Margin::symmetric(10.0, 8.0))
            .desired_width(ui.available_width() - 20.0),
    );
    ui.add_space(2.0);
    resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
}

/// Kleine Marke, genau so groß wie ihr Text (ein Frame würde die Zeilenhöhe füllen).
fn chip(ui: &mut Ui, text: &str, fg: Color32, bg: Color32) {
    let text = ui
        .painter()
        .layout_no_wrap(text.to_string(), FontId::proportional(12.5), fg);
    let (rect, _) = ui.allocate_exact_size(text.size() + egui::vec2(16.0, 6.0), Sense::hover());
    ui.painter().rect_filled(rect, 6.0, bg);
    ui.painter()
        .galley(rect.min + egui::vec2(8.0, 3.0), text, fg);
}

fn stunden_text(n: usize) -> String {
    if n == 1 {
        "1 Stunde".to_string()
    } else {
        format!("{n} Stunden")
    }
}

// ==================================================
// WOCHENTABELLE
// ==================================================

fn hat_unterricht(d: &DayPlan) -> bool {
    d.items.iter().any(|i| matches!(i, PlanItem::Lesson(_)))
}

/// Im eigenen Plan ist die Zeit vor der ersten und nach der letzten Stunde keine
/// Freistunde. Bei der Lehrersuche zeigt sie, wann jemand erreichbar ist.
fn freistunde_zeigen(tag: &DayPlan, eigener_plan: bool, von: i64, bis: i64) -> bool {
    let stunden = || {
        tag.items.iter().filter_map(|i| match i {
            PlanItem::Lesson(l) => Some(l),
            _ => None,
        })
    };
    !eigener_plan || (stunden().any(|l| l.ende <= von) && stunden().any(|l| l.start >= bis))
}

/// Handy oder schmales Fenster: untereinander statt nebeneinander.
/// Ein quer gehaltenes Handy ist breit, aber zu niedrig für die Leiste links.
fn schmal(ctx: &egui::Context) -> bool {
    let groesse = ctx.screen_rect().size();
    groesse.x < 720.0 || groesse.y < 500.0
}

/// Name der Prüfung, die in diese Stunde fällt.
fn pruefung_in(
    pruefungen: &[schule::Termin],
    datum: NaiveDate,
    stunde: &Lesson,
) -> Option<&'static str> {
    pruefungen
        .iter()
        .find(|t| {
            t.datum == datum
                && stunde.fach.iter().any(|f| schule::fach_kurz(f) == t.fach)
                && t.von.is_some_and(|v| v < stunde.ende)
                && t.bis.is_some_and(|b| b > stunde.start)
        })
        .map(|t| t.art.name())
}

// Zeichnet die Tage gruppiert nach Kalenderwoche, je Woche eine Tabelle.
// zeige_lehrer: true = in den Zellen steht der Lehrer (eigener Plan),
//               false = in den Zellen stehen die Klassen (Lehrer-Tracker)
fn week_tables(
    ui: &mut Ui,
    days: &[DayPlan],
    zeige_lehrer: bool,
    pruefungen: &[schule::Termin],
    stunden: &[schule::Schulstunde],
) {
    let mut i = 0;
    while i < days.len() {
        let mo = montag(days[i].datum);
        let mut j = i;
        while j < days.len() && montag(days[j].datum) == mo {
            j += 1;
        }
        let week = &days[i..j];

        if days.len() > 7 {
            ui.label(
                RichText::new(format!(
                    "KW {} · {} – {}",
                    mo.iso_week().week(),
                    week.first().map(|d| d.datum).unwrap_or(mo).format("%d.%m."),
                    week.last()
                        .map(|d| d.datum)
                        .unwrap_or(mo)
                        .format("%d.%m.%Y"),
                ))
                .size(13.0)
                .strong()
                .color(MUTED),
            );
        }

        if schmal(ui.ctx()) {
            raster::woche(ui, week, zeige_lehrer, pruefungen, stunden);
        } else {
            week_grid(ui, week, zeige_lehrer, pruefungen);
        }
        ui.add_space(16.0);

        i = j;
    }
}

/// Alles zu einer Stunde: am PC beim Darüberfahren, am Handy beim Antippen.
fn stunden_details(ui: &mut Ui, l: &Lesson, pruefung: Option<&str>) {
    let titel = if l.fach.is_empty() {
        "–".to_string()
    } else {
        l.fach.join(", ")
    };
    ui.label(RichText::new(titel).strong());
    ui.label(format!("{} – {}", zeit(l.start), zeit(l.ende)));
    for (was, werte) in [
        ("Klassen", &l.klassen),
        ("Lehrer", &l.lehrer),
        ("Raum", &l.raum),
    ] {
        if !werte.is_empty() {
            ui.label(format!("{was}: {}", werte.join(", ")));
        }
    }
    for h in &l.hinweis {
        ui.colored_label(AMBER, h);
    }
    if let Some(art) = pruefung {
        ui.label(RichText::new(art).strong());
    }
    if l.entfaellt {
        ui.colored_label(RED, "Entfällt");
    }
}

fn week_grid(ui: &mut Ui, week: &[DayPlan], zeige_lehrer: bool, pruefungen: &[schule::Termin]) {
    // Wochenende nur anzeigen, wenn dort Unterricht ist
    let mut cols: Vec<&DayPlan> = week
        .iter()
        .filter(|d| !is_weekend(d.datum) || hat_unterricht(d))
        .collect();
    if cols.is_empty() {
        cols = week.iter().collect();
    }
    let n = cols.len().max(1);

    let zeiten = week.iter().flat_map(|t| &t.items).map(|i| match i {
        PlanItem::Pause(von, bis) | PlanItem::Frei(von, bis) => (*von, *bis),
        PlanItem::Lesson(l) => (l.start, l.ende),
    });
    let (tag_start, tag_ende) = zeiten
        .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
        .unwrap_or((TAG_START, TAG_ENDE));
    let grid_h = (tag_ende - tag_start) as f32 * PX_PER_MIN;
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, HEAD_H + grid_h), Sense::hover());
    let painter = ui.painter_at(rect);

    let r14 = Rounding::same(14.0);
    painter.rect_filled(rect, r14, CARD);
    painter.rect_stroke(rect, r14, Stroke::new(1.0_f32, BORDER));

    let left = rect.left() + TIME_COL;
    let col_w = (rect.right() - left - 6.0) / n as f32;
    let top = rect.top() + HEAD_H;
    let y_of = |m: i64| top + (m - tag_start) as f32 * PX_PER_MIN;
    let heute = Local::now().date_naive();

    // Trennlinie unter dem Kopf
    painter.line_segment(
        [
            egui::pos2(rect.left() + 8.0, top),
            egui::pos2(rect.right() - 8.0, top),
        ],
        Stroke::new(1.0_f32, BORDER),
    );

    // Spaltenhintergrund, Trenner und Kopf
    for (i, day) in cols.iter().enumerate() {
        let x0 = left + i as f32 * col_w;
        let x1 = x0 + col_w;
        let mid = (x0 + x1) / 2.0;
        let ist_heute = day.datum == heute;

        if ist_heute {
            painter.rect_filled(
                Rect::from_min_max(
                    egui::pos2(x0 + 1.0, top + 1.0),
                    egui::pos2(x1 - 1.0, rect.bottom() - 3.0),
                ),
                Rounding::same(6.0),
                ACCENT.gamma_multiply(0.06),
            );
        }

        if i > 0 {
            painter.line_segment(
                [
                    egui::pos2(x0, top + 6.0),
                    egui::pos2(x0, rect.bottom() - 8.0),
                ],
                Stroke::new(1.0_f32, GRID_LINE),
            );
        }

        painter.text(
            egui::pos2(mid, rect.top() + 9.0),
            Align2::CENTER_TOP,
            weekday_de(day.datum),
            FontId::proportional(15.5),
            if ist_heute { ACCENT } else { TEXT },
        );
        painter.text(
            egui::pos2(mid, rect.top() + 28.0),
            Align2::CENTER_TOP,
            day.datum.format("%d.%m.").to_string(),
            FontId::proportional(12.5),
            MUTED,
        );
    }

    // Stundenlinien und Uhrzeiten
    for h in (tag_start + 59) / 60..(tag_ende + 59) / 60 {
        let y = y_of(h * 60);
        if h * 60 > tag_start {
            painter.line_segment(
                [egui::pos2(left - 4.0, y), egui::pos2(rect.right() - 8.0, y)],
                Stroke::new(1.0_f32, GRID_LINE),
            );
        }
        painter.text(
            egui::pos2(rect.left() + 12.0, y + 3.0),
            Align2::LEFT_TOP,
            format!("{:02}:00", h),
            FontId::monospace(12.0),
            MUTED,
        );
    }

    // Stunden
    for (i, day) in cols.iter().enumerate() {
        let x0 = left + i as f32 * col_w;
        let x1 = x0 + col_w;
        let mid = (x0 + x1) / 2.0;

        if !hat_unterricht(day) {
            painter.text(
                egui::pos2(mid, top + 16.0),
                Align2::CENTER_TOP,
                "Frei",
                FontId::proportional(14.0),
                GREEN,
            );
            continue;
        }

        for item in &day.items {
            match item {
                PlanItem::Lesson(l) => {
                    let accent = if l.entfaellt {
                        RED
                    } else {
                        subject_color(&l.fach)
                    };

                    let block = Rect::from_min_max(
                        egui::pos2(x0 + 4.0, y_of(l.start) + 1.5),
                        egui::pos2(x1 - 4.0, y_of(l.ende) - 1.5),
                    );

                    painter.rect_filled(block, Rounding::same(8.0), accent.gamma_multiply(0.24));
                    painter.rect_filled(
                        Rect::from_min_size(block.min, egui::vec2(4.0, block.height())),
                        Rounding {
                            nw: 8.0,
                            sw: 8.0,
                            ne: 0.0,
                            se: 0.0,
                        },
                        accent,
                    );

                    let cp = painter.with_clip_rect(block);
                    let tx = block.left() + 11.0;
                    let mut y = block.top() + 5.0;

                    let titel = if l.fach.is_empty() {
                        "–".to_string()
                    } else {
                        l.fach.join(", ")
                    };

                    let tr = cp.text(
                        egui::pos2(tx, y),
                        Align2::LEFT_TOP,
                        &titel,
                        FontId::proportional(14.5),
                        if l.entfaellt { MUTED } else { TEXT },
                    );
                    if l.entfaellt {
                        cp.line_segment(
                            [tr.left_center(), tr.right_center()],
                            Stroke::new(1.2_f32, MUTED),
                        );
                    }
                    y = tr.bottom() + 1.0;

                    let zeile2 = if zeige_lehrer {
                        l.lehrer.join(", ")
                    } else {
                        l.klassen.join(", ")
                    };
                    if !zeile2.is_empty() {
                        let r = cp.text(
                            egui::pos2(tx, y),
                            Align2::LEFT_TOP,
                            &zeile2,
                            FontId::proportional(12.5),
                            SOFT,
                        );
                        y = r.bottom() + 1.0;
                    }

                    if !l.raum.is_empty() {
                        let r = cp.text(
                            egui::pos2(tx, y),
                            Align2::LEFT_TOP,
                            format!("Raum {}", l.raum.join(", ")),
                            FontId::proportional(12.0),
                            SOFT,
                        );
                        y = r.bottom() + 1.0;
                    }

                    if l.entfaellt {
                        cp.text(
                            egui::pos2(tx, y),
                            Align2::LEFT_TOP,
                            "Entfällt",
                            FontId::proportional(12.5),
                            RED,
                        );
                    } else if !l.hinweis.is_empty() {
                        cp.text(
                            egui::pos2(tx, y),
                            Align2::LEFT_TOP,
                            l.hinweis.join(", "),
                            FontId::proportional(12.0),
                            AMBER,
                        );
                    }

                    // Test oder Schularbeit: Marke rechts oben im Block
                    let pruefung = pruefung_in(pruefungen, day.datum, l);
                    if let Some(art) = pruefung {
                        let text = cp.layout_no_wrap(
                            art.to_string(),
                            FontId::proportional(12.0),
                            Color32::WHITE,
                        );
                        let marke = Rect::from_min_size(
                            egui::pos2(block.right() - text.size().x - 18.0, block.top() + 5.0),
                            text.size() + egui::vec2(12.0, 4.0),
                        );
                        cp.rect_filled(marke, Rounding::same(6.0), PRUEFUNG);
                        cp.galley(marke.min + egui::vec2(6.0, 2.0), text, Color32::WHITE);
                    }

                    // Tooltip mit allen Details
                    let id = ui
                        .id()
                        .with(("lesson", day.datum.num_days_from_ce(), l.start));
                    ui.interact(block, id, Sense::hover())
                        .on_hover_ui(|ui| stunden_details(ui, l, pruefung));
                }
                PlanItem::Frei(a, b) if !freistunde_zeigen(day, zeige_lehrer, *a, *b) => {}
                PlanItem::Frei(a, b) => {
                    let r = Rect::from_min_max(
                        egui::pos2(x0 + 4.0, y_of(*a) + 2.0),
                        egui::pos2(x1 - 4.0, y_of(*b) - 2.0),
                    );
                    let farbe = if zeige_lehrer { MUTED } else { AMBER };
                    painter.rect_filled(r, Rounding::same(8.0), farbe.gamma_multiply(0.06));
                    if r.height() >= 22.0 {
                        painter.with_clip_rect(r).text(
                            r.left_top() + egui::vec2(10.0, 5.0),
                            Align2::LEFT_TOP,
                            format!("Freistunde · {}", dauer(b - a)),
                            FontId::proportional(12.0),
                            farbe,
                        );
                    }
                }
                PlanItem::Pause(_, _) => {}
            }
        }
    }
}

// ==================================================
// KARTEN
// ==================================================

fn summary_card(ui: &mut Ui, r: &Report) {
    let mut n_lessons = 0usize;
    let mut n_cancelled = 0usize;
    for d in &r.days {
        for i in &d.items {
            if let PlanItem::Lesson(l) = i {
                if l.entfaellt {
                    n_cancelled += 1;
                } else {
                    n_lessons += 1;
                }
            }
        }
    }

    let range = if r.von == r.bis {
        format!("{}, {}", weekday_de(r.von), r.von.format("%d.%m.%Y"))
    } else {
        format!(
            "{} – {}",
            r.von.format("%d.%m.%Y"),
            r.bis.format("%d.%m.%Y")
        )
    };

    Frame::none()
        .fill(CARD)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .rounding(14.0)
        .inner_margin(Margin::same(18.0))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());

            ui.horizontal_wrapped(|ui| {
                Frame::none()
                    .fill(ACCENT.gamma_multiply(0.2))
                    .rounding(10.0)
                    .inner_margin(Margin::symmetric(14.0, 8.0))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(r.kuerzel.to_uppercase())
                                .size(22.0)
                                .strong()
                                .color(ACCENT),
                        );
                    });
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(RichText::new("Stundenplan").size(18.0).strong());
                    ui.label(RichText::new(range).size(14.0).color(MUTED));
                });
                if ui.button("Als Text kopieren").clicked() {
                    ui.ctx().copy_text(to_text(r));
                }
            });

            ui.add_space(6.0);

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 6.0);
                chip(
                    ui,
                    &stunden_text(n_lessons),
                    ACCENT,
                    ACCENT.gamma_multiply(0.15),
                );
                if n_cancelled > 0 {
                    chip(
                        ui,
                        &format!("{n_cancelled} entfallen"),
                        RED,
                        RED.gamma_multiply(0.15),
                    );
                }
                chip(ui, &format!("{} Tage", r.days.len()), SOFT, CARD2);
                let klassen_label = format!("{} Klassen durchsucht", r.klassen_total);
                chip(ui, &klassen_label, SOFT, CARD2);
            });
        });
}

fn warning_card(ui: &mut Ui, fehler: &[String]) {
    Frame::none()
        .fill(AMBER.gamma_multiply(0.12))
        .stroke(Stroke::new(1.0_f32, AMBER.gamma_multiply(0.45)))
        .rounding(12.0)
        .inner_margin(Margin::same(14.0))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());

            egui::CollapsingHeader::new(
                RichText::new(format!(
                    "{} Klassen konnten nicht abgefragt werden",
                    fehler.len()
                ))
                .color(AMBER)
                .strong(),
            )
            .default_open(false)
            .show(ui, |ui| {
                for f in fehler {
                    ui.label(RichText::new(f).size(13.0).color(MUTED));
                }
            });
        });
}

fn error_card(ui: &mut Ui, msg: &str) {
    Frame::none()
        .fill(RED.gamma_multiply(0.12))
        .stroke(Stroke::new(1.0_f32, RED.gamma_multiply(0.45)))
        .rounding(14.0)
        .inner_margin(Margin::same(18.0))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                RichText::new("Das hat nicht geklappt")
                    .size(18.0)
                    .strong()
                    .color(RED),
            );
            ui.add_space(4.0);
            ui.label(RichText::new(msg).size(14.0).color(TEXT));
        });
}

// ==================================================
// STUNDENPLAN
// ==================================================

#[derive(Clone, Copy, PartialEq, Debug)]
enum Tab {
    Heute,
    Mein,
    Aufgaben,
    Noten,
    Lehrer,
    Einstellungen,
}

#[derive(Clone, Copy, PartialEq)]
enum OwnAction {
    None,
    Prev,
    Next,
    Today,
}

struct OwnState {
    week: NaiveDate, // Montag der angezeigten Woche
    report: Option<Report>,
    error: Option<String>,
    loading: bool,
    status: String,
    rx: Option<Receiver<Msg>>,
}

impl Default for OwnState {
    fn default() -> Self {
        Self {
            week: montag(Local::now().date_naive()),
            report: None,
            error: None,
            loading: false,
            status: String::new(),
            rx: None,
        }
    }
}

impl OwnState {
    fn poll(&mut self) {
        let mut finished = false;

        if let Some(rx) = &self.rx {
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    Msg::Status(s) => self.status = s,
                    Msg::Done(Ok(report)) => {
                        self.report = Some(report);
                        self.error = None;
                        self.loading = false;
                        finished = true;
                    }
                    Msg::Done(Err(e)) => {
                        // Den gespeicherten Plan stehen lassen, der hilft auch ohne Internet.
                        self.error = Some(e);
                        self.loading = false;
                        finished = true;
                    }
                }
            }
        }

        if finished {
            self.rx = None;
        }
    }
}

fn own_ui(ui: &mut Ui, own: &OwnState, action: &mut OwnAction, untis: &Untis) {
    let freitag = own.week + ChronoDuration::days(4);
    let zeitraum = format!(
        "KW {} · {} – {}",
        own.week.iso_week().week(),
        own.week.format("%d.%m."),
        freitag.format("%d.%m.%Y")
    );

    ui.horizontal(|ui| {
        let frei = !own.loading;
        if ui
            .add_enabled(frei, egui::Button::new("‹"))
            .on_hover_text("Vorige Woche")
            .clicked()
        {
            *action = OwnAction::Prev;
        }
        if ui
            .add_enabled(frei, egui::Button::new("›"))
            .on_hover_text("Nächste Woche")
            .clicked()
        {
            *action = OwnAction::Next;
        }
        if ui
            .add_enabled(frei, egui::Button::new("Diese Woche"))
            .clicked()
        {
            *action = OwnAction::Today;
        }
        ui.label(RichText::new(zeitraum).size(14.0).color(SOFT));
    });
    ui.add_space(8.0);

    if own.loading {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(RichText::new(&own.status).size(13.5).color(MUTED));
        });
        if own.report.is_none() {
            return;
        }
    }

    if let Some(err) = &own.error {
        error_card(ui, err);
        if own.report.is_none() {
            return;
        }
        ui.label(RichText::new("Du siehst den zuletzt gespeicherten Plan.").color(MUTED));
        ui.add_space(8.0);
    }

    if let Some(report) = &own.report {
        let plan =
            ui.scope(|ui| week_tables(ui, &report.days, true, &untis.pruefungen, &untis.stunden));
        match raster::gewischt(ui, plan.response.rect) {
            1 => *action = OwnAction::Next,
            -1 => *action = OwnAction::Prev,
            _ => {}
        }
        return;
    }

    ui.label(
        RichText::new("Noch kein Stundenplan geladen. Melde dich in den Einstellungen an.")
            .size(15.0)
            .color(MUTED),
    );
}

// ==================================================
// APP
// ==================================================

struct App {
    tab: Tab,
    init_done: bool,

    server: String,
    school: String,
    user: String,
    password: String,

    // Lehrer-Tracker
    teacher: String,
    teacher_suggestions_open: bool,
    from: String,
    to: String,

    // Mein Stundenplan
    own: OwnState,

    // Tests, Aufgaben, Noten
    ordner: PathBuf,
    daten: Daten,
    gespeichert: Daten,
    gespeichert_um: Instant,
    speicher_fehler: Option<String>,
    untis: Untis,
    sync_rx: Option<Receiver<Result<Untis, String>>>,
    sync_fehler: Option<String>,
    login_merken: bool,
    rueckgaengig: Option<seiten::Rueckgaengig>,
    form: seiten::Formular,
    umlaute: seiten::Umlautleiste,
    fokus: bool,
    /// Zuletzt gestellte Erinnerung, None = seit dem Start noch keine.
    wecker: Option<Option<NaiveDateTime>>,

    status: String,
    status_error: bool,
    loading: bool,

    report: Option<Report>,
    error: Option<String>,
    credential_notice: Option<String>,
    rx: Option<Receiver<Msg>>,
}

impl Default for App {
    fn default() -> Self {
        Self::neu(daten_ordner(), load_saved_login())
    }
}

impl App {
    fn neu(ordner: PathBuf, login: (Option<SavedLogin>, Option<String>)) -> Self {
        let env = |k: &str, d: &str| std::env::var(k).unwrap_or_else(|_| d.to_string());
        let (saved, keyring_error) = login;
        let login = saved.unwrap_or_else(|| SavedLogin {
            server: env("UNTIS_SERVER", ""),
            school: env("UNTIS_SCHOOL", ""),
            user: env("UNTIS_USER", ""),
            password: env("UNTIS_PASSWORD", ""),
        });

        let mut speicher_fehler = None;
        let mut daten: Daten = schule::lade(&ordner, schule::DATEN).unwrap_or_else(|e| {
            // Nie überschreiben: die unlesbare Datei bleibt zum Retten liegen.
            let weg = ordner.join(format!("{}.kaputt", schule::DATEN));
            let _ = std::fs::rename(ordner.join(schule::DATEN), &weg);
            speicher_fehler = Some(format!(
                "Deine Daten waren nicht lesbar ({e}). Die alte Datei liegt unter {}.",
                weg.display()
            ));
            Daten::default()
        });
        let untis: Untis = schule::lade(&ordner, schule::UNTIS).unwrap_or_default();
        let gespeichert = daten.clone();
        daten.alte_ids_ersetzen();
        daten.verschobene_tests(&untis, Local::now().date_naive());

        // In den Ferien gleich die nächste Schulwoche zeigen.
        let jetzt = Local::now().naive_local();
        let tag = schule::naechster_schultag(&untis.plan, jetzt).map_or(jetzt.date(), |t| t.datum);
        let angemeldet = !login.user.is_empty() && !login.password.is_empty();

        let mut app = Self {
            tab: if angemeldet {
                Tab::Heute
            } else {
                Tab::Einstellungen
            },
            init_done: false,

            server: login.server,
            school: login.school,
            user: login.user,
            password: login.password,

            teacher: String::new(),
            teacher_suggestions_open: false,
            from: String::new(),
            to: String::new(),

            own: OwnState {
                week: montag(tag),
                ..OwnState::default()
            },

            ordner,
            gespeichert,
            gespeichert_um: Instant::now(),
            daten,
            speicher_fehler,
            untis,
            sync_rx: None,
            sync_fehler: None,
            login_merken: false,
            rueckgaengig: None,
            form: seiten::Formular::default(),
            umlaute: seiten::Umlautleiste::default(),
            fokus: false,
            wecker: None,

            status: String::new(),
            status_error: false,
            loading: false,

            report: None,
            error: None,
            credential_notice: keyring_error
                .map(|err| format!("Schlüsselbund nicht verfügbar: {err}")),
            rx: None,
        };
        app.own.report = app.gespeicherter_plan();
        app
    }

    fn fail(&mut self, msg: &str) {
        self.status = msg.to_string();
        self.status_error = true;
    }

    fn poll(&mut self) {
        let mut finished = false;

        if let Some(rx) = &self.rx {
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    Msg::Status(s) => self.status = s,
                    Msg::Done(Ok(report)) => {
                        self.report = Some(report);
                        self.error = None;
                        self.status.clear();
                        self.status_error = false;
                        self.loading = false;
                        finished = true;
                    }
                    Msg::Done(Err(e)) => {
                        self.report = None;
                        self.error = Some(e);
                        self.status.clear();
                        self.loading = false;
                        finished = true;
                    }
                }
            }
        }

        if finished {
            self.rx = None;
        }

        if let Some(ergebnis) = self.sync_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.sync_rx = None;
            self.abgleich_fertig(ergebnis);
        }
    }

    fn check_login(&self) -> Result<(), String> {
        if self.server.trim().is_empty()
            || self.school.trim().is_empty()
            || self.user.trim().is_empty()
            || self.password.is_empty()
        {
            return Err("Server, Schule, Benutzername und Passwort ausfüllen.".to_string());
        }
        Ok(())
    }

    fn make_cfg(&self, kuerzel: String, von: NaiveDate, bis: NaiveDate) -> Config {
        Config {
            server: server_sauber(&self.server),
            school: self.school.trim().to_string(),
            user: self.user.trim().to_string(),
            password: self.password.clone(),
            kuerzel,
            klasse: self.daten.einstellungen.klasse.trim().to_string(),
            von,
            bis,
        }
    }

    fn persist_login(&mut self) {
        self.credential_notice = match save_login(
            &server_sauber(&self.server),
            self.school.trim(),
            self.user.trim(),
            &self.password,
        ) {
            Ok(()) => Some("Angemeldet. Die Zugangsdaten liegen im System-Schlüsselbund.".into()),
            Err(err) => Some(format!("Zugangsdaten nicht gespeichert: {err}")),
        };
    }

    // ----------------------------------------------
    // Abgleich und Speichern
    // ----------------------------------------------

    /// Neuer Login: Plan, Tests und Aufgaben laden, Zugangsdaten bei Erfolg merken.
    fn anmelden(&mut self, ctx: &egui::Context) {
        if let Err(e) = self.check_login() {
            self.sync_fehler = Some(e);
            return;
        }
        self.login_merken = true;
        self.credential_notice = None;
        self.start_abgleich(ctx);
        self.start_own(ctx);
    }

    fn start_abgleich(&mut self, ctx: &egui::Context) {
        if self.sync_rx.is_some() {
            return;
        }
        if let Err(e) = self.check_login() {
            self.sync_fehler = Some(e);
            return;
        }
        self.sync_fehler = None;
        let von = montag(Local::now().date_naive());
        let cfg = self.make_cfg(
            String::new(),
            von,
            von + ChronoDuration::days(VORSCHAU_TAGE),
        );
        let alt = self.untis.clone();
        let (tx, rx) = channel();
        self.sync_rx = Some(rx);
        let ctx = ctx.clone();
        thread::spawn(move || {
            let _ = tx.send(abgleich(&cfg, alt));
            ctx.request_repaint();
        });
    }

    fn abgleich_fertig(&mut self, ergebnis: Result<Untis, String>) {
        match ergebnis {
            Ok(untis) => {
                self.untis = untis;
                self.daten
                    .verschobene_tests(&self.untis, Local::now().date_naive());
                let _ = std::fs::remove_file(self.ordner.join(schule::GESPERRT));
                if let Err(e) = untis_ablegen(&self.ordner, &self.untis, &self.daten) {
                    self.speicher_fehler = Some(e);
                }
                if std::mem::take(&mut self.login_merken) {
                    self.persist_login();
                }
            }
            Err(e) => {
                self.login_merken = false;
                self.sync_fehler = Some(e);
            }
        }
    }

    /// Speichert Änderungen kurz nach der letzten Eingabe, nicht bei jedem Tastendruck.
    fn sichern(&mut self, ctx: &egui::Context, sofort: bool) {
        if self.daten == self.gespeichert {
            return;
        }
        let warten = Duration::from_millis(700);
        if !sofort && self.gespeichert_um.elapsed() < warten {
            ctx.request_repaint_after(warten);
            return;
        }
        self.gespeichert_um = Instant::now();
        let ergebnis = schule::speichere(&self.ordner, schule::DATEN, &self.daten)
            .and_then(|_| kalender_ablegen(&self.ordner, &self.untis, &self.daten));
        match ergebnis {
            Ok(()) => {
                self.gespeichert = self.daten.clone();
                self.speicher_fehler = None;
            }
            Err(e) => self.speicher_fehler = Some(e),
        }
    }

    // ----------------------------------------------
    // Aktuell halten und Erinnerungen
    // ----------------------------------------------

    /// Beim Zurückkehren ins Fenster neu laden, wenn der letzte Stand älter als 30 Minuten ist.
    fn veraltet_pruefen(&mut self, ctx: &egui::Context) {
        let fokus = ctx.input(|i| i.focused);
        if std::mem::replace(&mut self.fokus, fokus) == fokus || !fokus {
            return;
        }
        let jetzt = Local::now().naive_local();
        let veraltet = |s: NaiveDateTime| jetzt - s > ChronoDuration::minutes(30);
        if self.untis.stand.is_some_and(veraltet) && self.check_login().is_ok() {
            self.start_abgleich(ctx);
            self.start_own(ctx);
        }
    }

    fn wecker_pruefen(&mut self) {
        // Eine Minute Luft, damit eine gerade fällige Erinnerung nicht abgestellt wird.
        let ab = Local::now().naive_local() - ChronoDuration::minutes(1);
        let naechste = self.daten.naechste_erinnerung(ab);
        if self.wecker != Some(naechste) && self.daten == self.gespeichert {
            self.wecker = Some(naechste);
            thread::spawn(move || wecker_stellen(naechste));
        }
    }

    // ----------------------------------------------
    // Lehrer-Tracker
    // ----------------------------------------------

    fn start_fetch(&mut self, ctx: &egui::Context) {
        if self.loading {
            return;
        }

        if let Err(e) = self.check_login() {
            self.fail(&format!("{e} Das geht in den Einstellungen."));
            return;
        }

        let input = self.teacher.trim();
        if input.is_empty() {
            self.fail("Bitte ein Lehrer-Kürzel oder einen Namen eingeben.");
            return;
        }
        let kuerzel = if let Some(teacher) = resolve_teacher(&self.untis.lehrer, input) {
            teacher.kuerzel.to_lowercase()
        } else if self
            .untis
            .lehrer
            .iter()
            .any(|teacher| teacher_matches(teacher, input))
        {
            self.fail("Bitte einen passenden Vorschlag auswählen.");
            return;
        } else {
            input.to_lowercase()
        };

        // leer -> aktuelle Woche, nur Von -> ein Tag, Von+Bis -> Zeitraum
        let heute = Local::now().date_naive();
        let datums = (|| -> Result<(NaiveDate, NaiveDate), String> {
            let parse = |s: &str| {
                schule::lies_datum(s, heute)
                    .ok_or_else(|| format!("„{s}“ ist kein Datum. Beispiel: 24.1. oder 24.1.2027"))
            };

            match (self.from.trim(), self.to.trim()) {
                ("", "") => {
                    let mo = montag(heute);
                    Ok((mo, mo + ChronoDuration::days(4)))
                }
                (von, "") => parse(von).map(|d| (d, d)),
                ("", _) => Err("Bitte ein Von-Datum angeben.".into()),
                (von, bis) => {
                    let (v, b) = (parse(von)?, parse(bis)?);
                    if b < v {
                        return Err("Enddatum liegt vor dem Startdatum.".into());
                    }
                    Ok((v, b))
                }
            }
        })();

        let (von, bis) = match datums {
            Ok(d) => d,
            Err(e) => {
                self.fail(&e);
                return;
            }
        };

        let cfg = self.make_cfg(kuerzel, von, bis);

        let (tx, rx) = channel();
        self.rx = Some(rx);
        self.loading = true;
        self.status = "Starte...".into();
        self.status_error = false;
        self.report = None;
        self.error = None;

        let ctx = ctx.clone();
        thread::spawn(move || {
            let result = run(&cfg, &tx, &ctx);
            let _ = tx.send(Msg::Done(result));
            ctx.request_repaint();
        });
    }

    // ----------------------------------------------
    // Mein Stundenplan
    // ----------------------------------------------

    /// Die angezeigte Woche aus dem letzten Abgleich, sofern er sie enthält.
    fn gespeicherter_plan(&self) -> Option<Report> {
        let erster = montag(self.untis.stand?.date());
        let (von, bis) = (self.own.week, self.own.week + ChronoDuration::days(6));
        let enthalten = von >= erster && bis <= erster + ChronoDuration::days(VORSCHAU_TAGE);
        enthalten.then(|| eigener_bericht(&self.untis.plan, &self.user, von, bis))
    }

    fn start_own(&mut self, ctx: &egui::Context) {
        if self.own.loading {
            return;
        }

        self.own.report = self.gespeicherter_plan();
        if let Err(e) = self.check_login() {
            self.own.error = Some(format!("{e} Das geht in den Einstellungen."));
            return;
        }

        let von = self.own.week;
        let bis = von + ChronoDuration::days(6);
        let cfg = self.make_cfg(self.user.trim().to_string(), von, bis);

        let (tx, rx) = channel();
        self.own.rx = Some(rx);
        self.own.loading = true;
        self.own.status = "Wird aktualisiert …".into();
        self.own.error = None;

        let ctx = ctx.clone();
        thread::spawn(move || {
            let result = run_own(&cfg, &tx, &ctx);
            let _ = tx.send(Msg::Done(result));
            ctx.request_repaint();
        });
    }

    fn handle_own_action(&mut self, action: OwnAction, ctx: &egui::Context) {
        match action {
            OwnAction::None => return,
            OwnAction::Prev => self.own.week -= ChronoDuration::days(7),
            OwnAction::Next => self.own.week += ChronoDuration::days(7),
            OwnAction::Today => self.own.week = montag(Local::now().date_naive()),
        }
        self.start_own(ctx);
    }

    // ----------------------------------------------
    // Seite "Lehrer finden"
    // ----------------------------------------------

    fn lehrer_ui(&mut self, ui: &mut Ui) {
        let mut suchen = false;

        seiten::karte(ui, |ui| {
            let breite = ui.available_width();
            ui.horizontal_wrapped(|ui| {
                let feld = ui.add(
                    egui::TextEdit::singleline(&mut self.teacher)
                        .hint_text("Name oder Kürzel")
                        .margin(Margin::symmetric(10.0, 8.0))
                        .desired_width((breite - 160.0).clamp(120.0, 420.0)),
                );
                if feld.changed() {
                    self.teacher_suggestions_open = !self.teacher.trim().is_empty();
                }
                suchen |= feld.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                suchen |= seiten::hauptknopf(ui, "Suchen", !self.loading);
            });

            if self.teacher_suggestions_open {
                self.lehrer_vorschlaege(ui);
            }

            let heute = Local::now().date_naive();
            let mo = montag(heute);
            let text = |d: NaiveDate| d.format("%d.%m.%Y").to_string();
            ui.horizontal_wrapped(|ui| {
                for (name, von, bis) in [
                    ("Diese Woche", String::new(), String::new()),
                    ("Heute", text(heute), String::new()),
                    (
                        "Nächste Woche",
                        text(mo + ChronoDuration::days(7)),
                        text(mo + ChronoDuration::days(11)),
                    ),
                ] {
                    let aktiv = self.from == von && self.to == bis;
                    if seiten::auswahl(ui, name, aktiv) {
                        self.from = von;
                        self.to = bis;
                    }
                }
            });
            egui::CollapsingHeader::new(RichText::new("Anderer Zeitraum").size(13.0).color(MUTED))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for (name, wert) in [("Von", &mut self.from), ("Bis", &mut self.to)] {
                            ui.label(RichText::new(name).color(MUTED));
                            ui.add(
                                egui::TextEdit::singleline(wert)
                                    .hint_text("24.1.")
                                    .desired_width(110.0),
                            );
                        }
                    });
                });

            if !self.status.is_empty() {
                ui.horizontal(|ui| {
                    if self.loading {
                        ui.spinner();
                    }
                    let farbe = if self.status_error { RED } else { MUTED };
                    ui.label(RichText::new(&self.status).color(farbe));
                });
            }
        });
        ui.add_space(12.0);

        if suchen {
            self.teacher_suggestions_open = false;
            self.start_fetch(&ui.ctx().clone());
        }

        if let Some(err) = &self.error {
            error_card(ui, err);
        } else if let Some(report) = &self.report {
            summary_card(ui, report);
            ui.add_space(12.0);
            if !report.fehler.is_empty() {
                warning_card(ui, &report.fehler);
                ui.add_space(12.0);
            }
            week_tables(ui, &report.days, false, &[], &self.untis.stunden);
        } else if !self.loading {
            seiten::leer(
                ui,
                "Wo ist welcher Lehrer?",
                "Namen eintippen, Vorschlag auswählen, suchen.",
            );
        }
    }

    fn lehrer_vorschlaege(&mut self, ui: &mut Ui) {
        let treffer: Vec<(String, String)> = self
            .untis
            .lehrer
            .iter()
            .filter(|t| teacher_matches(t, &self.teacher))
            .map(|t| (t.kuerzel.clone(), format!("{} {}", t.vorname, t.nachname)))
            .collect();
        if treffer.is_empty() {
            ui.label(
                RichText::new(if self.untis.lehrer.is_empty() {
                    "Keine Lehrerliste vorhanden. Das Kürzel reicht, es steht in deinem Stundenplan."
                } else {
                    "Kein passender Name und kein Kürzel gefunden."
                })
                    .size(12.5)
                    .color(MUTED),
            );
            return;
        }
        Frame::none()
            .fill(CARD2)
            .stroke(Stroke::new(1.0_f32, BORDER))
            .rounding(8.0)
            .inner_margin(Margin::same(4.0))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(220.0)
                    .show(ui, |ui| {
                        for (kuerzel, name) in treffer {
                            let (rect, zeile) = ui.allocate_exact_size(
                                egui::vec2(ui.available_width(), 32.0),
                                Sense::click(),
                            );
                            if zeile.hovered() {
                                ui.painter()
                                    .rect_filled(rect, 6.0, ACCENT.gamma_multiply(0.18));
                            }
                            for (x, text, farbe) in [(10.0, &kuerzel, TEXT), (70.0, &name, SOFT)] {
                                ui.painter().text(
                                    rect.left_center() + egui::vec2(x, 0.0),
                                    Align2::LEFT_CENTER,
                                    text,
                                    FontId::proportional(14.5),
                                    farbe,
                                );
                            }
                            if zeile.clicked() {
                                self.teacher = kuerzel;
                                self.teacher_suggestions_open = false;
                            }
                        }
                    });
            });
    }

    // ----------------------------------------------
    // Fenster
    // ----------------------------------------------

    fn zeichne(&mut self, ctx: &egui::Context) {
        self.poll();
        self.own.poll();

        // Quer gehalten liegt die Kamera am Rand, dort bleibt ein Streifen frei.
        #[cfg(target_os = "android")]
        if let Some((links, rechts)) = seitenraender(ctx) {
            let streifen = Frame::none().fill(PANEL);
            egui::SidePanel::left("rand-links")
                .exact_width(links)
                .show_separator_line(false)
                .frame(streifen)
                .show(ctx, |_| {});
            egui::SidePanel::right("rand-rechts")
                .exact_width(rechts)
                .show_separator_line(false)
                .frame(streifen)
                .show(ctx, |_| {});
        }

        if schmal(ctx) {
            self.leiste_unten(ctx);
            self.kopf_mobil(ctx);
        } else {
            self.leiste_links(ctx);
        }

        let mut own_action = OwnAction::None;
        let rand = match (schmal(ctx), self.tab) {
            (true, Tab::Mein) => 6.0, // fünf Tage nebeneinander brauchen jeden Punkt
            (true, _) => 14.0,
            _ => 28.0,
        };
        egui::CentralPanel::default()
            .frame(Frame::none().fill(BG))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(self.tab as u8)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        Frame::none()
                            .inner_margin(Margin::symmetric(rand, rand * 0.8))
                            .show(ui, |ui| {
                                // Listen bleiben lesbar schmal, Wochenpläne nutzen die Breite.
                                let breit = matches!(self.tab, Tab::Mein | Tab::Lehrer);
                                let max = if breit { 1500.0 } else { 900.0 };
                                ui.set_width(ui.available_width().min(max));
                                self.meldezeilen(ui);
                                match self.tab {
                                    Tab::Heute => self.heute_ui(ui),
                                    Tab::Mein => {
                                        seiten::titel(ui, "Stundenplan", "");
                                        own_ui(ui, &self.own, &mut own_action, &self.untis);
                                    }
                                    Tab::Aufgaben => self.aufgaben_ui(ui),
                                    Tab::Noten => self.noten_ui(ui),
                                    Tab::Lehrer => {
                                        seiten::titel(ui, "Lehrer finden", "");
                                        self.lehrer_ui(ui);
                                    }
                                    Tab::Einstellungen => self.einstellungen_ui(ui),
                                }
                                ui.add_space(24.0);
                            });
                    });
            });

        self.rueckgaengig_pruefen();
        self.rueckgaengig_leiste(ctx);
        self.handle_own_action(own_action, ctx);
        self.sichern(ctx, false);
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, eingabe: &mut egui::RawInput) {
        #[cfg(target_os = "ios")]
        if let Some(flaeche) = iphone::flaeche() {
            eingabe.screen_rect = Some(flaeche);
        }
        self.umlaute.tippen(&mut eingabe.events);
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Beim Start alles laden, was der gespeicherte Login erlaubt.
        if !self.init_done {
            self.init_done = true;
            if self.check_login().is_ok() {
                self.start_abgleich(ctx);
                self.start_own(ctx);
            }
        }
        self.zeichne(ctx);
        self.veraltet_pruefen(ctx);
        self.wecker_pruefen();
    }

    fn save(&mut self, _storage: &mut dyn eframe::Storage) {
        self.sichern(&egui::Context::default(), true);
    }

    fn on_exit(&mut self, #[cfg(not(target_os = "ios"))] _gl: Option<&eframe::glow::Context>) {
        self.sichern(&egui::Context::default(), true);
    }
}

fn server_sauber(server: &str) -> String {
    server
        .trim()
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_end_matches('/')
        .to_string()
}

// ==================================================
// DATEIEN UND HINTERGRUNDPRÜFUNG
// ==================================================

#[cfg(target_os = "android")]
static ANDROID: std::sync::OnceLock<winit::platform::android::activity::AndroidApp> =
    std::sync::OnceLock::new();

/// Oben Statusleiste, unten Navigationsleiste oder Tastatur. Am PC beides 0.
fn raender(ctx: &egui::Context) -> (f32, f32) {
    #[cfg(target_os = "ios")]
    return iphone::raender(ctx);

    #[cfg(target_os = "android")]
    if let Some(app) = ANDROID.get() {
        let frei = app.content_rect();
        let punkte = ctx.pixels_per_point();
        let hoehe = ctx.screen_rect().height();
        if frei.bottom > frei.top {
            return (
                frei.top as f32 / punkte,
                (hoehe - frei.bottom as f32 / punkte).max(0.0),
            );
        }
    }
    #[cfg(not(target_os = "ios"))]
    {
        let _ = ctx;
        (0.0, 0.0)
    }
}

#[cfg(target_os = "android")]
fn seitenraender(ctx: &egui::Context) -> Option<(f32, f32)> {
    let frei = ANDROID.get()?.content_rect();
    let punkte = ctx.pixels_per_point();
    let links = frei.left as f32 / punkte;
    let rechts = ctx.screen_rect().width() - frei.right as f32 / punkte;
    (frei.right > frei.left && links.max(rechts) > 1.0).then_some((links.max(0.0), rechts.max(0.0)))
}

fn daten_ordner() -> PathBuf {
    #[cfg(target_os = "android")]
    return ANDROID
        .get()
        .and_then(|app| app.internal_data_path())
        .unwrap_or_default();

    #[cfg(not(target_os = "android"))]
    {
        let pfad = |k: &str| {
            std::env::var_os(k)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        if cfg!(target_os = "windows") {
            return pfad("APPDATA").unwrap_or_default().join("TeacherTracker");
        }
        if cfg!(target_os = "ios") {
            return pfad("HOME")
                .unwrap_or_default()
                .join("Library/Application Support/TeacherTracker");
        }
        pfad("XDG_DATA_HOME")
            .unwrap_or_else(|| pfad("HOME").unwrap_or_default().join(".local/share"))
            .join("teacher-tracker")
    }
}

fn kalender_ablegen(ordner: &Path, untis: &Untis, daten: &Daten) -> Result<(), String> {
    let offen: Vec<schule::Punkt> = daten
        .punkte(untis)
        .into_iter()
        .filter(|p| !p.erledigt)
        .collect();
    let text = schule::kalender(&offen, Local::now().naive_local());
    schule::schreibe(ordner, schule::KALENDER, &text).map(|_| ())
}

fn untis_ablegen(ordner: &Path, untis: &Untis, daten: &Daten) -> Result<(), String> {
    schule::speichere(ordner, schule::UNTIS, untis)?;
    kalender_ablegen(ordner, untis, daten)
}

#[cfg(target_os = "linux")]
fn benachrichtige(m: &schule::Meldung) -> Result<(), String> {
    let dauer = if m.wichtig { "20000" } else { "10000" };
    // Der Text kommt aus WebUntis: spitze Klammern wären sonst Formatierung.
    let text = m.text.replace('&', "&amp;").replace('<', "&lt;");
    let status = std::process::Command::new("notify-send")
        .args([
            "-a",
            "TeacherTracker",
            "-i",
            "teacher-tracker",
            "-t",
            dauer,
            "--",
        ])
        .args([&m.titel, &text])
        .status()
        .map_err(|e| format!("notify-send: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("notify-send: {status}"))
    }
}

#[cfg(target_os = "android")]
fn benachrichtige(m: &schule::Meldung) -> Result<(), String> {
    android::melde(m)
}

/// Holt Neues von WebUntis. Ohne Netz bleibt alles beim letzten Stand.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn hintergrund_holen(ordner: &Path) -> Vec<schule::Meldung> {
    let gesperrt = ordner.join(schule::GESPERRT);
    if gesperrt.exists() {
        println!(
            "Kein Abgleich: WebUntis hat das Passwort abgelehnt. Bitte in der App neu anmelden."
        );
        return Vec::new();
    }
    let untis: Untis = schule::lade(ordner, schule::UNTIS).unwrap_or_default();
    // Das Handy prüft öfter als nötig. WebUntis reicht zweimal in der Stunde.
    let jung = |s: NaiveDateTime| {
        let alter = Local::now().naive_local() - s;
        alter >= ChronoDuration::zero() && alter < ChronoDuration::minutes(25)
    };
    if untis.stand.is_some_and(jung) {
        return Vec::new();
    }
    let (Some(login), _) = load_saved_login() else {
        println!("Kein Abgleich: noch keine Anmeldung gespeichert.");
        return Vec::new();
    };
    let daten: Daten = schule::lade(ordner, schule::DATEN).unwrap_or_default();
    let von = montag(Local::now().date_naive());
    let cfg = Config {
        server: login.server,
        school: login.school,
        user: login.user,
        password: login.password,
        kuerzel: String::new(),
        klasse: daten.einstellungen.klasse.trim().to_string(),
        von,
        bis: von + ChronoDuration::days(VORSCHAU_TAGE),
    };
    let ergebnis = abgleich(&cfg, untis).and_then(|neu| untis_ablegen(ordner, &neu, &daten));
    match ergebnis {
        Ok(()) => Vec::new(),
        Err(e) if e.contains("bad credentials") => {
            if let Err(e) = schule::schreibe(ordner, schule::GESPERRT, "") {
                println!("{e}");
            }
            vec![schule::Meldung {
                titel: "WebUntis-Anmeldung abgelehnt".into(),
                text: "Bitte in TeacherTracker unter Einstellungen neu anmelden.".into(),
                wichtig: true,
            }]
        }
        Err(e) => {
            println!("Kein Abgleich: {e}");
            Vec::new()
        }
    }
}

/// Was jetzt zu melden ist, der neue Merkzettel dazu und wann die nächste Erinnerung kommt.
#[cfg(any(target_os = "linux", target_os = "android"))]
#[allow(clippy::type_complexity)]
fn hintergrund_meldungen(
    ordner: &Path,
) -> Result<
    (
        Vec<schule::Meldung>,
        schule::Gemeldet,
        Option<NaiveDateTime>,
    ),
    String,
> {
    let daten: Daten = schule::lade(ordner, schule::DATEN)?;
    let untis: Untis = schule::lade(ordner, schule::UNTIS).unwrap_or_default();
    let alt: schule::Gemeldet = schule::lade(ordner, schule::GEMELDET).unwrap_or_default();
    let jetzt = Local::now().naive_local();
    let (meldungen, neu) = schule::meldungen(&alt, &untis, &daten, jetzt);
    Ok((meldungen, neu, daten.naechste_erinnerung(jetzt)))
}

/// `--pruefen` läuft alle 30 Minuten über systemd, `--erinnern` genau zur Uhrzeit eines Todos.
#[cfg(target_os = "linux")]
fn pruefen(ordner: &Path, holen: bool) -> Result<(), String> {
    if holen {
        for m in hintergrund_holen(ordner) {
            benachrichtige(&m)?;
        }
    }
    // Beide können zur selben Minute laufen und dürfen nicht doppelt melden.
    let sperre = std::fs::create_dir_all(ordner)
        .and_then(|_| std::fs::File::create(ordner.join("pruefung.lock")))
        .map_err(|e| format!("pruefung.lock: {e}"))?;
    sperre.lock().map_err(|e| format!("pruefung.lock: {e}"))?;
    let (meldungen, neu, naechste) = hintergrund_meldungen(ordner)?;
    for m in &meldungen {
        println!("{}: {}", m.titel, m.text.replace('\n', " | "));
        benachrichtige(m)?;
    }
    schule::speichere(ordner, schule::GEMELDET, &neu)?;
    wecker_stellen(naechste);
    Ok(())
}

/// Lässt systemd zur Uhrzeit der nächsten Erinnerung `--erinnern` starten.
/// Nach einem Neustart des PCs stellt ihn die nächste Prüfung wieder.
#[cfg(target_os = "linux")]
fn wecker_stellen(naechste: Option<NaiveDateTime>) {
    let systemctl = |args: &[&str]| {
        std::process::Command::new("systemctl")
            .arg("--user")
            .args(args)
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    };
    if !systemctl(&["is-active", "-q", "teacher-tracker-pruefen.timer"]) {
        return; // Benachrichtigungen sind abgeschaltet oder nicht eingerichtet
    }
    systemctl(&["stop", "teacher-tracker-erinnerung.timer"]);
    let Some(wann) = naechste else { return };
    let ergebnis = std::process::Command::new("systemd-run")
        .args(["--user", "--quiet", "--collect"])
        .arg("--unit=teacher-tracker-erinnerung")
        .arg(format!("--on-calendar={}", wann.format("%F %T")))
        .args(["--timer-property=AccuracySec=1s", "--"])
        .args([
            "sh",
            "-c",
            "exec \"$HOME/.local/bin/teacher-tracker\" --erinnern",
        ])
        .status();
    if !ergebnis.is_ok_and(|s| s.success()) {
        eprintln!("Erinnerung für {wann} konnte nicht gestellt werden.");
    }
}

#[cfg(target_os = "android")]
fn wecker_stellen(naechste: Option<NaiveDateTime>) {
    if let Err(e) = android::wecker(millis(naechste)) {
        log::error!("Wecker: {e}");
    }
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn wecker_stellen(_: Option<NaiveDateTime>) {}

#[cfg(target_os = "android")]
fn millis(zeit: Option<NaiveDateTime>) -> i64 {
    zeit.and_then(|z| z.and_local_timezone(Local).earliest())
        .map_or(0, |z| z.timestamp_millis())
}

#[cfg(not(handy))]
fn run_desktop() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id("teacher-tracker")
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!(
                    "../packaging/android/res/mipmap-xxxhdpi/ic_launcher.png"
                ))
                .unwrap_or_default(),
            )
            .with_inner_size([1180.0, 820.0])
            .with_min_inner_size([380.0, 560.0]),
        ..Default::default()
    };

    eframe::run_native(
        "TeacherTracker",
        options,
        Box::new(|cc| {
            setup_style(&cc.egui_ctx);
            Ok(Box::new(App::default()))
        }),
    )
}

#[cfg(target_os = "ios")]
fn main() -> eframe::Result<()> {
    eframe::run_native(
        "TeacherTracker",
        eframe::NativeOptions::default(),
        Box::new(|cc| {
            iphone::merken(cc);
            setup_style(&cc.egui_ctx);
            Ok(Box::new(App::default()))
        }),
    )
}

#[cfg(not(handy))]
fn main() -> eframe::Result<()> {
    #[cfg(target_os = "linux")]
    if let Some(art @ ("--pruefen" | "--erinnern")) = std::env::args().nth(1).as_deref() {
        if let Err(e) = pruefen(&daten_ordner(), art == "--pruefen") {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return Ok(());
    }
    run_desktop()
}

#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default().with_max_level(log::LevelFilter::Info),
    );
    android::schluesselbund_oeffnen()
        .expect("Android-Schlüsselbund konnte nicht initialisiert werden");
    let _ = ANDROID.set(app.clone());

    let options = eframe::NativeOptions {
        event_loop_builder: Some(Box::new(move |builder| {
            use winit::platform::android::EventLoopBuilderExtAndroid;
            builder.with_android_app(app);
        })),
        ..Default::default()
    };
    eframe::run_native(
        "TeacherTracker",
        options,
        Box::new(|cc| {
            setup_style(&cc.egui_ctx);
            Ok(Box::new(App::default()))
        }),
    )
    .expect("TeacherTracker konnte nicht gestartet werden");
}
