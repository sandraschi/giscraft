//! Undo and redo for layer edits: show/hide, color, remove, and layers that
//! appeared (downloads, imports, processing, an agent over `--control`).
//!
//! Each step stores what it needs to go both ways: a removed layer keeps its
//! row and every feature, an added layer is snapshotted when it is undone so
//! redo can bring it back. Switching or clearing the project empties the history.
use super::*;
#[allow(unused_imports)]
use crate::tr;

/// Steps kept; the oldest is dropped beyond this.
pub(crate) const UNDO_DEPTH: usize = 50;

/// A layer as it was: its row and its features.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LayerSnapshot {
    pub layer: store::StoredLayer,
    pub features: Vec<store::StoredFeature>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Edit {
    /// (layer id, before, after)
    Visible(Vec<(String, bool, bool)>),
    Color {
        id: String,
        before: String,
        after: String,
    },
    /// Point size, line width, opacity.
    Style {
        id: String,
        before: store::Symbology,
        after: store::Symbology,
    },
    /// Colour by attribute (classification JSON; empty: single symbol).
    Classify {
        id: String,
        before: String,
        after: String,
    },
    Removed(LayerSnapshot),
    /// A layer that did not exist before. Filled with a snapshot once undone.
    Added {
        id: String,
        name: String,
        snapshot: Option<LayerSnapshot>,
    },
}

impl Edit {
    /// For the Edit menu: "Undo remove Cafes".
    pub(crate) fn label(&self) -> String {
        match self {
            Edit::Visible(v) if v.len() == 1 => {
                let (id, _, after) = &v[0];
                format!("{} {id}", if *after { "show" } else { "hide" })
            }
            Edit::Visible(v) => crate::trf(
                "show/hide {n} layers",
                &[("n", v.len().to_string().as_str())],
            ),
            Edit::Color { id, .. } => {
                crate::trf("color of {id}", &[("id", id.to_string().as_str())])
            }
            Edit::Style { id, .. } => {
                crate::trf("style of {id}", &[("id", id.to_string().as_str())])
            }
            Edit::Classify { id, .. } => {
                crate::trf("classification of {id}", &[("id", id.to_string().as_str())])
            }
            Edit::Removed(s) => crate::trf(
                "remove {name}",
                &[("name", s.layer.name.to_string().as_str())],
            ),
            Edit::Added { name, .. } => {
                crate::trf("add {name}", &[("name", name.to_string().as_str())])
            }
        }
    }
}

/// Undo and redo stacks.
#[derive(Debug, Default)]
pub(crate) struct History {
    undo: Vec<Edit>,
    redo: Vec<Edit>,
}

