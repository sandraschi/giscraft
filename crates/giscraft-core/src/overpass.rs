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

/// URLs a query may use, in order. A pinned URL is used alone (with retries):
/// the user chose it, so no silent switch to a public mirror.
pub fn candidate_urls() -> Vec<String> {
    match pinned_url() {
        Some(u) => vec![u],
        None => MIRRORS.iter().map(|(_, u)| u.to_string()).collect(),
    }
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
/// attempt. Unpinned: each mirror once, moving on at the first busy/unreachable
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
    let urls = candidate_urls();
    let tries_each: u32 = if urls.len() == 1 { 3 } else { 1 };
    let mut notes = Vec::new();
    for url in &urls {
        for n in 1..=tries_each {
            match attempt(&client, url, ql).await {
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
    use super::*;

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
