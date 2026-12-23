//! Pure-Rust OGC GeoPackage (`.gpkg`) vector reader and writer.
//!
//! Uses the bundled `rusqlite` SQLite engine and implements the OGC GeoPackage
//! Binary (GP header + Standard WKB) geometry codec for Point, LineString,
//! Polygon, MultiPoint, MultiLineString, and MultiPolygon. Zero new crates,
//! `#![forbid(unsafe_code)]`, panic-free.

use crate::error::GisError;
use crate::import::{ExportRow, RawFeature};
use rusqlite::{params, types::ValueRef, Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::path::Path;

/// Maximum features read in one GeoPackage table import.
pub const MAX_GPKG_FEATURES: usize = 50_000;

/// Metadata for one feature table inside a `.gpkg` archive.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GpkgLayerInfo {
    pub table_name: String,
    pub geom_column: String,
    pub geometry_type: String,
    pub srs_id: i32,
    pub feature_count: u64,
}

fn quote_ident(name: &str) -> Result<String, GisError> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 128 || trimmed.contains('\0') || trimmed.contains('"')
    {
        return Err(GisError::InvalidInput(format!(
            "invalid GeoPackage identifier: '{name}'"
        )));
    }
    Ok(format!("\"{trimmed}\""))
}

fn open_ro(path: &Path) -> Result<Connection, GisError> {
    if !path.is_file() {
        return Err(GisError::InvalidInput(format!(
            "GeoPackage file not found: {}",
            path.display()
        )));
    }
    Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| GisError::Protocol(format!("gpkg open {}: {e}", path.display())))
}

/// List vector feature layers declared in `gpkg_contents` / `gpkg_geometry_columns`.
pub fn inspect_gpkg(path: &Path) -> Result<Vec<GpkgLayerInfo>, GisError> {
    let conn = open_ro(path)?;
    let mut stmt = conn
        .prepare(
            "SELECT c.table_name, g.column_name, g.geometry_type_name, COALESCE(g.srs_id, 4326)
             FROM gpkg_contents c
             JOIN gpkg_geometry_columns g ON c.table_name = g.table_name
             WHERE c.data_type = 'features'
             ORDER BY c.table_name",
        )
        .map_err(|e| GisError::InvalidInput(format!("not a valid GeoPackage ({e})")))?;
    let mut rows = stmt
        .query([])
        .map_err(|e| GisError::Protocol(format!("gpkg query: {e}")))?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .map_err(|e| GisError::Protocol(format!("gpkg row: {e}")))?
    {
        let table_name: String = row.get(0).unwrap_or_default();
        let geom_column: String = row.get(1).unwrap_or_default();
        let geometry_type: String = row.get(2).unwrap_or_else(|_| "GEOMETRY".to_string());
        let srs_id: i32 = row.get(3).unwrap_or(4326);
        let qtable = quote_ident(&table_name)?;
        let count: i64 = conn
            .query_row(&format!("SELECT COUNT(*) FROM {qtable}"), [], |r| r.get(0))
            .unwrap_or(0);
        out.push(GpkgLayerInfo {
            table_name,
            geom_column,
            geometry_type,
            srs_id,
            feature_count: count.max(0) as u64,
        });
    }
    Ok(out)
}