impl History {
    /// A new user edit: pushed on undo, redo is cleared. Consecutive color
    /// changes of one layer (a drag in the color picker) merge into one step.
    pub(crate) fn record(&mut self, edit: Edit) {
        match (self.undo.last_mut(), &edit) {
            (
                Some(Edit::Color { id, after, .. }),
                Edit::Color {
                    id: new_id,
                    after: new_after,
                    ..
                },
            ) if id == new_id => {
                *after = new_after.clone();
                self.redo.clear();
                return;
            }
            (
                Some(Edit::Style { id, after, .. }),
                Edit::Style {
                    id: new_id,
                    after: new_after,
                    ..
                },
            ) if id == new_id => {
                *after = *new_after;
                self.redo.clear();
                return;
            }
            _ => {}
        }
        self.undo.push(edit);
        if self.undo.len() > UNDO_DEPTH {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub(crate) fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }

    pub(crate) fn undo_label(&self) -> Option<String> {
        self.undo.last().map(Edit::label)
    }

    pub(crate) fn redo_label(&self) -> Option<String> {
        self.redo.last().map(Edit::label)
    }
}

/// A layer's row and features, read from the project.
pub(crate) fn snapshot(conn: &store::Connection, id: &str) -> Result<LayerSnapshot, String> {
    let layer = store::list_layers(conn)
        .map_err(|e| e.to_string())?
        .into_iter()
        .find(|l| l.id == id)
        .ok_or_else(|| format!("no layer {id}"))?;
    let features = store::list_features_all(conn, Some(id)).map_err(|e| e.to_string())?;
    Ok(LayerSnapshot { layer, features })
}

/// Put a layer back. When a newer layer has taken its id meanwhile, that one
/// stays and `s` gets the next free id.
fn restore(conn: &store::Connection, s: &mut LayerSnapshot) -> Result<(), String> {
    s.layer.id = store::free_id(conn, &s.layer.id).map_err(|e| e.to_string())?;
    store::add_layer(conn, &s.layer).map_err(|e| e.to_string())?;
    store::replace_features(conn, &s.layer.id, &s.features).map_err(|e| e.to_string())?;
    Ok(())
}

/// Apply `edit` backwards (`undo`) or forwards (redo). Returns the step to put
/// on the other stack.
pub(crate) fn apply(conn: &store::Connection, edit: Edit, undo: bool) -> Result<Edit, String> {
    let err = |e: store::StoreError| e.to_string();
    match edit {
        Edit::Visible(v) => {
            for (id, before, after) in &v {
                store::set_visible(conn, id, if undo { *before } else { *after }).map_err(err)?;
            }
            Ok(Edit::Visible(v))
        }
        Edit::Color { id, before, after } => {
            store::set_color(conn, &id, if undo { &before } else { &after }).map_err(err)?;
            Ok(Edit::Color { id, before, after })
        }
        Edit::Style { id, before, after } => {
            store::set_symbology(conn, &id, if undo { &before } else { &after }).map_err(err)?;
            Ok(Edit::Style { id, before, after })
        }
        Edit::Classify { id, before, after } => {
            store::set_classify(conn, &id, if undo { &before } else { &after }).map_err(err)?;
            Ok(Edit::Classify { id, before, after })
        }
        Edit::Removed(mut s) => {
            if undo {
                restore(conn, &mut s)?;
            } else {
                store::remove_layer(conn, &s.layer.id).map_err(err)?;
            }
            Ok(Edit::Removed(s))
        }
        Edit::Added {
            id,
            name,
            snapshot: snap,
        } => {
            if undo {
                let s = snapshot(conn, &id)?;
                store::remove_layer(conn, &id).map_err(err)?;
                Ok(Edit::Added {
                    id,
                    name,
                    snapshot: Some(s),
                })
            } else {
                let mut s = snap.ok_or_else(|| format!("{name}: nothing kept to redo"))?;
                restore(conn, &mut s)?;
                Ok(Edit::Added {
                    id: s.layer.id.clone(),
                    name,
                    snapshot: Some(s),
                })
            }
        }
    }
}

impl GisCraftApp {
    /// Edit > Undo (Ctrl+Z).
    pub(crate) fn undo(&mut self) {
        self.step_history(true);
    }

    /// Edit > Redo (Ctrl+Y, Ctrl+Shift+Z).
    pub(crate) fn redo(&mut self) {
        self.step_history(false);
    }

    fn step_history(&mut self, undo: bool) {
        let popped = if undo {
            self.history.undo.pop()
        } else {
            self.history.redo.pop()
        };
        let Some(edit) = popped else {
            self.push_log(format!("nothing to {}", if undo { "undo" } else { "redo" }));
            return;
        };
        let label = edit.label();
        let done = self
            .open_db()
            .map_err(|e| e.to_string())
            .and_then(|c| apply(&c, edit.clone(), undo));
        match done {
            Ok(back) => {
                if undo {
                    self.history.redo.push(back);
                } else {
                    self.history.undo.push(back);
                }
                self.selected_feature = None;
                // The layers this step adds back are not new user edits.
                self.history_quiet = true;
                self.refresh();
                self.history_quiet = false;
                self.push_log(format!(
                    "{}: {label}",
                    if undo { "undone" } else { "redone" }
                ));
            }
            Err(e) => {
                // Keep the step where it was so nothing is silently lost.
                if undo {
                    self.history.undo.push(edit);
                } else {
                    self.history.redo.push(edit);
                }
                self.push_log(format!(
                    "{} failed ({label}): {e}",
                    if undo { "undo" } else { "redo" }
                ));
            }
        }
    }

    /// Remove a layer as an undoable step (Delete, the layer dock, Layer menu).
    pub(crate) fn remove_layer_undoable(&mut self, id: &str) {
        let snap = self
            .open_db()
            .map_err(|e| e.to_string())
            .and_then(|c| snapshot(&c, id));
        match self.open_db().and_then(|c| store::remove_layer(&c, id)) {
            Ok(true) => {
                match snap {
                    Ok(s) => self.history.record(Edit::Removed(s)),
                    Err(e) => self.push_log(format!("remove of {id} cannot be undone: {e}")),
                }
                self.push_log(format!("removed {id}"));
                self.selected = None;
                self.selected_feature = None;
                self.history_quiet = true;
                self.refresh();
                self.history_quiet = false;
            }
            Ok(false) => self.push_log(format!("not found: {id}")),
            Err(e) => self.push_log(format!("remove failed: {e}")),
        }
    }

