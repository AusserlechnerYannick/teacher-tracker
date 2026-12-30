// Logiktests und ein Bedientest ohne Fenster: Er klickt sich durch die echte
// Oberfläche. Mit TT_BILDER=<Ordner> legt er dabei Bildschirmfotos ab.

use std::collections::HashMap;
use std::path::PathBuf;

use chrono::{Duration as Tage, Local, NaiveDate, NaiveDateTime};
use eframe::egui::{self, epaint, Color32, Event, Modifiers, PointerButton, Pos2, Rect};
use serde_json::{json, Value};

use crate::schule::{self, *};
use crate::{build_days, datum_int, eintragen, App, SavedLogin, Tab};

fn tag(text: &str) -> NaiveDate {
    NaiveDate::parse_from_str(text, "%Y-%m-%d").unwrap()
}

fn um(datum: &str, zeit: &str) -> NaiveDateTime {
    NaiveDateTime::parse_from_str(&format!("{datum} {zeit}"), "%Y-%m-%d %H:%M").unwrap()
}

fn stunde(datum: NaiveDate, von: i64, bis: i64, fach: &str, code: &str) -> Value {
    let mut s = json!({
        "id": datum_int(datum) * 10_000 + von,
        "date": datum_int(datum), "startTime": von, "endTime": bis,
        "su": [{"id": 1, "name": fach}],
        "te": [{"id": 1, "name": "MUS"}],
        "ro": [{"id": 1, "name": "12"}],
        "kl": [{"id": 1, "name": "4A"}],
    });
    if !code.is_empty() {
        s["code"] = json!(code);
    }
    s
}

// ==================================================
// LOGIK
// ==================================================

#[test]
fn liest_tests_aus_webuntis() {
    let antwort = json!({"data": {"exams": [
        {"id": 0, "examType": "PLF", "name": "Karten lesen", "examDate": 20270127, "startTime": 800,
         "endTime": 940, "subject": "GEO_1", "teachers": ["MUS"], "rooms": ["12"], "text": "PLF"},
        {"id": 0, "examType": "SA", "name": "D (Deutsch)", "examDate": 20270125, "startTime": 1040,
         "endTime": 1220, "subject": "D", "teachers": [], "rooms": [], "text": " Naturalismus "},
        {"id": 0, "examType": "TE", "name": "kaputt", "examDate": null, "subject": "D"},
    ]}});
    let t = lies_pruefungen(&antwort).unwrap();
    assert_eq!(t.len(), 2, "Einträge ohne Datum fallen weg");
    assert_ne!(t[0].id, t[1].id, "WebUntis liefert für alle Tests id 0");
    assert_eq!(
        (t[0].art, t[0].fach.as_str(), t[0].titel.as_str()),
        (Art::Schularbeit, "D", "Deutsch")
    );
    assert_eq!(
        (t[0].von, t[0].bis, t[0].text.as_str()),
        (Some(640), Some(740), "Naturalismus")
    );
    assert_eq!(
        (t[1].art, t[1].fach.as_str(), t[1].titel.as_str()),
        (Art::Plf, "GEO", "Karten lesen")
    );
    assert!(lies_pruefungen(&json!({"data": {}})).is_err());
}

#[test]
fn notizen_folgen_einem_verschobenen_test() {
    let heute = tag("2027-01-04");
    let test = |id: &str, datum: &str| beispiel_termin(id, datum);
    let mut daten = Daten::default();
    daten
        .zusatz
        .entry("e2027-01-12|800|BIO".into())
        .or_default()
        .notiz = "Kapitel 3".into();
    let neu = Untis {
        pruefungen: vec![test("e2027-01-19|800|BIO", "2027-01-19")],
        ..Untis::default()
    };

    let mut d = daten.clone();
    d.verschobene_tests(&neu, heute);
    assert_eq!(d.zusatz.keys().collect::<Vec<_>>(), ["e2027-01-19|800|BIO"]);

    // Uneindeutig oder noch vorhanden: nichts anfassen.
    let zwei = Untis {
        pruefungen: vec![
            test("e2027-01-19|800|BIO", "2027-01-19"),
            test("e2027-02-19|800|BIO", "2027-02-19"),
        ],
        ..Untis::default()
    };
    let da = Untis {
        pruefungen: vec![
            test("e2027-01-12|800|BIO", "2027-01-12"),
            test("e2027-02-19|800|BIO", "2027-02-19"),
        ],
        ..Untis::default()
    };
    for u in [zwei, da, Untis::default()] {
        let mut d = daten.clone();
        d.verschobene_tests(&u, heute);
        assert_eq!(d, daten);
    }
}

#[test]
fn liest_hausuebungen_aus_webuntis() {
    let antwort = json!({"data": {
        "homeworks": [{"id": 7, "lessonId": 9, "dueDate": 20270111, "text": "Buch S. 40", "completed": true}],
        "lessons": [{"id": 9, "subject": "E1 (Englisch)"}],
    }});
    let h = &lies_hausuebungen(&antwort).unwrap()[0];
    assert_eq!(
        (h.id.as_str(), h.fach.as_str(), h.titel.as_str()),
        ("h7", "E", "Buch S. 40")
    );
    assert!(h.erledigt);
    assert!(lies_hausuebungen(&json!({})).is_err());
}

#[test]
fn zerlegt_teststoff() {
    assert_eq!(
        stoff_schritte("Lektüre \"Haus, Hof + Garten\" + Epoche (1880, 1900); Rhetorik\n- Kommas"),
        [
            "Lektüre \"Haus, Hof + Garten\"",
            "Epoche (1880, 1900)",
            "Rhetorik",
            "Kommas"
        ]
    );
    assert_eq!(stoff_schritte("offenes \"Zitat, Rest\na, b").len(), 3);
    assert!(!ist_stoff("MAK") && !ist_stoff("PLF - GEO") && ist_stoff("Kapitel 3 und 4"));
}

