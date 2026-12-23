//! Processing actions: WKT, grid, nearest, geodesic, doppler, OSM and geocode downloads.
#[allow(unused_imports)]
use super::*;

impl GisCraftApp {
    /// Layer > Show WKT as Layer: parse and persist as a layer, then fit it.
    pub(crate) fn submit_wkt(&mut self, text: &str, layer_id: &str) {
        if layer_id.is_empty() || layer_id.chars().count() > 64 {
            self.push_log("wkt failed: layer id must be 1..64 chars".to_string());
            return;
        }
        let feats = match wkt::parse_wkt(text) {
            Ok(f) => f,
            Err(e) => {
                self.push_log(format!("wkt failed: {e}"));
                return;
            }
        };
        if feats.is_empty() {
            self.push_log("wkt: empty geometry, nothing added".to_string());
            return;
        }
        let mut geom_type = "point";
        for f in &feats {
            if f.geojson.contains("\"Polygon\"") {
                geom_type = "polygon";
                break;
            }
            if f.geojson.contains("\"LineString\"") {
                geom_type = "line";
            }
        }
        let rows: Vec<store::StoredFeature> = feats
            .iter()
            .map(|f| store::StoredFeature {
                layer_id: layer_id.to_string(),
                name: f.name.clone(),
                kind: f.kind.clone(),
                lng: f.lng,
                lat: f.lat,
                geom_json: Some(f.geojson.clone()),
                props: None,
            })
            .collect();
        let n = rows.len();
        let outcome = match self.open_db() {
            Ok(conn) => {
                let layer = store::StoredLayer {
                    id: layer_id.to_string(),
                    name: layer_id.to_string(),
                    source: "wkt".to_string(),
                    geom_type: geom_type.to_string(),
                    crs: "EPSG:4326".to_string(),
                    visible: true,
                    color: String::new(),
                    symbology: Default::default(),
                    classify: String::new(),
                };
                match store::add_layer(&conn, &layer)
                    .and_then(|()| store::replace_features(&conn, layer_id, &rows).map(|_| ()))
                {
                    Ok(()) => format!("wkt: {n} features into {layer_id}"),
                    Err(e) => format!("wkt ingest failed: {e}"),
                }
            }
            Err(e) => format!("db open failed: {e}"),
        };
        self.selected = Some(layer_id.to_string());
        self.refresh();
        self.fit_only = Some(layer_id.to_string());
        self.fit_requested = true;
        self.push_log(outcome);
    }

    /// Processing toolbox > Create grid: build rect/hex cells, persist, fit.
    pub(crate) fn submit_grid(
        &mut self,
        args: (String, String, String, String, String, bool, String),
    ) {
        let (south, west, north, east, cell_size_m, hex, layer_id) = args;
        if layer_id.is_empty() || layer_id.chars().count() > 64 {
            self.push_log("grid failed: layer id must be 1..64 chars".to_string());
            return;
        }
        let mut parse = |t: &str, label: &str| -> Option<f64> {
            match t.trim().parse::<f64>() {
                Ok(v) if v.is_finite() => Some(v),
                _ => {
                    self.push_log(format!("grid failed: bad {label}"));
                    None
                }
            }
        };
        let (Some(s), Some(w), Some(n), Some(e), Some(cell)) = (
            parse(&south, "south"),
            parse(&west, "west"),
            parse(&north, "north"),
            parse(&east, "east"),
            parse(&cell_size_m, "cell size"),
        ) else {
            return;
        };
        let feats = match giscraft_core::processing::grid_features(s, w, n, e, cell, hex) {
            Ok(f) => f,
            Err(e) => {
                self.push_log(format!("grid failed: {e}"));
                return;
            }
        };
        let rows: Vec<store::StoredFeature> = feats
            .iter()
            .map(|f| store::StoredFeature {
                layer_id: layer_id.clone(),
                name: f.name.clone(),
                kind: f.kind.clone(),
                lng: f.lng,
                lat: f.lat,
                geom_json: f.geom_json.clone(),
                props: f.props.clone(),
            })
            .collect();
        let n = rows.len();
        let outcome = match self.open_db() {
            Ok(conn) => {
                let layer = store::StoredLayer {
                    id: layer_id.clone(),
                    name: layer_id.clone(),
                    source: "processing:grid".to_string(),
                    geom_type: "polygon".to_string(),
                    crs: "EPSG:4326".to_string(),
                    visible: true,
                    color: String::new(),
                    symbology: Default::default(),
                    classify: String::new(),
                };
                match store::add_layer(&conn, &layer)
                    .and_then(|()| store::replace_features(&conn, &layer_id, &rows).map(|_| ()))
                {
                    Ok(()) => format!("grid: {n} cells into {layer_id}"),
                    Err(e) => format!("grid ingest failed: {e}"),
                }
            }
            Err(e) => format!("db open failed: {e}"),
        };
        self.selected = Some(layer_id.clone());
        self.refresh();
        self.fit_only = Some(layer_id.clone());
        self.fit_requested = true;
        self.push_log(outcome);
    }

