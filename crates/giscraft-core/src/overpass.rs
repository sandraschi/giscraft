//! Overpass: fenced tag-query builder + keyless live execute.
//! No raw QL passthrough in v1 (injection surface, deliberately deferred).
//! Live path never panics: every network/parse failure is a `GisError`.
use crate::error::GisError;
use crate::geo::Bbox;
use serde::{Deserialize, Serialize};

/// One lightweight hit distilled from an Overpass element.
/// `geom` carries full geometry when the element has it: nodes are Points,
/// open ways LineStrings, closed ways (>=4 pts, first==last) Polygons.
/// `lng`/`lat` is always a valid centroid for lists and labels.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OverpassHit {
    /// Attributes as a JSON object (properties, CSV columns, OSM tags).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub props: Option<String>,
    pub kind: String,
    pub name: String,
    pub lng: f64,
    pub lat: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geom: Option<serde_json::Value>,
}

/// Fence for OSM tag keys/values: no quotes, semicolons, or control chars
/// (we generate the quoting; user input must not break out of it).
fn require_tag_part(label: &str, raw: &str) -> Result<String, GisError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(GisError::InvalidInput(format!("{label} must not be empty")));
    }
    if trimmed.chars().count() > 64 {
        return Err(GisError::InvalidInput(format!("{label} exceeds 64 chars")));
    }
    let bad = trimmed
        .chars()
        .any(|c| c == '"' || c == ';' || c == '\'' || c.is_control());
    if bad {
        return Err(GisError::InvalidInput(format!(
            "{label} must not contain quotes, semicolons, or control chars"
        )));
    }
    Ok(trimmed.to_string())
}

/// Build a tag query: nodes + ways + relations with full geometry,
/// capped at 100. `out geom` returns per-way node coordinates; nodes keep
/// their lat/lon. Pure, offline, deterministic.
pub fn build_tag_query(key: &str, value: &str, bbox: Option<Bbox>) -> Result<String, GisError> {
    let key = require_tag_part("key", key)?;
    let value = require_tag_part("value", value)?;
    let area = match bbox {
        Some(b) => format!("({},{},{},{})", b.min_lat, b.min_lng, b.max_lat, b.max_lng),
        None => String::new(),
    };
    Ok(format!(
        "[out:json][timeout:25];(node[\"{key}\"=\"{value}\"]{area};way[\"{key}\"=\"{value}\"]{area};relation[\"{key}\"=\"{value}\"]{area};);out geom 100;"
    ))
}

