//! Offline MBTiles (Mapbox spec 1.3) raster tile source backed by bundled SQLite.
//!
//! Supports `mbtiles://<path>` tile templates transparently across the GUI tile
//! worker, headless `export.png`, and web preview. Converts XYZ slippy Y to
//! MBTiles TMS Y (`(1 << z) - 1 - y`) with checked math and `#![forbid(unsafe_code)]`.
use crate::error::GisError;
use crate::tiles::Tile;
use rusqlite::{params, Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Summary of an MBTiles archive's `metadata` and `tiles` tables.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MbTilesMeta {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bounds: Option<[f64; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minzoom: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maxzoom: Option<u8>,
    pub tile_count: u64,
}

/// Convert XYZ slippy Y coordinate to TMS Y coordinate used by MBTiles.
pub fn xyz_to_tms_y(z: u8, xyz_y: i64) -> Option<i64> {
    if z > 22 || xyz_y < 0 {
        return None;
    }
    let max_y = (1i64.checked_shl(u32::from(z))?).checked_sub(1)?;
    if xyz_y > max_y {
        return None;
    }
    max_y.checked_sub(xyz_y)
}

fn open_ro(path: &Path) -> Result<Connection, GisError> {
    if !path.is_file() {
        return Err(GisError::InvalidInput(format!(
            "mbtiles file not found: {}",
            path.display()
        )));
    }
    Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| GisError::Protocol(format!("mbtiles open {}: {e}", path.display())))
}

/// Read one tile's raw raster bytes (PNG/JPEG/WebP) from an MBTiles file.
pub fn read_tile(path: &Path, tile: Tile) -> Result<Vec<u8>, GisError> {
    let tms_y = xyz_to_tms_y(tile.z, tile.y)
        .ok_or_else(|| GisError::InvalidInput(format!("tile out of range: {tile:?}")))?;
    let conn = open_ro(path)?;
    let mut stmt = conn
        .prepare(
            "SELECT tile_data FROM tiles WHERE zoom_level = ?1 AND tile_column = ?2 AND tile_row = ?3 LIMIT 1",
        )
        .map_err(|e| GisError::Protocol(format!("mbtiles query: {e}")))?;
    let mut rows = stmt
        .query(params![i64::from(tile.z), tile.x, tms_y])
        .map_err(|e| GisError::Protocol(format!("mbtiles query: {e}")))?;
    if let Some(row) = rows
        .next()
        .map_err(|e| GisError::Protocol(format!("mbtiles row: {e}")))?
    {
        let data: Vec<u8> = row
            .get(0)
            .map_err(|e| GisError::Protocol(format!("mbtiles blob: {e}")))?;
        if data.is_empty() {
            return Err(GisError::Protocol("mbtiles tile_data is empty".to_string()));
        }
        Ok(data)
    } else {
        Err(GisError::Protocol(format!(
            "tile {}/{}/{} not in mbtiles",
            tile.z, tile.x, tile.y
        )))
    }
}

