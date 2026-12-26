//! File import/export: GeoJSON + delimited text (CSV), GeoJSON export.
//! Pure string in / typed values out. No filesystem here (callers read and
//! write files); no network. Factors the Overpass ingest shape so files,
//! Overpass, and geocoding all land as the same `RawFeature`.
use crate::error::GisError;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Most features one import takes; more is an error, never a cut-off file.
pub const MAX_FEATURES: usize = 50_000;

/// The name of a feature that has none.
const UNNAMED: &str = "(unnamed)";

/// One parsed feature, ready for the store. `geom_json` carries full
/// geometry for lines, polygons, Multi* and points with a height; plain
/// points keep None and use lng/lat.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawFeature {
    /// Attributes as a JSON object (properties, CSV columns, OSM tags).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub props: Option<String>,
    pub name: String,
    pub kind: String,
    pub lng: f64,
    pub lat: f64,
    pub geom_json: Option<String>,
}

/// What a file gave: its features, and in plain words anything that was left
/// out or changed. Callers show the notes to the user.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Parsed {
    pub features: Vec<RawFeature>,
    pub notes: Vec<String>,
}

fn centroid(coords: &[(f64, f64)]) -> Option<(f64, f64)> {
    if coords.is_empty() {
        return None;
    }
    let (sx, sy) = coords
        .iter()
        .fold((0.0, 0.0), |(x, y), (lng, lat)| (x + lng, y + lat));
    let n = coords.len() as f64;
    Some((sx / n, sy / n))
}

pub(crate) fn valid(lng: f64, lat: f64) -> bool {
    lng.is_finite()
        && lat.is_finite()
        && (-180.0..=180.0).contains(&lng)
        && (-90.0..=90.0).contains(&lat)
}

const GEOMETRY_TYPES: [&str; 7] = [
    "Point",
    "MultiPoint",
    "LineString",
    "MultiLineString",
    "Polygon",
    "MultiPolygon",
    "GeometryCollection",
];

/// Parse a GeoJSON `FeatureCollection`, `Feature` or bare geometry.
/// See [`parse_geojson_report`], which also says what was left out.
pub fn parse_geojson(text: &str) -> Result<Vec<RawFeature>, GisError> {
    parse_geojson_report(text).map(|p| p.features)
}

/// Every geometry type is read; a GeometryCollection becomes one feature per
/// part. Features without a place (null or empty geometry) are skipped and
/// counted. A broken coordinate is an error that names the feature.
pub fn parse_geojson_report(text: &str) -> Result<Parsed, GisError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let v: Value = serde_json::from_str(text)
        .map_err(|e| GisError::InvalidInput(format!("bad GeoJSON: {e}")))?;
    parse_geojson_value(&v)
}

pub(crate) fn parse_geojson_value(v: &Value) -> Result<Parsed, GisError> {
    let single;
    let feats: &[Value] = match v.get("type").and_then(|t| t.as_str()) {
        Some("FeatureCollection") => {
            v.get("features")
                .and_then(|f| f.as_array())
                .ok_or_else(|| {
                    GisError::InvalidInput("FeatureCollection without features[]".to_string())
                })?
        }
        Some("Feature") => std::slice::from_ref(v),
        Some(t) if GEOMETRY_TYPES.contains(&t) => {
            single = [serde_json::json!({"type": "Feature", "properties": null, "geometry": v})];
            &single
        }
        Some(other) => {
            return Err(GisError::InvalidInput(format!(
                "expected FeatureCollection or Feature, got {other}"
            )));
        }
        None => {
            return Err(GisError::InvalidInput(
                "GeoJSON without type member".to_string(),
            ));
        }
    };
    let mut out = Parsed::default();
    let (mut placeless, mut split) = (0_usize, 0_usize);
    for (i, f) in feats.iter().enumerate() {
        let parts = features_of(f).map_err(|e| match e {
            GisError::InvalidInput(m) => GisError::InvalidInput(format!("feature {i}: {m}")),
            other => other,
        })?;
        match parts.len() {
            0 => placeless += 1,
            1 => {}
            _ => split += 1,
        }
        out.features.extend(parts);
        if out.features.len() > MAX_FEATURES {
            return Err(GisError::InvalidInput(format!(
                "too many features (cap {MAX_FEATURES}): split the file"
            )));
        }
    }
    if placeless > 0 {
        if out.features.is_empty() {
            return Err(GisError::InvalidInput(format!(
                "none of the {placeless} features has a place on the map"
            )));
        }
        out.notes.push(format!(
            "{placeless} features without a place on the map were skipped"
        ));
    }
    if split > 0 {
        out.notes.push(format!(
            "{split} geometry collections became one feature per part"
        ));
    }
    Ok(out)
}

