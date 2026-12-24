//! "How far can I get in 20 minutes": the area reachable from a point on
//! foot, by bike, by car or by public transport.
//!
//! The street router spreads out from the start (`Graph::spread`) and gives
//! an arrival time for points along every street reached. These are rastered
//! into a grid of earliest arrival times, with a strip beside each street
//! counted as reachable, and `contour` (marching squares) draws the border
//! of each time limit. Public transport does the same from every stop
//! reached by then (`TransitNet::arrivals`); without a street extract the
//! walk from a stop is a circle at walking speed over the usual detour.
use crate::error::GisError;
use crate::geo::Bbox;
use crate::navigate::Resolved;
use crate::routing::{hav, Graph, Profile, WALK_KMH};
use crate::transit::{TransitNet, DETOUR};
use contour::ContourBuilder;
use geo::{Area, Simplify};

/// Longest time that can be asked for, minutes.
pub const MAX_MINUTES: u32 = 120;
/// At most this many time limits at once.
pub const MAX_BANDS: usize = 6;
/// Streets within this distance are prepared for a transit reach; beyond it
/// (long fast lines) the walks from stops are circles.
const MAX_STREET_SPAN_M: f64 = 40_000.0;
const M_PER_DEG: f64 = 111_320.0;
/// The layer the app and the tools put reachable areas in.
pub const LAYER: &str = "reach";
/// Near to far: green, lime, amber, orange, red, violet.
const COLORS: [&str; MAX_BANDS] = [
    "#1FA35A", "#8DB600", "#E6A700", "#EB6A1A", "#D4304A", "#8A46C8",
];

/// Colours each area by its time limit (`layers.classify`).
pub fn classification() -> crate::classify::Classification {
    crate::classify::Classification::Own {
        field: "minutes".to_string(),
        color: "color".to_string(),
    }
}

/// Colour of the `i`-th of `n` time limits, shortest first.
fn color_of(i: usize, n: usize) -> &'static str {
    let k = if n < 2 {
        0
    } else {
        (i * (MAX_BANDS - 1) + (n - 1) / 2) / (n - 1)
    };
    COLORS[k.min(MAX_BANDS - 1)]
}
/// Grid cells at most; larger areas get larger cells.
const MAX_CELLS: f64 = 1_500_000.0;

/// A point reached after `secs`, from which its surroundings are reachable
/// at `mps` up to `radius_m` away.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    pub at: (f64, f64),
    pub secs: f64,
    pub mps: f64,
    pub radius_m: f64,
}

/// The area within one time limit.
#[derive(Debug, Clone, PartialEq)]
pub struct Band {
    pub minutes: u32,
    /// Outer ring first, then holes; lng/lat, closed.
    pub polygons: Vec<Vec<Vec<(f64, f64)>>>,
    pub km2: f64,
}

/// Reachable areas, the largest time first (so smaller ones draw on top).
#[derive(Debug, Clone, PartialEq)]
pub struct Reach {
    /// "foot", "bike", "car" or "transit".
    pub mode: String,
    pub bands: Vec<Band>,
    /// The prepared street area ended before the time did.
    pub clipped: bool,
}