/// Read one feature table from a GeoPackage (defaults to the first feature table)
/// into WGS84 [`RawFeature`] rows.
pub fn read_gpkg(
    path: &Path,
    table: Option<&str>,
    max_features: usize,
) -> Result<(GpkgLayerInfo, Vec<RawFeature>), GisError> {
    let layers = inspect_gpkg(path)?;
    let chosen = match table.map(str::trim).filter(|t| !t.is_empty()) {
        Some(name) => layers
            .into_iter()
            .find(|l| l.table_name.eq_ignore_ascii_case(name))
            .ok_or_else(|| GisError::InvalidInput(format!("GeoPackage table not found: {name}")))?,
        None => layers.into_iter().next().ok_or_else(|| {
            GisError::InvalidInput("GeoPackage has no feature layers".to_string())
        })?,
    };

    let conn = open_ro(path)?;
    let qtable = quote_ident(&chosen.table_name)?;
    let cap = max_features.clamp(1, MAX_GPKG_FEATURES);
    let mut stmt = conn
        .prepare(&format!("SELECT * FROM {qtable} LIMIT {cap}"))
        .map_err(|e| GisError::Protocol(format!("gpkg select: {e}")))?;

    let col_names: Vec<String> = stmt.column_names().map(str::to_string).collect();
    let geom_idx = col_names
        .iter()
        .position(|c| c.eq_ignore_ascii_case(&chosen.geom_column))
        .ok_or_else(|| {
            GisError::Protocol(format!(
                "geometry column '{}' missing in '{}'",
                chosen.geom_column, chosen.table_name
            ))
        })?;

    let mut rows = stmt
        .query([])
        .map_err(|e| GisError::Protocol(format!("gpkg rows: {e}")))?;
    let mut out = Vec::new();
    let srs_epsg = u16::try_from(chosen.srs_id).ok().filter(|&c| c != 0);

    while let Some(row) = rows
        .next()
        .map_err(|e| GisError::Protocol(format!("gpkg row: {e}")))?
    {
        let blob = match row.get_ref(geom_idx) {
            Ok(ValueRef::Blob(b)) => b,
            _ => continue,
        };
        let Some((mut geom_val, kind)) = decode_gpkg_geom(blob) else {
            continue;
        };
        if let Some(from_epsg) = srs_epsg.filter(|&c| c != crate::crs::WGS84) {
            let mut fc = json!({"type": "FeatureCollection", "features": [{"type": "Feature", "geometry": geom_val, "properties": {}}]});
            if crate::crs::transform_geojson(from_epsg, crate::crs::WGS84, &mut fc).is_ok() {
                if let Some(g) = fc["features"][0].get("geometry") {
                    geom_val = g.clone();
                }
            }
        }

        let Some((lng, lat)) = geom_centroid(&geom_val) else {
            continue;
        };
        if !lng.is_finite() || !lat.is_finite() || lng.abs() > 180.0 || lat.abs() > 90.0 {
            continue;
        }

        let mut props = Map::new();
        let mut name = String::new();
        for (idx, col) in col_names.iter().enumerate() {
            if idx == geom_idx {
                continue;
            }
            let val = match row.get_ref(idx) {
                Ok(ValueRef::Null) => continue,
                Ok(ValueRef::Integer(i)) => json!(i),
                Ok(ValueRef::Real(f)) => json!(f),
                Ok(ValueRef::Text(t)) => json!(String::from_utf8_lossy(t).to_string()),
                Ok(ValueRef::Blob(_)) => continue,
                Err(_) => continue,
            };
            if name.is_empty()
                && matches!(
                    col.to_lowercase().as_str(),
                    "name" | "title" | "label" | "bez"
                )
            {
                if let Some(s) = val.as_str() {
                    name = s.to_string();
                }
            }
            props.insert(col.clone(), val);
        }
        if name.is_empty() {
            name = format!("{} #{}", chosen.table_name, out.len() + 1);
        }
        let geom_json = if kind == "point" {
            None
        } else {
            Some(geom_val.to_string())
        };
        out.push(RawFeature {
            name,
            kind: kind.to_string(),
            lng,
            lat,
            geom_json,
            props: (!props.is_empty()).then(|| Value::Object(props).to_string()),
        });
    }

    Ok((chosen, out))
}