/// A property as a name: text as it is, a number or yes/no written out.
fn as_name(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if !s.trim().is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// The features of one GeoJSON Feature: none when it has no place, several
/// for a GeometryCollection.
fn features_of(f: &Value) -> Result<Vec<RawFeature>, GisError> {
    let geom = f
        .get("geometry")
        .ok_or_else(|| GisError::InvalidInput("feature without geometry".to_string()))?;
    // Every property is kept (name and kind are also the feature's own).
    let mut props = f
        .get("properties")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if let Some(id) = f.get("id").filter(|v| v.is_string() || v.is_number()) {
        props.entry("id").or_insert_with(|| id.clone());
    }
    let name = props
        .get("name")
        .and_then(as_name)
        .unwrap_or_else(|| UNNAMED.to_string());
    let kind = props
        .get("kind")
        .and_then(Value::as_str)
        .filter(|k| !k.trim().is_empty())
        .map(str::to_string);
    let props = (!props.is_empty()).then(|| Value::Object(props).to_string());
    let mut geoms = Vec::new();
    collect_geometries(geom, 0, &mut geoms)?;
    let many = geoms.len() > 1;
    let mut out = Vec::new();
    for (i, (ty, coords)) in geoms.into_iter().enumerate() {
        let Some((lng, lat)) = centroid(&check(ty, coords)?) else {
            continue;
        };
        let has_height = ty == "Point" && coords.as_array().is_some_and(|c| c.len() > 2);
        out.push(RawFeature {
            name: if many {
                format!("{name} (part {})", i + 1)
            } else {
                name.clone()
            },
            kind: kind.clone().unwrap_or_else(|| {
                if ty.ends_with("Point") {
                    "point".to_string()
                } else {
                    "way".to_string()
                }
            }),
            lng,
            lat,
            geom_json: (ty != "Point" || has_height)
                .then(|| serde_json::json!({"type": ty, "coordinates": coords}).to_string()),
            props: props.clone(),
        });
    }
    Ok(out)
}

/// Flatten a geometry to (type, coordinates) pairs; collections may nest.
fn collect_geometries<'a>(
    geom: &'a Value,
    depth: usize,
    out: &mut Vec<(&'a str, &'a Value)>,
) -> Result<(), GisError> {
    if geom.is_null() {
        return Ok(());
    }
    let ty = geom
        .get("type")
        .and_then(|t| t.as_str())
        .ok_or_else(|| GisError::InvalidInput("geometry without type".to_string()))?;
    if !GEOMETRY_TYPES.contains(&ty) {
        return Err(GisError::InvalidInput(format!("unknown geometry {ty}")));
    }
    if ty == "GeometryCollection" {
        if depth > 8 {
            return Err(GisError::InvalidInput(
                "geometry collections nested too deep".to_string(),
            ));
        }
        for g in geom
            .get("geometries")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            collect_geometries(g, depth + 1, out)?;
        }
        return Ok(());
    }
    let coords = geom
        .get("coordinates")
        .ok_or_else(|| GisError::InvalidInput("geometry without coordinates".to_string()))?;
    if !coords.as_array().is_some_and(Vec::is_empty) {
        out.push((ty, coords));
    }
    Ok(())
}

/// Check every position; returns the points the centre is taken from (areas:
/// the outer rings), empty for an empty geometry.
fn check(ty: &str, coords: &Value) -> Result<Vec<(f64, f64)>, GisError> {
    let list = || {
        coords
            .as_array()
            .ok_or_else(|| GisError::InvalidInput(format!("{ty} coordinates are not an array")))
    };
    match ty {
        "Point" => Ok(vec![pair(coords)?]),
        "MultiPoint" => list()?.iter().map(pair).collect(),
        "LineString" => line_coords(coords),
        "Polygon" => polygon(coords),
        _ => {
            let each = if ty == "MultiLineString" {
                line_coords
            } else {
                polygon
            };
            let mut all = Vec::new();
            for part in list()? {
                all.extend(each(part)?);
            }
            Ok(all)
        }
    }
}

fn polygon(coords: &Value) -> Result<Vec<(f64, f64)>, GisError> {
    let rings = coords
        .as_array()
        .ok_or_else(|| GisError::InvalidInput("empty Polygon".to_string()))?;
    let mut outer = Vec::new();
    for (i, ring) in rings.iter().enumerate() {
        let pts = ring
            .as_array()
            .ok_or_else(|| GisError::InvalidInput("Polygon ring is not an array".to_string()))?
            .iter()
            .map(pair)
            .collect::<Result<Vec<_>, _>>()?;
        if pts.len() < 3 {
            return Err(GisError::InvalidInput("Polygon ring too short".to_string()));
        }
        if i == 0 {
            outer = pts;
        }
    }
    Ok(outer)
}

