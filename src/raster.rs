// Wochenplan fürs Handy, aufgebaut wie in der App Untis Mobile: links die
// Schulstunden, daneben ein schmaler Tag neben dem anderen.

use std::sync::Arc;

use chrono::{Datelike, Local, NaiveDate, Timelike};
use eframe::egui::{
    self, epaint::Shadow, text::LayoutJob, text::TextWrapping, Align2, Color32, FontId, Galley,
    Painter, Rect, RichText, Rounding, Sense, Stroke, TextFormat, Ui,
};

use crate::schule::{fach_kurz, Schulstunde, Termin};
use crate::{
    hat_unterricht, is_weekend, pruefung_in, stunden_details, subject_color, zeit, DayPlan, Lesson,
    PlanItem, AMBER, BORDER, CARD, GREEN, MUTED, PANEL, RED, SOFT, TAG_ENDE, TAG_START, TEXT,
};

const KOPF: f32 = 48.0;
const ZEITSPALTE: f32 = 42.0;
const UNTIS_ORANGE: Color32 = Color32::from_rgb(255, 80, 24);

/// Doppelstunden werden wie in Untis ein Block, auch über die kleine Pause hinweg.
pub fn bloecke(tag: &DayPlan) -> Vec<Lesson> {
    let mut aus: Vec<Lesson> = Vec::new();
    for item in &tag.items {
        let PlanItem::Lesson(l) = item else { continue };
        match aus.last_mut() {
            Some(v)
                if l.start - v.ende <= 10
                    && v.fach == l.fach
                    && v.lehrer == l.lehrer
                    && v.raum == l.raum
                    && v.klassen == l.klassen
                    && v.hinweis == l.hinweis
                    && v.entfaellt == l.entfaellt =>
            {
                v.ende = l.ende
            }
            _ => aus.push(l.clone()),
        }
    }
    aus
}

fn monat_kurz(d: NaiveDate) -> &'static str {
    [
        "Jän", "Feb", "Mär", "Apr", "Mai", "Jun", "Jul", "Aug", "Sep", "Okt", "Nov", "Dez",
    ][d.month0() as usize]
}

/// Eine Zeile, die zu lange Texte mit … abschneidet.
fn zeile(
    p: &Painter,
    text: &str,
    groesse: f32,
    farbe: Color32,
    breite: f32,
    strich: bool,
) -> Arc<Galley> {
    let mut job = LayoutJob::default();
    let strich = if strich {
        Stroke::new(1.0_f32, farbe)
    } else {
        Stroke::NONE
    };
    job.append(
        text,
        0.0,
        TextFormat {
            font_id: FontId::proportional(groesse),
            color: farbe,
            strikethrough: strich,
            ..Default::default()
        },
    );
    job.wrap = TextWrapping::truncate_at_width(breite);
    p.layout_job(job)
}

/// Ohne Raster von der Schule zählen die Zeiten, zu denen in dieser Woche Unterricht ist.
fn aus_unterricht(stunden: &[&Lesson]) -> Vec<Schulstunde> {
    let mut zeiten: Vec<_> = stunden.iter().map(|l| (l.start, l.ende)).collect();
    zeiten.sort();
    let mut aus: Vec<Schulstunde> = Vec::new();
    for (von, bis) in zeiten {
        if aus.last().is_none_or(|v| von >= v.bis) {
            let name = (aus.len() + 1).to_string();
            aus.push(Schulstunde { name, von, bis });
        }
    }
    aus
}

