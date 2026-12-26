//! Panels and windows drawn each frame: modals, status bar, docks, map canvas.
use super::*;
#[allow(unused_imports)]
use crate::tr;

/// (name, one-line description) of a processing tool.
type Tool = (&'static str, &'static str);

/// The toolbox, grouped by what you want to do.
const TOOL_GROUPS: &[(&str, &[Tool])] = &[
    (
        crate::n_("Get data"),
        &[
            (
                crate::n_("Download OSM features"),
                crate::n_("Overpass tag query into a new layer"),
            ),
            (
                crate::n_("Geocode places to layer"),
                crate::n_("Photon search into a point layer"),
            ),
        ],
    ),
    (
        crate::n_("Find the way"),
        &[
            (
                crate::n_("Directions"),
                crate::n_("Offline walk, bike or car route to a place (.osm.pbf)"),
            ),
            (
                crate::n_("How far can I get?"),
                crate::n_("The area within 10, 20 or 30 minutes"),
            ),
            (
                crate::n_("Departures nearby"),
                crate::n_("The next trains and buses around you"),
            ),
        ],
    ),
    (
        crate::n_("Edit shapes"),
        &[
            (
                crate::n_("Buffer"),
                crate::n_("Buffer points, lines or polygons in meters"),
            ),
            (
                crate::n_("Clip"),
                crate::n_("Cut a layer by another layer's polygons"),
            ),
            (
                crate::n_("Dissolve"),
                crate::n_("Merge polygons, optionally by attribute"),
            ),
        ],
    ),
    (
        crate::n_("Analyse"),
        &[
            (
                crate::n_("Nearest neighbor join"),
                crate::n_("Hub lines to closest features"),
            ),
            (
                crate::n_("Create grid"),
                crate::n_("Rect or hex grid over a bbox"),
            ),
            (
                crate::n_("Geodesic shape"),
                crate::n_("True-distance circle, ellipse or line"),
            ),
            (
                crate::n_("Doppler locate"),
                crate::n_("Match curves to ADS-B tracks (colsto method)"),
            ),
        ],
    ),
];