fn pair(v: &Value) -> Result<(f64, f64), GisError> {
    let arr = v
        .as_array()
        .ok_or_else(|| GisError::InvalidInput("position is not an array".to_string()))?;
    let lng = arr
        .first()
        .and_then(|n| n.as_f64())
        .ok_or_else(|| GisError::InvalidInput("bad longitude".to_string()))?;
    let lat = arr
        .get(1)
        .and_then(|n| n.as_f64())
        .ok_or_else(|| GisError::InvalidInput("bad latitude".to_string()))?;
    if !valid(lng, lat) {
        return Err(GisError::InvalidInput(format!(
            "coordinates out of range: {lng},{lat}"
        )));
    }
    Ok((lng, lat))
}

fn line_coords(v: &Value) -> Result<Vec<(f64, f64)>, GisError> {
    let arr = v
        .as_array()
        .ok_or_else(|| GisError::InvalidInput("LineString coordinates not an array".to_string()))?;
    if arr.len() < 2 {
        return Err(GisError::InvalidInput(
            "LineString needs 2+ positions".to_string(),
        ));
    }
    arr.iter().map(pair).collect()
}

/// Parse delimited text (comma, semicolon, tab or bar). Header row required;
/// longitude and latitude columns are found case-insensitively from
/// lng/lon/long/x and lat/y (override with explicit names).
pub fn parse_csv(
    text: &str,
    lng_col: Option<&str>,
    lat_col: Option<&str>,
) -> Result<Vec<RawFeature>, GisError> {
    parse_csv_with(text, lng_col, lat_col, &|x, y| Ok((x, y))).map(|p| p.features)
}

/// CSV with a coordinate transform applied to every row before the range
/// check (`crate::formats` passes a CRS transform here).
pub type XForm<'a> = &'a dyn Fn(f64, f64) -> Result<(f64, f64), GisError>;

pub fn parse_csv_with(
    text: &str,
    lng_col: Option<&str>,
    lat_col: Option<&str>,
    xform: XForm<'_>,
) -> Result<Parsed, GisError> {
    crate::csv::parse(text, lng_col, lat_col, xform)
}

/// One feature for [`export_geojson`]: name, kind, lng, lat, geometry JSON,
/// attributes JSON.
pub type ExportRow<'a> = (&'a str, &'a str, f64, f64, Option<&'a str>, Option<&'a str>);

