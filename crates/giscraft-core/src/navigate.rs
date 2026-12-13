//! "Show me the way to Ueno Zoo": resolve the start and the destination
//! (my position, "lat, lng", or a place name), then route.
use crate::error::GisError;
use crate::position::{self, Fix};
use crate::routing::{Graph, Route};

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
            let h = crate::geocode::photon_best(&q, near).await?;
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

/// Where a position is along a route line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Progress {
    /// Metres of the route already behind.
    pub done_m: f64,
    /// Metres still to go.
    pub left_m: f64,
    /// Distance from the position to the route line.
    pub off_m: f64,
}

/// Project `p` onto the route `line` (lng/lat) and measure what is left.
pub fn progress(line: &[(f64, f64)], p: (f64, f64)) -> Option<Progress> {
    if line.len() < 2 {
        return None;
    }
    let hav = crate::routing::hav;
    let kx = p.1.to_radians().cos().max(0.05);
    let total: f64 = line.windows(2).map(|w| hav(w[0], w[1])).sum();
    let mut best: Option<(f64, f64)> = None; // (off_m, done_m)
    let mut before = 0.0;
    for w in line.windows(2) {
        let (a, b) = (w[0], w[1]);
        let (ax, ay, bx, by) = (a.0 * kx, a.1, b.0 * kx, b.1);
        let (dx, dy) = (bx - ax, by - ay);
        let len2 = dx * dx + dy * dy;
        let t = if len2 > 0.0 {
            (((p.0 * kx - ax) * dx + (p.1 - ay) * dy) / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let q = (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1));
        let off = hav(p, q);
        if best.is_none_or(|(o, _)| off < o) {
            best = Some((off, before + hav(a, q)));
        }
        before += hav(a, b);
    }
    best.map(|(off_m, done_m)| Progress {
        done_m,
        left_m: (total - done_m).max(0.0),
        off_m,
    })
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
    graph: &Graph,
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

/// Local clock time ("14:35") `minutes` from now.
pub fn arrival_clock(minutes: f64) -> Option<String> {
    let secs = (minutes.max(0.0) * 60.0).round() as i64;
    let at = jiff::Zoned::now()
        .checked_add(jiff::SignedDuration::from_secs(secs))
        .ok()?;
    Some(format!("{:02}:{:02}", at.hour(), at.minute()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_along_a_route() {
        // An L: 0.001 deg east (about 74 m at 48 N), then 0.001 deg north (111 m).
        let line = [(16.0, 48.0), (16.001, 48.0), (16.001, 48.001)];
        let start = progress(&line, (16.0, 48.0));
        assert!(start.is_some_and(|p| p.done_m < 0.5 && (p.left_m - 185.6).abs() < 1.0));
        let corner = progress(&line, (16.001, 48.0));
        assert!(corner.is_some_and(|p| (p.done_m - 74.4).abs() < 1.0 && p.off_m < 0.5));
        // 20 m north of the first leg's middle: off route by 20 m.
        let off = progress(&line, (16.0005, 48.00018));
        assert!(off.is_some_and(|p| (p.off_m - 20.0).abs() < 1.0), "{off:?}");
        assert!(progress(&line[..1], (16.0, 48.0)).is_none());
    }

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