/// Write WGS84 [`ExportRow`] rows to an OGC GeoPackage (`.gpkg`) file.
pub fn write_gpkg(
    path: &Path,
    table_name: &str,
    rows: &[ExportRow<'_>],
) -> Result<usize, GisError> {
    if rows.is_empty() {
        return Err(GisError::InvalidInput(
            "no features to export to GeoPackage".to_string(),
        ));
    }
    let clean_table = table_name.trim();
    let qtable = quote_ident(clean_table)?;
    if path.exists() {
        let _ = std::fs::remove_file(path);
    }
    let conn = Connection::open(path)
        .map_err(|e| GisError::Protocol(format!("gpkg create {}: {e}", path.display())))?;
    conn.execute_batch(
        "PRAGMA application_id = 1196444487;
         PRAGMA user_version = 10200;
         CREATE TABLE gpkg_spatial_ref_sys (
             srs_name TEXT NOT NULL,
             srs_id INTEGER NOT NULL PRIMARY KEY,
             organization TEXT NOT NULL,
             organization_coordsys_id INTEGER NOT NULL,
             definition TEXT NOT NULL,
             description TEXT
         );
         INSERT INTO gpkg_spatial_ref_sys VALUES
             ('WGS 84 geodetic', 4326, 'EPSG', 4326,
              'GEOGCS[\"WGS 84\",DATUM[\"WGS_1984\",SPHEROID[\"WGS 84\",6378137,298.257223563]],PRIMEM[\"Greenwich\",0],UNIT[\"degree\",0.0174532925199433]]',
              'longitude/latitude coordinates in decimal degrees on the WGS 84 spheroid');
         CREATE TABLE gpkg_contents (
             table_name TEXT NOT NULL PRIMARY KEY,
             data_type TEXT NOT NULL,
             identifier TEXT UNIQUE,
             description TEXT DEFAULT '',
             last_change DATETIME NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
             min_x DOUBLE, min_y DOUBLE, max_x DOUBLE, max_y DOUBLE,
             srs_id INTEGER,
             CONSTRAINT fk_gc_r_srs_id FOREIGN KEY (srs_id) REFERENCES gpkg_spatial_ref_sys(srs_id)
         );
         CREATE TABLE gpkg_geometry_columns (
             table_name TEXT NOT NULL,
             column_name TEXT NOT NULL,
             geometry_type_name TEXT NOT NULL,
             srs_id INTEGER NOT NULL,
             z TINYINT NOT NULL,
             m TINYINT NOT NULL,
             CONSTRAINT pk_geom_cols PRIMARY KEY (table_name, column_name)
         );",
    )
    .map_err(|e| GisError::Protocol(format!("gpkg schema: {e}")))?;

    conn.execute(
        &format!(
            "CREATE TABLE {qtable} (fid INTEGER PRIMARY KEY AUTOINCREMENT, geom BLOB, name TEXT, kind TEXT, props TEXT)"
        ),
        [],
    )
    .map_err(|e| GisError::Protocol(format!("gpkg table: {e}")))?;

    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut written = 0usize;

    {
        let mut insert = conn
            .prepare(&format!(
                "INSERT INTO {qtable} (geom, name, kind, props) VALUES (?1, ?2, ?3, ?4)"
            ))
            .map_err(|e| GisError::Protocol(format!("gpkg prepare: {e}")))?;
        for (name, kind, lng, lat, geom_json, props) in rows {
            let geom_val = geom_json
                .and_then(|s| serde_json::from_str::<Value>(s).ok())
                .unwrap_or_else(|| json!({"type": "Point", "coordinates": [lng, lat]}));
            let Some(blob) = encode_gpkg_geom(&geom_val, 4326) else {
                continue;
            };
            min_x = min_x.min(*lng);
            min_y = min_y.min(*lat);
            max_x = max_x.max(*lng);
            max_y = max_y.max(*lat);
            insert
                .execute(params![blob, *name, *kind, props.unwrap_or("")])
                .map_err(|e| GisError::Protocol(format!("gpkg insert: {e}")))?;
            written += 1;
        }
    }

    if written == 0 {
        return Err(GisError::InvalidInput(
            "no valid geometries written to GeoPackage".to_string(),
        ));
    }

    conn.execute(
        "INSERT INTO gpkg_contents (table_name, data_type, identifier, min_x, min_y, max_x, max_y, srs_id)
         VALUES (?1, 'features', ?1, ?2, ?3, ?4, ?5, 4326)",
        params![clean_table, min_x, min_y, max_x, max_y],
    )
    .map_err(|e| GisError::Protocol(format!("gpkg contents: {e}")))?;

    conn.execute(
        "INSERT INTO gpkg_geometry_columns (table_name, column_name, geometry_type_name, srs_id, z, m)
         VALUES (?1, 'geom', 'GEOMETRY', 4326, 0, 0)",
        params![clean_table],
    )
    .map_err(|e| GisError::Protocol(format!("gpkg geom cols: {e}")))?;

    Ok(written)
}

// ----------------------------------------------------------------- GP + WKB codec

struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }
    fn read_u8(&mut self) -> Option<u8> {
        let b = *self.data.get(self.pos)?;
        self.pos += 1;
        Some(b)
    }
    fn read_u32(&mut self, le: bool) -> Option<u32> {
        let s = self.data.get(self.pos..self.pos + 4)?;
        self.pos += 4;
        let arr: [u8; 4] = s.try_into().ok()?;
        Some(if le {
            u32::from_le_bytes(arr)
        } else {
            u32::from_be_bytes(arr)
        })
    }
    fn read_f64(&mut self, le: bool) -> Option<f64> {
        let s = self.data.get(self.pos..self.pos + 8)?;
        self.pos += 8;
        let arr: [u8; 8] = s.try_into().ok()?;
        Some(if le {
            f64::from_le_bytes(arr)
        } else {
            f64::from_be_bytes(arr)
        })
    }
}

fn decode_gpkg_geom(blob: &[u8]) -> Option<(Value, &'static str)> {
    if blob.len() < 8 || blob.get(0..2) != Some(b"GP") {
        return None;
    }
    let flags = *blob.get(3)?;
    let empty = (flags & 0x10) != 0;
    if empty {
        return None;
    }
    let env_code = (flags >> 1) & 0x07;
    let env_bytes = match env_code {
        0 => 0usize,
        1 => 32,
        2 | 3 => 48,
        4 => 64,
        _ => return None,
    };
    let wkb = blob.get(8 + env_bytes..)?;
    let mut cur = Cursor::new(wkb);
    decode_wkb(&mut cur)
}

