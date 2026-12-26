//! Import and export: nothing is lost without a word, and every file GISCraft
//! writes opens again with the same features.
use giscraft_core::error::GisError;
use giscraft_core::formats::{self, Format};
use giscraft_core::import::{export_geojson, parse_csv, parse_geojson, ExportRow, RawFeature};
use giscraft_core::{gpkg, overlay, render};
use serde_json::{json, Value};
use std::io::Write;

fn temp(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("giscraft-it-{}-{name}", std::process::id()))
}

fn rows(feats: &[RawFeature]) -> Vec<ExportRow<'_>> {
    feats
        .iter()
        .map(|f| {
            (
                f.name.as_str(),
                f.kind.as_str(),
                f.lng,
                f.lat,
                f.geom_json.as_deref(),
                f.props.as_deref(),
            )
        })
        .collect()
}

fn props(f: &RawFeature) -> Value {
    serde_json::from_str(f.props.as_deref().unwrap_or("{}")).unwrap_or_default()
}

fn geom(f: &RawFeature) -> Value {
    serde_json::from_str(f.geom_json.as_deref().unwrap_or("null")).unwrap_or_default()
}

/// One feature of every geometry type.
fn all_types() -> String {
    json!({"type": "FeatureCollection", "features": [
        {"type": "Feature", "id": "w1", "properties": {"name": "A", "seats": 40}, "geometry": {"type": "Point", "coordinates": [16.3, 48.2]}},
        {"type": "Feature", "properties": {"name": "B"}, "geometry": {"type": "MultiPoint", "coordinates": [[16.3, 48.2], [16.5, 48.3]]}},
        {"type": "Feature", "properties": {"name": "C"}, "geometry": {"type": "LineString", "coordinates": [[16.3, 48.2], [16.4, 48.25]]}},
        {"type": "Feature", "properties": {"name": "D"}, "geometry": {"type": "MultiLineString", "coordinates": [[[16.3, 48.2], [16.4, 48.25]], [[16.5, 48.2], [16.6, 48.25]]]}},
        {"type": "Feature", "properties": {"name": "E"}, "geometry": {"type": "Polygon", "coordinates": [
            [[16.0, 48.0], [16.4, 48.0], [16.4, 48.4], [16.0, 48.4], [16.0, 48.0]],
            [[16.1, 48.1], [16.2, 48.1], [16.2, 48.2], [16.1, 48.1]]]}},
        {"type": "Feature", "properties": {"name": "F"}, "geometry": {"type": "MultiPolygon", "coordinates": [
            [[[17.0, 48.0], [17.1, 48.0], [17.1, 48.1], [17.0, 48.0]]],
            [[[17.4, 48.0], [17.5, 48.0], [17.5, 48.1], [17.4, 48.0]]]]}}
    ]})
    .to_string()
}

/// Names, kinds, places, geometry and attributes are the same.
fn assert_same(a: &[RawFeature], b: &[RawFeature]) {
    assert_eq!(a.len(), b.len());
    for (x, y) in a.iter().zip(b) {
        assert_eq!((&x.name, &x.kind), (&y.name, &y.kind));
        assert!((x.lng - y.lng).abs() < 1e-9 && (x.lat - y.lat).abs() < 1e-9);
        assert_eq!(geom(x), geom(y), "{}", x.name);
        let (px, mut py) = (props(x), props(y));
        // A GeoJSON file always names the feature and its kind.
        if let (Some(ox), Some(oy)) = (px.as_object(), py.as_object_mut()) {
            for k in ["name", "kind"] {
                if !ox.contains_key(k) {
                    oy.remove(k);
                }
            }
        }
        assert_eq!(px, py, "{}", x.name);
    }
}

#[test]
fn every_geometry_type_opens_and_our_geojson_opens_again() -> Result<(), GisError> {
    let first = parse_geojson(&all_types())?;
    assert_eq!(first.len(), 6);
    assert_eq!(geom(&first[5])["type"], "MultiPolygon");
    assert_eq!(props(&first[0])["id"], "w1", "the feature id is kept");
    let second = parse_geojson(&export_geojson(&rows(&first))?)?;
    assert_same(&first, &second);
    Ok(())
}

