//! Geocode: offline city table by default (real hits or a clear error), Photon live.
//! Live path never panics: every network/parse failure becomes `GisError`.
use crate::error::GisError;
use serde::{Deserialize, Serialize};

/// One search hit, demo or live.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hit {
    pub name: String,
    pub lng: f64,
    pub lat: f64,
    pub source: String,
}

/// Offline search: the built-in city table only. No network, no env. A place that
/// is not in the table is an error, never a made-up hit.
pub fn offline_search(query: &str, limit: u8) -> Result<Vec<Hit>, GisError> {
    if query.trim().is_empty() {
        return Err(GisError::InvalidInput(
            "query must not be empty".to_string(),
        ));
    }
    if limit == 0 || limit > 50 {
        return Err(GisError::InvalidInput("limit must be 1..50".to_string()));
    }
    match city_lookup(query) {
        Some((name, lat, lng)) => Ok(vec![Hit {
            name: name.to_string(),
            lng,
            lat,
            source: "offline-city-table".to_string(),
        }]),
        None => Err(GisError::Offline(format!(
            "no offline match for '{}' (the offline table has {} cities); use live=true for the Photon geocoder",
            query.trim(),
            CITIES.len()
        ))),
    }
}
/// Photon base URL (keyless). Override with `GISCRAFT_PHOTON_URL`.
pub fn photon_base() -> String {
    std::env::var("GISCRAFT_PHOTON_URL")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "https://photon.komoot.io/api/".to_string())
}

/// Live Photon lookup (photon.komoot.io, keyless). Timeouts + parse fenced.
pub async fn photon_search(query: &str, limit: u8) -> Result<Vec<Hit>, GisError> {
    photon_search_near(query, limit, None).await
}

/// Photon search ranked by closeness to `near` (lng, lat) when given, so
/// "Ueno Zoo" asked in Tokyo finds Tokyo's.
pub async fn photon_search_near(
    query: &str,
    limit: u8,
    near: Option<(f64, f64)>,
) -> Result<Vec<Hit>, GisError> {
    if query.trim().is_empty() {
        return Err(GisError::InvalidInput(
            "query must not be empty".to_string(),
        ));
    }
    if limit == 0 || limit > 50 {
        return Err(GisError::InvalidInput("limit must be 1..50".to_string()));
    }
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(12))
        .user_agent("giscraft-mcp/0.1 (Photon live; OSM attribution)")
        .build()
        .map_err(|e| GisError::Offline(format!("http client: {e}")))?;
    let resp = client
        .get(photon_base())
        .query(&[("q", query.trim()), ("limit", limit.to_string().as_str())])
        .query(&near.map_or_else(Vec::new, |(lng, lat)| {
            vec![("lon", lng.to_string()), ("lat", lat.to_string())]
        }))
        .send()
        .await
        .map_err(|e| GisError::Offline(format!("photon unreachable: {e}")))?;
    if !resp.status().is_success() {
        return Err(GisError::Offline(format!(
            "photon status {}",
            resp.status().as_u16()
        )));
    }
    let body: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| GisError::Protocol(format!("photon json: {e}")))?;
    let features = body
        .get("features")
        .and_then(|f| f.as_array())
        .ok_or_else(|| GisError::Protocol("photon: no features array".to_string()))?;
    let mut hits = Vec::new();
    for feat in features.iter().take(limit as usize) {
        let lng = feat
            .get("geometry")
            .and_then(|g| g.get("coordinates"))
            .and_then(|c| c.get(0))
            .and_then(|n| n.as_f64());
        let lat = feat
            .get("geometry")
            .and_then(|g| g.get("coordinates"))
            .and_then(|c| c.get(1))
            .and_then(|n| n.as_f64());
        let name = feat
            .get("properties")
            .and_then(|p| {
                p.get("name")
                    .and_then(|n| n.as_str())
                    .map(|s| s.to_string())
            })
            .unwrap_or_else(|| query.trim().to_string());
        match (lng, lat) {
            (Some(lng), Some(lat)) => {
                if (-180.0..=180.0).contains(&lng) && (-90.0..=90.0).contains(&lat) {
                    hits.push(Hit {
                        name,
                        lng,
                        lat,
                        source: "photon".to_string(),
                    });
                }
            }
            _ => continue,
        }
    }
    Ok(hits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_search_returns_real_table_hits() {
        let hits = offline_search("tokio", 5).unwrap_or_default();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "Tokyo");
        assert_eq!(hits[0].source, "offline-city-table");
        assert!((hits[0].lat - 35.68).abs() < 0.1);
    }

    #[test]
    fn offline_search_unknown_place_is_an_error_not_a_canned_hit() {
        let out = offline_search("Stephansplatz", 5);
        assert!(matches!(out, Err(GisError::Offline(_))), "got: {out:?}");
        assert!(offline_search("Atlantis", 5).is_err());
    }

    #[test]
    fn hostile_inputs_rejected_without_network() {
        assert!(offline_search("", 5).is_err());
        assert!(offline_search("Wien", 0).is_err());
        assert!(offline_search("Wien", 51).is_err());
    }
}

