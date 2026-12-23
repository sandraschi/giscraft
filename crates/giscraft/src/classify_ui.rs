//! Styling dock: colour a layer by one of its attributes (categorized or
//! graduated), with a legend. Changes are undo steps.
use super::*;
#[allow(unused_imports)]
use crate::tr;
use giscraft_core::classify::{attribute_keys, Classification, Method};

/// Single symbol, categorized, graduated: the dock's style choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StyleMode {
    Single,
    Categorized,
    Graduated,
    /// The data brings its colours (reachable areas).
    Own,
}

impl StyleMode {
    pub(crate) const ALL: [StyleMode; 4] = [
        StyleMode::Single,
        StyleMode::Categorized,
        StyleMode::Graduated,
        StyleMode::Own,
    ];
    pub(crate) fn label(self) -> &'static str {
        match self {
            StyleMode::Single => crate::n_("Single symbol"),
            StyleMode::Categorized => crate::n_("Categorized (one colour per value)"),
            StyleMode::Graduated => crate::n_("Graduated (numeric classes)"),
            StyleMode::Own => crate::n_("Colours from the data"),
        }
    }
    fn of(c: Option<&Classification>) -> Self {
        match c {
            None => StyleMode::Single,
            Some(Classification::Categorized { .. }) => StyleMode::Categorized,
            Some(Classification::Graduated { .. }) => StyleMode::Graduated,
            Some(Classification::Own { .. }) => StyleMode::Own,
        }
    }
}

/// The classification for a dock choice (None for single symbol).
pub(crate) fn build(
    mode: StyleMode,
    field: &str,
    classes: u8,
    method: Method,
) -> Option<Classification> {
    match mode {
        StyleMode::Single => None,
        StyleMode::Categorized => Some(Classification::Categorized {
            field: field.to_string(),
        }),
        StyleMode::Graduated => Some(Classification::Graduated {
            field: field.to_string(),
            classes,
            method,
        }),
        StyleMode::Own => Some(Classification::Own {
            field: field.to_string(),
            color: "color".to_string(),
        }),
    }
}

fn swatch(ui: &mut egui::Ui, c: (u8, u8, u8)) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, 2.0, egui::Color32::from_rgb(c.0, c.1, c.2));
}

impl GisCraftApp {
    pub(crate) fn classify_controls(&mut self, ui: &mut egui::Ui, id: &str) {
        let Some(row) = self.layers.iter().find(|l| l.id == id) else {
            return;
        };
        let stored = row.classify.clone();
        let current = Classification::from_json(&stored).ok().flatten();
        let keys = attribute_keys(
            self.features
                .iter()
                .filter(|f| f.layer_id == id)
                .map(|f| f.props.as_deref()),
        );
        ui.separator();
        let head = ui.label(egui::RichText::new(tr("Colour by attribute")).strong());
        if keys.is_empty() && current.is_none() {
            ui.label(tr("No attributes to colour by. GeoJSON properties, extra CSV columns and OSM tags become attributes on import."));
            return;
        }
        let mut mode = StyleMode::of(current.as_ref());
        let mut field = current
            .as_ref()
            .map(|c| c.field().to_string())
            .or_else(|| keys.first().map(|k| k.0.clone()))
            .unwrap_or_default();
        let (mut classes, mut method) = match &current {
            Some(Classification::Graduated {
                classes, method, ..
            }) => (*classes, *method),
            _ => (5, Method::EqualInterval),
        };
        egui::ComboBox::from_id_salt(("classify_mode", id))
            .selected_text(tr(mode.label()))
            .show_ui(ui, |ui| {
                let has_colors = keys.iter().any(|(k, _)| k == "color");
                for m in StyleMode::ALL {
                    if m == StyleMode::Own && !has_colors {
                        continue;
                    }
                    ui.selectable_value(&mut mode, m, tr(m.label()));
                }
            })
            .response
            .labelled_by(head.id);
        if mode != StyleMode::Single {
            egui::ComboBox::from_id_salt(("classify_field", id))
                .selected_text(crate::trf(
                    "Field: {field}",
                    &[("field", field.to_string().as_str())],
                ))
                .show_ui(ui, |ui| {
                    for (k, n) in &keys {
                        ui.selectable_value(&mut field, k.clone(), format!("{k}  ({n})"));
                    }
                })
                .response
                .labelled_by(head.id);
        }
        if mode == StyleMode::Graduated {
            ui.add(egui::Slider::new(&mut classes, 2..=9).text(crate::tr("Classes")));
            egui::ComboBox::from_id_salt(("classify_method", id))
                .selected_text(tr(match method {
                    Method::EqualInterval => "Equal interval",
                    Method::Quantile => "Quantile (equal counts)",
                }))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut method, Method::EqualInterval, tr("Equal interval"));
                    ui.selectable_value(
                        &mut method,
                        Method::Quantile,
                        tr("Quantile (equal counts)"),
                    );
                })
                .response
                .labelled_by(head.id);
        }
        let wanted = build(mode, &field, classes, method);
        if wanted != current {
            let json = wanted
                .as_ref()
                .map(Classification::to_json)
                .unwrap_or_default();
            match self
                .open_db()
                .and_then(|c| store::set_classify(&c, id, &json))
            {
                Ok(true) => {
                    self.history.record(undo::Edit::Classify {
                        id: id.to_string(),
                        before: stored,
                        after: json.clone(),
                    });
                    if let Some(r) = self.layers.iter_mut().find(|l| l.id == id) {
                        r.classify = json;
                    }
                    self.recompute_classes();
                }
                Ok(false) => self.push_log(format!("not found: {id}")),
                Err(e) => self.push_log(format!("classification failed: {e}")),
            }
        }
        if let Some(r) = self.class_results.get(id) {
            for e in &r.legend {
                ui.horizontal(|ui| {
                    swatch(ui, e.color);
                    ui.label(format!("{}  ({})", e.label, e.count));
                });
            }
            if let Some(note) = &r.note {
                ui.label(egui::RichText::new(note).italics());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dock_choices_build_the_stored_classification() {
        assert_eq!(build(StyleMode::Single, "x", 5, Method::Quantile), None);
        assert_eq!(
            build(StyleMode::Categorized, "cuisine", 5, Method::Quantile),
            Some(Classification::Categorized {
                field: "cuisine".into()
            })
        );
        let g = build(StyleMode::Graduated, "pop", 7, Method::Quantile);
        assert_eq!(StyleMode::of(g.as_ref()), StyleMode::Graduated);
        assert!(g.is_some_and(|c| c.validate().is_ok()));
    }
}