    /// Processing toolbox > Nearest neighbor join: hub lines, persist, fit.
    pub(crate) fn submit_nearest(&mut self, args: (String, String, String)) {
        let (source, target, output) = args;
        if source.trim().is_empty() || target.trim().is_empty() {
            self.push_log("nearest failed: source and target layers required".to_string());
            return;
        }
        let out_id = if output.trim().is_empty() {
            format!("{source}-nearest")
        } else {
            output.trim().to_string()
        };
        let outcome = match self.open_db() {
            Ok(conn) => {
                let load = |id: &str| -> Result<Vec<giscraft_core::import::RawFeature>, String> {
                    match store::list_features_all(&conn, Some(id)) {
                        Ok(rows) => Ok(rows
                            .into_iter()
                            .map(|f| giscraft_core::import::RawFeature {
                                name: f.name,
                                kind: f.kind,
                                lng: f.lng,
                                lat: f.lat,
                                geom_json: f.geom_json,
                                props: f.props.clone(),
                            })
                            .collect()),
                        Err(e) => Err(e.to_string()),
                    }
                };
                let joined = load(source.trim()).and_then(|s| load(target.trim()).map(|t| (s, t)));
                match joined {
                    Err(e) => format!("nearest failed: {e}"),
                    Ok((s, t)) => match giscraft_core::processing::nearest_join(&s, &t) {
                        Err(e) => format!("nearest failed: {e}"),
                        Ok(lines) => {
                            let rows: Vec<store::StoredFeature> = lines
                                .iter()
                                .map(|f| store::StoredFeature {
                                    layer_id: out_id.clone(),
                                    name: f.name.clone(),
                                    kind: "way".to_string(),
                                    lng: f.lng,
                                    lat: f.lat,
                                    geom_json: f.geom_json.clone(),
                                    props: f.props.clone(),
                                })
                                .collect();
                            let n = rows.len();
                            let layer = store::StoredLayer {
                                id: out_id.clone(),
                                name: out_id.clone(),
                                source: "processing:nearest".to_string(),
                                geom_type: "line".to_string(),
                                crs: "EPSG:4326".to_string(),
                                visible: true,
                                color: String::new(),
                                symbology: Default::default(),
                                classify: String::new(),
                            };
                            match store::add_layer(&conn, &layer).and_then(|()| {
                                store::replace_features(&conn, &out_id, &rows).map(|_| ())
                            }) {
                                Ok(()) => format!("nearest: {n} hub lines into {out_id}"),
                                Err(e) => format!("nearest ingest failed: {e}"),
                            }
                        }
                    },
                }
            }
            Err(e) => format!("db open failed: {e}"),
        };
        self.selected = Some(out_id.clone());
        self.refresh();
        self.fit_only = Some(out_id.clone());
        self.fit_requested = true;
        self.push_log(outcome);
    }

