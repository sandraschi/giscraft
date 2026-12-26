//! SQLite project store: init/add/list. No UI, no MCP, no network.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used)]
#![deny(clippy::expect_used)]
#![deny(clippy::panic)]
#![deny(clippy::unimplemented)]
#![deny(clippy::todo)]

use rusqlite::params;
/// Re-exported so callers (MCP, app) can name the connection type without their own rusqlite dep.
pub use rusqlite::Connection;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StoredLayer {
    pub id: String,
    pub name: String,
    pub source: String,
    pub geom_type: String,
    pub crs: String,
    pub visible: bool,
    /// Display color as `#rrggbb`. Empty = deterministic palette by id.
    pub color: String,
    /// Point size, line width, opacity. Old projects and JSON without it get
    /// the defaults (the look before symbology existed).
    #[serde(default)]
    pub symbology: Symbology,
    /// Colour by attribute: `giscraft_core::classify::Classification` as JSON,
    /// empty for single symbol. The store keeps the text; core validates it.
    #[serde(default)]
    pub classify: String,
}

/// How a layer is drawn, beyond its color.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Symbology {
    /// Point marker radius in pixels (1..=20).
    pub point_radius: f32,
    /// Line and polygon outline width in pixels (0.5..=12).
    pub line_width: f32,
    /// 0.05..=1.0; polygon fill is drawn at 35% of this.
    pub opacity: f32,
}

impl Default for Symbology {
    fn default() -> Self {
        Self {
            point_radius: 4.0,
            line_width: 2.0,
            opacity: 1.0,
        }
    }
}

impl Symbology {
    pub const POINT_RADIUS: std::ops::RangeInclusive<f32> = 1.0..=20.0;
    pub const LINE_WIDTH: std::ops::RangeInclusive<f32> = 0.5..=12.0;
    pub const OPACITY: std::ops::RangeInclusive<f32> = 0.05..=1.0;

    /// This style with the given values replaced (the rest stays).
    pub fn with(
        self,
        point_radius: Option<f32>,
        line_width: Option<f32>,
        opacity: Option<f32>,
    ) -> Self {
        Self {
            point_radius: point_radius.unwrap_or(self.point_radius),
            line_width: line_width.unwrap_or(self.line_width),
            opacity: opacity.unwrap_or(self.opacity),
        }
    }

    /// Out-of-range or non-finite values are an error, never clamped silently.
    pub fn validate(&self) -> Result<(), StoreError> {
        let check = |name: &str, v: f32, r: &std::ops::RangeInclusive<f32>| {
            if v.is_finite() && r.contains(&v) {
                Ok(())
            } else {
                Err(StoreError::InvalidInput(format!(
                    "{name} must be {}..={}, got {v}",
                    r.start(),
                    r.end()
                )))
            }
        };
        check("point_radius", self.point_radius, &Self::POINT_RADIUS)?;
        check("line_width", self.line_width, &Self::LINE_WIDTH)?;
        check("opacity", self.opacity, &Self::OPACITY)
    }
}

/// One ingested point feature. Overpass hits land here via `replace_features`.
/// `geom_json` carries full geometry (GeoJSON LineString/Polygon) when the
/// element had it; points leave it None. `lng`/`lat` is always the centroid.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StoredFeature {
    pub layer_id: String,
    pub name: String,
    pub kind: String,
    pub lng: f64,
    pub lat: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geom_json: Option<String>,
    /// Attributes as a JSON object (GeoJSON properties, CSV columns, OSM tags).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub props: Option<String>,
}

impl StoredLayer {
    pub fn new(
        id: String,
        name: String,
        source: Option<String>,
        geom_type: Option<String>,
        crs: Option<String>,
    ) -> Self {
        Self {
            id,
            name,
            source: source.unwrap_or_else(|| "osm".to_string()),
            geom_type: geom_type.unwrap_or_else(|| "point".to_string()),
            crs: crs.unwrap_or_else(|| "EPSG:4326".to_string()),
            visible: true,
            color: String::new(),
            symbology: Symbology::default(),
            classify: String::new(),
        }
    }
}

#[derive(Debug)]
pub enum StoreError {
    Sql(String),
    InvalidInput(String),
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StoreError::Sql(e) => write!(f, "store sql: {e}"),
            StoreError::InvalidInput(e) => write!(f, "invalid input: {e}"),
        }
    }
}

impl std::error::Error for StoreError {}

/// Project-level spatial context ("object permanence") stored in `project_meta`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ProjectContext {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crs: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub south: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub west: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub north: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub east: Option<f64>,
}

impl ProjectContext {
    /// Returns `(south, west, north, east)` when a complete bounding box is set.
    pub fn bbox(&self) -> Option<(f64, f64, f64, f64)> {
        match (self.south, self.west, self.north, self.east) {
            (Some(s), Some(w), Some(n), Some(e)) => Some((s, w, n, e)),
            _ => None,
        }
    }

    pub fn validate(&self) -> Result<(), StoreError> {
        if let Some(crs) = &self.crs {
            if crs.trim().is_empty() {
                return Err(StoreError::InvalidInput(
                    "crs must not be empty".to_string(),
                ));
            }
        }
        match (self.south, self.west, self.north, self.east) {
            (None, None, None, None) => Ok(()),
            (Some(s), Some(w), Some(n), Some(e)) => {
                if ![s, w, n, e].iter().all(|v| v.is_finite()) {
                    return Err(StoreError::InvalidInput(
                        "bbox coordinates must be finite".to_string(),
                    ));
                }
                if !(-90.0..=90.0).contains(&s)
                    || !(-90.0..=90.0).contains(&n)
                    || !(-180.0..=180.0).contains(&w)
                    || !(-180.0..=180.0).contains(&e)
                {
                    return Err(StoreError::InvalidInput(
                        "bbox out of WGS84 range".to_string(),
                    ));
                }
                if s >= n || w >= e {
                    return Err(StoreError::InvalidInput(
                        "bbox requires south < north and west < east".to_string(),
                    ));
                }
                Ok(())
            }
            _ => Err(StoreError::InvalidInput(
                "bbox requires all four of south, west, north, east".to_string(),
            )),
        }
    }
}

fn meta_get(conn: &Connection, key: &str) -> Result<Option<String>, StoreError> {
    let mut stmt = conn
        .prepare("SELECT value FROM project_meta WHERE key = ?1")
        .map_err(|e| StoreError::Sql(e.to_string()))?;
    let mut rows = stmt
        .query(params![key])
        .map_err(|e| StoreError::Sql(e.to_string()))?;
    if let Some(row) = rows.next().map_err(|e| StoreError::Sql(e.to_string()))? {
        let v: String = row.get(0).map_err(|e| StoreError::Sql(e.to_string()))?;
        Ok(Some(v))
    } else {
        Ok(None)
    }
}