    /// New layers seen by `refresh` become "add" steps, unless the refresh
    /// comes from undo/redo or a project switch.
    pub(crate) fn note_new_layers(&mut self) {
        let ids: std::collections::HashSet<String> =
            self.layers.iter().map(|l| l.id.clone()).collect();
        if let Some(known) = &self.known_layer_ids {
            if !self.history_quiet {
                let added: Vec<(String, String)> = self
                    .layers
                    .iter()
                    .filter(|l| !known.contains(&l.id))
                    .map(|l| (l.id.clone(), l.name.clone()))
                    .collect();
                for (id, name) in added {
                    self.history.record(Edit::Added {
                        id,
                        name,
                        snapshot: None,
                    });
                }
            }
        }
        self.known_layer_ids = Some(ids);
    }

    /// Styling dock: point size, line width, opacity sliders and a reset.
    /// A drag updates the row in memory (no full reload) and is one undo step.
    pub(crate) fn style_controls(&mut self, ui: &mut egui::Ui, id: &str) {
        let before = self.layer_symbology(id);
        let mut sym = before;
        let mut changed = false;
        changed |= ui
            .add(
                egui::Slider::new(&mut sym.point_radius, store::Symbology::POINT_RADIUS)
                    .text(crate::tr("Point size")),
            )
            .changed();
        changed |= ui
            .add(
                egui::Slider::new(&mut sym.line_width, store::Symbology::LINE_WIDTH)
                    .text(crate::tr("Line width")),
            )
            .changed();
        changed |= ui
            .add(
                egui::Slider::new(&mut sym.opacity, store::Symbology::OPACITY)
                    .text(crate::tr("Opacity")),
            )
            .changed();
        let default = store::Symbology::default();
        if before != default && ui.button(tr("Reset style")).clicked() {
            sym = default;
            changed = true;
        }
        if !changed || sym == before {
            return;
        }
        match self
            .open_db()
            .and_then(|c| store::set_symbology(&c, id, &sym))
        {
            Ok(true) => {
                self.history.record(Edit::Style {
                    id: id.to_string(),
                    before,
                    after: sym,
                });
                if let Some(row) = self.layers.iter_mut().find(|l| l.id == id) {
                    row.symbology = sym;
                }
            }
            Ok(false) => self.push_log(format!("not found: {id}")),
            Err(e) => self.push_log(format!("style failed: {e}")),
        }
    }