/// Distill one Overpass element into a hit. Pure, offline, testable.
/// Ways with a `geometry` array become LineString/Polygon; nodes and
/// center-fallback elements become Points.
pub fn element_to_hit(el: &serde_json::Value) -> Option<OverpassHit> {
    // All OSM tags are kept as attributes (cuisine, opening_hours, wheelchair...).
    let props = el
        .get("tags")
        .filter(|t| t.as_object().is_some_and(|o| !o.is_empty()))
        .map(|t| t.to_string());
    let kind = el
        .get("type")
        .and_then(|t| t.as_str())
        .unwrap_or("node")
        .to_string();
    let name = el
        .get("tags")
        .and_then(|t| t.get("name"))
        .and_then(|n| n.as_str())
        .unwrap_or("(unnamed)")
        .to_string();
    // Full geometry first: array of {lat, lon}.
    if let Some(geom) = el.get("geometry").and_then(|g| g.as_array()) {
        let mut coords: Vec<(f64, f64)> = Vec::new();
        for pt in geom {
            match (
                pt.get("lon").and_then(|n| n.as_f64()),
                pt.get("lat").and_then(|n| n.as_f64()),
            ) {
                (Some(lng), Some(lat))
                    if (-180.0..=180.0).contains(&lng) && (-90.0..=90.0).contains(&lat) =>
                {
                    coords.push((lng, lat))
                }
                _ => continue,
            }
        }
        if coords.len() >= 2 {
            let closed = coords.len() >= 4 && coords.first() == coords.last();
            let (flat, ty): (Vec<serde_json::Value>, &str) = if closed {
                let ring: Vec<serde_json::Value> = coords
                    .iter()
                    .map(|(lng, lat)| serde_json::json!([lng, lat]))
                    .collect();
                (vec![serde_json::Value::Array(ring)], "Polygon")
            } else {
                let line: Vec<serde_json::Value> = coords
                    .iter()
                    .map(|(lng, lat)| serde_json::json!([lng, lat]))
                    .collect();
                (line, "LineString")
            };
            let (clng, clat) = centroid(&coords);
            let geom = if ty == "Polygon" {
                serde_json::json!({"type": "Polygon", "coordinates": flat})
            } else {
                serde_json::json!({"type": "LineString", "coordinates": flat})
            };
            return Some(OverpassHit {
                kind,
                name,
                lng: clng,
                lat: clat,
                geom: Some(geom),
                props: props.clone(),
            });
        }
        // Degenerate geometry (< 2 valid pts): fall through to center.
    }
    // Nodes carry lat/lon; relations without geometry carry center.
    let (lat, lng) = match (
        el.get("lat").and_then(|n| n.as_f64()),
        el.get("lon").and_then(|n| n.as_f64()),
    ) {
        (Some(lat), Some(lng)) => (lat, lng),
        _ => match (
            el.get("center")
                .and_then(|c| c.get("lat"))
                .and_then(|n| n.as_f64()),
            el.get("center")
                .and_then(|c| c.get("lon"))
                .and_then(|n| n.as_f64()),
        ) {
            (Some(lat), Some(lng)) => (lat, lng),
            _ => return None,
        },
    };
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lng) {
        return None;
    }
    Some(OverpassHit {
        kind,
        name,
        lng,
        lat,
        geom: None,
        props,
    })
}

/// Arithmetic centroid. Callers guarantee non-empty.
fn centroid(coords: &[(f64, f64)]) -> (f64, f64) {
    let n = coords.len() as f64;
    let (sx, sy) = coords
        .iter()
        .fold((0.0, 0.0), |(x, y), (lng, lat)| (x + lng, y + lat));
    (sx / n, sy / n)
}

/// Public Overpass instances, tried in this order when no URL is pinned.
/// Measured from Goliath on 2026-12-03 with the same bakery search:
/// openstreetmap.fr answered in about 1 s; overpass-api.de (the upstream default)
/// queued it for 47 s and answers small probes with "at capacity" (502);
/// private.coffee had a broken worker ("No such file ... osm3s_osm_base").
/// Order by what answers, and revisit when overpass-api.de recovers.
pub const MIRRORS: [(&str, &str); 3] = [
    (
        "openstreetmap.fr",
        "https://overpass.openstreetmap.fr/api/interpreter",
    ),
    (
        "private.coffee",
        "https://overpass.private.coffee/api/interpreter",
    ),
    ("overpass-api.de", "https://overpass-api.de/api/interpreter"),
];

/// Identifying User-Agent. overpass-api.de rejects stock agents (406) and asks
/// scripts to name themselves; the URL says who to contact.
pub const USER_AGENT: &str = concat!(
    "giscraft/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/sandraschi/giscraft)"
);

