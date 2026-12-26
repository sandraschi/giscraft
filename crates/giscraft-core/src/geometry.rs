//! What a stored feature looks like on the map: the points, lines and areas
//! in its GeoJSON geometry. A Multi* geometry has several parts. Drawing,
//! picking, fitting and layer types all read geometry through here, so no
//! place knows fewer geometry types than another.

/// One drawable part, in lng/lat degrees.
#[derive(Debug, Clone, PartialEq)]
pub enum Part {
    Point(f64, f64),
    Line(Vec<(f64, f64)>),
    /// Closed rings, the outer one first, then holes.
    Poly(Vec<Vec<(f64, f64)>>),
}

impl Part {
    /// The points that bound this part (holes lie inside the outer ring).
    pub fn outline(&self) -> Vec<(f64, f64)> {
        match self {
            Part::Point(x, y) => vec![(*x, *y)],
            Part::Line(p) => p.clone(),
            Part::Poly(r) => r.first().cloned().unwrap_or_default(),
        }
    }
}

fn point(v: &serde_json::Value) -> Option<(f64, f64)> {
    let (lng, lat) = (v.get(0)?.as_f64()?, v.get(1)?.as_f64()?);
    ((-180.0..=180.0).contains(&lng) && (-90.0..=90.0).contains(&lat)).then_some((lng, lat))
}

fn points(v: &serde_json::Value) -> Vec<(f64, f64)> {
    v.as_array()
        .map(|a| a.iter().filter_map(point).collect())
        .unwrap_or_default()
}

/// The rings of GeoJSON Polygon coordinates, closed; the outer ring first.
/// None when the outer ring has fewer than three points; bad holes are
/// left out.
pub fn polygon_rings(coords: &serde_json::Value) -> Option<Vec<Vec<(f64, f64)>>> {
    let mut rings: Vec<Vec<(f64, f64)>> = Vec::new();
    for (i, r) in coords.as_array()?.iter().enumerate() {
        let mut pts = points(r);
        if pts.len() < 3 {
            if i == 0 {
                return None;
            }
            continue;
        }
        if pts.first() != pts.last() {
            if let Some(f) = pts.first().copied() {
                pts.push(f);
            }
        }
        rings.push(pts);
    }
    (!rings.is_empty()).then_some(rings)
}

fn line(v: &serde_json::Value) -> Option<Part> {
    let p = points(v);
    (p.len() >= 2).then_some(Part::Line(p))
}

/// The drawable parts of a GeoJSON geometry; empty when it has none.
pub fn parts_of(geom: &serde_json::Value) -> Vec<Part> {
    let Some(c) = geom.get("coordinates") else {
        return Vec::new();
    };
    let each = || c.as_array().into_iter().flatten();
    match geom.get("type").and_then(|t| t.as_str()).unwrap_or("") {
        "Point" => point(c)
            .map(|p| Part::Point(p.0, p.1))
            .into_iter()
            .collect(),
        "MultiPoint" => points(c)
            .into_iter()
            .map(|p| Part::Point(p.0, p.1))
            .collect(),
        "LineString" => line(c).into_iter().collect(),
        "MultiLineString" => each().filter_map(line).collect(),
        "Polygon" => polygon_rings(c).map(Part::Poly).into_iter().collect(),
        "MultiPolygon" => each().filter_map(polygon_rings).map(Part::Poly).collect(),
        _ => Vec::new(),
    }
}

/// The parts of a stored feature. Without a readable geometry it is a point
/// at `lng`, `lat`.
pub fn feature_parts(geom_json: Option<&str>, lng: f64, lat: f64) -> Vec<Part> {
    let parts = geom_json
        .and_then(|g| serde_json::from_str::<serde_json::Value>(g).ok())
        .map(|v| parts_of(&v))
        .unwrap_or_default();
    if parts.is_empty() {
        vec![Part::Point(lng, lat)]
    } else {
        parts
    }
}

/// True when the stored geometry is absent or a single point.
pub fn is_point(geom_json: Option<&str>) -> bool {
    geom_json.is_none_or(|g| {
        serde_json::from_str::<serde_json::Value>(g)
            .ok()
            .is_some_and(|v| v.get("type").and_then(|t| t.as_str()) == Some("Point"))
    })
}

/// Layer type from GeoJSON type names: any area wins, then any line.
pub fn layer_type<'a>(types: impl IntoIterator<Item = &'a str>) -> &'static str {
    let mut found = "point";
    for t in types {
        match t {
            "Polygon" | "MultiPolygon" => return "polygon",
            "LineString" | "MultiLineString" => found = "line",
            _ => {}
        }
    }
    found
}
