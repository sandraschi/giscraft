//! Pure-Rust OGC GeoPackage (`.gpkg`) vector reader and writer.
//!
//! Uses the bundled `rusqlite` SQLite engine and implements the OGC GeoPackage
//! Binary (GP header + Standard WKB) geometry codec for Point, LineString,
//! Polygon, MultiPoint, MultiLineString, and MultiPolygon. Zero new crates,
//! `#![forbid(unsafe_code)]`, panic-free.

use crate::error::GisError;
use crate::import::{ExportRow, Parsed, RawFeature};
use rusqlite::{params, types::ValueRef, Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::path::Path;

/// Maximum features read in one GeoPackage table import.
pub const MAX_GPKG_FEATURES: usize = crate::import::MAX_FEATURES;

/// The columns of a table this program wrote (see [`write_gpkg`]).
const OWN_COLUMNS: [&str; 5] = ["fid", "geom", "name", "kind", "props"];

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

/// EPSG code of a file's own coordinate system number. 0 and -1 mean "not
/// stated" and count as WGS84 (None); an unknown one is an error, because
/// its features would land in the wrong place.
fn epsg_of(conn: &Connection, srs_id: i32) -> Result<Option<u16>, GisError> {
    if srs_id == 0 || srs_id == -1 {
        return Ok(None);
    }
    let listed: Option<i64> = conn
        .query_row(
            "SELECT organization_coordsys_id FROM gpkg_spatial_ref_sys
             WHERE srs_id = ?1 AND upper(organization) = 'EPSG'",
            params![srs_id],
            |r| r.get(0),
        )
        .ok();
    let code = u16::try_from(listed.unwrap_or(i64::from(srs_id)))
        .ok()
        .and_then(|c| crate::crs::parse_code(&c.to_string()).ok());
    code.map(Some).ok_or_else(|| {
        GisError::InvalidInput(format!(
            "the file uses coordinate system {srs_id}, which GISCraft does not know"
        ))
    })
}

/// Read one feature table from a GeoPackage (defaults to the first feature table)
/// into WGS84 [`RawFeature`] rows.
pub fn read_gpkg(
    path: &Path,
    table: Option<&str>,
    max_features: usize,
) -> Result<(GpkgLayerInfo, Vec<RawFeature>), GisError> {
    read_gpkg_report(path, table, max_features).map(|(info, p)| (info, p.features))
}

/// [`read_gpkg`] with what was left out, in plain words, for the user.
pub fn read_gpkg_report(
    path: &Path,
    table: Option<&str>,
    max_features: usize,
) -> Result<(GpkgLayerInfo, Parsed), GisError> {
    let layers = inspect_gpkg(path)?;
    let tables = layers.len();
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
    let mut unreadable = 0_u64;
    let mut placeless = 0_u64;
    let mut read = 0_u64;
    let own = col_names == OWN_COLUMNS;
    let srs_epsg = epsg_of(&conn, chosen.srs_id)?;

    while let Some(row) = rows
        .next()
        .map_err(|e| GisError::Protocol(format!("gpkg row: {e}")))?
    {
        read += 1;
        let blob = match row.get_ref(geom_idx) {
            Ok(ValueRef::Blob(b)) => b,
            _ => {
                placeless += 1;
                continue;
            }
        };
        let Some((mut geom_val, kind)) = decode_gpkg_geom(blob) else {
            // Bit 4 of the flags marks an empty geometry.
            if blob.get(3).is_some_and(|f| f & 0x10 != 0) {
                placeless += 1;
            } else {
                unreadable += 1;
            }
            continue;
        };
        if let Some(from_epsg) = srs_epsg.filter(|&c| c != crate::crs::WGS84) {
            let mut fc = json!({"type": "FeatureCollection", "features": [{"type": "Feature", "geometry": geom_val, "properties": {}}]});
            crate::crs::transform_geojson(from_epsg, crate::crs::WGS84, &mut fc)?;
            if let Some(g) = fc["features"][0].get("geometry") {
                geom_val = g.clone();
            }
        }

        let Some((lng, lat)) = geom_centroid(&geom_val) else {
            placeless += 1;
            continue;
        };
        if !lng.is_finite() || !lat.is_finite() || lng.abs() > 180.0 || lat.abs() > 90.0 {
            return Err(GisError::InvalidInput(format!(
                "row {read}: out of range {lng},{lat} (the file states no usable coordinate system)"
            )));
        }
        let flat_point = geom_val.get("type").and_then(Value::as_str) == Some("Point")
            && geom_val
                .get("coordinates")
                .and_then(Value::as_array)
                .is_some_and(|c| c.len() < 3);
        let geom_json = (!flat_point).then(|| geom_val.to_string());
        if own {
            let text = |i: usize| match row.get_ref(i) {
                Ok(ValueRef::Text(t)) => String::from_utf8_lossy(t).to_string(),
                _ => String::new(),
            };
            let props = text(4);
            out.push(RawFeature {
                name: text(2),
                kind: text(3),
                lng,
                lat,
                geom_json,
                props: (!props.is_empty()).then_some(props),
            });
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
        out.push(RawFeature {
            name,
            kind: kind.to_string(),
            lng,
            lat,
            geom_json,
            props: (!props.is_empty()).then(|| Value::Object(props).to_string()),
        });
    }

    let mut notes = Vec::new();
    if chosen.feature_count > read {
        notes.push(format!(
            "only the first {read} of {} features were read",
            chosen.feature_count
        ));
    }
    if placeless > 0 {
        notes.push(format!(
            "{placeless} features without a place on the map were skipped"
        ));
    }
    if unreadable > 0 {
        notes.push(format!(
            "{unreadable} features with a geometry type GISCraft cannot read (curves, solids) were skipped"
        ));
    }
    if srs_epsg.is_none() {
        notes.push("the file states no coordinate system; it was read as WGS84".to_string());
    }
    if tables > 1 && table.is_none() {
        notes.push(format!(
            "the file has {tables} layers; this is '{}'",
            chosen.table_name
        ));
    }
    if out.is_empty() {
        return Err(GisError::InvalidInput(format!(
            "no feature of '{}' can be shown on the map ({})",
            chosen.table_name,
            if notes.is_empty() {
                "the table is empty".to_string()
            } else {
                notes.join("; ")
            }
        )));
    }
    Ok((
        chosen,
        Parsed {
            features: out,
            notes,
        },
    ))
}

/// Write WGS84 [`ExportRow`] rows to an OGC GeoPackage (`.gpkg`) file. The
/// file is built next to `path` and moved there when complete, so a failed
/// export leaves an existing file alone.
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
    let mut part = path.as_os_str().to_os_string();
    part.push(format!(".{}.part", std::process::id()));
    let part = std::path::PathBuf::from(part);
    let done = write_table(&part, clean_table, &qtable, rows).and_then(|n| {
        std::fs::rename(&part, path)
            .map_err(|e| GisError::Protocol(format!("gpkg write {}: {e}", path.display())))?;
        Ok(n)
    });
    if done.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    done
}

fn write_table(
    path: &Path,
    clean_table: &str,
    qtable: &str,
    rows: &[ExportRow<'_>],
) -> Result<usize, GisError> {
    let _ = std::fs::remove_file(path);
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
    let mut heights = false;

    let tx = conn
        .unchecked_transaction()
        .map_err(|e| GisError::Protocol(format!("gpkg begin: {e}")))?;
    {
        let mut insert = conn
            .prepare(&format!(
                "INSERT INTO {qtable} (geom, name, kind, props) VALUES (?1, ?2, ?3, ?4)"
            ))
            .map_err(|e| GisError::Protocol(format!("gpkg prepare: {e}")))?;
        for (name, kind, lng, lat, geom_json, props) in rows {
            let geom_val = match geom_json {
                Some(s) => serde_json::from_str::<Value>(s)
                    .map_err(|e| GisError::Protocol(format!("stored geometry corrupt: {e}")))?,
                None => json!({"type": "Point", "coordinates": [lng, lat]}),
            };
            let blob = encode_gpkg_geom(&geom_val, 4326).ok_or_else(|| {
                GisError::Protocol(format!("the geometry of '{name}' cannot be written"))
            })?;
            heights |= has_height(&geom_val);
            let mut pts = Vec::new();
            if let Some(c) = geom_val.get("coordinates") {
                collect_coords(c, &mut pts);
            }
            for (x, y) in pts {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
            insert
                .execute(params![blob, *name, *kind, props.unwrap_or("")])
                .map_err(|e| GisError::Protocol(format!("gpkg insert: {e}")))?;
            written += 1;
        }
    }

    tx.commit()
        .map_err(|e| GisError::Protocol(format!("gpkg commit: {e}")))?;

    conn.execute(
        "INSERT INTO gpkg_contents (table_name, data_type, identifier, min_x, min_y, max_x, max_y, srs_id)
         VALUES (?1, 'features', ?1, ?2, ?3, ?4, ?5, 4326)",
        params![clean_table, min_x, min_y, max_x, max_y],
    )
    .map_err(|e| GisError::Protocol(format!("gpkg contents: {e}")))?;

    conn.execute(
        "INSERT INTO gpkg_geometry_columns (table_name, column_name, geometry_type_name, srs_id, z, m)
         VALUES (?1, 'geom', 'GEOMETRY', 4326, ?2, 0)",
        // 2: some features have heights, some may not.
        params![clean_table, if heights { 2 } else { 0 }],
    )
    .map_err(|e| GisError::Protocol(format!("gpkg geom cols: {e}")))?;
    conn.close()
        .map_err(|(_, e)| GisError::Protocol(format!("gpkg close: {e}")))?;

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

/// Which values follow x and y: a height (kept) and a measure (not kept).
#[derive(Clone, Copy)]
struct Dims {
    z: bool,
    m: bool,
}

fn read_point(cur: &mut Cursor<'_>, le: bool, dims: Dims) -> Option<Vec<f64>> {
    let mut p = vec![cur.read_f64(le)?, cur.read_f64(le)?];
    if dims.z {
        p.extend(Some(cur.read_f64(le)?).filter(|z| z.is_finite()));
    }
    if dims.m {
        let _ = cur.read_f64(le)?;
    }
    Some(p)
}

fn read_ring(cur: &mut Cursor<'_>, le: bool, extra_dims: Dims) -> Option<Vec<Vec<f64>>> {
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
        1..=7 => (raw_type, Dims { z: false, m: false }),
        1001..=1007 => (raw_type - 1000, Dims { z: true, m: false }),
        2001..=2007 => (raw_type - 2000, Dims { z: false, m: true }),
        3001..=3007 => (raw_type - 3000, Dims { z: true, m: true }),
        _ => {
            let z = (raw_type & 0x8000_0000) != 0;
            let m = (raw_type & 0x4000_0000) != 0;
            (raw_type & 0x0FFF_FFFF, Dims { z, m })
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
    encode_wkb(geom, has_height(geom), &mut out)?;
    Some(out)
}

/// True when every position has a height (a geometry is written with heights
/// for all of its positions or for none).
fn has_height(geom: &Value) -> bool {
    fn all(v: &Value) -> bool {
        match v.as_array() {
            Some(a) if a.first().is_some_and(Value::is_number) => {
                a.get(2).is_some_and(Value::is_number)
            }
            Some(a) => !a.is_empty() && a.iter().all(all),
            None => false,
        }
    }
    geom.get("coordinates").is_some_and(all)
}

fn push_coord(v: &Value, z: bool, out: &mut Vec<u8>) -> Option<()> {
    let arr = v.as_array()?;
    for i in 0..if z { 3 } else { 2 } {
        out.extend_from_slice(&arr.get(i)?.as_f64()?.to_le_bytes());
    }
    Some(())
}

fn push_ring(v: &Value, z: bool, out: &mut Vec<u8>) -> Option<()> {
    let arr = v.as_array()?;
    out.extend_from_slice(&(arr.len() as u32).to_le_bytes());
    for pt in arr {
        push_coord(pt, z, out)?;
    }
    Some(())
}

fn encode_wkb(geom: &Value, z: bool, out: &mut Vec<u8>) -> Option<()> {
    let kind = geom.get("type")?.as_str()?;
    let coords = geom.get("coordinates")?;
    let (code, part): (u32, &str) = match kind {
        "Point" => (1, ""),
        "LineString" => (2, ""),
        "Polygon" => (3, ""),
        "MultiPoint" => (4, "Point"),
        "MultiLineString" => (5, "LineString"),
        "MultiPolygon" => (6, "Polygon"),
        _ => return None,
    };
    out.push(1); // little-endian
    out.extend_from_slice(&(code + if z { 1000 } else { 0 }).to_le_bytes());
    match code {
        1 => push_coord(coords, z, out)?,
        2 => push_ring(coords, z, out)?,
        _ => {
            let items = coords.as_array()?;
            out.extend_from_slice(&(items.len() as u32).to_le_bytes());
            for item in items {
                if code == 3 {
                    push_ring(item, z, out)?;
                } else {
                    encode_wkb(&json!({"type": part, "coordinates": item}), z, out)?;
                }
            }
        }
    }
    Some(())
}

fn collect_coords(v: &Value, out: &mut Vec<(f64, f64)>) {
    if let Some(arr) = v.as_array() {
        match (
            arr.first().and_then(Value::as_f64),
            arr.get(1).and_then(Value::as_f64),
        ) {
            (Some(x), Some(y)) => out.push((x, y)),
            _ => arr.iter().for_each(|item| collect_coords(item, out)),
        }
    }
}

/// The mean of the vertices; of areas, only the outer rings count (as in the
/// GeoJSON import, so a file moved between formats keeps its centres).
fn geom_centroid(geom: &Value) -> Option<(f64, f64)> {
    let mut pts = Vec::new();
    let coords = geom.get("coordinates")?;
    match geom.get("type")?.as_str()? {
        "Polygon" => collect_coords(coords.get(0)?, &mut pts),
        "MultiPolygon" => coords
            .as_array()?
            .iter()
            .filter_map(|p| p.get(0))
            .for_each(|r| collect_coords(r, &mut pts)),
        _ => collect_coords(coords, &mut pts),
    }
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
