//! "Find places": everyday categories in plain words, searched in the visible map
//! area. The search is the same Overpass tag download as the expert dialog; this
//! module only decides what to ask for and shows what came back, nearest first.
use crate::tr;
use egui::{Context, RichText};
use giscraft_core::places::{self, PlaceCategory, MAX_RESULTS, MIN_SEARCH_ZOOM};
use giscraft_store as store;

/// What the panel asks of the main window.
#[derive(Debug, Clone, PartialEq)]
pub enum FindAction {
    Search(PlaceCategory),
    /// Centre the map on a found place: (lng, lat, name).
    FlyTo(f64, f64, String),
}

#[derive(Debug, Clone, PartialEq)]
enum Outcome {
    Found {
        label: String,
        layer_id: String,
        count: usize,
        /// Map centre when the search started: distances are measured from here, so the
        /// list does not re-sort every time a result moves the map.
        from: (f64, f64),
    },
    Failed(String),
}

#[derive(Default)]
pub struct FindState {
    pub open: bool,
    filter: String,
    /// (label, layer id, map centre) of the search in flight.
    searching: Option<(String, String, (f64, f64))>,
    outcome: Option<Outcome>,
}

impl FindState {
    pub fn toggle(&mut self) {
        self.open = !self.open;
    }

    pub fn busy(&self) -> bool {
        self.searching.is_some()
    }

    pub fn started(&mut self, c: &PlaceCategory, from: (f64, f64)) {
        self.searching = Some((tr(c.label), places::layer_id(c), from));
        self.outcome = None;
    }

    /// A download landed; claim it when it is ours.
    /// `stored` is the id it got in the project.
    pub fn finished(&mut self, layer_id: &str, stored: &str, count: usize) {
        if let Some((label, id, from)) = self.searching.take() {
            if id == layer_id {
                self.outcome = Some(Outcome::Found {
                    label,
                    layer_id: stored.to_string(),
                    count,
                    from,
                });
            } else {
                self.searching = Some((label, id, from));
            }
        }
    }

    /// The download in flight failed.
    pub fn failed(&mut self, err: &str) {
        if let Some((label, _, _)) = self.searching.take() {
            self.outcome = Some(Outcome::Failed(crate::trf(
                "Could not search {label}: {err}",
                &[
                    ("label", label.to_string().as_str()),
                    ("err", err.to_string().as_str()),
                ],
            )));
        }
    }

    /// Draw the window. `zoom` and `features` describe the map now; `other_download` is
    /// true when a different download is already running.
    pub fn show(
        &mut self,
        ctx: &Context,
        zoom: f32,
        features: &[store::StoredFeature],
        other_download: bool,
    ) -> Option<FindAction> {
        if !self.open {
            return None;
        }
        let mut action = None;
        let mut open = self.open;
        egui::Window::new(tr("Find places"))
            .open(&mut open)
            .default_width(460.0)
            .default_height(640.0)
            .resizable(true)
            .show(ctx, |ui| {
                ui.label(tr("Pick what you are looking for. GISCraft searches the part of the map you can see and puts the results on the map, nearest first."));
                let too_wide = zoom < MIN_SEARCH_ZOOM;
                if too_wide {
                    ui.colored_label(
                        warn_color(ui),
                        tr("The map shows too large an area. Zoom in to a town or district first (Ctrl+G jumps to a place)."),
                    );
                }
                ui.horizontal(|ui| {
                    let l = ui.label(tr("Filter:"));
                    ui.text_edit_singleline(&mut self.filter).labelled_by(l.id);
                });
                let enabled = !too_wide && !self.busy() && !other_download;
                // Once there are results, the categories shrink so the list gets the room.
                let has_results =
                    matches!(&self.outcome, Some(Outcome::Found { count, .. }) if *count > 0);
                let cat_height = if has_results { 130.0 } else { 260.0 };
                egui::ScrollArea::vertical()
                    .id_salt("find_categories")
                    .max_height(cat_height)
                    .show(ui, |ui| {
                        let mut group = "";
                        for c in places::filter(&self.filter) {
                            if c.group != group {
                                group = c.group;
                                ui.label(RichText::new(tr(group)).strong());
                            }
                            if ui
                                .add_enabled(enabled, egui::Button::new(tr(c.label)))
                                .on_hover_text(format!("OpenStreetMap tag {}={}", c.key, c.value))
                                .clicked()
                            {
                                action = Some(FindAction::Search(c));
                            }
                        }
                    });
                ui.separator();
                if let Some((label, _, _)) = &self.searching {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(crate::trf("Searching {label} in this map view...", &[("label", label.to_string().as_str())]));
                    });
                } else if other_download {
                    ui.label(tr("Another download is running; search when it has finished."));
                }
                match &self.outcome {
                    Some(Outcome::Failed(e)) => {
                        ui.colored_label(bad_color(ui), e);
                        ui.label(tr("Help > First-run Setup can test the Overpass server and find a working mirror."));
                    }
                    Some(Outcome::Found {
                        label,
                        layer_id,
                        count,
                        from,
                    }) => {
                        if *count == 0 {
                            ui.label(crate::trf("No {what} in this map view. Zoom out a little or move the map, then try again.", &[("what", label.to_lowercase().to_string().as_str())]));
                        } else {
                            let more = if *count >= MAX_RESULTS {
                                crate::tr(" (the first 100; zoom in for the rest)")
                            } else {
                                String::new()
                            };
                            ui.label(
                                RichText::new(format!("{count} {}{more}", label.to_lowercase()))
                                    .strong(),
                            );
                            ui.label(tr("Distances from where you searched."));
                            if let Some(a) = result_list(ui, layer_id, *from, features) {
                                action = Some(a);
                            }
                        }
                    }
                    None => {}
                }
            });
        self.open = open;
        action
    }
}

