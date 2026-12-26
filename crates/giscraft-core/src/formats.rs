//! One import entry point for every vector format: GeoJSON, CSV, GPX, KML.
//!
//! Everything ends as [`RawFeature`]s in WGS84. GeoJSON and CSV can come in
//! another coordinate system (`crs`, or the GeoJSON's legacy `crs` member) and
//! are transformed (`crate::crs`); GPX and KML are WGS84 by specification.
//! GPX: one feature per waypoint, track segment and route; KML: one per
//! Placemark (and per part of a MultiGeometry). Names, descriptions,
//! elevations, times and KML ExtendedData become attributes.
use crate::error::GisError;
use crate::geometry::Part;
use crate::import::{self, Parsed, RawFeature};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    GeoJson,
    Csv,
    Gpx,
    Kml,
}

impl Format {
    /// From a file extension (case-insensitive).
    pub fn from_extension(ext: &str) -> Option<Self> {
        match ext.to_ascii_lowercase().as_str() {
            "geojson" | "json" => Some(Format::GeoJson),
            "csv" | "txt" => Some(Format::Csv),
            "gpx" => Some(Format::Gpx),
            "kml" => Some(Format::Kml),
            _ => None,
        }
    }

    /// From a name: geojson, csv, gpx, kml.
    pub fn from_name(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "geojson" => Some(Format::GeoJson),
            "csv" => Some(Format::Csv),
            "gpx" => Some(Format::Gpx),
            "kml" => Some(Format::Kml),
            _ => None,
        }
    }
}

/// Parse `text` as `format`. `crs` (EPSG code) is the system the coordinates
/// are in; None means WGS84, or what a GeoJSON declares.
pub fn parse_file(
    text: &str,
    format: Format,
    crs: Option<u16>,
) -> Result<Vec<RawFeature>, GisError> {
    parse_file_report(text, format, crs).map(|p| p.features)
}

/// [`parse_file`] with what was left out, in plain words, for the user.
pub fn parse_file_report(text: &str, format: Format, crs: Option<u16>) -> Result<Parsed, GisError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    match format {
        Format::GeoJson => {
            let mut v: serde_json::Value = serde_json::from_str(text)
                .map_err(|e| GisError::InvalidInput(format!("not JSON: {e}")))?;
            let source = match crs {
                Some(c) => c,
                None => match crate::crs::geojson_declared(&v) {
                    Some(declared) => declared?,
                    None => crate::crs::WGS84,
                },
            };
            if source != crate::crs::WGS84 {
                crate::crs::transform_geojson(source, crate::crs::WGS84, &mut v)?;
            }
            import::parse_geojson_value(&v)
        }
        Format::Csv => match crs.filter(|c| *c != crate::crs::WGS84) {
            None => import::parse_csv_with(text, None, None, &|x, y| Ok((x, y))),
            Some(c) => import::parse_csv_with(text, None, None, &|x, y| {
                let mut p = [(x, y)];
                crate::crs::transform(c, crate::crs::WGS84, &mut p)?;
                Ok(p[0])
            }),
        },
        Format::Gpx | Format::Kml => {
            if let Some(c) = crs.filter(|c| *c != crate::crs::WGS84) {
                return Err(GisError::InvalidInput(format!(
                    "GPX and KML are always WGS84 (EPSG:4326), not EPSG:{c}"
                )));
            }
            let features = if format == Format::Gpx {
                parse_gpx(text)
            } else {
                parse_kml(text)
            }?;
            if features.len() > import::MAX_FEATURES {
                return Err(GisError::InvalidInput(format!(
                    "too many features ({}, cap {}): split the file",
                    features.len(),
                    import::MAX_FEATURES
                )));
            }
            Ok(Parsed {
                features,
                notes: Vec::new(),
            })
        }
    }
}