impl GisCraftApp {
    /// Help modals, palette actions, About and Configuration windows.
    pub(crate) fn show_windows(&mut self, ui: &mut egui::Ui) {
        self.help.show_help_center(ui.ctx());
        self.help.show_shortcuts_modal(ui.ctx());
        self.help.show_licenses_modal(ui.ctx());
        if let Some(action) = self.help.show_command_palette(ui.ctx()) {
            use help_view::PaletteAction;
            match action {
                PaletteAction::OpenHelp(tab) => self.help.open_tab(tab),
                PaletteAction::OpenShortcuts => self.help.show_shortcuts = true,
                PaletteAction::OpenLicenses => self.help.show_licenses = true,
                PaletteAction::OpenAbout => self.show_about = true,
                PaletteAction::Refresh => {
                    self.refresh();
                    self.push_log("refreshed".to_string());
                }
                PaletteAction::ZoomIn => {
                    self.zoom = (self.zoom + 1.0).clamp(2.0, 19.0);
                    self.status = "zoom".to_string();
                }
                PaletteAction::ZoomOut => {
                    self.zoom = (self.zoom - 1.0).clamp(2.0, 19.0);
                    self.status = "zoom".to_string();
                }
                PaletteAction::FitData => {
                    self.fit_only = None;
                    self.fit_requested = true;
                }
                PaletteAction::LocateMe => {
                    self.locate_me();
                }
                PaletteAction::FollowMe => {
                    self.toggle_follow();
                }
                PaletteAction::Directions => {
                    self.open_directions();
                }
                PaletteAction::Reach => self.open_reach(),
                PaletteAction::Departures => self.toggle_departures(),
                PaletteAction::GoToPlace => {
                    self.dialog = Dialog::ZoomTo {
                        text: String::new(),
                    };
                }
                PaletteAction::ToggleAttributes => {
                    self.show_attributes = !self.show_attributes;
                }
                PaletteAction::ToggleLeftPanel => {
                    self.show_left_panel = !self.show_left_panel;
                }
                PaletteAction::ToggleRightPanel => {
                    self.show_right_panel = !self.show_right_panel;
                }
                PaletteAction::ResetVienna => {
                    self.center_lng = 16.3738;
                    self.center_lat = 48.2082;
                    self.zoom = 15.0;
                    self.status = "reset".to_string();
                }
                PaletteAction::ToggleChat => {
                    self.chat_dock.open = !self.chat_dock.open;
                }
                PaletteAction::ShowAllLayers => self.set_all_visible(true),
                PaletteAction::HideAllLayers => self.set_all_visible(false),
                PaletteAction::RemoveSelectedLayer => self.remove_selected(),
                PaletteAction::ZoomToSelectedLayer => self.zoom_to_selected(),
                PaletteAction::OpenOsmDownload => {
                    self.dialog = Dialog::OsmDownload {
                        key: "amenity".to_string(),
                        value: "pharmacy".to_string(),
                        use_view: true,
                    };
                }
                PaletteAction::OpenGeocode => {
                    self.dialog = Dialog::Geocode {
                        query: String::new(),
                        limit: "5".to_string(),
                    };
                }
                PaletteAction::OpenWkt => {
                    self.dialog = Dialog::Wkt {
                        text: String::new(),
                        layer_id: "wkt".to_string(),
                    };
                }
                PaletteAction::OpenConfig => self.show_settings = true,
                PaletteAction::OpenLlmSettings => self.show_llm_settings = true,
                PaletteAction::ToggleBoard => self.board.toggle(),
                PaletteAction::FindPlaces => self.find.toggle(),
                PaletteAction::ToggleTheme => self.skin.toggle_daylight(),
                PaletteAction::OpenSetup => self.onboard.reopen(&self.setup),
            }
        }
        if self.show_about {
            egui::Window::new(tr("About GISCraft")).show(ui.ctx(), |ui| {
                ui.label(format!("GISCraft {}", env!("CARGO_PKG_VERSION")));
                ui.label(crate::tr(
                    "Desktop GIS workbench: clean-room pure-Rust spatial core.",
                ));
                ui.label(crate::tr(
                    "100% Safe Rust (#![deny(clippy::unwrap_used, expect_used, panic)]).",
                ));
                ui.label(tr("CLI + MCP (stdio) + native egui, one command bus."));
                ui.label(crate::tr(
                    "License: MIT OR Apache-2.0 | Tiles: (c) OpenStreetMap contributors (ODbL).",
                ));
                ui.label(crate::tr(
                    "Workflow: overpass.query --live --ingest, then Fit data.",
                ));
                if ui.button(tr("Close")).clicked() {
                    self.show_about = false;
                }
            });
        }
        if self.show_settings {
            egui::Window::new(tr("Configuration")).show(ui.ctx(), |ui| {
                ui.label(tr("Effective endpoints (read-only this session):"));
                ui.monospace(format!("project db : {}", self.db_path));
                ui.monospace(format!(
                    "tiles      : {}",
                    giscraft_core::tiles::tile_url_template()
                ));
                ui.monospace(format!(
                    "photon     : {}",
                    giscraft_core::geocode::photon_base()
                ));
                ui.monospace(format!(
                    "overpass   : {}",
                    giscraft_core::overpass::overpass_url()
                ));
                ui.label(tr("Override via environment before launch:"));
                ui.monospace("GISCRAFT_DB / GISCRAFT_TILES_URL / GISCRAFT_PHOTON_URL / GISCRAFT_OVERPASS_URL");
                ui.label(tr("Restart the app to apply changes."));
                ui.monospace(format!(
                    "setup file : {}",
                    giscraft_core::setup::setup_path().display()
                ));
                ui.separator();
                ui.label(egui::RichText::new(tr("Look")).strong());
                skins::skin_settings_card(ui, &mut self.skin);
                if ui.button(tr("Close")).clicked() {
                    self.show_settings = false;
                }
            });
        }
    }