/// Found places nearest the map centre first; a click flies there.
fn result_list(
    ui: &mut egui::Ui,
    layer_id: &str,
    center: (f64, f64),
    features: &[store::StoredFeature],
) -> Option<FindAction> {
    let mut rows: Vec<(f64, &store::StoredFeature)> = features
        .iter()
        .filter(|f| f.layer_id == layer_id)
        .filter_map(|f| places::distance_m(center, f.lng, f.lat).map(|d| (d, f)))
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut action = None;
    egui::ScrollArea::vertical()
        .id_salt("find_results")
        .max_height(320.0)
        .show(ui, |ui| {
            for (d, f) in rows {
                let name = if f.name.trim().is_empty() {
                    crate::tr("(no name)").to_string()
                } else {
                    f.name.clone()
                };
                ui.horizontal(|ui| {
                    if ui
                        .link(&name)
                        .on_hover_text(tr("Show on the map"))
                        .clicked()
                    {
                        action = Some(FindAction::FlyTo(f.lng, f.lat, name.clone()));
                    }
                    ui.label(places::human_distance(d));
                });
            }
        });
    action
}

fn warn_color(ui: &egui::Ui) -> egui::Color32 {
    if ui.visuals().dark_mode {
        egui::Color32::from_rgb(251, 191, 36)
    } else {
        egui::Color32::from_rgb(146, 64, 14)
    }
}

fn bad_color(ui: &egui::Ui) -> egui::Color32 {
    if ui.visuals().dark_mode {
        egui::Color32::from_rgb(248, 113, 113)
    } else {
        egui::Color32::from_rgb(185, 28, 28)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::kittest::Queryable;
    use egui_kittest::Harness;

    fn feat(layer: &str, name: &str, lng: f64, lat: f64) -> store::StoredFeature {
        store::StoredFeature {
            layer_id: layer.to_string(),
            name: name.to_string(),
            kind: "node".to_string(),
            lng,
            lat,
            geom_json: None,
            props: None,
        }
    }

    struct St {
        find: FindState,
        zoom: f32,
        feats: Vec<store::StoredFeature>,
        action: Option<FindAction>,
    }

    fn harness(st: St) -> Harness<'static, St> {
        Harness::builder().with_size([900.0, 900.0]).build_ui_state(
            |ui, st: &mut St| {
                if let Some(a) = st.find.show(ui.ctx(), st.zoom, &st.feats, false) {
                    st.action = Some(a);
                }
            },
            st,
        )
    }

    #[test]
    fn a_click_asks_for_the_category_and_results_come_nearest_first() {
        let mut find = FindState {
            open: true,
            ..FindState::default()
        };
        let pharmacy = places::category("Pharmacies").unwrap_or(places::PLACE_CATEGORIES[0]);
        let mut h = harness(St {
            find: FindState {
                open: true,
                filter: "pharm".to_string(),
                ..FindState::default()
            },
            zoom: 15.0,
            feats: Vec::new(),
            action: None,
        });
        h.run();
        h.get_by_label("Pharmacies").click();
        h.run();
        assert_eq!(h.state().action, Some(FindAction::Search(pharmacy)));

        find.started(&pharmacy, (16.3725, 48.2085));
        assert!(find.busy());
        find.finished("places-pharmacy", "places-pharmacy", 2);
        assert!(!find.busy());
        let mut h = harness(St {
            find,
            zoom: 15.0,
            feats: vec![
                feat("places-pharmacy", "Far Apotheke", 16.40, 48.25),
                feat("places-pharmacy", "Near Apotheke", 16.373, 48.209),
                feat("other", "Not mine", 16.3725, 48.2085),
            ],
            action: None,
        });
        h.run();
        assert!(h.query_by_label("2 pharmacies").is_some());
        assert!(
            h.query_by_label("Not mine").is_none(),
            "other layers stay out"
        );
        h.get_by_label("Near Apotheke").click();
        h.run();
        assert!(matches!(
            h.state().action,
            Some(FindAction::FlyTo(_, _, ref n)) if n == "Near Apotheke"
        ));
    }

    #[test]
    fn a_wide_view_disables_search_and_says_why() {
        let mut h = harness(St {
            find: FindState {
                open: true,
                filter: "pharm".to_string(),
                ..FindState::default()
            },
            zoom: 6.0,
            feats: Vec::new(),
            action: None,
        });
        h.run();
        assert!(h.query_by_label_contains("too large an area").is_some());
        h.get_by_label("Pharmacies").click();
        h.run();
        assert_eq!(
            h.state().action,
            None,
            "disabled while the view is too wide"
        );
    }

    #[test]
    fn empty_and_failed_searches_say_what_to_do() {
        let c = places::category("Dog parks").unwrap_or(places::PLACE_CATEGORIES[0]);
        let mut f = FindState::default();
        f.started(&c, (16.35, 48.22));
        f.finished("places-dog-park", "places-dog-park", 0);
        assert!(matches!(
            f.outcome,
            Some(Outcome::Found { count: 0, from, .. }) if from == (16.35, 48.22)
        ));
        f.started(&c, (16.35, 48.22));
        f.failed("overpass unreachable");
        assert!(matches!(f.outcome, Some(Outcome::Failed(ref e)) if e.contains("Dog parks")));
        // A download for another layer does not end our search.
        f.started(&c, (16.35, 48.22));
        f.finished("amenity-cafe", "amenity-cafe", 5);
        assert!(f.busy());
    }
}
