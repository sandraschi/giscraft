//! Layer operations: visibility, removal, import/export, XYZ and scratch layers.
#[allow(unused_imports)]
use super::*;

impl GisCraftApp {
    /// Show/hide every layer at once.
    pub(crate) fn set_all_visible(&mut self, visible: bool) {
        let ids: Vec<(String, bool)> = self
            .layers
            .iter()
            .map(|l| (l.id.clone(), l.visible))
            .collect();
        let mut done = 0_usize;
        let mut changed = Vec::new();
        for (id, before) in ids {
            let ok = match self.open_db() {
                Ok(conn) => store::set_visible(&conn, id.as_str(), visible).unwrap_or(false),
                Err(_) => false,
            };
            if ok {
                done += 1;
                if before != visible {
                    changed.push((id, before, visible));
                }
            }
        }
        if !changed.is_empty() {
            self.history.record(undo::Edit::Visible(changed));
        }
        self.refresh();
        self.push_log(format!(
            "{} {done} layers",
            if visible { "showed" } else { "hid" }
        ));
    }

    /// Remove the selected layer (dock button, Layer menu, Delete key).
    pub(crate) fn remove_selected(&mut self) {
        if let Some(id) = self.selected.clone() {
            self.remove_layer_undoable(&id);
        } else {
            self.push_log("nothing selected".to_string());
        }
    }

    /// Save a new layer, select it and fit the view. An id that belongs to
    /// another layer is not taken: the next free one is used and named in
    /// the log. Returns the id, or None when nothing was saved.
    pub(crate) fn save_and_show(
        &mut self,
        mut layer: store::StoredLayer,
        rows: &[store::StoredFeature],
        what: &str,
    ) -> Option<String> {
        layer.geom_type =
            giscraft_core::formats::stored_geom_type(rows.iter().map(|r| r.geom_json.as_deref()))
                .to_string();
        let saved = match self
            .open_db()
            .and_then(|c| store::save_layer(&c, &layer, rows, false))
        {
            Ok(s) => s,
            Err(e) => {
                self.push_log(format!("{what} failed: {e}"));
                return None;
            }
        };
        self.selected = Some(saved.id.clone());
        self.refresh();
        self.fit_only = Some(saved.id.clone());
        self.fit_requested = true;
        self.push_log(format!("{what}: {} into {}", saved.stored, saved.id));
        if saved.id != layer.id {
            self.push_log(format!(
                "a layer '{}' was already there and is unchanged",
                layer.id
            ));
        }
        if saved.skipped > 0 {
            self.push_log(format!(
                "{} features left out: position outside the map",
                saved.skipped
            ));
        }
        Some(saved.id)
    }

    /// Persist one file's features as a new layer, then log its notes.
    pub(crate) fn persist_batch(
        &mut self,
        layer_id: &str,
        layer_name: &str,
        source: &str,
        parsed: &import::Parsed,
    ) {
        let rows: Vec<store::StoredFeature> = parsed
            .features
            .iter()
            .map(|f| store::StoredFeature {
                layer_id: layer_id.to_string(),
                name: f.name.clone(),
                kind: f.kind.clone(),
                lng: f.lng,
                lat: f.lat,
                geom_json: f.geom_json.clone(),
                props: f.props.clone(),
            })
            .collect();
        let layer = store::StoredLayer::new(
            layer_id.to_string(),
            layer_name.to_string(),
            Some(source.to_string()),
            None,
            None,
        );
        if self.save_and_show(layer, &rows, "imported").is_some() {
            for n in &parsed.notes {
                self.push_log(format!("{layer_name}: {n}"));
            }
        }
    }
    /// Vector > Add Vector Layer (GeoJSON via file picker).
    pub(crate) fn import_geojson_file(&mut self, path: &std::path::Path) {
        self.import_file(path, None);
    }

    /// Vector > Add Delimited Text Layer (CSV via file picker).
    pub(crate) fn import_csv_file(&mut self, path: &std::path::Path) {
        self.import_file(path, None);
    }

