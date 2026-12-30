// Oberfläche: Navigation, Übersicht, Tests & Aufgaben, Noten, Einstellungen.

use std::time::{Duration, Instant};

use chrono::{Datelike, Duration as Tage, Local, NaiveDate, Timelike};
use eframe::egui::{
    self, Align, Align2, Color32, CursorIcon, FontId, Frame, Layout, Margin, Rect, Response,
    RichText, Rounding, Sense, Stroke, Ui, WidgetInfo, WidgetType,
};

use crate::schule::{
    self, datum_kurz, in_tagen, Art, Bedarf, EigeneAufgabe, Fachnoten, Leistung, Punkt, Schritt,
    Wechsel,
};
use crate::{
    chip, field, montag, raender, schmal, subject_color, weekday_de, zeit, App, Tab, ACCENT, AMBER,
    BG, BORDER, CARD, CARD2, GREEN, MUTED, PANEL, PRUEFUNG, RED, SOFT, TEXT,
};

#[derive(Clone, Copy, PartialEq)]
enum Filter {
    Alle,
    Pruefungen,
    Hausuebungen,
    Eigene,
}

pub struct Rueckgaengig {
    text: String,
    vorher: crate::Daten,
    nachher: Option<crate::Daten>,
    seit: Instant,
}

/// Eingabefelder der aufgeklappten eigenen Aufgabe.
struct Bearbeiten {
    stand: EigeneAufgabe,
    text: String,
    datum: String,
    zeit: String,
}

impl Bearbeiten {
    fn neu(e: &EigeneAufgabe) -> Self {
        let datum = e.datum.map(|d| d.format("%d.%m.%Y").to_string());
        Self {
            text: e.text.clone(),
            datum: datum.unwrap_or_default(),
            zeit: e.uhrzeit.map(zeit).unwrap_or_default(),
            stand: e.clone(),
        }
    }
}

/// Eingaben, die noch nicht gespeichert sind.
pub struct Formular {
    neu_text: String,
    neu_fach: String,
    neu_datum: String,
    neu_zeit: String,
    neu_fehler: String,
    filter: Filter,
    pub offen: Option<String>,
    schritt: String,
    bearbeiten: Option<Bearbeiten>,

    fach: Option<String>,
    name: String,
    mit_punkten: bool,
    note: u8,
    punkte: String,
    maximum: String,
    gewicht: u32,
    noten_fehler: String,
    naechstes_gewicht: Option<u32>, // None = nach Art der nächsten Prüfung
    naechstes_maximum: String,

    hinweis: Option<(String, Instant)>,
}

impl Default for Formular {
    fn default() -> Self {
        Self {
            neu_text: String::new(),
            neu_fach: String::new(),
            neu_datum: String::new(),
            neu_zeit: String::new(),
            neu_fehler: String::new(),
            filter: Filter::Alle,
            offen: None,
            schritt: String::new(),
            bearbeiten: None,
            fach: None,
            name: String::new(),
            mit_punkten: false,
            note: 0,
            punkte: String::new(),
            maximum: String::new(),
            gewicht: 1,
            noten_fehler: String::new(),
            naechstes_gewicht: None,
            naechstes_maximum: String::new(),
            hinweis: None,
        }
    }
}

// ==================================================
// BAUSTEINE
// ==================================================

pub fn karte<R>(ui: &mut Ui, inhalt: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::none()
        .fill(CARD)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .rounding(14.0)
        .inner_margin(Margin::same(16.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            inhalt(ui)
        })
        .inner
}

pub fn titel(ui: &mut Ui, text: &str, unter: &str) {
    if !schmal(ui.ctx()) || !unter.is_empty() {
        ui.label(RichText::new(text).size(26.0).strong());
    }
    if !unter.is_empty() {
        ui.label(RichText::new(unter).size(14.0).color(MUTED));
    }
    ui.add_space(10.0);
}

fn abschnitt(ui: &mut Ui, text: &str) {
    ui.add_space(14.0);
    ui.label(RichText::new(text).size(17.0).strong());
    ui.add_space(2.0);
}

pub fn leer(ui: &mut Ui, text: &str, tipp: &str) {
    karte(ui, |ui| {
        ui.vertical_centered(|ui| {
            ui.add_space(14.0);
            ui.label(RichText::new(text).size(18.0).strong());
            ui.label(RichText::new(tipp).color(MUTED));
            ui.add_space(14.0);
        });
    });
}

pub fn hauptknopf(ui: &mut Ui, text: &str, aktiv: bool) -> bool {
    let knopf = egui::Button::new(
        RichText::new(text)
            .size(15.0)
            .strong()
            .color(Color32::WHITE),
    )
    .fill(HAUPT)
    .rounding(10.0)
    // fluchtet mit den Feldern daneben
    .min_size(egui::vec2(124.0, ui.spacing().interact_size.y + 2.0));
    ui.add_enabled(aktiv, knopf).clicked()
}

/// ACCENT ist als Schriftfarbe gedacht; weiße Schrift braucht einen dunkleren Grund.
pub const HAUPT: Color32 = Color32::from_rgb(62, 92, 212);

/// Umschalter in Pillenform, z. B. Filter oder Gewichtung.
pub fn auswahl(ui: &mut Ui, text: &str, aktiv: bool) -> bool {
    let knopf = egui::Button::new(RichText::new(text).size(14.0).color(if aktiv {
        Color32::WHITE
    } else {
        SOFT
    }))
    .fill(if aktiv { HAUPT } else { CARD2 })
    .stroke(Stroke::new(1.0_f32, if aktiv { HAUPT } else { BORDER }))
    .rounding(16.0);
    let r = ui.add(knopf);
    r.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, aktiv, text));
    r.clicked()
}

fn art_marke(ui: &mut Ui, art: Art) {
    if art.ist_pruefung() {
        chip(ui, art.name(), Color32::WHITE, PRUEFUNG);
    } else {
        chip(ui, art.name(), SOFT, CARD2);
    }
}

/// Runder Haken zum Abhaken.
fn haken(ui: &mut Ui, an: bool, name: &str) -> bool {
    let (rect, r) = ui.allocate_exact_size(egui::vec2(30.0, 30.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, an, name));
    let m = rect.center();
    let p = ui.painter();
    if an {
        p.circle_filled(m, 10.5, GREEN);
        let strich = Stroke::new(2.2_f32, BG);
        p.line_segment(
            [m + egui::vec2(-4.5, 0.5), m + egui::vec2(-1.2, 4.0)],
            strich,
        );
        p.line_segment(
            [m + egui::vec2(-1.2, 4.0), m + egui::vec2(5.0, -3.8)],
            strich,
        );
    } else {
        let farbe = if r.hovered() || r.has_focus() {
            GREEN
        } else {
            MUTED
        };
        p.circle_stroke(m, 10.5, Stroke::new(1.8_f32, farbe));
    }
    r.on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(if an { "Wieder öffnen" } else { "Abhaken" })
        .clicked()
}

/// In beiden Designs gleich hell, damit die dunkle Ziffer darauf lesbar bleibt.
fn noten_farbe(note: u8) -> Color32 {
    match note {
        1 => Color32::from_rgb(88, 212, 138),
        2 => Color32::from_rgb(168, 208, 98),
        3 => Color32::from_rgb(245, 190, 88),
        4 => Color32::from_rgb(236, 132, 72),
        _ => Color32::from_rgb(244, 108, 108),
    }
}

fn noten_kreis(ui: &Ui, mitte: egui::Pos2, radius: f32, note: Option<u8>) {
    let (text, grund, schrift) = match note {
        Some(n) => (n.to_string(), noten_farbe(n), Color32::from_rgb(18, 20, 26)),
        None => ("–".to_string(), CARD2, MUTED),
    };
    ui.painter().circle_filled(mitte, radius, grund);
    ui.painter().text(
        mitte,
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(radius * 1.2),
        schrift,
    );
}

fn notenzeichen(ui: &mut Ui, note: Option<u8>, radius: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(radius * 2.0), Sense::hover());
    noten_kreis(ui, rect.center(), radius, note);
}

fn fach_farbe(fach: &str) -> Color32 {
    subject_color(&[fach.to_string()])
}

fn frist_farbe(datum: Option<NaiveDate>, heute: NaiveDate) -> Color32 {
    match datum.map(|d| (d - heute).num_days()) {
        Some(n) if n <= 1 => RED,
        Some(n) if n <= 7 => AMBER,
        _ => SOFT,
    }
}

