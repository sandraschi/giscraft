//! How far, and what leaves next: the `route.reach` and
//! `transit.departures` tools and their CLI twins.
use crate::route_ops::{routing_pbf, transit_gtfs};
use giscraft_core::navigate::{self, Resolved};
use giscraft_core::position::{self, Fix};
use giscraft_core::reach;
use giscraft_core::routing::{Graph, Profile};
use giscraft_core::timetable::Timetable;
use giscraft_core::transit::{self, TransitNet};
use giscraft_core::{feeds, live};
use giscraft_store as store;
use serde_json::{json, Value};
use std::path::Path;

/// Arguments of `route.reach`.
pub struct ReachArgs<'a> {
    pub db: Option<&'a str>,
    /// "here", a place name or "lat, lng".
    pub from: &'a str,
    pub here: Option<&'a str>,
    /// "20" or "10, 20, 30".
    pub minutes: &'a str,
    /// walk, bike, car or transit.
    pub mode: &'a str,
    pub pbf: Option<&'a str>,
    pub when: When<'a>,
    pub layer_id: Option<&'a str>,
}

/// Which timetable, and when.
#[derive(Clone, Copy)]
pub struct When<'a> {
    pub gtfs: Option<&'a str>,
    /// "HH:MM"; default now in the feed's time zone.
    pub depart: Option<&'a str>,
    /// "YYYY-MM-DD"; default today in the feed's time zone.
    pub date: Option<&'a str>,
}

fn given(v: Option<&str>) -> Option<&str> {
    v.map(str::trim).filter(|v| !v.is_empty())
}

fn place(text: &str, here: Option<&str>) -> Result<Resolved, String> {
    let fix = match given(here) {
        None => None,
        Some(h) => {
            let (lng, lat) = position::parse_lat_lng(h)
                .ok_or_else(|| format!("invalid input: here must be 'lat, lng', got '{h}'"))?;
            Fix::manual(lng, lat, "manual").ok()
        }
    };
    crate::rt()
        .block_on(navigate::resolve(text, fix.as_ref()))
        .map_err(|e| e.to_string())
}

/// The timetable for the asked day, and the time to leave.
fn timetable(w: When<'_>) -> Result<(TransitNet, u32), String> {
    let gtfs = transit_gtfs(w.gtfs).ok_or(
        "invalid input: no timetable; pass gtfs (a GTFS zip, e.g. Toei-Train-GTFS.zip) or set GISCRAFT_TRANSIT_GTFS",
    )?;
    let (table, _) = Timetable::open(&transit::split_feeds(&gtfs)).map_err(|e| e.to_string())?;
    let (today, now_s) = transit::now_in(table.timezone()).map_err(|e| e.to_string())?;
    let date = match given(w.date) {
        None => today,
        Some(d) => transit::parse_date(d)
            .ok_or_else(|| format!("invalid input: date must be YYYY-MM-DD, got '{d}'"))?,
    };
    let depart_s = match given(w.depart) {
        None => now_s,
        Some(t) => transit::parse_hhmm(t)
            .ok_or_else(|| format!("invalid input: depart must be HH:MM, got '{t}'"))?,
    };
    let net = table.net(date).map_err(|e| e.to_string())?;
    Ok((net, depart_s))
}

fn reach(a: &ReachArgs<'_>) -> Result<Value, String> {
    let s = |e: giscraft_core::error::GisError| e.to_string();
    let minutes = reach::parse_minutes(a.minutes).map_err(s)?;
    let transit = matches!(
        a.mode.trim().to_ascii_lowercase().as_str(),
        "transit" | "train" | "bus"
    );
    let profile = if transit {
        Profile::Foot
    } else {
        Profile::parse(a.mode).map_err(s)?
    };
    let pbf = routing_pbf(a.pbf);
    if pbf.is_none() && !transit {
        return Err("invalid input: no extract to route on; pass pbf (a Geofabrik .osm.pbf) or set GISCRAFT_ROUTING_PBF".to_string());
    }
    let from = place(a.from, a.here)?;
    let at = (from.lng, from.lat);
    let (r, note) = if transit {
        let (net, depart_s) = timetable(a.when)?;
        let (stops, need) = reach::transit_stops(&net, at, depart_s, &minutes).map_err(s)?;
        let streets = pbf.as_deref().zip(need).and_then(|(p, need)| {
            Graph::open_covering(Path::new(p), Some(need), Profile::Foot)
                .ok()
                .map(|(g, _)| g)
        });
        let r = reach::by_transit(at, &stops, &minutes, streets.as_ref()).map_err(s)?;
        (
            r,
            json!({"leave": transit::hhmm(depart_s), "date": net.date().to_string(),
                "stops_reached": stops.len(),
                "walks": if streets.is_some() { "streets" } else { "circles around the stops" }}),
        )
    } else {
        let need = reach::area_needed(at, &minutes, profile).map_err(s)?;
        let (g, cached) =
            Graph::open_covering(Path::new(&pbf.unwrap_or_default()), Some(need), profile)
                .map_err(s)?;
        (
            reach::by_street(&g, at, &minutes).map_err(s)?,
            json!({"map_area_cached": cached}),
        )
    };
    let id = given(a.layer_id).unwrap_or(reach::LAYER);
    let conn = store::open_at(a.db).map_err(|e| e.to_string())?;
    let name = format!("Reach from {}, {}", from.label, reach::describe(&r));
    crate::overlay_ops::save(
        &conn,
        id,
        name,
        &format!("route:reach:{}", r.mode),
        reach::features(&r, &from),
    )?;
    store::set_classify(&conn, id, &reach::classification().to_json())
        .map_err(|e| e.to_string())?;
    let areas: Vec<Value> = r
        .bands
        .iter()
        .rev()
        .map(|b| json!({"minutes": b.minutes, "km2": (b.km2 * 100.0).round() / 100.0, "parts": b.polygons.len()}))
        .collect();
    Ok(json!({
        "summary": reach::describe(&r),
        "mode": r.mode,
        "from": {"label": from.label, "lng": from.lng, "lat": from.lat},
        "areas": areas,
        "cut_off": r.clipped,
        "layer_id": id,
        "details": note,
    }))
}