#[test]
fn stundenplan_zeigt_ersatz_und_doppelstunden() {
    let d = tag("2027-01-11");
    let mut raum = stunde(d, 1040, 1130, "D", "irregular");
    raum["ro"] = json!([{"id": 2, "name": "TS2", "orgid": 1, "orgname": "12"}]);
    let mut plan = vec![
        stunde(d, 800, 850, "INF1", ""),
        stunde(d, 850, 940, "INF1", ""),
        stunde(d, 940, 1030, "RK", "cancelled"),
        stunde(d, 940, 1030, "PH", "irregular"),
        raum,
        stunde(d, 1130, 1220, "D", "cancelled"),
    ];
    for _ in 0..2 {
        let mut treffer = Default::default();
        plan.iter().for_each(|p| eintragen(&mut treffer, p, None));
        let b = crate::raster::bloecke(&build_days(&treffer, d, d)[0]);
        let kurz: Vec<_> = b
            .iter()
            .map(|l| {
                (
                    l.start,
                    l.ende,
                    l.fach.join(","),
                    l.hinweis.join(","),
                    l.entfaellt,
                )
            })
            .collect();
        assert_eq!(
            kurz,
            [
                (480, 580, "INF1".into(), "".into(), false),
                (580, 630, "PH".into(), "statt RK".into(), false),
                (640, 690, "D".into(), "Raum statt 12".into(), false),
                (690, 740, "D".into(), "".into(), true),
            ]
        );
        plan.reverse(); // WebUntis liefert die Einträge in beliebiger Reihenfolge
    }
}

#[test]
fn liest_raster_und_lehrer_der_schule() {
    let raster = lies_stunden(&json!([
        {"day": 2, "timeUnits": [{"name": "1", "startTime": 745, "endTime": 830}]},
        {"day": 3, "timeUnits": [{"name": "1", "startTime": 835, "endTime": 920},
                                  {"name": "0", "startTime": 745, "endTime": 830}, {"name": "x"}]},
    ]));
    let kurz: Vec<_> = raster.iter().map(|s| (&s.name[..], s.von, s.bis)).collect();
    assert_eq!(kurz, [("0", 465, 510), ("1", 515, 560)]);
    assert!(lies_stunden(&json!(null)).is_empty());
    let lehrer = lies_lehrer(&json!([{"name": "WIN", "longName": "Winter"}, {"name": ""},
                                     {"name": "BER", "foreName": "Berta", "longName": "Beispiel"}]));
    let kurz: Vec<_> = lehrer.iter().map(|l| &l.kuerzel[..]).collect();
    assert_eq!(kurz, ["BER", "WIN"]);
}

#[test]
fn zeigt_unterricht_vor_acht_und_am_abend() {
    let d = tag("2027-01-11");
    let mut treffer = Default::default();
    for p in [stunde(d, 715, 800, "D", ""), stunde(d, 1800, 1930, "E", "")] {
        eintragen(&mut treffer, &p, None);
    }
    let zeiten: Vec<_> = crate::raster::bloecke(&build_days(&treffer, d, d)[0])
        .iter()
        .map(|l| (l.start, l.ende))
        .collect();
    assert_eq!(zeiten, [(435, 480), (1080, 1170)]);
    eintragen(&mut treffer, &stunde(d, 0, 2359, "X", ""), None);
    assert!(treffer.values().all(|e| e.start >= 360 && e.ende <= 1320));
}

#[test]
fn versteht_uhrzeiten() {
    for (text, minuten) in [
        ("17:00", Some(1020)),
        ("7.05", Some(425)),
        ("1730", Some(1050)),
        ("730", Some(450)),
        ("17", Some(1020)),
        (" 17 Uhr ", Some(1020)),
        ("0:00", Some(0)),
        ("24:00", None),
        ("17:60", None),
        ("17:3", None),
        ("", None),
        ("abc", None),
        ("ä5", None),
    ] {
        assert_eq!(schule::lies_uhrzeit(text), minuten, "{text}");
    }
}

#[test]
fn erinnert_zur_uhrzeit() {
    let untis = Untis::default();
    let mut daten = Daten::default();
    let id = daten.neue_aufgabe("Turnsachen", "", Some(tag("2027-01-11")), Some(17 * 60));
    daten.neue_aufgabe("ohne Uhrzeit", "", None, None);
    assert_eq!(
        daten.naechste_erinnerung(um("2027-01-11", "16:59")),
        Some(um("2027-01-11", "17:00"))
    );
    assert_eq!(daten.naechste_erinnerung(um("2027-01-11", "17:00")), None);

    let titel = |m: &[schule::Meldung]| m.iter().map(|m| m.titel.clone()).collect::<Vec<_>>();
    let start = Gemeldet {
        eingerichtet: true,
        ..Gemeldet::default()
    };
    let (m, g) = meldungen(&start, &untis, &daten, um("2027-01-11", "16:59"));
    assert_eq!(titel(&m), Vec::<String>::new());
    let (m, g) = meldungen(&g, &untis, &daten, um("2027-01-11", "17:00"));
    assert_eq!(titel(&m), ["Turnsachen"]);
    assert_eq!(m[0].text, "Mo, 11.01., 17:00 Uhr");
    for spaeter in [um("2027-01-11", "17:30"), um("2027-01-12", "06:00")] {
        let (m, _) = meldungen(&g, &untis, &daten, spaeter);
        assert!(!titel(&m).contains(&"Turnsachen".into()), "{spaeter}");
    }
    let (_, g) = meldungen(&g, &untis, &daten, um("2027-01-12", "06:00"));
    let (m, _) = meldungen(&g, &untis, &daten, um("2027-01-12", "06:30"));
    assert_eq!(
        titel(&m),
        Vec::<String>::new(),
        "nach Mitternacht nicht nochmals"
    );

    // Verpasst, weil das Gerät aus war: nachholen, aber nicht nach Tagen.
    let (m, _) = meldungen(&start, &untis, &daten, um("2027-01-12", "07:00"));
    assert_eq!(titel(&m), ["Turnsachen"]);
    let (m, _) = meldungen(&start, &untis, &daten, um("2027-01-13", "07:00"));
    assert_eq!(titel(&m), Vec::<String>::new());

    daten.zusatz.entry(id).or_default().erledigt = Some(true);
    let (m, _) = meldungen(&start, &untis, &daten, um("2027-01-11", "17:00"));
    assert_eq!(titel(&m), Vec::<String>::new());
    assert_eq!(daten.naechste_erinnerung(um("2027-01-11", "08:00")), None);
}

// ==================================================
// EINGABEN
// ==================================================