fn monat(d: NaiveDate) -> &'static str {
    [
        "Jänner",
        "Februar",
        "März",
        "April",
        "Mai",
        "Juni",
        "Juli",
        "August",
        "September",
        "Oktober",
        "November",
        "Dezember",
    ][d.month0() as usize]
}

fn datum_lang(d: NaiveDate) -> String {
    format!("{}, {}. {}", weekday_de(d), d.day(), monat(d))
}

fn zahl(text: &str) -> Option<f64> {
    text.trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|z| z.is_finite() && *z >= 0.0)
}

fn zahl_text(z: f64) -> String {
    if z.fract() == 0.0 {
        format!("{z:.0}")
    } else {
        format!("{z:.1}").replace('.', ",")
    }
}

fn komma(z: f64) -> String {
    format!("{z:.2}").replace('.', ",")
}

fn notenwort(n: u8) -> &'static str {
    ["", "Einser", "Zweier", "Dreier", "Vierer", "Fünfer"][n as usize]
}

/// Macht eine schon gezeichnete Fläche klickbar.
fn klickbar(ui: &Ui, rect: Rect, id: egui::Id, name: &str) -> Response {
    let r = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, name));
    r
}

struct Zeilenklick {
    haken: bool,
    zeile: bool,
}

/// Eine Aufgabe als Zeile: Haken, Titel, Eckdaten, Frist.
fn punkt_zeile(ui: &mut Ui, p: &Punkt, heute: NaiveDate) -> Zeilenklick {
    let vorbei = p.datum.is_some_and(|d| d < heute);
    let abgehakt = !p.offen(heute);
    let mut klick = Zeilenklick {
        haken: false,
        zeile: false,
    };
    let zeile = ui
        .horizontal_top(|ui| {
            klick.haken = haken(ui, abgehakt, &p.titel);
            let frist = p.datum.map(|d| in_tagen(d, heute)).unwrap_or_default();
            let farbe = if abgehakt {
                MUTED
            } else {
                frist_farbe(p.datum, heute)
            };
            let frist = ui
                .painter()
                .layout_no_wrap(frist, FontId::proportional(14.0), farbe);
            let breite = ui.available_width() - frist.size().x - 14.0;
            let rest = ui.available_rect_before_wrap();
            let text = ui
                .allocate_ui_with_layout(
                    egui::vec2(breite, 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_width(breite);
                        ui.spacing_mut().item_spacing.y = 4.0;
                        ui.add_space(4.0);
                        let titel = if p.art == Art::Eigene || p.art == Art::Hausuebung {
                            p.titel.clone()
                        } else if p.titel == p.fach {
                            p.fach.clone()
                        } else {
                            format!("{} · {}", p.fach, p.titel)
                        };
                        ui.label(RichText::new(titel).size(16.0).color(if abgehakt {
                            MUTED
                        } else {
                            TEXT
                        }));
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.spacing_mut().interact_size.y = 22.0; // hier ist nichts zum Tippen
                            art_marke(ui, p.art);
                            let mut teile = Vec::new();
                            if !p.art.ist_pruefung() && !p.fach.is_empty() {
                                teile.push(p.fach.clone());
                            }
                            if let Some(d) = p.datum {
                                teile.push(datum_kurz(d));
                            }
                            if let Some(v) = p.von {
                                let vor = if p.art == Art::Eigene { "um\u{a0}" } else { "" };
                                teile.push(format!("{vor}{}", zeit(v)));
                            }
                            if p.schritte.1 > 0 {
                                teile.push(format!(
                                    "{}\u{a0}von\u{a0}{}\u{a0}Schritten",
                                    p.schritte.0, p.schritte.1
                                ));
                            }
                            ui.label(
                                RichText::new(teile.join(" · "))
                                    .size(13.5)
                                    .color(if vorbei && !abgehakt { RED } else { SOFT }),
                            );
                        });
                    },
                )
                .response
                .rect;
            ui.painter().galley(
                egui::pos2(rest.right() - frist.size().x, rest.top() + 6.0),
                frist,
                farbe,
            );
            Rect::from_min_max(
                rest.min,
                egui::pos2(rest.right(), text.bottom().max(rest.top() + 30.0)),
            )
        })
        .inner;
    klick.zeile = klickbar(ui, zeile, ui.id().with(("zeile", &p.id)), &p.titel).clicked();
    klick
}

/// Farbiger Rahmen um eine Aufgabe, links die Fachfarbe.
fn punkt_karte(ui: &mut Ui, p: &Punkt, inhalt: impl FnOnce(&mut Ui)) {
    let r = Frame::none()
        .fill(CARD)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .rounding(12.0)
        .inner_margin(Margin {
            left: 14.0,
            right: 14.0,
            top: 9.0,
            bottom: 10.0,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            inhalt(ui)
        })
        .response
        .rect;
    if !p.fach.is_empty() {
        ui.painter().rect_filled(
            Rect::from_min_size(r.min, egui::vec2(4.0, r.height())),
            Rounding {
                nw: 12.0,
                sw: 12.0,
                ne: 0.0,
                se: 0.0,
            },
            fach_farbe(&p.fach),
        );
    }
}

// ==================================================
// NAVIGATION
// ==================================================

const REITER: [(Tab, &str, &str, &str); 5] = [
    (Tab::Heute, "🏠", "Übersicht", "Übersicht"),
    (Tab::Mein, "📆", "Stundenplan", "Plan"),
    (Tab::Aufgaben, "✔", "Tests & Aufgaben", "Aufgaben"),
    (Tab::Noten, "🎓", "Noten", "Noten"),
    (Tab::Lehrer, "🔍", "Lehrer finden", "Lehrer"),
];

const UMLAUTE: [&str; 7] = ["ä", "ö", "ü", "ß", "Ä", "Ö", "Ü"];

/// Android gibt ä, ö und ü nicht als Tasten an Apps ohne Java-Eingabefeld weiter.
/// Diese Leiste wertet Tipper aus, bevor egui sie sieht. So behält das Textfeld den
/// Fokus und die Tastatur bleibt offen.
#[derive(Default)]
pub struct Umlautleiste {
    pub flaeche: Option<Rect>,
    gedrueckt: bool,
}

impl Umlautleiste {
    fn zeichne(&mut self, ui: &Ui) {
        let mut flaeche = ui.max_rect();
        flaeche.set_height(46.0);
        self.flaeche = Some(flaeche);
        let breite = flaeche.width() / UMLAUTE.len() as f32;
        for (i, zeichen) in UMLAUTE.iter().enumerate() {
            let taste = Rect::from_min_size(
                flaeche.min + egui::vec2(i as f32 * breite, 0.0),
                egui::vec2(breite, 46.0),
            )
            .shrink(4.0);
            ui.painter().rect_filled(taste, 8.0, CARD2);
            ui.painter()
                .rect_stroke(taste, 8.0, Stroke::new(1.0_f32, BORDER));
            ui.painter().text(
                taste.center(),
                Align2::CENTER_CENTER,
                zeichen,
                FontId::proportional(20.0),
                TEXT,
            );
        }
    }

    pub fn tippen(&mut self, events: &mut Vec<egui::Event>) {
        // Ohne Tastatur gibt es keine Leiste, ein offenes Loslassen gehört ihr trotzdem.
        let flaeche = self.flaeche.unwrap_or(Rect::NOTHING);
        let mut getippt = Vec::new();
        events.retain(|e| match e {
            egui::Event::PointerButton {
                pos, pressed: true, ..
            } if flaeche.contains(*pos) => {
                let anteil = (pos.x - flaeche.left()) / flaeche.width();
                let i = (anteil * UMLAUTE.len() as f32) as usize;
                getippt.push(egui::Event::Text(
                    UMLAUTE[i.min(UMLAUTE.len() - 1)].to_string(),
                ));
                self.gedrueckt = true;
                false
            }
            egui::Event::PointerButton { pressed: false, .. } if self.gedrueckt => {
                self.gedrueckt = false;
                false
            }
            _ => true,
        });
        events.extend(getippt);
    }
}

impl App {
    fn dringend(&self) -> usize {
        let heute = Local::now().date_naive();
        self.daten
            .punkte(&self.untis)
            .iter()
            .filter(|p| p.offen(heute))
            .filter(|p| p.datum.is_some_and(|d| (d - heute).num_days() <= 7))
            .count()
    }

    fn stand_text(&self) -> String {
        if self.sync_rx.is_some() {
            return "Wird aktualisiert …".into();
        }
        match self.untis.stand {
            Some(s) if s.date() == Local::now().date_naive() => {
                format!("Stand: heute, {}", s.format("%H:%M"))
            }
            Some(s) => format!("Stand: {}", s.format("%d.%m., %H:%M")),
            None => "Noch nicht geladen".into(),
        }
    }

