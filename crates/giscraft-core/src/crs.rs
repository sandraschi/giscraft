//! Coordinate reference systems: EPSG codes to proj4 definitions
//! (`crs-definitions`) and transforms (`proj4rs`, pure Rust, no PROJ C library).
//!
//! The project stores WGS84 (EPSG:4326) and draws Web Mercator. Data in other
//! systems (Austrian MGI/GK EPSG:31256, UTM, Web Mercator...) is transformed on
//! import, and export can write any supported system. Results must be finite
//! and, for WGS84, inside -180..180 / -90..90. Note what this cannot catch:
//! proj wraps longitudes, so data in one projected system labelled as another
//! still lands somewhere. The common mistake, projected metres taken for WGS84
//! degrees, is caught by the importers' range check.
use crate::error::GisError;
use proj4rs::proj::Proj;

pub const WGS84: u16 = 4326;

/// "EPSG:31256", "epsg:31256", "31256", "urn:ogc:def:crs:EPSG::31256",
/// "urn:ogc:def:crs:OGC:1.3:CRS84" (= 4326).
pub fn parse_code(text: &str) -> Result<u16, GisError> {
    let t = text.trim();
    if t.eq_ignore_ascii_case("CRS84") || t.to_ascii_uppercase().ends_with(":CRS84") {
        return Ok(WGS84);
    }
    let digits = t.rsplit(':').find(|p| !p.is_empty()).unwrap_or(t);
    let code: u16 = digits.trim().parse().map_err(|_| {
        GisError::InvalidInput(format!("not an EPSG code: '{t}' (use e.g. EPSG:31256)"))
    })?;
    proj(code)?;
    Ok(code)
}

fn proj(code: u16) -> Result<Proj, GisError> {
    let def = crs_definitions::from_code(code).ok_or_else(|| {
        GisError::InvalidInput(format!("EPSG:{code} is not a known coordinate system"))
    })?;
    Proj::from_proj_string(def.proj4)
        .map_err(|e| GisError::InvalidInput(format!("EPSG:{code}: {e:?}")))
}

/// Human name of a code, e.g. "MGI / Austria GK East".
pub fn name(code: u16) -> Option<&'static str> {
    // The WKT starts with the name: PROJCS["MGI / Austria GK East",...
    let wkt = crs_definitions::from_code(code)?.wkt;
    let start = wkt.find("[\"")? + 2;
    let len = wkt[start..].find('"')?;
    Some(&wkt[start..start + len])
}

/// Transform points (x = lng/easting, y = lat/northing) in place. Geographic
/// systems use degrees on both sides.
pub fn transform(from: u16, to: u16, pts: &mut [(f64, f64)]) -> Result<(), GisError> {
    if from == to || pts.is_empty() {
        return Ok(());
    }
    let (src, dst) = (proj(from)?, proj(to)?);
    if src.is_latlong() {
        for p in pts.iter_mut() {
            *p = (p.0.to_radians(), p.1.to_radians());
        }
    }
    proj4rs::transform::transform(&src, &dst, pts)
        .map_err(|e| GisError::InvalidInput(format!("EPSG:{from} -> EPSG:{to}: {e:?}")))?;
    if dst.is_latlong() {
        for p in pts.iter_mut() {
            *p = (p.0.to_degrees(), p.1.to_degrees());
        }
    }
    for p in pts.iter() {
        if !p.0.is_finite() || !p.1.is_finite() {
            return Err(GisError::InvalidInput(format!(
                "EPSG:{from} -> EPSG:{to} produced no valid coordinate"
            )));
        }
        if to == WGS84 && (p.0.abs() > 180.0 || p.1.abs() > 90.0) {
            return Err(GisError::InvalidInput(format!(
                "coordinates do not look like EPSG:{from}: they land at {:.4}, {:.4}",
                p.1, p.0
            )));
        }
    }
    Ok(())
}

/// Transform every coordinate pair inside a GeoJSON value (geometry,
/// feature, collection) in place.
pub fn transform_geojson(from: u16, to: u16, v: &mut serde_json::Value) -> Result<(), GisError> {
    if from == to {
        return Ok(());
    }
    fn collect(v: &serde_json::Value, out: &mut Vec<(f64, f64)>) {
        match v {
            serde_json::Value::Array(a) => {
                if let (Some(x), Some(y)) = (
                    a.first().and_then(serde_json::Value::as_f64),
                    a.get(1).and_then(serde_json::Value::as_f64),
                ) {
                    if a.len() <= 3 {
                        out.push((x, y));
                        return;
                    }
                }
                a.iter().for_each(|c| collect(c, out));
            }
            serde_json::Value::Object(o) => {
                for (k, c) in o {
                    if k == "coordinates" || k == "geometry" || k == "features" || k == "geometries"
                    {
                        collect(c, out);
                    }
                }
            }
            _ => {}
        }
    }
    fn write(v: &mut serde_json::Value, it: &mut std::vec::IntoIter<(f64, f64)>) {
        match v {
            serde_json::Value::Array(a) => {
                let is_pos = a.len() <= 3
                    && a.first().and_then(serde_json::Value::as_f64).is_some()
                    && a.get(1).and_then(serde_json::Value::as_f64).is_some();
                if is_pos {
                    if let Some((x, y)) = it.next() {
                        a[0] = serde_json::json!(x);
                        a[1] = serde_json::json!(y);
                    }
                    return;
                }
                a.iter_mut().for_each(|c| write(c, it));
            }
            serde_json::Value::Object(o) => {
                for (k, c) in o.iter_mut() {
                    if k == "coordinates" || k == "geometry" || k == "features" || k == "geometries"
                    {
                        write(c, it);
                    }
                }
            }
            _ => {}
        }
    }
    let mut pts = Vec::new();
    collect(v, &mut pts);
    transform(from, to, &mut pts)?;
    let mut it = pts.into_iter();
    write(v, &mut it);
    Ok(())
}

