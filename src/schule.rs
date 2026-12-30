// Schulalltag: Tests, Aufgaben, Planänderungen, Erinnerungen und Noten.
// Bewusst ohne Oberfläche, damit alles per `cargo test` prüfbar ist.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;

use crate::{minuten, verschoben_zu_anderem_termin, weekday_de, zeit};

// ==================================================
// DATEN AUS WEBUNTIS
// ==================================================

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Art {
    Test,
    Schularbeit,
    Plf,
    Hausuebung,
    Eigene,
}

impl Art {
    pub fn name(self) -> &'static str {
        match self {
            Art::Test => "Test",
            Art::Schularbeit => "Schularbeit",
            Art::Plf => "PLF",
            Art::Hausuebung => "Hausübung",
            Art::Eigene => "Eigene Aufgabe",
        }
    }

    pub fn ist_pruefung(self) -> bool {
        matches!(self, Art::Test | Art::Schularbeit | Art::Plf)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Termin {
    pub id: String,
    pub art: Art,
    pub fach: String,
    pub fach_lang: String,
    pub titel: String,
    pub datum: NaiveDate,
    pub von: Option<i64>, // Minuten seit Mitternacht
    pub bis: Option<i64>,
    pub text: String,
    pub raum: String,
    pub lehrer: String,
    pub erledigt: bool,
}

/// Eine Zeile im Raster des Stundenplans, Beginn und Ende in Minuten.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Schulstunde {
    pub name: String,
    pub von: i64,
    pub bis: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Teacher {
    pub kuerzel: String,
    pub vorname: String,
    pub nachname: String,
}

/// WebUntis liefert das Raster je Wochentag, der Tag mit den meisten Stunden gilt für alle.
pub fn lies_stunden(v: &Value) -> Vec<Schulstunde> {
    let tage = v.as_array().into_iter().flatten();
    let stunden = tage.map(|t| {
        let zeilen = t["timeUnits"].as_array().into_iter().flatten();
        let mut stunden: Vec<_> = zeilen
            .filter_map(|z| {
                let (von, bis) = (z["startTime"].as_i64()?, z["endTime"].as_i64()?);
                Some(Schulstunde {
                    name: z["name"].as_str().unwrap_or_default().to_string(),
                    von: minuten(von),
                    bis: minuten(bis),
                })
            })
            .filter(|s| s.bis > s.von)
            .collect();
        stunden.sort_by_key(|s| s.von);
        stunden
    });
    stunden.max_by_key(Vec::len).unwrap_or_default()
}

pub fn lies_lehrer(v: &Value) -> Vec<Teacher> {
    let text = |t: &Value, k: &str| t[k].as_str().unwrap_or_default().trim().to_string();
    let alle = v.as_array().into_iter().flatten();
    let mut lehrer: Vec<_> = alle
        .map(|t| Teacher {
            kuerzel: text(t, "name"),
            vorname: text(t, "foreName"),
            nachname: text(t, "longName"),
        })
        .filter(|t| !t.kuerzel.is_empty())
        .collect();
    lehrer.sort_by_key(|t| format!("{} {}", t.nachname, t.vorname).to_lowercase());
    lehrer
}

/// Letzter Abgleich mit WebUntis. Wird auch ohne Internet angezeigt.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Untis {
    pub stand: Option<NaiveDateTime>,
    pub pruefungen: Vec<Termin>,
    pub hausuebungen: Vec<Termin>,
    pub plan: Vec<Value>,
    pub stunden: Vec<Schulstunde>,
    pub lehrer: Vec<Teacher>,
    pub hinweise: Vec<String>,
}

impl Untis {
    pub fn termine(&self) -> impl Iterator<Item = &Termin> {
        self.pruefungen.iter().chain(&self.hausuebungen)
    }
}

/// "GEO_1" -> "GEO", "INF1" -> "INF": die Ziffer ist nur die Gruppennummer.
pub fn fach_kurz(name: &str) -> String {
    let kurz = name
        .trim()
        .trim_end_matches(|c: char| c.is_ascii_digit())
        .trim_end_matches('_');
    if kurz.is_empty() { name.trim() } else { kurz }.to_string()
}

/// "BWM_1 (Betriebswirtschaft)" -> ("BWM", "Betriebswirtschaft")
fn fach_aus_name(name: &str) -> (String, String) {
    match name.split_once(" (") {
        Some((kurz, lang)) => (fach_kurz(kurz), lang.trim_end_matches(')').to_string()),
        None => (fach_kurz(name), fach_kurz(name)),
    }
}

fn untis_datum(v: &Value) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(&v.as_i64()?.to_string(), "%Y%m%d").ok()
}

fn liste(v: &Value) -> String {
    let namen: Vec<&str> = v
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    namen.join(", ")
}