#[test]
fn versteht_datumseingaben() {
    let heute = tag("2026-12-25");
    for (text, soll) in [
        ("24.1.", Some("2027-01-24")),
        ("31.12", Some("2026-12-31")),
        ("25.12.", Some("2026-12-25")),
        (" 3.2.27 ", Some("2027-02-03")),
        ("2027-01-24", Some("2027-01-24")),
        ("31.2.", None),
        ("bald", None),
        ("", None),
    ] {
        assert_eq!(lies_datum(text, heute), soll.map(tag), "{text}");
    }
}

#[test]
fn erkennt_planaenderungen() {
    let d = tag("2027-01-11");
    let mut raum = stunde(d, 1040, 1130, "D", "irregular");
    raum["ro"] = json!([{"id": 2, "name": "TS2", "orgid": 1, "orgname": "12"}]);
    let mut lehrer = stunde(d, 1230, 1320, "E1", "irregular");
    lehrer["te"] = json!([{"id": 2, "name": "NEU", "orgid": 1, "orgname": "MUS"}]);
    let plan = vec![
        stunde(d, 800, 850, "AM", "cancelled"),
        stunde(d, 850, 940, "AM", "cancelled"),
        stunde(d, 940, 1030, "RK", "cancelled"),
        stunde(d, 940, 1030, "PH", "irregular"),
        stunde(d, 1040, 1130, "D", "cancelled"),
        raum,
        stunde(d, 1130, 1220, "INF1", ""),
        lehrer,
    ];
    let a = aenderungen(&plan);
    let kurz: Vec<_> = a
        .iter()
        .map(|a| (a.start, a.ende, a.fach.as_str(), a.text.as_str(), a.wechsel))
        .collect();
    assert_eq!(
        kurz,
        [
            (480, 580, "AM", "entfällt", Wechsel::Entfall),
            (580, 630, "PH", "statt RK", Wechsel::Statt),
            (640, 690, "D", "Raum TS2 statt 12", Wechsel::Raum),
            (
                750,
                800,
                "E",
                "Vertretung NEU statt MUS",
                Wechsel::Vertretung
            ),
        ]
    );
    let t = schultag(&plan, d).unwrap();
    assert_eq!(
        (t.beginn, t.ende, t.stunden, t.sonst_beginn),
        (580, 800, 4, Some(480))
    );
    assert_eq!(schultag(&plan[..2], d), None);
}

fn beispiel_termin(id: &str, datum: &str) -> Termin {
    Termin {
        id: id.into(),
        art: Art::Test,
        fach: "BIO".into(),
        fach_lang: "Betriebswirtschaft".into(),
        titel: "Betriebswirtschaft".into(),
        datum: tag(datum),
        von: Some(480),
        bis: Some(530),
        text: String::new(),
        raum: String::new(),
        lehrer: String::new(),
        erledigt: false,
    }
}

#[test]
fn meldet_alles_genau_einmal() {
    let montag = tag("2027-01-11");
    let mut untis = Untis {
        stand: Some(um("2027-01-04", "17:00")),
        plan: vec![
            stunde(montag, 800, 850, "AM", ""),
            stunde(montag, 850, 940, "D", ""),
        ],
        pruefungen: vec![beispiel_termin("e1", "2027-01-20")],
        ..Untis::default()
    };
    let mut daten = Daten::default();

    // Erster Lauf merkt sich nur den Stand.
    let (m, g) = meldungen(
        &Gemeldet::default(),
        &untis,
        &daten,
        um("2027-01-04", "17:00"),
    );
    assert_eq!(m, []);

    // Neuer Test und Entfall.
    untis.pruefungen.push(beispiel_termin("e2", "2027-01-28"));
    untis.plan[0]["code"] = json!("cancelled");
    let (m, g) = meldungen(&g, &untis, &daten, um("2027-01-04", "17:30"));
    let titel: Vec<_> = m.iter().map(|m| m.titel.as_str()).collect();
    assert_eq!(titel, ["Stundenplan geändert", "Neu: Test BIO"]);
    assert_eq!(m[0].text, "Mo, 11.01. 08:00–08:50: AM entfällt");
    let (m, g) = meldungen(&g, &untis, &daten, um("2027-01-04", "18:00"));
    assert_eq!(m, [], "nichts doppelt");

    // Morgens: Beginn mit Hinweis auf den alten Stand, danach still.
    let (m, g) = meldungen(&g, &untis, &daten, um("2027-01-11", "06:30"));
    assert_eq!(m.len(), 1);
    assert_eq!(m[0].titel, "Heute erst um 08:50 statt 08:00");
    assert!(m[0].text.contains("08:00 AM entfällt") && m[0].text.contains("Stand: 04.01."));
    let (m, g) = meldungen(&g, &untis, &daten, um("2027-01-11", "07:00"));
    assert_eq!(m, []);

    // Erinnerungen 7, 3 und 1 Tag vorher. War der PC aus, kommt nur die jüngste.
    let (m, g) = meldungen(&g, &untis, &daten, um("2027-01-13", "15:00"));
    assert_eq!(m[0].titel, "BIO Test in 7 Tagen");
    let (m, g) = meldungen(&g, &untis, &daten, um("2027-01-14", "15:00"));
    assert_eq!(m, []);
    let (m, g) = meldungen(&g, &untis, &daten, um("2027-01-19", "15:00"));
    assert_eq!(
        m.iter().map(|m| m.titel.as_str()).collect::<Vec<_>>(),
        ["BIO Test morgen"]
    );

    // Abgehakt heißt keine Erinnerung mehr.
    daten.zusatz.entry("e2".into()).or_default().erledigt = Some(true);
    let (m, _) = meldungen(&g, &untis, &daten, um("2027-01-25", "15:00"));
    assert_eq!(m, []);
}

fn leistung(note: u8, gewicht: u32) -> Leistung {
    Leistung {
        name: "Test".into(),
        note,
        punkte: None,
        gewicht,
    }
}

