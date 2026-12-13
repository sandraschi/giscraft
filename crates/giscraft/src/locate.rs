//! My position and walking directions in the app: Locate me (Ctrl+L) asks
//! the device, Directions (Ctrl+D) routes offline on an .osm.pbf extract.
//! The prepared graph stays in memory, so the second route is instant.
use super::{GisCraftApp, IngestBatch};
use giscraft_core::position::{self, Fix};
use giscraft_core::routing::{Graph, Profile};
use giscraft_store as store;
use std::sync::{Arc, Mutex};

/// Follow me refreshes the position this often (seconds).
pub(crate) const FOLLOW_EVERY_S: u64 = 10;
/// Further than this from the route line (or the fix's accuracy, if worse) is off route.
const OFF_ROUTE_M: f64 = 50.0;
/// Closer than this to the end counts as arrived.
const ARRIVED_M: f64 = 30.0;

/// The timetable in memory: feed path, service date, prepared net.
pub(crate) type TransitSlot =
    Arc<Mutex<Option<(String, String, Arc<giscraft_core::transit::TransitNet>)>>>;

/// The graph in memory and the extract it came from.
pub(crate) type GraphSlot = Arc<Mutex<Option<(String, Arc<Graph>)>>>;

impl GisCraftApp {
    pub(crate) fn open_directions(&mut self) {
        self.dialog = super::dialogs::Dialog::Directions {
            from: "here".to_string(),
            to: String::new(),
            pbf: self.routing_pbf.clone(),
            mode: Profile::Foot,
            transit: false,
            gtfs: self.transit_gtfs.clone(),
            depart: String::new(),
        };
    }

    /// Follow me (Ctrl+Shift+L): refresh the position every
    /// `FOLLOW_EVERY_S` seconds and keep it in view; with a route on the map
    /// the canvas shows what is left of it.
    pub(crate) fn toggle_follow(&mut self) {
        self.follow = !self.follow;
        self.locate_failing = false;
        if self.follow {
            self.push_log(format!("follow me: on (position every {FOLLOW_EVERY_S} s)"));
            self.locate_me();
        } else {
            self.push_log("follow me: off".to_string());
        }
    }