pub fn woche(
    ui: &mut Ui,
    tage: &[DayPlan],
    zeige_lehrer: bool,
    pruefungen: &[Termin],
    raster: &[Schulstunde],
) {
    let spalten: Vec<&DayPlan> = tage
        .iter()
        .filter(|d| !is_weekend(d.datum) || hat_unterricht(d))
        .collect();
    let Some(erster) = spalten.first() else {
        ui.label(RichText::new("In diesem Zeitraum ist kein Unterricht.").color(MUTED));
        return;
    };

    let unterricht: Vec<&Lesson> = spalten
        .iter()
        .flat_map(|t| &t.items)
        .filter_map(|i| match i {
            PlanItem::Lesson(l) => Some(l),
            _ => None,
        })
        .collect();
    let raster = if raster.is_empty() {
        aus_unterricht(&unterricht)
    } else {
        raster.to_vec()
    };
    // Unterricht außerhalb des Rasters muss trotzdem Platz haben.
    let zeiten = raster.iter().map(|s| (s.von, s.bis));
    let zeiten = zeiten.chain(unterricht.iter().map(|l| (l.start, l.ende)));
    let (beginn, ende) = zeiten
        .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
        .unwrap_or((TAG_START, TAG_ENDE));
    // Möglichst der ganze Tag auf einmal, aber drei Zeilen je Stunde müssen lesbar bleiben.
    let platz = ui.ctx().screen_rect().height() - 290.0;
    let pro_minute = (platz / (ende - beginn) as f32).clamp(1.1, 1.5);
    let hoehe = (ende - beginn) as f32 * pro_minute;
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), KOPF + hoehe + 8.0),
        Sense::hover(),
    );
    let p = ui.painter_at(rect);
    let links = rect.left() + ZEITSPALTE;
    let breite = (rect.right() - links) / spalten.len() as f32;
    let y = |minute: i64| rect.top() + KOPF + 4.0 + (minute - beginn) as f32 * pro_minute;
    let jetzt = Local::now().naive_local();

    // Kopf: Woche und Monat, daneben Wochentag und Tag
    let kopf = |x: f32, oben: &str, unten: &str, farbe: Color32, groesse: f32| {
        for (dy, text, g) in [(4.0, oben, 12.5), (20.0, unten, groesse)] {
            p.text(
                egui::pos2(x, rect.top() + dy),
                Align2::CENTER_TOP,
                text,
                FontId::proportional(g),
                farbe,
            );
        }
    };
    kopf(
        rect.left() + ZEITSPALTE / 2.0 - 2.0,
        &format!("KW {}", erster.datum.iso_week().week()),
        monat_kurz(erster.datum),
        SOFT,
        15.0,
    );
    for (i, tag) in spalten.iter().enumerate() {
        let buchstabe = &crate::weekday_de(tag.datum)[..1];
        let farbe = if tag.datum == jetzt.date() {
            UNTIS_ORANGE
        } else {
            SOFT
        };
        let mitte = links + (i as f32 + 0.5) * breite;
        kopf(mitte, buchstabe, &tag.datum.day().to_string(), farbe, 19.0);
    }

    // Raster der Schulstunden
    for Schulstunde { name, von, bis } in &raster {
        for m in [von, bis] {
            p.line_segment(
                [egui::pos2(links, y(*m)), egui::pos2(rect.right(), y(*m))],
                Stroke::new(1.0_f32, BORDER),
            );
        }
        let x = rect.left() + ZEITSPALTE / 2.0 - 2.0;
        for (ypos, anker, text, groesse, farbe) in [
            (y(*von) + 2.0, Align2::CENTER_TOP, zeit(*von), 11.0, MUTED),
            (
                (y(*von) + y(*bis)) / 2.0,
                Align2::CENTER_CENTER,
                format!("{name}."),
                14.5,
                SOFT,
            ),
            (
                y(*bis) - 2.0,
                Align2::CENTER_BOTTOM,
                zeit(*bis),
                11.0,
                MUTED,
            ),
        ] {
            p.text(
                egui::pos2(x, ypos),
                anker,
                text,
                FontId::proportional(groesse),
                farbe,
            );
        }
    }

    for (i, tag) in spalten.iter().enumerate() {
        let x = links + i as f32 * breite;
        let bloecke = bloecke(tag);
        if bloecke.is_empty() {
            p.text(
                egui::pos2(x + breite / 2.0, y(beginn) + 14.0),
                Align2::CENTER_TOP,
                "frei",
                FontId::proportional(13.0),
                MUTED,
            );
        }
        for l in &bloecke {
            let karte = Rect::from_min_max(
                egui::pos2(x + 1.5, y(l.start) + 1.0),
                egui::pos2(x + breite - 1.5, y(l.ende) - 1.0),
            );
            karte_zeichnen(ui, &p, karte, l, tag.datum, zeige_lehrer, pruefungen);
        }
    }

    // Rote Linie für die aktuelle Uhrzeit, am heutigen Tag dicker
    let minute = (jetzt.hour() * 60 + jetzt.minute()) as i64;
    if let Some(i) = spalten.iter().position(|d| d.datum == jetzt.date()) {
        if (beginn..=ende).contains(&minute) {
            let x = links + i as f32 * breite;
            for (von, bis, dicke) in [(links, rect.right(), 1.0_f32), (x, x + breite, 3.0)] {
                p.line_segment(
                    [egui::pos2(von, y(minute)), egui::pos2(bis, y(minute))],
                    Stroke::new(dicke, UNTIS_ORANGE),
                );
            }
        }
    }
}