    fn alles_neu(&mut self, ctx: &egui::Context) {
        self.start_abgleich(ctx);
        self.start_own(ctx);
    }

    pub(crate) fn leiste_links(&mut self, ctx: &egui::Context) {
        let dringend = self.dringend();
        egui::SidePanel::left("navigation")
            .exact_width(226.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(
                Frame::none()
                    .fill(PANEL)
                    .inner_margin(Margin::symmetric(14.0, 20.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    ui.label(RichText::new("TeacherTracker").size(21.0).strong());
                });
                ui.add_space(16.0);
                ui.spacing_mut().item_spacing.y = 4.0;
                for (tab, icon, name, _) in REITER {
                    let zahl = if tab == Tab::Aufgaben { dringend } else { 0 };
                    self.reiter(ui, tab, icon, name, zahl);
                }
                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    ui.set_width(ui.available_width());
                    self.reiter(ui, Tab::Einstellungen, "⚙", "Einstellungen", 0);
                    ui.add_space(8.0);
                    let frei = self.sync_rx.is_none();
                    let groesse = [ui.available_width(), 36.0];
                    let knopf = ui
                        .add_enabled_ui(frei, |ui| {
                            ui.add_sized(groesse, egui::Button::new("Aktualisieren"))
                        })
                        .inner;
                    if knopf.clicked() {
                        self.alles_neu(ctx);
                    }
                    ui.horizontal(|ui| {
                        ui.add_space(8.0);
                        ui.label(RichText::new(self.stand_text()).size(12.5).color(MUTED));
                    });
                });
            });
    }

    fn reiter(&mut self, ui: &mut Ui, tab: Tab, icon: &str, name: &str, zahl: usize) {
        let aktiv = self.tab == tab;
        let (rect, r) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 42.0), Sense::click());
        r.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, aktiv, name));
        let grund = if aktiv {
            ACCENT.gamma_multiply(0.18)
        } else if r.hovered() || r.has_focus() {
            CARD2
        } else {
            Color32::TRANSPARENT
        };
        let farbe = if aktiv { ACCENT } else { SOFT };
        let p = ui.painter();
        p.rect_filled(rect, 10.0, grund);
        p.text(
            rect.left_center() + egui::vec2(22.0, 0.0),
            Align2::CENTER_CENTER,
            icon,
            FontId::proportional(18.0),
            farbe,
        );
        p.text(
            rect.left_center() + egui::vec2(42.0, 0.0),
            Align2::LEFT_CENTER,
            name,
            FontId::proportional(15.5),
            if aktiv { TEXT } else { SOFT },
        );
        if zahl > 0 {
            let m = rect.right_center() - egui::vec2(20.0, 0.0);
            p.circle_filled(m, 11.0, PRUEFUNG);
            p.text(
                m,
                Align2::CENTER_CENTER,
                zahl.to_string(),
                FontId::proportional(13.0),
                Color32::WHITE,
            );
        }
        if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            self.tab = tab;
        }
    }

    pub(crate) fn kopf_mobil(&mut self, ctx: &egui::Context) {
        let oben = 8.0 + raender(ctx).0;
        egui::TopBottomPanel::top("kopf")
            .show_separator_line(false)
            .frame(Frame::none().fill(PANEL).inner_margin(Margin {
                left: 14.0,
                right: 10.0,
                top: oben,
                bottom: 8.0,
            }))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let name = REITER
                        .iter()
                        .find(|r| r.0 == self.tab)
                        .map_or("Einstellungen", |r| r.2);
                    ui.label(RichText::new(name).size(20.0).strong());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .button(RichText::new("⚙").size(18.0))
                            .on_hover_text("Einstellungen")
                            .clicked()
                        {
                            self.tab = Tab::Einstellungen;
                        }
                        if self.sync_rx.is_some() {
                            ui.spinner();
                        } else if ui
                            .button(RichText::new("⟳").size(18.0))
                            .on_hover_text(self.stand_text())
                            .clicked()
                        {
                            self.alles_neu(ctx);
                        }
                    });
                });
            });
    }

    pub(crate) fn leiste_unten(&mut self, ctx: &egui::Context) {
        let dringend = self.dringend();
        let unten = raender(ctx).1;
        self.umlaute.flaeche = None;
        if unten > 120.0 {
            // Tastatur offen: statt der Reiter die Umlaute direkt darüber.
            // Das iPhone liefert Umlaute von selbst und braucht die Leiste nicht.
            let leiste = if cfg!(target_os = "ios") { 0.0 } else { 46.0 };
            egui::TopBottomPanel::bottom("tastatur")
                .exact_height(unten + leiste)
                .show_separator_line(false)
                .frame(Frame::none().fill(PANEL))
                .show(ctx, |ui| {
                    if leiste > 0.0 {
                        self.umlaute.zeichne(ui);
                    }
                });
            return;
        }
        egui::TopBottomPanel::bottom("reiter-unten")
            .exact_height(66.0 + unten)
            .show_separator_line(false)
            .frame(Frame::none().fill(PANEL).inner_margin(Margin {
                left: 6.0,
                right: 6.0,
                top: 5.0,
                bottom: 5.0 + unten,
            }))
            .show(ctx, |ui| {
                let breite = ui.available_width() / REITER.len() as f32;
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.horizontal(|ui| {
                    for (tab, icon, _, name) in REITER {
                        let aktiv = self.tab == tab;
                        let (rect, r) =
                            ui.allocate_exact_size(egui::vec2(breite, 56.0), Sense::click());
                        r.widget_info(|| {
                            WidgetInfo::selected(WidgetType::Button, true, aktiv, name)
                        });
                        let farbe = if aktiv { ACCENT } else { MUTED };
                        let p = ui.painter();
                        if aktiv {
                            p.rect_filled(rect.shrink(2.0), 12.0, ACCENT.gamma_multiply(0.15));
                        }
                        let m = rect.center();
                        p.text(
                            m - egui::vec2(0.0, 10.0),
                            Align2::CENTER_CENTER,
                            icon,
                            FontId::proportional(20.0),
                            farbe,
                        );
                        p.text(
                            m + egui::vec2(0.0, 14.0),
                            Align2::CENTER_CENTER,
                            name,
                            FontId::proportional(12.5),
                            farbe,
                        );
                        if tab == Tab::Aufgaben && dringend > 0 {
                            let z = m + egui::vec2(14.0, -16.0);
                            p.circle_filled(z, 8.5, PRUEFUNG);
                            p.text(
                                z,
                                Align2::CENTER_CENTER,
                                dringend.to_string(),
                                FontId::proportional(11.0),
                                Color32::WHITE,
                            );
                        }
                        if r.clicked() {
                            self.tab = tab;
                        }
                    }
                });
            });
    }

    /// Störungen oben auf jeder Seite, ohne den Inhalt zu verdecken.
    pub(crate) fn meldezeilen(&mut self, ui: &mut Ui) {
        let mut zeilen: Vec<(Color32, String, String)> = Vec::new();
        if let Some(e) = &self.speicher_fehler {
            zeilen.push((RED, "Problem beim Speichern".into(), e.clone()));
        }
        if let Some(e) = self
            .sync_fehler
            .as_ref()
            .filter(|_| self.tab != Tab::Einstellungen)
        {
            let text = if self.untis.stand.is_some() {
                format!("Du siehst den letzten Stand. {e}")
            } else {
                e.clone()
            };
            zeilen.push((AMBER, "WebUntis nicht aktualisiert".into(), text));
        }
        for h in &self.untis.hinweise {
            zeilen.push((AMBER, "Nur teilweise aktualisiert".into(), h.clone()));
        }
        for (farbe, kopf, text) in zeilen {
            Frame::none()
                .fill(farbe.gamma_multiply(0.10))
                .stroke(Stroke::new(1.0_f32, farbe.gamma_multiply(0.45)))
                .rounding(12.0)
                .inner_margin(Margin::symmetric(14.0, 10.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(kopf).strong().color(farbe));
                    ui.label(RichText::new(text).size(13.0).color(SOFT));
                });
            ui.add_space(8.0);
        }
    }

    pub(crate) fn rueckgaengig_leiste(&mut self, ctx: &egui::Context) {
        let dauer = Duration::from_secs(8);
        if self
            .rueckgaengig
            .as_ref()
            .is_some_and(|r| r.seit.elapsed() > dauer)
        {
            self.rueckgaengig = None;
        }
        if self
            .form
            .hinweis
            .as_ref()
            .is_some_and(|h| h.1.elapsed() > dauer)
        {
            self.form.hinweis = None;
        }
        let zurueck = self.rueckgaengig.is_some();
        let Some(text) = self
            .rueckgaengig
            .as_ref()
            .map(|r| r.text.clone())
            .or_else(|| self.form.hinweis.as_ref().map(|h| h.0.clone()))
        else {
            return;
        };
        ctx.request_repaint_after(Duration::from_millis(500));
        let unten = if schmal(ctx) {
            -78.0 - raender(ctx).1
        } else {
            -20.0
        };
        egui::Area::new("hinweis".into())
            .anchor(Align2::CENTER_BOTTOM, [0.0, unten])
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                Frame::none()
                    .fill(TEXT)
                    .rounding(12.0)
                    .inner_margin(Margin::symmetric(16.0, 10.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(text).color(BG));
                            if zurueck {
                                let knopf = egui::Button::new(
                                    RichText::new("Rückgängig").strong().color(Color32::WHITE),
                                )
                                .fill(HAUPT);
                                if ui.add(knopf).clicked() {
                                    if let Some(r) = self.rueckgaengig.take() {
                                        self.daten = r.vorher;
                                    }
                                }
                            }
                        });
                    });
            });
    }

    fn merke_rueckgaengig(&mut self, text: &str) {
        self.rueckgaengig = Some(Rueckgaengig {
            text: text.to_string(),
            vorher: self.daten.clone(),
            nachher: None,
            seit: Instant::now(),
        });
    }

    /// Wer inzwischen weitergearbeitet hat, soll das nicht durch Rückgängig verlieren.
    pub(crate) fn rueckgaengig_pruefen(&mut self) {
        if let Some(r) = &mut self.rueckgaengig {
            if *r.nachher.get_or_insert_with(|| self.daten.clone()) != self.daten {
                self.rueckgaengig = None;
            }
        }
    }

    pub(crate) fn hinweis(&mut self, text: &str) {
        self.form.hinweis = Some((text.to_string(), Instant::now()));
    }

    // ==================================================
    // ÜBERSICHT
    // ==================================================

    pub(crate) fn heute_ui(&mut self, ui: &mut Ui) {
        let jetzt = Local::now().naive_local();
        let heute = jetzt.date();
        titel(ui, &datum_lang(heute), "Das steht als Nächstes an.");
        if self.untis.stand.is_none() && self.daten.eigene.is_empty() {
            if self.sync_rx.is_some() {
                leer(
                    ui,
                    "Wird geladen …",
                    "Plan, Tests und Aufgaben kommen gleich.",
                );
            } else {
                leer(
                    ui,
                    "Noch nichts geladen",
                    "Melde dich in den Einstellungen bei WebUntis an.",
                );
            }
            return;
        }

        let punkte = self.daten.punkte(&self.untis);
        let offen: Vec<&Punkt> = punkte.iter().filter(|p| p.offen(heute)).collect();
        let schultag = schule::naechster_schultag(&self.untis.plan, jetzt);
        let pruefung = offen.iter().find(|p| p.art.ist_pruefung()).copied();

        let mut ziel: Option<(Tab, Option<String>)> = None;
        let mut tag_karte = |ui: &mut Ui| {
            let kopf = match &schultag {
                Some(t) if t.datum == heute => "Heute",
                _ => "Nächster Schultag",
            };
            let (gross, klein, warnung) = match &schultag {
                Some(t) => (
                    if t.datum == heute {
                        format!("{} bis {}", zeit(t.beginn), zeit(t.ende))
                    } else {
                        datum_lang(t.datum)
                    },
                    if t.datum == heute {
                        format!("{} Stunden", t.stunden)
                    } else {
                        format!(
                            "{} · {} bis {} · {} Stunden",
                            in_tagen(t.datum, heute),
                            zeit(t.beginn),
                            zeit(t.ende),
                            t.stunden
                        )
                    },
                    t.sonst_beginn
                        .map(|s| format!("Beginn erst {} statt {}", zeit(t.beginn), zeit(s))),
                ),
                None => (
                    "Kein Unterricht".into(),
                    "In den nächsten Wochen steht nichts im Plan.".into(),
                    None,
                ),
            };
            if grosse_karte(ui, kopf, &gross, &klein, warnung.as_deref(), AMBER) {
                ziel = Some((Tab::Mein, None));
            }
        };
        let test_karte = |ui: &mut Ui| match pruefung {
            Some(p) => {
                let stoff = if schule::ist_stoff(&p.text) {
                    p.text.clone()
                } else {
                    String::new()
                };
                let klein = format!(
                    "{}{}",
                    p.datum.map(datum_kurz).unwrap_or_default(),
                    p.von
                        .map(|v| format!(" um {}", zeit(v)))
                        .unwrap_or_default()
                );
                let klein = if stoff.is_empty() {
                    klein
                } else {
                    format!("{klein}\n{stoff}")
                };
                grosse_karte(
                    ui,
                    &format!("Nächste Prüfung · {}", p.art.name()),
                    &format!(
                        "{} {}",
                        p.fach,
                        p.datum.map(|d| in_tagen(d, heute)).unwrap_or_default()
                    ),
                    &klein,
                    None,
                    AMBER,
                )
            }
            None => grosse_karte(ui, "Nächste Prüfung", "Keine eingetragen", "", None, AMBER),
        };
        let test_klick = if schmal(ui.ctx()) {
            tag_karte(ui);
            ui.add_space(4.0);
            test_karte(ui)
        } else {
            ui.columns(2, |s| {
                tag_karte(&mut s[0]);
                test_karte(&mut s[1])
            })
        };
        if test_klick {
            ziel = Some((Tab::Aufgaben, pruefung.map(|p| p.id.clone())));
        }

        abschnitt(ui, "Zu erledigen");
        let mut abgehakt = None;
        if offen.is_empty() {
            leer(
                ui,
                "Alles erledigt",
                "Neue Tests und Hausübungen erscheinen hier.",
            );
        }
        for p in offen.iter().take(5) {
            punkt_karte(ui, p, |ui| {
                let k = punkt_zeile(ui, p, heute);
                if k.haken {
                    abgehakt = Some((*p).clone());
                }
                if k.zeile {
                    ziel = Some((Tab::Aufgaben, Some(p.id.clone())));
                }
            });
        }
        if offen.len() > 5
            && ui
                .button(format!("Alle {} anzeigen", offen.len()))
                .clicked()
        {
            ziel = Some((Tab::Aufgaben, None));
        }

        let geaendert: Vec<schule::Aenderung> = schule::aenderungen(&self.untis.plan)
            .into_iter()
            .filter(|a| a.datum >= heute)
            .collect();
        abschnitt(ui, "Änderungen im Stundenplan");
        karte(ui, |ui| {
            if geaendert.is_empty() {
                ui.label(RichText::new("Keine Änderungen in den nächsten Wochen.").color(SOFT));
            }
            for a in geaendert.iter().take(10) {
                aenderung_zeile(ui, a);
            }
            if geaendert.len() > 10 {
                ui.label(
                    RichText::new(format!("… und {} weitere", geaendert.len() - 10)).color(MUTED),
                );
            }
        });

        if let Some(p) = abgehakt {
            self.abhaken(&p);
        }
        if let Some((tab, id)) = ziel {
            self.tab = tab;
            if id.is_some() {
                self.form.offen = id;
                self.form.filter = Filter::Alle;
            }
        }
    }

    fn abhaken(&mut self, p: &Punkt) {
        let heute = Local::now().date_naive();
        let fertig = p.offen(heute);
        if fertig {
            self.merke_rueckgaengig("Erledigt");
        }
        self.daten.zusatz.entry(p.id.clone()).or_default().erledigt = Some(fertig);
    }

    // ==================================================
    // TESTS & AUFGABEN
    // ==================================================

    pub(crate) fn aufgaben_ui(&mut self, ui: &mut Ui) {
        let heute = Local::now().date_naive();
        titel(ui, "Tests & Aufgaben", "");
        self.neue_aufgabe_ui(ui, heute);
        ui.add_space(8.0);

        ui.horizontal_wrapped(|ui| {
            for (f, name) in [
                (Filter::Alle, "Alle"),
                (Filter::Pruefungen, "Tests"),
                (Filter::Hausuebungen, "Hausübungen"),
                (Filter::Eigene, "Eigene"),
            ] {
                if auswahl(ui, name, self.form.filter == f) {
                    self.form.filter = f;
                }
            }
        });

        let filter = self.form.filter;
        let punkte: Vec<Punkt> = self
            .daten
            .punkte(&self.untis)
            .into_iter()
            .filter(|p| match filter {
                Filter::Alle => true,
                Filter::Pruefungen => p.art.ist_pruefung(),
                Filter::Hausuebungen => p.art == Art::Hausuebung,
                Filter::Eigene => p.art == Art::Eigene,
            })
            .collect();
        let (offen, fertig): (Vec<&Punkt>, Vec<&Punkt>) =
            punkte.iter().partition(|p| p.offen(heute));

        if offen.is_empty() {
            ui.add_space(8.0);
            leer(
                ui,
                "Nichts offen",
                "Oben kannst du eine eigene Aufgabe eintragen.",
            );
        }

        let sonntag = montag(heute) + Tage::days(6);
        let gruppen: [(&str, Box<dyn Fn(Option<NaiveDate>) -> bool>); 5] = [
            (
                "Überfällig",
                Box::new(move |d| d.is_some_and(|d| d < heute)),
            ),
            (
                "Diese Woche",
                Box::new(move |d| d.is_some_and(|d| d >= heute && d <= sonntag)),
            ),
            (
                "Nächste Woche",
                Box::new(move |d| d.is_some_and(|d| d > sonntag && d <= sonntag + Tage::days(7))),
            ),
            (
                "Später",
                Box::new(move |d| d.is_some_and(|d| d > sonntag + Tage::days(7))),
            ),
            ("Ohne Datum", Box::new(|d| d.is_none())),
        ];
        for (name, passt) in &gruppen {
            let teil: Vec<&&Punkt> = offen.iter().filter(|p| passt(p.datum)).collect();
            if teil.is_empty() {
                continue;
            }
            abschnitt(ui, name);
            for p in teil {
                self.punkt_ui(ui, p, heute);
            }
        }

        if !fertig.is_empty() {
            ui.add_space(14.0);
            egui::CollapsingHeader::new(
                RichText::new(format!("Erledigt und vorbei ({})", fertig.len()))
                    .size(15.0)
                    .color(SOFT),
            )
            .id_salt("erledigt")
            .show_unindented(ui, |ui| {
                for p in fertig.iter().rev() {
                    self.punkt_ui(ui, p, heute);
                }
            });
        }
    }

    fn neue_aufgabe_ui(&mut self, ui: &mut Ui, heute: NaiveDate) {
        let faecher = schule::faecher(&self.untis, &self.daten);
        let mut absenden = false;
        karte(ui, |ui| {
            let breite = ui.available_width();
            let feld = ui.add(
                egui::TextEdit::singleline(&mut self.form.neu_text)
                    .hint_text("Neue Aufgabe, z. B. Plakat fertig machen")
                    .margin(Margin::symmetric(10.0, 8.0))
                    .desired_width(breite - 20.0),
            );
            absenden |= feld.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.horizontal_wrapped(|ui| {
                let f = &mut self.form;
                egui::ComboBox::from_id_salt("neu-fach")
                    .width(118.0)
                    .selected_text(if f.neu_fach.is_empty() {
                        "Fach"
                    } else {
                        f.neu_fach.as_str()
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut f.neu_fach, String::new(), "Kein Fach");
                        for (kurz, lang) in &faecher {
                            let text = if kurz == lang {
                                kurz.clone()
                            } else {
                                format!("{kurz} · {lang}")
                            };
                            ui.selectable_value(&mut f.neu_fach, kurz.clone(), text);
                        }
                    });
                let feld = ui.add(
                    egui::TextEdit::singleline(&mut f.neu_datum)
                        .hint_text("Bis, z. B. 24.1.")
                        .margin(Margin::symmetric(10.0, 7.0))
                        .desired_width(112.0),
                );
                absenden |= feld.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let feld = ui
                    .add(
                        egui::TextEdit::singleline(&mut f.neu_zeit)
                            .hint_text("Um, z. B. 17:00")
                            .margin(Margin::symmetric(10.0, 7.0))
                            .desired_width(112.0),
                    )
                    .on_hover_text("Zu dieser Uhrzeit wirst du erinnert");
                absenden |= feld.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                for (name, tage) in [("Morgen", 1), ("In 1 Woche", 7)] {
                    let text = (heute + Tage::days(tage)).format("%d.%m.%Y").to_string();
                    if auswahl(ui, name, f.neu_datum == text) {
                        f.neu_datum = text;
                    }
                }
                absenden |= hauptknopf(ui, "Hinzufügen", true);
            });
            if !self.form.neu_fehler.is_empty() {
                ui.label(RichText::new(&self.form.neu_fehler).color(RED));
            }
        });
        if absenden {
            let f = &mut self.form;
            let uhrzeit = schule::lies_uhrzeit(&f.neu_zeit);
            let mut datum = schule::lies_datum(&f.neu_datum, heute);
            if let (Some(u), true) = (uhrzeit, f.neu_datum.trim().is_empty()) {
                // Nur eine Uhrzeit heißt: das nächste Mal, wenn es so spät ist.
                let vorbei = u <= Local::now().num_seconds_from_midnight() as i64 / 60;
                datum = Some(heute + Tage::days(vorbei as i64));
            }
            f.neu_fehler = if f.neu_text.trim().is_empty() {
                "Schreib zuerst, was zu tun ist.".into()
            } else if !f.neu_datum.trim().is_empty() && datum.is_none() {
                "Das Datum verstehe ich nicht. Beispiel: 24.1.".into()
            } else if !f.neu_zeit.trim().is_empty() && uhrzeit.is_none() {
                "Die Uhrzeit verstehe ich nicht. Beispiel: 17:00".into()
            } else {
                let text = std::mem::take(&mut f.neu_text);
                f.neu_datum.clear();
                f.neu_zeit.clear();
                self.daten.neue_aufgabe(&text, &f.neu_fach, datum, uhrzeit);
                String::new()
            };
        }
    }

    fn punkt_ui(&mut self, ui: &mut Ui, p: &Punkt, heute: NaiveDate) {
        let auf = self.form.offen.as_deref() == Some(p.id.as_str());
        punkt_karte(ui, p, |ui| {
            let klick = punkt_zeile(ui, p, heute);
            if klick.haken {
                self.abhaken(p);
            }
            if klick.zeile {
                self.form.offen = (!auf).then(|| p.id.clone());
                self.form.schritt.clear();
            }
            if auf {
                ui.add_space(4.0);
                ui.separator();
                self.details_ui(ui, p);
            }
        });
    }

    /// Text, Datum und Uhrzeit einer eigenen Aufgabe. Gültige Eingaben gelten sofort.
    fn bearbeiten_ui(&mut self, ui: &mut Ui, id: &str) {
        let Some(e) = self.daten.eigene.iter_mut().find(|e| e.id == id) else {
            return;
        };
        let b = self
            .form
            .bearbeiten
            .get_or_insert_with(|| Bearbeiten::neu(e));
        if b.stand != *e {
            *b = Bearbeiten::neu(e); // andere Aufgabe
        }
        fn feld<'a>(text: &'a mut String, hinweis: &str, breite: f32) -> egui::TextEdit<'a> {
            egui::TextEdit::singleline(text)
                .hint_text(hinweis.to_string())
                .margin(Margin::symmetric(10.0, 7.0))
                .desired_width(breite)
        }
        let breite = ui.available_width() - 20.0;
        if ui.add(feld(&mut b.text, "Aufgabe", breite)).changed() && !b.text.trim().is_empty() {
            e.text = b.text.trim().to_string();
        }
        let mut fehler = "";
        ui.horizontal_wrapped(|ui| {
            ui.label("Bis");
            let geaendert = ui.add(feld(&mut b.datum, "24.1.", 100.0)).changed();
            match schule::lies_datum(&b.datum, Local::now().date_naive()) {
                None if !b.datum.trim().is_empty() => fehler = "Beispiel für ein Datum: 24.1.",
                datum if geaendert => e.datum = datum,
                _ => {}
            }
            ui.label("Erinnern um");
            let geaendert = ui.add(feld(&mut b.zeit, "17:00", 70.0)).changed();
            match schule::lies_uhrzeit(&b.zeit) {
                None if !b.zeit.trim().is_empty() => fehler = "Beispiel für eine Uhrzeit: 17:00",
                uhrzeit if geaendert => e.uhrzeit = uhrzeit,
                _ => {}
            }
        });
        if fehler.is_empty() && e.uhrzeit.is_some() && e.datum.is_none() {
            fehler = "Für die Erinnerung fehlt noch das Datum.";
        }
        if !fehler.is_empty() {
            ui.label(RichText::new(fehler).size(13.5).color(AMBER));
        }
        b.stand = e.clone();
    }

    fn details_ui(&mut self, ui: &mut Ui, p: &Punkt) {
        if !p.text.is_empty() {
            ui.label(RichText::new("Aus WebUntis").size(13.0).color(MUTED));
            ui.label(RichText::new(&p.text).size(15.0));
        }
        let mut ort = Vec::new();
        if !p.raum.is_empty() {
            ort.push(format!("Raum {}", p.raum));
        }
        if !p.lehrer.is_empty() {
            ort.push(format!("bei {}", p.lehrer));
        }
        if !ort.is_empty() {
            ui.label(RichText::new(ort.join(", ")).size(13.5).color(SOFT));
        }
        if p.art == Art::Eigene {
            self.bearbeiten_ui(ui, &p.id);
        }
        ui.add_space(4.0);

        // Lernschritte
        let was = if p.art.ist_pruefung() {
            "Lernschritte"
        } else {
            "Schritte"
        };
        ui.label(RichText::new(was).strong());
        let mut z = self.daten.zusatz.get(&p.id).cloned().unwrap_or_default();
        let vorher = z.clone();
        let mut weg = None;
        for (i, s) in z.schritte.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                if haken(ui, s.fertig, &s.text) {
                    s.fertig = !s.fertig;
                }
                let breite = ui.available_width() - 46.0;
                ui.allocate_ui_with_layout(
                    egui::vec2(breite, 24.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.set_width(breite);
                        ui.add(
                            egui::Label::new(RichText::new(&s.text).color(if s.fertig {
                                MUTED
                            } else {
                                TEXT
                            }))
                            .wrap(),
                        );
                    },
                );
                if ui
                    .add_sized([32.0, 32.0], egui::Button::new("×").frame(false))
                    .on_hover_text("Schritt löschen")
                    .clicked()
                {
                    weg = Some(i);
                }
            });
        }
        if let Some(i) = weg {
            self.merke_rueckgaengig("Schritt gelöscht");
            z.schritte.remove(i);
        }
        ui.horizontal_wrapped(|ui| {
            let feld = ui.add(
                egui::TextEdit::singleline(&mut self.form.schritt)
                    .hint_text("Neuer Schritt, z. B. Kapitel 3")
                    .margin(Margin::symmetric(10.0, 7.0))
                    .desired_width((ui.available_width() - 130.0).clamp(150.0, 420.0)),
            );
            let enter = feld.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (ui.button("Hinzufügen").clicked() || enter) && !self.form.schritt.trim().is_empty()
            {
                z.schritte.push(Schritt {
                    text: std::mem::take(&mut self.form.schritt).trim().to_string(),
                    fertig: false,
                });
                feld.request_focus();
            }
            if z.schritte.is_empty()
                && schule::ist_stoff(&p.text)
                && ui.button("Aus dem Teststoff erstellen").clicked()
            {
                z.schritte = schule::stoff_schritte(&p.text)
                    .into_iter()
                    .map(|text| Schritt {
                        text,
                        fertig: false,
                    })
                    .collect();
            }
        });

        ui.add_space(4.0);
        ui.label(RichText::new("Notizen").strong());
        ui.add(
            egui::TextEdit::multiline(&mut z.notiz)
                .hint_text("Stoff, Seiten, Links …")
                .desired_rows(2)
                .margin(Margin::symmetric(10.0, 8.0))
                .desired_width(ui.available_width() - 20.0),
        );
        if z != vorher {
            self.daten.zusatz.insert(p.id.clone(), z);
        }

        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if p.art.ist_pruefung() && ui.button("Note eintragen").clicked() {
                self.form.fach = Some(p.fach.clone());
                self.form.name = format!(
                    "{} {}",
                    p.art.name(),
                    p.datum
                        .map(|d| d.format("%d.%m.").to_string())
                        .unwrap_or_default()
                );
                self.form.gewicht = gewicht_von(p.art);
                self.tab = Tab::Noten;
            }
            if p.art == Art::Eigene && ui.button("Löschen").clicked() {
                self.merke_rueckgaengig("Aufgabe gelöscht");
                self.daten.eigene.retain(|e| e.id != p.id);
                self.daten.zusatz.remove(&p.id);
                self.form.offen = None;
            }
        });
    }

    // ==================================================
    // NOTEN
    // ==================================================

    pub(crate) fn noten_ui(&mut self, ui: &mut Ui) {
        titel(ui, "Noten", "");
        let faecher = schule::faecher(&self.untis, &self.daten);
        if faecher.is_empty() {
            leer(
                ui,
                "Noch keine Fächer",
                "Sie kommen aus deinem Stundenplan, sobald du angemeldet bist.",
            );
            return;
        }
        let gewaehlt = self
            .form
            .fach
            .clone()
            .filter(|f| faecher.contains_key(f))
            .or_else(|| self.daten.noten.keys().next().cloned())
            .or_else(|| faecher.keys().next().cloned())
            .unwrap_or_default();

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
            for (kurz, lang) in &faecher {
                let note = self.daten.noten.get(kurz).and_then(Fachnoten::zeugnis);
                if fach_kachel(ui, kurz, lang, note, *kurz == gewaehlt) {
                    self.form.fach = Some(kurz.clone());
                    self.form.noten_fehler.clear();
                    self.form.naechstes_gewicht = None;
                }
            }
        });

        let lang = faecher.get(&gewaehlt).cloned().unwrap_or_default();
        let noten = self.daten.noten.get(&gewaehlt).cloned().unwrap_or_default();
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            notenzeichen(ui, noten.zeugnis(), 24.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(RichText::new(&lang).size(20.0).strong());
                ui.label(
                    RichText::new(match noten.schnitt() {
                        Some(s) => format!("Schnitt {} bei {}", komma(s), anzahl(&noten)),
                        None => "Noch keine Note eingetragen".into(),
                    })
                    .color(SOFT),
                );
            });
        });
        ui.add_space(8.0);

        if schmal(ui.ctx()) {
            self.bedarf_ui(ui, &gewaehlt, &noten);
            ui.add_space(4.0);
            self.leistungen_ui(ui, &gewaehlt, &noten);
        } else {
            ui.columns(2, |s| {
                self.bedarf_ui(&mut s[0], &gewaehlt, &noten);
                self.leistungen_ui(&mut s[1], &gewaehlt, &noten);
            });
        }
    }

    fn bedarf_ui(&mut self, ui: &mut Ui, fach: &str, noten: &Fachnoten) {
        let heute = Local::now().date_naive();
        let naechste = self
            .daten
            .punkte(&self.untis)
            .into_iter()
            .find(|p| p.fach == fach && p.art.ist_pruefung() && p.offen(heute));
        let mut gewicht = self.form.naechstes_gewicht.unwrap_or(match &naechste {
            Some(p) => gewicht_von(p.art),
            None => 1,
        });
        karte(ui, |ui| {
            ui.label(
                RichText::new("Was brauche ich beim nächsten Mal?")
                    .size(17.0)
                    .strong(),
            );
            if let Some(p) = naechste {
                ui.label(
                    RichText::new(format!(
                        "{} am {} ({})",
                        p.art.name(),
                        p.datum.map(datum_kurz).unwrap_or_default(),
                        p.datum.map(|d| in_tagen(d, heute)).unwrap_or_default()
                    ))
                    .color(SOFT),
                );
            }
            ui.add_space(6.0);

            let maximum = zahl(&self.form.naechstes_maximum).filter(|m| *m > 0.0);
            for ziel in 1..=4u8 {
                let (gross, klein, farbe) = match noten.bedarf(ziel, gewicht) {
                    Bedarf::Sicher => (
                        "Hast du sicher".to_string(),
                        "sogar mit einem Fünfer".to_string(),
                        GREEN,
                    ),
                    Bedarf::Note(n) => (
                        format!("Mindestens ein {}", notenwort(n)),
                        match maximum {
                            Some(m) => format!(
                                "ab {} von {} Punkten",
                                zahl_text(schule::punkte_fuer(n, m, &noten.schluessel)),
                                zahl_text(m)
                            ),
                            None => format!("ab {} %", noten.schluessel[n as usize - 1]),
                        },
                        TEXT,
                    ),
                    Bedarf::Einser(n) => (
                        format!("Erst mit {n} Einsern"),
                        "ein Test reicht nicht".to_string(),
                        MUTED,
                    ),
                    Bedarf::Unmoeglich => {
                        ("Geht sich nicht mehr aus".to_string(), String::new(), MUTED)
                    }
                };
                ui.horizontal(|ui| {
                    ui.set_min_height(46.0);
                    notenzeichen(ui, Some(ziel), 17.0);
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.add_space(if klein.is_empty() { 14.0 } else { 6.0 });
                        ui.label(RichText::new(gross).size(16.0).color(farbe));
                        if !klein.is_empty() {
                            ui.label(RichText::new(klein).size(13.5).color(SOFT));
                        }
                    });
                });
            }

            ui.add_space(6.0);
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Zählt").color(SOFT));
                if gewicht_wahl(ui, &mut gewicht) {
                    self.form.naechstes_gewicht = Some(gewicht);
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Punkte gesamt").color(SOFT));
                ui.add(
                    egui::TextEdit::singleline(&mut self.form.naechstes_maximum)
                        .hint_text("z. B. 40")
                        .margin(Margin::symmetric(10.0, 7.0))
                        .desired_width(80.0),
                );
            });
            egui::CollapsingHeader::new(RichText::new("So wird gerechnet").size(13.5).color(MUTED))
                .id_salt("rechnung")
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(
                            "Richtwert aus dem gewichteten Notenschnitt. Bei genau ,5 zählt die \
                             schlechtere Note. Deine Lehrer können anders gewichten.",
                        )
                        .size(13.5)
                        .color(SOFT),
                    );
                    ui.label(
                        RichText::new("Notenschlüssel für dieses Fach (ab wie viel Prozent):")
                            .size(13.5)
                            .color(SOFT),
                    );
                    let mut neu = noten.schluessel;
                    ui.horizontal_wrapped(|ui| {
                        for (i, grenze) in neu.iter_mut().enumerate() {
                            notenzeichen(ui, Some(i as u8 + 1), 11.0);
                            ui.add(egui::DragValue::new(grenze).range(1..=100).suffix(" %"));
                        }
                    });
                    if neu != noten.schluessel {
                        // Bessere Noten brauchen immer mehr Prozent als schlechtere.
                        for i in 1..4 {
                            neu[i] = neu[i].min(neu[i - 1]);
                        }
                        self.daten
                            .noten
                            .entry(fach.to_string())
                            .or_default()
                            .schluessel = neu;
                    }
                });
        });
    }

    fn leistungen_ui(&mut self, ui: &mut Ui, fach: &str, noten: &Fachnoten) {
        let mut weg = None;
        let mut eintragen = false;
        karte(ui, |ui| {
            ui.label(RichText::new("Meine Noten").size(17.0).strong());
            ui.add_space(4.0);
            for (i, l) in noten.leistungen.iter().enumerate() {
                ui.horizontal_top(|ui| {
                    notenzeichen(ui, Some(noten.note(l)), 17.0);
                    let breite = ui.available_width() - 46.0;
                    ui.allocate_ui_with_layout(
                        egui::vec2(breite, 0.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(breite);
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.label(RichText::new(&l.name).size(15.0));
                            let mut teile = Vec::new();
                            if let Some((p, m)) = l.punkte {
                                teile.push(format!(
                                    "{} von {} Punkten ({:.0} %)",
                                    zahl_text(p),
                                    zahl_text(m),
                                    p / m * 100.0
                                ));
                            }
                            teile.push(format!("zählt {}×", l.gewicht));
                            ui.label(RichText::new(teile.join(" · ")).size(13.0).color(SOFT));
                        },
                    );
                    if ui
                        .add_sized([32.0, 32.0], egui::Button::new("×").frame(false))
                        .on_hover_text("Note löschen")
                        .clicked()
                    {
                        weg = Some(i);
                    }
                });
            }
            if !noten.leistungen.is_empty() {
                ui.add_space(4.0);
                ui.separator();
            }

            let f = &mut self.form;
            ui.label(RichText::new("Neue Note").strong());
            ui.add(
                egui::TextEdit::singleline(&mut f.name)
                    .hint_text("Wofür? z. B. 1. Test")
                    .margin(Margin::symmetric(10.0, 7.0))
                    .desired_width(ui.available_width() - 20.0),
            );
            ui.horizontal_wrapped(|ui| {
                if auswahl(ui, "Note", !f.mit_punkten) {
                    f.mit_punkten = false;
                }
                if auswahl(ui, "Punkte", f.mit_punkten) {
                    f.mit_punkten = true;
                }
            });
            if f.mit_punkten {
                ui.horizontal_wrapped(|ui| {
                    for (wert, tipp) in [(&mut f.punkte, "34"), (&mut f.maximum, "40")] {
                        ui.add(
                            egui::TextEdit::singleline(wert)
                                .hint_text(tipp)
                                .margin(Margin::symmetric(10.0, 7.0))
                                .desired_width(56.0),
                        );
                        if tipp == "34" {
                            ui.label("von");
                        }
                    }
                    ui.label("Punkten");
                });
            } else {
                ui.horizontal_wrapped(|ui| {
                    for n in 1..=5u8 {
                        let (rect, r) =
                            ui.allocate_exact_size(egui::Vec2::splat(42.0), Sense::click());
                        r.widget_info(|| {
                            WidgetInfo::selected(
                                WidgetType::RadioButton,
                                true,
                                f.note == n,
                                format!("Note {n}"),
                            )
                        });
                        let an = f.note == n;
                        noten_kreis(ui, rect.center(), 17.0, an.then_some(n));
                        if !an {
                            let p = ui.painter();
                            p.circle_filled(rect.center(), 17.0, CARD2);
                            p.circle_stroke(
                                rect.center(),
                                17.0,
                                Stroke::new(
                                    1.5_f32,
                                    noten_farbe(n).gamma_multiply(if r.hovered() {
                                        1.0
                                    } else {
                                        0.6
                                    }),
                                ),
                            );
                            p.text(
                                rect.center(),
                                Align2::CENTER_CENTER,
                                n.to_string(),
                                FontId::proportional(18.0),
                                TEXT,
                            );
                        }
                        if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                            f.note = n;
                        }
                    }
                });
            }
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Zählt").color(SOFT));
                gewicht_wahl(ui, &mut f.gewicht);
            });
            if !f.noten_fehler.is_empty() {
                ui.label(RichText::new(&f.noten_fehler).color(RED));
            }
            eintragen = hauptknopf(ui, "Eintragen", true);
        });

        if let Some(i) = weg {
            self.merke_rueckgaengig("Note gelöscht");
            if let Some(n) = self.daten.noten.get_mut(fach) {
                n.leistungen.remove(i);
            }
        }
        if eintragen {
            let f = &mut self.form;
            let punkte = match (f.mit_punkten, zahl(&f.punkte), zahl(&f.maximum)) {
                (false, ..) if f.note == 0 => Err("Tippe auf deine Note von 1 bis 5."),
                (false, ..) => Ok(None),
                (true, Some(p), Some(m)) if m > 0.0 && p <= m => Ok(Some((p, m))),
                (true, Some(p), Some(m)) if m > 0.0 && p > m => {
                    Err("Du kannst nicht mehr Punkte haben als möglich sind.")
                }
                _ => Err("Trag deine Punkte und die Gesamtpunkte ein."),
            };
            match punkte {
                Err(e) => f.noten_fehler = e.into(),
                Ok(punkte) => {
                    let name = std::mem::take(&mut f.name).trim().to_string();
                    let eintrag = Leistung {
                        name: if name.is_empty() { "Note".into() } else { name },
                        note: f.note,
                        punkte,
                        gewicht: f.gewicht,
                    };
                    f.note = 0;
                    f.punkte.clear();
                    f.maximum.clear();
                    f.gewicht = 1;
                    f.noten_fehler.clear();
                    self.daten
                        .noten
                        .entry(fach.to_string())
                        .or_default()
                        .leistungen
                        .push(eintrag);
                    self.form.fach = Some(fach.to_string());
                }
            }
        }
    }

    // ==================================================
    // EINSTELLUNGEN
    // ==================================================

    pub(crate) fn einstellungen_ui(&mut self, ui: &mut Ui) {
        titel(ui, "Einstellungen", "");
        let mut anmelden = false;
        karte(ui, |ui| {
            ui.label(RichText::new("WebUntis-Anmeldung").size(17.0).strong());
            anmelden |= field(
                ui,
                "Server (steht in der Adresszeile, wenn du WebUntis im Browser öffnest)",
                &mut self.server,
                "meine-schule.webuntis.com",
                false,
            );
            anmelden |= field(
                ui,
                "Schule (oft der erste Teil der Adresse, sonst der Wert hinter „school=“)",
                &mut self.school,
                "meine-schule",
                false,
            );
            anmelden |= field(
                ui,
                "Benutzername",
                &mut self.user,
                "vorname.nachname",
                false,
            );
            anmelden |= field(ui, "Passwort", &mut self.password, "", true);
            egui::CollapsingHeader::new(RichText::new("Mehr").size(13.5).color(MUTED)).show(
                ui,
                |ui| {
                    anmelden |= field(
                        ui,
                        "Meine Klasse (nur nötig, wenn dein Plan nicht gefunden wird)",
                        &mut self.daten.einstellungen.klasse,
                        "leer = automatisch",
                        false,
                    );
                },
            );
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                anmelden |= hauptknopf(ui, "Anmelden", self.sync_rx.is_none());
                if self.sync_rx.is_some() {
                    ui.spinner();
                    ui.label(RichText::new("Lade Plan, Tests und Aufgaben …").color(MUTED));
                }
            });
            if let Some(e) = &self.sync_fehler {
                ui.label(RichText::new(e).color(RED));
            } else if let Some(n) = &self.credential_notice {
                let farbe = if n.starts_with("Angemeldet") {
                    GREEN
                } else {
                    AMBER
                };
                ui.label(RichText::new(n).size(13.5).color(farbe));
            }
        });
        if anmelden {
            let ctx = ui.ctx().clone();
            self.anmelden(&ctx);
        }

        #[cfg(any(target_os = "linux", target_os = "android"))]
        {
            ui.add_space(8.0);
            self.meldungen_ui(ui);
        }
        #[cfg(not(handy))]
        {
            ui.add_space(8.0);
            self.kalender_ui(ui);
        }
    }

    #[cfg(any(target_os = "linux", target_os = "android"))]
    fn meldungen_ui(&mut self, ui: &mut Ui) {
        let mut test = false;
        karte(ui, |ui| {
            ui.label(RichText::new("Benachrichtigungen").size(17.0).strong());
            ui.label(
                RichText::new("Kommen auch, wenn TeacherTracker geschlossen ist.").color(SOFT),
            );
            let e = &mut self.daten.einstellungen;
            ui.spacing_mut().icon_width = 20.0;
            ui.spacing_mut().icon_width_inner = 12.0;
            ui.spacing_mut().icon_spacing = 10.0;
            ui.checkbox(
                &mut e.melde_aenderungen,
                "Entfall, Vertretung und Raumwechsel",
            );
            ui.checkbox(&mut e.melde_morgens, "Morgens: wann die Schule beginnt");
            ui.checkbox(&mut e.melde_neue, "Neu eingetragene Tests und Hausübungen");
            ui.add_space(4.0);
            ui.label("Vor Tests erinnern:");
            ui.horizontal_wrapped(|ui| {
                for (tage, name) in [(14, "14 Tage"), (7, "7 Tage"), (3, "3 Tage"), (1, "1 Tag")] {
                    let an = e.erinnern_tage.contains(&tage);
                    if auswahl(ui, name, an) {
                        if an {
                            e.erinnern_tage.retain(|t| *t != tage);
                        } else {
                            e.erinnern_tage.push(tage);
                        }
                    }
                }
            });
            ui.add_space(4.0);
            test = ui.button("Testmeldung zeigen").clicked();
        });
        if test {
            let ergebnis = crate::benachrichtige(&schule::Meldung {
                titel: "TeacherTracker".into(),
                text: "So sehen deine Erinnerungen aus.".into(),
                wichtig: false,
            });
            if let Err(e) = ergebnis {
                self.hinweis(&format!("Das hat nicht geklappt: {e}"));
            }
        }
    }

    #[cfg(not(handy))]
    fn kalender_ui(&mut self, ui: &mut Ui) {
        let pfad = self.ordner.join(schule::KALENDER);
        let mut kopiert = false;
        karte(ui, |ui| {
            ui.label(RichText::new("Kalender").size(17.0).strong());
            ui.label(
                RichText::new(
                    "Alle offenen Tests und Aufgaben stehen auch in einer Kalenderdatei. \
                     Als Kalender hinzugefügt (z. B. in Thunderbird), bleibt sie aktuell.",
                )
                .color(SOFT),
            );
            if ui.button("Adresse kopieren").clicked() {
                // Windows: C:\Ordner wird zu file:///C:/Ordner
                let pfad = pfad.display().to_string().replace('\\', "/");
                let trenner = if pfad.starts_with('/') { "" } else { "/" };
                ui.ctx()
                    .copy_text(format!("file://{trenner}{pfad}").replace(' ', "%20"));
                kopiert = true;
            }
        });
        if kopiert {
            self.hinweis("Adresse der Kalenderdatei kopiert.");
        }
    }
}