#[test]
fn exported_kind_and_odd_names_survive() -> Result<(), GisError> {
    let area =
        r#"{"type":"Polygon","coordinates":[[[16.0,48.0],[16.4,48.0],[16.4,48.4],[16.0,48.0]]]}"#;
    let ours = vec![
        ("Block", "polygon", 16.2, 48.1, Some(area), None),
        ("Cafe", "cafe", 16.3, 48.2, None, Some(r#"{"kind":7}"#)),
    ];
    let back = parse_geojson(&export_geojson(&ours)?)?;
    assert_eq!(back[0].kind, "polygon");
    assert_eq!(
        props(&back[1])["kind"],
        7,
        "an attribute is not overwritten"
    );
    let numbered = parse_geojson(
        r#"{"type":"Feature","properties":{"name":42},"geometry":{"type":"Point","coordinates":[16.3,48.2]}}"#,
    )?;
    assert_eq!(numbered[0].name, "42");
    let again = parse_geojson(&export_geojson(&rows(&numbered))?)?;
    assert_eq!(props(&again[0])["name"], 42);
    Ok(())
}

#[test]
fn a_feature_without_a_place_does_not_stop_the_file() -> Result<(), GisError> {
    let doc = r#"{"type":"FeatureCollection","features":[
        {"type":"Feature","properties":{"name":"nowhere"},"geometry":null},
        {"type":"Feature","properties":{"name":"empty"},"geometry":{"type":"MultiPolygon","coordinates":[]}},
        {"type":"Feature","properties":{"name":"both"},"geometry":{"type":"GeometryCollection","geometries":[
            {"type":"Point","coordinates":[16.3,48.2]},
            {"type":"LineString","coordinates":[[16.3,48.2],[16.4,48.25]]}]}}]}"#;
    let f = parse_geojson(doc)?;
    assert_eq!(f.len(), 2, "one feature per part of the collection");
    assert!(f.iter().all(|x| x.name.starts_with("both")));
    let only_null = r#"{"type":"FeatureCollection","features":[{"type":"Feature","properties":{},"geometry":null}]}"#;
    assert!(parse_geojson(only_null).is_err());
    Ok(())
}

#[test]
fn heights_stay_in_the_geometry() -> Result<(), GisError> {
    let doc = r#"{"type":"FeatureCollection","features":[
        {"type":"Feature","properties":{"name":"Peak"},"geometry":{"type":"Point","coordinates":[12.69,47.07,3798.0]}},
        {"type":"Feature","properties":{"name":"Path"},"geometry":{"type":"LineString","coordinates":[[12.6,47.0,2000.0],[12.69,47.07,3798.0]]}}]}"#;
    let first = parse_geojson(doc)?;
    assert_same(&first, &parse_geojson(&export_geojson(&rows(&first))?)?);
    let p = temp("height.gpkg");
    gpkg::write_gpkg(&p, "peaks", &rows(&first))?;
    let (_, back) = gpkg::read_gpkg(&p, None, 100)?;
    let _ = std::fs::remove_file(&p);
    assert_same(&first, &back);
    Ok(())
}

#[test]
fn our_geopackage_opens_again_unchanged() -> Result<(), GisError> {
    let first = parse_geojson(&all_types())?;
    let p = temp("all.gpkg");
    assert_eq!(gpkg::write_gpkg(&p, "all", &rows(&first))?, first.len());
    let (_, back) = gpkg::read_gpkg(&p, None, 100)?;
    let _ = std::fs::remove_file(&p);
    assert_eq!(first, back);
    Ok(())
}

#[test]
fn our_gpx_keeps_every_point_and_kind() -> Result<(), GisError> {
    let feats = parse_geojson(&all_types())?;
    let back = formats::parse_gpx(&formats::export_gpx(&rows(&feats[..2]), "giscraft")?)?;
    assert_eq!(back.len(), 3, "both points of the MultiPoint");
    let cafe = [("Cafe", "cafe", 16.3, 48.2, None, None)];
    let back = formats::parse_gpx(&formats::export_gpx(&cafe, "giscraft")?)?;
    assert_eq!(back[0].kind, "cafe");
    Ok(())
}

