//! My position and walking directions in the app: Locate me (Ctrl+L) asks
//! the device, Directions (Ctrl+D) routes offline on an .osm.pbf extract.
//! The prepared graph stays in memory, so the second route is instant.
use super::{GisCraftApp, IngestBatch};
use giscraft_core::position::{self, Fix};
use giscraft_core::routing::{Graph, Profile};
use giscraft_store as store;
use std::sync::{Arc, Mutex};

/// The graph in memory and the extract it came from.
pub(crate) type GraphSlot = Arc<Mutex<Option<(String, Arc<Graph>)>>>;

impl GisCraftApp {
    pub(crate) fn open_directions(&mut self) {
        self.dialog = super::dialogs::Dialog::Directions {
            from: "here".to_string(),
            to: String::new(),
            pbf: self.routing_pbf.clone(),
            mode: Profile::Foot,
        };
    }

    /// Ask the device for its position on a worker thread.
    pub(crate) fn locate_me(&mut self) {
        if self.here_rx.is_some() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        self.here_rx = Some(rx);
        self.push_log("locating ...".to_string());
        std::thread::spawn(move || {
            let _ = tx.send(position::device_fix(20).map_err(|e| e.to_string()));
        });
    }

    /// Set the position by hand (typed or the map centre).
    pub(crate) fn set_here(&mut self, lng: f64, lat: f64, source: &str) {
        match Fix::manual(lng, lat, source) {
            Ok(f) => {
                self.push_log(format!("my position: {}", f.label()));
                self.here = Some(f);
            }
            Err(e) => self.push_log(e.to_string()),
        }
    }

    pub(crate) fn poll_here(&mut self) {
        let done = self.here_rx.as_ref().and_then(|rx| rx.try_recv().ok());
        if let Some(result) = done {
            self.here_rx = None;
            match result {
                Ok(f) => {
                    self.push_log(format!("my position: {}", f.label()));
                    self.center_lng = f.lng;
                    self.center_lat = f.lat;
                    self.zoom = self.zoom.max(15.0);
                    self.here = Some(f);
                }
                Err(e) => self.push_log(format!("locate failed: {e}")),
            }
        }
    }

    /// Blue dot with the accuracy circle.
    pub(crate) fn paint_here(&self, painter: &egui::Painter, rect: egui::Rect) {
        let Some(f) = self.here.as_ref() else {
            return;
        };
        let pos = super::project(
            f.lng,
            f.lat,
            self.center_lng,
            self.center_lat,
            self.zoom,
            &rect,
        );
        if !rect.contains(pos) {
            return;
        }
        let blue = egui::Color32::from_rgb(0x1e, 0x88, 0xff);
        if let Some(acc) = f.accuracy_m {
            let mpp = giscraft_core::tiles::meters_per_pixel(f.lat, self.zoom);
            let r = (acc / mpp.max(1e-6)) as f32;
            if r > 8.0 && r < 4000.0 {
                painter.circle(
                    pos,
                    r,
                    egui::Color32::from_rgba_unmultiplied(0x1e, 0x88, 0xff, 40),
                    egui::Stroke::new(1.0, blue),
                );
            }
        }
        painter.circle(pos, 7.0, blue, egui::Stroke::new(2.5, egui::Color32::WHITE));
    }

    /// Route on a worker thread; the result arrives as a layer through
    /// poll_pending (and is fitted). Returns false when the input is unusable.
    pub(crate) fn run_route(
        &mut self,
        from: String,
        to: String,
        pbf: String,
        mode: Profile,
    ) -> bool {
        if to.trim().is_empty() {
            self.push_log("where to? type a place, 'lat, lng' or 'here'".to_string());
            return false;
        }
        if !std::path::Path::new(&pbf).is_file() {
            self.push_log(format!(
                "no extract at '{pbf}': choose a .osm.pbf (e.g. from download.geofabrik.de)"
            ));
            return false;
        }
        let from_is_here = giscraft_core::navigate::is_here(&from);
        if from_is_here && self.here.is_none() {
            self.push_log("no position yet: Locate me (Ctrl+L), or type the start".to_string());
            return false;
        }
        let here = self.here.clone();
        let slot = self.walk_graph.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        self.pending = Some(rx);
        self.push_log(format!(
            "route to {to} ... (the first route in an area prepares the map data, about a minute)"
        ));
        std::thread::spawn(move || {
            let out: Result<IngestBatch, String> = (|| {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| e.to_string())?;
                let (a, b) = rt
                    .block_on(giscraft_core::navigate::resolve_trip(
                        &from,
                        &to,
                        here.as_ref(),
                    ))
                    .map_err(|e| e.to_string())?;
                let need = giscraft_core::routing::area_for((a.lng, a.lat), (b.lng, b.lat))
                    .map_err(|e| e.to_string())?;
                let in_memory = slot.lock().ok().and_then(|g| {
                    g.as_ref()
                        .filter(|(p, g)| *p == pbf && g.profile() == mode && g.covers(&need))
                        .map(|(_, g)| g.clone())
                });
                let graph = match in_memory {
                    Some(g) => g,
                    None => {
                        let (g, _) =
                            Graph::open_covering(std::path::Path::new(&pbf), Some(need), mode)
                                .map_err(|e| e.to_string())?;
                        let g = Arc::new(g);
                        if let Ok(mut s) = slot.lock() {
                            *s = Some((pbf.clone(), g.clone()));
                        }
                        g
                    }
                };
                let r = graph
                    .route((a.lng, a.lat), (b.lng, b.lat))
                    .map_err(|e| e.to_string())?;
                let summary = giscraft_core::routing::describe(&r);
                let features = giscraft_core::navigate::route_features(&r, &a, &b)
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
                    .collect();
                Ok(IngestBatch {
                    layer_id: "route".to_string(),
                    layer_name: format!("To {}: {summary}", b.label),
                    features,
                })
            })();
            let _ = tx.send(out);
        });
        true
    }
}