fn anzahl(noten: &Fachnoten) -> String {
    match noten.leistungen.len() {
        1 => "1 Note".into(),
        n => format!("{n} Noten"),
    }
}

/// Vorschlag, den man immer ändern kann: Schularbeiten zählen meist doppelt.
fn gewicht_von(art: Art) -> u32 {
    if art == Art::Schularbeit {
        2
    } else {
        1
    }
}

fn gewicht_wahl(ui: &mut Ui, gewicht: &mut u32) -> bool {
    let vorher = *gewicht;
    for n in 1..=3 {
        if auswahl(ui, &format!("{n}×"), *gewicht == n) {
            *gewicht = n;
        }
    }
    *gewicht != vorher
}

fn fach_kachel(ui: &mut Ui, kurz: &str, lang: &str, note: Option<u8>, aktiv: bool) -> bool {
    let (rect, r) = ui.allocate_exact_size(egui::vec2(116.0, 48.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, aktiv, lang));
    let p = ui.painter();
    p.rect_filled(
        rect,
        12.0,
        if aktiv || r.hovered() || r.has_focus() {
            CARD2
        } else {
            CARD
        },
    );
    p.rect_stroke(
        rect.shrink(0.5),
        12.0,
        Stroke::new(
            if aktiv { 2.0_f32 } else { 1.0_f32 },
            if aktiv { ACCENT } else { BORDER },
        ),
    );
    noten_kreis(ui, rect.left_center() + egui::vec2(24.0, 0.0), 14.0, note);
    let schrift = if kurz.chars().count() > 6 { 12.0 } else { 15.0 };
    ui.painter().with_clip_rect(rect.shrink(4.0)).text(
        rect.left_center() + egui::vec2(46.0, 0.0),
        Align2::LEFT_CENTER,
        kurz,
        FontId::proportional(schrift),
        TEXT,
    );
    r.on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(lang)
        .clicked()
}

