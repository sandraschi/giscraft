//! The top menu bar.
#[allow(unused_imports)]
use super::*;

impl GisCraftApp {
    /// Top menu bar (File, Edit, View, GIS menus, Window, Help).
    pub(crate) fn menu_bar(&mut self, ui: &mut egui::Ui) {
        // Menu bar parity: Project/Edit/View/Layer/Settings/Plugins/Vector/Raster/Database/Web/Processing/Help
        egui::Panel::top("menubar").show(ui, |ui| {
            ui.horizontal(|ui| {
                let loc = self.locale;
                use giscraft_core::i18n::{t, I18nKey};

                ui.menu_button(t(I18nKey::MenuProject, loc), |ui| {
                    let label = if self.confirm_new {
                        "New (click again to confirm wipe)"
                    } else {
                        t(I18nKey::ProjectNew, loc)
                    };
                    if ui.button(label).clicked() {
                        if self.confirm_new {
                            self.new_project();
                        } else {
                            self.confirm_new = true;
                            self.push_log("New armed: click again to wipe".to_string());
                        }
                    }
                    if ui.button(t(I18nKey::ProjectRefresh, loc)).clicked() {
                        self.confirm_new = false;
                        self.refresh();
                        self.push_log("refreshed".to_string());
                    }
                    if ui.button(t(I18nKey::ProjectQuit, loc)).clicked() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
                ui.menu_button(t(I18nKey::MenuLayer, loc), |ui| {
                    if ui.button(t(I18nKey::LayerAddVector, loc)).clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("GeoJSON", &["geojson", "json"])
                            .pick_file()
                        {
                            self.import_geojson_file(&path);
                        } else {
                            self.push_log("import cancelled".to_string());
                        }
                    }
                    if ui.button(t(I18nKey::LayerAddCsv, loc)).clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("CSV", &["csv", "txt"])
                            .pick_file()
                        {
                            self.import_csv_file(&path);
                        } else {
                            self.push_log("import cancelled".to_string());
                        }
                    }
                    if ui.button(t(I18nKey::LayerRemove, loc)).clicked() {
                        self.remove_selected();
                    }
                    if ui.button(t(I18nKey::LayerZoomTo, loc)).clicked() {
                        self.zoom_to_selected();
                    }
                    if ui.button(t(I18nKey::ViewAttributeTable, loc)).clicked() {
                        self.show_attributes = !self.show_attributes;
                    }
                    if ui.button(t(I18nKey::LayerShowAll, loc)).clicked() {
                        self.set_all_visible(true);
                    }
                    if ui.button(t(I18nKey::LayerHideAll, loc)).clicked() {
                        self.set_all_visible(false);
                    }
                });
                ui.menu_button(t(I18nKey::MenuView, loc), |ui| {
                    if ui.button(t(I18nKey::ViewZoomIn, loc)).clicked() {
                        self.zoom = (self.zoom + 1.0).clamp(2.0, 19.0);
                        self.status = "zoom".to_string();
                    }
                    if ui.button(t(I18nKey::ViewZoomOut, loc)).clicked() {
                        self.zoom = (self.zoom - 1.0).clamp(2.0, 19.0);
                        self.status = "zoom".to_string();
                    }
                    if ui.button("Go to place... (Ctrl+G)").clicked() {
                        self.dialog = Dialog::ZoomTo {
                            text: String::new(),
                        };
                        ui.close();
                    }
                    if ui.button(t(I18nKey::ViewFitData, loc)).clicked() {
                        self.fit_only = None;
                        self.fit_requested = true;
                    }
                    if ui.button(t(I18nKey::ViewAttributeTable, loc)).clicked() {
                        self.show_attributes = !self.show_attributes;
                    }
                    if ui.button(t(I18nKey::ViewResetVienna, loc)).clicked() {
                        self.center_lng = 16.3738;
                        self.center_lat = 48.2082;
                        self.zoom = 15.0;
                        self.status = "reset".to_string();
                    }
                    ui.separator();
                    if ui.button("Find places (F3)").clicked() {
                        self.find.toggle();
                        ui.close();
                    }
                    if ui.button("Project Board (F9)").clicked() {
                        self.board.toggle();
                        ui.close();
                    }
                    ui.menu_button("Skin", |ui| {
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
                        if ui.button("Toggle Daylight / dark").clicked() {
                            self.skin.toggle_daylight();
                            ui.close();
                        }
                        if ui.button("More skin settings...").clicked() {
                            self.show_settings = true;
                            ui.close();
                        }
                    });
                });
                ui.menu_button(t(I18nKey::MenuSettings, loc), |ui| {
                    if ui.button("Configuration...").clicked() {
                        self.show_settings = true;
                    }
                    if ui.button("LLM & Chat Settings...").clicked() {
                        self.show_llm_settings = true;
                        ui.close();
                    }
                });
                ui.menu_button(t(I18nKey::MenuHelp, loc), |ui| {
                    if ui.button("Command Palette... (Ctrl+Shift+P)").clicked() {
                        self.help.open_palette();
                        ui.close();
                    }
                    if ui.button("Keyboard Shortcuts... (F1)").clicked() {
                        self.help.show_shortcuts = true;
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Getting Started...").clicked() {
                        self.help.open_tab(help_view::HelpTab::GetStarted);
                        ui.close();
                    }
                    if ui.button("Usage (GUI, CLI & MCP)...").clicked() {
                        self.help.open_tab(help_view::HelpTab::Usage);
                        ui.close();
                    }
                    if ui.button("Tips & Tricks...").clicked() {
                        self.help.open_tab(help_view::HelpTab::TipsTricks);
                        ui.close();
                    }
                    if ui.button("Common Pitfalls & Safety...").clicked() {
                        self.help.open_tab(help_view::HelpTab::PitfallsSafety);
                        ui.close();
                    }
                    if ui.button("Planned Extensions...").clicked() {
                        self.help.open_tab(help_view::HelpTab::PlannedExtensions);
                        ui.close();
                    }
                    if ui.button("Bundled Skills...").clicked() {
                        self.help.open_tab(help_view::HelpTab::BundledSkills);
                        ui.close();
                    }
                    if ui.button("Project Files & Docs...").clicked() {
                        self.help.open_tab(help_view::HelpTab::ProjectDocs);
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Licenses & Notices...").clicked() {
                        self.help.show_licenses = true;
                        ui.close();
                    }
                    if ui.button("First-run Setup...").clicked() {
                        self.onboard.reopen(&self.setup);
                        ui.close();
                    }
                    if ui.button("About GISCraft").clicked() {
                        self.show_about = true;
                        ui.close();
                    }
                });
                if ui
                    .selectable_label(self.show_llm_settings, "LLM & Settings")
                    .clicked()
                {
                    self.show_llm_settings = !self.show_llm_settings;
                }
                if ui
                    .selectable_label(self.chat_dock.open, "Chat (Ctrl+J)")
                    .clicked()
                {
                    self.chat_dock.open = !self.chat_dock.open;
                }
                if ui
                    .selectable_label(self.find.open, "Find places (F3)")
                    .on_hover_text("Cafes, pharmacies, playgrounds... in the visible map area")
                    .clicked()
                {
                    self.find.toggle();
                }
                if skins::theme_toggle_button(ui, self.skin.skin.is_light()) {
                    self.skin.toggle_daylight();
                }
                ui.menu_button(t(I18nKey::MenuVector, loc), |ui| {
                    if ui.button("Add Vector Layer...").clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("GeoJSON", &["geojson", "json"])
                            .pick_file()
                        {
                            self.import_geojson_file(&path);
                        } else {
                            self.push_log("import cancelled".to_string());
                        }
                    }
                    if ui.button("Add Delimited Text Layer...").clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("CSV", &["csv", "txt"])
                            .pick_file()
                        {
                            self.import_csv_file(&path);
                        } else {
                            self.push_log("import cancelled".to_string());
                        }
                    }
                    if ui.button("Export Layer as GeoJSON...").clicked() {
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
                });
                ui.menu_button(t(I18nKey::MenuRaster, loc), |ui| {
                    if ui.button("Add XYZ Tile Layer...").clicked() {
                        self.dialog = Dialog::XyzTile {
                            name: String::new(),
                            url: tiles::tile_url_template(),
                        };
                    }
                    if ui.button("Remove selected raster").clicked() {
                        self.remove_selected();
                    }
                });
                ui.menu_button(t(I18nKey::MenuDatabase, loc), |ui| {
                    if ui.button("New Scratch Layer...").clicked() {
                        self.dialog = Dialog::Scratch {
                            name: String::new(),
                            geom: 0,
                        };
                    }
                });
                ui.menu_button(t(I18nKey::MenuWeb, loc), |ui| {
                    ui.label("XYZ basemap presets (one click, replaces current):");
                    for (id, url) in XYZ_PRESETS {
                        if ui.button(id).clicked() {
                            self.use_xyz_preset(id, url);
                        }
                    }
                });
                ui.menu_button(t(I18nKey::MenuProcessing, loc), |ui| {
                    if ui.button("Download OSM features...").clicked() {
                        self.dialog = Dialog::OsmDownload {
                            key: "amenity".to_string(),
                            value: "pharmacy".to_string(),
                            use_view: true,
                        };
                    }
                    if ui.button("Geocode places to layer...").clicked() {
                        self.dialog = Dialog::Geocode {
                            query: String::new(),
                            limit: "5".to_string(),
                        };
                    }
                });
                ui.menu_button(t(I18nKey::MenuEdit, loc), |ui| {
                    ui.label("Edit commands land with later phases (typed, not stubbed)");
                });
                ui.menu_button(t(I18nKey::MenuPlugins, loc), |ui| {
                    if ui.button("Show WKT...").clicked() {
                        self.dialog = Dialog::Wkt {
                            text: String::new(),
                            layer_id: "wkt".to_string(),
                        };
                    }
                    if ui.button("Go to place...").clicked() {
                        self.dialog = Dialog::ZoomTo {
                            text: String::new(),
                        };
                    }
                });

                // Top-right Fleet Standard i18n Dropdown
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let cur_loc = self.locale;
                    let label = format!("{} {}", cur_loc.flag(), cur_loc.code().to_uppercase());
                    egui::ComboBox::from_id_salt("topbar_locale_selector")
                        .selected_text(label)
                        .show_ui(ui, |ui| {
                            for loc_item in giscraft_core::i18n::AppLocale::all() {
                                let text =
                                    format!("{} {}", loc_item.flag(), loc_item.display_name());
                                let _ = ui.selectable_value(&mut self.locale, *loc_item, text);
                            }
                        });
                });
            });
        });
    }
}