pub fn lies_pruefungen(antwort: &Value) -> Result<Vec<Termin>, String> {
    let rohe = antwort["data"]["exams"]
        .as_array()
        .ok_or("WebUntis hat keine Testliste geliefert.")?;
    let mut termine: Vec<Termin> = rohe
        .iter()
        .filter_map(|e| {
            let subject = e["subject"].as_str().unwrap_or_default();
            let name = e["name"].as_str().unwrap_or_default().trim();
            let (fach, mut fach_lang) = fach_aus_name(name);
            let kurz = fach_kurz(subject);
            let datum = untis_datum(&e["examDate"])?;
            // Heißt der Test wie das Fach, ist der Name nur eine Wiederholung davon.
            let eigener_name = fach != kurz && !name.is_empty();
            if eigener_name {
                fach_lang = kurz.clone();
            }
            Some(Termin {
                // Schülern liefert WebUntis als id immer 0, daher ein eigener Schlüssel.
                id: format!("e{datum}|{}|{kurz}", e["startTime"].as_i64().unwrap_or(0)),
                art: match e["examType"].as_str().unwrap_or_default() {
                    "SA" => Art::Schularbeit,
                    "PLF" => Art::Plf,
                    _ => Art::Test,
                },
                titel: if eigener_name {
                    name.to_string()
                } else {
                    fach_lang.clone()
                },
                fach: if kurz.is_empty() { fach } else { kurz },
                fach_lang,
                datum,
                von: e["startTime"].as_i64().map(minuten),
                bis: e["endTime"].as_i64().map(minuten),
                text: e["text"].as_str().unwrap_or_default().trim().to_string(),
                raum: liste(&e["rooms"]),
                lehrer: liste(&e["teachers"]),
                erledigt: false,
            })
        })
        .collect();
    termine.sort_by_key(|t| (t.datum, t.von));
    Ok(termine)
}

pub fn lies_hausuebungen(antwort: &Value) -> Result<Vec<Termin>, String> {
    let data = &antwort["data"];
    let rohe = data["homeworks"]
        .as_array()
        .ok_or("WebUntis hat keine Hausübungsliste geliefert.")?;
    let faecher: BTreeMap<i64, &str> = data["lessons"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|l| Some((l["id"].as_i64()?, l["subject"].as_str()?)))
        .collect();
    let mut termine: Vec<Termin> = rohe
        .iter()
        .filter_map(|h| {
            let (fach, fach_lang) = fach_aus_name(
                h["lessonId"]
                    .as_i64()
                    .and_then(|id| faecher.get(&id).copied())
                    .unwrap_or("Hausübung"),
            );
            let text = h["text"].as_str().unwrap_or_default().trim().to_string();
            Some(Termin {
                id: format!("h{}", h["id"].as_i64()?),
                art: Art::Hausuebung,
                titel: if text.is_empty() {
                    fach_lang.clone()
                } else {
                    text
                },
                fach,
                fach_lang,
                datum: untis_datum(&h["dueDate"])?,
                von: None,
                bis: None,
                text: h["remark"].as_str().unwrap_or_default().trim().to_string(),
                raum: String::new(),
                lehrer: String::new(),
                erledigt: h["completed"].as_bool().unwrap_or(false),
            })
        })
        .collect();
    termine.sort_by_key(|t| t.datum);
    Ok(termine)
}

/// "MAK" oder "Test" sagt nichts über den Stoff, ein ganzer Satz schon.
pub fn ist_stoff(text: &str) -> bool {
    text.split_whitespace().filter(|w| *w != "-").count() > 2 || text.chars().count() > 20
}

/// Zerlegt den Teststoff an Komma, Plus, Strichpunkt und Zeilenumbruch.
pub fn stoff_schritte(text: &str) -> Vec<String> {
    let mut teile = vec![String::new()];
    let (mut zitat, mut klammer) = (false, 0i32);
    for c in text.chars() {
        match c {
            '"' | '„' | '“' | '”' => zitat = !zitat,
            '(' => klammer += 1,
            ')' => klammer -= 1,
            _ => {}
        }
        if c == '\n' || (!zitat && klammer <= 0 && matches!(c, ',' | ';' | '+')) {
            // Ein vergessenes Anführungszeichen gilt nur bis zum Zeilenende.
            (zitat, klammer) = (false, 0);
            teile.push(String::new());
        } else if let Some(teil) = teile.last_mut() {
            teil.push(c);
        }
    }
    teile
        .iter()
        .map(|t| {
            t.trim()
                .trim_start_matches(['-', '•', '*'])
                .trim()
                .to_string()
        })
        .filter(|t| !t.is_empty())
        .collect()
}

// ==================================================
// EIGENE DATEN
// ==================================================

#[derive(Clone, Default, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Schritt {
    pub text: String,
    pub fertig: bool,
}

/// Was du zu einem Eintrag ergänzt hast (Notiz, Lernschritte, Haken).
#[derive(Clone, Default, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Zusatz {
    pub erledigt: Option<bool>,
    pub notiz: String,
    pub schritte: Vec<Schritt>,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct EigeneAufgabe {
    pub id: String,
    pub text: String,
    pub fach: String,
    pub datum: Option<NaiveDate>,
    /// Erinnerung am `datum`, in Minuten seit Mitternacht.
    #[serde(default)]
    pub uhrzeit: Option<i64>,
}

