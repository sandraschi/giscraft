//! Modal dialogs (one open at a time) and their submit handlers' entry.
use super::*;
#[allow(unused_imports)]
use crate::tr;

/// Modal dialog state. Only one open at a time; Cancel closes without doing.
pub(crate) enum Dialog {
    None,
    /// Layer > Add Layer from File: a file and its coordinate system.
    ImportFile {
        path: String,
        crs: String,
    },
    /// Export the selected layer as GeoJSON in a chosen coordinate system.
    ExportLayer {
        crs: String,
    },
    XyzTile {
        name: String,
        url: String,
    },
    Scratch {
        name: String,
        geom: usize,
    },
    OsmDownload {
        key: String,
        value: String,
        use_view: bool,
    },
    Geocode {
        query: String,
        limit: String,
    },
    Wkt {
        text: String,
        layer_id: String,
    },
    ZoomTo {
        text: String,
    },
    Grid {
        south: String,
        west: String,
        north: String,
        east: String,
        cell_size_m: String,
        hex: bool,
        layer_id: String,
    },
    Nearest {
        source: String,
        target: String,
        output: String,
    },
    Geodesic {
        shape: String,
        lng: String,
        lat: String,
        radius_m: String,
        major_m: String,
        minor_m: String,
        bearing: String,
        lng2: String,
        lat2: String,
        layer_id: String,
    },
    Doppler {
        capture: String,
        layer_id: String,
    },
    Buffer {
        radius_m: String,
    },
    Clip {
        clip_layer: String,
        invert: bool,
    },
    Dissolve {
        by_field: String,
    },
    /// Walking directions on an .osm.pbf extract.
    Directions {
        from: String,
        to: String,
        pbf: String,
        mode: giscraft_core::routing::Profile,
        /// Public transport instead of `mode`.
        transit: bool,
        /// GTFS zip or folder for public transport.
        gtfs: String,
        /// Departure "HH:MM" for public transport; empty: now.
        depart: String,
    },
    /// How far can I get in so many minutes.
    Reach(crate::reach_ui::Ask),
    /// Offline import from a local .osm.pbf extract.
    PbfImport {
        path: String,
        filter: String,
        nodes_only: bool,
        view_only: bool,
    },
}