pub fn route_reach(a: &ReachArgs<'_>) -> Value {
    reach(a).unwrap_or_else(|e| json!({"error": e, "op": "route.reach"}))
}

/// Arguments of `transit.departures`.
pub struct BoardArgs<'a> {
    pub near: &'a str,
    pub here: Option<&'a str>,
    pub when: When<'a>,
    pub radius_m: f64,
    pub limit: usize,
    /// Live times where they exist (Vienna), when asked for now.
    pub live: bool,
}

fn board(a: &BoardArgs<'_>) -> Result<Value, String> {
    if !(10.0..=5_000.0).contains(&a.radius_m) {
        return Err("invalid input: radius_m must be 10 to 5000".to_string());
    }
    let near = place(a.near, a.here)?;
    let (net, from_s) = timetable(a.when)?;
    // Live times exist for now only.
    let now = given(a.when.depart).is_none() && given(a.when.date).is_none();
    let b = live::departures(
        &net,
        (near.lng, near.lat),
        a.radius_m,
        from_s,
        a.limit.clamp(1, 200),
        now && a.live,
    );
    let rows: Vec<Value> = b
        .rows
        .iter()
        .map(|d| {
            let wait_s = d.depart_s.saturating_sub(from_s);
            json!({"time": transit::hhmm(d.depart_s), "in_min": wait_s / 60, "line": d.line,
                "color": d.color, "toward": d.toward, "stop": d.stop, "meters": d.meters.round(),
                "walk_min": d.walk_s.div_ceil(60), "reachable": d.walk_s <= wait_s,
                "delay_s": d.delay_s})
        })
        .collect();
    Ok(json!({
        "near": {"label": near.label, "lng": near.lng, "lat": near.lat},
        "date": net.date().to_string(),
        "from": transit::hhmm(from_s),
        "time_zone": net.timezone(),
        "departures": rows,
        "live": b.live.then_some(live::CREDIT),
        "live_error": b.trouble,
        "warning": net.day_note().map(|n| n.to_string()),
    }))
}

pub fn transit_departures(a: &BoardArgs<'_>) -> Value {
    board(a).unwrap_or_else(|e| json!({"error": e, "op": "transit.departures"}))
}

fn timetables(id: Option<&str>) -> Result<Value, String> {
    let (list, fleet) = feeds::sources();
    let Some(id) = given(id) else {
        return Ok(json!({
            "sources": list,
            "gtfs_mcp": fleet,
            "folder": feeds::folder().display().to_string(),
        }));
    };
    let s = list
        .iter()
        .find(|s| s.id.eq_ignore_ascii_case(id))
        .ok_or_else(|| format!("not found: no timetable source '{id}'"))?;
    let path = feeds::download(s, |_, _| {}).map_err(|e| e.to_string())?;
    let (table, _) = Timetable::open(std::slice::from_ref(&path)).map_err(|e| e.to_string())?;
    let days = table.coverage();
    Ok(json!({
        "id": s.id,
        "city": s.city,
        "gtfs": path.display().to_string(),
        "first_day": days.map(|d| d.0.to_string()),
        "last_day": days.map(|d| d.1.to_string()),
        "time_zone": table.timezone(),
    }))
}

/// `transit.timetables`: the sources, or download one and prepare it.
pub fn transit_timetables(id: Option<&str>) -> Value {
    timetables(id).unwrap_or_else(|e| json!({"error": e, "op": "transit.timetables"}))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEVER: When<'static> = When {
        gtfs: Some("no-such-feed.zip"),
        depart: None,
        date: None,
    };

    #[test]
    fn bad_input_is_an_error_not_a_guess() {
        let ask = |minutes: &str, mode: &str, pbf: Option<&str>| {
            route_reach(&ReachArgs {
                db: None,
                from: "48.2, 16.37",
                here: None,
                minutes,
                mode,
                pbf,
                when: NEVER,
                layer_id: None,
            })
        };
        for (m, mode, pbf) in [
            ("soon", "walk", Some("x.osm.pbf")),
            ("20", "rocket", Some("x.osm.pbf")),
            ("20", "walk", Some("no-such.osm.pbf")),
            ("20", "transit", None),
        ] {
            let v = ask(m, mode, pbf);
            assert_eq!(v["op"], "route.reach", "{v}");
            assert!(v["error"].is_string());
        }
        let v = transit_departures(&BoardArgs {
            near: "48.2, 16.37",
            here: None,
            when: NEVER,
            radius_m: 1.0,
            limit: 5,
            live: false,
        });
        assert!(v["error"].as_str().is_some_and(|e| e.contains("radius_m")));
    }
}