    /// Any supported file (GeoJSON, CSV, GPX, KML) as a layer named after the
    /// file. `crs`: the file's EPSG code; None: WGS84 or the GeoJSON's own.
    pub(crate) fn import_file(&mut self, path: &std::path::Path, crs: Option<u16>) {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_string();
        let Some(format) = giscraft_core::formats::Format::from_extension(&ext) else {
            self.push_log(format!(
                "not opened: {} (GeoJSON, CSV, GPX or KML)",
                path.display()
            ));
            return;
        };
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "import".to_string());
        let layer_id = slug(&stem);
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) => return self.push_log(format!("read failed: {e}")),
        };
        let parsed =
            giscraft_core::formats::decode_text(&bytes, format).and_then(|(text, guess)| {
                let mut p = giscraft_core::formats::parse_file_report(&text, format, crs)?;
                p.notes.extend(guess);
                Ok(p)
            });
        match parsed {
            Ok(parsed) => {
                self.persist_batch(&layer_id, &stem, "import", &parsed);
                if let Some(c) = crs.filter(|c| *c != giscraft_core::crs::WGS84) {
                    self.push_log(format!(
                        "{stem}: transformed from EPSG:{c} ({})",
                        giscraft_core::crs::name(c).unwrap_or("?")
                    ));
                }
            }
            Err(e) => self.push_log(format!("parse failed: {e}")),
        }
    }

    /// Vector > Export Layer as GeoJSON (selected layer, WGS84).
    pub(crate) fn export_geojson_file(&mut self, path: &std::path::Path) {
        self.export_layer_file(path, giscraft_core::crs::WGS84);
    }

    /// Export the selected layer as GeoJSON in EPSG `to`.
    pub(crate) fn export_layer_file(&mut self, path: &std::path::Path, to: u16) {
        let Some(id) = self.selected.clone() else {
            self.push_log("nothing selected".to_string());
            return;
        };
        let outcome = match self.open_db() {
            Ok(conn) => match store::list_features_all(&conn, Some(id.as_str())) {
                Ok(feats) => {
                    let pairs: Vec<_> = feats
                        .iter()
                        .map(|f| {
                            (
                                f.name.clone(),
                                f.kind.clone(),
                                f.lng,
                                f.lat,
                                f.geom_json.clone(),
                                f.props.clone(),
                            )
                        })
                        .collect();
                    let refs: Vec<import::ExportRow<'_>> = pairs
                        .iter()
                        .map(|(n, k, lng, lat, g, p)| {
                            (
                                n.as_str(),
                                k.as_str(),
                                *lng,
                                *lat,
                                g.as_deref(),
                                p.as_deref(),
                            )
                        })
                        .collect();
                    match giscraft_core::formats::export_geojson_crs(&refs, to) {
                        Ok(text) => match std::fs::write(path, text) {
                            Ok(()) => format!("exported {} features", pairs.len()),
                            Err(e) => format!("write failed: {e}"),
                        },
                        Err(e) => format!("export failed: {e}"),
                    }
                }
                Err(e) => format!("list failed: {e}"),
            },
            Err(e) => format!("db open failed: {e}"),
        };
        self.push_log(outcome);
    }

    /// File/Vector > Export Layer as GPX (selected layer, WGS84).
    pub(crate) fn export_gpx_file(&mut self, path: &std::path::Path) {
        let Some(id) = self.selected.clone() else {
            self.push_log("nothing selected".to_string());
            return;
        };
        let outcome = match self.open_db() {
            Ok(conn) => match store::list_features_all(&conn, Some(id.as_str())) {
                Ok(feats) => {
                    let pairs: Vec<_> = feats
                        .iter()
                        .map(|f| {
                            (
                                f.name.clone(),
                                f.kind.clone(),
                                f.lng,
                                f.lat,
                                f.geom_json.clone(),
                                f.props.clone(),
                            )
                        })
                        .collect();
                    let refs: Vec<import::ExportRow<'_>> = pairs
                        .iter()
                        .map(|(n, k, lng, lat, g, p)| {
                            (
                                n.as_str(),
                                k.as_str(),
                                *lng,
                                *lat,
                                g.as_deref(),
                                p.as_deref(),
                            )
                        })
                        .collect();
                    match giscraft_core::formats::export_gpx(&refs, "giscraft") {
                        Ok(text) => match std::fs::write(path, text) {
                            Ok(()) => {
                                let mut said = format!("exported {} features to GPX", pairs.len());
                                if let Some(loss) = giscraft_core::formats::gpx_loss(&refs) {
                                    said = format!("{said}. {loss}");
                                }
                                said
                            }
                            Err(e) => format!("write failed: {e}"),
                        },
                        Err(e) => format!("GPX export failed: {e}"),
                    }
                }
                Err(e) => format!("list failed: {e}"),
            },
            Err(e) => format!("db open failed: {e}"),
        };
        self.push_log(outcome);
    }

    /// Layer > Import Geotagged Photos (EXIF): scan a folder or JPEG and persist points.
    pub(crate) fn import_photos_path(&mut self, path: &std::path::Path) {
        let report = match giscraft_core::photos::scan_path(path, giscraft_core::photos::MAX_PHOTOS)
        {
            Ok(r) => r,
            Err(e) => return self.push_log(format!("photos import failed: {e}")),
        };
        if report.photos.is_empty() {
            self.push_log(format!(
                "no geotagged JPEG photos found (scanned {} files)",
                report.scanned
            ));
            return;
        }
        let stem = path
            .file_stem()
            .or_else(|| path.file_name())
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "photos".to_string());
        let layer_id = slug(&stem);
        let features: Vec<import::RawFeature> = report
            .photos
            .iter()
            .map(|p| {
                let mut props = serde_json::Map::new();
                props.insert("path".to_string(), serde_json::json!(p.path));
                if let Some(alt) = p.altitude_m {
                    props.insert("altitude_m".to_string(), serde_json::json!(alt));
                }
                if let Some(hdg) = p.heading_deg {
                    props.insert("heading_deg".to_string(), serde_json::json!(hdg));
                }
                if let Some(ref ts) = p.taken_at {
                    props.insert("taken_at".to_string(), serde_json::json!(ts));
                }
                if let Some(ref cam) = p.camera {
                    props.insert("camera".to_string(), serde_json::json!(cam));
                }
                import::RawFeature {
                    name: p.filename.clone(),
                    kind: "photo".to_string(),
                    lng: p.lng,
                    lat: p.lat,
                    geom_json: None,
                    props: Some(serde_json::Value::Object(props).to_string()),
                }
            })
            .collect();
        let parsed = import::Parsed {
            features,
            notes: Vec::new(),
        };
        self.persist_batch(&layer_id, &stem, "photos", &parsed);
        self.push_log(format!(
            "imported {} geotagged photos ({} skipped without GPS)",
            report.photos.len(),
            report.skipped_no_gps
        ));
    }

    /// Raster > Add Offline MBTiles: inspect archive and register as an `mbtiles://` basemap.
    pub(crate) fn add_mbtiles_file(&mut self, path: &std::path::Path) {
        let meta = match giscraft_core::mbtiles::inspect(path) {
            Ok(m) => m,
            Err(e) => return self.push_log(format!("mbtiles failed: {e}")),
        };
        let label = meta
            .name
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| {
                path.file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "mbtiles".to_string())
            });
        let id = slug(&label);
        let url = format!("mbtiles://{}", path.display());
        self.use_xyz_preset(&id, &url);
        self.push_log(format!(
            "mbtiles '{label}' active ({} tiles)",
            meta.tile_count
        ));
    }

    /// Import the first feature table from an OGC GeoPackage (`.gpkg`).
    pub(crate) fn import_gpkg_file(&mut self, path: &std::path::Path) {
        let (info, parsed) = match giscraft_core::gpkg::read_gpkg_report(
            path,
            None,
            giscraft_core::gpkg::MAX_GPKG_FEATURES,
        ) {
            Ok(r) => r,
            Err(e) => return self.push_log(format!("gpkg import failed: {e}")),
        };
        let layer_id = slug(&info.table_name);
        self.persist_batch(&layer_id, &info.table_name, "gpkg", &parsed);
    }

    /// Import point rows from an Excel (`.xlsx`) spreadsheet.
    pub(crate) fn import_xlsx_file(&mut self, path: &std::path::Path) {
        let parsed = match giscraft_core::xlsx::read_xlsx_report(path, None, None) {
            Ok(f) => f,
            Err(e) => return self.push_log(format!("xlsx import failed: {e}")),
        };
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "spreadsheet".to_string());
        let layer_id = slug(&stem);
        self.persist_batch(&layer_id, &stem, "xlsx", &parsed);
    }

    /// Raster > Add XYZ Tile Layer (validated template).
    pub(crate) fn add_xyz_layer(&mut self, name: &str, url: &str) {
        if name.trim().is_empty() {
            self.push_log("name must not be empty".to_string());
            return;
        }
        if !tiles::is_usable_template(url) {
            self.push_log("URL must be http(s) with {z}/{x}/{y}".to_string());
            return;
        }
        let id = slug(name);
        let outcome = match self.open_db() {
            Ok(conn) => {
                let layer = store::StoredLayer {
                    id: id.clone(),
                    name: name.trim().to_string(),
                    source: format!("xyz:{url}"),
                    geom_type: "raster".to_string(),
                    crs: "EPSG:3857".to_string(),
                    visible: true,
                    color: String::new(),
                    symbology: Default::default(),
                    classify: String::new(),
                };
                match store::save_layer(&conn, &layer, &[], false) {
                    Ok(s) => format!("xyz layer {} added", s.id),
                    Err(e) => format!("add failed: {e}"),
                }
            }
            Err(e) => format!("db open failed: {e}"),
        };
        self.refresh();
        self.push_log(outcome);
    }

    /// Layer > New Scratch Layer (empty, QGIS equivalent).
    pub(crate) fn add_scratch_layer(&mut self, name: &str, geom: &str) {
        if name.trim().is_empty() {
            self.push_log("name must not be empty".to_string());
            return;
        }
        if !["point", "line", "polygon"].contains(&geom) {
            self.push_log("geometry must be point/line/polygon".to_string());
            return;
        }
        let mut id = slug(name);
        let outcome = match self.open_db() {
            Ok(conn) => {
                let layer = store::StoredLayer::new(
                    id.clone(),
                    name.trim().to_string(),
                    Some("scratch".to_string()),
                    Some(geom.to_string()),
                    None,
                );
                match store::save_layer(&conn, &layer, &[], false) {
                    Ok(s) => {
                        id = s.id;
                        format!("scratch layer {id} ({geom}) ready")
                    }
                    Err(e) => format!("add failed: {e}"),
                }
            }
            Err(e) => format!("db open failed: {e}"),
        };
        self.selected = Some(id);
        self.refresh();
        self.push_log(outcome);
    }

    /// Web > [preset]: swap the basemap to a known XYZ endpoint.
    pub(crate) fn use_xyz_preset(&mut self, id: &str, url: &str) {
        let outcome = match self.open_db() {
            Ok(conn) => {
                let layer = store::StoredLayer {
                    id: id.to_string(),
                    name: id.to_string(),
                    source: format!("xyz:{url}"),
                    geom_type: "raster".to_string(),
                    crs: "EPSG:3857".to_string(),
                    visible: true,
                    color: String::new(),
                    symbology: Default::default(),
                    classify: String::new(),
                };
                match store::save_layer(&conn, &layer, &[], false) {
                    Ok(saved) => {
                        if let Ok(layers) = store::list_layers(&conn) {
                            for l in layers {
                                if l.geom_type == "raster" && l.id != saved.id {
                                    let _ = store::set_visible(&conn, l.id.as_str(), false);
                                }
                            }
                        }
                        format!("basemap {}", saved.id)
                    }
                    Err(e) => format!("add failed: {e}"),
                }
            }
            Err(e) => format!("db open failed: {e}"),
        };
        self.refresh();
        self.push_log(outcome);
    }
}