    /// Processing toolbox > Geodesic shape: true-distance circle/ellipse/line.
    pub(crate) fn submit_geodesic(
        &mut self,
        args: (
            String,
            String,
            String,
            String,
            String,
            String,
            String,
            String,
            String,
            String,
        ),
    ) {
        let (shape, lng, lat, radius_m, major_m, minor_m, bearing, lng2, lat2, layer_id) = args;
        let shape = shape.trim().to_ascii_lowercase();
        if shape != "circle" && shape != "ellipse" && shape != "line" {
            self.push_log("geodesic failed: shape must be circle, ellipse or line".to_string());
            return;
        }
        let mut num = |t: &str, label: &str| -> Option<f64> {
            match t.trim().parse::<f64>() {
                Ok(v) if v.is_finite() => Some(v),
                _ => {
                    self.push_log(format!("geodesic failed: bad {label}"));
                    None
                }
            }
        };
        let (Some(x), Some(y)) = (num(&lng, "center lng"), num(&lat, "center lat")) else {
            return;
        };
        let ring = if shape == "circle" {
            let Some(r) = num(&radius_m, "radius") else {
                return;
            };
            match giscraft_core::processing::geodesic_circle(x, y, r, 64) {
                Ok(ring) => ring,
                Err(e) => {
                    self.push_log(format!("geodesic failed: {e}"));
                    return;
                }
            }
        } else if shape == "ellipse" {
            let (Some(a), Some(b), Some(br)) = (
                num(&major_m, "major"),
                num(&minor_m, "minor"),
                num(&bearing, "bearing"),
            ) else {
                return;
            };
            match giscraft_core::processing::geodesic_ellipse(x, y, a, b, br, 64) {
                Ok(ring) => ring,
                Err(e) => {
                    self.push_log(format!("geodesic failed: {e}"));
                    return;
                }
            }
        } else {
            let (Some(x2), Some(y2)) = (num(&lng2, "end lng"), num(&lat2, "end lat")) else {
                return;
            };
            match giscraft_core::processing::xy_to_line(x, y, x2, y2) {
                Ok(pts) => pts,
                Err(e) => {
                    self.push_log(format!("geodesic failed: {e}"));
                    return;
                }
            }
        };
        let geom_kind = if shape == "line" { "line" } else { "polygon" };
        let mut closed = ring.clone();
        if shape != "line" {
            if let Some(first) = ring.first().copied() {
                if closed.last() != Some(&first) {
                    closed.push(first);
                }
            }
        }
        let inner: Vec<String> = closed.iter().map(|(a, b)| format!("[{a},{b}]")).collect();
        let coords = if shape == "line" {
            format!("[{}]", inner.join(","))
        } else {
            format!("[[{}]]", inner.join(","))
        };
        let geojson = if geom_kind == "line" {
            format!("{{\"type\":\"LineString\",\"coordinates\":{coords}}}")
        } else {
            format!("{{\"type\":\"Polygon\",\"coordinates\":{coords}}}")
        };
        let rows = vec![store::StoredFeature {
            layer_id: layer_id.clone(),
            name: format!("{shape}-1"),
            kind: "way".to_string(),
            lng: x,
            lat: y,
            geom_json: Some(geojson),
            props: None,
        }];
        let outcome = match self.open_db() {
            Ok(conn) => {
                let layer = store::StoredLayer {
                    id: layer_id.clone(),
                    name: layer_id.clone(),
                    source: "processing:geodesic".to_string(),
                    geom_type: geom_kind.to_string(),
                    crs: "EPSG:4326".to_string(),
                    visible: true,
                    color: String::new(),
                    symbology: Default::default(),
                    classify: String::new(),
                };
                match store::add_layer(&conn, &layer)
                    .and_then(|()| store::replace_features(&conn, &layer_id, &rows).map(|_| ()))
                {
                    Ok(()) => format!("geodesic: {shape} into {layer_id}"),
                    Err(e) => format!("geodesic ingest failed: {e}"),
                }
            }
            Err(e) => format!("db open failed: {e}"),
        };
        self.selected = Some(layer_id.clone());
        self.refresh();
        self.fit_only = Some(layer_id.clone());
        self.fit_requested = true;
        self.push_log(outcome);
    }