fn read_point(cur: &mut Cursor<'_>, le: bool, extra_dims: usize) -> Option<Vec<f64>> {
    let x = cur.read_f64(le)?;
    let y = cur.read_f64(le)?;
    for _ in 0..extra_dims {
        let _ = cur.read_f64(le)?;
    }
    Some(vec![x, y])
}

fn read_ring(cur: &mut Cursor<'_>, le: bool, extra_dims: usize) -> Option<Vec<Vec<f64>>> {
    let n = cur.read_u32(le)? as usize;
    if n > 200_000 {
        return None;
    }
    let mut pts = Vec::with_capacity(n.min(4096));
    for _ in 0..n {
        pts.push(read_point(cur, le, extra_dims)?);
    }
    Some(pts)
}

fn decode_wkb(cur: &mut Cursor<'_>) -> Option<(Value, &'static str)> {
    let le = cur.read_u8()? == 1;
    let raw_type = cur.read_u32(le)?;
    let (base_type, extra_dims) = match raw_type {
        1..=7 => (raw_type, 0usize),
        1001..=1007 => (raw_type - 1000, 1),
        2001..=2007 => (raw_type - 2000, 1),
        3001..=3007 => (raw_type - 3000, 2),
        _ => {
            let z = (raw_type & 0x8000_0000) != 0;
            let m = (raw_type & 0x4000_0000) != 0;
            (raw_type & 0x0FFF_FFFF, usize::from(z) + usize::from(m))
        }
    };
    match base_type {
        1 => {
            let p = read_point(cur, le, extra_dims)?;
            Some((json!({"type": "Point", "coordinates": p}), "point"))
        }
        2 => {
            let pts = read_ring(cur, le, extra_dims)?;
            Some((json!({"type": "LineString", "coordinates": pts}), "way"))
        }
        3 => {
            let ring_count = cur.read_u32(le)? as usize;
            if ring_count > 10_000 {
                return None;
            }
            let mut rings = Vec::with_capacity(ring_count);
            for _ in 0..ring_count {
                rings.push(read_ring(cur, le, extra_dims)?);
            }
            Some((json!({"type": "Polygon", "coordinates": rings}), "polygon"))
        }
        4 => {
            let n = cur.read_u32(le)? as usize;
            let mut pts = Vec::with_capacity(n.min(4096));
            for _ in 0..n {
                let (v, _) = decode_wkb(cur)?;
                if let Some(c) = v.get("coordinates") {
                    pts.push(c.clone());
                }
            }
            Some((json!({"type": "MultiPoint", "coordinates": pts}), "point"))
        }
        5 => {
            let n = cur.read_u32(le)? as usize;
            let mut lines = Vec::with_capacity(n.min(4096));
            for _ in 0..n {
                let (v, _) = decode_wkb(cur)?;
                if let Some(c) = v.get("coordinates") {
                    lines.push(c.clone());
                }
            }
            Some((
                json!({"type": "MultiLineString", "coordinates": lines}),
                "way",
            ))
        }
        6 => {
            let n = cur.read_u32(le)? as usize;
            let mut polys = Vec::with_capacity(n.min(4096));
            for _ in 0..n {
                let (v, _) = decode_wkb(cur)?;
                if let Some(c) = v.get("coordinates") {
                    polys.push(c.clone());
                }
            }
            Some((
                json!({"type": "MultiPolygon", "coordinates": polys}),
                "polygon",
            ))
        }
        _ => None,
    }
}

fn encode_gpkg_geom(geom: &Value, srs_id: i32) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(64);
    out.extend_from_slice(b"GP");
    out.push(0); // version
    out.push(1); // little-endian, no envelope
    out.extend_from_slice(&srs_id.to_le_bytes());
    encode_wkb(geom, &mut out)?;
    Some(out)
}

fn push_coord(v: &Value, out: &mut Vec<u8>) -> Option<()> {
    let arr = v.as_array()?;
    let x = arr.first()?.as_f64()?;
    let y = arr.get(1)?.as_f64()?;
    out.extend_from_slice(&x.to_le_bytes());
    out.extend_from_slice(&y.to_le_bytes());
    Some(())
}