#[test]
fn rechnet_noten() {
    let s = &SCHLUESSEL;
    assert_eq!(note_aus_punkten(26.4, 30.0, s), 1, "genau 88 %");
    assert_eq!(note_aus_punkten(26.0, 30.0, s), 2);
    assert_eq!(note_aus_punkten(0.0, 0.0, s), 5);
    for maximum in [7.0, 24.0, 33.0, 40.0, 48.5] {
        for note in 1..=4 {
            let p = punkte_fuer(note, maximum, s);
            assert_eq!(note_aus_punkten(p, maximum, s), note, "{p} von {maximum}");
            assert!(note_aus_punkten(p - 0.5, maximum, s) > note);
        }
    }

    let mut f = Fachnoten::default();
    assert_eq!((f.schnitt(), f.zeugnis()), (None, None));
    assert_eq!(f.bedarf(3, 1), Bedarf::Note(3));

    f.leistungen = vec![leistung(2, 1), leistung(3, 1)];
    assert_eq!(f.zeugnis(), Some(3), "2,5 zählt vorsichtig als 3");
    assert_eq!(f.bedarf(1, 1), Bedarf::Einser(5));
    assert_eq!(f.bedarf(2, 1), Bedarf::Note(2));
    assert_eq!(
        f.bedarf(3, 1),
        Bedarf::Sicher,
        "auch mit einem Fünfer noch 3,33"
    );

    f.leistungen.push(Leistung {
        punkte: Some((40.0, 40.0)),
        ..leistung(5, 2)
    });
    assert_eq!(
        f.schnitt(),
        Some(1.75),
        "Punkte gehen vor der Note, Gewicht 2"
    );
    f.leistungen = vec![leistung(5, 3); 5];
    assert_eq!(f.bedarf(1, 1), Bedarf::Unmoeglich);
}

#[test]
fn schreibt_kalender() {
    let mut daten = Daten::default();
    daten.neue_aufgabe("Plakat, groß; bunt", "D", Some(tag("2027-01-31")), None);
    daten.neue_aufgabe("ohne Datum", "", None, None);
    let untis = Untis {
        pruefungen: vec![beispiel_termin("e1", "2027-01-20")],
        ..Untis::default()
    };
    let k = kalender(&daten.punkte(&untis), um("2027-01-01", "12:00"));
    assert_eq!(k.matches("BEGIN:VEVENT").count(), 2);
    assert!(k.contains("DTSTART:20270120T080000\r\nDTEND:20270120T085000\r\nSUMMARY:BIO Test\r\n"));
    assert!(k.contains("DTSTART;VALUE=DATE:20270131\r\nDTEND;VALUE=DATE:20270201\r\nSUMMARY:D: Plakat\\, groß\\; bunt\r\n"));
}

// ==================================================
// BEDIENUNG
// ==================================================

struct Fenster {
    ctx: egui::Context,
    app: App,
    groesse: egui::Vec2,
    zeit: f64,
    ausgabe: egui::FullOutput,
    texturen: HashMap<egui::TextureId, epaint::ColorImage>,
}