    /// Processing toolbox > Doppler locate: rank candidates, persist top hits.
    /// Bbox comes from the current canvas; step auto-scales to ~2500 cells.
    pub(crate) fn submit_doppler(&mut self, path: &str, layer_id: &str) {
        if layer_id.is_empty() || layer_id.chars().count() > 64 {
            self.push_log("doppler failed: layer id must be 1..64 chars".to_string());
            return;
        }
        let text = match std::fs::read_to_string(path.trim()) {
            Ok(t) => t,
            Err(e) => {
                self.push_log(format!("doppler failed: read failed: {e}"));
                return;
            }
        };
        let cap = match giscraft_core::doppler::parse_capture(&text) {
            Ok(c) => c,
            Err(e) => {
                self.push_log(format!("doppler failed: {e}"));
                return;
            }
        };
        let bbox = match self.view_bbox() {
            Some(b) => b,
            None => {
                self.push_log("doppler failed: no canvas extent yet".to_string());
                return;
            }
        };
        let span = (bbox.max_lng - bbox.min_lng)
            .max(bbox.max_lat - bbox.min_lat)
            .max(0.0001);
        let step = (span / 50.0).clamp(0.0005, 1.0);
        let ranked = match giscraft_core::doppler::locate(
            &giscraft_core::doppler::LocateParams {
                south: bbox.min_lat,
                west: bbox.min_lng,
                north: bbox.max_lat,
                east: bbox.max_lng,
                step_deg: step,
                top_n: 10,
                terrain_m: 200.0,
            },
            &cap,
        ) {
            Ok(r) => r,
            Err(e) => {
                self.push_log(format!("doppler failed: {e}"));
                return;
            }
        };
        let rows: Vec<store::StoredFeature> = ranked
            .iter()
            .enumerate()
            .map(|(i, p)| store::StoredFeature {
                layer_id: layer_id.to_string(),
                name: format!("cand-{} ({:.2})", i + 1, p.score),
                kind: "point".to_string(),
                lng: p.lng,
                lat: p.lat,
                geom_json: None,
                props: None,
            })
            .collect();
        let n = rows.len();
        let outcome = match self.open_db() {
            Ok(conn) => {
                let layer = store::StoredLayer {
                    id: layer_id.to_string(),
                    name: layer_id.to_string(),
                    source: "doppler".to_string(),
                    geom_type: "point".to_string(),
                    crs: "EPSG:4326".to_string(),
                    visible: true,
                    color: String::new(),
                    symbology: Default::default(),
                    classify: String::new(),
                };
                match store::add_layer(&conn, &layer)
                    .and_then(|()| store::replace_features(&conn, layer_id, &rows).map(|_| ()))
                {
                    Ok(()) => {
                        format!("doppler: top {n} into {layer_id} (terrain 200m, step {step:.4})")
                    }
                    Err(e) => format!("doppler ingest failed: {e}"),
                }
            }
            Err(e) => format!("db open failed: {e}"),
        };
        self.selected = Some(layer_id.to_string());
        self.refresh();
        self.fit_only = Some(layer_id.to_string());
        self.fit_requested = true;
        self.push_log(outcome);
    }

    /// Processing: OSM download in a worker thread (UI never freezes).
    /// Result lands via `pending`, ingested on the next frame.
    pub(crate) fn start_osm_download(&mut self, key: &str, value: &str, use_view: bool) {
        if key.trim().is_empty() || value.trim().is_empty() {
            self.push_log("key and value must not be empty".to_string());
            return;
        }
        let bbox = if use_view { self.view_bbox() } else { None };
        let (key, value) = (key.trim().to_string(), value.trim().to_string());
        let layer_id = slug(&format!("{key}-{value}"));
        let layer_name = format!("{key}={value}");
        self.start_tag_download(key, value, bbox, layer_id, layer_name);
    }