#[test]
fn kml_keeps_the_holes() -> Result<(), GisError> {
    let ring = "16.0,48.0 16.4,48.0 16.4,48.4 16.0,48.4 16.0,48.0";
    let hole = "16.1,48.1 16.2,48.1 16.2,48.2 16.1,48.1";
    let kml = format!(
        r#"<kml xmlns="http://www.opengis.net/kml/2.2"><Placemark><name>P</name><Polygon>
        <outerBoundaryIs><LinearRing><coordinates>{ring}</coordinates></LinearRing></outerBoundaryIs>
        <innerBoundaryIs><LinearRing><coordinates>{hole}</coordinates></LinearRing></innerBoundaryIs>
        </Polygon></Placemark></kml>"#
    );
    let f = formats::parse_kml(&kml)?;
    assert_eq!(geom(&f[0])["coordinates"].as_array().map(Vec::len), Some(2));
    Ok(())
}

#[test]
fn csv_quotes_hold_delimiters_quotes_and_line_breaks() -> Result<(), GisError> {
    let csv = "name,note,lat,lon\r\n\"Cafe \"\"Central\"\", Wien\",\"two\nlines, one cell\",48.21,16.36\r\nBar,5\" pipe,48.2,16.3\r\n";
    let f = parse_csv(csv, None, None)?;
    assert_eq!(f.len(), 2);
    assert_eq!(f[0].name, "Cafe \"Central\", Wien");
    assert_eq!(props(&f[0])["note"], "two\nlines, one cell");
    assert_eq!(props(&f[1])["note"], "5\" pipe");
    assert!(
        parse_csv("name,lat,lon\n\"Open,48.2,16.3\n", None, None).is_err(),
        "a quote that never ends is an error, not one long name"
    );
    Ok(())
}

#[test]
fn semicolon_files_with_decimal_comma() -> Result<(), GisError> {
    let csv = "sep=;\nname;lat;lon;hoehe;plz;code;tausend\nWien, Mitte;48,2082;16,3738;171,5;01010;12E3;1.234\n";
    let f = parse_csv(csv, None, None)?;
    assert!((f[0].lat - 48.2082).abs() < 1e-9 && (f[0].lng - 16.3738).abs() < 1e-9);
    assert_eq!(f[0].name, "Wien, Mitte");
    let p = props(&f[0]);
    assert_eq!(p["hoehe"], 171.5);
    assert_eq!(p["plz"], "01010", "leading zeros stay");
    assert_eq!(p["code"], "12E3", "a code is not a number");
    assert_eq!(p["tausend"], "1.234", "ambiguous, so it stays text");
    Ok(())
}

#[test]
fn coordinate_headings_in_german_french_and_spanish() -> Result<(), GisError> {
    for head in [
        "Name;Breitengrad;L\u{e4}ngengrad",
        "Name;BREITENGRAD;L\u{c4}NGENGRAD",
        "Name;Breitengrad;Laengengrad",
        "nom;latitude;longitude",
        "nombre;latitud;longitud",
    ] {
        let f = parse_csv(&format!("{head}\nDom;48,2085;16,3731\n"), None, None)?;
        assert!((f[0].lat - 48.2085).abs() < 1e-9 && (f[0].lng - 16.3731).abs() < 1e-9);
    }
    // Width and length of a board are not a place; the answer names the headings.
    let got = parse_csv("Teil;Breite;L\u{e4}nge\nBrett;20;50\n", None, None);
    let said = got.err().map(|e| e.to_string()).unwrap_or_default();
    assert!(said.contains("Breite, L\u{e4}nge"), "{said}");
    Ok(())
}

#[test]
fn csv_loses_no_column() -> Result<(), GisError> {
    let csv = "name,tag,tag,,lat,lon\nA,x,y,z,48.2,16.3,extra\nB,,,,,\n";
    let f = parse_csv(csv, None, None)?;
    assert_eq!(f.len(), 1, "a row without coordinates has no place");
    let p = props(&f[0]);
    let values: Vec<&str> = p
        .as_object()
        .into_iter()
        .flat_map(|o| o.values())
        .filter_map(Value::as_str)
        .collect();
    for v in ["x", "y", "z", "extra"] {
        assert!(values.contains(&v), "{v} is missing from {p}");
    }
    Ok(())
}

