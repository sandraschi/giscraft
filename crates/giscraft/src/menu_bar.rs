//! The top menu bar, ordered by the craft bookend standard
//! (`mcp-central-docs/standards/rust-artcraft/CRAFT_MENU_BAR_STANDARD.md`):
//! File, Edit, View | Layer, Vector, Raster, Processing, Web | Window, Help,
//! then quick toggles and the language picker on the right.
use super::*;
#[allow(unused_imports)]
use crate::tr;

/// While any top menu is open, hovering another title switches to it
/// (desktop menu feel; standard section 3.1).
fn switch_on_hover(ctx: &egui::Context, titles: &[egui::Response]) {
    let is_open =
        |t: &egui::Response| egui::Popup::is_id_open(ctx, egui::Popup::default_response_id(t));
    if !titles.iter().any(is_open) {
        return;
    }
    if let Some(title) = titles
        .iter()
        .find(|t| t.hovered() && !t.clicked() && !is_open(t))
    {
        egui::Popup::open_id(ctx, egui::Popup::default_response_id(title));
    }
}

impl GisCraftApp {
    /// File-menu and Edit-menu keyboard shortcuts.
    fn menu_shortcuts(&mut self, ui: &mut egui::Ui) {
        // Text fields keep Ctrl+Z for their own text; the board has its own undo.
        let typing = ui.ctx().egui_wants_keyboard_input();
        let (z, y) = ui.input(|i| {
            let c = i.modifiers.command;
            (
                c && i.key_pressed(egui::Key::Z),
                c && i.key_pressed(egui::Key::Y),
            )
        });
        let shift_now = ui.input(|i| i.modifiers.shift);
        if !typing && !self.board.open {
            if z && !shift_now {
                self.undo();
            } else if y || (z && shift_now) {
                self.redo();
            }
        }
        let (n, o, s, e, q, comma, shift) = ui.input(|i| {
            let c = i.modifiers.command;
            (
                c && i.key_pressed(egui::Key::N),
                c && i.key_pressed(egui::Key::O),
                c && i.key_pressed(egui::Key::S),
                c && i.key_pressed(egui::Key::E),
                c && i.key_pressed(egui::Key::Q),
                c && i.key_pressed(egui::Key::Comma),
                i.modifiers.shift,
            )
        });
        if n {
            self.new_project_file();
        }
        if o {
            self.open_project_dialog();
        }
        if s && shift {
            self.save_project_as();
        }
        if e {
            self.export_map_png();
        }
        if q {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if comma {
            self.show_settings = true;
        }
    }

    /// Top menu bar.
    pub(crate) fn menu_bar(&mut self, ui: &mut egui::Ui) {
        self.menu_shortcuts(ui);
        egui::Panel::top("menubar").show(ui, |ui| {
            ui.horizontal(|ui| {
                let loc = self.locale;
                use giscraft_core::i18n::{t, I18nKey};
                let mut titles = Vec::new();

                titles.push(
                    ui.menu_button(tr("File"), |ui| {
                        if ui.button(tr("New Project... (Ctrl+N)")).clicked() {
                            ui.close();
                            self.new_project_file();
                        }
                        if ui.button(tr("Open Project... (Ctrl+O)")).clicked() {
                            ui.close();
                            self.open_project_dialog();
                        }
                        ui.menu_button(tr("Open Recent"), |ui| {
                            if self.recent.is_empty() {
                                ui.label(tr("No recent projects yet"));
                            }
                            let mut pick = None;
                            for p in &self.recent {
                                let exists = std::path::Path::new(p).is_file();
                                let b = ui.add_enabled(exists, egui::Button::new(p.as_str()));
                                let b = if exists {
                                    b
                                } else {
                                    b.on_disabled_hover_text(tr("File not found"))
                                };
                                if b.clicked() {
                                    pick = Some(p.clone());
                                }
                            }
                            if let Some(p) = pick {
                                ui.close();
                                self.open_project_path(std::path::Path::new(&p));
                            }
                            ui.separator();
                            if ui
                                .add_enabled(
                                    !self.recent.is_empty(),
                                    egui::Button::new(tr("Clear Recent Projects")),
                                )
                                .clicked()
                            {
                                ui.close();
                                self.clear_recent();
                            }
                        });
                        if ui.button(tr("Save Project As... (Ctrl+Shift+S)")).clicked() {
                            ui.close();
                            self.save_project_as();
                        }
                        ui.add_enabled(
                            false,
                            egui::Button::new(tr("Save (changes save automatically)")),
                        );
                        ui.separator();
                        ui.menu_button(tr("Export"), |ui| {
                            if ui.button(tr("Map as PNG... (Ctrl+E)")).clicked() {
                                ui.close();
                                self.export_map_png();
                            }
                            if ui.button(tr("Selected Layer as GeoJSON...")).clicked() {
                                ui.close();
                                self.export_selected_geojson();
                            }
                            if ui.button(tr("Selected Layer as GPX...")).clicked() {
                                ui.close();
                                self.export_selected_gpx();
                            }
                        });
                        ui.separator();
                        let label = if self.confirm_new {
                            crate::tr("Clear Project (click again to wipe all layers)")
                        } else {
                            crate::tr("Clear Project...")
                        };
                        if ui.button(label).clicked() {
                            if self.confirm_new {
                                self.new_project();
                            } else {
                                self.confirm_new = true;
                                self.push_log(
                                    "Clear armed: click again to wipe this project".to_string(),
                                );
                            }
                        }
                        if ui.button(t(I18nKey::ProjectRefresh, loc)).clicked() {
                            self.confirm_new = false;
                            self.refresh();
                            self.push_log("refreshed".to_string());
                        }
                        ui.separator();
                        if ui.button(tr("Quit (Ctrl+Q)")).clicked() {
                            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    })
                    .response,
                );

                titles.push(
                    ui.menu_button(t(I18nKey::MenuEdit, loc), |ui| {
                        let undo = self.history.undo_label();
                        let redo = self.history.redo_label();
                        let undo_text = match &undo {
                            Some(l) => {
                                crate::trf("Undo {l} (Ctrl+Z)", &[("l", l.to_string().as_str())])
                            }
                            None => crate::tr("Undo (Ctrl+Z)").to_string(),
                        };
                        let redo_text = match &redo {
                            Some(l) => {
                                crate::trf("Redo {l} (Ctrl+Y)", &[("l", l.to_string().as_str())])
                            }
                            None => crate::tr("Redo (Ctrl+Y)").to_string(),
                        };
                        if ui
                            .add_enabled(undo.is_some(), egui::Button::new(undo_text))
                            .clicked()
                        {
                            ui.close();
                            self.undo();
                        }
                        if ui
                            .add_enabled(redo.is_some(), egui::Button::new(redo_text))
                            .clicked()
                        {
                            ui.close();
                            self.redo();
                        }
                        ui.separator();
                        if ui.button(tr("Remove Selected Layer (Delete)")).clicked() {
                            ui.close();
                            self.remove_selected();
                        }
                        ui.separator();
                        if ui.button(tr("Preferences... (Ctrl+,)")).clicked() {
                            self.show_settings = true;
                            ui.close();
                        }
                        if ui.button(tr("LLM & Chat Settings...")).clicked() {
                            self.show_llm_settings = true;
                            ui.close();
                        }
                    })
                    .response,
                );

                titles.push(
                    ui.menu_button(t(I18nKey::MenuView, loc), |ui| {
                        if ui
                            .button(format!("{} (Ctrl+Plus)", t(I18nKey::ViewZoomIn, loc)))
                            .clicked()
                        {
                            self.zoom = (self.zoom + 1.0).clamp(2.0, 19.0);
                            self.status = "zoom".to_string();
                        }
                        if ui
                            .button(format!("{} (Ctrl+Minus)", t(I18nKey::ViewZoomOut, loc)))
                            .clicked()
                        {
                            self.zoom = (self.zoom - 1.0).clamp(2.0, 19.0);
                            self.status = "zoom".to_string();
                        }
                        if ui
                            .button(format!("{} (Ctrl+0)", t(I18nKey::ViewFitData, loc)))
                            .clicked()
                        {
                            self.fit_only = None;
                            self.fit_requested = true;
                        }
                        if ui.button(tr("Locate Me (Ctrl+L)")).clicked() {
                            self.locate_me();
                            ui.close();
                        }
                        let follow_label = if self.follow {
                            crate::tr("Stop Following Me (Ctrl+Shift+L)")
                        } else {
                            crate::tr("Follow Me (Ctrl+Shift+L)")
                        };
                        if ui.button(follow_label).clicked() {
                            self.toggle_follow();
                            ui.close();
                        }
                        if ui.button(tr("Directions... (Ctrl+D)")).clicked() {
                            self.open_directions();
                            ui.close();
                        }
                        if ui.button(tr("How Far Can I Get... (Ctrl+R)")).clicked() {
                            self.open_reach();
                            ui.close();
                        }
                        if ui
                            .selectable_label(
                                self.departures.open,
                                tr("Departures Nearby (Ctrl+Shift+D)"),
                            )
                            .clicked()
                        {
                            self.toggle_departures();
                            ui.close();
                        }
                        if ui.button(tr("Go to place... (Ctrl+G)")).clicked() {
                            self.dialog = Dialog::ZoomTo {
                                text: String::new(),
                            };
                            ui.close();
                        }
                        if ui.button(t(I18nKey::ViewResetVienna, loc)).clicked() {
                            self.center_lng = 16.3738;
                            self.center_lat = 48.2082;
                            self.zoom = 15.0;
                            self.status = "reset".to_string();
                        }
                        ui.separator();
                        if ui
                            .selectable_label(self.show_start, tr("Start Page (F2)"))
                            .clicked()
                        {
                            self.show_start = !self.show_start;
                            ui.close();
                        }
                        ui.menu_button(tr("Panels"), |ui| {
                            if ui
                                .selectable_label(self.show_left_panel, tr("Layers Panel (F7)"))
                                .clicked()
                            {
                                self.show_left_panel = !self.show_left_panel;
                                ui.close();
                            }
                            if ui
                                .selectable_label(
                                    self.show_right_panel,
                                    tr("Styling & Toolbox (F8)"),
                                )
                                .clicked()
                            {
                                self.show_right_panel = !self.show_right_panel;
                                ui.close();
                            }
                            if ui
                                .selectable_label(self.show_attributes, tr("Attribute Table (F6)"))
                                .clicked()
                            {
                                self.show_attributes = !self.show_attributes;
                                ui.close();
                            }
                            if ui
                                .selectable_label(self.find.open, tr("Find Places (F3)"))
                                .clicked()
                            {
                                self.find.toggle();
                                ui.close();
                            }
                            if ui
                                .selectable_label(self.board.open, tr("Project Board (F9)"))
                                .clicked()
                            {
                                self.board.toggle();
                                ui.close();
                            }
                            if ui
                                .selectable_label(self.chat_dock.open, tr("AI Chat (Ctrl+J)"))
                                .clicked()
                            {
                                self.chat_dock.open = !self.chat_dock.open;
                                ui.close();
                            }
                        });
                        ui.menu_button(tr("Skin"), |ui| {
                            for id in SkinId::ALL {
                                if ui
                                    .selectable_label(self.skin.skin == id, id.label())
                                    .clicked()
                                {
                                    self.skin.select(id);
                                    ui.close();
                                }
                            }
                            ui.separator();
                            if ui.button(tr("Toggle Daylight / dark")).clicked() {
                                self.skin.toggle_daylight();
                                ui.close();
                            }
                            if ui.button(tr("More skin settings...")).clicked() {
                                self.show_settings = true;
                                ui.close();
                            }
                        });
                        ui.menu_button(tr("Map colours"), |ui| {
                            let current = self.setup.map_style.clone();
                            for (value, label) in [
                                (None, crate::n_("Follow the skin")),
                                (Some("light"), crate::n_("Light map")),
                                (Some("dark"), crate::n_("Dark map")),
                            ] {
                                let on = current.as_deref() == value;
                                if ui.selectable_label(on, tr(label)).clicked() {
                                    self.setup.map_style = value.map(str::to_string);
                                    self.save_choices();
                                    ui.close();
                                }
                            }
                        });
                    })
                    .response,
                );

                titles.push(
                    ui.menu_button(t(I18nKey::MenuLayer, loc), |ui| {
                        if ui.button(t(I18nKey::LayerAddVector, loc)).clicked() {
                            ui.close();
                            self.pick_and_import_geojson();
                        }
                        if ui.button(t(I18nKey::LayerAddCsv, loc)).clicked() {
                            ui.close();
                            self.pick_and_import_csv();
                        }
                        if ui.button(tr("Import OSM Extract (.osm.pbf)...")).clicked() {
                            self.dialog = Dialog::PbfImport {
                                path: String::new(),
                                filter: "amenity=pharmacy".to_string(),
                                nodes_only: false,
                                view_only: false,
                            };
                            ui.close();
                        }
                        if ui.button(tr("Import Geotagged Photos (EXIF)...")).clicked() {
                            ui.close();
                            self.pick_and_import_photos();
                        }
                        if ui
                            .button(crate::tr(
                                "Add Layer from File... (GeoJSON, CSV, GPX, KML, any CRS)",
                            ))
                            .clicked()
                        {
                            self.dialog = Dialog::ImportFile {
                                path: String::new(),
                                crs: String::new(),
                            };
                            ui.close();
                        }
                        if ui.button(tr("New Scratch Layer...")).clicked() {
                            self.dialog = Dialog::Scratch {
                                name: String::new(),
                                geom: 0,
                            };
                            ui.close();
                        }
                        if ui.button(tr("Show WKT as Layer...")).clicked() {
                            self.dialog = Dialog::Wkt {
                                text: String::new(),
                                layer_id: "wkt".to_string(),
                            };
                            ui.close();
                        }
                        ui.separator();
                        if ui.button(t(I18nKey::LayerRemove, loc)).clicked() {
                            self.remove_selected();
                        }
                        if ui.button(t(I18nKey::LayerZoomTo, loc)).clicked() {
                            self.zoom_to_selected();
                        }
                        if ui.button(t(I18nKey::LayerShowAll, loc)).clicked() {
                            self.set_all_visible(true);
                        }
                        if ui.button(t(I18nKey::LayerHideAll, loc)).clicked() {
                            self.set_all_visible(false);
                        }
                    })
                    .response,
                );

                titles.push(
                    ui.menu_button(t(I18nKey::MenuVector, loc), |ui| {
                        if ui.button(tr("Add Vector Layer...")).clicked() {
                            ui.close();
                            self.pick_and_import_geojson();
                        }
                        if ui.button(tr("Add Delimited Text Layer...")).clicked() {
                            ui.close();
                            self.pick_and_import_csv();
                        }
                        if ui.button(tr("Export Layer as GeoJSON...")).clicked() {
                            ui.close();
                            self.export_selected_geojson();
                        }
                        if ui.button(tr("Export Layer as GPX...")).clicked() {
                            ui.close();
                            self.export_selected_gpx();
                        }
                        if ui.button(tr("Export Layer in another CRS...")).clicked() {
                            self.dialog = Dialog::ExportLayer { crs: String::new() };
                            ui.close();
                        }
                        ui.separator();
                        if ui.button(tr("Buffer...")).clicked() {
                            self.dialog = Dialog::Buffer {
                                radius_m: "500".to_string(),
                            };
                            ui.close();
                        }
                        if ui.button(tr("Clip...")).clicked() {
                            self.dialog = Dialog::Clip {
                                clip_layer: String::new(),
                                invert: false,
                            };
                            ui.close();
                        }
                        if ui.button(tr("Dissolve...")).clicked() {
                            self.dialog = Dialog::Dissolve {
                                by_field: String::new(),
                            };
                            ui.close();
                        }
                    })
                    .response,
                );

                titles.push(
                    ui.menu_button(t(I18nKey::MenuRaster, loc), |ui| {
                        if ui.button(tr("Add XYZ Tile Layer...")).clicked() {
                            self.dialog = Dialog::XyzTile {
                                name: String::new(),
                                url: tiles::tile_url_template(),
                            };
                            ui.close();
                        }
                        if ui.button(tr("Add Offline MBTiles...")).clicked() {
                            ui.close();
                            self.pick_and_add_mbtiles();
                        }
                        if ui.button(tr("Remove selected raster")).clicked() {
                            self.remove_selected();
                        }
                    })
                    .response,
                );

                titles.push(
                    ui.menu_button(t(I18nKey::MenuProcessing, loc), |ui| {
                        if ui.button(tr("Find places... (F3)")).clicked() {
                            self.find.toggle();
                            ui.close();
                        }
                        if ui.button(tr("Download OSM features...")).clicked() {
                            self.dialog = Dialog::OsmDownload {
                                key: "amenity".to_string(),
                                value: "pharmacy".to_string(),
                                use_view: true,
                            };
                            ui.close();
                        }
                        if ui.button(tr("Geocode places to layer...")).clicked() {
                            self.dialog = Dialog::Geocode {
                                query: String::new(),
                                limit: "5".to_string(),
                            };
                            ui.close();
                        }
                    })
                    .response,
                );

                titles.push(
                    ui.menu_button(t(I18nKey::MenuWeb, loc), |ui| {
                        ui.label(tr("XYZ basemap presets (one click, replaces current):"));
                        for (id, url) in XYZ_PRESETS {
                            if ui.button(id).clicked() {
                                self.use_xyz_preset(id, url);
                            }
                        }
                    })
                    .response,
                );

                titles.push(
                    ui.menu_button(tr("Window"), |ui| {
                        if ui
                            .selectable_label(self.show_left_panel, tr("Layers Panel (F7)"))
                            .clicked()
                        {
                            self.show_left_panel = !self.show_left_panel;
                            ui.close();
                        }
                        if ui
                            .selectable_label(self.show_right_panel, tr("Styling & Toolbox (F8)"))
                            .clicked()
                        {
                            self.show_right_panel = !self.show_right_panel;
                            ui.close();
                        }
                        ui.separator();
                        if ui
                            .selectable_label(self.find.open, tr("Find Places (F3)"))
                            .clicked()
                        {
                            self.find.toggle();
                            ui.close();
                        }
                        if ui
                            .selectable_label(self.board.open, tr("Project Board (F9)"))
                            .clicked()
                        {
                            self.board.toggle();
                            ui.close();
                        }
                        if ui
                            .selectable_label(self.show_attributes, tr("Attribute Table (F6)"))
                            .clicked()
                        {
                            self.show_attributes = !self.show_attributes;
                            ui.close();
                        }
                        if ui
                            .selectable_label(self.chat_dock.open, tr("Chat (Ctrl+J)"))
                            .clicked()
                        {
                            self.chat_dock.open = !self.chat_dock.open;
                            ui.close();
                        }
                        if ui
                            .selectable_label(self.show_llm_settings, tr("LLM & Settings Panel"))
                            .clicked()
                        {
                            self.show_llm_settings = !self.show_llm_settings;
                            ui.close();
                        }
                    })
                    .response,
                );

                titles.push(
                    ui.menu_button(t(I18nKey::MenuHelp, loc), |ui| {
                        if ui.button(tr("Welcome Screen...")).clicked() {
                            self.show_start = true;
                            ui.close();
                        }
                        if ui.button(tr("User Guide...")).clicked() {
                            let url = giscraft_user_guide_url();
                            ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                            ui.close();
                        }
                        if ui.button(tr("Command Palette... (Ctrl+Shift+P)")).clicked() {
                            self.help.open_palette();
                            ui.close();
                        }
                        if ui.button(tr("Keyboard Shortcuts... (F1)")).clicked() {
                            self.help.show_shortcuts = true;
                            ui.close();
                        }
                        ui.separator();
                        for (label, tab) in [
                            (
                                crate::tr("Getting Started..."),
                                help_view::HelpTab::GetStarted,
                            ),
                            (
                                crate::tr("Usage (GUI, CLI & MCP)..."),
                                help_view::HelpTab::Usage,
                            ),
                            (
                                crate::tr("Tips & Tricks..."),
                                help_view::HelpTab::TipsTricks,
                            ),
                            (
                                crate::tr("Common Pitfalls & Safety..."),
                                help_view::HelpTab::PitfallsSafety,
                            ),
                            (
                                crate::tr("Planned Extensions..."),
                                help_view::HelpTab::PlannedExtensions,
                            ),
                            (
                                crate::tr("Bundled Skills..."),
                                help_view::HelpTab::BundledSkills,
                            ),
                            (
                                crate::tr("Project Files & Docs..."),
                                help_view::HelpTab::ProjectDocs,
                            ),
                        ] {
                            if ui.button(label).clicked() {
                                self.help.open_tab(tab);
                                ui.close();
                            }
                        }
                        ui.separator();
                        if ui.button(tr("Licenses & Notices...")).clicked() {
                            self.help.show_licenses = true;
                            ui.close();
                        }
                        if ui.button(tr("First-run Setup...")).clicked() {
                            self.onboard.reopen(&self.setup);
                            ui.close();
                        }
                        if ui.button(tr("About GISCraft")).clicked() {
                            self.show_about = true;
                            ui.close();
                        }
                    })
                    .response,
                );
                switch_on_hover(ui.ctx(), &titles);

                ui.separator();
                // Narrow windows keep the menus and the language box; both are in the menus too.
                if ui.available_width() > 360.0 {
                    if ui
                        .selectable_label(self.chat_dock.open, tr("Chat (Ctrl+J)"))
                        .clicked()
                    {
                        self.chat_dock.open = !self.chat_dock.open;
                    }
                    if ui
                        .selectable_label(self.find.open, tr("Find places (F3)"))
                        .on_hover_text(crate::tr(
                            "Cafes, pharmacies, playgrounds... in the visible map area",
                        ))
                        .clicked()
                    {
                        self.find.toggle();
                    }
                }
                if skins::theme_toggle_button(ui, self.skin.skin.is_light()) {
                    self.skin.toggle_daylight();
                }

                // Top-right Fleet Standard i18n Dropdown
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let cur_loc = self.locale;
                    let before = self.locale;
                    let label = cur_loc.code().to_uppercase();
                    egui::ComboBox::from_id_salt("topbar_locale_selector")
                        .selected_text(label)
                        .show_ui(ui, |ui| {
                            for loc_item in giscraft_core::i18n::AppLocale::all() {
                                let text = crate::look::language_name(*loc_item);
                                let _ = ui.selectable_value(&mut self.locale, *loc_item, text);
                            }
                        })
                        .response
                        .widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::Role::ComboBox,
                                true,
                                crate::tr("Language"),
                            )
                        });
                    if self.locale != before {
                        self.set_locale(self.locale);
                    }
                });
            });
        });
    }

    /// Pick a GeoJSON file and import it as a layer.
    pub(crate) fn pick_and_import_geojson(&mut self) {
        match rfd::FileDialog::new()
            .add_filter("GeoJSON", &["geojson", "json"])
            .pick_file()
        {
            Some(path) => self.import_geojson_file(&path),
            None => self.push_log("import cancelled".to_string()),
        }
    }

    /// Pick a CSV file and import it as a layer.
    pub(crate) fn pick_and_import_csv(&mut self) {
        match rfd::FileDialog::new()
            .add_filter("CSV", &["csv", "txt"])
            .pick_file()
        {
            Some(path) => self.import_csv_file(&path),
            None => self.push_log("import cancelled".to_string()),
        }
    }

    /// Save the selected layer as GeoJSON.
    pub(crate) fn export_selected_geojson(&mut self) {
        if self.selected.is_none() {
            self.push_log("nothing selected".to_string());
        } else if let Some(path) = rfd::FileDialog::new()
            .add_filter("GeoJSON", &["geojson"])
            .set_file_name("layer.geojson")
            .save_file()
        {
            self.export_geojson_file(&path);
        } else {
            self.push_log("export cancelled".to_string());
        }
    }

    /// Save the selected layer as GPX 1.1.
    pub(crate) fn export_selected_gpx(&mut self) {
        if self.selected.is_none() {
            self.push_log("nothing selected".to_string());
        } else if let Some(path) = rfd::FileDialog::new()
            .add_filter("GPX", &["gpx"])
            .set_file_name("layer.gpx")
            .save_file()
        {
            self.export_gpx_file(&path);
        } else {
            self.push_log("export cancelled".to_string());
        }
    }

    /// Pick a folder of JPEG photos and import geotagged ones as a point layer.
    pub(crate) fn pick_and_import_photos(&mut self) {
        match rfd::FileDialog::new().pick_folder() {
            Some(path) => self.import_photos_path(&path),
            None => self.push_log("photo import cancelled".to_string()),
        }
    }

    /// Pick an offline `.mbtiles` archive and activate it as the raster basemap.
    pub(crate) fn pick_and_add_mbtiles(&mut self) {
        match rfd::FileDialog::new()
            .add_filter("MBTiles", &["mbtiles"])
            .pick_file()
        {
            Some(path) => self.add_mbtiles_file(&path),
            None => self.push_log("mbtiles cancelled".to_string()),
        }
    }
}

fn giscraft_user_guide_url() -> String {
    if let Ok(exe) = std::env::current_exe() {
        let mut dir = exe.parent();
        for _ in 0..4 {
            if let Some(d) = dir {
                let candidate = d.join("docs").join("guide").join("index.md");
                if candidate.is_file() {
                    let normalized = candidate.to_string_lossy().replace('\\', "/");
                    return format!("file:///{normalized}");
                }
                dir = d.parent();
            } else {
                break;
            }
        }
    }
    "https://github.com/sandraschi/giscraft/blob/main/docs/guide/index.md".to_string()
}