/// Offline city table for "go to place" in front ends: (names, lat, lng). The first
/// name is the display name, the rest are aliases. Small on purpose: anything not
/// listed goes to the live geocoder, never to a guess.
const CITIES: &[(&[&str], f64, f64)] = &[
    (&["Wien", "vienna"], 48.2082, 16.3738),
    (&["Graz"], 47.0707, 15.4395),
    (&["Salzburg"], 47.8095, 13.0550),
    (&["Innsbruck"], 47.2692, 11.4041),
    (&["Linz"], 48.3069, 14.2858),
    (&["Klagenfurt"], 46.6247, 14.3050),
    (&["Tokyo", "tokio"], 35.6762, 139.6503),
    (&["Kyoto"], 35.0116, 135.7681),
    (&["Osaka"], 34.6937, 135.5023),
    (&["Nara"], 34.6851, 135.8049),
    (&["Berlin"], 52.5200, 13.4050),
    (&["London"], 51.5074, -0.1278),
    (&["Paris"], 48.8566, 2.3522),
    (&["Rome", "roma"], 41.9028, 12.4964),
    (&["New York", "nyc"], 40.7128, -74.0060),
];

/// Look a city up in the offline table. Case-insensitive, exact name or alias.
/// Returns (display name, lat, lng); `None` means "not in the table", not "does not exist".
pub fn city_lookup(name: &str) -> Option<(&'static str, f64, f64)> {
    let q = name.trim().to_lowercase();
    if q.is_empty() {
        return None;
    }
    CITIES
        .iter()
        .find(|(names, _, _)| names.iter().any(|n| n.to_lowercase() == q))
        .map(|(names, lat, lng)| (names[0], *lat, *lng))
}

#[cfg(test)]
mod city_tests {
    use super::city_lookup;

    #[test]
    fn known_cities_and_aliases_resolve() {
        let found = city_lookup("Tokyo");
        assert!(found.is_some(), "tokyo missing from the city table");
        let (n, lat, lng) = found.unwrap_or(("", 0.0, 0.0));
        assert_eq!(n, "Tokyo");
        assert!((lat - 35.68).abs() < 0.1 && (lng - 139.65).abs() < 0.1);
        assert_eq!(city_lookup("  TOKIO ").map(|c| c.0), Some("Tokyo"));
        assert_eq!(city_lookup("vienna").map(|c| c.0), Some("Wien"));
    }

    #[test]
    fn unknown_and_empty_are_none_not_a_guess() {
        assert!(city_lookup("Atlantis").is_none());
        assert!(city_lookup("   ").is_none());
        assert!(city_lookup("48.2, 16.3").is_none());
    }
}

/// A geocoder candidate with what the ranking needs.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub name: String,
    pub lng: f64,
    pub lat: f64,
    /// OSM key and value, e.g. ("railway", "station"), ("tourism", "attraction").
    pub osm_key: String,
    pub osm_value: String,
}