/// The CRS a GeoJSON document declares in its legacy `crs` member, if any.
pub fn geojson_declared(v: &serde_json::Value) -> Option<Result<u16, GisError>> {
    let name = v.get("crs")?.get("properties")?.get("name")?.as_str()?;
    Some(parse_code(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_parse_in_every_common_spelling() {
        for t in [
            "EPSG:31256",
            "epsg:31256",
            "31256",
            "urn:ogc:def:crs:EPSG::31256",
        ] {
            assert_eq!(parse_code(t).ok(), Some(31256), "{t}");
        }
        assert_eq!(parse_code("urn:ogc:def:crs:OGC:1.3:CRS84").ok(), Some(4326));
        assert!(parse_code("EPSG:1").is_err(), "unknown code");
        assert!(parse_code("mercator").is_err());
        assert!(name(31256).is_some_and(|n| n.contains("Austria")));
    }

    #[test]
    fn web_mercator_round_trip_and_known_value() {
        // Stephansdom in Web Mercator (EPSG:3857), from the spherical formula.
        let (lng, lat) = (16.373_819_f64, 48.208_174_f64);
        let x = lng.to_radians() * 6_378_137.0;
        let y = (std::f64::consts::FRAC_PI_4 + lat.to_radians() / 2.0)
            .tan()
            .ln()
            * 6_378_137.0;
        let mut p = [(lng, lat)];
        assert!(transform(4326, 3857, &mut p).is_ok());
        assert!(
            (p[0].0 - x).abs() < 0.01 && (p[0].1 - y).abs() < 0.01,
            "{p:?} vs {x},{y}"
        );
        assert!(transform(3857, 4326, &mut p).is_ok());
        assert!((p[0].0 - lng).abs() < 1e-9 && (p[0].1 - lat).abs() < 1e-9);
    }

    #[test]
    fn austrian_gk_east_lands_in_vienna() {
        // MGI / Austria GK East (EPSG:31256), Stephansdom roughly x 2,000, y 341,000.
        let mut p = [(16.373_819, 48.208_174)];
        assert!(transform(4326, 31256, &mut p).is_ok());
        let (x, y) = p[0];
        assert!(
            x.abs() < 10_000.0 && (y - 341_000.0).abs() < 5_000.0,
            "got {x}, {y}"
        );
        assert!(transform(31256, 4326, &mut p).is_ok());
        assert!(
            (p[0].0 - 16.373_819).abs() < 1e-6 && (p[0].1 - 48.208_174).abs() < 1e-6,
            "{p:?}"
        );
    }

    #[test]
    fn unusable_coordinates_are_errors() {
        let mut p = [(f64::NAN, 48.2)];
        assert!(transform(4326, 3857, &mut p).is_err());
        let mut same = [(2_000.0, 341_000.0)];
        assert!(
            transform(31256, 31256, &mut same).is_ok(),
            "same system is a no-op"
        );
        assert_eq!(same[0], (2_000.0, 341_000.0));
    }

    #[test]
    fn geojson_coordinates_are_transformed_and_declared_crs_read() {
        let mut v = serde_json::json!({
            "type": "FeatureCollection",
            "crs": {"type": "name", "properties": {"name": "urn:ogc:def:crs:EPSG::3857"}},
            "features": [{"type": "Feature", "properties": {"name": "a"},
                "geometry": {"type": "LineString", "coordinates": [[0.0, 0.0], [111319.49, 0.0]]}}]
        });
        assert_eq!(geojson_declared(&v).and_then(Result::ok), Some(3857));
        assert!(transform_geojson(3857, 4326, &mut v).is_ok());
        let c = &v["features"][0]["geometry"]["coordinates"];
        assert!((c[1][0].as_f64().unwrap_or(0.0) - 1.0).abs() < 1e-6, "{c}");
        assert_eq!(
            v["features"][0]["properties"]["name"], "a",
            "properties untouched"
        );
    }
}