/// Karte mit einer großen Aussage. Gibt true zurück, wenn sie angeklickt wurde.
fn grosse_karte(
    ui: &mut Ui,
    kopf: &str,
    gross: &str,
    klein: &str,
    warnung: Option<&str>,
    farbe: Color32,
) -> bool {
    let r = Frame::none()
        .fill(CARD)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .rounding(14.0)
        .inner_margin(Margin::same(16.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_min_height(if schmal(ui.ctx()) { 0.0 } else { 104.0 });
            ui.label(RichText::new(kopf).size(13.5).color(MUTED));
            ui.label(RichText::new(gross).size(21.0).strong());
            if !klein.is_empty() {
                ui.label(RichText::new(klein).color(SOFT));
            }
            if let Some(w) = warnung {
                ui.label(RichText::new(w).color(farbe));
            }
        })
        .response
        .rect;
    klickbar(ui, r, ui.id().with(kopf), kopf).clicked()
}

fn aenderung_zeile(ui: &mut Ui, a: &schule::Aenderung) {
    let (name, farbe) = match a.wechsel {
        Wechsel::Entfall if a.text == "verlegt" => ("Verlegt", AMBER),
        Wechsel::Entfall => ("Entfall", RED),
        Wechsel::Raum => ("Raum", ACCENT),
        Wechsel::Vertretung => ("Vertretung", AMBER),
        Wechsel::Statt => ("Tausch", AMBER),
        Wechsel::Zusatz => ("Zusätzlich", GREEN),
    };
    ui.horizontal_wrapped(|ui| {
        chip(ui, name, farbe, farbe.gamma_multiply(0.14));
        ui.label(RichText::new(&a.fach).strong());
        let zusatz = match a.wechsel {
            Wechsel::Entfall => String::new(),
            _ => format!(" · {}", a.text),
        };
        ui.label(
            RichText::new(format!(
                "{}, {}–{}{zusatz}",
                datum_kurz(a.datum),
                zeit(a.start),
                zeit(a.ende)
            ))
            .color(SOFT),
        );
    });
}
