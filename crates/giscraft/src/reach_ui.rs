//! How far can I get (Ctrl+R): the dialog and its worker. The result is the
//! `reach` layer, one colour per time limit.
use super::dialogs::Dialog;
use super::{store, GisCraftApp, IngestBatch};
use crate::{tr, trf};
use eframe::egui;
use giscraft_core::reach;
use giscraft_core::routing::Profile;
use giscraft_core::transit;

/// What the dialog asks for.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Ask {
    pub from: String,
    pub minutes: String,
    pub mode: Profile,
    /// Public transport instead of `mode`.
    pub transit: bool,
    pub pbf: String,
    pub gtfs: String,
    /// "HH:MM"; empty: now.
    pub depart: String,
}

/// What a click in the dialog wants.
#[derive(Default)]
struct Clicks {
    go: bool,
    cancel: bool,
    locate: bool,
    centre: bool,
}

fn file_row(ui: &mut egui::Ui, label: String, path: &mut String, kind: &str, ext: &str) {
    let l = ui.label(label);
    ui.horizontal(|ui| {
        ui.text_edit_singleline(path).labelled_by(l.id);
        if ui.button(tr("Browse...")).clicked() {
            if let Some(p) = rfd::FileDialog::new().add_filter(kind, &[ext]).pick_file() {
                *path = p.to_string_lossy().to_string();
            }
        }
    });
}

impl GisCraftApp {
    pub(crate) fn open_reach(&mut self) {
        self.dialog = Dialog::Reach(Ask {
            from: self.place_to_start(),
            minutes: "10, 20, 30".to_string(),
            mode: Profile::Foot,
            transit: false,
            pbf: self.routing_pbf.clone(),
            gtfs: self.transit_gtfs.clone(),
            depart: String::new(),
        });
    }

    /// Returns false when the dialog is done.
    pub(crate) fn reach_dialog(&mut self, ctx: &egui::Context, ask: &mut Ask) -> bool {
        let mut c = Clicks::default();
        let here = self
            .here
            .as_ref()
            .map_or_else(|| tr("not set"), |f| f.label());
        egui::Window::new(tr("How far can I get?")).show(ctx, |ui| {
            ui.label(trf(
                "My position: {here_label}",
                &[("here_label", here.as_str())],
            ));
            ui.horizontal(|ui| {
                c.locate = ui.button(tr("Locate me (Ctrl+L)")).clicked();
                c.centre = ui.button(tr("Use map centre")).clicked();
            });
            let l = ui.label(tr("From (here, a place, or lat, lng):"));
            ui.text_edit_singleline(&mut ask.from).labelled_by(l.id);
            let l = ui.label(tr("Minutes (one time, or several like 10, 20, 30):"));
            ui.text_edit_singleline(&mut ask.minutes).labelled_by(l.id);
            ui.horizontal(|ui| {
                ui.label(tr("By:"));
                for (p, label) in [
                    (Profile::Foot, tr("Walk")),
                    (Profile::Bike, tr("Bike")),
                    (Profile::Car, tr("Car")),
                ] {
                    if ui.radio(!ask.transit && ask.mode == p, label).clicked() {
                        ask.mode = p;
                        ask.transit = false;
                    }
                }
                if ui.radio(ask.transit, tr("Train / bus")).clicked() {
                    ask.transit = true;
                }
            });
            if ask.transit {
                file_row(
                    ui,
                    tr("Timetable (GTFS zip, e.g. Toei-Train-GTFS.zip):"),
                    &mut ask.gtfs,
                    "GTFS",
                    "zip",
                );
                let l = ui.label(tr("Leave at (HH:MM, empty: now):"));
                ui.text_edit_singleline(&mut ask.depart).labelled_by(l.id);
            }
            file_row(
                ui,
                if ask.transit {
                    tr("Map data for the walks (.osm.pbf, optional):")
                } else {
                    tr("Map data (.osm.pbf; the first route prepares it, later ones are instant):")
                },
                &mut ask.pbf,
                "OSM PBF",
                "pbf",
            );
            if !std::path::Path::new(ask.pbf.trim()).is_file() {
                if let Some(file) = self.region_download(ui) {
                    ask.pbf = file;
                }
            }
            ui.horizontal(|ui| {
                c.go = ui.button(tr("Show the area")).clicked();
                c.cancel = ui.button(tr("Cancel")).clicked();
            });
        });
        if c.locate {
            ask.from = "here".to_string();
            self.locate_me();
        }
        if c.centre {
            ask.from = format!("{:.5}, {:.5}", self.center_lat, self.center_lng);
        }
        !(c.cancel || (c.go && self.run_reach(ask.clone())))
    }

