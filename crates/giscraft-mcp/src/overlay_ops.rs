//! Store-backed clip and dissolve (the `processing.clip` and
//! `processing.dissolve` tools and their CLI twins).
use giscraft_core::import::RawFeature;
use giscraft_core::overlay;
use giscraft_store as store;
use serde_json::{json, Value};

fn load(conn: &store::Connection, id: &str) -> Result<Vec<RawFeature>, String> {
    let feats = store::list_features_all(conn, Some(id)).map_err(|e| e.to_string())?;
    if feats.is_empty() {
        return Err(format!("layer not found or empty: {id}"));
    }
    Ok(feats
        .into_iter()
        .map(|f| RawFeature {
            name: f.name,
            kind: f.kind,
            lng: f.lng,
            lat: f.lat,
            geom_json: f.geom_json,
            props: f.props,
        })
        .collect())
}

/// Store `out` as a layer: under `chosen` (an error when that id is taken),
/// else under `default` or the next free id. Returns the id and count.
pub fn save(
    conn: &store::Connection,
    chosen: Option<&str>,
    default: &str,
    name: String,
    source: &str,
    out: Vec<RawFeature>,
) -> Result<store::Saved, String> {
    let chosen = chosen.map(str::trim).filter(|s| !s.is_empty());
    let out_id = chosen.unwrap_or(default);
    let geom = giscraft_core::formats::geom_type_of(&out);
    let layer = store::StoredLayer::new(
        out_id.to_string(),
        name,
        Some(source.to_string()),
        Some(geom.to_string()),
        None,
    );
    let rows: Vec<store::StoredFeature> = out
        .into_iter()
        .map(|f| store::StoredFeature {
            layer_id: out_id.to_string(),
            name: f.name,
            kind: f.kind,
            lng: f.lng,
            lat: f.lat,
            geom_json: f.geom_json,
            props: f.props,
        })
        .collect();
    store::save_layer(conn, &layer, &rows, chosen.is_some()).map_err(|e| e.to_string())
}

fn fail(op: &str, e: impl std::fmt::Display) -> Value {
    json!({"error": e.to_string(), "op": op})
}

/// Import tag-filtered features from a local `.osm.pbf` extract.
pub fn pbf_import(
    db: Option<&str>,
    path: &str,
    filter: &str,
    bbox: Option<giscraft_core::geo::Bbox>,
    ways: bool,
    max_features: usize,
    layer_id: Option<&str>,
) -> Value {
    const OP: &str = "osm.pbf_import";
    let p = std::path::Path::new(path);
    if !p.is_file() {
        return fail(OP, format!("invalid input: no such file: {path}"));
    }
    let filter_rules = match giscraft_core::pbf::TagFilter::parse(filter) {
        Ok(f) => f,
        Err(e) => return fail(OP, e),
    };
    let opts = giscraft_core::pbf::PbfOptions {
        filter: filter_rules,
        bbox,
        ways,
        max_features,
    };
    let loaded = match giscraft_core::pbf::load(p, &opts) {
        Ok(l) => l,
        Err(e) => return fail(OP, e),
    };
    if loaded.features.is_empty() {
        return json!({"layer_id": null, "features": 0, "note": "nothing matched the filter"});
    }
    let slug: String = filter
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let conn = match store::open_at(db) {
        Ok(c) => c,
        Err(e) => return fail(OP, e),
    };
    match save(
        &conn,
        layer_id,
        &format!("pbf-{slug}"),
        format!("{filter} (pbf)"),
        "osm-pbf",
        loaded.features,
    ) {
        Ok(s) => json!({
            "layer_id": s.id,
            "features": s.stored,
            "nodes": loaded.nodes,
            "ways": loaded.ways,
            "incomplete_ways": loaded.incomplete_ways,
            "truncated": loaded.truncated,
        }),
        Err(e) => fail(OP, e),
    }
}