/// File bytes as text: UTF-8, UTF-16 with a byte order mark (Excel's
/// "Unicode text"), and for CSV also Windows-1252, which older spreadsheets
/// write. The second value tells the user when a guess was made.
pub fn decode_text(bytes: &[u8], format: Format) -> Result<(String, Option<String>), GisError> {
    let utf16 = |le: bool| {
        let units: Vec<u16> = bytes
            .get(2..)
            .unwrap_or_default()
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| {
                if le {
                    u16::from_le_bytes(*p)
                } else {
                    u16::from_be_bytes(*p)
                }
            })
            .collect();
        String::from_utf16(&units)
            .map_err(|_| GisError::InvalidInput("the file is not valid UTF-16 text".to_string()))
    };
    if bytes.starts_with(&[0xff, 0xfe]) {
        return Ok((utf16(true)?, None));
    }
    if bytes.starts_with(&[0xfe, 0xff]) {
        return Ok((utf16(false)?, None));
    }
    match std::str::from_utf8(bytes) {
        Ok(t) => Ok((t.to_string(), None)),
        Err(_) if format == Format::Csv => Ok((
            bytes.iter().map(|b| windows_1252(*b)).collect(),
            Some("the file is not UTF-8; it was read as Windows-1252 (Western European)".into()),
        )),
        Err(e) => Err(GisError::InvalidInput(format!(
            "the file is not UTF-8 text ({e})"
        ))),
    }
}

fn windows_1252(b: u8) -> char {
    const HIGH: [u16; 32] = [
        0x20ac, 0x81, 0x201a, 0x0192, 0x201e, 0x2026, 0x2020, 0x2021, 0x02c6, 0x2030, 0x0160,
        0x2039, 0x0152, 0x8d, 0x017d, 0x8f, 0x90, 0x2018, 0x2019, 0x201c, 0x201d, 0x2022, 0x2013,
        0x2014, 0x02dc, 0x2122, 0x0161, 0x203a, 0x0153, 0x9d, 0x017e, 0x0178,
    ];
    match b {
        0x80..=0x9f => HIGH
            .get(usize::from(b - 0x80))
            .and_then(|u| char::from_u32(u32::from(*u)))
            .unwrap_or(char::REPLACEMENT_CHARACTER),
        _ => char::from(b),
    }
}

/// Layer geometry type for imported features: polygon if any is an area,
/// else line if any is a line, else point.
pub fn geom_type_of(feats: &[RawFeature]) -> &'static str {
    stored_geom_type(feats.iter().map(|f| f.geom_json.as_deref()))
}