/// Inspect an MBTiles archive and validate that it has a `tiles` table.
pub fn inspect(path: &Path) -> Result<MbTilesMeta, GisError> {
    let conn = open_ro(path)?;
    let tile_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM tiles", [], |r| r.get(0))
        .map_err(|e| GisError::InvalidInput(format!("not a valid MBTiles database: {e}")))?;

    let mut meta = MbTilesMeta {
        name: None,
        format: None,
        bounds: None,
        minzoom: None,
        maxzoom: None,
        tile_count: u64::try_from(tile_count).unwrap_or(0),
    };

    if let Ok(mut stmt) = conn.prepare("SELECT name, value FROM metadata") {
        if let Ok(mut rows) = stmt.query([]) {
            while let Ok(Some(row)) = rows.next() {
                let (Ok(k), Ok(v)) = (row.get::<_, String>(0), row.get::<_, String>(1)) else {
                    continue;
                };
                match k.as_str() {
                    "name" if !v.trim().is_empty() => meta.name = Some(v),
                    "format" if !v.trim().is_empty() => meta.format = Some(v),
                    "minzoom" => meta.minzoom = v.trim().parse::<u8>().ok(),
                    "maxzoom" => meta.maxzoom = v.trim().parse::<u8>().ok(),
                    "bounds" => {
                        let nums: Vec<f64> = v
                            .split(',')
                            .filter_map(|p| p.trim().parse::<f64>().ok())
                            .collect();
                        if nums.len() == 4 && nums.iter().all(|n| n.is_finite()) {
                            meta.bounds = Some([nums[0], nums[1], nums[2], nums[3]]);
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    Ok(meta)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::Raster;

    fn make_sample_mbtiles(path: &Path, tile: Tile) -> Result<(), String> {
        let conn = Connection::open(path).map_err(|e| e.to_string())?;
        conn.execute_batch(
            "CREATE TABLE metadata (name TEXT, value TEXT);
             CREATE TABLE tiles (zoom_level INTEGER, tile_column INTEGER, tile_row INTEGER, tile_data BLOB);",
        )
        .map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO metadata (name, value) VALUES ('name', 'Vienna Offline'), ('format', 'png'), ('minzoom', '10'), ('maxzoom', '16'), ('bounds', '16.2,48.1,16.5,48.3')",
            [],
        )
        .map_err(|e| e.to_string())?;
        let png = Raster {
            width: 4,
            height: 4,
            rgba: [40u8, 120, 200, 255].repeat(16),
        }
        .to_png()
        .map_err(|e| e.to_string())?;
        let tms_y = xyz_to_tms_y(tile.z, tile.y).ok_or("bad tile")?;
        conn.execute(
            "INSERT INTO tiles (zoom_level, tile_column, tile_row, tile_data) VALUES (?1, ?2, ?3, ?4)",
            params![i64::from(tile.z), tile.x, tms_y, png],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    #[test]
    fn xyz_to_tms_flips_y_and_rejects_overflow() {
        assert_eq!(xyz_to_tms_y(0, 0), Some(0));
        assert_eq!(xyz_to_tms_y(1, 0), Some(1));
        assert_eq!(xyz_to_tms_y(1, 1), Some(0));
        assert_eq!(xyz_to_tms_y(2, 3), Some(0));
        assert_eq!(xyz_to_tms_y(2, 4), None);
        assert_eq!(xyz_to_tms_y(2, -1), None);
        assert_eq!(xyz_to_tms_y(30, 0), None);
    }

    #[test]
    fn inspect_and_read_tile_roundtrip() -> Result<(), String> {
        let p = std::env::temp_dir().join(format!("gis-mbtiles-{}.mbtiles", std::process::id()));
        let tile = Tile {
            z: 15,
            x: 17875,
            y: 11367,
        };
        make_sample_mbtiles(&p, tile)?;
        let meta = inspect(&p).map_err(|e| e.to_string())?;
        assert_eq!(meta.name.as_deref(), Some("Vienna Offline"));
        assert_eq!(meta.format.as_deref(), Some("png"));
        assert_eq!(meta.minzoom, Some(10));
        assert_eq!(meta.maxzoom, Some(16));
        assert_eq!(meta.tile_count, 1);

        // Read directly and via tiles::fetch_tile_png_as("mbtiles://...")
        let bytes = read_tile(&p, tile).map_err(|e| e.to_string())?;
        assert!(bytes.starts_with(&[137, 80, 78, 71]));
        let tmpl = format!("mbtiles://{}", p.display());
        assert!(crate::tiles::is_usable_template(&tmpl));
        let via_tiles = crate::tiles::fetch_tile_png_as(tile, &tmpl).map_err(|e| e.to_string())?;
        assert_eq!(via_tiles, bytes);

        let _ = std::fs::remove_file(&p);
        Ok(())
    }
}