fn pinned_url() -> Option<String> {
    std::env::var("GISCRAFT_OVERPASS_URL")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// The interpreter URL tried first: `GISCRAFT_OVERPASS_URL` when set, else the
/// first mirror. Shown in Settings; the query itself uses [`candidate_urls`].
pub fn overpass_url() -> String {
    pinned_url().unwrap_or_else(|| MIRRORS[0].1.to_string())
}

/// What the instance of `deploy/overpass/compose.yaml` holds: the Geofabrik Austria extract, as
/// Austria's bounding box (south, west, north, east). Coarse: the box also
/// covers bits of the neighbours, which the extract does not hold.
pub const LOCAL_DEFAULT_COVERAGE: (f64, f64, f64, f64) = (46.37, 9.53, 49.02, 17.16);

/// A local Overpass instance and the area its database covers.
#[derive(Debug, Clone, PartialEq)]
pub struct LocalOverpass {
    pub url: String,
    /// (south, west, north, east)
    pub coverage: (f64, f64, f64, f64),
}

/// The user's own instance, only when `GISCRAFT_OVERPASS_LOCAL` gives its URL;
/// coverage from `GISCRAFT_OVERPASS_LOCAL_BBOX` ("south,west,north,east"),
/// default Austria. When nothing listens there the connection is refused at
/// once and the query moves on to the mirrors.
pub fn local_overpass() -> Option<LocalOverpass> {
    local_from(|v| std::env::var(v).ok())
}

fn local_from(var: impl Fn(&str) -> Option<String>) -> Option<LocalOverpass> {
    let url = var("GISCRAFT_OVERPASS_LOCAL")
        .map(|v| v.trim().to_string())
        .filter(|v| v.starts_with("http://") || v.starts_with("https://"))?;
    let coverage = var("GISCRAFT_OVERPASS_LOCAL_BBOX")
        .and_then(|s| parse_bbox4(&s))
        .unwrap_or(LOCAL_DEFAULT_COVERAGE);
    Some(LocalOverpass { url, coverage })
}

/// "south,west,north,east" as four finite numbers with south <= north and
/// west <= east.
pub fn parse_bbox4(s: &str) -> Option<(f64, f64, f64, f64)> {
    let v: Vec<f64> = s
        .split(',')
        .map(|p| p.trim().parse::<f64>())
        .collect::<Result<_, _>>()
        .ok()?;
    if v.len() != 4 || v.iter().any(|x| !x.is_finite()) || v[0] > v[2] || v[1] > v[3] {
        return None;
    }
    Some((v[0], v[1], v[2], v[3]))
}

/// Every bbox filter in a QL string: `(s,w,n,e)` and `[bbox:s,w,n,e]`.
pub fn ql_bboxes(ql: &str) -> Vec<(f64, f64, f64, f64)> {
    let mut out = Vec::new();
    for (open, close) in [('(', ')'), ('[', ']')] {
        let mut rest = ql;
        while let Some(i) = rest.find(open) {
            rest = &rest[i + 1..];
            if let Some(j) = rest.find(close) {
                let inner = rest[..j].strip_prefix("bbox:").unwrap_or(&rest[..j]);
                if let Some(b) = parse_bbox4(inner) {
                    out.push(b);
                }
            }
        }
    }
    out
}

/// True when the query names at least one bbox and every one lies inside
/// `coverage`. A query without a bbox could be about anywhere: not covered.
pub fn covered(ql: &str, coverage: (f64, f64, f64, f64)) -> bool {
    let (cs, cw, cn, ce) = coverage;
    let boxes = ql_bboxes(ql);
    !boxes.is_empty()
        && boxes
            .iter()
            .all(|&(s, w, n, e)| s >= cs && w >= cw && n <= cn && e <= ce)
}

/// Every server giscraft may ask, in order (for probes): a pinned URL alone,
/// else the local instance, then the public mirrors.
pub fn candidate_urls() -> Vec<String> {
    if let Some(u) = pinned_url() {
        return vec![u];
    }
    let mut v: Vec<String> = local_overpass().map(|l| l.url).into_iter().collect();
    v.extend(MIRRORS.iter().map(|(_, u)| u.to_string()));
    v
}

/// The servers for one query. A pinned URL is used alone (with retries): the
/// user chose it, so no silent switch to a public mirror. Otherwise the local
/// instance comes first when it covers every bbox in the query, then the
/// mirrors.
pub fn candidates_for(ql: &str) -> Vec<String> {
    if let Some(u) = pinned_url() {
        return vec![u];
    }
    let mut v = Vec::new();
    if let Some(l) = local_overpass() {
        if covered(ql, l.coverage) {
            v.push(l.url);
        }
    }
    v.extend(MIRRORS.iter().map(|(_, u)| u.to_string()));
    v
}

/// An error with its causes ("error sending request" alone hides the reason).
pub fn error_chain(e: &dyn std::error::Error) -> String {
    let mut out = e.to_string();
    let mut src = e.source();
    while let Some(s) = src {
        out.push_str(": ");
        out.push_str(&s.to_string());
        src = s.source();
    }
    out
}

/// The message inside an Overpass HTML error page ("<strong>Error</strong>: ..."),
/// or a short note when the body is something else entirely.
pub fn explain_non_json(body: &str) -> String {
    if let Some(i) = body.find("Error</strong>:") {
        let rest = &body[i + "Error</strong>:".len()..];
        let msg = rest.split("</p>").next().unwrap_or(rest).trim();
        let msg: String = msg.chars().take(160).collect();
        return format!("answered with an Overpass error: {msg}");
    }
    "answered, but not with Overpass JSON".to_string()
}

/// What one attempt against one server produced.
enum Attempt {
    Hits(Vec<OverpassHit>),
    /// Busy, rate-limited or unreachable: worth another server or a retry.
    Busy(String),
    /// Our request or their answer is broken: stop here.
    Fatal(GisError),
}

async fn attempt(client: &reqwest::Client, url: &str, ql: &str) -> Attempt {
    // The standard `data=` form field: some mirrors answer a raw-body POST with an
    // HTML page and status 200 (private.coffee does).
    let resp = match client.post(url).form(&[("data", ql)]).send().await {
        Ok(r) => r,
        Err(e) if is_retryable_error(&e) => {
            return Attempt::Busy(format!("unreachable: {}", error_chain(&e)))
        }
        Err(e) => {
            return Attempt::Fatal(GisError::Offline(format!(
                "overpass {url}: {}",
                error_chain(&e)
            )))
        }
    };
    let status = resp.status();
    if !status.is_success() {
        let code = status.as_u16();
        let why = if code == 502 || code == 503 || code == 504 {
            "at capacity"
        } else if code == 429 {
            "rate limited"
        } else {
            "refused the query"
        };
        if is_retryable_status(code) {
            return Attempt::Busy(format!("status {code} ({why})"));
        }
        return Attempt::Fatal(GisError::Offline(format!(
            "overpass {url} status {code} ({why})"
        )));
    }
    // A mirror that answers with something other than Overpass JSON is unusable
    // for us, not proof that the query is wrong: try the next one.
    let text = match resp.text().await {
        Ok(t) => t,
        Err(e) => return Attempt::Busy(format!("answer cut off: {}", error_chain(&e))),
    };
    let body: serde_json::Value = match serde_json::from_str(&text) {
        Ok(b) => b,
        Err(_) => return Attempt::Busy(explain_non_json(&text)),
    };
    let Some(elements) = body.get("elements").and_then(|e| e.as_array()) else {
        return Attempt::Busy("answered without an elements array".to_string());
    };
    Attempt::Hits(
        elements
            .iter()
            .take(100)
            .filter_map(element_to_hit)
            .collect(),
    )
}

/// Execute a builder-produced QL against Overpass. Keyless; 60s timeout per
/// attempt. Unpinned: the local instance first when it covers the query's
/// bbox (an empty local answer is checked against a mirror, since the extract
/// can miss a border strip), then each mirror once, moving on at the first busy/unreachable
/// answer (a server "at capacity" says so in 0.2 s, so this is fast). Pinned:
/// that URL up to 3 times with backoff. The error lists what every server said.
/// The classification helpers are unit-tested; live mirrors are checked by hand.
pub async fn execute_ql(ql: &str) -> Result<Vec<OverpassHit>, GisError> {
    if ql.trim().is_empty() {
        return Err(GisError::InvalidInput("ql must not be empty".to_string()));
    }
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(60))
        .user_agent(USER_AGENT)
        .build()
        .map_err(|e| GisError::Offline(format!("http client: {e}")))?;
    let urls = candidates_for(ql);
    let tries_each: u32 = if urls.len() == 1 { 3 } else { 1 };
    let local = local_overpass().map(|l| l.url);
    let mut local_empty = false;
    let mut notes = Vec::new();
    for (i, url) in urls.iter().enumerate() {
        for n in 1..=tries_each {
            match attempt(&client, url, ql).await {
                Attempt::Hits(h)
                    if h.is_empty() && local.as_ref() == Some(url) && i + 1 < urls.len() =>
                {
                    local_empty = true;
                    notes.push(format!("{url}: no hits, asking a mirror"));
                    break;
                }
                Attempt::Hits(h) => return Ok(h),
                Attempt::Fatal(e) => return Err(e),
                Attempt::Busy(why) => {
                    notes.push(format!("{url}: {why}"));
                    if n < tries_each {
                        backoff_sleep(n);
                    }
                }
            }
        }
    }
    if local_empty {
        // The local database answered (empty) and no mirror could check it.
        return Ok(Vec::new());
    }
    Err(GisError::Offline(format!(
        "no Overpass server answered ({})",
        notes.join("; ")
    )))
}
/// Retryable HTTP statuses: overloaded (502/503), rate-limited (429),
/// plus 408 timeouts. 4xx otherwise means our fault: do not retry.
pub fn is_retryable_status(code: u16) -> bool {
    matches!(code, 408 | 429 | 502 | 503 | 504)
}