    /// Overpass tag download on a worker thread into layer `layer_id`. Shared by the
    /// expert dialog (key=value) and Find places (plain-language categories).
    pub(crate) fn start_tag_download(
        &mut self,
        key: String,
        value: String,
        bbox: Option<giscraft_core::geo::Bbox>,
        layer_id: String,
        layer_name: String,
    ) {
        let (tx, rx) = std::sync::mpsc::channel();
        self.pending = Some(rx);
        self.push_log(format!("downloading {key}={value} ..."));
        std::thread::spawn(move || {
            let out: Result<IngestBatch, String> = (|| {
                let rt = tokio::runtime::Runtime::new().map_err(|e| format!("runtime: {e}"))?;
                let ql = giscraft_core::overpass::build_tag_query(&key, &value, bbox)
                    .map_err(|e| e.to_string())?;
                let hits = rt
                    .block_on(giscraft_core::overpass::execute_ql(&ql))
                    .map_err(|e| e.to_string())?;
                let slug = layer_id;
                let feats = hits
                    .into_iter()
                    .map(|h| store::StoredFeature {
                        layer_id: slug.clone(),
                        name: h.name,
                        kind: h.kind,
                        lng: h.lng,
                        lat: h.lat,
                        geom_json: h.geom.map(|g| g.to_string()),
                        props: h.props.clone(),
                    })
                    .collect();
                Ok(IngestBatch {
                    layer_id: slug.clone(),
                    layer_name,
                    features: feats,
                })
            })();
            let _ = tx.send(out);
        });
    }

    /// Processing: geocode places to a point layer (worker thread).
    pub(crate) fn start_geocode(&mut self, query: &str, limit: u8) {
        if query.trim().is_empty() {
            self.push_log("query must not be empty".to_string());
            return;
        }
        if limit == 0 || limit > 50 {
            self.push_log("limit must be 1..50".to_string());
            return;
        }
        let (query, limit) = (query.trim().to_string(), limit);
        let (tx, rx) = std::sync::mpsc::channel();
        self.pending = Some(rx);
        self.push_log(format!("geocoding '{query}' ..."));
        std::thread::spawn(move || {
            let out: Result<IngestBatch, String> = (|| {
                let rt = tokio::runtime::Runtime::new().map_err(|e| format!("runtime: {e}"))?;
                let hits = rt
                    .block_on(giscraft_core::geocode::photon_search(&query, limit))
                    .map_err(|e| e.to_string())?;
                let slug = format!(
                    "geocode-{}",
                    query
                        .chars()
                        .map(|c| if c.is_alphanumeric() { c } else { '_' })
                        .collect::<String>()
                );
                let feats = hits
                    .into_iter()
                    .map(|h| store::StoredFeature {
                        layer_id: slug.clone(),
                        name: h.name,
                        kind: "node".to_string(),
                        lng: h.lng,
                        lat: h.lat,
                        geom_json: None,
                        props: None,
                    })
                    .collect();
                Ok(IngestBatch {
                    layer_id: slug,
                    layer_name: query.clone(),
                    features: feats,
                })
            })();
            let _ = tx.send(out);
        });
    }

    /// Processing: buffer the selected layer (worker thread). Points become
    /// circles, lines and polygons are buffered in metres (negative shrinks).
    pub(crate) fn run_buffer(&mut self, radius_m: f64) {
        if !radius_m.is_finite() || radius_m == 0.0 || radius_m.abs() > 1_000_000.0 {
            self.push_log("distance must be non-zero, at most 1000 km".to_string());
            return;
        }
        let Some(id) = self.selected.clone() else {
            self.push_log("nothing selected".to_string());
            return;
        };
        let (tx, rx) = std::sync::mpsc::channel();
        self.pending = Some(rx);
        self.push_log(format!("buffering {id} by {radius_m} m ..."));
        let db_path = self.db_path.clone();
        std::thread::spawn(move || {
            let out: Result<IngestBatch, String> = (|| {
                let conn = store::open_at(Some(&db_path)).map_err(|e| e.to_string())?;
                let feats = store::list_features_all(&conn, Some(id.as_str()))
                    .map_err(|e| e.to_string())?;
                let raw: Vec<giscraft_core::import::RawFeature> = feats
                    .iter()
                    .map(|f| giscraft_core::import::RawFeature {
                        name: f.name.clone(),
                        kind: f.kind.clone(),
                        lng: f.lng,
                        lat: f.lat,
                        geom_json: f.geom_json.clone(),
                        props: f.props.clone(),
                    })
                    .collect();
                let buffered = giscraft_core::overlay::buffer_layer(&raw, radius_m, 32)
                    .map_err(|e| e.to_string())?;
                let features: Vec<store::StoredFeature> = buffered
                    .into_iter()
                    .map(|f| store::StoredFeature {
                        layer_id: String::new(),
                        name: f.name,
                        kind: "way".to_string(),
                        lng: f.lng,
                        lat: f.lat,
                        geom_json: f.geom_json,
                        props: f.props.clone(),
                    })
                    .collect();
                Ok(IngestBatch {
                    layer_id: format!("{id}-buffer"),
                    layer_name: format!("{id} buffered {radius_m}m"),
                    features,
                })
            })();
            let _ = tx.send(out);
        });
    }