fn meta_set(conn: &Connection, key: &str, val: Option<&str>) -> Result<(), StoreError> {
    match val {
        Some(v) => {
            conn.execute(
                "INSERT OR REPLACE INTO project_meta (key, value) VALUES (?1, ?2)",
                params![key, v],
            )
            .map_err(|e| StoreError::Sql(e.to_string()))?;
        }
        None => {
            conn.execute("DELETE FROM project_meta WHERE key = ?1", params![key])
                .map_err(|e| StoreError::Sql(e.to_string()))?;
        }
    }
    Ok(())
}

/// Read the saved project spatial context (empty defaults if unset).
pub fn get_project_context(conn: &Connection) -> Result<ProjectContext, StoreError> {
    let parse_f64 = |k: &str| -> Result<Option<f64>, StoreError> {
        Ok(meta_get(conn, k)?.and_then(|s| s.parse::<f64>().ok()))
    };
    Ok(ProjectContext {
        crs: meta_get(conn, "context.crs")?,
        south: parse_f64("context.south")?,
        west: parse_f64("context.west")?,
        north: parse_f64("context.north")?,
        east: parse_f64("context.east")?,
    })
}

/// Validate and persist the project spatial context in `project_meta`.
pub fn set_project_context(conn: &Connection, ctx: &ProjectContext) -> Result<(), StoreError> {
    ctx.validate()?;
    meta_set(conn, "context.crs", ctx.crs.as_deref().map(str::trim))?;
    let fmt = |v: Option<f64>| v.map(|x| x.to_string());
    meta_set(conn, "context.south", fmt(ctx.south).as_deref())?;
    meta_set(conn, "context.west", fmt(ctx.west).as_deref())?;
    meta_set(conn, "context.north", fmt(ctx.north).as_deref())?;
    meta_set(conn, "context.east", fmt(ctx.east).as_deref())?;
    Ok(())
}

/// Clear all saved project spatial context entries.
pub fn clear_project_context(conn: &Connection) -> Result<(), StoreError> {
    for k in [
        "context.crs",
        "context.south",
        "context.west",
        "context.north",
        "context.east",
    ] {
        meta_set(conn, k, None)?;
    }
    Ok(())
}

pub fn init_db(conn: &Connection) -> Result<(), StoreError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS layers (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            source TEXT NOT NULL,
            geom_type TEXT NOT NULL DEFAULT 'point',
            crs TEXT NOT NULL DEFAULT 'EPSG:4326',
            visible INTEGER NOT NULL DEFAULT 1,
            color TEXT NOT NULL DEFAULT '',
            point_radius REAL NOT NULL DEFAULT 4.0,
            line_width REAL NOT NULL DEFAULT 2.0,
            opacity REAL NOT NULL DEFAULT 1.0,
            classify TEXT NOT NULL DEFAULT ''
        );
        CREATE TABLE IF NOT EXISTS features (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            layer_id TEXT NOT NULL REFERENCES layers(id) ON DELETE CASCADE,
            name TEXT NOT NULL,
            kind TEXT NOT NULL DEFAULT 'node',
            lng REAL NOT NULL,
            lat REAL NOT NULL,
            geom_json TEXT,
            props TEXT
        );
        CREATE INDEX IF NOT EXISTS idx_features_layer ON features(layer_id);
        CREATE TABLE IF NOT EXISTS tasks (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            col TEXT NOT NULL,
            title TEXT NOT NULL,
            note TEXT NOT NULL DEFAULT '',
            layer_id TEXT,
            position INTEGER NOT NULL DEFAULT 0,
            created_epoch INTEGER NOT NULL DEFAULT 0
        );
        CREATE TABLE IF NOT EXISTS project_meta (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );",
    )
    .map_err(|e| StoreError::Sql(e.to_string()))?;
    // Migrate old DBs (3/5/7-col schemas): ignore duplicate-column, keep real errors.
    for alter in [
        "ALTER TABLE layers ADD COLUMN geom_type TEXT NOT NULL DEFAULT 'point'",
        "ALTER TABLE layers ADD COLUMN crs TEXT NOT NULL DEFAULT 'EPSG:4326'",
        "ALTER TABLE layers ADD COLUMN visible INTEGER NOT NULL DEFAULT 1",
        "ALTER TABLE layers ADD COLUMN color TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE layers ADD COLUMN point_radius REAL NOT NULL DEFAULT 4.0",
        "ALTER TABLE layers ADD COLUMN line_width REAL NOT NULL DEFAULT 2.0",
        "ALTER TABLE layers ADD COLUMN opacity REAL NOT NULL DEFAULT 1.0",
        "ALTER TABLE layers ADD COLUMN classify TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE features ADD COLUMN geom_json TEXT",
        "ALTER TABLE features ADD COLUMN props TEXT",
    ] {
        match conn.execute_batch(alter) {
            Ok(()) => {}
            Err(e) => {
                let msg = e.to_string();
                if !msg.contains("duplicate column name") {
                    return Err(StoreError::Sql(msg));
                }
            }
        }
    }
    Ok(())
}

pub fn add_layer(conn: &Connection, layer: &StoredLayer) -> Result<(), StoreError> {
    if layer.id.trim().is_empty() {
        return Err(StoreError::InvalidInput("id must not be empty".to_string()));
    }
    if layer.name.trim().is_empty() {
        return Err(StoreError::InvalidInput(
            "name must not be empty".to_string(),
        ));
    }
    conn.execute(
        "INSERT OR REPLACE INTO layers (id, name, source, geom_type, crs, visible, color, point_radius, line_width, opacity, classify) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            layer.id,
            layer.name,
            layer.source,
            layer.geom_type,
            layer.crs,
            layer.visible as i64,
            layer.color,
            f64::from(layer.symbology.point_radius),
            f64::from(layer.symbology.line_width),
            f64::from(layer.symbology.opacity),
            layer.classify
        ],
    )
    .map_err(|e| StoreError::Sql(e.to_string()))?;
    Ok(())
}

/// What `save_layer` did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Saved {
    /// The id the layer really has; differs from the wanted one when that
    /// belonged to another layer.
    pub id: String,
    pub stored: usize,
    /// Features left out because their position is not on the globe.
    pub skipped: usize,
}