/// Retryable transport errors: timeouts and connection failures.
/// Anything else (TLS, bad URL, redirect loops) fails fast.
pub fn is_retryable_error(e: &reqwest::Error) -> bool {
    e.is_timeout() || e.is_connect()
}

/// Blocking backoff between attempts (2s, 4s). Sync sleep is fine:
/// the app calls this from worker threads, the web sidecar runs it
/// inside `spawn_blocking`.
fn backoff_sleep(attempt: u32) {
    let secs = 2u64.saturating_pow(attempt.min(4));
    std::thread::sleep(std::time::Duration::from_secs(secs));
}

#[cfg(test)]
mod tests {

    #[test]
    fn osm_tags_become_attributes() {
        let el = serde_json::json!({"type": "node", "lat": 48.21, "lon": 16.36,
            "tags": {"name": "Apotheke", "amenity": "pharmacy", "wheelchair": "yes"}});
        let hit = super::element_to_hit(&el);
        let tags: serde_json::Value = hit
            .and_then(|h| h.props)
            .and_then(|p| serde_json::from_str(&p).ok())
            .unwrap_or_default();
        assert_eq!(tags["wheelchair"], "yes");
        assert_eq!(tags["amenity"], "pharmacy");
    }
    #[test]
    fn local_instance_is_used_only_inside_its_coverage() {
        let vienna = Bbox {
            min_lng: 16.33,
            min_lat: 48.20,
            max_lng: 16.38,
            max_lat: 48.23,
        };
        let tokyo = Bbox {
            min_lng: 139.69,
            min_lat: 35.65,
            max_lng: 139.72,
            max_lat: 35.68,
        };
        let qv = super::build_tag_query("amenity", "pharmacy", Some(vienna));
        let qt = super::build_tag_query("amenity", "pharmacy", Some(tokyo));
        assert!(qv.is_ok() && qt.is_ok(), "builder refused a valid query");
        let (qv, qt) = (qv.unwrap_or_default(), qt.unwrap_or_default());
        assert_eq!(super::ql_bboxes(&qv).len(), 3, "node, way, relation: {qv}");
        assert!(super::covered(&qv, super::LOCAL_DEFAULT_COVERAGE));
        assert!(!super::covered(&qt, super::LOCAL_DEFAULT_COVERAGE));
        assert!(!super::covered(
            "[out:json];node[amenity=cafe];out;",
            super::LOCAL_DEFAULT_COVERAGE
        ));
        let global = "[out:json][bbox:48.1,16.2,48.3,16.5];node[shop];out;";
        assert!(super::covered(global, super::LOCAL_DEFAULT_COVERAGE));
        // One box outside spoils it: the local extract cannot answer that part.
        let mixed = format!("{qv}\n{qt}");
        assert!(!super::covered(&mixed, super::LOCAL_DEFAULT_COVERAGE));
    }