fn push_ring(v: &Value, out: &mut Vec<u8>) -> Option<()> {
    let arr = v.as_array()?;
    out.extend_from_slice(&(arr.len() as u32).to_le_bytes());
    for pt in arr {
        push_coord(pt, out)?;
    }
    Some(())
}

fn encode_wkb(geom: &Value, out: &mut Vec<u8>) -> Option<()> {
    let kind = geom.get("type")?.as_str()?;
    let coords = geom.get("coordinates")?;
    out.push(1); // little-endian
    match kind {
        "Point" => {
            out.extend_from_slice(&1u32.to_le_bytes());
            push_coord(coords, out)?;
        }
        "LineString" => {
            out.extend_from_slice(&2u32.to_le_bytes());
            push_ring(coords, out)?;
        }
        "Polygon" => {
            let rings = coords.as_array()?;
            out.extend_from_slice(&3u32.to_le_bytes());
            out.extend_from_slice(&(rings.len() as u32).to_le_bytes());
            for ring in rings {
                push_ring(ring, out)?;
            }
        }
        "MultiPoint" => {
            let pts = coords.as_array()?;
            out.extend_from_slice(&4u32.to_le_bytes());
            out.extend_from_slice(&(pts.len() as u32).to_le_bytes());
            for p in pts {
                encode_wkb(&json!({"type": "Point", "coordinates": p}), out)?;
            }
        }
        "MultiLineString" => {
            let lines = coords.as_array()?;
            out.extend_from_slice(&5u32.to_le_bytes());
            out.extend_from_slice(&(lines.len() as u32).to_le_bytes());
            for l in lines {
                encode_wkb(&json!({"type": "LineString", "coordinates": l}), out)?;
            }
        }
        "MultiPolygon" => {
            let polys = coords.as_array()?;
            out.extend_from_slice(&6u32.to_le_bytes());
            out.extend_from_slice(&(polys.len() as u32).to_le_bytes());
            for p in polys {
                encode_wkb(&json!({"type": "Polygon", "coordinates": p}), out)?;
            }
        }
        _ => return None,
    }
    Some(())
}

fn collect_coords(v: &Value, out: &mut Vec<(f64, f64)>) {
    if let Some(arr) = v.as_array() {
        if arr.len() >= 2 && arr[0].is_f64() && arr[1].is_f64() {
            if let (Some(x), Some(y)) = (arr[0].as_f64(), arr[1].as_f64()) {
                out.push((x, y));
            }
        } else {
            for item in arr {
                collect_coords(item, out);
            }
        }
    }
}

fn geom_centroid(geom: &Value) -> Option<(f64, f64)> {
    let mut pts = Vec::new();
    collect_coords(geom.get("coordinates")?, &mut pts);
    if pts.is_empty() {
        return None;
    }
    let n = pts.len() as f64;
    let (sx, sy) = pts.iter().fold((0.0, 0.0), |a, p| (a.0 + p.0, a.1 + p.1));
    Some((sx / n, sy / n))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpkg_write_inspect_and_read_roundtrip() -> Result<(), String> {
        let p = std::env::temp_dir().join(format!("gis-test-{}.gpkg", std::process::id()));
        let line = r#"{"type":"LineString","coordinates":[[16.35,48.21],[16.36,48.22]]}"#;
        let poly = r#"{"type":"Polygon","coordinates":[[[16.35,48.21],[16.36,48.21],[16.36,48.22],[16.35,48.22],[16.35,48.21]]]}"#;
        let rows: Vec<ExportRow<'_>> = vec![
            ("Votivkirche", "point", 16.3586, 48.2153, None, None),
            ("Ring Walk", "way", 16.355, 48.215, Some(line), None),
            ("Park", "polygon", 16.355, 48.215, Some(poly), None),
        ];
        let n = write_gpkg(&p, "alsergrund", &rows).map_err(|e| e.to_string())?;
        assert_eq!(n, 3);
        let tables = inspect_gpkg(&p).map_err(|e| e.to_string())?;
        assert_eq!(tables.len(), 1);
        assert_eq!(tables[0].table_name, "alsergrund");
        assert_eq!(tables[0].feature_count, 3);
        let (info, back) = read_gpkg(&p, None, 100).map_err(|e| e.to_string())?;
        assert_eq!(info.srs_id, 4326);
        assert_eq!(back.len(), 3);
        assert_eq!(back[0].name, "Votivkirche");
        assert!((back[0].lng - 16.3586).abs() < 1e-6);
        assert_eq!(back[1].kind, "way");
        assert_eq!(back[2].kind, "polygon");
        let _ = std::fs::remove_file(&p);
        assert!(inspect_gpkg(&p).is_err());
        Ok(())
    }
}
