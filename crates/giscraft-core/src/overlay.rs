//! Overlay and buffer on any geometry (`geo`): buffer lines and polygons in
//! metres, clip a layer by another layer's polygons, dissolve polygons
//! (optionally by attribute).
//!
//! Buffers run in the UTM zone of the input's centre (EPSG:326xx / 327xx via
//! `crate::crs`), so distances are metres, not degrees. Clip and dissolve are
//! topological and run on lng/lat directly. Attributes are carried to every
//! output part; multi-part results become one feature per part (the canvas
//! draws Polygon and LineString). Polygon holes are kept in the geometry.
use crate::error::GisError;
use crate::import::RawFeature;
use geo::{
    BooleanOps, Buffer, Contains, Coord, Geometry, LineString, MultiLineString, MultiPoint,
    MultiPolygon, Point, Polygon,
};

/// UTM zone EPSG code for a point (north 326xx, south 327xx).
pub fn utm_code(lng: f64, lat: f64) -> u16 {
    let zone = (((lng + 180.0) / 6.0).floor() as i32).clamp(0, 59) as u16 + 1;
    if lat >= 0.0 {
        32600 + zone
    } else {
        32700 + zone
    }
}

fn ring(v: &serde_json::Value) -> Option<LineString<f64>> {
    let pts: Vec<Coord<f64>> = v
        .as_array()?
        .iter()
        .filter_map(|p| {
            let p = p.as_array()?;
            Some(Coord {
                x: p.first()?.as_f64()?,
                y: p.get(1)?.as_f64()?,
            })
        })
        .collect();
    (pts.len() >= 2).then(|| LineString::new(pts))
}

fn polygon(c: &serde_json::Value) -> Option<Polygon<f64>> {
    let rings = c.as_array()?;
    let outer = ring(rings.first()?)?;
    let holes = rings.iter().skip(1).filter_map(ring).collect();
    Some(Polygon::new(outer, holes))
}

fn point(c: &serde_json::Value) -> Option<Point<f64>> {
    Some(Point::new(c.get(0)?.as_f64()?, c.get(1)?.as_f64()?))
}

/// A feature as a `geo` geometry (points, lines, areas with holes, and the
/// Multi* forms of each).
pub fn to_geometry(f: &RawFeature) -> Option<Geometry<f64>> {
    let Some(raw) = f.geom_json.as_deref() else {
        return Some(Geometry::Point(Point::new(f.lng, f.lat)));
    };
    let v: serde_json::Value = serde_json::from_str(raw).ok()?;
    let c = v.get("coordinates")?;
    let each = || c.as_array().into_iter().flatten();
    match v.get("type")?.as_str()? {
        "Point" => point(c).map(Geometry::Point),
        "LineString" => ring(c).map(Geometry::LineString),
        "Polygon" => polygon(c).map(Geometry::Polygon),
        "MultiPoint" => Some(Geometry::MultiPoint(MultiPoint::new(
            each().filter_map(point).collect(),
        ))),
        "MultiLineString" => Some(Geometry::MultiLineString(MultiLineString::new(
            each().filter_map(ring).collect(),
        ))),
        "MultiPolygon" => Some(Geometry::MultiPolygon(MultiPolygon::new(
            each().filter_map(polygon).collect(),
        ))),
        _ => None,
    }
}

fn coords_json(ls: &LineString<f64>) -> serde_json::Value {
    serde_json::Value::Array(ls.coords().map(|c| serde_json::json!([c.x, c.y])).collect())
}

fn polygon_feature(name: &str, p: &Polygon<f64>, props: Option<String>) -> Option<RawFeature> {
    if p.exterior().0.len() < 4 {
        return None;
    }
    let mut rings = vec![coords_json(p.exterior())];
    rings.extend(p.interiors().iter().map(coords_json));
    let n = p.exterior().0.len() as f64;
    let (sx, sy) = p
        .exterior()
        .coords()
        .fold((0.0, 0.0), |a, c| (a.0 + c.x, a.1 + c.y));
    Some(RawFeature {
        name: name.to_string(),
        kind: "polygon".to_string(),
        lng: sx / n,
        lat: sy / n,
        geom_json: Some(serde_json::json!({"type": "Polygon", "coordinates": rings}).to_string()),
        props,
    })
}

fn line_feature(name: &str, l: &LineString<f64>, props: Option<String>) -> Option<RawFeature> {
    if l.0.len() < 2 {
        return None;
    }
    let n = l.0.len() as f64;
    let (sx, sy) = l.coords().fold((0.0, 0.0), |a, c| (a.0 + c.x, a.1 + c.y));
    Some(RawFeature {
        name: name.to_string(),
        kind: "way".to_string(),
        lng: sx / n,
        lat: sy / n,
        geom_json: Some(
            serde_json::json!({"type": "LineString", "coordinates": coords_json(l)}).to_string(),
        ),
        props,
    })
}

