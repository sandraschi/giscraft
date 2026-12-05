//! Position and walking routes: the `position.get` and `route.walk` tools
//! and their CLI twins.
use giscraft_core::navigate;
use giscraft_core::position::{self, Fix};
use giscraft_core::routing::{self, WalkGraph};
use giscraft_store as store;
use serde_json::{json, Value};
use std::path::Path;

fn fail(op: &str, e: impl std::fmt::Display) -> Value {
    json!({"error": e.to_string(), "op": op})
}

fn fix_json(f: &Fix) -> Value {
    json!({"lng": f.lng, "lat": f.lat, "accuracy_m": f.accuracy_m, "source": f.source, "at": f.at, "label": f.label()})
}

pub fn position_get(timeout_s: u64) -> Value {
    match position::device_fix(timeout_s) {
        Ok(f) => fix_json(&f),
        Err(e) => fail("position.get", e),
    }
}

/// The extract to route on: the argument, else `GISCRAFT_ROUTING_PBF`.
pub fn routing_pbf(arg: Option<&str>) -> Option<String> {
    arg.map(str::to_string)
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            std::env::var("GISCRAFT_ROUTING_PBF")
                .ok()
                .filter(|s| !s.trim().is_empty())
        })
}

pub fn route_walk(
    db: Option<&str>,
    pbf: Option<&str>,
    from: &str,
    to: &str,
    here: Option<&str>,
    layer_id: Option<&str>,
    full: bool,
) -> Value {
    const OP: &str = "route.walk";
    if to.trim().is_empty() {
        return fail(
            OP,
            "invalid input: 'to' is required (a place name, 'lat, lng' or 'here')",
        );
    }
    let Some(pbf) = routing_pbf(pbf) else {
        return fail(
            OP,
            "invalid input: no extract to route on; pass pbf (a Geofabrik .osm.pbf) or set GISCRAFT_ROUTING_PBF",
        );
    };
    let here_fix = match here.map(str::trim).filter(|h| !h.is_empty()) {
        None => None,
        Some(h) => match position::parse_lat_lng(h) {
            Some((lng, lat)) => Fix::manual(lng, lat, "manual").ok(),
            None => {
                return fail(
                    OP,
                    format!("invalid input: here must be 'lat, lng', got '{h}'"),
                )
            }
        },
    };
    let (a, b) = match crate::rt().block_on(navigate::resolve_trip(from, to, here_fix.as_ref())) {
        Ok(x) => x,
        Err(e) => return fail(OP, e),
    };
    let need = if full {
        None
    } else {
        match routing::area_for((a.lng, a.lat), (b.lng, b.lat)) {
            Ok(bb) => Some(bb),
            Err(e) => return fail(OP, e),
        }
    };
    let started = std::time::Instant::now();
    let (graph, cached) = match WalkGraph::open_covering(Path::new(&pbf), need) {
        Ok(g) => g,
        Err(e) => return fail(OP, e),
    };
    let graph_s = started.elapsed().as_secs_f64();
    let r = match graph.route((a.lng, a.lat), (b.lng, b.lat)) {
        Ok(r) => r,
        Err(e) => return fail(OP, e),
    };
    let out_id = layer_id
        .filter(|l| !l.trim().is_empty())
        .unwrap_or("route")
        .to_string();
    let conn = match store::open_at(db) {
        Ok(c) => c,
        Err(e) => return fail(OP, e),
    };
    let feats = navigate::route_features(&r, &a, &b);
    let name = format!("Walk to {}", b.label);
    if let Err(e) = crate::overlay_ops::save(&conn, &out_id, name, "route:walk", feats) {
        return fail(OP, e);
    }
    let (nodes, edges) = graph.size();
    json!({
        "summary": routing::describe(&r),
        "meters": r.meters.round(),
        "minutes": (r.seconds / 60.0).round(),
        "from": {"label": a.label, "lng": a.lng, "lat": a.lat},
        "to": {"label": b.label, "lng": b.lng, "lat": b.lat},
        "snap_m": {"from": r.snap_from_m.round(), "to": r.snap_to_m.round()},
        "layer_id": out_id,
        "graph": {"cached": cached, "seconds": (graph_s * 10.0).round() / 10.0, "junctions": nodes, "edges": edges},
    })
}