fn ordner(name: &str) -> PathBuf {
    let o = std::env::temp_dir().join(format!("teachertracker-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&o);
    std::fs::create_dir_all(&o).unwrap();
    o
}

impl Fenster {
    fn neu(name: &str, breite: f32, hoehe: f32) -> Self {
        let ordner = ordner(name);
        beispieldaten(&ordner);
        Self::oeffne(ordner, breite, hoehe)
    }

    fn oeffne(ordner: PathBuf, breite: f32, hoehe: f32) -> Self {
        let login = SavedLogin {
            server: "example.invalid".into(),
            school: "test".into(),
            user: "max.muster".into(),
            password: "x".into(),
        };
        let mut app = App::neu(ordner, (Some(login), None));
        app.init_done = true; // kein Netz im Test
        let ctx = egui::Context::default();
        crate::setup_style(&ctx);
        let mut f = Self {
            ctx,
            app,
            groesse: egui::vec2(breite, hoehe),
            zeit: 0.0,
            ausgabe: Default::default(),
            texturen: HashMap::new(),
        };
        f.ruhe();
        assert_eq!(f.ctx.style().visuals.panel_fill, crate::BG);
        f
    }

    fn bild(&mut self, events: Vec<Event>) {
        self.zeit += 0.1;
        let eingabe = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.groesse)),
            time: Some(self.zeit),
            focused: true,
            system_theme: Some(egui::Theme::Light), // darf unser Aussehen nicht ändern
            events,
            ..Default::default()
        };
        let app = &mut self.app;
        self.ausgabe = self.ctx.run(eingabe, |ctx| app.zeichne(ctx));
        for (id, delta) in &self.ausgabe.textures_delta.set {
            let neu = match &delta.image {
                epaint::ImageData::Color(c) => (**c).clone(),
                epaint::ImageData::Font(f) => epaint::ColorImage {
                    size: f.size,
                    pixels: f.srgba_pixels(None).collect(),
                },
            };
            match delta.pos {
                None => {
                    self.texturen.insert(*id, neu);
                }
                Some([x, y]) => {
                    let ziel = self.texturen.get_mut(id).unwrap();
                    for zeile in 0..neu.size[1] {
                        let start = (y + zeile) * ziel.size[0] + x;
                        ziel.pixels[start..start + neu.size[0]].copy_from_slice(
                            &neu.pixels[zeile * neu.size[0]..(zeile + 1) * neu.size[0]],
                        );
                    }
                }
            }
        }
    }

    fn ruhe(&mut self) {
        for _ in 0..6 {
            self.bild(vec![]);
        }
    }

    /// Alle sichtbaren Texte mit ihrer Position.
    fn texte(&self) -> Vec<(String, Rect)> {
        fn sammle(s: &epaint::Shape, clip: Rect, aus: &mut Vec<(String, Rect)>) {
            match s {
                epaint::Shape::Vec(v) => v.iter().for_each(|s| sammle(s, clip, aus)),
                epaint::Shape::Text(t) => {
                    let r = t.galley.rect.translate(t.pos.to_vec2()).intersect(clip);
                    if r.is_positive() {
                        aus.push((t.galley.text().to_string(), r));
                    }
                }
                _ => {}
            }
        }
        let mut aus = Vec::new();
        for s in &self.ausgabe.shapes {
            sammle(&s.shape, s.clip_rect, &mut aus);
        }
        aus
    }

    fn sieht(&self, text: &str) -> bool {
        self.texte().iter().any(|(t, _)| t.contains(text))
    }

    fn rechteck(&self, text: &str) -> Rect {
        let alle = self.texte();
        alle.iter()
            .rfind(|(t, _)| t == text)
            .or_else(|| alle.iter().rfind(|(t, _)| t.contains(text)))
            .unwrap_or_else(|| {
                panic!(
                    "„{text}“ ist nicht zu sehen: {:?}",
                    alle.iter().map(|t| &t.0).collect::<Vec<_>>()
                )
            })
            .1
    }

    fn reiter(&mut self, name: &str) {
        self.klick_auf(self.rechteck(name).center());
    }

    fn klick_auf(&mut self, pos: Pos2) {
        self.bild(vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.bild(vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
        self.bild(vec![Event::PointerGone]);
        self.ruhe();
    }

    fn klick(&mut self, text: &str) {
        self.scrolle_zu(text);
        self.klick_auf(self.rechteck(text).center());
    }

    /// Klickt auf den Haken links neben einem Titel.
    fn hake(&mut self, text: &str) {
        self.scrolle_zu(text);
        let r = self.rechteck(text);
        self.klick_auf(egui::pos2(r.left() - 22.0, r.center().y));
    }

    fn scrolle_zu(&mut self, text: &str) {
        for _ in 0..40 {
            // Am Handy verdeckt die Leiste unten den Rand.
            let unten = self.groesse.y - if self.groesse.x < 720.0 { 90.0 } else { 20.0 };
            if self
                .texte()
                .iter()
                .any(|(t, r)| t.contains(text) && r.center().y < unten)
            {
                return;
            }
            self.scrolle(-150.0);
        }
        panic!("„{text}“ auch nach dem Scrollen nicht zu sehen");
    }

    fn scrolle(&mut self, y: f32) {
        self.bild(vec![
            Event::PointerMoved(egui::pos2(self.groesse.x * 0.6, self.groesse.y * 0.5)),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, y),
                modifiers: Modifiers::NONE,
            },
        ]);
        self.ruhe();
        self.bild(vec![Event::PointerGone]);
    }

    fn tippe(&mut self, feld: &str, text: &str) {
        self.klick(feld);
        self.bild(vec![Event::Text(text.into())]);
        self.ruhe();
    }

    /// Wie `tippe`, aber der bisherige Inhalt wird vorher markiert.
    fn ersetze(&mut self, feld: &str, text: &str) {
        self.klick(feld);
        let alles = Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        };
        self.bild(vec![alles, Event::Text(text.into())]);
        self.ruhe();
    }

    fn foto(&mut self, name: &str) {
        let Some(ziel) = std::env::var_os("TT_BILDER") else {
            return;
        };
        self.ruhe();
        let (b, h) = (self.groesse.x as usize, self.groesse.y as usize);
        let mut puffer = vec![[0f32; 3]; b * h];
        for p in self.ctx.tessellate(self.ausgabe.shapes.clone(), 1.0) {
            let epaint::Primitive::Mesh(m) = &p.primitive else {
                continue;
            };
            let tex = &self.texturen[&m.texture_id];
            let clip = p
                .clip_rect
                .intersect(Rect::from_min_size(Pos2::ZERO, self.groesse));
            for d in m.indices.chunks(3) {
                dreieck(
                    &mut puffer,
                    b,
                    clip,
                    tex,
                    [0, 1, 2].map(|i| m.vertices[d[i] as usize]),
                );
            }
        }
        let bytes: Vec<u8> = puffer
            .iter()
            .flatten()
            .map(|w| w.round().clamp(0.0, 255.0) as u8)
            .collect();
        std::fs::create_dir_all(&ziel).unwrap();
        let pfad = PathBuf::from(ziel).join(format!("{name}.png"));
        image::save_buffer(pfad, &bytes, b as u32, h as u32, image::ColorType::Rgb8).unwrap();
    }
}

fn dreieck(
    puffer: &mut [[f32; 3]],
    breite: usize,
    clip: Rect,
    tex: &epaint::ColorImage,
    v: [epaint::Vertex; 3],
) {
    let [a, b, c] = v.map(|v| v.pos);
    let flaeche = (b - a).x * (c - a).y - (b - a).y * (c - a).x;
    if flaeche == 0.0 || !clip.is_positive() {
        return;
    }
    let r = Rect::from_points(&[a, b, c]).intersect(clip);
    for y in (r.top().floor().max(0.0) as usize)..(r.bottom().ceil().max(0.0) as usize) {
        for x in (r.left().floor().max(0.0) as usize)..(r.right().ceil().max(0.0) as usize) {
            let p = egui::pos2(x as f32 + 0.5, y as f32 + 0.5);
            if !clip.contains(p) {
                continue;
            }
            let kante =
                |m: Pos2, n: Pos2| ((n - m).x * (p - m).y - (n - m).y * (p - m).x) / flaeche;
            let w = [kante(b, c), kante(c, a), kante(a, b)];
            // Gemeinsame Kanten nur einem der beiden Dreiecke zurechnen.
            if w.iter().any(|w| *w < 0.0) || (w[0] == 0.0 && flaeche < 0.0) {
                continue;
            }
            let misch =
                |f: &dyn Fn(&epaint::Vertex) -> f32| (0..3).map(|i| w[i] * f(&v[i])).sum::<f32>();
            let tx = ((misch(&|v| v.uv.x) * tex.size[0] as f32) as usize).min(tex.size[0] - 1);
            let ty = ((misch(&|v| v.uv.y) * tex.size[1] as f32) as usize).min(tex.size[1] - 1);
            let t: Color32 = tex.pixels[ty * tex.size[0] + tx];
            let alpha = misch(&|v| v.color.a() as f32) * t.a() as f32 / 255.0;
            let ziel = &mut puffer[y * breite + x];
            for (k, z) in ziel.iter_mut().enumerate() {
                let farbe = misch(&|v| v.color[k] as f32) * t[k] as f32 / 255.0;
                *z = farbe + *z * (1.0 - alpha / 255.0);
            }
        }
    }
}