impl EigeneAufgabe {
    fn erinnerung(&self) -> Option<NaiveDateTime> {
        Some(self.datum?.and_time(NaiveTime::MIN) + Duration::minutes(self.uhrzeit?))
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Leistung {
    pub name: String,
    /// Direkt eingetragene Note. Bei Punkten zählt der Notenschlüssel.
    pub note: u8,
    pub punkte: Option<(f64, f64)>,
    pub gewicht: u32,
}

/// Prozentgrenzen für 1, 2, 3 und 4.
pub const SCHLUESSEL: [u32; 4] = [88, 75, 63, 50];

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Fachnoten {
    pub leistungen: Vec<Leistung>,
    pub schluessel: [u32; 4],
}

impl Default for Fachnoten {
    fn default() -> Self {
        Self {
            leistungen: Vec::new(),
            schluessel: SCHLUESSEL,
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Einstellungen {
    pub klasse: String,
    pub erinnern_tage: Vec<i64>,
    pub melde_aenderungen: bool,
    pub melde_neue: bool,
    pub melde_morgens: bool,
}

impl Default for Einstellungen {
    fn default() -> Self {
        Self {
            klasse: String::new(),
            erinnern_tage: vec![7, 3, 1],
            melde_aenderungen: true,
            melde_neue: true,
            melde_morgens: true,
        }
    }
}

#[derive(Clone, Default, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Daten {
    pub eigene: Vec<EigeneAufgabe>,
    pub zusatz: BTreeMap<String, Zusatz>,
    pub noten: BTreeMap<String, Fachnoten>,
    pub einstellungen: Einstellungen,
}

/// Ein Eintrag der Aufgabenliste, egal ob aus WebUntis oder selbst angelegt.
#[derive(Clone, Debug)]
pub struct Punkt {
    pub id: String,
    pub art: Art,
    pub fach: String,
    pub titel: String,
    pub datum: Option<NaiveDate>,
    pub von: Option<i64>,
    pub bis: Option<i64>,
    pub text: String,
    pub raum: String,
    pub lehrer: String,
    pub erledigt: bool,
    pub schritte: (usize, usize), // fertig, gesamt
}

impl Punkt {
    /// Prüfungen sind nach dem Termin vorbei, Aufgaben bleiben bis zum Haken offen.
    pub fn offen(&self, heute: NaiveDate) -> bool {
        !self.erledigt && !(self.art.ist_pruefung() && self.datum.is_some_and(|d| d < heute))
    }
}

impl Daten {
    pub fn neue_aufgabe(
        &mut self,
        text: &str,
        fach: &str,
        datum: Option<NaiveDate>,
        uhrzeit: Option<i64>,
    ) -> String {
        let id = self.neue_id();
        self.eigene.push(EigeneAufgabe {
            id: id.clone(),
            text: text.trim().to_string(),
            fach: fach.to_string(),
            datum,
            uhrzeit,
        });
        id
    }

    /// Nach der Uhr statt fortlaufend, damit eine gelöschte id nie wiederkommt.
    fn neue_id(&self) -> String {
        let mut n = chrono::Utc::now().timestamp_micros();
        while self.eigene.iter().any(|e| e.id == format!("o{n}")) {
            n += 1;
        }
        format!("o{n}")
    }

    /// Bis Version 0.2 hießen die Aufgaben o1, o2 ….
    pub fn alte_ids_ersetzen(&mut self) {
        for i in 0..self.eigene.len() {
            if self.eigene[i].id.len() < 12 {
                let neu = self.neue_id();
                let alt = std::mem::replace(&mut self.eigene[i].id, neu.clone());
                if let Some(z) = self.zusatz.remove(&alt) {
                    self.zusatz.insert(neu, z);
                }
            }
        }
    }

    pub fn naechste_erinnerung(&self, jetzt: NaiveDateTime) -> Option<NaiveDateTime> {
        let erledigt = |id: &str| {
            self.zusatz
                .get(id)
                .is_some_and(|z| z.erledigt == Some(true))
        };
        self.eigene
            .iter()
            .filter(|e| !erledigt(&e.id))
            .filter_map(EigeneAufgabe::erinnerung)
            .filter(|t| *t > jetzt)
            .min()
    }

    /// Wurde ein Test verschoben, ziehen Notizen und Lernschritte zum neuen Termin um.
    /// Nur wenn die Zuordnung eindeutig ist.
    pub fn verschobene_tests(&mut self, untis: &Untis, heute: NaiveDate) {
        let mut verwaist: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for id in self.zusatz.keys() {
            let teile: Vec<&str> = id.splitn(3, '|').collect();
            let [datum, _, fach] = teile[..] else {
                continue;
            };
            let aktuell = datum
                .strip_prefix('e')
                .and_then(|d| d.parse::<NaiveDate>().ok())
                .is_some_and(|d| d >= heute - Duration::days(14));
            if aktuell && !untis.pruefungen.iter().any(|t| t.id == *id) {
                verwaist.entry(fach.into()).or_default().push(id.clone());
            }
        }
        for (fach, alt) in verwaist {
            let neu: Vec<&Termin> = untis
                .pruefungen
                .iter()
                .filter(|t| t.fach == fach && t.datum >= heute && !self.zusatz.contains_key(&t.id))
                .collect();
            if let ([alt], [neu]) = (&alt[..], &neu[..]) {
                if let Some(z) = self.zusatz.remove(alt) {
                    self.zusatz.insert(neu.id.clone(), z);
                }
            }
        }
    }

    pub fn punkte(&self, untis: &Untis) -> Vec<Punkt> {
        let leer = Zusatz::default();
        let mut punkte: Vec<Punkt> = untis
            .termine()
            .map(|t| Punkt {
                id: t.id.clone(),
                art: t.art,
                fach: t.fach.clone(),
                titel: t.titel.clone(),
                datum: Some(t.datum),
                von: t.von,
                bis: t.bis,
                text: t.text.clone(),
                raum: t.raum.clone(),
                lehrer: t.lehrer.clone(),
                erledigt: t.erledigt,
                schritte: (0, 0),
            })
            .chain(self.eigene.iter().map(|e| Punkt {
                id: e.id.clone(),
                art: Art::Eigene,
                fach: e.fach.clone(),
                titel: e.text.clone(),
                datum: e.datum,
                von: e.uhrzeit,
                bis: None,
                text: String::new(),
                raum: String::new(),
                lehrer: String::new(),
                erledigt: false,
                schritte: (0, 0),
            }))
            .collect();
        for p in &mut punkte {
            let z = self.zusatz.get(&p.id).unwrap_or(&leer);
            p.erledigt = z.erledigt.unwrap_or(p.erledigt);
            p.schritte = (
                z.schritte.iter().filter(|s| s.fertig).count(),
                z.schritte.len(),
            );
        }
        punkte.sort_by_key(|p| (p.datum.is_none(), p.datum, p.von, p.titel.clone()));
        punkte
    }
}

/// Alle Fächer aus Stundenplan, Tests und Noten, alphabetisch: Kürzel -> Langname.
pub fn faecher(untis: &Untis, daten: &Daten) -> BTreeMap<String, String> {
    let mut alle = BTreeMap::new();
    for p in &untis.plan {
        for su in p["su"].as_array().into_iter().flatten() {
            if let Some(name) = su["name"].as_str().filter(|n| !n.is_empty()) {
                let kurz = fach_kurz(name);
                alle.insert(kurz.clone(), kurz);
            }
        }
    }
    for kurz in daten.noten.keys() {
        alle.insert(kurz.clone(), kurz.clone());
    }
    for t in untis.termine() {
        let lang = alle.entry(t.fach.clone()).or_default();
        if lang.is_empty() || *lang == t.fach {
            *lang = t.fach_lang.clone();
        }
    }
    alle
}

// ==================================================
// DATUM
// ==================================================

pub fn in_tagen(datum: NaiveDate, heute: NaiveDate) -> String {
    match (datum - heute).num_days() {
        0 => "heute".into(),
        1 => "morgen".into(),
        -1 => "gestern".into(),
        n if n < 0 => format!("vor {} Tagen", -n),
        n => format!("in {n} Tagen"),
    }
}

pub fn datum_kurz(d: NaiveDate) -> String {
    let tag = weekday_de(d);
    format!("{}, {}", &tag[..2], d.format("%d.%m."))
}

/// Versteht "24.1.", "24.01.2027", "24.1" und "2027-01-24". Ohne Jahr zählt der nächste solche Tag.
pub fn lies_datum(eingabe: &str, heute: NaiveDate) -> Option<NaiveDate> {
    let e = eingabe.trim();
    if let Ok(d) = NaiveDate::parse_from_str(e, "%Y-%m-%d") {
        return Some(d);
    }
    let teile: Vec<&str> = e
        .split('.')
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .collect();
    let zahl = |i: usize| teile.get(i).and_then(|t| t.parse::<u32>().ok());
    let (tag, monat) = (zahl(0)?, zahl(1)?);
    match teile.len() {
        2 => {
            let d = NaiveDate::from_ymd_opt(heute.year(), monat, tag);
            match d {
                Some(d) if d >= heute => Some(d),
                _ => NaiveDate::from_ymd_opt(heute.year() + 1, monat, tag),
            }
        }
        3 => {
            let jahr = zahl(2)? as i32;
            NaiveDate::from_ymd_opt(if jahr < 100 { 2000 + jahr } else { jahr }, monat, tag)
        }
        _ => None,
    }
}

/// Versteht "17:00", "17.30", "1730", "7" und "17 Uhr" als Minuten seit Mitternacht.
pub fn lies_uhrzeit(eingabe: &str) -> Option<i64> {
    let e = eingabe.trim().trim_end_matches("Uhr").trim_end();
    let (h, m) = match e.split_once([':', '.']) {
        Some((h, m)) if m.len() == 2 => (h, m),
        Some(_) => return None,
        None if e.len() > 2 && e.is_ascii() => e.split_at(e.len() - 2),
        None => (e, "0"),
    };
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some((h * 60 + m) as i64)
}

// ==================================================
// PLANÄNDERUNGEN
// ==================================================

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Wechsel {
    Entfall,
    Raum,
    Vertretung,
    Statt,
    Zusatz,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Aenderung {
    pub datum: NaiveDate,
    pub start: i64,
    pub ende: i64,
    pub fach: String,
    pub wechsel: Wechsel,
    pub text: String,
}

impl Aenderung {
    pub fn satz(&self) -> String {
        format!(
            "{} {}–{}: {} {}",
            datum_kurz(self.datum),
            zeit(self.start),
            zeit(self.ende),
            self.fach,
            self.text
        )
    }
}

fn namen(p: &Value, feld: &str) -> Vec<String> {
    p[feld]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x["name"].as_str())
        .filter(|n| !n.is_empty() && *n != "---")
        .map(str::to_string)
        .collect()
}

fn fach_von(p: &Value) -> String {
    let f: Vec<String> = namen(p, "su").iter().map(|n| fach_kurz(n)).collect();
    if f.is_empty() {
        "Unterricht".into()
    } else {
        f.join(", ")
    }
}

/// (neu, alt), wenn WebUntis zu Raum oder Lehrer einen anderen Ursprungswert nennt.
pub fn ersetzt(p: &Value, feld: &str) -> Option<(String, String)> {
    p[feld].as_array()?.iter().find_map(|x| {
        let alt = x["orgname"].as_str().filter(|a| !a.is_empty())?;
        let neu = x["name"].as_str().unwrap_or_default();
        (neu != alt).then(|| {
            let neu = if neu.is_empty() || neu == "---" {
                "offen"
            } else {
                neu
            };
            (neu.to_string(), alt.to_string())
        })
    })
}

fn fenster(p: &Value) -> Option<(NaiveDate, i64, i64)> {
    Some((
        untis_datum(&p["date"])?,
        minuten(p["startTime"].as_i64()?),
        minuten(p["endTime"].as_i64()?),
    ))
}

fn entfallen(p: &Value) -> bool {
    p["code"].as_str() == Some("cancelled")
}

pub fn aenderungen(plan: &[Value]) -> Vec<Aenderung> {
    let mut slots: BTreeMap<(NaiveDate, i64, i64), Vec<&Value>> = BTreeMap::new();
    for p in plan {
        if let Some(f) = fenster(p) {
            slots.entry(f).or_default().push(p);
        }
    }

    let mut alle: Vec<Aenderung> = Vec::new();
    for ((datum, start, ende), stunden) in slots {
        let mut neu = |fach: String, wechsel: Wechsel, text: String| {
            alle.push(Aenderung {
                datum,
                start,
                ende,
                fach,
                wechsel,
                text,
            })
        };
        let hat_unterricht = stunden.iter().any(|p| !entfallen(p));
        for p in stunden.iter().filter(|p| !entfallen(p)) {
            let fach = fach_von(p);
            let raum = ersetzt(p, "ro");
            let raum_text = raum.as_ref().map(|(n, a)| format!("Raum {n} statt {a}"));
            if let Some((n, a)) = ersetzt(p, "te") {
                let mut text = format!("Vertretung {n} statt {a}");
                if let Some(r) = raum_text {
                    text = format!("{text}, {r}");
                }
                neu(fach, Wechsel::Vertretung, text);
                continue;
            }
            if p["code"].as_str() == Some("irregular") {
                let vorher: Vec<String> = stunden
                    .iter()
                    .filter(|c| entfallen(c))
                    .map(|c| fach_von(c))
                    .collect();
                if !vorher.contains(&fach) {
                    let (wechsel, mut text) = match vorher.first() {
                        Some(alt) => (Wechsel::Statt, format!("statt {alt}")),
                        None => (Wechsel::Zusatz, "zusätzlich".to_string()),
                    };
                    if let Some(r) = raum_text {
                        text = format!("{text}, {r}");
                    }
                    neu(fach, wechsel, text);
                    continue;
                }
            }
            if let Some(r) = raum_text {
                neu(fach, Wechsel::Raum, r);
            }
        }
        if !hat_unterricht {
            let mut gesehen = BTreeSet::new();
            for p in stunden {
                let fach = fach_von(p);
                if gesehen.insert(fach.clone()) {
                    let verlegt = verschoben_zu_anderem_termin(p, plan);
                    neu(
                        fach,
                        Wechsel::Entfall,
                        if verlegt { "verlegt" } else { "entfällt" }.to_string(),
                    );
                }
            }
        }
    }

    // Doppelstunden zu einer Zeile zusammenfassen (Pause bis 10 Minuten).
    alle.sort_by(|a, b| {
        (a.datum, &a.fach, &a.text, a.start).cmp(&(b.datum, &b.fach, &b.text, b.start))
    });
    let mut zusammen: Vec<Aenderung> = Vec::new();
    for a in alle {
        match zusammen.last_mut() {
            Some(l)
                if l.datum == a.datum
                    && l.fach == a.fach
                    && l.text == a.text
                    && a.start - l.ende <= 10 =>
            {
                l.ende = l.ende.max(a.ende)
            }
            _ => zusammen.push(a),
        }
    }
    zusammen.sort_by_key(|a| (a.datum, a.start, a.ende));
    zusammen
}

#[derive(Clone, Debug, PartialEq)]
pub struct Schultag {
    pub datum: NaiveDate,
    pub beginn: i64,
    pub ende: i64,
    pub stunden: usize,
    /// Planmäßiger Beginn, falls die ersten Stunden entfallen.
    pub sonst_beginn: Option<i64>,
}

/// None, wenn an dem Tag kein Unterricht stattfindet.
pub fn schultag(plan: &[Value], datum: NaiveDate) -> Option<Schultag> {
    let am_tag: Vec<(&Value, i64, i64)> = plan
        .iter()
        .filter_map(|p| fenster(p).map(|(d, s, e)| (d, p, s, e)))
        .filter(|(d, ..)| *d == datum)
        .map(|(_, p, s, e)| (p, s, e))
        .collect();
    let aktiv: BTreeSet<(i64, i64)> = am_tag
        .iter()
        .filter(|(p, ..)| !entfallen(p))
        .map(|(_, s, e)| (*s, *e))
        .collect();
    let beginn = aktiv.iter().map(|z| z.0).min()?;
    let geplant = am_tag.iter().map(|(_, s, _)| *s).min()?;
    Some(Schultag {
        datum,
        beginn,
        ende: aktiv.iter().map(|z| z.1).max()?,
        stunden: aktiv.len(),
        sonst_beginn: (geplant < beginn).then_some(geplant),
    })
}

/// Der laufende oder nächste Tag mit Unterricht.
pub fn naechster_schultag(plan: &[Value], jetzt: NaiveDateTime) -> Option<Schultag> {
    let minute = (jetzt.time() - NaiveTime::MIN).num_minutes();
    (0..=30)
        .filter_map(|n| schultag(plan, jetzt.date() + Duration::days(n)))
        .find(|t| t.datum > jetzt.date() || t.ende > minute)
}

// ==================================================
// MELDUNGEN
// ==================================================

#[derive(Clone, Debug, PartialEq)]
pub struct Meldung {
    pub titel: String,
    pub text: String,
    pub wichtig: bool,
}

/// Merkt sich, was schon gemeldet wurde.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Gemeldet {
    pub eingerichtet: bool,
    pub aenderungen: BTreeMap<String, NaiveDate>,
    pub termine: BTreeSet<String>,
    pub erinnert: BTreeSet<String>,
    pub morgen: Option<NaiveDate>,
}

pub fn meldungen(
    alt: &Gemeldet,
    untis: &Untis,
    daten: &Daten,
    jetzt: NaiveDateTime,
) -> (Vec<Meldung>, Gemeldet) {
    let heute = jetzt.date();
    let e = &daten.einstellungen;
    let mut neu = alt.clone();
    let mut aus: Vec<Meldung> = Vec::new();

    // Morgens vor der Schule: Beginn, Ende und was heute anders ist.
    let alle = aenderungen(&untis.plan);
    let minute = (jetzt.time() - NaiveTime::MIN).num_minutes();
    let mut heute_gemeldet = false;
    if neu.morgen != Some(heute) && (5 * 60..10 * 60).contains(&minute) {
        if let Some(tag) = schultag(&untis.plan, heute) {
            neu.morgen = Some(heute);
            if e.melde_morgens && minute < tag.beginn {
                heute_gemeldet = true;
                let anders: Vec<String> = alle
                    .iter()
                    .filter(|a| a.datum == heute)
                    .map(|a| format!("{} {} {}", zeit(a.start), a.fach, a.text))
                    .collect();
                let titel = match tag.sonst_beginn {
                    Some(sonst) => {
                        format!("Heute erst um {} statt {}", zeit(tag.beginn), zeit(sonst))
                    }
                    None => format!("Heute {} bis {}", zeit(tag.beginn), zeit(tag.ende)),
                };
                let mut text = if anders.is_empty() {
                    format!("{} Stunden, alles nach Plan.", tag.stunden)
                } else {
                    anders.join("\n")
                };
                // Ohne Netz ehrlich sagen, dass sich seither etwas geändert haben kann.
                if let Some(stand) = untis.stand.filter(|s| jetzt - *s > Duration::hours(2)) {
                    text.push_str(
                        &stand
                            .format("\nStand: %d.%m., %H:%M (kein Internet)")
                            .to_string(),
                    );
                }
                aus.push(Meldung {
                    titel,
                    text,
                    wichtig: tag.sonst_beginn.is_some(),
                });
            }
        }
    }

    // Neue Planänderungen. Beim allerersten Lauf nur merken, nicht alles nachmelden.
    let mut frisch: Vec<String> = Vec::new();
    let mut aktuell = BTreeMap::new();
    for a in alle.iter().filter(|a| a.datum >= heute) {
        let satz = a.satz();
        if !alt.aenderungen.contains_key(&satz) && !(heute_gemeldet && a.datum == heute) {
            frisch.push(satz.clone());
        }
        aktuell.insert(satz, a.datum);
    }
    neu.aenderungen = aktuell;
    if alt.eingerichtet && e.melde_aenderungen && !frisch.is_empty() {
        let n = frisch.len();
        let mut text = frisch
            .iter()
            .take(6)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n");
        if n > 6 {
            text.push_str(&format!("\n… und {} weitere", n - 6));
        }
        aus.push(Meldung {
            titel: if n == 1 {
                "Stundenplan geändert".into()
            } else {
                format!("{n} Änderungen im Stundenplan")
            },
            text,
            wichtig: true,
        });
    }

    // Neu eingetragene Tests und Hausübungen.
    for t in untis.termine().filter(|t| t.datum >= heute) {
        if neu.termine.insert(t.id.clone()) && alt.eingerichtet && e.melde_neue {
            aus.push(Meldung {
                titel: format!("Neu: {} {}", t.art.name(), t.fach),
                text: format!(
                    "{} ({}){}",
                    datum_kurz(t.datum),
                    in_tagen(t.datum, heute),
                    if t.art == Art::Hausuebung {
                        format!("\n{}", t.titel)
                    } else if ist_stoff(&t.text) {
                        format!("\n{}", t.text)
                    } else {
                        String::new()
                    }
                ),
                wichtig: false,
            });
        }
    }

    // Eigene Aufgaben mit Uhrzeit. Verpasstes wird einen Tag lang nachgeholt.
    let punkte = daten.punkte(untis);
    for e in &daten.eigene {
        let Some(wann) = e.erinnerung() else { continue };
        let offen = punkte.iter().any(|p| p.id == e.id && !p.erledigt);
        if !offen || wann > jetzt || jetzt - wann > Duration::hours(24) {
            continue;
        }
        if neu
            .erinnert
            .insert(format!("{}|{}", e.id, wann.format("%FT%R")))
        {
            let mut text = format!("{}, {} Uhr", datum_kurz(wann.date()), wann.format("%H:%M"));
            if !e.fach.is_empty() {
                text = format!("{} · {text}", e.fach);
            }
            aus.push(Meldung {
                titel: e.text.clone(),
                text,
                wichtig: true,
            });
        }
    }

    // Erinnerungen. Pro Stufe einmal; verpasste Stufen werden zusammengefasst.
    for p in daten.punkte(untis).iter().filter(|p| p.offen(heute)) {
        let Some(datum) = p.datum else { continue };
        if p.art == Art::Eigene && p.von.is_some() {
            continue; // hat ihre eigene Uhrzeit
        }
        let tage = (datum - heute).num_days();
        let faellig: Vec<i64> = e
            .erinnern_tage
            .iter()
            .copied()
            .filter(|s| tage >= 0 && tage <= *s && (p.art.ist_pruefung() || *s <= 3))
            .collect();
        let Some(stufe) = faellig.iter().min() else {
            continue;
        };
        let schon = neu.erinnert.contains(&format!("{}|{stufe}", p.id));
        for s in &faellig {
            neu.erinnert.insert(format!("{}|{s}", p.id));
        }
        if schon {
            continue;
        }
        let mut text = if p.art.ist_pruefung() {
            match p.von {
                Some(von) => format!("{} um {}", datum_kurz(datum), zeit(von)),
                None => datum_kurz(datum),
            }
        } else {
            p.titel.clone()
        };
        match p.schritte {
            (_, 0) if p.art.ist_pruefung() && ist_stoff(&p.text) => {
                text.push_str(&format!("\n{}", p.text))
            }
            (_, 0) => {}
            (f, g) => text.push_str(&format!("\n{f} von {g} Lernschritten fertig")),
        }
        let was = if p.fach.is_empty() {
            p.art.name().to_string()
        } else {
            format!("{} {}", p.fach, p.art.name())
        };
        aus.push(Meldung {
            titel: format!("{was} {}", in_tagen(datum, heute)),
            text,
            wichtig: tage <= 1,
        });
    }

    // Aufräumen: Gelöschtes und Vergangenes nicht ewig mitschleppen.
    let bekannt: BTreeSet<String> = daten
        .punkte(untis)
        .iter()
        .filter(|p| p.datum.is_none_or(|d| d >= heute - Duration::days(1)))
        .map(|p| p.id.clone())
        .collect();
    neu.termine.retain(|id| bekannt.contains(id));
    neu.erinnert.retain(|k| {
        k.rsplit_once('|')
            .is_some_and(|(id, _)| bekannt.contains(id))
    });
    neu.eingerichtet = true;
    (aus, neu)
}

// ==================================================
// NOTEN
// ==================================================

pub fn note_aus_punkten(punkte: f64, maximum: f64, schluessel: &[u32; 4]) -> u8 {
    let prozent = if maximum > 0.0 {
        punkte / maximum * 100.0
    } else {
        0.0
    };
    // Kleine Toleranz gegen Rundungsfehler, z. B. 26,4 von 30 = 88 %.
    schluessel
        .iter()
        .position(|g| prozent + 1e-9 >= *g as f64)
        .map_or(5, |i| i as u8 + 1)
}

/// Kleinste Punktezahl für eine Note, auf halbe Punkte aufgerundet.
pub fn punkte_fuer(note: u8, maximum: f64, schluessel: &[u32; 4]) -> f64 {
    match note {
        1..=4 => {
            let genau = schluessel[note as usize - 1] as f64 * maximum / 100.0;
            ((genau * 2.0 - 1e-9).ceil() / 2.0).min(maximum)
        }
        _ => 0.0,
    }
}

/// Bei genau ,5 wird vorsichtig zur schlechteren Note gerundet.
fn runde(summe: u32, gewicht: u32) -> u8 {
    ((2 * summe + gewicht) / (2 * gewicht)).clamp(1, 5) as u8
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Bedarf {
    /// Auch ein Fünfer ändert nichts mehr.
    Sicher,
    /// Mindestens diese Note im nächsten Test.
    Note(u8),
    /// So viele Einser in Folge wären nötig.
    Einser(u32),
    Unmoeglich,
}

impl Fachnoten {
    pub fn note(&self, l: &Leistung) -> u8 {
        match l.punkte {
            Some((p, max)) => note_aus_punkten(p, max, &self.schluessel),
            None => l.note,
        }
    }

    fn summe(&self) -> (u32, u32) {
        self.leistungen.iter().fold((0, 0), |(s, g), l| {
            (s + self.note(l) as u32 * l.gewicht, g + l.gewicht)
        })
    }

    pub fn schnitt(&self) -> Option<f64> {
        let (s, g) = self.summe();
        (g > 0).then(|| s as f64 / g as f64)
    }

    pub fn zeugnis(&self) -> Option<u8> {
        let (s, g) = self.summe();
        (g > 0).then(|| runde(s, g))
    }

    /// Was muss der nächste Test (mit diesem Gewicht) werden, damit `ziel` herauskommt?
    pub fn bedarf(&self, ziel: u8, gewicht: u32) -> Bedarf {
        let (s, g) = self.summe();
        let mit = |note: u32, anzahl: u32| {
            runde(s + note * gewicht * anzahl, g + gewicht * anzahl) <= ziel
        };
        match (1..=5).rev().find(|n| mit(*n, 1)) {
            Some(5) => Bedarf::Sicher,
            Some(n) => Bedarf::Note(n as u8),
            None => (2..=6)
                .find(|n| mit(1, *n))
                .map_or(Bedarf::Unmoeglich, Bedarf::Einser),
        }
    }
}

// ==================================================
// KALENDER
// ==================================================

pub fn kalender(punkte: &[Punkt], stand: NaiveDateTime) -> String {
    let sauber = |s: &str| {
        s.replace('\\', "\\\\")
            .replace(';', "\\;")
            .replace(',', "\\,")
            .replace('\n', "\\n")
    };
    let mut aus = String::from(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//TeacherTracker//DE\r\nX-WR-CALNAME:Schule\r\n",
    );
    for p in punkte {
        let Some(d) = p.datum else { continue };
        let tag = d.format("%Y%m%d");
        let zeiten = match (p.von, p.bis) {
            (Some(v), Some(b)) => format!(
                "DTSTART:{tag}T{:02}{:02}00\r\nDTEND:{tag}T{:02}{:02}00\r\n",
                v / 60,
                v % 60,
                b / 60,
                b % 60
            ),
            (Some(v), None) => format!("DTSTART:{tag}T{:02}{:02}00\r\n", v / 60, v % 60),
            _ => format!(
                "DTSTART;VALUE=DATE:{tag}\r\nDTEND;VALUE=DATE:{}\r\n",
                (d + Duration::days(1)).format("%Y%m%d")
            ),
        };
        let titel = match p.art {
            Art::Eigene | Art::Hausuebung if p.fach.is_empty() => p.titel.clone(),
            Art::Eigene => format!("{}: {}", p.fach, p.titel),
            Art::Hausuebung => format!("HÜ {}: {}", p.fach, p.titel),
            _ => format!("{} {}", p.fach, p.art.name()),
        };
        aus.push_str(&format!(
            "BEGIN:VEVENT\r\nUID:{}@teachertracker\r\nDTSTAMP:{}\r\n{zeiten}SUMMARY:{}\r\n",
            p.id,
            stand.format("%Y%m%dT%H%M%S"),
            sauber(&titel)
        ));
        if !p.text.is_empty() {
            aus.push_str(&format!("DESCRIPTION:{}\r\n", sauber(&p.text)));
        }
        if !p.raum.is_empty() {
            aus.push_str(&format!("LOCATION:{}\r\n", sauber(&p.raum)));
        }
        aus.push_str("END:VEVENT\r\n");
    }
    aus.push_str("END:VCALENDAR\r\n");
    aus
}

// ==================================================
// SPEICHERN
// ==================================================

pub const DATEN: &str = "daten.json"; // schreibt nur die App
pub const UNTIS: &str = "untis.json"; // letzter Abgleich
pub const GEMELDET: &str = "gemeldet.json"; // schreibt nur die Hintergrundprüfung
pub const KALENDER: &str = "schultermine.ics";
/// Liegt da, wenn WebUntis das Passwort abgelehnt hat. Verhindert, dass die
/// Hintergrundprüfung das Konto mit ständigen Fehlversuchen sperrt.
pub const GESPERRT: &str = "anmeldung-abgelehnt";

/// Eine fehlende Datei ist kein Fehler, eine unlesbare schon.
pub fn lade<T: DeserializeOwned + Default>(ordner: &Path, name: &str) -> Result<T, String> {
    match fs::read_to_string(ordner.join(name)) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("{name}: {e}")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(format!("{name}: {e}")),
    }
}

pub fn schreibe(ordner: &Path, name: &str, inhalt: &str) -> Result<PathBuf, String> {
    let pfad = ordner.join(name);
    let tmp = ordner.join(format!("{name}.{}.tmp", std::process::id()));
    fs::create_dir_all(ordner)
        .and_then(|_| fs::write(&tmp, inhalt))
        .and_then(|_| fs::rename(&tmp, &pfad))
        .map_err(|e| format!("Speichern fehlgeschlagen ({}): {e}", pfad.display()))?;
    Ok(pfad)
}

pub fn speichere<T: Serialize>(ordner: &Path, name: &str, daten: &T) -> Result<(), String> {
    let text = serde_json::to_string_pretty(daten).map_err(|e| e.to_string())?;
    schreibe(ordner, name, &text).map(|_| ())
}