#[test]
fn excel_text_with_an_ampersand() -> Result<(), String> {
    let p = temp("amp.xlsx");
    let e = |e: &dyn std::fmt::Display| e.to_string();
    let f = std::fs::File::create(&p).map_err(|x| e(&x))?;
    let mut zw = zip::ZipWriter::new(f);
    let opt = zip::write::SimpleFileOptions::default();
    for (name, body) in [
        ("xl/sharedStrings.xml", "<sst><si><t>name</t></si><si><t>lat</t></si><si><t>lng</t></si><si><t>Caf&#233; A &amp; B</t></si></sst>"),
        ("xl/worksheets/sheet1.xml", r#"<worksheet><sheetData>
            <row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c><c r="C1" t="s"><v>2</v></c></row>
            <row r="2"><c r="A2" t="s"><v>3</v></c><c r="B2"><v>48.2153</v></c><c r="C2"><v>16.3586</v></c></row>
            </sheetData></worksheet>"#),
    ] {
        zw.start_file(name, opt).map_err(|x| e(&x))?;
        zw.write_all(body.as_bytes()).map_err(|x| e(&x))?;
    }
    zw.finish().map_err(|x| e(&x))?;
    let feats = giscraft_core::xlsx::read_xlsx(&p, None, None).map_err(|x| e(&x))?;
    let _ = std::fs::remove_file(&p);
    assert_eq!(feats[0].name, "Caf\u{e9} A & B");
    Ok(())
}

#[test]
fn layer_type_sees_multi_geometries() -> Result<(), GisError> {
    let f = parse_geojson(&all_types())?;
    assert_eq!(formats::geom_type_of(&f[5..]), "polygon");
    assert_eq!(formats::geom_type_of(&f[3..4]), "line");
    assert_eq!(formats::geom_type_of(&f[1..2]), "point");
    Ok(())
}

#[test]
fn both_parts_of_a_multipolygon_are_drawn_and_buffered() -> Result<(), GisError> {
    let f = parse_geojson(&all_types())?;
    let multi = &f[5];
    let feats = [render::Feature {
        layer_id: "m",
        lng: multi.lng,
        lat: multi.lat,
        geom_json: multi.geom_json.as_deref(),
        color: None,
    }];
    let styles = [render::LayerStyle::new("m", true, Some((255, 0, 0)))];
    let view = render::View {
        lng: 17.25,
        lat: 48.05,
        zoom: 9.0,
    };
    let (img, _, _) = render::render(&feats, &styles, 512, 256, Some(view), None, None)?;
    let red = |from: u32, to: u32| {
        (from..to)
            .flat_map(|x| (0..256).map(move |y| (x, y)))
            .filter(|(x, y)| img.rgb(*x, *y).is_some_and(|c| c.0 > 60 && c.1 < 40))
            .count()
    };
    assert!(red(0, 220) > 20, "left part");
    assert!(red(292, 512) > 20, "right part");
    let buffered = overlay::buffer_layer(&f[1..], 100.0, 16)?;
    for name in ["B", "D", "F"] {
        let n = buffered.iter().filter(|b| b.name.starts_with(name)).count();
        assert!(n >= 2, "{name}: {n} parts buffered");
    }
    let (merged, skipped) = overlay::dissolve(&f[4..], None)?;
    assert_eq!(skipped, 0);
    assert!(merged.len() >= 3);
    Ok(())
}

#[test]
fn a_file_in_an_unknown_system_is_refused_not_misplaced() -> Result<(), GisError> {
    let p = temp("odd.gpkg");
    gpkg::write_gpkg(&p, "odd", &[("A", "point", 16.3, 48.2, None, None)])?;
    let conn =
        giscraft_store::Connection::open(&p).map_err(|e| GisError::Protocol(e.to_string()))?;
    let _ = conn
        .execute_batch("PRAGMA foreign_keys=OFF; UPDATE gpkg_geometry_columns SET srs_id = 999999");
    drop(conn);
    let r = gpkg::read_gpkg(&p, None, 10);
    let _ = std::fs::remove_file(&p);
    assert!(r.is_err());
    assert!(Format::from_extension("csv").is_some());
    Ok(())
}