    /// A different project (or a cleared one): old steps no longer apply.
    pub(crate) fn reset_history(&mut self) {
        self.history.clear();
        self.known_layer_ids = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db(tag: &str) -> String {
        std::env::temp_dir()
            .join(format!("gis-undo-{tag}-{}.db", std::process::id()))
            .to_string_lossy()
            .to_string()
    }

    fn layer_with_points(conn: &store::Connection, id: &str, n: usize) {
        let l = store::StoredLayer::new(
            id.to_string(),
            id.to_uppercase(),
            None,
            Some("point".to_string()),
            None,
        );
        assert!(store::add_layer(conn, &l).is_ok());
        let feats: Vec<store::StoredFeature> = (0..n)
            .map(|i| store::StoredFeature {
                layer_id: id.to_string(),
                name: format!("p{i}"),
                kind: "node".to_string(),
                lng: 16.3 + i as f64 * 0.001,
                lat: 48.2,
                geom_json: None,
                props: None,
            })
            .collect();
        assert!(store::replace_features(conn, id, &feats).is_ok());
    }

    #[test]
    fn remove_undo_redo_brings_back_every_feature() {
        let path = temp_db("remove");
        let conn = store::open_at(Some(&path));
        assert!(conn.is_ok(), "open temp db");
        let Ok(conn) = conn else { return };
        // More than the 500-row listing cap: undo must bring back every one.
        layer_with_points(&conn, "cafes", 600);
        assert!(store::set_color(&conn, "cafes", "#ff0000").is_ok());
        let snap = snapshot(&conn, "cafes");
        assert!(snap.is_ok());
        let Ok(snap) = snap else { return };
        let edit = Edit::Removed(snap);
        assert!(store::remove_layer(&conn, "cafes").is_ok());
        let back = apply(&conn, edit, true);
        assert!(back.is_ok(), "{back:?}");
        let again = snapshot(&conn, "cafes");
        assert_eq!(again.as_ref().map(|s| s.features.len()).ok(), Some(600));
        assert_eq!(
            again.as_ref().map(|s| s.layer.color.as_str()).ok(),
            Some("#ff0000")
        );
        let redone = back.and_then(|e| apply(&conn, e, false));
        assert!(redone.is_ok());
        assert!(snapshot(&conn, "cafes").is_err(), "redo removes it again");
        drop(conn);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn undo_does_not_overwrite_a_newer_layer_of_the_same_id() {
        let path = temp_db("taken");
        let Ok(conn) = store::open_at(Some(&path)) else {
            return;
        };
        layer_with_points(&conn, "cafes", 3);
        let Ok(old) = snapshot(&conn, "cafes") else {
            return;
        };
        assert!(store::remove_layer(&conn, "cafes").is_ok());
        layer_with_points(&conn, "cafes", 1);
        let count = |id: &str| snapshot(&conn, id).map(|s| s.features.len()).ok();
        let undone = apply(&conn, Edit::Removed(old), true);
        assert_eq!(count("cafes"), Some(1), "the newer layer is untouched");
        assert_eq!(count("cafes-2"), Some(3), "the old one is back beside it");
        assert!(undone.and_then(|e| apply(&conn, e, false)).is_ok());
        assert_eq!(count("cafes"), Some(1), "redo removes the restored one");
        assert_eq!(count("cafes-2"), None);
        drop(conn);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn added_layer_undo_keeps_it_for_redo() {
        let path = temp_db("added");
        let conn = store::open_at(Some(&path));
        assert!(conn.is_ok(), "open temp db");
        let Ok(conn) = conn else { return };
        layer_with_points(&conn, "bars", 3);
        let edit = Edit::Added {
            id: "bars".to_string(),
            name: "Bars".to_string(),
            snapshot: None,
        };
        let undone = apply(&conn, edit, true);
        assert!(
            snapshot(&conn, "bars").is_err(),
            "undo removed the new layer"
        );
        let redone = undone.and_then(|e| apply(&conn, e, false));
        assert!(redone.is_ok());
        assert_eq!(
            snapshot(&conn, "bars").map(|s| s.features.len()).ok(),
            Some(3)
        );
        drop(conn);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn visibility_and_color_go_both_ways_and_color_drags_merge() {
        let path = temp_db("vis");
        let conn = store::open_at(Some(&path));
        assert!(conn.is_ok(), "open temp db");
        let Ok(conn) = conn else { return };
        layer_with_points(&conn, "a", 1);
        let vis = |c: &store::Connection| {
            store::list_layers(c)
                .ok()
                .and_then(|l| l.into_iter().find(|l| l.id == "a"))
                .map(|l| (l.visible, l.color))
        };
        assert!(store::set_visible(&conn, "a", false).is_ok());
        let e = apply(
            &conn,
            Edit::Visible(vec![("a".to_string(), true, false)]),
            true,
        );
        assert_eq!(vis(&conn).map(|v| v.0), Some(true));
        assert!(e.and_then(|e| apply(&conn, e, false)).is_ok());
        assert_eq!(vis(&conn).map(|v| v.0), Some(false));

        let mut h = History::default();
        for c in ["#100000", "#200000", "#300000"] {
            h.record(Edit::Color {
                id: "a".to_string(),
                before: String::new(),
                after: c.to_string(),
            });
        }
        assert_eq!(h.undo.len(), 1, "one drag, one step");
        let d = store::Symbology::default();
        for r in [5.0, 6.0, 7.0] {
            h.record(Edit::Style {
                id: "a".to_string(),
                before: d,
                after: store::Symbology {
                    point_radius: r,
                    ..d
                },
            });
        }
        assert_eq!(h.undo.len(), 2, "a slider drag is one step too");
        assert!(matches!(
            h.undo.last(),
            Some(Edit::Style { before, after, .. }) if *before == d && after.point_radius == 7.0
        ));
        let styled = apply(
            &conn,
            Edit::Style {
                id: "a".to_string(),
                before: d,
                after: store::Symbology {
                    point_radius: 7.0,
                    ..d
                },
            },
            false,
        )
        .and_then(|e| apply(&conn, e, true));
        assert!(styled.is_ok());
        let now = store::list_layers(&conn)
            .ok()
            .and_then(|l| l.into_iter().find(|l| l.id == "a"))
            .map(|l| l.symbology);
        assert_eq!(now, Some(d), "undo restores the old style");
        h.undo.truncate(1);
        assert_eq!(
            h.undo.last(),
            Some(&Edit::Color {
                id: "a".to_string(),
                before: String::new(),
                after: "#300000".to_string()
            })
        );
        for i in 0..(UNDO_DEPTH + 5) {
            h.record(Edit::Visible(vec![(format!("l{i}"), true, false)]));
        }
        assert_eq!(h.undo.len(), UNDO_DEPTH);
        drop(conn);
        let _ = std::fs::remove_file(&path);
    }
}