pub fn clip(
    db: Option<&str>,
    layer_id: &str,
    clip_layer: &str,
    invert: bool,
    output: Option<&str>,
) -> Value {
    const OP: &str = "processing.clip";
    if layer_id.trim().is_empty() || clip_layer.trim().is_empty() {
        return fail(OP, "invalid input: layer_id and clip_layer are required");
    }
    let conn = match store::open_at(db) {
        Ok(c) => c,
        Err(e) => return fail(OP, e),
    };
    let (input, area) = match (load(&conn, layer_id), load(&conn, clip_layer)) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(e), _) | (_, Err(e)) => return fail(OP, e),
    };
    let out = match overlay::clip(&input, &area, invert) {
        Ok(o) => o,
        Err(e) => return fail(OP, e),
    };
    if out.is_empty() {
        return fail(OP, "nothing left after clipping (no overlap)");
    }
    let suffix = if invert { "outside" } else { "clip" };
    let default = format!("{layer_id}-{suffix}");
    let name = format!("{layer_id} {suffix} by {clip_layer}");
    match save(&conn, output, &default, name, "processing:clip", out) {
        Ok(s) => {
            json!({"input_layer": layer_id, "clip_layer": clip_layer, "invert": invert, "output_layer": s.id, "features": s.stored})
        }
        Err(e) => fail(OP, e),
    }
}

pub fn dissolve(
    db: Option<&str>,
    layer_id: &str,
    by_field: Option<&str>,
    output: Option<&str>,
) -> Value {
    const OP: &str = "processing.dissolve";
    if layer_id.trim().is_empty() {
        return fail(OP, "invalid input: layer_id must not be empty");
    }
    let conn = match store::open_at(db) {
        Ok(c) => c,
        Err(e) => return fail(OP, e),
    };
    let input = match load(&conn, layer_id) {
        Ok(i) => i,
        Err(e) => return fail(OP, e),
    };
    let by = by_field.filter(|f| !f.trim().is_empty());
    let (out, skipped) = match overlay::dissolve(&input, by) {
        Ok(o) => o,
        Err(e) => return fail(OP, e),
    };
    let default = format!("{layer_id}-dissolved");
    let name = match by {
        Some(f) => format!("{layer_id} dissolved by {f}"),
        None => format!("{layer_id} dissolved"),
    };
    match save(&conn, output, &default, name, "processing:dissolve", out) {
        Ok(s) => {
            json!({"input_layer": layer_id, "by_field": by, "output_layer": s.id, "features": s.stored, "skipped_non_polygons": skipped})
        }
        Err(e) => fail(OP, e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(name: &str, x0: f64, d: f64, district: &str) -> RawFeature {
        let ring = json!([
            [x0, 48.0],
            [x0 + d, 48.0],
            [x0 + d, 48.0 + d],
            [x0, 48.0 + d],
            [x0, 48.0]
        ]);
        RawFeature {
            name: name.into(),
            kind: "polygon".into(),
            lng: x0 + d / 2.0,
            lat: 48.0 + d / 2.0,
            geom_json: Some(json!({"type": "Polygon", "coordinates": [ring]}).to_string()),
            props: Some(json!({ "district": district }).to_string()),
        }
    }

    #[test]
    fn clip_and_dissolve_round_trip_through_the_store() {
        let path = std::env::temp_dir().join(format!("giscraft-overlay-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let db = path.to_string_lossy().to_string();
        let conn = store::open_at(Some(&db));
        assert!(conn.is_ok());
        let Ok(conn) = conn else { return };
        let parts = vec![
            square("a", 16.0, 0.1, "1"),
            square("b", 16.1, 0.1, "1"),
            square("c", 16.5, 0.1, "2"),
        ];
        assert!(save(&conn, None, "parcels", "parcels".into(), "test", parts).is_ok());
        assert!(save(
            &conn,
            None,
            "area",
            "area".into(),
            "test",
            vec![square("box", 16.05, 0.1, "x")]
        )
        .is_ok());

        let d = dissolve(Some(&db), "parcels", Some("district"), None);
        assert_eq!(d["features"], 2, "{d}");
        assert_eq!(d["output_layer"], "parcels-dissolved");

        let c = clip(Some(&db), "parcels", "area", false, Some("cut"));
        assert_eq!(c["features"], 2, "a and b overlap the box, c does not: {c}");
        let none = clip(Some(&db), "parcels", "missing", false, None);
        assert!(none["error"]
            .as_str()
            .is_some_and(|e| e.contains("not found")));
        let _ = std::fs::remove_file(&path);
    }
}
