//! "Show me the way to Ueno Zoo": resolve the start and the destination
//! (my position, "lat, lng", or a place name), then route.
use crate::error::GisError;
use crate::position::{self, Fix};
use crate::routing::{Route, WalkGraph};

/// What the user typed for a start or a destination.
#[derive(Debug, Clone, PartialEq)]
pub enum Place {
    /// "here", "my position", empty.
    Here,
    /// lng, lat.
    Point(f64, f64),
    Query(String),
}

/// Words that mean the current position.
pub fn is_here(text: &str) -> bool {
    matches!(
        text.trim().to_lowercase().as_str(),
        "" | "here"
            | "me"
            | "my position"
            | "my location"
            | "current position"
            | "current location"
            | "hier"
            | "mein standort"
            | "ich"
            | "genzaichi"
            | "\u{73fe}\u{5728}\u{5730}"
            | "\u{3053}\u{3053}"
    )
}

pub fn parse_place(text: &str) -> Place {
    if is_here(text) {
        Place::Here
    } else if let Some((lng, lat)) = position::parse_lat_lng(text) {
        Place::Point(lng, lat)
    } else {
        Place::Query(text.trim().to_string())
    }
}

/// A resolved place: lng, lat and how it was found.
#[derive(Debug, Clone, PartialEq)]
pub struct Resolved {
    pub lng: f64,
    pub lat: f64,
    pub label: String,
}

/// Resolve `text`. `here` is the known position (used for "here" and to
/// rank place names nearby); without it "here" asks the device.
pub async fn resolve(text: &str, here: Option<&Fix>) -> Result<Resolved, GisError> {
    match parse_place(text) {
        Place::Here => {
            let fix = match here {
                Some(f) => f.clone(),
                None => position::device_fix(15)?,
            };
            Ok(Resolved {
                lng: fix.lng,
                lat: fix.lat,
                label: format!("my position ({})", fix.source),
            })
        }
        Place::Point(lng, lat) => Ok(Resolved {
            lng,
            lat,
            label: format!("{lat:.5}, {lng:.5}"),
        }),
        Place::Query(q) => {
            let near = here.map(|f| (f.lng, f.lat));
            let hits = crate::geocode::photon_search_near(&q, 1, near).await?;
            let Some(h) = hits.into_iter().next() else {
                return Err(GisError::InvalidInput(format!("no place found for '{q}'")));
            };
            Ok(Resolved {
                lng: h.lng,
                lat: h.lat,
                label: h.name,
            })
        }
    }
}

/// The route as features: the line plus start and end points, with the
/// summary in the props.
pub fn route_features(r: &Route, from: &Resolved, to: &Resolved) -> Vec<crate::import::RawFeature> {
    let summary = crate::routing::describe(r);
    let props = serde_json::json!({
        "from": from.label,
        "to": to.label,
        "meters": r.meters.round(),
        "minutes": (r.seconds / 60.0).round(),
        "summary": summary,
    })
    .to_string();
    let line: Vec<serde_json::Value> = r
        .coords
        .iter()
        .map(|(x, y)| serde_json::json!([x, y]))
        .collect();
    let mid = r
        .coords
        .get(r.coords.len() / 2)
        .copied()
        .unwrap_or((from.lng, from.lat));
    let point = |name: &str, p: &Resolved| crate::import::RawFeature {
        name: name.to_string(),
        kind: "node".to_string(),
        lng: p.lng,
        lat: p.lat,
        geom_json: None,
        props: Some(serde_json::json!({"place": p.label}).to_string()),
    };
    vec![
        crate::import::RawFeature {
            name: format!("to {}: {summary}", to.label),
            kind: "way".to_string(),
            lng: mid.0,
            lat: mid.1,
            geom_json: Some(
                serde_json::json!({"type": "LineString", "coordinates": line}).to_string(),
            ),
            props: Some(props),
        },
        point("start", from),
        point("destination", to),
    ]
}

/// Resolve both ends (the destination ranked near the start).
pub async fn resolve_trip(
    from: &str,
    to: &str,
    here: Option<&Fix>,
) -> Result<(Resolved, Resolved), GisError> {
    let a = resolve(from, here).await?;
    let anchor = match here {
        Some(f) => Some(f.clone()),
        None => Fix::manual(a.lng, a.lat, "start").ok(),
    };
    let b = resolve(to, anchor.as_ref()).await?;
    Ok((a, b))
}

/// Resolve both ends and route on `graph`.
pub async fn walk(
    graph: &WalkGraph,
    from: &str,
    to: &str,
    here: Option<&Fix>,
) -> Result<(Route, Resolved, Resolved), GisError> {
    let a = resolve(from, here).await?;
    // Rank the destination near the start when no fix is known.
    let anchor = match here {
        Some(f) => Some(f.clone()),
        None => Fix::manual(a.lng, a.lat, "start").ok(),
    };
    let b = resolve(to, anchor.as_ref()).await?;
    let r = graph.route((a.lng, a.lat), (b.lng, b.lat))?;
    Ok((r, a, b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_parse() {
        assert_eq!(parse_place(" here "), Place::Here);
        assert_eq!(parse_place(""), Place::Here);
        assert_eq!(parse_place("Mein Standort"), Place::Here);
        assert_eq!(
            parse_place("35.7148, 139.7713"),
            Place::Point(139.7713, 35.7148)
        );
        assert_eq!(parse_place("Ueno Zoo"), Place::Query("Ueno Zoo".into()));
    }

    #[tokio::test]
    async fn here_uses_the_known_fix_and_points_need_no_network() -> Result<(), GisError> {
        let fix = Fix::manual(139.7745, 35.7138, "manual")?;
        let h = resolve("here", Some(&fix)).await?;
        assert_eq!((h.lng, h.lat), (139.7745, 35.7138));
        assert!(h.label.contains("manual"));
        let p = resolve("35.7148, 139.7713", None).await?;
        assert_eq!((p.lng, p.lat), (139.7713, 35.7148));
        Ok(())
    }
}
