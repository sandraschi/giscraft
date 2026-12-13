//! Attribute table rows for the selected layer.
//! The dock draws these; the tests stay free of egui.

use crate::tr;
use eframe::egui;
use giscraft_store::StoredFeature;

#[derive(Debug, Clone, PartialEq)]
pub struct AttrRow {
    pub index: usize,
    pub name: String,
    pub kind: String,
    pub lng: f64,
    pub lat: f64,
    /// Attributes as table text, by key.
    pub attrs: std::collections::BTreeMap<String, String>,
}

/// Attribute columns shown in the table.
pub const MAX_ATTR_COLUMNS: usize = 12;

/// Attribute keys of these rows, most common first (`name` is its own column),
/// at most [`MAX_ATTR_COLUMNS`]; the second value counts the keys left out.
pub fn attr_columns(rows: &[AttrRow]) -> (Vec<String>, usize) {
    let mut counts: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for r in rows {
        for k in r.attrs.keys() {
            *counts.entry(k.as_str()).or_default() += 1;
        }
    }
    let mut keys: Vec<(&str, usize)> = counts.into_iter().filter(|(k, _)| *k != "name").collect();
    keys.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    let hidden = keys.len().saturating_sub(MAX_ATTR_COLUMNS);
    (
        keys.into_iter()
            .take(MAX_ATTR_COLUMNS)
            .map(|(k, _)| k.to_string())
            .collect(),
        hidden,
    )
}

/// Features of `layer_id`, in project order. `index` is the position in
/// `features`, so a row click can highlight that same feature on the canvas.
pub fn rows_for_layer(features: &[StoredFeature], layer_id: Option<&str>) -> Vec<AttrRow> {
    let Some(layer_id) = layer_id.map(str::trim).filter(|id| !id.is_empty()) else {
        return Vec::new();
    };
    features
        .iter()
        .enumerate()
        .filter_map(|(index, feature)| {
            if feature.layer_id != layer_id {
                return None;
            }
            let name = if feature.name.trim().is_empty() {
                crate::tr("(unnamed)").to_string()
            } else {
                feature.name.clone()
            };
            let kind = if feature.kind.trim().is_empty() {
                "feature".to_string()
            } else {
                feature.kind.clone()
            };
            let attrs = giscraft_core::classify::attr_map(feature.props.as_deref())
                .iter()
                .map(|(k, v)| (k.clone(), giscraft_core::classify::attr_display(v)))
                .collect();
            Some(AttrRow {
                index,
                name,
                kind,
                lng: feature.lng,
                lat: feature.lat,
                attrs,
            })
        })
        .collect()
}