/// Erfundener, aber typischer Schulalltag rund um den heutigen Tag.
fn beispieldaten(ordner: &std::path::Path) {
    let heute = Local::now().date_naive();
    let schultag = |n: i64| {
        let d = heute + Tage::days(n);
        match d.format("%u").to_string().as_str() {
            "6" => d + Tage::days(2),
            "7" => d + Tage::days(1),
            _ => d,
        }
    };
    let faecher = ["AM", "D", "INF1", "INF1", "E1", "GEO_1", "PH", "BIO_1"];
    let zeiten = [
        (800, 850),
        (850, 940),
        (940, 1030),
        (1040, 1130),
        (1130, 1220),
        (1320, 1410),
    ];
    let mut plan = Vec::new();
    for t in 1..=26 {
        let d = heute + Tage::days(t);
        if d != schultag(t) {
            continue;
        }
        for (i, (von, bis)) in zeiten.iter().enumerate() {
            plan.push(stunde(
                d,
                *von,
                *bis,
                faecher[(i + t as usize) % faecher.len()],
                "",
            ));
        }
    }
    plan[0]["code"] = json!("cancelled");
    plan[1]["code"] = json!("cancelled");
    plan[3]["code"] = json!("irregular");
    plan[3]["ro"] = json!([{"id": 2, "name": "TS2", "orgid": 1, "orgname": "12"}]);
    // Statt der fünften Stunde am ersten Tag gibt es ein anderes Fach.
    let mut ersatz = plan[4].clone();
    plan[4]["code"] = json!("cancelled");
    ersatz["code"] = json!("irregular");
    ersatz["su"][0]["name"] = json!("RK");
    plan.insert(5, ersatz);
    plan[9]["te"] = json!([{"id": 2, "name": "BER", "orgid": 1, "orgname": "MUS"}]);
    // Der BIO-Test liegt in einer echten Stunde, damit die Marke im Plan erscheint.
    let bio = plan
        .iter()
        .find(|p| p["su"][0]["name"] == "BIO_1" && p.get("code").is_none())
        .unwrap()
        .clone();
    let pruefung = |art: &str,
                    name: &str,
                    fach: &str,
                    datum: i64,
                    von: i64,
                    bis: i64,
                    text: &str| {
        json!({"id": 0, "examType": art, "name": name, "subject": fach, "examDate": datum,
               "startTime": von, "endTime": bis, "text": text, "rooms": ["12"], "teachers": ["MUS"]})
    };
    let am = |n: i64| datum_int(schultag(n));
    let tests = json!({"data": {"exams": [
        pruefung("TE", "BIO_1 (Biologie)", "BIO_1", bio["date"].as_i64().unwrap(),
                 bio["startTime"].as_i64().unwrap(), bio["endTime"].as_i64().unwrap(), "MAK"),
        pruefung("SA", "D (Deutsch)", "D", am(10), 800, 940,
                 "Lektüre \"Haus, Hof + Garten\" + Epoche Naturalismus, Rhetorische Mittel"),
        pruefung("PLF", "INF1 (Informatik)", "INF1", am(16), 955, 1135, "PLF"),
        pruefung("TE", "1. Physik Test", "PH", datum_int(heute - Tage::days(20)), 800, 850, "Test"),
    ]}});
    let hue = json!({"data": {
        "homeworks": [
            {"id": 1, "lessonId": 1, "dueDate": datum_int(heute - Tage::days(2)), "text": "Beispiel 4.12 und 4.13 fertig rechnen", "completed": false},
            {"id": 2, "lessonId": 2, "dueDate": am(5), "text": "Opinion Essay über erneuerbare Energie, 250 Wörter, mit Einleitung, zwei Hauptteilen und Schluss", "completed": false},
        ],
        "lessons": [{"id": 1, "subject": "AM (Angewandte Mathematik)"}, {"id": 2, "subject": "E1 (Englisch)"}],
    }});
    let untis = Untis {
        stand: Some(Local::now().naive_local()),
        pruefungen: lies_pruefungen(&tests).unwrap(),
        hausuebungen: lies_hausuebungen(&hue).unwrap(),
        plan,
        stunden: lies_stunden(&json!([{"day": 2, "timeUnits": [
            {"name": "1", "startTime": 800, "endTime": 850}, {"name": "2", "startTime": 850, "endTime": 940},
            {"name": "3", "startTime": 940, "endTime": 1030}, {"name": "4", "startTime": 1040, "endTime": 1130},
            {"name": "5", "startTime": 1130, "endTime": 1220}, {"name": "6", "startTime": 1220, "endTime": 1310},
            {"name": "7", "startTime": 1320, "endTime": 1410}, {"name": "8", "startTime": 1410, "endTime": 1500},
            {"name": "9", "startTime": 1510, "endTime": 1600},
        ]}])),
        lehrer: lies_lehrer(&json!([
            {"id": 1, "name": "MUS", "foreName": "Max", "longName": "Mustermann"},
            {"id": 2, "name": "BER", "foreName": "Berta", "longName": "Beispiel"},
            {"id": 3, "name": "WIN", "foreName": "Wilma", "longName": "Winter"},
        ])),
        hinweise: Vec::new(),
    };
    schule::speichere(ordner, UNTIS, &untis).unwrap();
}