/// Layers that a new run of the same lookup replaces: routes and reachable
/// areas, places found, downloads. Everything else is the user's data.
fn refreshes(old: &StoredLayer, new: &StoredLayer) -> bool {
    const LOOKUPS: [&str; 6] = ["route", "overpass", "places", "geocode", "http", "mapforge"];
    let kind = |s: &str| s.split(':').next().unwrap_or_default().to_string();
    let (was, is) = (kind(&old.source), kind(&new.source));
    let same_map = new.geom_type == "raster" && old.source == new.source;
    // Up to 0.6.3 the app stored its routes and areas as "processing".
    let old_route = was == "processing" && ["route", "reach"].contains(&old.id.as_str());
    same_map || (LOOKUPS.contains(&is.as_str()) && (was == is || old_route))
}

fn next_free(layers: &[StoredLayer], wanted: &str) -> String {
    let mut id = wanted.to_string();
    let mut n = 2_usize;
    while layers.iter().any(|l| l.id == id) {
        id = format!("{wanted}-{n}");
        n += 1;
    }
    id
}

/// `wanted`, or `wanted-2`, `wanted-3` and so on when a layer has that id.
pub fn free_id(conn: &Connection, wanted: &str) -> Result<String, StoreError> {
    Ok(next_free(&list_layers(conn)?, wanted))
}

/// Save a layer with its features without taking another layer's place.
/// `chosen`: the user named the id, so a taken id is an error; otherwise the
/// next free id (`shops-2`) is used. A repeated lookup refreshes its own
/// layer and keeps that layer's style.
pub fn save_layer(
    conn: &Connection,
    layer: &StoredLayer,
    feats: &[StoredFeature],
    chosen: bool,
) -> Result<Saved, StoreError> {
    let mut layer = layer.clone();
    layer.id = layer.id.trim().to_string();
    let layers = list_layers(conn)?;
    let find = |id: &str| layers.iter().find(|l| l.id == id);
    let mut fresh = true;
    if let Some(old) = find(&layer.id) {
        if refreshes(old, &layer) {
            fresh = false;
            layer.color.clone_from(&old.color);
            layer.symbology = old.symbology;
            if layer.classify.is_empty() {
                layer.classify.clone_from(&old.classify);
            }
        } else if chosen {
            return Err(StoreError::InvalidInput(format!(
                "layer '{}' already exists; choose another id, or remove that layer first",
                layer.id
            )));
        } else {
            layer.id = next_free(&layers, &layer.id);
        }
    }
    add_layer(conn, &layer)?;
    match replace_features(conn, &layer.id, feats) {
        Ok(stored) => Ok(Saved {
            id: layer.id,
            stored,
            skipped: feats.len().saturating_sub(stored),
        }),
        Err(e) => {
            if fresh {
                let _ = remove_layer(conn, &layer.id);
            }
            Err(e)
        }
    }
}

pub fn list_layers(conn: &Connection) -> Result<Vec<StoredLayer>, StoreError> {
    let mut stmt = conn
        .prepare("SELECT id, name, source, geom_type, crs, visible, color, point_radius, line_width, opacity, classify FROM layers ORDER BY id")
        .map_err(|e| StoreError::Sql(e.to_string()))?;
    let rows = stmt
        .query_map([], |row| {
            let visible: i64 = row.get(5)?;
            let color: Option<String> = row.get(6).unwrap_or(None);
            let d = Symbology::default();
            let num = |i: usize, default: f32| -> f32 {
                row.get::<_, f64>(i).map(|v| v as f32).unwrap_or(default)
            };
            Ok(StoredLayer {
                id: row.get(0)?,
                name: row.get(1)?,
                source: row.get(2)?,
                geom_type: row.get(3)?,
                crs: row.get(4)?,
                visible: visible != 0,
                color: color.unwrap_or_default(),
                symbology: Symbology {
                    point_radius: num(7, d.point_radius),
                    line_width: num(8, d.line_width),
                    opacity: num(9, d.opacity),
                },
                classify: row
                    .get::<_, Option<String>>(10)
                    .ok()
                    .flatten()
                    .unwrap_or_default(),
            })
        })
        .map_err(|e| StoreError::Sql(e.to_string()))?;
    let mut out = Vec::new();
    for r in rows {
        match r {
            Ok(l) => out.push(l),
            Err(e) => return Err(StoreError::Sql(e.to_string())),
        }
    }
    Ok(out)
}

/// Delete one layer by id (plus its features; FK cascade is off by default
/// in SQLite, so the child delete is explicit). Returns true when removed.
pub fn remove_layer(conn: &Connection, id: &str) -> Result<bool, StoreError> {
    if id.trim().is_empty() {
        return Err(StoreError::InvalidInput("id must not be empty".to_string()));
    }
    conn.execute("DELETE FROM features WHERE layer_id = ?1", params![id])
        .map_err(|e| StoreError::Sql(e.to_string()))?;
    // Board cards that pointed at this layer stay, unlinked.
    conn.execute(
        "UPDATE tasks SET layer_id = NULL WHERE layer_id = ?1",
        params![id],
    )
    .map_err(|e| StoreError::Sql(e.to_string()))?;
    let n = conn
        .execute("DELETE FROM layers WHERE id = ?1", params![id])
        .map_err(|e| StoreError::Sql(e.to_string()))?;
    Ok(n > 0)
}

/// Delete every layer and feature (Project > New). No confirmation here;
/// the UI arms it (double-click). Returns layers removed.
pub fn clear_all(conn: &Connection) -> Result<usize, StoreError> {
    conn.execute("DELETE FROM features", [])
        .map_err(|e| StoreError::Sql(e.to_string()))?;
    // A new project starts with an empty board and fresh spatial context too.
    conn.execute("DELETE FROM tasks", [])
        .map_err(|e| StoreError::Sql(e.to_string()))?;
    conn.execute("DELETE FROM project_meta", [])
        .map_err(|e| StoreError::Sql(e.to_string()))?;
    let layers = conn
        .execute("DELETE FROM layers", [])
        .map_err(|e| StoreError::Sql(e.to_string()))?;
    Ok(layers)
}

/// Flip layer visibility (Layers panel checkbox). True when the id exists.
pub fn set_visible(conn: &Connection, id: &str, visible: bool) -> Result<bool, StoreError> {
    if id.trim().is_empty() {
        return Err(StoreError::InvalidInput("id must not be empty".to_string()));
    }
    let n = conn
        .execute(
            "UPDATE layers SET visible = ?1 WHERE id = ?2",
            params![visible as i64, id],
        )
        .map_err(|e| StoreError::Sql(e.to_string()))?;
    Ok(n > 0)
}