    /// Called every frame: start the next fix when one is due.
    pub(crate) fn follow_tick(&mut self, ctx: &egui::Context) {
        if !self.follow {
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_secs(1));
        let due = self
            .last_locate
            .is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(FOLLOW_EVERY_S));
        if due && self.here_rx.is_none() {
            self.locate_me();
        }
    }

    /// Ask the device for its position on a worker thread.
    pub(crate) fn locate_me(&mut self) {
        if self.here_rx.is_some() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        self.here_rx = Some(rx);
        self.last_locate = Some(std::time::Instant::now());
        if !self.follow {
            self.push_log("locating ...".to_string());
        }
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
                    if !self.follow {
                        self.push_log(format!("my position: {}", f.label()));
                        self.zoom = self.zoom.max(15.0);
                    }
                    self.center_lng = f.lng;
                    self.center_lat = f.lat;
                    self.here = Some(f);
                    self.locate_failing = false;
                }
                Err(e) => {
                    // While following, a lost fix is logged once, not every few seconds.
                    if !self.locate_failing {
                        self.push_log(format!("locate failed: {e}"));
                    }
                    self.locate_failing = self.follow;
                }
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
        if self.follow {
            if let Some((kind, text, sub)) = self.route_nav(f) {
                crate::look::nav_card(
                    painter,
                    rect,
                    &self.skin.palette(),
                    kind,
                    &text,
                    sub.as_deref(),
                );
            }
        }
    }

    /// The navigation card: kind, headline and an arrival clock time.
    pub(crate) fn route_nav(
        &self,
        f: &Fix,
    ) -> Option<(crate::look::NavKind, String, Option<String>)> {
        use crate::look::NavKind;
        let text = self.route_status(f)?;
        let feat = self.features.iter().find(|x| {
            x.layer_id == "route"
                && x.geom_json
                    .as_deref()
                    .is_some_and(|g| g.contains("LineString"))
        })?;
        let geom: serde_json::Value = serde_json::from_str(feat.geom_json.as_deref()?).ok()?;
        let line: Vec<(f64, f64)> = geom
            .get("coordinates")?
            .as_array()?
            .iter()
            .filter_map(|c| Some((c.get(0)?.as_f64()?, c.get(1)?.as_f64()?)))
            .collect();
        let props: serde_json::Value =
            serde_json::from_str(feat.props.as_deref().unwrap_or("{}")).ok()?;
        let p = giscraft_core::navigate::progress(&line, (f.lng, f.lat))?;
        if p.off_m > OFF_ROUTE_M.max(f.accuracy_m.unwrap_or(0.0)) {
            return Some((NavKind::OffRoute, text, None));
        }
        if p.left_m < ARRIVED_M {
            return Some((NavKind::Arrived, text, None));
        }
        let total_m = props.get("meters").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let total_min = props.get("minutes").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let sub = (total_m > 0.0 && total_min > 0.0)
            .then(|| clock_in(total_min * p.left_m / total_m))
            .flatten()
            .map(|t| crate::trf("Arrive about {time}", &[("time", t.as_str())]));
        Some((NavKind::OnRoute, text, sub))
    }

    /// "1.2 km to Ueno Zoo, about 15 min" (or off route) for the route layer.
    pub(crate) fn route_status(&self, f: &Fix) -> Option<String> {
        let feat = self.features.iter().find(|x| {
            x.layer_id == "route"
                && x.geom_json
                    .as_deref()
                    .is_some_and(|g| g.contains("LineString"))
        })?;
        let geom: serde_json::Value = serde_json::from_str(feat.geom_json.as_deref()?).ok()?;
        let line: Vec<(f64, f64)> = geom
            .get("coordinates")?
            .as_array()?
            .iter()
            .filter_map(|c| Some((c.get(0)?.as_f64()?, c.get(1)?.as_f64()?)))
            .collect();
        let props: serde_json::Value =
            serde_json::from_str(feat.props.as_deref().unwrap_or("{}")).ok()?;
        let to = props
            .get("to")
            .and_then(|v| v.as_str())
            .unwrap_or("destination");
        let p = giscraft_core::navigate::progress(&line, (f.lng, f.lat))?;
        if p.off_m > OFF_ROUTE_M.max(f.accuracy_m.unwrap_or(0.0)) {
            return Some(crate::trf(
                "Off route by {off_m} m (Ctrl+D to route again)",
                &[("off_m", format!("{:.0}", p.off_m).as_str())],
            ));
        }
        if p.left_m < ARRIVED_M {
            return Some(crate::trf(
                "Arrived at {to}",
                &[("to", to.to_string().as_str())],
            ));
        }
        let left = if p.left_m >= 1000.0 {
            format!("{:.1} km", p.left_m / 1000.0)
        } else {
            format!("{:.0} m", p.left_m)
        };
        let total_m = props.get("meters").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let total_min = props.get("minutes").and_then(|v| v.as_f64()).unwrap_or(0.0);
        if total_m > 0.0 && total_min > 0.0 {
            let min = (total_min * p.left_m / total_m).round().max(1.0);
            Some(crate::trf(
                "{left} to {to}, about {min} min",
                &[
                    ("left", left.to_string().as_str()),
                    ("to", to.to_string().as_str()),
                    ("min", format!("{:.0}", min).as_str()),
                ],
            ))
        } else {
            Some(crate::trf(
                "{left} to {to}",
                &[
                    ("left", left.to_string().as_str()),
                    ("to", to.to_string().as_str()),
                ],
            ))
        }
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

    /// Public transport trip on a worker thread; the legs arrive as the
    /// `route` layer through poll_pending. Returns false on unusable input.
    pub(crate) fn run_transit(
        &mut self,
        from: String,
        to: String,
        gtfs: String,
        depart: String,
    ) -> bool {
        use giscraft_core::transit;
        if to.trim().is_empty() {
            self.push_log("where to? type a place, 'lat, lng' or 'here'".to_string());
            return false;
        }
        let feeds = transit::split_feeds(&gtfs);
        if feeds.is_empty() {
            self.push_log("choose a GTFS zip (several: separate them with ';')".to_string());
            return false;
        }
        if let Some(missing) = feeds.iter().find(|f| !f.exists()) {
            self.push_log(format!(
                "no timetable at '{}': choose a GTFS zip",
                missing.display()
            ));
            return false;
        }
        if !depart.is_empty() && transit::parse_hhmm(&depart).is_none() {
            self.push_log(format!("leave at must be HH:MM, not '{depart}'"));
            return false;
        }
        if giscraft_core::navigate::is_here(&from) && self.here.is_none() {
            self.push_log("no position yet: Locate me (Ctrl+L), or type the start".to_string());
            return false;
        }
        let here = self.here.clone();
        let slot = self.transit_net.clone();
        let graph_slot = self.walk_graph.clone();
        let pbf = self.routing_pbf.trim().to_string();
        let (tx, rx) = std::sync::mpsc::channel();
        self.pending = Some(rx);
        self.push_log(format!("public transport to {to} ..."));
        std::thread::spawn(move || {
            let out: Result<IngestBatch, String> = (|| {
                let cached = slot.lock().ok().and_then(|s| s.clone());
                let (net, depart_s) = match cached {
                    Some((p, day, net)) if p == gtfs => {
                        let (today, now_s) =
                            transit::now_in(&net.timezone()).map_err(|e| e.to_string())?;
                        if day == today.to_string() {
                            (net, now_s)
                        } else {
                            let feed = transit::read_feeds(&feeds).map_err(|e| e.to_string())?;
                            let n = Arc::new(
                                transit::TransitNet::from_feed(feed, today)
                                    .map_err(|e| e.to_string())?,
                            );
                            (n, now_s)
                        }
                    }
                    _ => {
                        let feed = transit::read_feeds(&feeds).map_err(|e| e.to_string())?;
                        let (today, now_s) = transit::now_in(&transit::feed_timezone(&feed))
                            .map_err(|e| e.to_string())?;
                        let n = Arc::new(
                            transit::TransitNet::from_feed(feed, today)
                                .map_err(|e| e.to_string())?,
                        );
                        (n, now_s)
                    }
                };
                if let Ok(mut s) = slot.lock() {
                    *s = Some((gtfs.clone(), net.date().to_string(), net.clone()));
                }
                let depart_s = transit::parse_hhmm(&depart).unwrap_or(depart_s);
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
                // Walks along streets when an OSM extract is set (the walking
                // graph is shared with Directions); else straight lines.
                let (pa, pb) = ((a.lng, a.lat), (b.lng, b.lat));
                let graph = (!pbf.is_empty() && std::path::Path::new(&pbf).exists())
                    .then(|| {
                        let need = giscraft_core::routing::area_for(pa, pb).ok()?;
                        let cached = graph_slot.lock().ok().and_then(|s| s.clone());
                        if let Some((p, g)) = cached {
                            if p == pbf && g.profile() == Profile::Foot && g.covers(&need) {
                                return Some(g);
                            }
                        }
                        let (g, _) = Graph::open_covering(
                            std::path::Path::new(&pbf),
                            Some(need),
                            Profile::Foot,
                        )
                        .ok()?;
                        let g = Arc::new(g);
                        if let Ok(mut s) = graph_slot.lock() {
                            *s = Some((pbf.clone(), g.clone()));
                        }
                        Some(g)
                    })
                    .flatten();
                let street = |p: (f64, f64), q: (f64, f64)| {
                    graph
                        .as_ref()
                        .and_then(|g| g.route(p, q).ok())
                        .map(|r| (r.coords, r.meters))
                };
                let walker: Option<transit::Walker<'_>> =
                    graph.as_ref().map(|_| &street as transit::Walker<'_>);
                let trip = net
                    .plan_with(pa, pb, depart_s, walker)
                    .map_err(|e| e.to_string())?;
                let features = transit::trip_features(&trip, &a, &b)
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
                    layer_name: format!("To {}: {}", b.label, trip.describe()),
                    features,
                })
            })();
            let _ = tx.send(out);
        });
        true
    }
}

/// Clock time `minutes` from now; fixed at 09:00 plus `minutes` in tests so
/// reference images do not change with the time of day.
#[cfg(not(test))]
fn clock_in(minutes: f64) -> Option<String> {
    giscraft_core::navigate::arrival_clock(minutes)
}

#[cfg(test)]
fn clock_in(minutes: f64) -> Option<String> {
    let m = 9 * 60 + minutes.round() as i64;
    Some(format!("{:02}:{:02}", (m / 60) % 24, m % 60))
}