/// Einmal alles benutzen, was die App kann. Läuft am PC und in Handybreite.
fn rundgang(name: &str, breite: f32, hoehe: f32) {
    let mut f = Fenster::neu(name, breite, hoehe);
    let (plan, aufgaben) = if breite < 720.0 {
        ("Plan", "Aufgaben")
    } else {
        ("Stundenplan", "Tests & Aufgaben")
    };

    // Übersicht
    assert!(f.sieht("Nächste Prüfung") && f.sieht("Beginn erst"));
    f.foto(&format!("{name}-1-uebersicht"));
    f.reiter(plan);
    assert_eq!(f.app.tab, Tab::Mein);
    f.foto(&format!("{name}-2-stundenplan"));

    // Aufgabe anlegen: zuerst falsch, dann richtig
    f.reiter(aufgaben);
    assert_eq!(f.app.tab, Tab::Aufgaben);
    f.foto(&format!("{name}-3-aufgaben"));
    f.klick("Hinzufügen");
    assert!(f.sieht("Schreib zuerst"));
    f.tippe("Neue Aufgabe", "Plakat fertig machen");
    f.tippe("Bis, z. B.", "99.1.");
    f.klick("Hinzufügen");
    assert!(f.sieht("Das Datum verstehe ich nicht") && f.app.daten.eigene.is_empty());
    f.klick("Morgen");
    f.tippe("Um, z. B.", "25:00");
    f.klick("Hinzufügen");
    assert!(f.sieht("Die Uhrzeit verstehe ich nicht") && f.app.daten.eigene.is_empty());
    f.ersetze("25:00", "17:30");
    f.klick("Hinzufügen");
    assert_eq!(f.app.daten.eigene.len(), 1);
    assert_eq!(f.app.daten.eigene[0].uhrzeit, Some(17 * 60 + 30));
    assert!(f.sieht("um\u{a0}17:30"));
    assert_eq!(
        f.app.daten.eigene[0].datum,
        Some(Local::now().date_naive() + Tage::days(1))
    );

    let id = f.app.daten.eigene[0].id.clone();

    // Nachträglich ändern: Gültiges gilt sofort, Unsinn ändert nichts
    f.klick("Plakat fertig machen");
    f.ersetze("17:30", "7:15");
    assert_eq!(f.app.daten.eigene[0].uhrzeit, Some(7 * 60 + 15));
    f.ersetze("7:15", "99");
    assert!(f.sieht("Beispiel für eine Uhrzeit"));
    assert_eq!(f.app.daten.eigene[0].uhrzeit, Some(7 * 60 + 15));
    f.ersetze("99", "18:00");
    f.foto(&format!("{name}-3a-bearbeiten"));
    f.klick("um\u{a0}18:00"); // Kopfzeile, klappt wieder zu
    assert_eq!(f.app.daten.eigene[0].uhrzeit, Some(18 * 60));

    // Abhaken und rückgängig machen
    f.hake("Plakat fertig machen");
    assert_eq!(f.app.daten.zusatz[&id].erledigt, Some(true));
    f.foto(&format!("{name}-3b-rueckgaengig"));
    f.reiter("Rückgängig");
    assert!(f
        .app
        .daten
        .zusatz
        .get(&id)
        .is_none_or(|z| z.erledigt != Some(true)));

    // Nach einer weiteren Änderung verschwindet das Angebot, statt sie mitzunehmen
    f.hake("Plakat fertig machen");
    assert!(f.sieht("Rückgängig"));
    f.app.daten.neue_aufgabe("danach", "", None, None);
    f.ruhe();
    assert!(!f.sieht("Rückgängig"));
    f.app.daten.eigene.pop();

    // Erledigtes wieder öffnen
    f.klick("Erledigt und vorbei");
    f.hake("Plakat fertig machen");
    assert_eq!(f.app.daten.zusatz[&id].erledigt, Some(false));
    f.scrolle(5000.0);

    // Schularbeit aufklappen, Schritte aus dem Teststoff, einen abhaken, Notiz
    f.klick("D · Deutsch");
    f.klick("Aus dem Teststoff erstellen");
    let sa = f
        .app
        .untis
        .pruefungen
        .iter()
        .find(|t| t.fach == "D")
        .unwrap()
        .id
        .clone();
    let schritte = |f: &Fenster| f.app.daten.zusatz[&sa].schritte.clone();
    assert_eq!(schritte(&f).len(), 3);
    f.hake("Epoche Naturalismus");
    assert!(schritte(&f)[1].fertig, "{:?}", schritte(&f));
    f.tippe("Stoff, Seiten", "Buch S. 12");
    assert_eq!(f.app.daten.zusatz[&sa].notiz, "Buch S. 12");
    f.foto(&format!("{name}-4-details"));
    // Note zur Schularbeit
    f.klick("Note eintragen");
    assert_eq!(f.app.tab, Tab::Noten);
    f.klick("Eintragen");
    assert!(f.sieht("Tippe auf deine Note"));
    f.foto(&format!("{name}-4b-note-eintragen"));
    f.klick("Punkte");
    f.tippe("34", "30");
    f.tippe("40", "40");
    f.klick("Eintragen");
    let d = &f.app.daten.noten["D"];
    assert_eq!(
        (d.leistungen[0].punkte, d.leistungen[0].gewicht, d.zeugnis()),
        (Some((30.0, 40.0)), 2, Some(2))
    );
    f.scrolle(5000.0);
    assert!(f.sieht("Mindestens ein"));
    f.foto(&format!("{name}-5-noten"));
    f.scrolle(-5000.0);
    f.foto(&format!("{name}-5b-noten-unten"));

    // Restliche Seiten
    f.reiter(if breite < 720.0 {
        "Lehrer"
    } else {
        "Lehrer finden"
    });
    f.tippe("Name oder Kürzel", "wi");
    assert!(f.sieht("Wilma Winter") && !f.sieht("Max Mustermann"));
    f.foto(&format!("{name}-6-lehrer"));
    f.reiter(if breite < 720.0 {
        "⚙"
    } else {
        "Einstellungen"
    });
    f.foto(&format!("{name}-7-einstellungen"));
    f.scrolle(5000.0);
    f.scrolle(-5000.0);
    f.foto(&format!("{name}-7b-einstellungen-unten"));

    // Alles gespeichert und nach einem Neustart wieder da
    f.app.sichern(&f.ctx.clone(), true);
    let ordner = f.app.ordner.clone();
    let neu = Fenster::oeffne(ordner.clone(), breite, hoehe);
    assert_eq!(neu.app.daten, f.app.daten);
    assert!(std::fs::read_to_string(ordner.join(KALENDER))
        .unwrap()
        .contains("Plakat fertig machen"));
    std::fs::remove_dir_all(ordner).unwrap();
}

#[test]
fn rundgang_am_pc() {
    rundgang("pc", 1180.0, 820.0);
}

#[test]
fn rundgang_in_handybreite() {
    rundgang("handy", 400.0, 820.0);
}