    #[test]
    fn bbox4_parsing_rejects_junk() {
        assert_eq!(super::parse_bbox4(" 1, 2,3 ,4"), Some((1.0, 2.0, 3.0, 4.0)));
        assert_eq!(super::parse_bbox4("3,2,1,4"), None, "south above north");
        assert_eq!(super::parse_bbox4("1,2,3"), None);
        assert_eq!(super::parse_bbox4("1,2,3,x"), None);
        assert_eq!(super::parse_bbox4("1,2,3,inf"), None);
    }

    use super::*;

    #[test]
    fn no_private_server_is_asked_unless_named() {
        assert_eq!(super::local_from(|_| None), None);
        assert_eq!(super::local_from(|_| Some("off".to_string())), None);
        let own = super::local_from(|v| {
            (v == "GISCRAFT_OVERPASS_LOCAL").then(|| "http://127.0.0.1:9/api".to_string())
        });
        assert!(own.is_some_and(|o| o.url.ends_with(":9/api")));
    }

    #[test]
    fn overpass_html_errors_are_quoted() {
        let page = "<p><strong style=\"color:#FF0000\">Error</strong>: runtime error: open64: 2 No such file </p>";
        assert_eq!(
            explain_non_json(page),
            "answered with an Overpass error: runtime error: open64: 2 No such file"
        );
        assert_eq!(
            explain_non_json("<html>hi</html>"),
            "answered, but not with Overpass JSON"
        );
    }