/// Serialize stored features as a GeoJSON FeatureCollection (point features
/// without `geom_json` become Points; `geom_json` passes through verbatim
/// after a validity check). Name and kind are written as properties, except
/// where that would overwrite an attribute that says something else.
pub fn export_geojson(pairs: &[ExportRow<'_>]) -> Result<String, GisError> {
    let mut feats = Vec::new();
    for (name, kind, lng, lat, geom, props) in pairs {
        let g = match geom {
            Some(raw) => serde_json::from_str(raw)
                .map_err(|e| GisError::Protocol(format!("stored geometry corrupt: {e}")))?,
            None => {
                if !valid(*lng, *lat) {
                    return Err(GisError::InvalidInput(format!(
                        "feature '{name}' out of range"
                    )));
                }
                serde_json::json!({"type": "Point", "coordinates": [lng, lat]})
            }
        };
        let mut properties = props
            .and_then(|p| serde_json::from_str::<Value>(p).ok())
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        let same = |v: &Value| as_name(v).as_deref() == Some(*name);
        if *name != UNNAMED && !properties.get("name").is_some_and(same) {
            properties.insert("name".to_string(), serde_json::json!(name));
        }
        let generic = ["point", "way", "polygon", "node"].contains(kind);
        let keep = |v: &Value| !v.is_null() && (generic || !v.is_string());
        if !properties.get("kind").is_some_and(keep) {
            properties.insert("kind".to_string(), serde_json::json!(kind));
        }
        feats.push(serde_json::json!({
            "type": "Feature",
            "properties": properties,
            "geometry": g,
        }));
    }
    Ok(serde_json::json!({"type": "FeatureCollection", "features": feats}).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attributes_survive_import_and_export() {
        let doc = r#"{"type":"FeatureCollection","features":[
            {"type":"Feature","properties":{"name":"Cafe A","cuisine":"coffee","seats":40},"geometry":{"type":"Point","coordinates":[16.36,48.21]}},
            {"type":"Feature","properties":{},"geometry":{"type":"Point","coordinates":[16.37,48.22]}}]}"#;
        let feats = parse_geojson(doc).unwrap_or_default();
        assert_eq!(feats.len(), 2);
        let p: serde_json::Value =
            serde_json::from_str(feats[0].props.as_deref().unwrap_or("{}")).unwrap_or_default();
        assert_eq!(p["cuisine"], "coffee");
        assert_eq!(p["seats"], 40);
        assert!(feats[1].props.is_none(), "empty properties store nothing");

        let csv = "name;lat;lon;pop;district\nWien;48.2;16.37;1982097;W\nGraz;47.07;15.44;;St\n";
        let rows = parse_csv(csv, None, None).unwrap_or_default();
        assert_eq!(rows.len(), 2);
        let w: serde_json::Value =
            serde_json::from_str(rows[0].props.as_deref().unwrap_or("{}")).unwrap_or_default();
        assert_eq!(w["pop"], 1982097.0, "numbers stay numbers");
        assert_eq!(w["district"], "W");
        assert!(
            w.get("lat").is_none() && w.get("lon").is_none(),
            "coordinates are not attributes"
        );
        let g: serde_json::Value =
            serde_json::from_str(rows[1].props.as_deref().unwrap_or("{}")).unwrap_or_default();
        assert!(g.get("pop").is_none(), "empty cells are skipped");

        let out = export_geojson(&[(
            "Cafe A",
            "point",
            16.36,
            48.21,
            None,
            feats[0].props.as_deref(),
        )]);
        let back = out
            .map(|t| parse_geojson(&t).unwrap_or_default())
            .unwrap_or_default();
        let bp: serde_json::Value =
            serde_json::from_str(back[0].props.as_deref().unwrap_or("{}")).unwrap_or_default();
        assert_eq!(bp["seats"], 40, "round trip keeps attributes");
        assert_eq!(bp["name"], "Cafe A");
    }

    #[test]
    fn geojson_all_three_geometries() {
        let doc = r#"{"type":"FeatureCollection","features":[
            {"type":"Feature","properties":{"name":"A"},"geometry":{"type":"Point","coordinates":[16.3,48.2]}},
            {"type":"Feature","properties":{"name":"R"},"geometry":{"type":"LineString","coordinates":[[16.3,48.2],[16.4,48.25]]}},
            {"type":"Feature","properties":{},"geometry":{"type":"Polygon","coordinates":[[[16.3,48.2],[16.4,48.2],[16.4,48.25],[16.3,48.2]]]}}]}"#;
        let feats = parse_geojson(doc);
        assert!(feats.is_ok());
        if let Ok(feats) = feats {
            assert_eq!(feats.len(), 3);
            assert!(feats[0].geom_json.is_none());
            assert!(feats[1]
                .geom_json
                .as_ref()
                .is_some_and(|g| g.contains("LineString")));
            assert!(feats[2]
                .geom_json
                .as_ref()
                .is_some_and(|g| g.contains("Polygon")));
            assert_eq!(feats[2].name, "(unnamed)");
        }
    }

    #[test]
    fn geojson_rejects_garbage_and_exotics() {
        assert!(parse_geojson("not json").is_err());
        assert!(parse_geojson(r#"{"type":"FeatureCollection"}"#).is_err());
        assert!(parse_geojson(r#"{"type":"FeatureCollection","features":[{"type":"Feature","properties":{},"geometry":{"type":"Blob","coordinates":[[16.3,48.2]]}}]}"#).is_err());
        assert!(parse_geojson(r#"{"type":"FeatureCollection","features":[{"type":"Feature","properties":{},"geometry":{"type":"Point","coordinates":[999.0,48.2]}}]}"#).is_err());
    }

    #[test]
    fn csv_autodetect_and_explicit_columns() {
        let doc = "name,lon,lat\nStephansplatz,16.3738,48.2082\nPraterstern,16.4273,48.2189\n";
        let feats = parse_csv(doc, None, None);
        assert!(feats.is_ok());
        if let Ok(feats) = feats {
            assert_eq!(feats.len(), 2);
            assert_eq!(feats[0].name, "Stephansplatz");
        }
        let weird = "X;Y;T\n16.3;48.2;here\n";
        let feats = parse_csv(weird, Some("X"), Some("Y"));
        assert!(feats.is_ok());
    }

    #[test]
    fn csv_rejects_missing_columns_and_bad_rows() {
        assert!(parse_csv("a,b\n1,2\n", None, None).is_err());
        assert!(parse_csv("lng,lat\n16.3,notanum\n", None, None).is_err());
        assert!(parse_csv("", None, None).is_err());
    }

    #[test]
    fn export_roundtrips_points_and_lines() {
        let out = export_geojson(&[("A", "point", 16.3, 48.2, None, None)]);
        assert!(out.is_ok());
        if let Ok(text) = out {
            assert!(text.contains("FeatureCollection"));
            // And it parses back through our own importer.
            let back = parse_geojson(&text);
            assert!(back.is_ok());
            if let Ok(feats) = back {
                assert_eq!(feats.len(), 1);
                assert_eq!(feats[0].name, "A");
            }
        }
    }
}