#[test]
fn handyplan_antippen_und_wischen() {
    let mut f = Fenster::neu("raster", 400.0, 820.0);
    f.reiter("Plan");
    assert!(f.sieht("KW ") && f.sieht("9."));
    f.reiter("RK");
    assert!(
        f.sieht("statt ") && f.sieht("Klassen: 4A"),
        "Details nach dem Antippen"
    );
    f.foto("handy-2b-details");
    f.reiter("RK");
    assert!(!f.sieht("Klassen: 4A"));

    let woche = f.app.own.week;
    let mut wisch = |von: Pos2, bis: Pos2| {
        let knopf = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        f.bild(vec![Event::PointerMoved(von), knopf(von, true)]);
        f.bild(vec![Event::PointerMoved(von + (bis - von) * 0.5)]);
        f.bild(vec![Event::PointerMoved(bis)]);
        f.bild(vec![knopf(bis, false), Event::PointerGone]);
        f.bild(vec![]);
        f.app.own.week
    };
    assert_eq!(
        wisch(egui::pos2(200.0, 300.0), egui::pos2(190.0, 500.0)),
        woche,
        "Scrollen wechselt nicht"
    );
    assert_eq!(
        wisch(egui::pos2(300.0, 400.0), egui::pos2(100.0, 410.0)),
        woche + Tage::days(7)
    );
    std::fs::remove_dir_all(&f.app.ordner).unwrap();
}

#[test]
fn umlautleiste_schreibt_ins_feld() {
    let mut f = Fenster::neu("umlaute", 400.0, 820.0);
    f.reiter("Aufgaben");
    f.tippe("Neue Aufgabe", "R");
    let leiste = Rect::from_min_size(egui::pos2(0.0, 400.0), egui::vec2(400.0, 46.0));
    f.app.umlaute.flaeche = Some(leiste);
    let finger = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let ue = egui::pos2(140.0, 420.0);
    for druck in [true, false] {
        let mut events = vec![finger(ue, druck)];
        f.app.umlaute.tippen(&mut events);
        f.bild(events);
    }
    f.bild(vec![Event::Text("ben".into())]);
    f.ruhe();
    assert!(f.sieht("Rüben"), "Feld behält den Fokus");

    // Loslassen nach dem Scrollen gehört nicht der Leiste.
    f.app.umlaute.flaeche = Some(leiste);
    let mut events = vec![finger(ue, false)];
    f.app.umlaute.tippen(&mut events);
    assert_eq!(events.len(), 1);
    std::fs::remove_dir_all(&f.app.ordner).unwrap();
}

#[test]
fn erster_start_und_stoerungen() {
    // Kaputte Daten werden beiseitegelegt, nicht überschrieben.
    let o = ordner("kaputt");
    std::fs::write(o.join(DATEN), "{ kaputt").unwrap();
    let mut app = App::neu(o.clone(), (None, None));
    assert_eq!(
        app.tab,
        Tab::Einstellungen,
        "ohne Login geht es bei der Anmeldung los"
    );
    assert!(app.speicher_fehler.is_some());
    assert_eq!(
        std::fs::read_to_string(o.join("daten.json.kaputt")).unwrap(),
        "{ kaputt"
    );
    app.daten.neue_aufgabe("x", "", None, None);
    app.sichern(&egui::Context::default(), true);
    assert_eq!(schule::lade::<Daten>(&o, DATEN).unwrap(), app.daten);

    // Ohne Netz bleibt der letzte Stand sichtbar.
    let mut f = Fenster::neu("offline", 1000.0, 700.0);
    f.app
        .abgleich_fertig(Err("Verbindungsfehler: kein Netz".into()));
    f.ruhe();
    assert!(f.sieht("Du siehst den letzten Stand") && f.sieht("Nächste Prüfung"));
    f.foto("stoerung");
    f.app.own.error = Some("kein Netz".into());
    f.reiter("Stundenplan");
    assert!(f.sieht("zuletzt gespeicherten Plan") && f.sieht("Montag"));

    // Ganz leer
    let leer = ordner("leer");
    let mut f = Fenster::oeffne(leer.clone(), 1000.0, 700.0);
    for (tab, bild) in [
        (Tab::Heute, "leer-uebersicht"),
        (Tab::Aufgaben, "leer-aufgaben"),
        (Tab::Noten, "leer-noten"),
    ] {
        f.app.tab = tab;
        f.ruhe();
        assert!(!f.sieht("Kein Unterricht"), "ohne Daten nichts behaupten");
        f.foto(bild);
    }
    for o in [o, leer, f.app.ordner.clone()] {
        let _ = std::fs::remove_dir_all(o);
    }
}

/// Prüft die echte Schnittstelle: `cargo test -- --ignored`. Ändert nichts an deinen Daten.
#[test]
#[ignore = "braucht gespeicherten Login und Internet"]
fn live_wochenplan_und_lehrersuche() {
    let o = ordner("live");
    let mut f = Fenster::oeffne(o.clone(), 1180.0, 820.0);
    f.app = App::neu(o.clone(), crate::load_saved_login());
    f.app.init_done = true;
    let ctx = f.ctx.clone();
    let warte = |f: &mut Fenster, fertig: &dyn Fn(&App) -> bool| {
        for _ in 0..600 {
            f.bild(vec![]);
            if fertig(&f.app) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        panic!("keine Antwort nach 60 Sekunden");
    };
    f.app.start_abgleich(&ctx);
    warte(&mut f, &|a| a.sync_rx.is_none());
    assert_eq!(f.app.sync_fehler, None);

    let jetzt = Local::now().naive_local();
    let Some(schultag) = naechster_schultag(&f.app.untis.plan, jetzt) else {
        return;
    };
    f.app.own.week = crate::montag(schultag.datum);
    f.app.start_own(&ctx);
    warte(&mut f, &|a| !a.own.loading);
    assert_eq!(f.app.own.error, None);
    f.app.tab = Tab::Mein;
    f.foto("live-plan");

    // Sucht den Lehrer der ersten Stunde an diesem Tag.
    let kuerzel = f
        .app
        .untis
        .plan
        .iter()
        .find(|p| p["date"] == datum_int(schultag.datum))
        .and_then(|p| p["te"][0]["name"].as_str())
        .unwrap()
        .to_string();
    f.app.tab = Tab::Lehrer;
    f.ruhe();
    f.app.from = schultag.datum.format("%d.%m.").to_string();
    f.tippe("Name oder Kürzel", &kuerzel);
    f.klick("Suchen");
    warte(&mut f, &|a| !a.loading);
    assert_eq!(
        (&f.app.error, f.app.status_error),
        (&None, false),
        "{}",
        f.app.status
    );
    assert!(f
        .app
        .report
        .as_ref()
        .unwrap()
        .days
        .iter()
        .any(crate::hat_unterricht));
    f.foto("live-lehrer");
    std::fs::remove_dir_all(o).unwrap();
}