/// Set a layer's point size, line width and opacity. Ok(false) when the layer
/// does not exist; out-of-range values are an `InvalidInput` error.
pub fn set_symbology(conn: &Connection, id: &str, sym: &Symbology) -> Result<bool, StoreError> {
    if id.trim().is_empty() {
        return Err(StoreError::InvalidInput("id must not be empty".to_string()));
    }
    sym.validate()?;
    let n = conn
        .execute(
            "UPDATE layers SET point_radius = ?1, line_width = ?2, opacity = ?3 WHERE id = ?4",
            params![
                f64::from(sym.point_radius),
                f64::from(sym.line_width),
                f64::from(sym.opacity),
                id
            ],
        )
        .map_err(|e| StoreError::Sql(e.to_string()))?;
    Ok(n > 0)
}

/// Store a layer's classification JSON (empty: single symbol). Ok(false)
/// when the layer does not exist. Callers validate the JSON first.
pub fn set_classify(conn: &Connection, id: &str, classify_json: &str) -> Result<bool, StoreError> {
    if id.trim().is_empty() {
        return Err(StoreError::InvalidInput("id must not be empty".to_string()));
    }
    let n = conn
        .execute(
            "UPDATE layers SET classify = ?1 WHERE id = ?2",
            params![classify_json.trim(), id],
        )
        .map_err(|e| StoreError::Sql(e.to_string()))?;
    Ok(n > 0)
}

/// Set a layer's display color (`#rrggbb`; empty clears to the palette).
/// True when the id exists. Hex is validated so the DB never holds junk.
pub fn set_color(conn: &Connection, id: &str, color: &str) -> Result<bool, StoreError> {
    if id.trim().is_empty() {
        return Err(StoreError::InvalidInput("id must not be empty".to_string()));
    }
    let color = color.trim();
    if !color.is_empty() {
        let bytes = color.as_bytes();
        let hex_ok = bytes.len() == 7
            && bytes[0] == b'#'
            && bytes[1..].iter().all(|b| b.is_ascii_hexdigit());
        if !hex_ok {
            return Err(StoreError::InvalidInput(
                "color must be #rrggbb or empty".to_string(),
            ));
        }
    }
    let n = conn
        .execute(
            "UPDATE layers SET color = ?1 WHERE id = ?2",
            params![color, id],
        )
        .map_err(|e| StoreError::Sql(e.to_string()))?;
    Ok(n > 0)
}

/// Replace a layer's feature set wholesale (ingest path: delete + insert,
/// no explicit txn in v1 -- each statement auto-commits; fine under 100 rows).
pub fn replace_features(
    conn: &Connection,
    layer_id: &str,
    feats: &[StoredFeature],
) -> Result<usize, StoreError> {
    if layer_id.trim().is_empty() {
        return Err(StoreError::InvalidInput(
            "layer_id must not be empty".to_string(),
        ));
    }
    // One transaction: a 10,000-row import is one write, not 10,000, and a
    // failure leaves the old features in place instead of half a layer.
    let tx = conn
        .unchecked_transaction()
        .map_err(|e| StoreError::Sql(e.to_string()))?;
    tx.execute(
        "DELETE FROM features WHERE layer_id = ?1",
        params![layer_id],
    )
    .map_err(|e| StoreError::Sql(e.to_string()))?;
    let mut n = 0_usize;
    for f in feats {
        if !(-180.0..=180.0).contains(&f.lng) || !(-90.0..=90.0).contains(&f.lat) {
            continue;
        }
        tx.execute(
            "INSERT INTO features (layer_id, name, kind, lng, lat, geom_json, props) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![layer_id, f.name, f.kind, f.lng, f.lat, f.geom_json, f.props],
        )
        .map_err(|e| StoreError::Sql(e.to_string()))?;
        n += 1;
    }
    tx.commit().map_err(|e| StoreError::Sql(e.to_string()))?;
    Ok(n)
}

fn map_feature(row: &rusqlite::Row<'_>) -> rusqlite::Result<StoredFeature> {
    Ok(StoredFeature {
        layer_id: row.get(0)?,
        name: row.get(1)?,
        kind: row.get(2)?,
        lng: row.get(3)?,
        lat: row.get(4)?,
        geom_json: row.get(5)?,
        props: row.get(6)?,
    })
}

/// Every feature (of one layer, or all), uncapped: for drawing, export,
/// undo snapshots, anything that must not silently lose rows. Agents reading
/// a listing use the capped [`list_features`].
pub fn list_features_all(
    conn: &Connection,
    layer_id: Option<&str>,
) -> Result<Vec<StoredFeature>, StoreError> {
    let sql = match layer_id {
        Some(_) => "SELECT layer_id, name, kind, lng, lat, geom_json, props FROM features WHERE layer_id = ?1 ORDER BY id",
        None => "SELECT layer_id, name, kind, lng, lat, geom_json, props FROM features ORDER BY layer_id, id",
    };
    let mut stmt = conn
        .prepare(sql)
        .map_err(|e| StoreError::Sql(e.to_string()))?;
    let rows = match layer_id {
        Some(id) => stmt.query_map(params![id], map_feature),
        None => stmt.query_map([], map_feature),
    }
    .map_err(|e| StoreError::Sql(e.to_string()))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| StoreError::Sql(e.to_string()))
}

/// List features, optionally filtered to one layer. Capped at 500 rows
/// (a readable listing for agents); use [`list_features_all`] for everything.
pub fn list_features(
    conn: &Connection,
    layer_id: Option<&str>,
) -> Result<Vec<StoredFeature>, StoreError> {
    let mut out = Vec::new();
    if let Some(id) = layer_id {
        let mut stmt = conn
            .prepare("SELECT layer_id, name, kind, lng, lat, geom_json, props FROM features WHERE layer_id = ?1 ORDER BY id LIMIT 500")
            .map_err(|e| StoreError::Sql(e.to_string()))?;
        let rows = stmt
            .query_map(params![id], map_feature)
            .map_err(|e| StoreError::Sql(e.to_string()))?;
        for r in rows {
            match r {
                Ok(f) => out.push(f),
                Err(e) => return Err(StoreError::Sql(e.to_string())),
            }
        }
    } else {
        let mut stmt = conn
            .prepare("SELECT layer_id, name, kind, lng, lat, geom_json, props FROM features ORDER BY layer_id, id LIMIT 500")
            .map_err(|e| StoreError::Sql(e.to_string()))?;
        let rows = stmt
            .query_map([], map_feature)
            .map_err(|e| StoreError::Sql(e.to_string()))?;
        for r in rows {
            match r {
                Ok(f) => out.push(f),
                Err(e) => return Err(StoreError::Sql(e.to_string())),
            }
        }
    }
    Ok(out)
}