fn norm(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Does the query ask for a station ("Asakusa Station", "õ©èÚçÄÚºà")?
fn station_core(q: &str) -> Option<String> {
    let t = q.trim();
    let lower = t.to_lowercase();
    for suffix in [" station", " stn", " eki", "Úºà"] {
        if lower.ends_with(suffix) {
            return Some(norm(&t[..t.len() - suffix.len()]));
        }
    }
    None
}

fn is_station(c: &Candidate) -> bool {
    matches!(c.osm_key.as_str(), "railway" | "public_transport")
        && matches!(
            c.osm_value.as_str(),
            "station" | "halt" | "stop_position" | "platform" | "subway_entrance"
        )
}

/// Rank candidates for a query: an exact name match first (for a station
/// query, a station whose name is the query without "Station"), then names
/// that start with or contain the query; the geocoder's own order breaks
/// ties. Returns the index of the best candidate.
pub fn best_match(query: &str, cands: &[Candidate]) -> Option<usize> {
    let q = norm(query);
    let core = station_core(query);
    let score = |c: &Candidate| -> i32 {
        let n = norm(&c.name);
        let mut s = if n == q {
            100
        } else if n.starts_with(&q) || (!n.is_empty() && q.starts_with(&n)) {
            50
        } else if n.contains(&q) {
            30
        } else {
            0
        };
        if let Some(core) = &core {
            if is_station(c) {
                s += 40;
                if n == *core || n.starts_with(core.as_str()) {
                    s = s.max(100) + 10;
                }
            }
        }
        // Somebody's flat or an office called after a landmark ranks low.
        if matches!(c.osm_key.as_str(), "building" | "office" | "amenity") && s < 100 {
            s -= 10;
        }
        s
    };
    cands
        .iter()
        .enumerate()
        .max_by(|(ia, a), (ib, b)| score(a).cmp(&score(b)).then(ib.cmp(ia)))
        .map(|(i, _)| i)
}

/// The best Photon match for `query` near `near` (lng, lat): Latin-script
/// queries ask for English names, then `best_match` ranks the first eight.
pub async fn photon_best(query: &str, near: Option<(f64, f64)>) -> Result<Hit, GisError> {
    if query.trim().is_empty() {
        return Err(GisError::InvalidInput(
            "query must not be empty".to_string(),
        ));
    }
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(12))
        .user_agent("giscraft-mcp/0.1 (Photon live; OSM attribution)")
        .build()
        .map_err(|e| GisError::Offline(format!("http client: {e}")))?;
    let mut params: Vec<(&str, String)> =
        vec![("q", query.trim().to_string()), ("limit", "8".to_string())];
    if query.is_ascii() {
        params.push(("lang", "en".to_string()));
    }
    if let Some((lng, lat)) = near {
        params.push(("lon", lng.to_string()));
        params.push(("lat", lat.to_string()));
    }
    let resp = client
        .get(photon_base())
        .query(&params)
        .send()
        .await
        .map_err(|e| GisError::Offline(format!("photon unreachable: {e}")))?;
    if !resp.status().is_success() {
        return Err(GisError::Offline(format!(
            "photon status {}",
            resp.status().as_u16()
        )));
    }
    let body: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| GisError::Protocol(format!("photon json: {e}")))?;
    let cands: Vec<Candidate> = body
        .get("features")
        .and_then(|f| f.as_array())
        .map(|fs| {
            fs.iter()
                .filter_map(|f| {
                    let c = f.get("geometry")?.get("coordinates")?;
                    let p = f.get("properties")?;
                    let s = |k: &str| {
                        p.get(k)
                            .and_then(|v| v.as_str())
                            .unwrap_or_default()
                            .to_string()
                    };
                    Some(Candidate {
                        name: s("name"),
                        lng: c.get(0)?.as_f64()?,
                        lat: c.get(1)?.as_f64()?,
                        osm_key: s("osm_key"),
                        osm_value: s("osm_value"),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let i = best_match(query, &cands)
        .ok_or_else(|| GisError::InvalidInput(format!("no place found for '{}'", query.trim())))?;
    let c = &cands[i];
    Ok(Hit {
        name: c.name.clone(),
        lng: c.lng,
        lat: c.lat,
        source: "photon".to_string(),
    })
}

#[cfg(test)]
mod ranking_tests {
    use super::*;

    fn c(name: &str, key: &str, value: &str) -> Candidate {
        Candidate {
            name: name.into(),
            lng: 0.0,
            lat: 0.0,
            osm_key: key.into(),
            osm_value: value.into(),
        }
    }

    #[test]
    fn exact_landmark_beats_a_block_of_flats_named_after_it() {
        let cands = [
            c("The Tokyo Towers Sea Tower", "building", "apartments"),
            c("The Tokyo Towers Mid Tower", "building", "apartments"),
            c("Tokyo Tower", "tourism", "attraction"),
        ];
        assert_eq!(best_match("Tokyo Tower", &cands), Some(2));
    }

    #[test]
    fn a_station_query_finds_the_station_not_the_police() {
        let cands = [
            c("Asakusa Police Station", "amenity", "police"),
            c("Asakusa", "railway", "station"),
            c("Asakusa", "place", "quarter"),
        ];
        assert_eq!(best_match("Asakusa Station", &cands), Some(1));
        assert_eq!(
            best_match(
                "õ©èÚçÄÚºà",
                &[
                    c("õ©èÚçÄÕïòþë®Õ£Æ", "tourism", "zoo"),
                    c("õ©èÚçÄ", "railway", "station")
                ]
            ),
            Some(1)
        );
    }

    #[test]
    fn otherwise_the_geocoder_order_stands() {
        let cands = [
            c("Ueno Zoo", "tourism", "zoo"),
            c("Ueno Zoo East Gate", "barrier", "gate"),
        ];
        assert_eq!(best_match("Ueno Zoo", &cands), Some(0));
        let none = [c("Alpha", "place", "town"), c("Beta", "place", "town")];
        assert_eq!(best_match("Gamma", &none), Some(0));
        assert_eq!(best_match("x", &[]), None);
    }
}
