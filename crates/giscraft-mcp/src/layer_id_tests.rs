//! A tool never throws away a layer that is already in the project: a chosen
//! id that is taken is an error, a default id moves on to the next free one,
//! and only a repeated lookup refreshes its own result.
use super::*;

struct Project {
    dir: std::path::PathBuf,
    db: String,
}

impl Project {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("giscraft-ids-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(std::fs::create_dir_all(&dir).is_ok());
        let db = dir.join("p.db").to_string_lossy().to_string();
        Self { dir, db }
    }

    fn file(&self, name: &str, text: &str) -> String {
        let p = self.dir.join(name);
        assert!(std::fs::write(&p, text).is_ok());
        p.to_string_lossy().to_string()
    }

    fn call(&self, tool: &str, mut args: Value) -> Value {
        args["db"] = json!(self.db);
        let out = call_tool(tool, &args, None);
        let text = out["content"][0]["text"].as_str().unwrap_or("null");
        serde_json::from_str(text).unwrap_or(Value::Null)
    }

    /// Feature names of one layer.
    fn names(&self, layer: &str) -> Vec<String> {
        store::open_at(Some(&self.db))
            .and_then(|c| store::list_features_all(&c, Some(layer)))
            .map(|r| r.into_iter().map(|f| f.name).collect())
            .unwrap_or_default()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const ONE: &str = "name,lat,lng\nfirst,48.2,16.3\n";
const TWO: &str = "name,lat,lng\nsecond,48.2,16.3\n";

#[test]
fn importing_two_files_of_the_same_name_keeps_both() {
    let p = Project::new("same-name");
    let first = p.file("shops.csv", ONE);
    p.call("layer.import", json!({ "path": first }));
    p.file("shops.csv", TWO);
    let out = p.call("layer.import", json!({ "path": first }));
    assert_eq!(p.names("shops"), ["first"]);
    let id = out["ingest"]["layer"].as_str().unwrap_or_default();
    assert_ne!(id, "shops");
    assert_eq!(
        p.names(id),
        ["second"],
        "the answer names the real id: {out}"
    );
}

#[test]
fn a_chosen_id_that_is_taken_is_an_error() {
    let p = Project::new("chosen");
    let (a, b) = (p.file("a.csv", ONE), p.file("b.csv", TWO));
    p.call("layer.import", json!({"path": a, "layer_id": "mine"}));
    let tries = [
        ("layer.import", json!({"path": b, "layer_id": "mine"})),
        ("layer.add", json!({"id": "mine", "name": "Other"})),
        (
            "wkt.show",
            json!({"wkt": "POINT(16 48)", "layer_id": "mine"}),
        ),
        (
            "processing.buffer",
            json!({"layer_id": "mine", "distance": 50, "output_layer": "mine"}),
        ),
        (
            "processing.nearest",
            json!({"source_layer": "mine", "target_layer": "mine", "output_layer": "mine"}),
        ),
        (
            "processing.geodesic",
            json!({"shape": "circle", "lng": 16, "lat": 48, "radius_m": 100, "output_layer": "mine"}),
        ),
    ];
    for (tool, args) in tries {
        let out = p.call(tool, args);
        assert!(
            out.to_string().contains("already exists"),
            "{tool} must refuse: {out}"
        );
        assert_eq!(p.names("mine"), ["first"], "{tool} changed the layer");
    }
}

#[test]
fn repeated_processing_keeps_the_earlier_result() {
    let p = Project::new("repeat");
    let a = p.file("pts.csv", ONE);
    p.call("layer.import", json!({ "path": a }));
    let args = json!({"layer_id": "pts", "distance": 50});
    let one = p.call("processing.buffer", args.clone());
    let two = p.call("processing.buffer", args);
    assert_eq!(one["output_layer"], "pts-buffer");
    assert_ne!(two["output_layer"], "pts-buffer");
    assert_eq!(p.names(two["output_layer"].as_str().unwrap_or("")).len(), 1);
}

#[test]
fn a_repeated_lookup_refreshes_only_its_own_layer() {
    let p = Project::new("lookup");
    let hits = |n: &str| json!([{"name": n, "kind": "node", "lng": 16.3, "lat": 48.2}]);
    let store_hits = |n: &str| {
        ingest_hits(
            Some(&p.db),
            "cafes",
            "Cafes",
            "overpass",
            "point",
            &hits(n),
            "test",
        )
    };
    store_hits("old");
    assert_eq!(store_hits("new")["layer"], "cafes");
    assert_eq!(p.names("cafes"), ["new"]);
    // The same id made from a file belongs to the user.
    let f = p.file("bars.csv", ONE);
    p.call("layer.import", json!({ "path": f }));
    let out = ingest_hits(
        Some(&p.db),
        "bars",
        "Bars",
        "overpass",
        "point",
        &hits("found"),
        "test",
    );
    assert_ne!(out["layer"], "bars", "{out}");
    assert_eq!(p.names("bars"), ["first"]);
}