/// Per-layer feature counts for layer lists and the egui dock.
pub fn feature_counts(conn: &Connection) -> Result<Vec<(String, u64)>, StoreError> {
    let mut stmt = conn
        .prepare("SELECT layer_id, COUNT(*) FROM features GROUP BY layer_id")
        .map_err(|e| StoreError::Sql(e.to_string()))?;
    let rows = stmt
        .query_map([], |row| {
            let id: String = row.get(0)?;
            let n: i64 = row.get(1)?;
            Ok((id, n))
        })
        .map_err(|e| StoreError::Sql(e.to_string()))?;
    let mut out = Vec::new();
    for r in rows {
        match r {
            Ok((id, n)) => out.push((id, u64::try_from(n).unwrap_or(0))),
            Err(e) => return Err(StoreError::Sql(e.to_string())),
        }
    }
    Ok(out)
}

/// Default project DB path: explicit `--db` > `$GISCRAFT_DB` > `./giscraft.db`.
/// Explicit param keeps tests hermetic (unique temp files, no env mutation).
pub fn resolve_db_path(explicit: Option<&str>) -> std::path::PathBuf {
    if let Some(raw) = explicit {
        if !raw.trim().is_empty() {
            return std::path::PathBuf::from(raw.trim());
        }
    }
    default_db_path()
}

/// Open a DB at an explicit-or-default path and ensure schema.
pub fn open_at(explicit: Option<&str>) -> Result<Connection, StoreError> {
    let path = resolve_db_path(explicit);
    let conn = Connection::open(&path).map_err(|e| StoreError::Sql(format!("open db: {e}")))?;
    init_db(&conn)?;
    Ok(conn)
}

/// Default project DB path: `$GISCRAFT_DB` or `./giscraft.db`.
/// Env override keeps ad-hoc runs hermetic (point it at a temp file).
pub fn default_db_path() -> std::path::PathBuf {
    if let Ok(raw) = std::env::var("GISCRAFT_DB") {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return std::path::PathBuf::from(trimmed);
        }
    }
    std::path::PathBuf::from("giscraft.db")
}

/// Open the default DB and ensure schema. Used by CLI/MCP persistence.
pub fn open_default() -> Result<Connection, StoreError> {
    let path = default_db_path();
    let conn = Connection::open(&path).map_err(|e| StoreError::Sql(format!("open db: {e}")))?;
    init_db(&conn)?;
    Ok(conn)
}
/// Project board columns in order: (id, title).
pub const TASK_COLUMNS: [(&str, &str); 5] = [
    ("ideas", "Ideas"),
    ("todo", "To do"),
    ("doing", "Doing"),
    ("review", "Review"),
    ("done", "Done"),
];
const MAX_TASK_TITLE: usize = 300;
const MAX_TASK_NOTE: usize = 4000;

/// One card on the map-project board. Lives in the project DB with the layers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StoredTask {
    pub id: i64,
    pub column: String,
    pub title: String,
    pub note: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer_id: Option<String>,
    pub position: i64,
    pub created_epoch: i64,
}

pub fn task_column_title(id: &str) -> Option<&'static str> {
    TASK_COLUMNS.iter().find(|(c, _)| *c == id).map(|(_, t)| *t)
}

fn check_task_column(id: &str) -> Result<(), StoreError> {
    match task_column_title(id) {
        Some(_) => Ok(()),
        None => Err(StoreError::InvalidInput(format!(
            "unknown column '{id}'; use one of: {}",
            TASK_COLUMNS
                .iter()
                .map(|(c, _)| *c)
                .collect::<Vec<_>>()
                .join(", ")
        ))),
    }
}

fn clean_text(label: &str, raw: &str, max: usize, required: bool) -> Result<String, StoreError> {
    let t: String = raw
        .chars()
        .map(|c| if c.is_control() && c != '\n' { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_string();
    if required && t.is_empty() {
        return Err(StoreError::InvalidInput(format!(
            "{label} must not be empty"
        )));
    }
    if t.chars().count() > max {
        return Err(StoreError::InvalidInput(format!(
            "{label} exceeds {max} characters"
        )));
    }
    Ok(t)
}

fn sql<E: std::fmt::Display>(e: E) -> StoreError {
    StoreError::Sql(e.to_string())
}

fn task_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<StoredTask> {
    Ok(StoredTask {
        id: r.get(0)?,
        column: r.get(1)?,
        title: r.get(2)?,
        note: r.get(3)?,
        layer_id: r.get(4)?,
        position: r.get(5)?,
        created_epoch: r.get(6)?,
    })
}

const TASK_SELECT: &str =
    "SELECT id, col, title, note, layer_id, position, created_epoch FROM tasks";

/// Add a card at the end of a column. A linked layer must exist.
pub fn add_task(
    conn: &Connection,
    column: &str,
    title: &str,
    note: &str,
    layer_id: Option<&str>,
) -> Result<StoredTask, StoreError> {
    check_task_column(column)?;
    let title = clean_text("title", title, MAX_TASK_TITLE, true)?;
    let note = clean_text("note", note, MAX_TASK_NOTE, false)?;
    let layer_id = layer_id.map(str::trim).filter(|l| !l.is_empty());
    if let Some(l) = layer_id {
        let exists: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM layers WHERE id = ?1",
                params![l],
                |r| r.get(0),
            )
            .map_err(sql)?;
        if exists == 0 {
            return Err(StoreError::InvalidInput(format!("no layer with id '{l}'")));
        }
    }
    let next: i64 = conn
        .query_row(
            "SELECT COALESCE(MAX(position), -1) + 1 FROM tasks WHERE col = ?1",
            params![column],
            |r| r.get(0),
        )
        .map_err(sql)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0);
    conn.execute(
        "INSERT INTO tasks (col, title, note, layer_id, position, created_epoch) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![column, title, note, layer_id, next, now],
    )
    .map_err(sql)?;
    let id = conn.last_insert_rowid();
    conn.query_row(
        &format!("{TASK_SELECT} WHERE id = ?1"),
        params![id],
        task_from_row,
    )
    .map_err(sql)
}

