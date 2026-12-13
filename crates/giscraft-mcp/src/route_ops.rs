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

/// The GTFS feed for transit: the argument, else `GISCRAFT_TRANSIT_GTFS`.
pub fn transit_gtfs(arg: Option<&str>) -> Option<String> {
    arg.map(str::to_string)
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            std::env::var("GISCRAFT_TRANSIT_GTFS")
                .ok()
                .filter(|s| !s.trim().is_empty())
        })
}

/// Arguments of `route.transit`.
pub struct TransitArgs<'a> {
    pub db: Option<&'a str>,
    pub gtfs: Option<&'a str>,
    pub from: &'a str,
    pub to: &'a str,
    pub here: Option<&'a str>,
    /// "HH:MM"; default now in the feed's time zone.
    pub depart: Option<&'a str>,
    /// "YYYY-MM-DD"; default today in the feed's time zone.
    pub date: Option<&'a str>,
    pub layer_id: Option<&'a str>,
    /// OSM extract for street walks (default `$GISCRAFT_ROUTING_PBF`); none: straight lines.
    pub pbf: Option<&'a str>,
}

pub fn route_transit(a: &TransitArgs<'_>) -> Value {
    use giscraft_core::transit::{self, TransitNet};
    const OP: &str = "route.transit";
    if a.to.trim().is_empty() {
        return fail(
            OP,
            "invalid input: 'to' is required (a place name, 'lat, lng' or 'here')",
        );
    }
    let Some(gtfs) = transit_gtfs(a.gtfs) else {
        return fail(
            OP,
            "invalid input: no timetable; pass gtfs (a GTFS zip, e.g. Toei-Train-GTFS.zip) or set GISCRAFT_TRANSIT_GTFS",
        );
    };
    let here_fix = match a.here.map(str::trim).filter(|h| !h.is_empty()) {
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
    let started = std::time::Instant::now();
    let feed = match transit::read_feeds(&transit::split_feeds(&gtfs)) {
        Ok(f) => f,
        Err(e) => return fail(OP, e),
    };
    let tz = transit::feed_timezone(&feed);
    let (today, now_s) = match transit::now_in(&tz) {
        Ok(x) => x,
        Err(e) => return fail(OP, e),
    };
    let date = match a.date.map(str::trim).filter(|d| !d.is_empty()) {
        None => today,
        Some(d) => match transit::parse_date(d) {
            Some(x) => x,
            None => {
                return fail(
                    OP,
                    format!("invalid input: date must be YYYY-MM-DD, got '{d}'"),
                )
            }
        },
    };
    let depart_s = match a.depart.map(str::trim).filter(|d| !d.is_empty()) {
        None => now_s,
        Some(t) => match transit::parse_hhmm(t) {
            Some(x) => x,
            None => {
                return fail(
                    OP,
                    format!("invalid input: depart must be HH:MM, got '{t}'"),
                )
            }
        },
    };
    let net = match TransitNet::from_feed(feed, date) {
        Ok(n) => n,
        Err(e) => return fail(OP, e),
    };
    let load_s = started.elapsed().as_secs_f64();
    let (from, to) =
        match crate::rt().block_on(navigate::resolve_trip(a.from, a.to, here_fix.as_ref())) {
            Ok(x) => x,
            Err(e) => return fail(OP, e),
        };
    let walk_graph = routing_pbf(a.pbf).and_then(|pbf| {
        let need = routing::area_for((from.lng, from.lat), (to.lng, to.lat)).ok()?;
        Graph::open_covering(Path::new(&pbf), Some(need), Profile::Foot)
            .ok()
            .map(|(g, _)| g)
    });
    let street = |p: (f64, f64), q: (f64, f64)| {
        walk_graph
            .as_ref()
            .and_then(|g| g.route(p, q).ok())
            .map(|r| (r.coords, r.meters))
    };
    let walker: Option<transit::Walker<'_>> =
        walk_graph.as_ref().map(|_| &street as transit::Walker<'_>);
    let trip = match net.plan_with((from.lng, from.lat), (to.lng, to.lat), depart_s, walker) {
        Ok(t) => t,
        Err(e) => return fail(OP, e),
    };
    let out_id = a
        .layer_id
        .filter(|l| !l.trim().is_empty())
        .unwrap_or("route")
        .to_string();
    let conn = match store::open_at(a.db) {
        Ok(c) => c,
        Err(e) => return fail(OP, e),
    };
    let feats = transit::trip_features(&trip, &from, &to);
    let name = format!("{} min by transit to {}", trip.minutes(), to.label);
    if let Err(e) = crate::overlay_ops::save(&conn, &out_id, name, "route:transit", feats) {
        return fail(OP, e);
    }
    let legs: Vec<Value> = trip
        .legs
        .iter()
        .map(|l| match l {
            transit::Leg::Walk { from, to, meters, depart_s, arrive_s, .. } => json!({
                "mode": "walk", "from": from, "to": to, "meters": meters.round(),
                "depart": transit::hhmm(*depart_s), "arrive": transit::hhmm(*arrive_s)}),
            transit::Leg::Ride { line, color, headsign, board, alight, stops, depart_s, arrive_s, .. } => json!({
                "mode": "ride", "line": line, "color": color, "headsign": headsign, "board": board,
                "alight": alight, "stops": stops, "depart": transit::hhmm(*depart_s), "arrive": transit::hhmm(*arrive_s)}),
        })
        .collect();
    json!({
        "summary": trip.describe(),
        "minutes": trip.minutes(),
        "date": date.to_string(),
        "depart": transit::hhmm(trip.depart_s),
        "arrive": transit::hhmm(trip.arrive_s),
        "legs": legs,
        "from": {"label": from.label, "lng": from.lng, "lat": from.lat},
        "to": {"label": to.label, "lng": to.lng, "lat": to.lat},
        "layer_id": out_id,
        "timetable": {"stops": net.stop_count(), "time_zone": tz, "seconds": (load_s * 10.0).round() / 10.0},
        "walks": if walk_graph.is_some() { "streets" } else { "straight lines (no extract: pass pbf or set GISCRAFT_ROUTING_PBF)" },
    })
}