fn parts(name: &str, mp: &MultiPolygon<f64>, props: &Option<String>) -> Vec<RawFeature> {
    let many = mp.0.len() > 1;
    mp.0.iter()
        .enumerate()
        .filter_map(|(i, p)| {
            let n = if many {
                format!("{name} ({})", i + 1)
            } else {
                name.to_string()
            };
            polygon_feature(&n, p, props.clone())
        })
        .collect()
}

fn reproject(g: &mut Geometry<f64>, from: u16, to: u16) -> Result<(), GisError> {
    use geo::CoordsIter;
    let mut pts: Vec<(f64, f64)> = g.coords_iter().map(|c| (c.x, c.y)).collect();
    crate::crs::transform(from, to, &mut pts)?;
    let it = std::cell::RefCell::new(pts.into_iter());
    let lost = std::cell::Cell::new(false);
    use geo::MapCoordsInPlace;
    g.map_coords_in_place(|c| match it.borrow_mut().next() {
        Some((x, y)) => Coord { x, y },
        None => {
            lost.set(true);
            c
        }
    });
    if lost.get() {
        return Err(GisError::Protocol(
            "reprojection lost coordinates".to_string(),
        ));
    }
    Ok(())
}

/// Buffer every feature by `meters` (lines and polygons too; negative
/// shrinks polygons). Result: polygons, one feature per part.
pub fn buffer_any(features: &[RawFeature], meters: f64) -> Result<Vec<RawFeature>, GisError> {
    if !meters.is_finite() || meters == 0.0 || meters.abs() > 1_000_000.0 {
        return Err(GisError::InvalidInput(
            "buffer distance must be non-zero, at most 1000 km".to_string(),
        ));
    }
    if features.is_empty() {
        return Err(GisError::InvalidInput("no features to buffer".to_string()));
    };
    let (cx, cy) = features
        .iter()
        .fold((0.0, 0.0), |a, f| (a.0 + f.lng, a.1 + f.lat));
    let n = features.len() as f64;
    let utm = utm_code(cx / n, cy / n);
    let mut out = Vec::new();
    for f in features {
        let Some(mut g) = to_geometry(f) else {
            continue;
        };
        reproject(&mut g, crate::crs::WGS84, utm)?;
        let mut buffered = Geometry::MultiPolygon(g.buffer(meters));
        reproject(&mut buffered, utm, crate::crs::WGS84)?;
        if let Geometry::MultiPolygon(mp) = buffered {
            out.extend(parts(&f.name, &mp, &f.props));
        }
    }
    if out.is_empty() {
        return Err(GisError::InvalidInput(
            "buffer produced nothing (a negative buffer can erase polygons)".to_string(),
        ));
    }
    Ok(out)
}

/// Buffer a layer of any geometry: points become geodesic circles
/// (`segments` vertices), lines and polygons are buffered in metres.
pub fn buffer_layer(
    features: &[RawFeature],
    meters: f64,
    segments: usize,
) -> Result<Vec<RawFeature>, GisError> {
    let is_point = |f: &RawFeature| matches!(to_geometry(f), Some(Geometry::Point(_)));
    let (points, shapes): (Vec<RawFeature>, Vec<RawFeature>) =
        features.iter().cloned().partition(is_point);
    let mut out = Vec::new();
    if !points.is_empty() {
        out.extend(crate::processing::buffer_features(
            &points, meters, segments,
        )?);
    }
    if !shapes.is_empty() {
        out.extend(buffer_any(&shapes, meters)?);
    }
    Ok(out)
}

/// The polygons of a geometry; none for points and lines.
fn areas(g: Geometry<f64>) -> Vec<Polygon<f64>> {
    match g {
        Geometry::Polygon(p) => vec![p],
        Geometry::MultiPolygon(mp) => mp.0,
        _ => Vec::new(),
    }
}

fn clip_area(clip: &[RawFeature]) -> Result<MultiPolygon<f64>, GisError> {
    let polys: Vec<Polygon<f64>> = clip
        .iter()
        .filter_map(to_geometry)
        .flat_map(areas)
        .collect();
    if polys.is_empty() {
        return Err(GisError::InvalidInput(
            "the clip layer has no polygons".to_string(),
        ));
    }
    Ok(geo::unary_union(polys.iter()))
}