    /// Bottom status bar with the last log line.
    pub(crate) fn status_bar(&mut self, ui: &mut egui::Ui) {
        // Bottom status + log (QGIS status bar + Log Messages parity)
        egui::Panel::bottom("statusbar").show(ui, |ui| {
            let db_name = std::path::Path::new(&self.db_path)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| self.db_path.clone());
            ui.horizontal(|ui| {
                // Web Mercator scale at 96 dpi: meters/px * px/m.
                let mpp = tiles::meters_per_pixel(self.center_lat, self.zoom);
                let (bar_m, _bar_px) = tiles::nice_scale_bar(mpp, 140.0);
                let bar_label = if bar_m >= 1000.0 {
                    format!("{:.0} km", bar_m / 1000.0)
                } else {
                    format!("{:.0} m", bar_m)
                };
                ui.label(format!(
                    "{} | EPSG:3857 | z{:.1} 1:{} | bar {} | {}",
                    db_name,
                    self.zoom,
                    (mpp * 3779.527).round() as u64,
                    bar_label,
                    self.status.clone()
                ));
                if let Some(last) = self.log.last() {
                    ui.separator();
                    ui.monospace(last.clone());
                }
            });
        });
    }

    /// Left stack: browser and layers docks.
    pub(crate) fn left_docks(&mut self, ui: &mut egui::Ui) {
        // Left: Browser + Layers docks (QGIS default left stack)
        egui::Panel::left("browser_layers")
            .resizable(true)
            .default_size(270.0)
            .size_range(170.0..=420.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.add_space(6.0);
                        let pal = self.skin.palette();
                        skins::skin_card(ui, &pal, |ui| {
                            ui.set_width(ui.available_width());
                            crate::look::section_header(
                                ui,
                                &self.skin.palette(),
                                &tr("Quick Start"),
                            );
                            ui.horizontal_wrapped(|ui| {
                                if ui.button(tr("Find places (F3)")).clicked() {
                                    self.find.toggle();
                                }
                                if ui.button(tr("Go to... (Ctrl+G)")).clicked() {
                                    self.dialog = Dialog::ZoomTo {
                                        text: String::new(),
                                    };
                                }
                            });
                        });
                        ui.add_space(10.0);
                        skins::skin_card(ui, &pal, |ui| {
                            ui.set_width(ui.available_width());
                            crate::look::section_header(ui, &self.skin.palette(), &tr("Layers"));
                            let mut toggle: Option<(String, bool)> = None;
                            let mut remove_id: Option<String> = None;
                            let mut idx = 0_usize;
                            while idx < self.layers.len() {
                                let (id, name, mut visible, features) = if let Some(row) =
                                    self.layers.get(idx)
                                {
                                    (row.id.clone(), row.name.clone(), row.visible, row.features)
                                } else {
                                    idx += 1;
                                    continue;
                                };
                                ui.horizontal(|ui| {
                                    ui.colored_label(self.layer_draw_color(&id), "●");
                                    let shown = ui.checkbox(&mut visible, "");
                                    shown.widget_info(|| {
                                        egui::WidgetInfo::selected(
                                            egui::Role::CheckBox,
                                            true,
                                            visible,
                                            name.as_str(),
                                        )
                                    });
                                    if shown.on_hover_text(tr("Show or hide")).changed() {
                                        toggle = Some((id.clone(), visible));
                                    }
                                    // The name selects the layer; basemaps have no features to count.
                                    let text = if features > 0 {
                                        format!("{name} ({features})")
                                    } else {
                                        name.clone()
                                    };
                                    if ui
                                        .selectable_label(self.selected.as_ref() == Some(&id), text)
                                        .clicked()
                                    {
                                        self.selected = Some(id.clone());
                                        let layer_id = id.clone();
                                        self.selected_feature = match self.selected_feature {
                                            Some(idx) => match self.features.get(idx) {
                                                Some(feature) if feature.layer_id == layer_id => {
                                                    Some(idx)
                                                }
                                                _ => None,
                                            },
                                            None => None,
                                        };
                                    }
                                });
                                if self.selected.as_ref() == Some(&id)
                                    && ui.button(tr("Remove selected")).clicked()
                                {
                                    remove_id = Some(id.clone());
                                }
                                idx += 1;
                            }
                            if let Some((id, visible)) = toggle {
                                match self
                                    .open_db()
                                    .and_then(|c| store::set_visible(&c, id.as_str(), visible))
                                {
                                    Ok(true) => {
                                        self.history.record(undo::Edit::Visible(vec![(
                                            id.clone(),
                                            !visible,
                                            visible,
                                        )]));
                                        self.refresh();
                                    }
                                    Ok(false) => self.push_log(format!("not found: {id}")),
                                    Err(e) => self.push_log(format!("visible failed: {e}")),
                                }
                            }
                            if let Some(id) = remove_id {
                                self.remove_layer_undoable(&id);
                            }
                            if ui.button(tr("Add OSM data...")).clicked() {
                                self.dialog = Dialog::OsmDownload {
                                    key: String::new(),
                                    value: String::new(),
                                    use_view: true,
                                };
                            }
                            ui.horizontal(|ui| {
                                if ui.button(tr("Fit data")).clicked() {
                                    self.fit_requested = true;
                                }
                                if ui.button(tr("Refresh (F5)")).clicked() {
                                    self.refresh();
                                    self.push_log("refreshed".to_string());
                                }
                            });
                            if ui.button(tr("Attribute table (F6)")).clicked() {
                                self.show_attributes = !self.show_attributes;
                            }
                            if let Some(feat) =
                                self.selected_feature.and_then(|i| self.features.get(i))
                            {
                                let title = if feat.name.trim().is_empty() {
                                    crate::trf(
                                        "{kind} feature",
                                        &[("kind", feat.kind.to_string().as_str())],
                                    )
                                } else {
                                    feat.name.clone()
                                };
                                let note =
                                    format!("{:.5}, {:.5} ({})", feat.lat, feat.lng, feat.kind);
                                let layer = Some(feat.layer_id.clone());
                                if ui
                                    .button(tr("Pin selected to Board..."))
                                    .on_hover_text(tr(
                                        "Create a Kanban card linked to this map feature",
                                    ))
                                    .clicked()
                                {
                                    self.board.open_with_draft(title, note, layer);
                                }
                            }
                        });
                    });
            });
    }

    /// Right stack: layer styling and processing toolbox.
    pub(crate) fn right_docks(&mut self, ui: &mut egui::Ui) {
        // Right: Layer Styling + Processing Toolbox (QGIS default right stack)
        egui::Panel::right("styling_processing")
            .resizable(true)
            .default_size(280.0)
            .size_range(200.0..=480.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.add_space(6.0);
                        let pal = self.skin.palette();
                        skins::skin_card(ui, &pal, |ui| {
                            ui.set_width(ui.available_width());
                            crate::look::section_header(
                                ui,
                                &self.skin.palette(),
                                &tr("Layer Styling"),
                            );
                            if let Some(id) = self.selected.clone() {
                                let stored = self
                                    .layers
                                    .iter()
                                    .find(|l| l.id == id)
                                    .map(|l| l.color.clone())
                                    .unwrap_or_default();
                                let (r, g, b) = tiles::parse_layer_color(&stored)
                                    .unwrap_or(None)
                                    .unwrap_or_else(|| tiles::layer_color(&id));
                                let mut rgb = [r, g, b];
                                ui.label(crate::trf(
                                    "Single symbol: {id}",
                                    &[("id", id.to_string().as_str())],
                                ));
                                if ui.color_edit_button_srgb(&mut rgb).changed() {
                                    let hex =
                                        format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]);
                                    match self
                                        .open_db()
                                        .and_then(|c| store::set_color(&c, &id, &hex))
                                    {
                                        Ok(true) => {
                                            self.history.record(undo::Edit::Color {
                                                id: id.clone(),
                                                before: stored.clone(),
                                                after: hex.clone(),
                                            });
                                            self.refresh();
                                            self.push_log(format!("color {id} -> {hex}"));
                                        }
                                        Ok(false) => {
                                            self.push_log("color failed: no such layer".to_string())
                                        }
                                        Err(e) => self.push_log(format!("color failed: {e}")),
                                    }
                                }
                                self.style_controls(ui, &id);
                                self.classify_controls(ui, &id);
                                if !stored.is_empty() && ui.button(tr("Reset to palette")).clicked()
                                {
                                    match self.open_db().and_then(|c| store::set_color(&c, &id, ""))
                                    {
                                        Ok(_) => {
                                            self.history.record(undo::Edit::Color {
                                                id: id.clone(),
                                                before: stored.clone(),
                                                after: String::new(),
                                            });
                                            self.refresh();
                                            self.push_log(format!("color {id} reset to palette"));
                                        }
                                        Err(e) => self.push_log(format!("color failed: {e}")),
                                    }
                                }
                            } else {
                                ui.label(tr("Select a layer to style its symbol color."));
                            }
                        });
                        ui.add_space(10.0);
                        skins::skin_card(ui, &pal, |ui| {
                            ui.set_width(ui.available_width());
                            crate::look::section_header(
                                ui,
                                &self.skin.palette(),
                                &tr("Processing Toolbox"),
                            );
                            ui.horizontal(|ui| {
                                let l = ui.label(tr("Search:"));
                                ui.text_edit_singleline(&mut self.toolbox_query)
                                    .labelled_by(l.id);
                            });
                            let query = self.toolbox_query.trim().to_lowercase();
                            let mut open: Option<Dialog> = None;
                            let mut chosen: Option<&'static str> = None;
                            for (n, (group, tools)) in TOOL_GROUPS.iter().enumerate() {
                                let hits: Vec<&(&'static str, &'static str)> = tools
                                    .iter()
                                    .filter(|(name, about)| {
                                        query.is_empty()
                                            || [*name, *about].iter().any(|t| {
                                                t.to_lowercase().contains(&query)
                                                    || tr(t).to_lowercase().contains(&query)
                                            })
                                    })
                                    .collect();
                                if hits.is_empty() {
                                    continue;
                                }
                                egui::CollapsingHeader::new(
                                    egui::RichText::new(tr(group)).size(14.0).strong(),
                                )
                                .id_salt(group)
                                .default_open(n == 0)
                                .open((!query.is_empty()).then_some(true))
                                .show(ui, |ui| {
                                    for (name, about) in hits {
                                        if crate::look::tool_row(ui, &pal, &tr(name), &tr(about))
                                            .clicked()
                                        {
                                            chosen = Some(name);
                                        }
                                    }
                                });
                            }
                            if chosen == Some("How far can I get?") {
                                self.open_reach();
                            } else if chosen == Some("Departures nearby") {
                                self.toggle_departures();
                            } else if let Some(name) = chosen {
                                open = Some(match name {
                                    "Download OSM features" => Dialog::OsmDownload {
                                        key: "amenity".to_string(),
                                        value: "pharmacy".to_string(),
                                        use_view: true,
                                    },
                                    "Geocode places to layer" => Dialog::Geocode {
                                        query: String::new(),
                                        limit: "5".to_string(),
                                    },
                                    "Create grid" => {
                                        let (s, w, n, e) = match self.view_bbox() {
                                            Some(b) => (
                                                b.min_lat.to_string(),
                                                b.min_lng.to_string(),
                                                b.max_lat.to_string(),
                                                b.max_lng.to_string(),
                                            ),
                                            None => (
                                                "48.195".to_string(),
                                                "16.355".to_string(),
                                                "48.225".to_string(),
                                                "16.395".to_string(),
                                            ),
                                        };
                                        Dialog::Grid {
                                            south: s,
                                            west: w,
                                            north: n,
                                            east: e,
                                            cell_size_m: "500".to_string(),
                                            hex: false,
                                            layer_id: "grid".to_string(),
                                        }
                                    }
                                    "Nearest neighbor join" => Dialog::Nearest {
                                        source: self.selected.clone().unwrap_or_default(),
                                        target: String::new(),
                                        output: String::new(),
                                    },
                                    "Geodesic shape" => {
                                        let (lng, lat) = match self.view_bbox() {
                                            Some(b) => (
                                                ((b.min_lng + b.max_lng) / 2.0).to_string(),
                                                ((b.min_lat + b.max_lat) / 2.0).to_string(),
                                            ),
                                            None => ("16.3738".to_string(), "48.2082".to_string()),
                                        };
                                        Dialog::Geodesic {
                                            shape: "circle".to_string(),
                                            lng,
                                            lat,
                                            radius_m: "1000".to_string(),
                                            major_m: "1000".to_string(),
                                            minor_m: "500".to_string(),
                                            bearing: "0".to_string(),
                                            lng2: String::new(),
                                            lat2: String::new(),
                                            layer_id: "geodesic".to_string(),
                                        }
                                    }
                                    "Doppler locate" => Dialog::Doppler {
                                        capture: String::new(),
                                        layer_id: "doppler-hits".to_string(),
                                    },
                                    "Directions" => Dialog::Directions {
                                        from: "here".to_string(),
                                        to: String::new(),
                                        pbf: self.routing_pbf.clone(),
                                        mode: giscraft_core::routing::Profile::Foot,
                                        transit: false,
                                        gtfs: self.transit_gtfs.clone(),
                                        depart: String::new(),
                                    },
                                    "Clip" => Dialog::Clip {
                                        clip_layer: String::new(),
                                        invert: false,
                                    },
                                    "Dissolve" => Dialog::Dissolve {
                                        by_field: String::new(),
                                    },
                                    _ => Dialog::Buffer {
                                        radius_m: "500".to_string(),
                                    },
                                });
                            }
                            if let Some(dlg) = open {
                                self.dialog = dlg;
                            }
                        });
                    });
            });
    }

    /// Central map canvas: tiles, features, picking, pan and zoom.
    pub(crate) fn map_canvas(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default().show(ui, |ui| {
            if self.show_llm_settings {
                let back_label = tr("<- Back to map");
                ui.horizontal(|ui| {
                    if ui.button(back_label).clicked() {
                        self.show_llm_settings = false;
                    }
                });
                ui.separator();
                settings_view::ui_llm_settings(ui, &mut self.settings, &mut self.chat_dock);
                return;
            }
            let (resp, painter) =
                ui.allocate_painter(ui.available_size(), egui::Sense::click_and_drag());
            let rect = resp.rect;
            self.last_rect = Some(rect);
            painter.rect_filled(rect, 0.0, egui::Color32::from_rgb(0x05, 0x05, 0x07));
            if self.fit_requested {
                self.fit_requested = false;
                self.fit_to_data(&rect);
            }
            self.paint_tile_underlay(ui, &painter, rect);
            // Geometry: polygons filled, lines stroked, points dotted.
            // Per-layer palette; selected layer also gets name labels.
            // Only what is in view (R-tree), in draw order.
            let (vw, vn) = unproject(rect.min, self.center_lng, self.center_lat, self.zoom, &rect);
            let (ve, vs) = unproject(rect.max, self.center_lng, self.center_lat, self.zoom, &rect);
            let in_view = self.features_in(vw.min(ve), vs.min(vn), vw.max(ve), vs.max(vn));
            for feat_idx in in_view {
                let Some(feat) = self.features.get(feat_idx) else {
                    continue;
                };
                if !self.is_visible(feat.layer_id.as_str()) {
                    continue;
                }
                let sym = self.layer_symbology(feat.layer_id.as_str());
                let base = match self.class_colors.get(feat_idx).copied().flatten() {
                    Some((r, g, b)) => egui::Color32::from_rgb(r, g, b),
                    None => self.layer_draw_color(feat.layer_id.as_str()),
                };
                let color = base.gamma_multiply(sym.opacity);
                let selected = self.selected.as_ref() == Some(&feat.layer_id);
                let feature_selected = self.selected_feature == Some(feat_idx);
                for part in geom_parts(feat) {
                    match part {
                        Part::Poly(rings) => {
                            // Ear-clipped fill (concave-safe, holes left open) + outlines.
                            let (ring, tris) = triangulate::fill(&rings);
                            let mut mesh = egui::Mesh::default();
                            let fill = egui::Color32::from_rgba_unmultiplied(
                                base.r(),
                                base.g(),
                                base.b(),
                                (70.0 * sym.opacity).round() as u8,
                            );
                            for &(lng, lat) in &ring {
                                mesh.colored_vertex(
                                    project(
                                        lng,
                                        lat,
                                        self.center_lng,
                                        self.center_lat,
                                        self.zoom,
                                        &rect,
                                    ),
                                    fill,
                                );
                            }
                            // Without its triangles a mesh draws nothing.
                            for t in tris.as_chunks::<3>().0 {
                                if let [Ok(ia), Ok(ib), Ok(ic)] = t.map(u32::try_from) {
                                    mesh.add_triangle(ia, ib, ic);
                                }
                            }
                            painter.add(mesh);
                            for ring in &rings {
                                let pts: Vec<egui::Pos2> = ring
                                    .iter()
                                    .map(|(lng, lat)| {
                                        project(
                                            *lng,
                                            *lat,
                                            self.center_lng,
                                            self.center_lat,
                                            self.zoom,
                                            &rect,
                                        )
                                    })
                                    .collect();
                                if egui::Rect::from_points(&pts).intersects(rect) {
                                    if feature_selected {
                                        painter.add(egui::Shape::closed_line(
                                            pts.clone(),
                                            egui::Stroke::new(
                                                sym.line_width + 3.0,
                                                egui::Color32::WHITE,
                                            ),
                                        ));
                                    }
                                    painter.add(egui::Shape::closed_line(
                                        pts.clone(),
                                        egui::Stroke::new(
                                            sym.line_width + 2.5,
                                            crate::look::casing(sym.opacity),
                                        ),
                                    ));
                                    painter.add(egui::Shape::closed_line(
                                        pts,
                                        egui::Stroke::new(sym.line_width, color),
                                    ));
                                }
                            }
                        }
                        Part::Line(line) => {
                            let pts: Vec<egui::Pos2> = line
                                .iter()
                                .map(|(lng, lat)| {
                                    project(
                                        *lng,
                                        *lat,
                                        self.center_lng,
                                        self.center_lat,
                                        self.zoom,
                                        &rect,
                                    )
                                })
                                .collect();
                            if pts.iter().any(|p| rect.contains(*p)) {
                                if feature_selected {
                                    painter.add(egui::Shape::line(
                                        pts.clone(),
                                        egui::Stroke::new(
                                            sym.line_width + 3.0,
                                            egui::Color32::WHITE,
                                        ),
                                    ));
                                }
                                if feat.layer_id == "route" {
                                    let leg_color = feat
                                        .props
                                        .as_deref()
                                        .and_then(|p| {
                                            serde_json::from_str::<serde_json::Value>(p).ok()
                                        })
                                        .and_then(|v| {
                                            v.get("color")
                                                .and_then(|c| c.as_str())
                                                .map(str::to_string)
                                        });
                                    let (line, casing) = crate::look::route_colors(
                                        &self.skin.palette(),
                                        leg_color.as_deref(),
                                        self.dark_map(),
                                    );
                                    crate::look::route_line(
                                        &painter,
                                        pts,
                                        sym.line_width,
                                        line,
                                        casing,
                                    );
                                } else {
                                    painter.add(egui::Shape::line(
                                        pts.clone(),
                                        egui::Stroke::new(
                                            sym.line_width + 2.5,
                                            crate::look::casing(sym.opacity),
                                        ),
                                    ));
                                    painter.add(egui::Shape::line(
                                        pts,
                                        egui::Stroke::new(sym.line_width, color),
                                    ));
                                }
                            }
                        }
                        Part::Point(lng, lat) => {
                            let pos = project(
                                lng,
                                lat,
                                self.center_lng,
                                self.center_lat,
                                self.zoom,
                                &rect,
                            );
                            if !rect.contains(pos) {
                                continue;
                            }
                            let r = sym.point_radius;
                            painter.circle_filled(pos, r + 2.7, crate::look::casing(sym.opacity));
                            painter.circle_filled(
                                pos,
                                r + 1.5,
                                egui::Color32::WHITE.gamma_multiply(sym.opacity),
                            );
                            painter.circle_filled(pos, r, color);
                            if feature_selected {
                                painter.circle_stroke(
                                    pos,
                                    r + 4.0,
                                    egui::Stroke::new(2.0, egui::Color32::WHITE),
                                );
                            }
                        }
                    }
                }
                if selected {
                    let pos = project(
                        feat.lng,
                        feat.lat,
                        self.center_lng,
                        self.center_lat,
                        self.zoom,
                        &rect,
                    );
                    if rect.contains(pos) {
                        crate::look::halo_text(
                            &painter,
                            pos + egui::Vec2::new(6.0, -6.0),
                            egui::Align2::LEFT_BOTTOM,
                            &feat.name,
                            12.0,
                            self.dark_map(),
                        );
                    }
                }
            }
            self.paint_here(&painter, rect);
            crate::look::map_furniture(
                &painter,
                rect,
                &self.skin.palette(),
                tiles::nice_scale_bar(tiles::meters_per_pixel(self.center_lat, self.zoom), 140.0),
            );
            // Wheel zoom (QGIS default: plain wheel zooms; Ctrl+wheel and
            // pinch arrive as a multiplicative factor - egui routes
            // Ctrl+scroll into zoom_delta and leaves the scroll channel
            // empty by design, so both paths must be read).
            let (zoom_factor, scroll, hover) = ui.input(|input| {
                (
                    input.zoom_delta(),
                    input.smooth_scroll_delta().y,
                    input.pointer.hover_pos(),
                )
            });
            if resp.hovered() {
                let anchor = hover.unwrap_or(rect.center());
                if zoom_factor != 1.0 {
                    let target = self.zoom + zoom_factor.log2().clamp(-2.0, 2.0);
                    self.zoom_to(anchor, target, &rect);
                } else if scroll != 0.0 {
                    // Smoothed line deltas: ~+0.2 zoom per wheel notch.
                    self.zoom_to(anchor, self.zoom + scroll * 0.005, &rect);
                }
            }
            if resp.dragged() {
                // Grab-and-drag: content follows the cursor, so the new
                // center is the geo that sat one drag-vector up-left.
                let delta = resp.drag_delta();
                let c = rect.center();
                let (nclng, nclat) = unproject(
                    egui::Pos2::new(c.x - delta.x, c.y - delta.y),
                    self.center_lng,
                    self.center_lat,
                    self.zoom,
                    &rect,
                );
                self.center_lng = nclng;
                self.center_lat = nclat;
                self.status = "pan".to_string();
            }
            // Identify on hover + click: topmost visible feature wins.
            // QGIS behavior: tooltip on hover, click selects the layer
            // and pins the details; empty click clears the selection.
            if let Some(pos) = hover {
                if rect.contains(pos) && !resp.dragged() {
                    if let Some((index, hit)) = self.pick_at(pos, &rect) {
                        let detail = format!("{} · {:.5}, {:.5}", hit.kind, hit.lat, hit.lng);
                        let pad = egui::Vec2::new(8.0, 6.0);
                        let w = 260.0;
                        let anchor = egui::Pos2::new(
                            (pos.x + 14.0).min(rect.max.x - w - 4.0),
                            (pos.y + 16.0).min(rect.max.y - 52.0),
                        );
                        let card = egui::Rect::from_min_size(anchor, egui::Vec2::new(w, 44.0));
                        painter.rect_filled(card, 4.0, egui::Color32::from_rgb(0x16, 0x16, 0x1a));
                        painter.rect_stroke(
                            card,
                            4.0,
                            egui::Stroke::new(1.0, egui::Color32::WHITE),
                            egui::StrokeKind::Inside,
                        );
                        painter.text(
                            anchor + egui::Vec2::new(pad.x, pad.y),
                            egui::Align2::LEFT_TOP,
                            hit.name.clone(),
                            egui::FontId::proportional(12.0),
                            egui::Color32::WHITE,
                        );
                        painter.text(
                            anchor + egui::Vec2::new(pad.x, pad.y + 16.0),
                            egui::Align2::LEFT_TOP,
                            detail,
                            egui::FontId::proportional(11.0),
                            egui::Color32::WHITE,
                        );
                        if resp.clicked() {
                            self.selected = Some(hit.layer_id);
                            self.selected_feature = Some(index);
                            self.status = format!("{} ({})", hit.name, hit.kind);
                        }
                    } else if resp.clicked() {
                        self.selected = None;
                        self.selected_feature = None;
                    }
                }
            }
        });
    }
}