    #[test]
    fn builder_is_deterministic_offline() {
        let q = build_tag_query("amenity", "pharmacy", None);
        assert!(q.is_ok());
        if let Ok(ql) = q {
            assert!(ql.contains("amenity"));
            assert!(ql.contains("pharmacy"));
            assert!(ql.contains("out geom 100"));
        }
    }

    #[test]
    fn open_way_becomes_linestring() {
        let el = serde_json::json!({
            "type": "way", "id": 1,
            "tags": {"name": "Ring"},
            "geometry": [
                {"lat": 48.20, "lon": 16.30},
                {"lat": 48.21, "lon": 16.31},
                {"lat": 48.22, "lon": 16.32},
            ]
        });
        let hit = element_to_hit(&el);
        assert!(hit.is_some());
        if let Some(hit) = hit {
            let g = hit.geom.unwrap_or(serde_json::Value::Null);
            assert_eq!(g.get("type").and_then(|t| t.as_str()), Some("LineString"));
            assert_eq!(
                g.get("coordinates")
                    .and_then(|c| c.as_array())
                    .map(|a| a.len()),
                Some(3)
            );
        }
    }

    #[test]
    fn closed_way_becomes_polygon() {
        let el = serde_json::json!({
            "type": "way", "id": 2,
            "tags": {"leisure": "park"},
            "geometry": [
                {"lat": 48.20, "lon": 16.30},
                {"lat": 48.20, "lon": 16.32},
                {"lat": 48.22, "lon": 16.32},
                {"lat": 48.20, "lon": 16.30},
            ]
        });
        let hit = element_to_hit(&el);
        assert!(hit.is_some());
        if let Some(hit) = hit {
            let g = hit.geom.unwrap_or(serde_json::Value::Null);
            assert_eq!(g.get("type").and_then(|t| t.as_str()), Some("Polygon"));
        }
    }

    #[test]
    fn degenerate_and_hostile_elements_rejected() {
        let one_pt = serde_json::json!({
            "type": "way", "geometry": [{"lat": 48.2, "lon": 16.3}]
        });
        // Single point, no lat/lon or center: nothing to distill.
        assert!(element_to_hit(&one_pt).is_none());
        let bad = serde_json::json!({"type": "node", "lat": 999.0, "lon": 16.3});
        assert!(element_to_hit(&bad).is_none());
    }

    #[test]
    fn builder_fences_injection() {
        assert!(build_tag_query("amenity\";", "x", None).is_err());
        assert!(build_tag_query("", "x", None).is_err());
        assert!(build_tag_query("amenity", "", None).is_err());
    }

    #[test]
    fn retryable_statuses() {
        for code in [408u16, 429, 502, 503, 504] {
            assert!(is_retryable_status(code), "retry {code}");
        }
        for code in [200u16, 400, 401, 403, 404, 422, 500] {
            assert!(!is_retryable_status(code), "no retry {code}");
        }
    }
}