/// Keep the parts of `features` inside the polygons of `clip` (or outside,
/// with `invert`). Points are kept or dropped whole.
pub fn clip(
    features: &[RawFeature],
    clip: &[RawFeature],
    invert: bool,
) -> Result<Vec<RawFeature>, GisError> {
    let area = clip_area(clip)?;
    let mut out = Vec::new();
    for f in features {
        match to_geometry(f) {
            Some(Geometry::Point(p)) => {
                if area.contains(&p) != invert {
                    out.push(f.clone());
                }
            }
            Some(Geometry::MultiPoint(mp)) => {
                let kept: Vec<_> =
                    mp.0.iter()
                        .filter(|p| area.contains(*p) != invert)
                        .map(|p| serde_json::json!([p.x(), p.y()]))
                        .collect();
                let n = kept.len() as f64;
                let mean = |i: usize| {
                    let at = |c: &serde_json::Value| c.get(i).and_then(|v| v.as_f64());
                    kept.iter().filter_map(at).sum::<f64>() / n
                };
                if !kept.is_empty() {
                    out.push(RawFeature {
                        lng: mean(0),
                        lat: mean(1),
                        geom_json: Some(
                            serde_json::json!({"type": "MultiPoint", "coordinates": kept})
                                .to_string(),
                        ),
                        ..f.clone()
                    });
                }
            }
            Some(g @ (Geometry::LineString(_) | Geometry::MultiLineString(_))) => {
                let lines = match g {
                    Geometry::LineString(l) => MultiLineString::new(vec![l]),
                    Geometry::MultiLineString(m) => m,
                    _ => continue,
                };
                let kept = area.clip(&lines, invert);
                let many = kept.0.len() > 1;
                for (i, part) in kept.0.iter().enumerate() {
                    let n = if many {
                        format!("{} ({})", f.name, i + 1)
                    } else {
                        f.name.clone()
                    };
                    out.extend(line_feature(&n, part, f.props.clone()));
                }
            }
            Some(g @ (Geometry::Polygon(_) | Geometry::MultiPolygon(_))) => {
                let p = MultiPolygon::new(areas(g));
                let kept = if invert {
                    p.difference(&area)
                } else {
                    p.intersection(&area)
                };
                out.extend(parts(&f.name, &kept, &f.props));
            }
            _ => {}
        }
    }
    Ok(out)
}