    /// Work out the areas on a worker thread; they arrive as the `reach`
    /// layer through poll_pending. Returns false on unusable input.
    pub(crate) fn run_reach(&mut self, ask: Ask) -> bool {
        let pbf = ask.pbf.trim().to_string();
        let gtfs = ask.gtfs.trim().to_string();
        let minutes = match reach::parse_minutes(&ask.minutes) {
            Ok(m) => m,
            Err(e) => {
                self.push_log(format!("reach failed: {e}"));
                return false;
            }
        };
        let has_pbf = std::path::Path::new(&pbf).is_file();
        if !has_pbf && (!ask.transit || !pbf.is_empty()) {
            self.push_log(format!(
                "no extract at '{pbf}': choose a .osm.pbf (e.g. from download.geofabrik.de)"
            ));
            return false;
        }
        if ask.transit {
            let feeds = transit::split_feeds(&gtfs);
            if feeds.is_empty() || feeds.iter().any(|f| !f.exists()) {
                self.push_log(format!("no timetable at '{gtfs}': choose a GTFS zip"));
                return false;
            }
        }
        let depart = ask.depart.trim().to_string();
        if !depart.is_empty() && transit::parse_hhmm(&depart).is_none() {
            self.push_log(format!("leave at must be HH:MM, not '{depart}'"));
            return false;
        }
        let from = ask.from.trim().to_string();
        if giscraft_core::navigate::is_here(&from) && self.here.is_none() {
            self.push_log("no position yet: Locate me (Ctrl+L), or type the start".to_string());
            return false;
        }
        self.routing_pbf = pbf.clone();
        if ask.transit {
            self.transit_gtfs = gtfs.clone();
        }
        self.remember_files();
        let here = self.here.clone();
        let graphs = self.walk_graph.clone();
        let nets = self.transit_net.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        self.pending = Some(rx);
        self.push_log(format!(
            "how far from {from} in {} min ... (a new area is prepared first, about a minute)",
            ask.minutes.trim()
        ));
        std::thread::spawn(move || {
            let out: Result<IngestBatch, String> = (|| {
                let s = |e: giscraft_core::error::GisError| e.to_string();
                let start = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| e.to_string())?
                    .block_on(giscraft_core::navigate::resolve(&from, here.as_ref()))
                    .map_err(s)?;
                let at = (start.lng, start.lat);
                let r = if ask.transit {
                    let (net, now_s) = crate::locate::load_net(&nets, &gtfs)?;
                    let leave = transit::parse_hhmm(&depart).unwrap_or(now_s);
                    let (stops, need) =
                        reach::transit_stops(&net, at, leave, &minutes).map_err(s)?;
                    let streets = need.filter(|_| has_pbf).and_then(|need| {
                        crate::locate::load_graph(&graphs, &pbf, need, Profile::Foot).ok()
                    });
                    reach::by_transit(at, &stops, &minutes, streets.as_deref()).map_err(s)?
                } else {
                    let need = reach::area_needed(at, &minutes, ask.mode).map_err(s)?;
                    let g = crate::locate::load_graph(&graphs, &pbf, need, ask.mode)?;
                    reach::by_street(&g, at, &minutes).map_err(s)?
                };
                Ok(IngestBatch {
                    layer_id: reach::LAYER.to_string(),
                    layer_name: format!("{}, {}", start.label, reach::describe(&r)),
                    source: format!("route:reach:{}", r.mode),
                    features: reach::features(&r, &start)
                        .into_iter()
                        .map(|f| store::StoredFeature {
                            layer_id: String::new(),
                            name: f.name,
                            kind: f.kind,
                            lng: f.lng,
                            lat: f.lat,
                            geom_json: f.geom_json,
                            props: f.props,
                        })
                        .collect(),
                })
            })();
            let _ = tx.send(out);
        });
        true
    }
}
