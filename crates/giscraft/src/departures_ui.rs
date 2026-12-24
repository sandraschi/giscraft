//! Departures nearby (Ctrl+Shift+D): the next trains and buses from stops
//! around a place, counting down. Vienna has live times (when online),
//! elsewhere the board shows timetable times. It leaves out what can no
//! longer be reached on foot.
use super::GisCraftApp;
use crate::{tr, trf};
use eframe::egui::{self, Color32, RichText};
use giscraft_core::transit::{self, DayNote, Departure};
use std::time::{Duration, Instant};

/// The board looks up the timetable again this often.
const REFRESH: Duration = Duration::from_secs(60);
/// Departures fetched and shown.
const FETCH: usize = 80;
const SHOWN: usize = 14;
const RADII: [(f64, &str); 3] = [(300.0, "300 m"), (500.0, "500 m"), (1000.0, "1 km")];

/// One lookup: what leaves, around where, and the clock at the feed's place.
pub(crate) struct Fresh {
    pub label: String,
    pub at: (f64, f64),
    /// Seconds of the service day when it was looked up.
    pub now_s: u32,
    pub asof: Instant,
    pub rows: Vec<Departure>,
    /// The timetable does not cover today.
    pub note: Option<DayNote>,
    /// Some rows carry live times.
    pub live: bool,
    /// Live times exist here but could not be fetched.
    pub no_live: bool,
}

type Lookup = Result<Fresh, String>;

pub(crate) struct Board {
    pub open: bool,
    pub place: String,
    pub radius_m: f64,
    pub fresh: Option<Fresh>,
    /// Ask for live times where they exist.
    pub want_live: bool,
    error: Option<String>,
    rx: Option<std::sync::mpsc::Receiver<Lookup>>,
}

impl Default for Board {
    fn default() -> Self {
        Self {
            open: false,
            place: String::new(),
            radius_m: 500.0,
            fresh: None,
            want_live: true,
            error: None,
            rx: None,
        }
    }
}

enum Act {
    Look,
    Locate,
    Centre,
    Fly((f64, f64), String),
}

/// Rows still to come and reachable on foot, with minutes to go.
pub(crate) fn coming(f: &Fresh, now_s: u32) -> Vec<(&Departure, u32)> {
    f.rows
        .iter()
        .filter(|d| d.depart_s >= now_s + d.walk_s)
        .take(SHOWN)
        .map(|d| (d, (d.depart_s - now_s) / 60))
        .collect()
}