/// Merge polygons into one area, or one per value of `by_field`. Returns the
/// dissolved polygons and how many non-polygon features were left out.
pub fn dissolve(
    features: &[RawFeature],
    by_field: Option<&str>,
) -> Result<(Vec<RawFeature>, usize), GisError> {
    // Per value: how many features, and all their polygons.
    let mut groups: std::collections::BTreeMap<String, (usize, Vec<Polygon<f64>>)> =
        std::collections::BTreeMap::new();
    let mut skipped = 0;
    for f in features {
        let polys = to_geometry(f).map(areas).unwrap_or_default();
        if polys.is_empty() {
            skipped += 1;
            continue;
        }
        let key = match by_field {
            Some(k) => crate::classify::attr_map(f.props.as_deref())
                .get(k)
                .map(crate::classify::attr_display)
                .unwrap_or_else(|| "(no value)".to_string()),
            None => String::new(),
        };
        let group = groups.entry(key).or_default();
        group.0 += 1;
        group.1.extend(polys);
    }
    if groups.is_empty() {
        return Err(GisError::InvalidInput(
            "no polygons to dissolve".to_string(),
        ));
    }
    let mut out = Vec::new();
    for (key, (count, polys)) in groups {
        let merged = geo::unary_union(polys.iter());
        let mut props = serde_json::Map::new();
        props.insert("features".to_string(), serde_json::json!(count));
        let name = match by_field {
            Some(k) => {
                props.insert(k.to_string(), serde_json::json!(key));
                key.clone()
            }
            None => "dissolved".to_string(),
        };
        let props = Some(serde_json::Value::Object(props).to_string());
        out.extend(parts(&name, &merged, &props));
    }
    Ok((out, skipped))
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::Area;

    fn square(name: &str, x0: f64, y0: f64, d: f64, props: Option<&str>) -> RawFeature {
        let ring = serde_json::json!([
            [x0, y0],
            [x0 + d, y0],
            [x0 + d, y0 + d],
            [x0, y0 + d],
            [x0, y0]
        ]);
        RawFeature {
            name: name.into(),
            kind: "polygon".into(),
            lng: x0 + d / 2.0,
            lat: y0 + d / 2.0,
            geom_json: Some(
                serde_json::json!({"type": "Polygon", "coordinates": [ring]}).to_string(),
            ),
            props: props.map(str::to_string),
        }
    }

    fn line(name: &str, pts: &[(f64, f64)]) -> RawFeature {
        let c: Vec<_> = pts.iter().map(|(x, y)| serde_json::json!([x, y])).collect();
        RawFeature {
            name: name.into(),
            kind: "way".into(),
            lng: pts[0].0,
            lat: pts[0].1,
            geom_json: Some(
                serde_json::json!({"type": "LineString", "coordinates": c}).to_string(),
            ),
            props: Some(r#"{"highway":"primary"}"#.into()),
        }
    }

    fn poly(f: &RawFeature) -> Polygon<f64> {
        match to_geometry(f) {
            Some(Geometry::Polygon(p)) => p,
            _ => Polygon::new(LineString::new(vec![]), vec![]),
        }
    }

    #[test]
    fn utm_zones() {
        assert_eq!(utm_code(16.37, 48.2), 32633, "Vienna is 33N");
        assert_eq!(utm_code(139.7, 35.7), 32654, "Tokyo is 54N");
        assert_eq!(utm_code(-58.4, -34.6), 32721, "Buenos Aires is 21S");
    }

    #[test]
    fn a_line_buffer_has_the_right_area_and_keeps_attributes() -> Result<(), GisError> {
        // A 1 km east-west line in Vienna, buffered by 50 m: about
        // 1000 x 100 + pi * 50^2 = 107,854 m^2.
        let mut end = [(16.37, 48.2)];
        crate::crs::transform(4326, 32633, &mut end)?;
        end[0].0 += 1000.0;
        crate::crs::transform(32633, 4326, &mut end)?;
        let out = buffer_any(&[line("Ring", &[(16.37, 48.2), end[0]])], 50.0)?;
        assert_eq!(out.len(), 1);
        let mut g = Geometry::Polygon(poly(&out[0]));
        reproject(&mut g, 4326, 32633)?;
        let area = g.unsigned_area();
        assert!((area - 107_854.0).abs() < 1_500.0, "area {area}");
        assert!(out[0]
            .props
            .as_deref()
            .is_some_and(|p| p.contains("primary")));
        Ok(())
    }

    #[test]
    fn clip_cuts_lines_keeps_points_inside_and_intersects_polygons() -> Result<(), GisError> {
        let area = [square("box", 16.0, 48.0, 1.0, None)];
        let feats = vec![
            line("road", &[(15.5, 48.5), (16.5, 48.5)]),
            RawFeature {
                name: "in".into(),
                kind: "point".into(),
                lng: 16.5,
                lat: 48.5,
                geom_json: None,
                props: None,
            },
            RawFeature {
                name: "out".into(),
                kind: "point".into(),
                lng: 15.0,
                lat: 48.5,
                geom_json: None,
                props: None,
            },
            square("half", 16.5, 48.5, 1.0, Some(r#"{"zone":"A"}"#)),
        ];
        let inside = clip(&feats, &area, false)?;
        let names: Vec<&str> = inside.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["road", "in", "half"]);
        let a = poly(&inside[2]).unsigned_area();
        assert!(
            (a - 0.25).abs() < 1e-9,
            "a quarter of the square overlaps: {a}"
        );
        assert!(inside[2]
            .props
            .as_deref()
            .is_some_and(|p| p.contains("zone")));
        let outside = clip(&feats, &area, true)?;
        assert!(outside.iter().any(|f| f.name == "out") && !outside.iter().any(|f| f.name == "in"));
        assert!(
            clip(&feats, &[feats[1].clone()], false).is_err(),
            "points are no clip area"
        );
        Ok(())
    }

    #[test]
    fn dissolve_merges_and_groups_by_attribute() -> Result<(), GisError> {
        let feats = vec![
            square("a", 0.0, 0.0, 1.0, Some(r#"{"district":"1"}"#)),
            square("b", 1.0, 0.0, 1.0, Some(r#"{"district":"1"}"#)),
            square("c", 5.0, 0.0, 1.0, Some(r#"{"district":"2"}"#)),
            line("x", &[(0.0, 0.0), (1.0, 1.0)]),
        ];
        let (all, skipped) = dissolve(&feats, None)?;
        assert_eq!(skipped, 1, "the line is not dissolved");
        assert_eq!(
            all.len(),
            2,
            "touching squares merge, the far one stays apart"
        );
        let (by, _) = dissolve(&feats, Some("district"))?;
        assert_eq!(by.len(), 2);
        let d1 = by
            .iter()
            .find(|f| f.name == "1")
            .map(poly)
            .map(|p| p.unsigned_area());
        assert!(d1.is_some_and(|a| (a - 2.0).abs() < 1e-9), "{d1:?}");
        assert!(by[0]
            .props
            .as_deref()
            .is_some_and(|p| p.contains("\"features\":2")));
        Ok(())
    }
}
