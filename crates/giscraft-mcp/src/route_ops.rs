//! Position and walking routes: the `position.get` and `route.walk` tools
//! and their CLI twins.
use giscraft_core::navigate;
use giscraft_core::position::{self, Fix};
use giscraft_core::routing::{self, Graph, Profile};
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

/// Arguments of `route.plan` / `route.walk`.
pub struct Trip<'a> {
    pub db: Option<&'a str>,
    pub pbf: Option<&'a str>,
    pub from: &'a str,
    pub to: &'a str,
    pub here: Option<&'a str>,
    pub layer_id: Option<&'a str>,
    pub full: bool,
}

pub fn route_plan(trip: &Trip<'_>, mode: &str) -> Value {
    let profile = match Profile::parse(mode) {
        Ok(p) => p,
        Err(e) => return fail("route.plan", e),
    };
    route(trip, profile, "route.plan")
}

pub fn route_walk(trip: &Trip<'_>) -> Value {
    route(trip, Profile::Foot, "route.walk")
}

fn route(trip: &Trip<'_>, profile: Profile, op: &str) -> Value {
    let Trip {
        db,
        pbf,
        from,
        to,
        here,
        layer_id,
        full,
    } = *trip;
    let fail = |e: &dyn std::fmt::Display| self::fail(op, e);
    if to.trim().is_empty() {
        return fail(&"invalid input: 'to' is required (a place name, 'lat, lng' or 'here')");
    }
    let Some(pbf) = routing_pbf(pbf) else {
        return fail(&"invalid input: no extract to route on; pass pbf (a Geofabrik .osm.pbf) or set GISCRAFT_ROUTING_PBF",
        );
    };
    let here_fix = match here.map(str::trim).filter(|h| !h.is_empty()) {
        None => None,
        Some(h) => match position::parse_lat_lng(h) {
            Some((lng, lat)) => Fix::manual(lng, lat, "manual").ok(),
            None => {
                return fail(&format!(
                    "invalid input: here must be 'lat, lng', got '{h}'"
                ))
            }
        },
    };
    let (a, b) = match crate::rt().block_on(navigate::resolve_trip(from, to, here_fix.as_ref())) {
        Ok(x) => x,
        Err(e) => return fail(&e),
    };
    let need = if full {
        None
    } else {
        match routing::area_for((a.lng, a.lat), (b.lng, b.lat)) {
            Ok(bb) => Some(bb),
            Err(e) => return fail(&e),
        }
    };
    let started = std::time::Instant::now();
    let (graph, cached) = match Graph::open_covering(Path::new(&pbf), need, profile) {
        Ok(g) => g,
        Err(e) => return fail(&e),
    };
    let graph_s = started.elapsed().as_secs_f64();
    let r = match graph.route((a.lng, a.lat), (b.lng, b.lat)) {
        Ok(r) => r,
        Err(e) => return fail(&e),
    };
    let out_id = layer_id
        .filter(|l| !l.trim().is_empty())
        .unwrap_or("route")
        .to_string();
    let conn = match store::open_at(db) {
        Ok(c) => c,
        Err(e) => return fail(&e),
    };
    let feats = navigate::route_features(&r, &a, &b);
    let name = format!("{} to {}", routing::describe(&r), b.label);
    let source = format!("route:{}", profile.name());
    if let Err(e) = crate::overlay_ops::save(&conn, &out_id, name, &source, feats) {
        return fail(&e);
    }
    let (nodes, edges) = graph.size();
    json!({
        "mode": profile.name(),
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