fn karte_zeichnen(
    ui: &mut Ui,
    p: &Painter,
    karte: Rect,
    l: &Lesson,
    datum: NaiveDate,
    zeige_lehrer: bool,
    pruefungen: &[Termin],
) {
    let pruefung = pruefung_in(pruefungen, datum, l);
    let rund = Rounding::same(4.0);
    let schatten = Shadow {
        offset: egui::vec2(0.0, 1.0),
        blur: 4.0,
        spread: 0.0,
        color: Color32::from_black_alpha(36),
    };
    p.add(schatten.as_shape(karte, rund));
    p.rect_filled(karte, rund, CARD);
    let toenung = if l.entfaellt {
        Some(RED)
    } else if pruefung.is_some() {
        Some(AMBER)
    } else if !l.hinweis.is_empty() {
        Some(GREEN)
    } else {
        None
    };
    if let Some(f) = toenung {
        p.rect_filled(karte, rund, f.gamma_multiply(0.18));
    }
    p.rect_filled(
        Rect::from_min_size(
            karte.min + egui::vec2(3.0, 4.0),
            egui::vec2(3.0, karte.height() - 8.0),
        ),
        1.5,
        subject_color(&l.fach),
    );

    // Reihenfolge wie in Untis: im eigenen Plan zuerst das Fach, beim Lehrer die Klasse.
    let fach: Vec<String> = l.fach.iter().map(|f| fach_kurz(f)).collect();
    let (fach, raum) = (fach.join(", "), l.raum.join(", "));
    let geaendert = |was: &str| l.hinweis.iter().any(|h| h.starts_with(was));
    let zeilen = if zeige_lehrer {
        [
            (fach.clone(), geaendert("statt")),
            (raum, geaendert("Raum")),
            (l.lehrer.join(", "), geaendert("Vertretung")),
        ]
    } else {
        [
            (l.klassen.join(", "), false),
            (raum, geaendert("Raum")),
            (fach.clone(), geaendert("statt")),
        ]
    };
    let innen = p.with_clip_rect(karte.intersect(p.clip_rect()));
    let x = karte.left() + 9.0;
    let mut y = karte.top() + 3.0;
    for (i, (text, neu)) in zeilen.iter().filter(|z| !z.0.is_empty()).enumerate() {
        let farbe = match (neu, l.entfaellt) {
            (true, false) => Color32::WHITE,
            (_, true) => SOFT,
            _ => TEXT,
        };
        let groesse = if i == 0 { 14.0 } else { 12.5 };
        let g = zeile(
            &innen,
            text,
            groesse,
            farbe,
            karte.right() - x - 2.0,
            l.entfaellt,
        );
        let pos = egui::pos2(x, y);
        if *neu && !l.entfaellt {
            let feld = Rect::from_min_size(pos, g.size()).expand2(egui::vec2(2.5, 0.0));
            innen.rect_filled(feld, 3.0, Color32::from_rgb(0, 138, 80));
        }
        y += g.size().y + 1.0;
        if i == 0 {
            // Ersatz für die fehlende fette Schrift
            innen.galley(pos + egui::vec2(0.4, 0.0), g.clone(), farbe);
        }
        innen.galley(pos, g, farbe);
    }

    let id = ui.id().with(("stunde", datum, l.start));
    let klick = ui.interact(karte, id, Sense::click());
    klick.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            true,
            format!("{fach} {}", zeit(l.start)),
        )
    });
    let popup = id.with("details");
    if klick.clicked() {
        ui.memory_mut(|m| m.toggle_popup(popup));
    }
    if ui.memory(|m| m.is_popup_open(popup)) {
        p.rect_stroke(karte, rund, Stroke::new(1.5_f32, SOFT));
    }
    ui.scope(|ui| {
        ui.visuals_mut().window_fill = PANEL;
        egui::popup_below_widget(
            ui,
            popup,
            &klick,
            egui::PopupCloseBehavior::CloseOnClick,
            |ui| {
                ui.set_min_width(210.0);
                stunden_details(ui, l, pruefung);
            },
        );
    });
}

/// Wischen wie in Untis: -1 = vorige Woche, 1 = nächste Woche.
pub fn gewischt(ui: &Ui, flaeche: Rect) -> i64 {
    let id = ui.id().with("wischen");
    let (unten, start, jetzt) = ui.input(|i| {
        (
            i.pointer.primary_down(),
            i.pointer.press_origin(),
            i.pointer.latest_pos(),
        )
    });
    if let (true, Some(a), Some(b)) = (unten, start, jetzt) {
        if flaeche.contains(a) {
            ui.data_mut(|d| d.insert_temp(id, b - a));
        }
        return 0;
    }
    let Some(weg) = ui.data_mut(|d| d.remove_temp::<egui::Vec2>(id)) else {
        return 0;
    };
    match weg.x {
        x if x.abs() < 70.0 || x.abs() < 2.0 * weg.y.abs() => 0,
        x if x < 0.0 => 1,
        _ => -1,
    }
}