impl GisCraftApp {
    /// Render the open modal dialog, if any. Dialogs close on submit or
    /// cancel; the outcome always lands in the log. The dialog state is
    /// taken out of `self` first so arms can freely call `&mut self`.
    pub(crate) fn show_dialog(&mut self, ui: &mut egui::Ui) {
        if matches!(self.dialog, Dialog::None) {
            return;
        }
        let mut dlg = std::mem::replace(&mut self.dialog, Dialog::None);
        let mut keep = true;
        match &mut dlg {
            Dialog::None => {}
            Dialog::XyzTile { name, url } => {
                let mut submit: Option<(String, String)> = None;
                let mut cancel = false;
                egui::Window::new(tr("Add XYZ Tile Layer")).show(ui.ctx(), |ui| {
                    ui.label(tr("Name:"));
                    ui.text_edit_singleline(name);
                    ui.label(tr("URL template ({z}/{x}/{y}):"));
                    ui.text_edit_singleline(url);
                    ui.horizontal(|ui| {
                        if ui.button(tr("Add")).clicked() {
                            submit = Some((name.clone(), url.clone()));
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            cancel = true;
                        }
                    });
                });
                if let Some((n, u)) = submit {
                    self.add_xyz_layer(&n, &u);
                    keep = false;
                } else if cancel {
                    keep = false;
                }
            }
            Dialog::ImportFile { path, crs } => {
                let mut submit: Option<(String, Option<u16>)> = None;
                let mut cancel = false;
                egui::Window::new(tr("Add Layer from File")).show(ui.ctx(), |ui| {
                    ui.label(tr("GeoJSON, CSV, GPX or KML. Attributes are kept."));
                    ui.horizontal(|ui| {
                        ui.text_edit_singleline(path);
                        if ui.button(tr("Browse...")).clicked() {
                            if let Some(p) = rfd::FileDialog::new()
                                .add_filter(
                                    crate::tr("Vector data"),
                                    &["geojson", "json", "csv", "txt", "gpx", "kml"],
                                )
                                .pick_file()
                            {
                                *path = p.to_string_lossy().to_string();
                            }
                        }
                    });
                    ui.label(crate::tr(
                        "Coordinate system of the file (empty: WGS84, or what a GeoJSON declares):",
                    ));
                    ui.text_edit_singleline(crs);
                    let code = crs_hint(ui, crs);
                    ui.horizontal(|ui| {
                        let ok = !path.trim().is_empty() && code.is_ok();
                        if ui
                            .add_enabled(ok, egui::Button::new(tr("Import")))
                            .clicked()
                        {
                            submit = Some((path.trim().to_string(), code.ok().flatten()));
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            cancel = true;
                        }
                    });
                });
                if let Some((p, c)) = submit {
                    self.import_file(std::path::Path::new(&p), c);
                    keep = false;
                } else if cancel {
                    keep = false;
                }
            }
            Dialog::ExportLayer { crs } => {
                let mut submit: Option<u16> = None;
                let mut cancel = false;
                egui::Window::new(tr("Export Selected Layer")).show(ui.ctx(), |ui| {
                    ui.label(crate::trf(
                        "Layer: {layer}",
                        &[(
                            "layer",
                            self.selected
                                .clone()
                                .unwrap_or_else(|| crate::tr("(none selected)"))
                                .to_string()
                                .as_str(),
                        )],
                    ));
                    ui.label(tr("Coordinate system to write (empty: WGS84):"));
                    ui.text_edit_singleline(crs);
                    let code = crs_hint(ui, crs);
                    ui.horizontal(|ui| {
                        let ok = self.selected.is_some() && code.is_ok();
                        if ui
                            .add_enabled(ok, egui::Button::new(tr("Save as GeoJSON...")))
                            .clicked()
                        {
                            submit = Some(code.ok().flatten().unwrap_or(giscraft_core::crs::WGS84));
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            cancel = true;
                        }
                    });
                });
                if let Some(to) = submit {
                    let name = format!("{}.geojson", self.selected.clone().unwrap_or_default());
                    match rfd::FileDialog::new()
                        .add_filter("GeoJSON", &["geojson"])
                        .set_file_name(name)
                        .save_file()
                    {
                        Some(p) => self.export_layer_file(&p, to),
                        None => self.push_log("export cancelled".to_string()),
                    }
                    keep = false;
                } else if cancel {
                    keep = false;
                }
            }
            Dialog::Scratch { name, geom } => {
                let mut submit: Option<(String, String)> = None;
                let mut cancel = false;
                egui::Window::new(tr("New Scratch Layer")).show(ui.ctx(), |ui| {
                    ui.label(tr("Name:"));
                    ui.text_edit_singleline(name);
                    ui.label(tr("Geometry:"));
                    for (i, kind) in GEOM_KINDS.iter().enumerate() {
                        if ui.selectable_label(*geom == i, *kind).clicked() {
                            *geom = i;
                        }
                    }
                    ui.horizontal(|ui| {
                        if ui.button(tr("Create")).clicked() {
                            let g = GEOM_KINDS.get(*geom).unwrap_or(&"point").to_string();
                            submit = Some((name.clone(), g));
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            cancel = true;
                        }
                    });
                });
                if let Some((n, g)) = submit {
                    self.add_scratch_layer(&n, &g);
                    keep = false;
                } else if cancel {
                    keep = false;
                }
            }
            Dialog::OsmDownload {
                key,
                value,
                use_view,
            } => {
                let mut submit: Option<(String, String, bool)> = None;
                let mut cancel = false;
                egui::Window::new(tr("Download OSM features")).show(ui.ctx(), |ui| {
                    ui.label(tr("Tag key:"));
                    ui.text_edit_singleline(key);
                    ui.label(tr("Tag value:"));
                    ui.text_edit_singleline(value);
                    ui.label(tr("Common POIs (tap to fill):"));
                    ui.horizontal_wrapped(|ui| {
                        for (label, k, v) in [
                            (crate::n_("Cafes"), "amenity", "cafe"),
                            (crate::n_("Pharmacies"), "amenity", "pharmacy"),
                            (crate::n_("Bike shops"), "shop", "bicycle"),
                            (crate::n_("Restaurants"), "amenity", "restaurant"),
                            (crate::n_("Bars"), "amenity", "bar"),
                            (crate::n_("ATMs"), "amenity", "atm"),
                            (crate::n_("Locksmiths"), "craft", "locksmith"),
                            (crate::n_("Bakeries"), "shop", "bakery"),
                            (crate::n_("Supermarkets"), "shop", "supermarket"),
                        ] {
                            if ui.button(tr(label)).clicked() {
                                *key = k.to_string();
                                *value = v.to_string();
                            }
                        }
                    });
                    ui.checkbox(use_view, tr("Restrict to map canvas extent"));
                    ui.horizontal(|ui| {
                        if ui.button(tr("Download")).clicked() {
                            submit = Some((key.clone(), value.clone(), *use_view));
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            cancel = true;
                        }
                    });
                });
                if let Some((k, v, uv)) = submit {
                    self.start_osm_download(&k, &v, uv);
                    keep = false;
                } else if cancel {
                    keep = false;
                }
            }
            Dialog::Geocode { query, limit } => {
                let mut submit: Option<(String, u8)> = None;
                let mut cancel = false;
                egui::Window::new(tr("Geocode places to layer")).show(ui.ctx(), |ui| {
                    ui.label(tr("Place query:"));
                    ui.text_edit_singleline(query);
                    ui.label(tr("Limit (1-50):"));
                    ui.text_edit_singleline(limit);
                    ui.horizontal(|ui| {
                        if ui.button(tr("Geocode")).clicked() {
                            let lim = limit.trim().parse::<u8>().unwrap_or(0);
                            submit = Some((query.clone(), lim));
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            cancel = true;
                        }
                    });
                });
                if let Some((q, lim)) = submit {
                    if lim == 0 || lim > 50 {
                        self.push_log("limit must be 1..50".to_string());
                    } else {
                        self.start_geocode(&q, lim);
                        keep = false;
                    }
                } else if cancel {
                    keep = false;
                }
            }
            Dialog::Wkt { text, layer_id } => {
                let mut submit = false;
                let mut cancel = false;
                egui::Window::new(tr("Show WKT as layer")).show(ui.ctx(), |ui| {
                    ui.label(tr("WKT (POINT / LINESTRING / POLYGON + MULTI, 2D):"));
                    ui.text_edit_multiline(text);
                    ui.label(tr("Layer id:"));
                    ui.text_edit_singleline(layer_id);
                    ui.horizontal(|ui| {
                        if ui.button(tr("Show")).clicked() {
                            submit = true;
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            cancel = true;
                        }
                    });
                });
                if submit {
                    let id = if layer_id.trim().is_empty() {
                        "wkt".to_string()
                    } else {
                        layer_id.trim().to_string()
                    };
                    let body = text.clone();
                    self.submit_wkt(&body, &id);
                    keep = false;
                } else if cancel {
                    keep = false;
                }
            }
            Dialog::ZoomTo { text } => {
                let mut submit = false;
                let mut cancel = false;
                let mut pick: Option<String> = None;
                egui::Window::new(tr("Go to place")).show(ui.ctx(), |ui| {
                    ui.label(tr("Place name or lat, lng (e.g. Tokyo, or 35.68, 139.77):"));
                    let resp = ui.text_edit_singleline(text);
                    // Ctrl+G then type: the field takes focus when the dialog opens empty.
                    if text.is_empty() && ui.memory(|m| m.focused().is_none()) {
                        resp.request_focus();
                    }
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        submit = true;
                    }
                    ui.horizontal_wrapped(|ui| {
                        for c in [
                            "Wien", "Graz", "Tokyo", "Kyoto", "Osaka", "Berlin", "London", "Paris",
                        ] {
                            if ui.small_button(c).clicked() {
                                pick = Some(c.to_string());
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        if ui.button(tr("Go")).clicked() {
                            submit = true;
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            cancel = true;
                        }
                    });
                });
                if let Some(c) = pick {
                    self.go_to(&c);
                    keep = false;
                } else if submit {
                    let body = text.clone();
                    self.go_to(&body);
                    keep = false;
                } else if cancel {
                    keep = false;
                }
            }
            Dialog::Grid {
                south,
                west,
                north,
                east,
                cell_size_m,
                hex,
                layer_id,
            } => {
                let mut submit = false;
                let mut cancel = false;
                egui::Window::new(tr("Create grid")).show(ui.ctx(), |ui| {
                    ui.horizontal(|ui| {
                        ui.label(tr("South:"));
                        ui.text_edit_singleline(south);
                        ui.label(tr("West:"));
                        ui.text_edit_singleline(west);
                    });
                    ui.horizontal(|ui| {
                        ui.label(tr("North:"));
                        ui.text_edit_singleline(north);
                        ui.label(tr("East:"));
                        ui.text_edit_singleline(east);
                    });
                    ui.horizontal(|ui| {
                        ui.label(tr("Cell size (m):"));
                        ui.text_edit_singleline(cell_size_m);
                        ui.checkbox(hex, tr("Hex (unchecked = rectangles)"));
                    });
                    ui.horizontal(|ui| {
                        ui.label(tr("Layer id:"));
                        ui.text_edit_singleline(layer_id);
                    });
                    ui.horizontal(|ui| {
                        if ui.button(tr("Build")).clicked() {
                            submit = true;
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            cancel = true;
                        }
                    });
                });
                if submit {
                    let args = (
                        south.clone(),
                        west.clone(),
                        north.clone(),
                        east.clone(),
                        cell_size_m.clone(),
                        *hex,
                        if layer_id.trim().is_empty() {
                            "grid".to_string()
                        } else {
                            layer_id.trim().to_string()
                        },
                    );
                    self.submit_grid(args);
                    keep = false;
                } else if cancel {
                    keep = false;
                }
            }
            Dialog::Nearest {
                source,
                target,
                output,
            } => {
                let mut submit = false;
                let mut cancel = false;
                egui::Window::new(tr("Nearest neighbor join")).show(ui.ctx(), |ui| {
                    ui.label(tr("Source layer (hubs start here):"));
                    ui.text_edit_singleline(source);
                    ui.label(tr("Target layer (nearest match):"));
                    ui.text_edit_singleline(target);
                    ui.label(tr("Output layer (empty = <source>-nearest):"));
                    ui.text_edit_singleline(output);
                    ui.horizontal(|ui| {
                        if ui.button(tr("Join")).clicked() {
                            submit = true;
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            cancel = true;
                        }
                    });
                });
                if submit {
                    let args = (source.clone(), target.clone(), output.clone());
                    self.submit_nearest(args);
                    keep = false;
                } else if cancel {
                    keep = false;
                }
            }
            Dialog::Geodesic {
                shape,
                lng,
                lat,
                radius_m,
                major_m,
                minor_m,
                bearing,
                lng2,
                lat2,
                layer_id,
            } => {
                let mut submit = false;
                let mut cancel = false;
                egui::Window::new(tr("Geodesic shape")).show(ui.ctx(), |ui| {
                    ui.label(tr("Shape: circle, ellipse or line:"));
                    ui.text_edit_singleline(shape);
                    ui.horizontal(|ui| {
                        ui.label(tr("Center lng:"));
                        ui.text_edit_singleline(lng);
                        ui.label(tr("Center lat:"));
                        ui.text_edit_singleline(lat);
                    });
                    ui.horizontal(|ui| {
                        ui.label(tr("Circle radius (m):"));
                        ui.text_edit_singleline(radius_m);
                    });
                    ui.horizontal(|ui| {
                        ui.label(tr("Ellipse major/minor/bearing:"));
                        ui.text_edit_singleline(major_m);
                        ui.text_edit_singleline(minor_m);
                        ui.text_edit_singleline(bearing);
                    });
                    ui.horizontal(|ui| {
                        ui.label(tr("Line end lng/lat:"));
                        ui.text_edit_singleline(lng2);
                        ui.text_edit_singleline(lat2);
                    });
                    ui.horizontal(|ui| {
                        ui.label(tr("Layer id:"));
                        ui.text_edit_singleline(layer_id);
                    });
                    ui.horizontal(|ui| {
                        if ui.button(tr("Build")).clicked() {
                            submit = true;
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            cancel = true;
                        }
                    });
                });
                if submit {
                    let args = (
                        shape.clone(),
                        lng.clone(),
                        lat.clone(),
                        radius_m.clone(),
                        major_m.clone(),
                        minor_m.clone(),
                        bearing.clone(),
                        lng2.clone(),
                        lat2.clone(),
                        if layer_id.trim().is_empty() {
                            "geodesic".to_string()
                        } else {
                            layer_id.trim().to_string()
                        },
                    );
                    self.submit_geodesic(args);
                    keep = false;
                } else if cancel {
                    keep = false;
                }
            }
            Dialog::Doppler { capture, layer_id } => {
                let mut submit = false;
                let mut cancel = false;
                let mut picked: Option<String> = None;
                egui::Window::new(tr("Doppler locate")).show(ui.ctx(), |ui| {
                    ui.label(tr("Capture JSON (tracks + curves):"));
                    ui.horizontal(|ui| {
                        ui.text_edit_singleline(capture);
                        if ui.button(tr("Browse...")).clicked() {
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter("JSON", &["json"])
                                .pick_file()
                            {
                                picked = Some(path.to_string_lossy().to_string());
                            }
                        }
                    });
                    ui.label(tr("Output layer (bbox = current canvas):"));
                    ui.text_edit_singleline(layer_id);
                    ui.horizontal(|ui| {
                        if ui.button(tr("Locate")).clicked() {
                            submit = true;
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            cancel = true;
                        }
                    });
                });
                if let Some(p) = picked {
                    *capture = p;
                }
                if submit {
                    let id = if layer_id.trim().is_empty() {
                        "doppler-hits".to_string()
                    } else {
                        layer_id.trim().to_string()
                    };
                    let path = capture.clone();
                    self.submit_doppler(&path, &id);
                    keep = false;
                } else if cancel {
                    keep = false;
                }
            }
            Dialog::Buffer { radius_m } => {
                let mut cancel = false;
                let mut submit: Option<f64> = None;
                egui::Window::new(tr("Buffer")).show(ui.ctx(), |ui| {
                    ui.label(tr("Distance in meters (selected layer; points become circles, lines and polygons are buffered, negative shrinks polygons):"));
                    ui.text_edit_singleline(radius_m);
                    ui.horizontal(|ui| {
                        if ui.button(tr("Buffer")).clicked() {
                            if let Ok(r) = radius_m.trim().parse::<f64>() {
                                submit = Some(r);
                            } else {
                                self.push_log("radius must be a number".to_string());
                            }
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            cancel = true;
                        }
                    });
                });
                if let Some(r) = submit {
                    self.run_buffer(r);
                    keep = false;
                } else if cancel {
                    keep = false;
                }
            }
            Dialog::Clip { clip_layer, invert } => {
                let mut go = None;
                let mut cancel = false;
                let others: Vec<String> = self
                    .layers
                    .iter()
                    .map(|l| l.id.clone())
                    .filter(|id| Some(id) != self.selected.as_ref())
                    .collect();
                egui::Window::new(tr("Clip")).show(ui.ctx(), |ui| {
                    ui.label(tr("Clip the selected layer by the polygons of:"));
                    egui::ComboBox::from_label(crate::tr("Clip layer"))
                        .selected_text(if clip_layer.is_empty() {
                            crate::tr("(choose a layer)")
                        } else {
                            clip_layer.clone()
                        })
                        .show_ui(ui, |ui| {
                            for id in &others {
                                ui.selectable_value(clip_layer, id.clone(), id);
                            }
                        });
                    ui.checkbox(invert, tr("Keep what lies outside instead"));
                    ui.horizontal(|ui| {
                        if ui.button(tr("Clip")).clicked() {
                            go = Some((clip_layer.clone(), *invert));
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            cancel = true;
                        }
                    });
                });
                if let Some((c, inv)) = go {
                    if c.is_empty() {
                        self.push_log("choose a clip layer".to_string());
                    } else {
                        self.run_clip(c, inv);
                        keep = false;
                    }
                } else if cancel {
                    keep = false;
                }
            }
            Dialog::Directions {
                from,
                to,
                pbf,
                mode,
                transit,
                gtfs,
                depart,
            } => {
                let mut go = false;
                let mut cancel = false;
                let mut locate = false;
                let mut centre = false;
                let here_label = self
                    .here
                    .as_ref()
                    .map_or_else(|| crate::tr("not set").to_string(), |f| f.label());
                egui::Window::new(tr("Directions")).show(ui.ctx(), |ui| {
                    ui.label(crate::trf("My position: {here_label}", &[("here_label", here_label.to_string().as_str())]));
                    ui.horizontal(|ui| {
                        if ui.button(tr("Locate me (Ctrl+L)")).clicked() {
                            locate = true;
                        }
                        if ui.button(tr("Use map centre")).clicked() {
                            centre = true;
                        }
                    });
                    let l = ui.label(tr("From (here, a place, or lat, lng):"));
                    ui.text_edit_singleline(from).labelled_by(l.id);
                    ui.horizontal(|ui| {
                        use giscraft_core::routing::Profile;
                        ui.label(tr("By:"));
                        for (p, label) in [(Profile::Foot, crate::tr("Walk")), (Profile::Bike, crate::tr("Bike")), (Profile::Car, crate::tr("Car"))] {
                            if ui.radio(!*transit && *mode == p, label).clicked() {
                                *mode = p;
                                *transit = false;
                            }
                        }
                        if ui.radio(*transit, tr("Train / bus")).clicked() {
                            *transit = true;
                        }
                    });
                    let l = ui.label(tr("To:"));
                    ui.text_edit_singleline(to).labelled_by(l.id);
                    if *transit {
                        let l = ui.label(tr("Timetable (GTFS zip, e.g. Toei-Train-GTFS.zip):"));
                        ui.horizontal(|ui| {
                            ui.text_edit_singleline(gtfs).labelled_by(l.id);
                            if ui.button(tr("Browse...")).clicked() {
                                if let Some(p) = rfd::FileDialog::new().add_filter("GTFS", &["zip"]).pick_file() {
                                    *gtfs = p.to_string_lossy().to_string();
                                }
                            }
                        });
                        let l = ui.label(tr("Leave at (HH:MM, empty: now):"));
                        ui.text_edit_singleline(depart).labelled_by(l.id);
                    } else {
                        let l = ui.label(
                            tr("Map data (.osm.pbf; the first route prepares it, later ones are instant):"),
                        );
                        ui.horizontal(|ui| {
                            ui.text_edit_singleline(pbf).labelled_by(l.id);
                            if ui.button(tr("Browse...")).clicked() {
                                if let Some(p) = rfd::FileDialog::new()
                                    .add_filter("OSM PBF", &["pbf"])
                                    .pick_file()
                                {
                                    *pbf = p.to_string_lossy().to_string();
                                }
                            }
                        });
                        if !std::path::Path::new(pbf.trim()).is_file() {
                            if let Some(file) = self.region_download(ui) {
                                *pbf = file;
                            }
                        }
                    }
                    ui.horizontal(|ui| {
                        if ui.button(tr("Route")).clicked() {
                            go = true;
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            cancel = true;
                        }
                    });
                });
                if locate {
                    self.locate_me();
                }
                if centre {
                    let (lng, lat) = (self.center_lng, self.center_lat);
                    self.set_here(lng, lat, "map");
                }
                if go && *transit {
                    self.transit_gtfs = gtfs.trim().to_string();
                    if self.run_transit(
                        from.trim().to_string(),
                        to.trim().to_string(),
                        gtfs.trim().to_string(),
                        depart.trim().to_string(),
                    ) {
                        keep = false;
                    }
                } else if go {
                    self.routing_pbf = pbf.trim().to_string();
                    if self.run_route(
                        from.trim().to_string(),
                        to.trim().to_string(),
                        pbf.trim().to_string(),
                        *mode,
                    ) {
                        keep = false;
                    }
                } else if cancel {
                    keep = false;
                }
            }
            Dialog::Reach(ask) => {
                keep = self.reach_dialog(ui.ctx(), ask);
            }
            Dialog::PbfImport {
                path,
                filter,
                nodes_only,
                view_only,
            } => {
                let mut go = false;
                let mut cancel = false;
                egui::Window::new(tr("Import OSM Extract (.osm.pbf)")).show(ui.ctx(), |ui| {
                    ui.label(tr("Offline: read tagged features from a local extract (e.g. a Geofabrik download)."));
                    ui.horizontal(|ui| {
                        ui.text_edit_singleline(path);
                        if ui.button(tr("Browse...")).clicked() {
                            if let Some(p) = rfd::FileDialog::new().add_filter("OSM PBF", &["pbf"]).pick_file() {
                                *path = p.to_string_lossy().to_string();
                            }
                        }
                    });
                    ui.label(tr("Tag filter (key or key=value, comma = or):"));
                    ui.text_edit_singleline(filter);
                    ui.checkbox(nodes_only, tr("Points only (skip ways, one pass)"));
                    ui.checkbox(view_only, tr("Only the current map view"));
                    ui.horizontal(|ui| {
                        if ui.button(tr("Import")).clicked() {
                            go = true;
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            cancel = true;
                        }
                    });
                });
                if go {
                    let bbox = if *view_only { self.view_bbox() } else { None };
                    if self.run_pbf_import(
                        path.trim().to_string(),
                        filter.trim().to_string(),
                        !*nodes_only,
                        bbox,
                    ) {
                        keep = false;
                    }
                } else if cancel {
                    keep = false;
                }
            }
            Dialog::Dissolve { by_field } => {
                let mut go = None;
                let mut cancel = false;
                egui::Window::new(tr("Dissolve")).show(ui.ctx(), |ui| {
                    ui.label(tr("Merge the selected layer's polygons. Group by attribute (empty = one area):"));
                    ui.text_edit_singleline(by_field);
                    ui.horizontal(|ui| {
                        if ui.button(tr("Dissolve")).clicked() {
                            go = Some(by_field.trim().to_string());
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            cancel = true;
                        }
                    });
                });
                if let Some(f) = go {
                    self.run_dissolve((!f.is_empty()).then_some(f));
                    keep = false;
                } else if cancel {
                    keep = false;
                }
            }
        }
        if keep {
            self.dialog = dlg;
        }
    }
}

/// Under a CRS field: the system's name, or why the text is not one.
/// Ok(None) for an empty field (WGS84 / declared).
fn crs_hint(ui: &mut egui::Ui, text: &str) -> Result<Option<u16>, String> {
    if text.trim().is_empty() {
        ui.label(tr("WGS84 (EPSG:4326)"));
        return Ok(None);
    }
    match giscraft_core::crs::parse_code(text) {
        Ok(c) => {
            ui.label(format!(
                "EPSG:{c}: {}",
                giscraft_core::crs::name(c).unwrap_or("known system")
            ));
            Ok(Some(c))
        }
        Err(e) => {
            ui.colored_label(ui.visuals().error_fg_color, e.to_string());
            Err(e.to_string())
        }
    }
}