fn hex(c: &str) -> Option<Color32> {
    let v = u32::from_str_radix(c.strip_prefix('#')?, 16).ok()?;
    Some(Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

/// Black or white, whichever reads better on `bg`.
fn ink(bg: Color32) -> Color32 {
    let lum = 0.299 * f32::from(bg.r()) + 0.587 * f32::from(bg.g()) + 0.114 * f32::from(bg.b());
    if lum > 140.0 {
        Color32::BLACK
    } else {
        Color32::WHITE
    }
}

/// "2 min late", or that only the timetable time is known.
fn punctual(d: &Departure) -> String {
    match d.delay_s {
        None => tr("Timetable time"),
        Some(s) if s >= 60 => trf("{n} min late", &[("n", (s / 60).to_string().as_str())]),
        Some(s) if s <= -60 => trf("{n} min early", &[("n", (-s / 60).to_string().as_str())]),
        Some(_) => tr("on time"),
    }
}

fn line_badge(ui: &mut egui::Ui, d: &Departure) {
    let bg = d
        .color
        .as_deref()
        .and_then(hex)
        .unwrap_or(ui.visuals().selection.bg_fill);
    egui::Frame::new()
        .fill(bg)
        .corner_radius(5.0)
        .inner_margin(egui::Margin::symmetric(7, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(&d.line).strong().color(ink(bg)));
        });
}

impl GisCraftApp {
    /// "here" when the position is known, else the map centre.
    pub(crate) fn place_to_start(&self) -> String {
        if self.here.is_some() {
            "here".to_string()
        } else {
            format!("{:.5}, {:.5}", self.center_lat, self.center_lng)
        }
    }

    pub(crate) fn toggle_departures(&mut self) {
        self.departures.open = !self.departures.open;
        if self.departures.open {
            self.departures.place = self.place_to_start();
            self.departures.fresh = None;
            if !self.transit_gtfs.trim().is_empty() {
                self.look_up_departures();
            }
        }
    }

    pub(crate) fn look_up_departures(&mut self) {
        if self.departures.rx.is_some() {
            return;
        }
        self.departures.error = None;
        let gtfs = self.transit_gtfs.trim().to_string();
        let place = self.departures.place.trim().to_string();
        if giscraft_core::navigate::is_here(&place) && self.here.is_none() {
            self.departures.error = Some(tr(
                "No position yet: use Locate me, the map centre, or type a place.",
            ));
            return;
        }
        // A refresh for the same place needs no new place search.
        let known = self
            .departures
            .fresh
            .as_ref()
            .map(|f| (f.at, f.label.clone()));
        let here = self.here.clone();
        let radius_m = self.departures.radius_m;
        let live = self.departures.want_live;
        let slot = self.transit_net.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        self.departures.rx = Some(rx);
        std::thread::spawn(move || {
            let out: Lookup = (|| {
                let (net, now_s) = crate::locate::load_net(&slot, &gtfs)?;
                let (at, label) = match known {
                    Some(k) => k,
                    None => {
                        let r = tokio::runtime::Builder::new_current_thread()
                            .enable_all()
                            .build()
                            .map_err(|e| e.to_string())?
                            .block_on(giscraft_core::navigate::resolve(&place, here.as_ref()))
                            .map_err(|e| e.to_string())?;
                        ((r.lng, r.lat), r.label)
                    }
                };
                let b = giscraft_core::live::departures(&net, at, radius_m, now_s, FETCH, live);
                Ok(Fresh {
                    note: net.day_note(),
                    live: b.live,
                    no_live: b.trouble.is_some(),
                    rows: b.rows,
                    label,
                    at,
                    now_s,
                    asof: Instant::now(),
                })
            })();
            let _ = tx.send(out);
        });
    }

    fn poll_departures(&mut self) {
        let done = self
            .departures
            .rx
            .as_ref()
            .and_then(|rx| match rx.try_recv() {
                Ok(r) => Some(r),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(e) => Some(Err(e.to_string())),
            });
        match done {
            Some(Ok(f)) => {
                self.departures.rx = None;
                self.departures.fresh = Some(f);
                self.remember_files();
            }
            Some(Err(e)) => {
                self.departures.rx = None;
                self.departures.error = Some(e);
            }
            None => {}
        }
    }

    /// The departures window; called every frame.
    pub(crate) fn departures_window(&mut self, ctx: &egui::Context) {
        self.poll_departures();
        if !self.departures.open {
            return;
        }
        let stale = self
            .departures
            .fresh
            .as_ref()
            .is_some_and(|f| f.asof.elapsed() >= REFRESH);
        if stale && self.departures.error.is_none() {
            self.look_up_departures();
        }
        ctx.request_repaint_after(Duration::from_millis(if self.departures.rx.is_some() {
            200
        } else {
            5_000
        }));
        let mut open = true;
        let mut act = None;
        egui::Window::new(tr("Departures nearby"))
            .open(&mut open)
            .default_width(560.0)
            .show(ctx, |ui| {
                self.departures_body(ui, &mut act);
            });
        self.departures.open = open;
        match act {
            Some(Act::Look) => {
                self.departures.fresh = None;
                self.look_up_departures();
            }
            Some(Act::Locate) => {
                self.departures.place = "here".to_string();
                self.departures.fresh = None;
                self.locate_me();
            }
            Some(Act::Centre) => {
                self.departures.place = format!("{:.5}, {:.5}", self.center_lat, self.center_lng);
                self.departures.fresh = None;
                self.look_up_departures();
            }
            Some(Act::Fly((lng, lat), name)) => self.jump_view(lat, lng, 17.0, &name),
            None => {}
        }
    }

    fn departures_body(&mut self, ui: &mut egui::Ui, act: &mut Option<Act>) {
        let no_feed = self.transit_gtfs.trim().is_empty();
        let l = ui.label(tr("Near (here, a place, or lat, lng):"));
        ui.horizontal_wrapped(|ui| {
            let r = ui
                .add(egui::TextEdit::singleline(&mut self.departures.place).desired_width(200.0))
                .labelled_by(l.id);
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.button(tr("Show")).clicked() || enter {
                *act = Some(Act::Look);
            }
            if ui.button(tr("Locate me (Ctrl+L)")).clicked() {
                *act = Some(Act::Locate);
            }
            if ui.button(tr("Use map centre")).clicked() {
                *act = Some(Act::Centre);
            }
        });
        ui.horizontal(|ui| {
            ui.label(tr("Stops within:"));
            for (m, label) in RADII {
                if ui.radio(self.departures.radius_m == m, label).clicked() {
                    self.departures.radius_m = m;
                    *act = Some(Act::Look);
                }
            }
        });
        egui::CollapsingHeader::new(tr("Timetable"))
            .id_salt("departures_timetable")
            .default_open(no_feed)
            .show(ui, |ui| {
                let l = ui.label(tr("Timetable (GTFS zip, e.g. Toei-Train-GTFS.zip):"));
                ui.horizontal(|ui| {
                    ui.text_edit_singleline(&mut self.transit_gtfs)
                        .labelled_by(l.id);
                    if ui.button(tr("Browse...")).clicked() {
                        if let Some(p) = rfd::FileDialog::new()
                            .add_filter("GTFS", &["zip"])
                            .pick_file()
                        {
                            self.transit_gtfs = p.to_string_lossy().to_string();
                            *act = Some(Act::Look);
                        }
                    }
                });
                if self.timetable_download(ui) {
                    *act = Some(Act::Look);
                }
                let mut live = self.departures.want_live;
                if ui
                    .checkbox(&mut live, tr("Live times from the internet (Vienna)"))
                    .changed()
                {
                    self.departures.want_live = live;
                    *act = Some(Act::Look);
                }
            });
        ui.separator();
        if no_feed {
            ui.label(tr("Choose or download a timetable to see departures."));
            return;
        }
        if let Some(e) = &self.departures.error {
            ui.colored_label(ui.visuals().error_fg_color, e);
            return;
        }
        let Some(f) = &self.departures.fresh else {
            if self.departures.rx.is_some() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tr("Looking up departures..."));
                });
            }
            return;
        };
        let now_s = f
            .now_s
            .saturating_add(u32::try_from(f.asof.elapsed().as_secs()).unwrap_or(0));
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(transit::hhmm(now_s % 86_400))
                    .size(20.0)
                    .strong(),
            );
            ui.label(RichText::new(&f.label).strong());
        });
        if let Some(n) = &f.note {
            let text = match n {
                DayNote::Ended(d) => trf(
                    "This timetable ended on {date}. Get the current one under Timetable.",
                    &[("date", d.to_string().as_str())],
                ),
                DayNote::Starts(d) => trf(
                    "This timetable only starts on {date}.",
                    &[("date", d.to_string().as_str())],
                ),
                DayNote::Empty => tr("This timetable has no departures at all."),
            };
            ui.label(
                RichText::new(text)
                    .strong()
                    .color(ui.visuals().warn_fg_color),
            );
        }
        let rows = coming(f, now_s);
        if rows.is_empty() && f.note.is_some() {
            return;
        }
        if rows.is_empty() {
            ui.label(tr(
                "Nothing you can reach leaves soon. Try a wider distance or another place.",
            ));
            return;
        }
        egui::Grid::new("departures")
            .num_columns(4)
            .striped(true)
            .spacing([14.0, 7.0])
            .show(ui, |ui| {
                for (d, minutes) in rows {
                    let wait = if minutes == 0 {
                        tr("now")
                    } else {
                        trf("in {n} min", &[("n", minutes.to_string().as_str())])
                    };
                    ui.label(
                        RichText::new(format!("{}  {wait}", transit::hhmm(d.depart_s % 86_400)))
                            .strong(),
                    )
                    .on_hover_text(punctual(d));
                    line_badge(ui, d);
                    ui.horizontal(|ui| {
                        ui.label(&d.toward);
                        if d.delay_s.is_some_and(|s| s >= 60) {
                            ui.label(
                                RichText::new(punctual(d))
                                    .strong()
                                    .color(ui.visuals().warn_fg_color),
                            );
                        }
                    });
                    ui.horizontal(|ui| {
                        if ui
                            .link(&d.stop)
                            .on_hover_text(tr("Show on the map"))
                            .clicked()
                        {
                            *act = Some(Act::Fly(d.stop_at, d.stop.clone()));
                        }
                        ui.label(trf(
                            "{n} min walk",
                            &[("n", d.walk_s.div_ceil(60).max(1).to_string().as_str())],
                        ));
                    });
                    ui.end_row();
                }
            });
        ui.add_space(4.0);
        if f.live {
            ui.label(trf(
                "Live times: {source}",
                &[("source", giscraft_core::live::CREDIT)],
            ));
        } else if f.no_live {
            ui.label(tr(
                "Live times cannot be reached; these are timetable times.",
            ));
        } else {
            ui.label(tr("Timetable times, without live delays."));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dep(line: &str, depart_s: u32, walk_s: u32) -> Departure {
        Departure {
            line: line.to_string(),
            color: None,
            toward: String::new(),
            stop: String::new(),
            stop_id: String::new(),
            stop_at: (0.0, 0.0),
            meters: 0.0,
            walk_s,
            depart_s,
            delay_s: None,
        }
    }

    #[test]
    fn only_what_can_still_be_caught() {
        let f = Fresh {
            label: String::new(),
            note: None,
            live: false,
            no_live: false,
            at: (0.0, 0.0),
            now_s: 1000,
            asof: Instant::now(),
            rows: vec![
                dep("gone", 900, 0),
                dep("too far", 1100, 200),
                dep("now", 1030, 20),
                dep("later", 1600, 200),
            ],
        };
        let got: Vec<(&str, u32)> = coming(&f, 1000)
            .iter()
            .map(|(d, m)| (d.line.as_str(), *m))
            .collect();
        assert_eq!(got, [("now", 0), ("later", 10)]);
    }

    #[test]
    fn delays_in_words() {
        let mut d = dep("U6", 1000, 0);
        let mut say = |s| {
            d.delay_s = s;
            punctual(&d)
        };
        assert_eq!(say(None), "Timetable time");
        assert_eq!(say(Some(150)), "2 min late");
        assert_eq!(say(Some(-59)), "on time");
        assert_eq!(say(Some(-130)), "2 min early");
    }

    #[test]
    fn badge_text_contrasts() {
        assert_eq!(hex("#F18C2C").map(ink), Some(Color32::BLACK));
        assert_eq!(hex("#0067B0").map(ink), Some(Color32::WHITE));
        assert_eq!(hex("red"), None);
    }
}