    /// Run an overlay on a worker thread: load the selected layer (and an
    /// optional second layer), apply `op`, hand the result to poll_pending.
    fn run_overlay<F>(
        &mut self,
        second: Option<String>,
        out_suffix: String,
        out_name: String,
        op: F,
    ) where
        F: FnOnce(
                &[giscraft_core::import::RawFeature],
                &[giscraft_core::import::RawFeature],
            ) -> Result<Vec<giscraft_core::import::RawFeature>, String>
            + Send
            + 'static,
    {
        let Some(id) = self.selected.clone() else {
            self.push_log("nothing selected".to_string());
            return;
        };
        let (tx, rx) = std::sync::mpsc::channel();
        self.pending = Some(rx);
        self.push_log(format!("{out_name} ..."));
        let db_path = self.db_path.clone();
        std::thread::spawn(move || {
            let out: Result<IngestBatch, String> = (|| {
                let conn = store::open_at(Some(&db_path)).map_err(|e| e.to_string())?;
                let load = |lid: &str| -> Result<Vec<giscraft_core::import::RawFeature>, String> {
                    Ok(store::list_features_all(&conn, Some(lid))
                        .map_err(|e| e.to_string())?
                        .into_iter()
                        .map(|f| giscraft_core::import::RawFeature {
                            name: f.name,
                            kind: f.kind,
                            lng: f.lng,
                            lat: f.lat,
                            geom_json: f.geom_json,
                            props: f.props,
                        })
                        .collect())
                };
                let a = load(&id)?;
                let b = match &second {
                    Some(s) => load(s)?,
                    None => Vec::new(),
                };
                let result = op(&a, &b)?;
                if result.is_empty() {
                    return Err("the result is empty (no overlap?)".to_string());
                }
                let features = result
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
                    layer_id: format!("{id}-{out_suffix}"),
                    layer_name: format!("{id} {out_name}"),
                    features,
                })
            })();
            let _ = tx.send(out);
        });
    }

    /// Import from a local .osm.pbf on a worker thread. Returns false (and
    /// logs why) when the input is unusable, so the dialog stays open.
    pub(crate) fn run_pbf_import(
        &mut self,
        path: String,
        filter: String,
        ways: bool,
        bbox: Option<giscraft_core::geo::Bbox>,
    ) -> bool {
        let rules = match giscraft_core::pbf::TagFilter::parse(&filter) {
            Ok(r) => r,
            Err(e) => {
                self.push_log(e.to_string());
                return false;
            }
        };
        if !std::path::Path::new(&path).is_file() {
            self.push_log(format!("no such file: {path}"));
            return false;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        self.pending = Some(rx);
        self.push_log(format!("reading {filter} from {path} ..."));
        std::thread::spawn(move || {
            let opts = giscraft_core::pbf::PbfOptions {
                filter: rules,
                bbox,
                ways,
                max_features: 200_000,
            };
            let out = giscraft_core::pbf::load(std::path::Path::new(&path), &opts)
                .map_err(|e| e.to_string())
                .and_then(|l| {
                    if l.features.is_empty() {
                        return Err(format!("nothing in the extract matched {filter}"));
                    }
                    let slug: String = filter
                        .chars()
                        .map(|c| {
                            if c.is_ascii_alphanumeric() {
                                c.to_ascii_lowercase()
                            } else {
                                '-'
                            }
                        })
                        .collect();
                    let note = if l.truncated { " (first 200000)" } else { "" };
                    Ok(IngestBatch {
                        layer_id: format!("pbf-{slug}"),
                        layer_name: format!("{filter} (pbf){note}"),
                        features: l
                            .features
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
                });
            let _ = tx.send(out);
        });
        true
    }

    /// Processing: clip the selected layer by another layer's polygons.
    pub(crate) fn run_clip(&mut self, clip_layer: String, invert: bool) {
        let what = if invert { "outside" } else { "clipped" };
        self.run_overlay(
            Some(clip_layer.clone()),
            if invert {
                "outside".to_string()
            } else {
                "clip".to_string()
            },
            format!("{what} by {clip_layer}"),
            move |a, b| giscraft_core::overlay::clip(a, b, invert).map_err(|e| e.to_string()),
        );
    }

    /// Processing: dissolve the selected layer's polygons.
    pub(crate) fn run_dissolve(&mut self, by_field: Option<String>) {
        let name = match &by_field {
            Some(f) => format!("dissolved by {f}"),
            None => "dissolved".to_string(),
        };
        self.run_overlay(None, "dissolved".to_string(), name, move |a, _| {
            giscraft_core::overlay::dissolve(a, by_field.as_deref())
                .map(|(out, _)| out)
                .map_err(|e| e.to_string())
        });
    }

    /// Current view bbox in lng/lat (for "use map canvas extent").
    pub(crate) fn view_bbox(&self) -> Option<giscraft_core::geo::Bbox> {
        let rect = self.last_rect?;
        let (wlng, nlat) = unproject(rect.min, self.center_lng, self.center_lat, self.zoom, &rect);
        let (elng, slat) = unproject(rect.max, self.center_lng, self.center_lat, self.zoom, &rect);
        giscraft_core::geo::Bbox::new(wlng, slat, elng, nlat).ok()
    }

    /// Drain finished background downloads into the project DB.
    pub(crate) fn poll_pending(&mut self) {
        let done = if let Some(rx) = self.pending.as_ref() {
            rx.try_recv().ok()
        } else {
            None
        };
        if let Some(result) = done {
            self.pending = None;
            match result {
                Ok(batch) => {
                    let n = batch.features.len();
                    let outcome = match self.open_db() {
                        Ok(conn) => {
                            let layer = store::StoredLayer {
                                id: batch.layer_id.clone(),
                                name: batch.layer_name.clone(),
                                source: "processing".to_string(),
                                geom_type: "point".to_string(),
                                crs: "EPSG:4326".to_string(),
                                visible: true,
                                color: String::new(),
                                symbology: Default::default(),
                                classify: if batch.layer_id == giscraft_core::reach::LAYER {
                                    giscraft_core::reach::classification().to_json()
                                } else {
                                    String::new()
                                },
                            };
                            match store::add_layer(&conn, &layer).and_then(|()| {
                                store::replace_features(
                                    &conn,
                                    batch.layer_id.as_str(),
                                    &batch.features,
                                )
                                .map(|_| ())
                            }) {
                                Ok(()) => format!("downloaded {n} into {}", batch.layer_id),
                                Err(e) => format!("ingest failed: {e}"),
                            }
                        }
                        Err(e) => format!("db open failed: {e}"),
                    };
                    self.find.finished(&batch.layer_id, n);
                    self.selected = Some(batch.layer_id.clone());
                    self.refresh();
                    self.fit_only = Some(batch.layer_id);
                    self.fit_requested = true;
                    self.push_log(outcome);
                }
                Err(e) => {
                    self.find.failed(&e);
                    self.push_log(format!("download failed: {e}"));
                }
            }
        }
    }
}