/// "10, 20, 30" (or "20") to sorted minutes.
pub fn parse_minutes(text: &str) -> Result<Vec<u32>, GisError> {
    let mut out = Vec::new();
    for part in text
        .split([',', ';', ' '])
        .map(str::trim)
        .filter(|p| !p.is_empty())
    {
        match part.parse::<u32>() {
            Ok(m) if (1..=MAX_MINUTES).contains(&m) => out.push(m),
            _ => {
                return Err(GisError::InvalidInput(format!(
                    "minutes must be whole numbers from 1 to {MAX_MINUTES}, got '{part}'"
                )))
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    if out.is_empty() || out.len() > MAX_BANDS {
        return Err(GisError::InvalidInput(format!(
            "give 1 to {MAX_BANDS} times in minutes, e.g. 10, 20, 30"
        )));
    }
    Ok(out)
}

fn limit_s(minutes: &[u32]) -> Result<f64, GisError> {
    minutes
        .iter()
        .max()
        .map(|m| f64::from(*m) * 60.0)
        .ok_or_else(|| GisError::InvalidInput("no time given".to_string()))
}

fn around(p: (f64, f64), m: f64) -> Result<Bbox, GisError> {
    let dlat = m / M_PER_DEG;
    let dlng = m / (M_PER_DEG * p.1.to_radians().cos().max(0.05));
    Bbox::new(
        (p.0 - dlng).max(-180.0),
        (p.1 - dlat).max(-90.0),
        (p.0 + dlng).min(180.0),
        (p.1 + dlat).min(90.0),
    )
}

/// The street area to prepare for a reach by `profile`.
pub fn area_needed(from: (f64, f64), minutes: &[u32], profile: Profile) -> Result<Bbox, GisError> {
    let kmh = match profile {
        Profile::Foot => WALK_KMH,
        Profile::Bike => crate::routing::BIKE_KMH,
        Profile::Car => 50.0,
    };
    around(from, (limit_s(minutes)? / 3.6 * kmh).max(1_000.0))
}

/// Reach along streets.
pub fn by_street(g: &Graph, from: (f64, f64), minutes: &[u32]) -> Result<Reach, GisError> {
    let limit = limit_s(minutes)?;
    let kmh = match g.profile() {
        Profile::Foot => WALK_KMH,
        Profile::Bike => 15.0,
        Profile::Car => 50.0,
    };
    let cell = (limit / 3.6 * kmh * 2.0 / 300.0).clamp(20.0, 250.0);
    let pts = g.spread(&[(from, 0.0)], limit, cell * 0.7);
    if pts.is_empty() {
        return Err(GisError::InvalidInput(
            "no usable street near the start (is it inside the extract?)".to_string(),
        ));
    }
    let clipped = near_edge(g, pts.iter().map(|(p, _)| *p));
    Ok(Reach {
        mode: g.profile().name().to_string(),
        bands: bands(&beside_streets(&pts, cell), minutes, cell)?,
        clipped,
    })
}

/// Stops reached (lng/lat) and the seconds after leaving.
pub type StopsReached = Vec<((f64, f64), u32)>;

/// Stops reached in time, and the street area their walks need (None when
/// the lines reach too far for preparing streets).
pub fn transit_stops(
    net: &TransitNet,
    from: (f64, f64),
    depart_s: u32,
    minutes: &[u32],
) -> Result<(StopsReached, Option<Bbox>), GisError> {
    let limit = limit_s(minutes)?;
    // Without this the area would silently be a walk.
    if let Some(n) = net.day_note() {
        return Err(GisError::InvalidInput(n.to_string()));
    }
    let stops = net.arrivals(from, depart_s, limit as u32);
    let walk = |left_s: f64| left_s * WALK_KMH / 3.6;
    let mut need = around(from, walk(limit))?;
    for (p, t) in &stops {
        let b = around(*p, walk(limit - f64::from(*t)).max(100.0))?;
        need = Bbox::new(
            need.min_lng.min(b.min_lng),
            need.min_lat.min(b.min_lat),
            need.max_lng.max(b.max_lng),
            need.max_lat.max(b.max_lat),
        )?;
    }
    let wide = hav((need.min_lng, need.min_lat), (need.max_lng, need.min_lat));
    let high = hav((need.min_lng, need.min_lat), (need.min_lng, need.max_lat));
    let fits = wide.max(high) <= MAX_STREET_SPAN_M;
    Ok((stops, fits.then_some(need)))
}

/// Reach by public transport and on foot: `stops` from `transit_stops`,
/// walks along `streets` when given.
pub fn by_transit(
    from: (f64, f64),
    stops: &[((f64, f64), u32)],
    minutes: &[u32],
    streets: Option<&Graph>,
) -> Result<Reach, GisError> {
    let limit = limit_s(minutes)?;
    let mut starts: Vec<((f64, f64), f64)> = vec![(from, 0.0)];
    starts.extend(stops.iter().map(|(p, t)| (*p, f64::from(*t))));
    let mut cell = (limit / 3.6 * 30.0 * 2.0 / 300.0).clamp(20.0, 120.0);
    let mut clipped = false;
    let mut spots = Vec::new();
    if let Some(g) = streets {
        let pts = g.spread(&starts, limit, cell * 0.7);
        clipped = near_edge(g, pts.iter().map(|(p, _)| *p));
        spots = beside_streets(&pts, cell);
    }
    if spots.is_empty() {
        cell = cell.max(40.0);
        let mps = WALK_KMH / 3.6 / DETOUR;
        spots = starts
            .iter()
            .map(|(p, t)| Spot {
                at: *p,
                secs: *t,
                mps,
                radius_m: ((limit - t) * mps).max(cell),
            })
            .collect();
    }
    Ok(Reach {
        mode: "transit".to_string(),
        bands: bands(&spots, minutes, cell)?,
        clipped,
    })
}

/// Street points with the strip beside the street: at least 80 m, crossed
/// in a minute at most.
fn beside_streets(pts: &[((f64, f64), f64)], cell: f64) -> Vec<Spot> {
    let radius_m = (2.2 * cell).max(80.0);
    let mps = (WALK_KMH / 3.6).max(radius_m / 60.0);
    pts.iter()
        .map(|(at, secs)| Spot {
            at: *at,
            secs: *secs,
            mps,
            radius_m,
        })
        .collect()
}

fn near_edge(g: &Graph, mut pts: impl Iterator<Item = (f64, f64)>) -> bool {
    let Some((w, s, e, n)) = g.bounds() else {
        return false;
    };
    let dlat = 300.0 / M_PER_DEG;
    let dlng = dlat / ((s + n) / 2.0).to_radians().cos().max(0.05);
    pts.any(|(x, y)| x < w + dlng || x > e - dlng || y < s + dlat || y > n - dlat)
}

/// Border each time limit around the spots, on a grid of `cell_m` metres.
pub fn bands(spots: &[Spot], minutes: &[u32], cell_m: f64) -> Result<Vec<Band>, GisError> {
    let limit = limit_s(minutes)?;
    let Some(first) = spots.first() else {
        return Err(GisError::InvalidInput("nothing reached".to_string()));
    };
    let lat0 = first.at.1;
    let (kx, ky) = (M_PER_DEG * lat0.to_radians().cos().max(0.05), M_PER_DEG);
    let (lng0, lat0) = first.at;
    let xy = |p: (f64, f64)| ((p.0 - lng0) * kx, (p.1 - lat0) * ky);
    let (mut x0, mut y0, mut x1, mut y1) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    for s in spots {
        let (x, y) = xy(s.at);
        x0 = x0.min(x - s.radius_m);
        y0 = y0.min(y - s.radius_m);
        x1 = x1.max(x + s.radius_m);
        y1 = y1.max(y + s.radius_m);
    }
    let cell = cell_m
        .max(1.0)
        .max(((x1 - x0) * (y1 - y0) / MAX_CELLS).sqrt());
    // Two empty cells all around close every border.
    let (x0, y0) = (x0 - 2.0 * cell, y0 - 2.0 * cell);
    let nx = ((x1 - x0) / cell).ceil() as usize + 3;
    let ny = ((y1 - y0) / cell).ceil() as usize + 3;
    let far = limit + 90.0;
    let mut late = vec![far; nx * ny];
    for s in spots {
        let (sx, sy) = xy(s.at);
        // A spot between cell centres still marks its nearest cell.
        let r = s.radius_m.max(cell * 0.75);
        let lo = |v: f64| ((v / cell - 0.5).ceil().max(0.0)) as usize;
        for j in lo(sy - r - y0)..ny {
            let cy = y0 + (j as f64 + 0.5) * cell;
            if cy > sy + r {
                break;
            }
            for i in lo(sx - r - x0)..nx {
                let cx = x0 + (i as f64 + 0.5) * cell;
                if cx > sx + r {
                    break;
                }
                let d = (cx - sx).hypot(cy - sy);
                if d <= r {
                    let t = s.secs + d / s.mps;
                    if let Some(v) = late.get_mut(j * nx + i) {
                        *v = v.min(t);
                    }
                }
            }
        }
    }
    let early: Vec<f64> = late.iter().map(|t| -t).collect();
    let mut order: Vec<u32> = minutes.to_vec();
    order.sort_unstable_by(|a, b| b.cmp(a));
    order.dedup();
    let builder = ContourBuilder::new(nx, ny, true)
        .x_origin(x0)
        .y_origin(y0)
        .x_step(cell)
        .y_step(cell);
    let mut out = Vec::new();
    for m in order {
        let lines = builder
            .contours(&early, &[-f64::from(m) * 60.0])
            .map_err(|e| GisError::Protocol(format!("contour: {e}")))?;
        let mut polygons = Vec::new();
        let mut m2 = 0.0;
        for c in &lines {
            for poly in c.geometry() {
                let shell = geo::Polygon::new(poly.exterior().clone(), Vec::new());
                if shell.unsigned_area() < 4.0 * cell * cell {
                    continue;
                }
                let holes: Vec<geo::LineString<f64>> = poly
                    .interiors()
                    .iter()
                    .filter(|h| {
                        geo::Polygon::new((*h).clone(), Vec::new()).unsigned_area()
                            >= 6.0 * cell * cell
                    })
                    .cloned()
                    .collect();
                let p = geo::Polygon::new(poly.exterior().clone(), holes).simplify(cell * 0.35);
                m2 += p.unsigned_area();
                let ring = |l: &geo::LineString<f64>| -> Vec<(f64, f64)> {
                    l.coords()
                        .map(|c| (round6(lng0 + c.x / kx), round6(lat0 + c.y / ky)))
                        .collect()
                };
                let mut rings = vec![ring(p.exterior())];
                rings.extend(p.interiors().iter().map(ring).filter(|r| r.len() >= 4));
                polygons.push(rings);
            }
        }
        out.push(Band {
            minutes: m,
            polygons,
            km2: m2 / 1e6,
        });
    }
    Ok(out)
}

fn round6(v: f64) -> f64 {
    (v * 1e6).round() / 1e6
}

fn how(mode: &str) -> &str {
    match mode {
        "foot" | "walk" => "on foot",
        "bike" => "by bike",
        "car" => "by car",
        _ => "by public transport",
    }
}

/// "20 min on foot: 3.4 km2" for the largest area.
pub fn describe(r: &Reach) -> String {
    let areas: Vec<String> = r
        .bands
        .iter()
        .rev()
        .map(|b| format!("{} min {:.1} km2", b.minutes, b.km2))
        .collect();
    let end = if r.clipped {
        " (cut off at the edge of the prepared map area)"
    } else {
        ""
    };
    format!("{}: {}{end}", how(&r.mode), areas.join(", "))
}

/// The areas as polygon features (largest first), then the start point.
pub fn features(r: &Reach, from: &Resolved) -> Vec<crate::import::RawFeature> {
    let mut out = Vec::new();
    for (i, b) in r.bands.iter().enumerate() {
        let color = color_of(r.bands.len() - 1 - i, r.bands.len());
        for rings in &b.polygons {
            // The name goes to the area's northern tip; at the start all the
            // names would lie on top of each other.
            let label = rings
                .first()
                .and_then(|r| r.iter().copied().max_by(|a, b| a.1.total_cmp(&b.1)))
                .unwrap_or((from.lng, from.lat));
            let coords: Vec<Vec<[f64; 2]>> = rings
                .iter()
                .map(|ring| ring.iter().map(|(x, y)| [*x, *y]).collect())
                .collect();
            out.push(crate::import::RawFeature {
                name: format!("{} min {}", b.minutes, how(&r.mode)),
                kind: "way".to_string(),
                lng: label.0,
                lat: label.1,
                geom_json: Some(
                    serde_json::json!({"type": "Polygon", "coordinates": coords}).to_string(),
                ),
                props: Some(
                    serde_json::json!({"minutes": b.minutes, "color": color, "mode": r.mode, "from": from.label,
                        "km2": (b.km2 * 100.0).round() / 100.0})
                    .to_string(),
                ),
            });
        }
    }
    out.push(crate::import::RawFeature {
        name: from.label.clone(),
        kind: "node".to_string(),
        lng: from.lng,
        lat: from.lat,
        geom_json: None,
        props: Some(
            serde_json::json!({"color": "#1E66F5", "mode": r.mode, "summary": describe(r)})
                .to_string(),
        ),
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inside(b: &Band, p: (f64, f64)) -> bool {
        b.polygons.iter().any(|rings| {
            let mut it = rings.iter();
            it.next()
                .is_some_and(|r| crate::tiles::point_in_ring(p.0, p.1, r))
                && !it.any(|h| crate::tiles::point_in_ring(p.0, p.1, h))
        })
    }

    #[test]
    fn minutes_are_parsed_sorted_and_bounded() -> Result<(), GisError> {
        assert_eq!(parse_minutes("30, 10,20 10")?, [10, 20, 30]);
        assert_eq!(parse_minutes("20")?, [20]);
        for bad in ["", "0", "121", "ten", "1,2,3,4,5,6,7"] {
            assert!(parse_minutes(bad).is_err(), "{bad}");
        }
        Ok(())
    }

    #[test]
    fn areas_get_distinct_colours_from_near_to_far() {
        assert_eq!(color_of(0, 1), COLORS[0]);
        for n in 2..=MAX_BANDS {
            let c: Vec<&str> = (0..n).map(|i| color_of(i, n)).collect();
            let set: std::collections::HashSet<&&str> = c.iter().collect();
            assert_eq!(set.len(), n, "{c:?}");
            assert_eq!((c[0], c[n - 1]), (COLORS[0], COLORS[MAX_BANDS - 1]));
        }
        let r = Reach {
            mode: "foot".to_string(),
            bands: Vec::new(),
            clipped: false,
        };
        assert!(describe(&r).starts_with("on foot"));
    }

    #[test]
    fn one_open_spot_gives_nested_circles() -> Result<(), GisError> {
        // 1 m/s in every direction: 10 min is a circle of 600 m radius.
        let s = Spot {
            at: (16.37, 48.2),
            secs: 0.0,
            mps: 1.0,
            radius_m: 1200.0,
        };
        let b = bands(&[s], &[10, 20], 20.0)?;
        assert_eq!(b.iter().map(|b| b.minutes).collect::<Vec<_>>(), [20, 10]);
        let circle = std::f64::consts::PI * 0.6 * 0.6;
        assert!((b[1].km2 - circle).abs() < circle * 0.04, "{}", b[1].km2);
        assert!(b[0].km2 > 3.5 * circle);
        assert_eq!(b[1].polygons.len(), 1);
        // The border runs where it should: 500 m east in, 700 m out.
        let east = |m: f64| (16.37 + m / (M_PER_DEG * 48.2f64.to_radians().cos()), 48.2);
        assert!(inside(&b[1], east(500.0)) && !inside(&b[1], east(700.0)));
        assert!(inside(&b[0], east(1100.0)));
        Ok(())
    }

    #[test]
    fn a_ring_of_streets_leaves_its_middle_out() -> Result<(), GisError> {
        // Points on a circle of 800 m radius, each with a 80 m strip.
        let k = M_PER_DEG * 48.2f64.to_radians().cos();
        let pts: Vec<((f64, f64), f64)> = (0..240)
            .map(|i| {
                let a = f64::from(i) * std::f64::consts::TAU / 240.0;
                (
                    (
                        16.37 + 800.0 * a.cos() / k,
                        48.2 + 800.0 * a.sin() / M_PER_DEG,
                    ),
                    60.0,
                )
            })
            .collect();
        let b = bands(&beside_streets(&pts, 20.0), &[10], 20.0)?;
        assert_eq!(b[0].polygons.len(), 1);
        assert_eq!(b[0].polygons[0].len(), 2, "outer ring and one hole");
        assert!(!inside(&b[0], (16.37, 48.2)));
        assert!(inside(&b[0], (16.37 + 800.0 / k, 48.2)));
        Ok(())
    }
}