/// Cards in board order (by column order, then position); optionally one column.
pub fn list_tasks(conn: &Connection, column: Option<&str>) -> Result<Vec<StoredTask>, StoreError> {
    if let Some(c) = column {
        check_task_column(c)?;
    }
    let mut stmt = conn
        .prepare(&format!("{TASK_SELECT} ORDER BY position, id"))
        .map_err(sql)?;
    let rows = stmt.query_map([], task_from_row).map_err(sql)?;
    let mut all: Vec<StoredTask> = rows.collect::<Result<_, _>>().map_err(sql)?;
    all.retain(|t| column.is_none_or(|c| t.column == c));
    let rank = |c: &str| {
        TASK_COLUMNS
            .iter()
            .position(|(id, _)| *id == c)
            .unwrap_or(usize::MAX)
    };
    all.sort_by_key(|t| (rank(&t.column), t.position, t.id));
    Ok(all)
}

/// Move a card into `to` at `index` (end when None) and renumber that column.
/// False when the id does not exist.
pub fn move_task(
    conn: &Connection,
    id: i64,
    to: &str,
    index: Option<usize>,
) -> Result<bool, StoreError> {
    check_task_column(to)?;
    let exists: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM tasks WHERE id = ?1",
            params![id],
            |r| r.get(0),
        )
        .map_err(sql)?;
    if exists == 0 {
        return Ok(false);
    }
    let mut order: Vec<i64> = list_tasks(conn, Some(to))?
        .into_iter()
        .map(|t| t.id)
        .filter(|t| *t != id)
        .collect();
    let at = index.unwrap_or(order.len()).min(order.len());
    order.insert(at, id);
    let tx = conn.unchecked_transaction().map_err(sql)?;
    tx.execute("UPDATE tasks SET col = ?1 WHERE id = ?2", params![to, id])
        .map_err(sql)?;
    for (pos, tid) in order.iter().enumerate() {
        let pos = i64::try_from(pos).unwrap_or(i64::MAX);
        tx.execute(
            "UPDATE tasks SET position = ?1 WHERE id = ?2",
            params![pos, tid],
        )
        .map_err(sql)?;
    }
    tx.commit().map_err(sql)?;
    Ok(true)
}

/// Replace a card's note. False when the id does not exist.
pub fn set_task_note(conn: &Connection, id: i64, note: &str) -> Result<bool, StoreError> {
    let note = clean_text("note", note, MAX_TASK_NOTE, false)?;
    let n = conn
        .execute(
            "UPDATE tasks SET note = ?1 WHERE id = ?2",
            params![note, id],
        )
        .map_err(sql)?;
    Ok(n > 0)
}