/// Layer type from the GeoJSON texts stored with its features.
pub fn stored_geom_type<'a>(geoms: impl Iterator<Item = Option<&'a str>>) -> &'static str {
    let types: Vec<String> = geoms
        .filter_map(|g| serde_json::from_str::<serde_json::Value>(g?).ok())
        .filter_map(|v| v.get("type")?.as_str().map(str::to_string))
        .collect();
    crate::geometry::layer_type(types.iter().map(String::as_str))
}
/// GeoJSON of stored rows in the coordinate system `to` (EPSG). Not WGS84:
/// the legacy `crs` member names the system, so other tools read it right.
pub fn export_geojson_crs(rows: &[import::ExportRow<'_>], to: u16) -> Result<String, GisError> {
    let text = import::export_geojson(rows)?;
    if to == crate::crs::WGS84 {
        return Ok(text);
    }
    let mut v: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| GisError::Protocol(format!("export json: {e}")))?;
    crate::crs::transform_geojson(crate::crs::WGS84, to, &mut v)?;
    v["crs"] = serde_json::json!({"type": "name", "properties": {"name": format!("urn:ogc:def:crs:EPSG::{to}")}});
    Ok(v.to_string())
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

/// What a GPX file cannot hold of these rows, for the user; None when it
/// holds everything.
pub fn gpx_loss(rows: &[import::ExportRow<'_>]) -> Option<String> {
    let kept = ["name", "kind", "elevation", "description"];
    let attrs = rows
        .iter()
        .filter(|r| {
            r.5.and_then(|p| serde_json::from_str::<serde_json::Value>(p).ok())
                .and_then(|v| v.as_object().cloned())
                .is_some_and(|o| o.keys().any(|k| !kept.contains(&k.as_str())))
        })
        .count();
    let areas = rows
        .iter()
        .filter(|r| {
            crate::geometry::feature_parts(r.4, r.2, r.3)
                .iter()
                .any(|p| matches!(p, Part::Poly(_)))
        })
        .count();
    let mut lost = Vec::new();
    if attrs > 0 {
        lost.push(format!("the attributes of {attrs} features are left out"));
    }
    if areas > 0 {
        lost.push(format!("{areas} areas are written as outlines"));
    }
    (!lost.is_empty()).then(|| {
        format!(
            "GPX holds names, places and lines only: {}. GeoJSON or GeoPackage keeps everything",
            lost.join("; ")
        )
    })
}

/// Export stored rows (WGS84) to GPX 1.1 XML: points become `<wpt>` (one per
/// point of a MultiPoint), lines and polygon outlines `<trk>` segments.
pub fn export_gpx(rows: &[import::ExportRow<'_>], creator: &str) -> Result<String, GisError> {
    if rows.is_empty() {
        return Err(GisError::InvalidInput(
            "no features to export to GPX".to_string(),
        ));
    }
    let creator_esc = xml_escape(if creator.trim().is_empty() {
        "giscraft"
    } else {
        creator.trim()
    });
    let mut xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<gpx version=\"1.1\" creator=\"{creator_esc}\" xmlns=\"http://www.topografix.com/GPX/1/1\">\n"
    );
    let element = |tag: &str, text: &str| {
        if text.trim().is_empty() {
            String::new()
        } else {
            format!("    <{tag}>{}</{tag}>\n", xml_escape(text.trim()))
        }
    };
    let mut written = 0usize;
    for (name, kind, lng, lat, geom_json, props) in rows {
        let props: serde_json::Value = props
            .and_then(|p| serde_json::from_str(p).ok())
            .unwrap_or_default();
        let (mut points, mut tracks) = (Vec::new(), Vec::new());
        for part in crate::geometry::feature_parts(*geom_json, *lng, *lat) {
            match part {
                Part::Point(x, y) if in_range((x, y)) => points.push((x, y)),
                Part::Point(..) => {}
                Part::Line(l) => tracks.push(l),
                Part::Poly(rings) => tracks.extend(rings),
            }
        }
        for (x, y) in &points {
            xml.push_str(&format!("  <wpt lat=\"{y:.7}\" lon=\"{x:.7}\">\n"));
            if let Some(e) = props.get("elevation").and_then(|e| e.as_f64()) {
                xml.push_str(&format!("    <ele>{e}</ele>\n"));
            }
            xml.push_str(&element("name", name));
            let desc = props.get("description").and_then(|d| d.as_str());
            xml.push_str(&element("desc", desc.unwrap_or_default()));
            xml.push_str(&element("type", kind));
            xml.push_str("  </wpt>\n");
        }
        if !tracks.is_empty() {
            xml.push_str("  <trk>\n");
            xml.push_str(&element("name", name));
            xml.push_str(&element("type", kind));
            for seg in &tracks {
                xml.push_str("    <trkseg>\n");
                for (x, y) in seg {
                    xml.push_str(&format!("      <trkpt lat=\"{y:.7}\" lon=\"{x:.7}\"/>\n"));
                }
                xml.push_str("    </trkseg>\n");
            }
            xml.push_str("  </trk>\n");
        }
        if !points.is_empty() || !tracks.is_empty() {
            written += 1;
        }
    }
    if written == 0 {
        return Err(GisError::InvalidInput(
            "no valid WGS84 features to export to GPX".to_string(),
        ));
    }
    xml.push_str("</gpx>\n");
    Ok(xml)
}

fn centroid(pts: &[(f64, f64)]) -> (f64, f64) {
    let n = pts.len().max(1) as f64;
    let (sx, sy) = pts.iter().fold((0.0, 0.0), |a, p| (a.0 + p.0, a.1 + p.1));
    (sx / n, sy / n)
}

fn in_range(p: (f64, f64)) -> bool {
    p.0.is_finite() && p.1.is_finite() && p.0.abs() <= 180.0 && p.1.abs() <= 90.0
}

fn line_feature(
    name: String,
    pts: &[(f64, f64)],
    closed: bool,
    props: serde_json::Map<String, serde_json::Value>,
) -> Option<RawFeature> {
    let pts: Vec<(f64, f64)> = pts.iter().copied().filter(|p| in_range(*p)).collect();
    if pts.len() < 2 {
        return None;
    }
    let coords: Vec<serde_json::Value> =
        pts.iter().map(|(x, y)| serde_json::json!([x, y])).collect();
    let polygon = closed && pts.len() >= 4 && pts.first() == pts.last();
    let geom = if polygon {
        serde_json::json!({"type": "Polygon", "coordinates": [coords]})
    } else {
        serde_json::json!({"type": "LineString", "coordinates": coords})
    };
    let (lng, lat) = centroid(&pts);
    Some(RawFeature {
        props: (!props.is_empty()).then(|| serde_json::Value::Object(props).to_string()),
        name,
        kind: if polygon { "polygon" } else { "way" }.to_string(),
        lng,
        lat,
        geom_json: Some(geom.to_string()),
    })
}

fn point_feature(
    name: String,
    p: (f64, f64),
    props: serde_json::Map<String, serde_json::Value>,
) -> Option<RawFeature> {
    in_range(p).then(|| RawFeature {
        props: (!props.is_empty()).then(|| serde_json::Value::Object(props).to_string()),
        name,
        kind: "point".to_string(),
        lng: p.0,
        lat: p.1,
        geom_json: None,
    })
}

fn put(
    m: &mut serde_json::Map<String, serde_json::Value>,
    k: &str,
    v: Option<impl Into<serde_json::Value>>,
) {
    if let Some(v) = v {
        m.insert(k.to_string(), v.into());
    }
}

/// GPX 1.0/1.1: waypoints, tracks (one feature per segment) and routes.
pub fn parse_gpx(text: &str) -> Result<Vec<RawFeature>, GisError> {
    let g =
        gpx::read(text.as_bytes()).map_err(|e| GisError::InvalidInput(format!("not GPX: {e}")))?;
    let mut out = Vec::new();
    for (i, w) in g.waypoints.iter().enumerate() {
        let p = w.point();
        let mut m = serde_json::Map::new();
        put(&mut m, "elevation", w.elevation);
        put(&mut m, "time", w.time.and_then(|t| t.format().ok()));
        put(&mut m, "description", w.description.clone());
        put(&mut m, "type", w.type_.clone());
        let name = w
            .name
            .clone()
            .unwrap_or_else(|| format!("waypoint {}", i + 1));
        let kind = w.type_.clone().filter(|t| !t.trim().is_empty());
        out.extend(point_feature(name, (p.x(), p.y()), m).map(|f| RawFeature {
            kind: kind.unwrap_or(f.kind),
            ..f
        }));
    }
    let track_props = |pts: &[gpx::Waypoint], desc: Option<String>, ty: Option<String>| {
        let mut m = serde_json::Map::new();
        put(&mut m, "description", desc);
        put(&mut m, "type", ty);
        m.insert("points".to_string(), serde_json::json!(pts.len()));
        let ele: Vec<f64> = pts.iter().filter_map(|w| w.elevation).collect();
        if !ele.is_empty() {
            let lo = ele.iter().copied().fold(f64::INFINITY, f64::min);
            let hi = ele.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            m.insert("ele_min".to_string(), serde_json::json!(lo));
            m.insert("ele_max".to_string(), serde_json::json!(hi));
        }
        put(
            &mut m,
            "start",
            pts.first()
                .and_then(|w| w.time)
                .and_then(|t| t.format().ok()),
        );
        put(
            &mut m,
            "end",
            pts.last()
                .and_then(|w| w.time)
                .and_then(|t| t.format().ok()),
        );
        m
    };
    for (ti, t) in g.tracks.iter().enumerate() {
        let base = t
            .name
            .clone()
            .unwrap_or_else(|| format!("track {}", ti + 1));
        let many = t.segments.len() > 1;
        for (si, seg) in t.segments.iter().enumerate() {
            let pts: Vec<(f64, f64)> = seg
                .points
                .iter()
                .map(|w| (w.point().x(), w.point().y()))
                .collect();
            let name = if many {
                format!("{base} (segment {})", si + 1)
            } else {
                base.clone()
            };
            out.extend(line_feature(
                name,
                &pts,
                false,
                track_props(&seg.points, t.description.clone(), t.type_.clone()),
            ));
        }
    }
    for (ri, r) in g.routes.iter().enumerate() {
        let pts: Vec<(f64, f64)> = r
            .points
            .iter()
            .map(|w| (w.point().x(), w.point().y()))
            .collect();
        let name = r
            .name
            .clone()
            .unwrap_or_else(|| format!("route {}", ri + 1));
        out.extend(line_feature(
            name,
            &pts,
            false,
            track_props(&r.points, r.description.clone(), r.type_.clone()),
        ));
    }
    if out.is_empty() {
        return Err(GisError::InvalidInput(
            "GPX has no waypoints, tracks or routes with coordinates".to_string(),
        ));
    }
    Ok(out)
}

/// ExtendedData `<Data name="k"><value>v</value></Data>` and SchemaData
/// `<SimpleData name="k">v</SimpleData>` as attributes.
fn extended_data(
    children: &[kml::types::Element],
    m: &mut serde_json::Map<String, serde_json::Value>,
) {
    for c in children {
        match c.name.as_str() {
            "ExtendedData" | "SchemaData" => extended_data(&c.children, m),
            "Data" => {
                let value = c
                    .children
                    .iter()
                    .find(|v| v.name == "value")
                    .and_then(|v| v.content.clone());
                if let (Some(k), Some(v)) = (c.attrs.get("name"), value) {
                    m.insert(k.clone(), serde_json::json!(v));
                }
            }
            "SimpleData" => {
                if let (Some(k), Some(v)) = (c.attrs.get("name"), c.content.clone()) {
                    m.insert(k.clone(), serde_json::json!(v));
                }
            }
            _ => {}
        }
    }
}

fn kml_geometry(
    name: &str,
    g: &kml::types::Geometry,
    props: &serde_json::Map<String, serde_json::Value>,
    out: &mut Vec<RawFeature>,
) {
    use kml::types::Geometry as G;
    let xy = |c: &kml::types::Coord| (c.x, c.y);
    match g {
        G::Point(p) => {
            let mut props = props.clone();
            put(&mut props, "altitude", p.coord.z.filter(|z| *z != 0.0));
            out.extend(point_feature(name.to_string(), xy(&p.coord), props));
        }
        G::LineString(l) => {
            let pts: Vec<_> = l.coords.iter().map(xy).collect();
            out.extend(line_feature(name.to_string(), &pts, false, props.clone()));
        }
        G::LinearRing(r) => {
            let pts: Vec<_> = r.coords.iter().map(xy).collect();
            out.extend(line_feature(name.to_string(), &pts, true, props.clone()));
        }
        G::Polygon(p) => {
            let pts: Vec<_> = p.outer.coords.iter().map(xy).collect();
            let mut area = line_feature(name.to_string(), &pts, true, props.clone());
            let holes = p.inner.iter().map(|r| {
                let pts = r.coords.iter().filter(|c| in_range(xy(c)));
                pts.map(|c| serde_json::json!([c.x, c.y])).collect()
            });
            let holes: Vec<Vec<serde_json::Value>> =
                holes.filter(|h: &Vec<_>| h.len() >= 3).collect();
            if let Some(f) = area.as_mut().filter(|_| !holes.is_empty()) {
                let geom = f.geom_json.as_deref().unwrap_or("null");
                let mut geom: serde_json::Value =
                    serde_json::from_str(geom).unwrap_or(serde_json::Value::Null);
                if let Some(rings) = geom.get_mut("coordinates").and_then(|c| c.as_array_mut()) {
                    rings.extend(holes.into_iter().map(serde_json::Value::Array));
                }
                f.geom_json = Some(geom.to_string());
            }
            out.extend(area);
        }
        G::MultiGeometry(m) => {
            for (i, part) in m.geometries.iter().enumerate() {
                kml_geometry(&format!("{name} (part {})", i + 1), part, props, out);
            }
        }
        _ => {}
    }
}

fn kml_walk(k: &kml::Kml, folder: Option<&str>, out: &mut Vec<RawFeature>, counter: &mut usize) {
    match k {
        kml::Kml::KmlDocument(d) => d
            .elements
            .iter()
            .for_each(|e| kml_walk(e, folder, out, counter)),
        kml::Kml::Document { elements, .. } => elements
            .iter()
            .for_each(|e| kml_walk(e, folder, out, counter)),
        kml::Kml::Folder(f) => {
            let name = f.name.as_deref().or(folder);
            f.elements
                .iter()
                .for_each(|e| kml_walk(e, name, out, counter));
        }
        kml::Kml::Placemark(p) => {
            *counter += 1;
            let mut m = serde_json::Map::new();
            put(&mut m, "description", p.description.clone());
            put(&mut m, "folder", folder.map(str::to_string));
            extended_data(&p.children, &mut m);
            let name = p
                .name
                .clone()
                .unwrap_or_else(|| format!("placemark {counter}"));
            if let Some(g) = &p.geometry {
                kml_geometry(&name, g, &m, out);
            }
        }
        _ => {}
    }
}

/// KML 2.2: Placemarks with Point, LineString, LinearRing, Polygon and
/// MultiGeometry, in Documents and Folders. KMZ (zipped) is not read.
pub fn parse_kml(text: &str) -> Result<Vec<RawFeature>, GisError> {
    let k: kml::Kml = text
        .parse()
        .map_err(|e: kml::Error| GisError::InvalidInput(format!("not KML: {e}")))?;
    let mut out = Vec::new();
    let mut n = 0;
    kml_walk(&k, None, &mut out, &mut n);
    if out.is_empty() {
        return Err(GisError::InvalidInput(
            "KML has no placemarks with coordinates".to_string(),
        ));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GPX: &str = r#"<?xml version="1.0"?>
<gpx version="1.1" creator="test" xmlns="http://www.topografix.com/GPX/1/1">
  <wpt lat="48.2082" lon="16.3738"><ele>171</ele><name>Stephansdom</name><desc>Cathedral</desc></wpt>
  <trk><name>Ring walk</name>
    <trkseg>
      <trkpt lat="48.2000" lon="16.3600"><ele>170</ele><time>2026-12-05T09:00:00Z</time></trkpt>
      <trkpt lat="48.2050" lon="16.3650"><ele>175</ele></trkpt>
      <trkpt lat="48.2100" lon="16.3700"><ele>180</ele><time>2026-12-05T09:20:00Z</time></trkpt>
    </trkseg>
  </trk>
</gpx>"#;

    const KML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<kml xmlns="http://www.opengis.net/kml/2.2"><Document><Folder><name>Museums</name>
  <Placemark><name>KHM</name><description>Art history</description>
    <ExtendedData><Data name="rooms"><value>91</value></Data></ExtendedData>
    <Point><coordinates>16.3617,48.2038,0</coordinates></Point></Placemark>
  <Placemark><name>Block</name><Polygon><outerBoundaryIs><LinearRing><coordinates>
    16.36,48.20 16.37,48.20 16.37,48.21 16.36,48.20
  </coordinates></LinearRing></outerBoundaryIs></Polygon></Placemark>
  <Placemark><name>Two</name><MultiGeometry>
    <Point><coordinates>16.1,48.1</coordinates></Point>
    <LineString><coordinates>16.1,48.1 16.2,48.2</coordinates></LineString>
  </MultiGeometry></Placemark>
</Folder></Document></kml>"#;

    fn props(f: &RawFeature) -> serde_json::Value {
        serde_json::from_str(f.props.as_deref().unwrap_or("{}")).unwrap_or_default()
    }

    #[test]
    fn gpx_waypoints_and_tracks() -> Result<(), GisError> {
        let f = parse_gpx(GPX)?;
        assert_eq!(f.len(), 2);
        assert_eq!(
            (f[0].name.as_str(), f[0].lng, f[0].lat),
            ("Stephansdom", 16.3738, 48.2082)
        );
        assert_eq!(props(&f[0])["elevation"], 171.0);
        assert_eq!(props(&f[0])["description"], "Cathedral");
        assert_eq!(f[1].name, "Ring walk");
        assert!(f[1]
            .geom_json
            .as_deref()
            .is_some_and(|g| g.contains("LineString")));
        let t = props(&f[1]);
        assert_eq!(
            (
                t["points"].as_u64(),
                t["ele_min"].as_f64(),
                t["ele_max"].as_f64()
            ),
            (Some(3), Some(170.0), Some(180.0))
        );
        assert!(t["start"]
            .as_str()
            .is_some_and(|s| s.starts_with("2026-12-05T09:00")));
        assert!(parse_gpx("<gpx/>").is_err());
        assert!(parse_gpx("not xml").is_err());
        Ok(())
    }

    #[test]
    fn kml_placemarks_folders_and_extended_data() -> Result<(), GisError> {
        let f = parse_kml(KML)?;
        let names: Vec<&str> = f.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(names, ["KHM", "Block", "Two (part 1)", "Two (part 2)"]);
        let khm = props(&f[0]);
        assert_eq!(khm["rooms"], "91");
        assert_eq!(khm["folder"], "Museums");
        assert_eq!(khm["description"], "Art history");
        assert!(f[1]
            .geom_json
            .as_deref()
            .is_some_and(|g| g.contains("Polygon")));
        assert!(parse_kml("<kml/>").is_err());
        Ok(())
    }

    #[test]
    fn crs_on_import_csv_and_geojson() -> Result<(), GisError> {
        // Stephansdom in MGI / Austria GK East.
        let mut gk = [(16.373_819, 48.208_174)];
        crate::crs::transform(4326, 31256, &mut gk)?;
        let csv = format!("name,x,y\nDom,{},{}\n", gk[0].0, gk[0].1);
        let f = parse_file(&csv, Format::Csv, Some(31256))?;
        assert!(
            (f[0].lng - 16.373_819).abs() < 1e-6 && (f[0].lat - 48.208_174).abs() < 1e-6,
            "{f:?}"
        );
        let e = parse_file(&csv, Format::Csv, None)
            .err()
            .map(|e| e.to_string())
            .unwrap_or_default();
        assert!(
            e.contains("EPSG"),
            "projected CSV without crs says what to do: {e}"
        );
        let gj = format!(
            r#"{{"type":"FeatureCollection","crs":{{"type":"name","properties":{{"name":"urn:ogc:def:crs:EPSG::31256"}}}},"features":[{{"type":"Feature","properties":{{"name":"Dom"}},"geometry":{{"type":"Point","coordinates":[{},{}]}}}}]}}"#,
            gk[0].0, gk[0].1
        );
        let g = parse_file(&gj, Format::GeoJson, None)?;
        assert!(
            (g[0].lng - 16.373_819).abs() < 1e-6,
            "declared crs used: {g:?}"
        );
        assert!(
            parse_file(GPX, Format::Gpx, Some(31256)).is_err(),
            "GPX is always WGS84"
        );
        assert_eq!(Format::from_extension("KML"), Some(Format::Kml));
        // Export to GK East and back through the import: same place.
        let out = export_geojson_crs(
            &[("Dom", "point", 16.373_819, 48.208_174, None, None)],
            31256,
        )?;
        assert!(out.contains("EPSG::31256"));
        let back = parse_file(&out, Format::GeoJson, None)?;
        assert!((back[0].lng - 16.373_819).abs() < 1e-6 && (back[0].lat - 48.208_174).abs() < 1e-6);
        assert_eq!(geom_type_of(&back), "point");
        Ok(())
    }

    #[test]
    fn export_gpx_roundtrips_points_and_lines() -> Result<(), GisError> {
        let line = r#"{"type":"LineString","coordinates":[[16.36,48.20],[16.37,48.21]]}"#;
        let gpx = export_gpx(
            &[
                ("Cafe & Co", "cafe", 16.373_819, 48.208_174, None, None),
                ("Ring Walk", "way", 16.365, 48.205, Some(line), None),
            ],
            "giscraft",
        )?;
        assert!(gpx.contains("Cafe &amp; Co"));
        assert!(gpx.contains("<wpt "));
        assert!(gpx.contains("<trkseg>"));
        let parsed = parse_gpx(&gpx)?;
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].name, "Cafe & Co");
        assert!((parsed[0].lng - 16.373_819).abs() < 1e-6);
        assert_eq!(parsed[1].name, "Ring Walk");
        assert!(parsed[1].geom_json.is_some());
        assert!(export_gpx(&[], "giscraft").is_err());
        Ok(())
    }
}