impl super::GisCraftApp {
    pub(super) fn show_attribute_table(&mut self, ui: &mut egui::Ui) {
        let layer_id = self.selected.clone();
        let title = match layer_id.as_deref() {
            Some(id) => {
                let name = self
                    .layers
                    .iter()
                    .find(|layer| layer.id == id)
                    .map(|layer| layer.name.as_str())
                    .unwrap_or(id);
                crate::trf(
                    "Attribute table: {name}",
                    &[("name", name.to_string().as_str())],
                )
            }
            None => crate::tr("Attribute table").to_string(),
        };
        ui.horizontal(|ui| {
            ui.heading(title);
            if ui.button(tr("Close")).clicked() {
                self.show_attributes = false;
            }
        });
        let rows = rows_for_layer(&self.features, layer_id.as_deref());
        if layer_id.is_none() {
            ui.label(tr("Select a layer to list its features."));
            return;
        }
        if rows.is_empty() {
            ui.label(tr("This layer has no features."));
            return;
        }
        ui.label(crate::trf(
            "{n} features. Click a row to highlight it on the map.",
            &[("n", rows.len().to_string().as_str())],
        ));
        let (cols, hidden) = attr_columns(&rows);
        if hidden > 0 {
            ui.label(crate::trf("{hidden} more attribute columns not shown (the {MAX_ATTR_COLUMNS} most common are).", &[("hidden", hidden.to_string().as_str()), ("MAX_ATTR_COLUMNS", MAX_ATTR_COLUMNS.to_string().as_str())]));
        }
        let mut clicked = None;
        egui::ScrollArea::both()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Grid::new("attribute_grid")
                    .striped(true)
                    .num_columns(3 + cols.len())
                    .show(ui, |ui| {
                        for h in ["name", "kind", "lat, lng"] {
                            ui.label(egui::RichText::new(h).strong());
                        }
                        for c in &cols {
                            ui.label(egui::RichText::new(c).strong());
                        }
                        ui.end_row();
                        for row in &rows {
                            let on = self.selected_feature == Some(row.index);
                            if ui.selectable_label(on, &row.name).clicked() {
                                clicked = Some((row.index, row.name.clone(), row.kind.clone()));
                            }
                            ui.label(&row.kind);
                            ui.label(format!("{:.5}, {:.5}", row.lat, row.lng));
                            for c in &cols {
                                ui.label(row.attrs.get(c).map(String::as_str).unwrap_or(""));
                            }
                            ui.end_row();
                        }
                    });
            });
        if let Some((index, name, kind)) = clicked {
            self.selected_feature = Some(index);
            self.status = format!("{name} ({kind})");
            self.reveal_feature(index);
        }
    }

    fn reveal_feature(&mut self, index: usize) {
        let Some(feature) = self.features.get(index) else {
            return;
        };
        if !feature.lng.is_finite() || !feature.lat.is_finite() {
            return;
        }
        let lng = feature.lng;
        let lat = feature.lat;
        let outside = match self.last_rect {
            Some(rect) => {
                let pos =
                    super::project(lng, lat, self.center_lng, self.center_lat, self.zoom, &rect);
                !rect.contains(pos)
            }
            None => true,
        };
        if outside {
            self.center_lng = lng;
            self.center_lat = lat;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attribute_columns_most_common_first_name_excluded() {
        let feat = |props: &str| StoredFeature {
            layer_id: "l".into(),
            name: "x".into(),
            kind: "node".into(),
            lng: 16.3,
            lat: 48.2,
            geom_json: None,
            props: Some(props.into()),
        };
        let feats = [
            feat(r#"{"name":"x","amenity":"cafe","seats":12}"#),
            feat(r#"{"amenity":"bar","wifi":"yes"}"#),
        ];
        let rows = rows_for_layer(&feats, Some("l"));
        assert_eq!(rows[0].attrs.get("seats").map(String::as_str), Some("12"));
        let (cols, hidden) = attr_columns(&rows);
        assert_eq!(cols, ["amenity", "seats", "wifi"]);
        assert_eq!(hidden, 0);
    }

    fn feature(layer: &str, name: &str, kind: &str, lng: f64, lat: f64) -> StoredFeature {
        StoredFeature {
            layer_id: layer.to_string(),
            name: name.to_string(),
            kind: kind.to_string(),
            lng,
            lat,
            geom_json: None,
            props: None,
        }
    }

    #[test]
    fn rows_keep_source_index_and_skip_other_layers() {
        let features = vec![
            feature("roads", "ring", "way", 16.1, 48.1),
            feature("cafes", "Cafe A", "node", 16.2, 48.2),
            feature("cafes", "", "", 16.3, 48.3),
        ];
        assert!(rows_for_layer(&features, None).is_empty());
        assert!(rows_for_layer(&features, Some("  ")).is_empty());
        let rows = rows_for_layer(&features, Some("cafes"));
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].index, 1);
        assert_eq!(rows[0].name, "Cafe A");
        assert_eq!(rows[0].kind, "node");
        assert_eq!(rows[1].index, 2);
        assert_eq!(rows[1].name, "(unnamed)");
        assert_eq!(rows[1].kind, "feature");
    }
}
