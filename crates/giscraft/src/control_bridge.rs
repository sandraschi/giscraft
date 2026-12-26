//! The live-app control channel (`--control`): polling and command execution.
#[allow(unused_imports)]
use super::*;

impl GisCraftApp {
    /// Poll the control channel (called every frame when `--control` runs).
    /// Drains first, executes after, so no borrow of self overlaps the queue.
    pub(crate) fn poll_control(&mut self) {
        let mut pending = Vec::new();
        if let Some(rx) = self.control_rx.as_ref() {
            while let Ok(req) = rx.try_recv() {
                let control::ControlRequest {
                    method,
                    params,
                    respond,
                    ..
                } = req;
                pending.push((method, params, respond));
            }
        }
        for (method, params, respond) in pending {
            let reply = self.execute_control(method.as_str(), &params);
            let _ = respond.send(reply);
        }
    }

    /// Execute one validated control request against live app state.
    /// Pure dispatch: every arm returns data, never panics.
    pub(crate) fn execute_control(
        &mut self,
        method: &str,
        params: &serde_json::Value,
    ) -> serde_json::Value {
        let str_param = |key: &str| {
            params
                .get(key)
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string()
        };
        let opt_str = |key: &str| {
            params
                .get(key)
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
        };
        match method {
            "project.status" => serde_json::json!({
                "db": self.db_path,
                "crs": "EPSG:3857",
                "layers": self.layers.len(),
                "center": [self.center_lng, self.center_lat],
                "zoom": self.zoom,
                "selected": self.selected,
            }),
            "layer.add" => {
                let id = str_param("id");
                let name = str_param("name");
                if id.trim().is_empty() || name.trim().is_empty() {
                    return serde_json::json!({"error": "invalid params: id and name required"});
                }
                let layer = store::StoredLayer::new(
                    id,
                    name,
                    opt_str("source"),
                    opt_str("geom_type"),
                    opt_str("crs"),
                );
                match self
                    .open_db()
                    .and_then(|c| store::save_layer(&c, &layer, &[], true))
                {
                    Ok(s) => {
                        self.refresh();
                        serde_json::json!({"added": s.id})
                    }
                    Err(e) => serde_json::json!({"error": e.to_string()}),
                }
            }
            "layer.list" => match self.open_db() {
                Ok(conn) => match store::list_layers(&conn) {
                    Ok(layers) => {
                        let counts = store::feature_counts(&conn).unwrap_or_default();
                        let rows: Vec<serde_json::Value> = layers
                            .into_iter()
                            .map(|l| {
                                let n = counts
                                    .iter()
                                    .find(|(id, _)| *id == l.id)
                                    .map(|(_, n)| *n)
                                    .unwrap_or(0);
                                serde_json::json!({"id": l.id, "name": l.name, "visible": l.visible, "features": n})
                            })
                            .collect();
                        serde_json::json!({"count": rows.len(), "layers": rows})
                    }
                    Err(e) => serde_json::json!({"error": e.to_string()}),
                },
                Err(e) => serde_json::json!({"error": e.to_string()}),
            },
            "layer.remove" => {
                let id = str_param("id");
                if id.trim().is_empty() {
                    return serde_json::json!({"error": "invalid params: id required"});
                }
                match self
                    .open_db()
                    .and_then(|c| store::remove_layer(&c, id.as_str()))
                {
                    Ok(removed) => {
                        if removed {
                            self.selected = None;
                            self.selected_feature = None;
                            self.refresh();
                        }
                        serde_json::json!({"id": id, "removed": removed})
                    }
                    Err(e) => serde_json::json!({"error": e.to_string()}),
                }
            }
            "layer.color" => {
                let id = str_param("id");
                let color = str_param("color");
                if id.trim().is_empty() {
                    return serde_json::json!({"error": "invalid params: id required"});
                }
                match tiles::parse_layer_color(&color) {
                    Err(e) => serde_json::json!({"error": e.to_string()}),
                    Ok(_) => match self
                        .open_db()
                        .and_then(|c| store::set_color(&c, id.as_str(), color.trim()))
                    {
                        Ok(updated) => {
                            self.refresh();
                            serde_json::json!({"id": id, "color": color.trim(), "updated": updated})
                        }
                        Err(e) => serde_json::json!({"error": e.to_string()}),
                    },
                }
            }
            "layer.style" => {
                let id = str_param("id");
                let f = |k: &str| params.get(k).and_then(|v| v.as_f64()).map(|v| v as f32);
                let reset = params
                    .get("reset")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let Some(row) = self.layers.iter().find(|l| l.id == id) else {
                    return serde_json::json!({"error": format!("no layer with id '{id}'")});
                };
                let before = row.symbology;
                let class_before = row.classify.clone();
                let class_change = match giscraft_core::classify::from_args(
                    params.get("classify_mode").and_then(|v| v.as_str()),
                    params.get("classify_field").and_then(|v| v.as_str()),
                    params.get("classes").and_then(|v| v.as_u64()),
                    params.get("method").and_then(|v| v.as_str()),
                ) {
                    Ok(c) => c,
                    Err(e) => return serde_json::json!({"error": e}),
                };
                let class_after = match (&class_change, reset) {
                    (Some(c), _) => c.as_ref().map(|c| c.to_json()).unwrap_or_default(),
                    (None, true) => String::new(),
                    (None, false) => class_before.clone(),
                };
                if class_after != class_before {
                    match self
                        .open_db()
                        .and_then(|c| store::set_classify(&c, &id, &class_after))
                    {
                        Ok(_) => self.history.record(undo::Edit::Classify {
                            id: id.clone(),
                            before: class_before,
                            after: class_after.clone(),
                        }),
                        Err(e) => return serde_json::json!({"error": e.to_string()}),
                    }
                }
                let after = if reset {
                    store::Symbology::default()
                } else {
                    before.with(f("point_radius"), f("line_width"), f("opacity"))
                };
                match self
                    .open_db()
                    .and_then(|c| store::set_symbology(&c, &id, &after))
                {
                    Ok(_) => {
                        self.history.record(undo::Edit::Style {
                            id: id.clone(),
                            before,
                            after,
                        });
                        self.refresh();
                        let legend = self.class_results.get(&id).map(|r| r.legend.clone());
                        serde_json::json!({"id": id, "before": before, "symbology": after,
                            "classification": class_after, "legend": legend})
                    }
                    Err(e) => serde_json::json!({"error": e.to_string()}),
                }
            }
            "layer.visible" => {
                let id = str_param("id");
                let Some(visible) = params.get("visible").and_then(|v| v.as_bool()) else {
                    return serde_json::json!({"error": "invalid params: visible must be true or false"});
                };
                let targets: Vec<(String, bool)> = self
                    .layers
                    .iter()
                    .filter(|l| id == "all" || l.id == id)
                    .map(|l| (l.id.clone(), l.visible))
                    .collect();
                if targets.is_empty() {
                    return serde_json::json!({"error": format!("no layer with id '{id}'")});
                }
                let mut changed = Vec::new();
                for (lid, before) in &targets {
                    match self
                        .open_db()
                        .and_then(|c| store::set_visible(&c, lid, visible))
                    {
                        Ok(_) if *before != visible => {
                            changed.push((lid.clone(), *before, visible))
                        }
                        Ok(_) => {}
                        Err(e) => return serde_json::json!({"error": e.to_string()}),
                    }
                }
                if !changed.is_empty() {
                    self.history.record(undo::Edit::Visible(changed));
                }
                self.refresh();
                let ids: Vec<String> = targets.into_iter().map(|(l, _)| l).collect();
                serde_json::json!({"visible": visible, "layers": ids})
            }
            "ui.inspect" => {
                let canvas = self
                    .last_rect
                    .map(|r| serde_json::json!({"w": r.width(), "h": r.height()}));
                serde_json::json!({
                    "version": env!("CARGO_PKG_VERSION"),
                    "center": [self.center_lng, self.center_lat],
                    "zoom": self.zoom,
                    "selected": self.selected,
                    "layers": self.layers.len(),
                    "db": self.db_path,
                    "canvas": canvas,
                })
            }
            "map.fit" => {
                let only = opt_str("layer_id");
                self.fit_only = only.filter(|s| !s.trim().is_empty());
                self.fit_requested = true;
                serde_json::json!({"queued": true})
            }
            "map.render" => {
                let w = params
                    .get("width")
                    .and_then(|v| v.as_u64())
                    .and_then(|n| u32::try_from(n).ok())
                    .unwrap_or(1280)
                    .clamp(64, 2048);
                let h = params
                    .get("height")
                    .and_then(|v| v.as_u64())
                    .and_then(|n| u32::try_from(n).ok())
                    .unwrap_or(860)
                    .clamp(64, 2048);
                let with_tiles = params
                    .get("tiles")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true);
                match self.open_db() {
                    Ok(conn) => {
                        let layers = store::list_layers(&conn).unwrap_or_default();
                        let feats = store::list_features_all(&conn, None).unwrap_or_default();
                        let rows: Vec<LayerRow> = layers
                            .into_iter()
                            .map(|l| {
                                let n = store::feature_counts(&conn)
                                    .unwrap_or_default()
                                    .iter()
                                    .find(|(id, _)| *id == l.id)
                                    .map(|(_, n)| *n)
                                    .unwrap_or(0);
                                LayerRow {
                                    id: l.id,
                                    name: l.name,
                                    source: l.source,
                                    geom_type: l.geom_type,
                                    visible: l.visible,
                                    color: l.color,
                                    symbology: l.symbology,
                                    classify: l.classify,
                                    features: n,
                                }
                            })
                            .collect();
                        let tmpl = resolve_tile_template(&rows);
                        match render_preview(&feats, &rows, w, h, with_tiles, &tmpl) {
                            Ok(bytes) => {
                                let mut path = std::env::temp_dir();
                                path.push(format!("giscraft-control-{}.bmp", std::process::id()));
                                match std::fs::write(&path, &bytes) {
                                    Ok(()) => serde_json::json!({"path": path.to_string_lossy()}),
                                    Err(e) => serde_json::json!({"error": format!("write: {e}")}),
                                }
                            }
                            Err(e) => serde_json::json!({"error": e}),
                        }
                    }
                    Err(e) => serde_json::json!({"error": e.to_string()}),
                }
            }
            "processing.buffer" => {
                let layer_id = str_param("layer_id");
                let distance_m = params
                    .get("distance")
                    .or_else(|| params.get("distance_m"))
                    .and_then(|v| v.as_f64())
                    .unwrap_or(200.0);
                if layer_id.trim().is_empty() {
                    return serde_json::json!({"error": "invalid params: layer_id required"});
                }
                if distance_m == 0.0 || !distance_m.is_finite() || distance_m.abs() > 1_000_000.0 {
                    return serde_json::json!({"error": "invalid params: distance must be non-zero, at most 1000000 m (negative shrinks polygons)"});
                }
                let segments = params
                    .get("segments")
                    .and_then(|v| v.as_u64())
                    .and_then(|n| usize::try_from(n).ok())
                    .unwrap_or(24);
                let output_layer = opt_str("output_layer");
                let conn = match self.open_db() {
                    Ok(c) => c,
                    Err(e) => return serde_json::json!({"error": e.to_string()}),
                };
                let feats = match store::list_features_all(&conn, Some(layer_id.as_str())) {
                    Ok(f) => f,
                    Err(e) => return serde_json::json!({"error": e.to_string()}),
                };
                if feats.is_empty() {
                    return serde_json::json!({"error": format!("layer not found or empty: {layer_id}")});
                }
                let raw: Vec<giscraft_core::import::RawFeature> = feats
                    .into_iter()
                    .map(|f| giscraft_core::import::RawFeature {
                        name: f.name,
                        kind: f.kind,
                        lng: f.lng,
                        lat: f.lat,
                        geom_json: f.geom_json,
                        props: f.props.clone(),
                    })
                    .collect();
                let buffered =
                    match giscraft_core::overlay::buffer_layer(&raw, distance_m, segments) {
                        Ok(b) => b,
                        Err(e) => return serde_json::json!({"error": e.to_string()}),
                    };
                let chosen = output_layer.is_some();
                let out_id = output_layer.unwrap_or_else(|| format!("{layer_id}-buffer"));
                let out_name = format!("{layer_id} buffer ({distance_m}m)");
                let new_layer = store::StoredLayer::new(
                    out_id.clone(),
                    out_name,
                    Some("processing:buffer".to_string()),
                    Some("polygon".to_string()),
                    None,
                );

                let stored_feats: Vec<store::StoredFeature> = buffered
                    .into_iter()
                    .map(|f| store::StoredFeature {
                        layer_id: out_id.clone(),
                        name: f.name,
                        kind: f.kind,
                        lng: f.lng,
                        lat: f.lat,
                        geom_json: f.geom_json,
                        props: f.props.clone(),
                    })
                    .collect();
                match store::save_layer(&conn, &new_layer, &stored_feats, chosen) {
                    Ok(s) => {
                        self.refresh();
                        serde_json::json!({
                            "input_layer": layer_id,
                            "output_layer": s.id,
                            "distance_m": distance_m,
                            "buffered": s.stored,
                        })
                    }
                    Err(e) => serde_json::json!({"error": e.to_string()}),
                }
            }
            _ => serde_json::json!({"error": format!("unknown method: {method}")}),
        }
    }
}