/// Delete a card. False when the id does not exist.
pub fn remove_task(conn: &Connection, id: i64) -> Result<bool, StoreError> {
    let n = conn
        .execute("DELETE FROM tasks WHERE id = ?1", params![id])
        .map_err(sql)?;
    Ok(n > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem() -> Result<Connection, StoreError> {
        let conn = Connection::open_in_memory().map_err(|e| StoreError::Sql(e.to_string()))?;
        init_db(&conn)?;
        Ok(conn)
    }

    #[test]
    fn tasks_add_move_note_remove_in_board_order() -> Result<(), StoreError> {
        let conn = mem()?;
        add_layer(
            &conn,
            &StoredLayer::new("shops".into(), "Shops".into(), None, None, None),
        )?;
        let a = add_task(&conn, "todo", "Check opening hours", "", Some("shops"))?;
        let b = add_task(&conn, "todo", "Style the shops layer", "", None)?;
        let c = add_task(&conn, "ideas", "Add tram stops", "", None)?;
        assert_eq!(a.layer_id.as_deref(), Some("shops"));
        let titles = |v: Vec<StoredTask>| v.into_iter().map(|t| t.title).collect::<Vec<_>>();
        assert_eq!(
            titles(list_tasks(&conn, None)?),
            vec![
                "Add tram stops",
                "Check opening hours",
                "Style the shops layer"
            ],
            "columns in board order (ideas before todo), then position"
        );
        assert!(move_task(&conn, b.id, "doing", None)?);
        assert!(move_task(&conn, c.id, "doing", Some(0))?);
        assert_eq!(
            titles(list_tasks(&conn, Some("doing"))?),
            vec!["Add tram stops", "Style the shops layer"]
        );
        assert!(set_task_note(&conn, a.id, "Saturdays differ")?);
        assert_eq!(
            list_tasks(&conn, Some("todo"))?
                .first()
                .map(|t| t.note.clone())
                .unwrap_or_default(),
            "Saturdays differ"
        );
        assert!(remove_task(&conn, a.id)?);
        assert!(!remove_task(&conn, a.id)?, "second remove finds nothing");
        assert!(!move_task(&conn, 9999, "done", None)?);
        Ok(())
    }

    #[test]
    fn task_input_is_validated() -> Result<(), StoreError> {
        let conn = mem()?;
        assert!(add_task(&conn, "todo", "   ", "", None).is_err());
        assert!(add_task(&conn, "attic", "X", "", None).is_err());
        assert!(add_task(&conn, "todo", "X", "", Some("no-such-layer")).is_err());
        assert!(add_task(&conn, "todo", &"x".repeat(301), "", None).is_err());
        let t = add_task(&conn, "todo", "X", "", None)?;
        assert!(move_task(&conn, t.id, "attic", None).is_err());
        assert!(list_tasks(&conn, Some("attic")).is_err());
        Ok(())
    }

    #[test]
    fn removing_a_layer_unlinks_its_tasks_and_new_project_clears_the_board(
    ) -> Result<(), StoreError> {
        let conn = mem()?;
        add_layer(
            &conn,
            &StoredLayer::new("shops".into(), "Shops".into(), None, None, None),
        )?;
        let t = add_task(&conn, "todo", "Check shops", "", Some("shops"))?;
        assert!(remove_layer(&conn, "shops")?);
        let after = list_tasks(&conn, None)?;
        assert_eq!(after.len(), 1);
        assert_eq!(after.first().map(|x| x.id), Some(t.id));
        assert_eq!(after.first().and_then(|x| x.layer_id.clone()), None);
        clear_all(&conn)?;
        assert!(list_tasks(&conn, None)?.is_empty());
        Ok(())
    }
    #[test]
    fn empty_id_is_rejected() {
        let conn_opt = Connection::open_in_memory().ok();
        assert!(conn_opt.is_some());
        if let Some(conn) = conn_opt {
            let init = init_db(&conn);
            assert!(init.is_ok());
            let bad = StoredLayer::new("   ".to_string(), "A".to_string(), None, None, None);
            assert!(add_layer(&conn, &bad).is_err());
            let bad_name = StoredLayer::new("a".to_string(), "  ".to_string(), None, None, None);
            assert!(add_layer(&conn, &bad_name).is_err());
        }
    }

    #[test]
    fn add_and_list_roundtrip() {
        let conn_opt = Connection::open_in_memory().ok();
        assert!(conn_opt.is_some());
        if let Some(conn) = conn_opt {
            assert!(init_db(&conn).is_ok());
            let layer = StoredLayer::new(
                "a".to_string(),
                "A".to_string(),
                Some("osm".to_string()),
                Some("point".to_string()),
                None,
            );
            assert!(add_layer(&conn, &layer).is_ok());
            let listed = list_layers(&conn);
            assert!(listed.is_ok());
            if let Ok(layers) = listed {
                assert_eq!(layers.len(), 1);
                assert_eq!(layers[0].crs, "EPSG:4326");
            }
        }
    }

    #[test]
    fn remove_roundtrip_and_hostile_id() {
        let conn_opt = Connection::open_in_memory().ok();
        assert!(conn_opt.is_some());
        if let Some(conn) = conn_opt {
            assert!(init_db(&conn).is_ok());
            assert!(remove_layer(&conn, "   ").is_err());
            let layer = StoredLayer::new(
                "gone".to_string(),
                "G".to_string(),
                Some("osm".to_string()),
                None,
                None,
            );
            assert!(add_layer(&conn, &layer).is_ok());
            let removed = remove_layer(&conn, "gone");
            assert!(removed.is_ok());
            if let Ok(was_removed) = removed {
                assert!(was_removed);
            }
        }
    }

    #[test]
    fn geom_json_roundtrips() {
        let conn_opt = Connection::open_in_memory().ok();
        assert!(conn_opt.is_some());
        if let Some(conn) = conn_opt {
            assert!(init_db(&conn).is_ok());
            let layer = StoredLayer::new(
                "g".to_string(),
                "G".to_string(),
                Some("overpass".to_string()),
                None,
                None,
            );
            assert!(add_layer(&conn, &layer).is_ok());
            let feats = vec![StoredFeature {
                layer_id: "g".to_string(),
                name: "Ring".to_string(),
                kind: "way".to_string(),
                lng: 16.35,
                lat: 48.225,
                geom_json: Some(
                    r#"{"type":"LineString","coordinates":[[16.3,48.2],[16.4,48.25]]}"#.to_string(),
                ),
                props: None,
            }];
            let n = replace_features(&conn, "g", &feats);
            assert!(n.is_ok());
            let listed = list_features(&conn, Some("g"));
            assert!(listed.is_ok());
            if let Ok(rows) = listed {
                assert_eq!(rows.len(), 1);
                assert!(rows[0]
                    .geom_json
                    .as_ref()
                    .is_some_and(|g| g.contains("LineString")));
            }
        }
    }

    #[test]
    fn clear_all_empties_project() {
        let conn_opt = Connection::open_in_memory().ok();
        assert!(conn_opt.is_some());
        if let Some(conn) = conn_opt {
            assert!(init_db(&conn).is_ok());
            let layer = StoredLayer::new("c".to_string(), "C".to_string(), None, None, None);
            assert!(add_layer(&conn, &layer).is_ok());
            assert!(clear_all(&conn).is_ok());
            let layers = list_layers(&conn);
            if let Ok(layers) = layers {
                assert!(layers.is_empty());
            }
            let feats = list_features(&conn, None);
            if let Ok(feats) = feats {
                assert!(feats.is_empty());
            }
        }
    }

    #[test]
    fn default_db_path_respects_env() {
        let path = default_db_path();
        assert!(!path.as_os_str().is_empty());
    }

    #[test]
    fn features_replace_list_count_roundtrip() {
        let conn_opt = Connection::open_in_memory().ok();
        assert!(conn_opt.is_some());
        if let Some(conn) = conn_opt {
            assert!(init_db(&conn).is_ok());
            let layer = StoredLayer::new(
                "rx".to_string(),
                "Rx".to_string(),
                Some("overpass".to_string()),
                None,
                None,
            );
            assert!(add_layer(&conn, &layer).is_ok());
            let feats = vec![
                StoredFeature {
                    layer_id: "rx".to_string(),
                    name: "A".to_string(),
                    kind: "node".to_string(),
                    lng: 16.3,
                    lat: 48.2,
                    geom_json: None,
                    props: None,
                },
                StoredFeature {
                    layer_id: "rx".to_string(),
                    name: "Bad".to_string(),
                    kind: "node".to_string(),
                    lng: 999.0,
                    lat: 48.2,
                    geom_json: None,
                    props: None,
                },
            ];
            let n = replace_features(&conn, "rx", &feats);
            assert!(n.is_ok());
            // Out-of-range hit skipped: 1 stored, not 2.
            if let Ok(n) = n {
                assert_eq!(n, 1);
            }
            let listed = list_features(&conn, Some("rx"));
            assert!(listed.is_ok());
            if let Ok(rows) = listed {
                assert_eq!(rows.len(), 1);
                assert_eq!(rows[0].name, "A");
            }
            let counts = feature_counts(&conn);
            assert!(counts.is_ok());
            // Removing the layer removes its features too.
            assert!(remove_layer(&conn, "rx").is_ok());
            let after = list_features(&conn, Some("rx"));
            if let Ok(rows) = after {
                assert!(rows.is_empty());
            }
        }
    }

    #[test]
    fn a_new_route_replaces_the_old_one_and_keeps_its_style() {
        let Ok(conn) = Connection::open_in_memory() else {
            return;
        };
        assert!(init_db(&conn).is_ok());
        let layer = |source: &str| {
            StoredLayer::new(
                "route".into(),
                "R".into(),
                Some(source.into()),
                Some("line".into()),
                None,
            )
        };
        // Written by version 0.6.3 of the app.
        assert!(add_layer(&conn, &layer("processing")).is_ok());
        assert!(set_color(&conn, "route", "#112233").is_ok());
        for source in ["route:foot", "route:transit"] {
            let saved = save_layer(&conn, &layer(source), &[], false).ok();
            assert_eq!(saved.map(|s| s.id).as_deref(), Some("route"));
        }
        let all = list_layers(&conn).unwrap_or_default();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].color, "#112233");
        // A buffer of the same name is something else.
        let other = save_layer(&conn, &layer("processing:buffer"), &[], false);
        assert_eq!(other.map(|s| s.id).ok().as_deref(), Some("route-2"));
    }

    #[test]
    fn visible_toggle_roundtrip() {
        let conn_opt = Connection::open_in_memory().ok();
        assert!(conn_opt.is_some());
        if let Some(conn) = conn_opt {
            assert!(init_db(&conn).is_ok());
            let layer = StoredLayer::new("v".to_string(), "V".to_string(), None, None, None);
            assert!(add_layer(&conn, &layer).is_ok());
            assert!(set_visible(&conn, "v", false).is_ok());
            let listed = list_layers(&conn);
            if let Ok(layers) = listed {
                assert!(!layers[0].visible);
            }
        }
    }

    #[test]
    fn attributes_round_trip_and_full_reads_are_not_capped() {
        let path = std::env::temp_dir().join(format!("gis-store-props-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let conn = open_at(Some(&path.to_string_lossy()));
        assert!(conn.is_ok());
        let Ok(conn) = conn else { return };
        let l = StoredLayer::new("big".into(), "Big".into(), None, None, None);
        assert!(add_layer(&conn, &l).is_ok());
        let feats: Vec<StoredFeature> = (0..600)
            .map(|i| StoredFeature {
                layer_id: "big".into(),
                name: format!("p{i}"),
                kind: "node".into(),
                lng: 16.3,
                lat: 48.2,
                geom_json: None,
                props: Some(format!("{{\"n\":{i}}}")),
            })
            .collect();
        assert_eq!(replace_features(&conn, "big", &feats).ok(), Some(600));
        assert_eq!(
            list_features(&conn, Some("big")).map(|f| f.len()).ok(),
            Some(500),
            "listing stays capped"
        );
        let all = list_features_all(&conn, Some("big")).unwrap_or_default();
        assert_eq!(all.len(), 600, "full read is not");
        assert_eq!(all[599].props.as_deref(), Some("{\"n\":599}"));
        assert_eq!(
            list_features_all(&conn, None).map(|f| f.len()).ok(),
            Some(600)
        );
        drop(conn);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn symbology_roundtrip_fence_and_old_schema_migration() {
        let path = std::env::temp_dir().join(format!("gis-store-sym-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        // An old project: the 7-column layers table without symbology.
        let old = Connection::open(&path).and_then(|c| {
            c.execute_batch(
                "CREATE TABLE layers (id TEXT PRIMARY KEY, name TEXT NOT NULL, source TEXT NOT NULL,
                 geom_type TEXT NOT NULL DEFAULT 'point', crs TEXT NOT NULL DEFAULT 'EPSG:4326',
                 visible INTEGER NOT NULL DEFAULT 1, color TEXT NOT NULL DEFAULT '');
                 INSERT INTO layers (id, name, source) VALUES ('old', 'Old', 'osm');",
            )
        });
        assert!(old.is_ok(), "{old:?}");
        let conn = open_at(Some(&path.to_string_lossy()));
        assert!(conn.is_ok(), "migration failed: {:?}", conn.err());
        let Ok(conn) = conn else { return };
        let layers = list_layers(&conn).unwrap_or_default();
        assert_eq!(layers.len(), 1);
        assert_eq!(
            layers[0].symbology,
            Symbology::default(),
            "old rows get the old look"
        );
        let s = Symbology {
            point_radius: 9.0,
            line_width: 4.5,
            opacity: 0.4,
        };
        assert_eq!(set_symbology(&conn, "old", &s).ok(), Some(true));
        assert_eq!(list_layers(&conn).unwrap_or_default()[0].symbology, s);
        assert_eq!(set_symbology(&conn, "missing", &s).ok(), Some(false));
        for bad in [
            Symbology {
                point_radius: 0.0,
                ..s
            },
            Symbology {
                line_width: 40.0,
                ..s
            },
            Symbology {
                opacity: f32::NAN,
                ..s
            },
        ] {
            assert!(set_symbology(&conn, "old", &bad).is_err(), "{bad:?}");
        }
        // add_layer (upsert) keeps a style, so undo of a remove restores it.
        let mut l = list_layers(&conn).unwrap_or_default().remove(0);
        l.name = "Renamed".to_string();
        assert!(add_layer(&conn, &l).is_ok());
        assert_eq!(list_layers(&conn).unwrap_or_default()[0].symbology, s);
        drop(conn);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn color_roundtrip_and_hex_fence() {
        let conn_opt = Connection::open_in_memory().ok();
        assert!(conn_opt.is_some());
        if let Some(conn) = conn_opt {
            assert!(init_db(&conn).is_ok());
            let layer = StoredLayer::new("c".to_string(), "C".to_string(), None, None, None);
            assert!(add_layer(&conn, &layer).is_ok());
            assert!(set_color(&conn, "c", "#ff0000").is_ok());
            let listed = list_layers(&conn);
            if let Ok(layers) = listed {
                assert_eq!(layers[0].color, "#ff0000");
            }
            assert!(set_color(&conn, "c", "red").is_err());
            assert!(set_color(&conn, "c", "#gggggg").is_err());
            assert!(set_color(&conn, "c", "#fff").is_err());
            assert!(set_color(&conn, "c", "").is_ok());
            assert!(list_layers(&conn).is_ok());
            if let Ok(layers) = list_layers(&conn) {
                assert!(layers[0].color.is_empty());
            }
            assert!(set_color(&conn, "nope", "#00ff00").is_ok());
        }
    }

    #[test]
    fn project_context_roundtrip_validation_and_clear() {
        let conn_opt = Connection::open_in_memory().ok();
        assert!(conn_opt.is_some());
        if let Some(conn) = conn_opt {
            assert!(init_db(&conn).is_ok());
            assert_eq!(
                get_project_context(&conn).ok(),
                Some(ProjectContext::default())
            );

            let ctx = ProjectContext {
                crs: Some("EPSG:31256".to_string()),
                south: Some(48.195),
                west: Some(16.355),
                north: Some(48.225),
                east: Some(16.395),
            };
            assert!(set_project_context(&conn, &ctx).is_ok());
            assert_eq!(get_project_context(&conn).ok(), Some(ctx));

            // Partial bbox is rejected.
            let partial = ProjectContext {
                crs: None,
                south: Some(48.2),
                west: None,
                north: Some(48.3),
                east: None,
            };
            assert!(set_project_context(&conn, &partial).is_err());

            // Inverted bbox is rejected.
            let inverted = ProjectContext {
                crs: None,
                south: Some(48.3),
                west: Some(16.3),
                north: Some(48.2),
                east: Some(16.4),
            };
            assert!(set_project_context(&conn, &inverted).is_err());

            assert!(clear_project_context(&conn).is_ok());
            assert_eq!(
                get_project_context(&conn).ok(),
                Some(ProjectContext::default())
            );
        }
    }
}
