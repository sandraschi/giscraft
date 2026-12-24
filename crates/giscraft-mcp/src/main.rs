//! Stdout is pure JSON-RPC. Every log line goes to stderr via `eprintln!`.
//! The MCP layer never touches geo state; it dispatches `Command` IDs
//! into `giscraft-core` and frames the resulting `serde_json::Value`.
#![forbid(unsafe_code)]
// The tools/list json! literal outgrew the default macro recursion limit (128).
#![recursion_limit = "256"]
#![deny(clippy::unwrap_used)]
#![deny(clippy::expect_used)]
#![deny(clippy::panic)]
#![deny(clippy::unimplemented)]
#![deny(clippy::todo)]

mod extras;
mod overlay_ops;
mod reach_ops;
mod route_ops;

use clap::{Parser, Subcommand};
use giscraft_core::control;
use giscraft_core::{dispatch, Command};
use giscraft_store as store;
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::sync::OnceLock;
use tokio::runtime::Runtime;

#[derive(Parser)]
#[command(
    name = "giscraft-mcp",
    version,
    about = "Pure-Rust desktop GIS workbench and spatial engine (CLI-first, MCP over stdio)"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Show app status (human or --json for agents)
    Status {
        #[arg(long)]
        json: bool,
    },
    /// Project DB status: path, layer and feature counts, CRS values in use
    ProjectStatus {
        #[arg(long)]
        db: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Add a layer (id/name/source/geom-type; persists to SQLite)
    LayerAdd {
        #[arg(long)]
        id: String,
        #[arg(long)]
        name: String,
        #[arg(long, default_value = "osm")]
        source: String,
        #[arg(long, default_value = "point")]
        geom_type: String,
        #[arg(long)]
        crs: Option<String>,
        #[arg(long, num_args(0..=1), default_value = "true", default_missing_value = "true")]
        visible: bool,
        #[arg(long)]
        db: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// List layers (SQLite project DB)
    LayerList {
        #[arg(long)]
        db: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Read, update, or clear the project's saved spatial context (CRS and active bbox)
    ProjectContext {
        #[arg(long)]
        crs: Option<String>,
        #[arg(long)]
        south: Option<f64>,
        #[arg(long)]
        west: Option<f64>,
        #[arg(long)]
        north: Option<f64>,
        #[arg(long)]
        east: Option<f64>,
        #[arg(long)]
        clear: bool,
        #[arg(long)]
        db: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Import geotagged JPEG photo(s) from a file or folder into a point layer (EXIF GPS)
    PhotosImport {
        #[arg(long)]
        path: String,
        #[arg(long)]
        layer_id: Option<String>,
        #[arg(long)]
        db: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Add an offline MBTiles archive as a raster basemap layer
    MbtilesAdd {
        #[arg(long)]
        path: String,
        #[arg(long)]
        layer_id: Option<String>,
        #[arg(long)]
        db: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Render an Esri ASCII (.asc) DEM to a 2D hillshade + valley-haze RGBA PNG
    ProcessingHillshade {
        #[arg(long)]
        dem: String,
        #[arg(long)]
        output: Option<String>,
        #[arg(long)]
        azimuth: Option<f64>,
        #[arg(long)]
        altitude: Option<f64>,
        #[arg(long)]
        z_factor: Option<f64>,
        #[arg(long)]
        haze: Option<f32>,
        #[arg(long)]
        json: bool,
    },
    /// Export a stored layer to GPX 1.1 (.gpx waypoints and tracks)
    ExportGpx {
        #[arg(long)]
        id: String,
        #[arg(long)]
        path: String,
        #[arg(long)]
        db: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Sample an elevation profile across an Esri ASCII (.asc) DEM and optionally write a PNG chart
    ProcessingProfile {
        #[arg(long)]
        dem: String,
        #[arg(long)]
        output: Option<String>,
        #[arg(long, default_value_t = 0.0)]
        x0: f64,
        #[arg(long, default_value_t = 0.5)]
        y0: f64,
        #[arg(long, default_value_t = 1.0)]
        x1: f64,
        #[arg(long, default_value_t = 0.5)]
        y1: f64,
        #[arg(long, default_value_t = 64)]
        samples: usize,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Import a feature table from an OGC GeoPackage (.gpkg) into the project DB
    GpkgImport {
        #[arg(long)]
        path: String,
        #[arg(long)]
        table: Option<String>,
        #[arg(long)]
        layer_id: Option<String>,
        #[arg(long)]
        db: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Export a stored layer to an OGC GeoPackage (.gpkg) file
    GpkgExport {
        #[arg(long)]
        id: String,
        #[arg(long)]
        path: String,
        #[arg(long)]
        table: Option<String>,
        #[arg(long)]
        db: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Import point features from an Excel (.xlsx) spreadsheet into the project DB
    XlsxImport {
        #[arg(long)]
        path: String,
        #[arg(long)]
        sheet: Option<usize>,
        #[arg(long)]
        crs: Option<String>,
        #[arg(long)]
        layer_id: Option<String>,
        #[arg(long)]
        db: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Remove a layer by id (SQLite project DB)
    LayerRemove {
        #[arg(long)]
        id: String,
        #[arg(long)]
        db: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Set a layer's display color (#rrggbb, empty clears to palette)
    LayerColor {
        #[arg(long)]
        id: String,
        #[arg(long, default_value = "")]
        color: String,
        #[arg(long)]
        db: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Geocode search (default: offline city table, error if unknown; --live hits Photon, keyless)
    GeocodeSearch {
        #[arg(long)]
        query: String,
        #[arg(long)]
        limit: Option<u8>,
        #[arg(long)]
        live: bool,
        #[arg(long)]
        json: bool,
    },
    /// Overpass tag search (dry-run builds QL; --live executes, keyless)
    OverpassQuery {
        #[arg(long, default_value = "amenity")]
        key: String,
        #[arg(long, default_value = "pharmacy")]
        value: String,
        #[arg(long)]
        south: Option<f64>,
        #[arg(long)]
        west: Option<f64>,
        #[arg(long)]
        north: Option<f64>,
        #[arg(long)]
        east: Option<f64>,
        #[arg(long)]
        live: bool,
        #[arg(long)]
        ingest: bool,
        #[arg(long)]
        db: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// List ingested point features (SQLite project DB)
    FeaturesList {
        #[arg(long)]
        layer_id: Option<String>,
        #[arg(long)]
        db: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Import a GeoJSON, CSV, GPX or KML file as a layer (format by extension or explicit)
    LayerImport {
        #[arg(long)]
        path: String,
        #[arg(long)]
        format: Option<String>,
        #[arg(long)]
        layer_id: Option<String>,
        /// Coordinate system of the file, e.g. EPSG:31256 (default WGS84 or the GeoJSON's own)
        #[arg(long)]
        crs: Option<String>,
        #[arg(long)]
        db: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Buffer a layer: points to circles, lines and polygons in metres (persists to SQLite)
    ProcessingBuffer {
        #[arg(long)]
        layer_id: String,
        #[arg(long, default_value = "200.0")]
        distance: f64,
        #[arg(long)]
        segments: Option<usize>,
        #[arg(long)]
        output_layer: Option<String>,
        #[arg(long)]
        db: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Build a rect or hex grid over a bbox (persists to SQLite)
    ProcessingGrid {
        #[arg(long)]
        south: f64,
        #[arg(long)]
        west: f64,
        #[arg(long)]
        north: f64,
        #[arg(long)]
        east: f64,
        #[arg(long, default_value = "500.0")]
        cell_size: f64,
        #[arg(long)]
        hex: bool,
        #[arg(long)]
        output_layer: Option<String>,
        #[arg(long)]
        db: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Nearest-neighbor join: hub lines from source to closest target (persists to SQLite)
    ProcessingNearest {
        #[arg(long)]
        source_layer: String,
        #[arg(long)]
        target_layer: String,
        #[arg(long)]
        output_layer: Option<String>,
        #[arg(long)]
        db: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// True-distance geodesic shape: circle, ellipse or line (persists to SQLite)
    ProcessingGeodesic {
        #[arg(long)]
        shape: String,
        #[arg(long)]
        lng: Option<f64>,
        #[arg(long)]
        lat: Option<f64>,
        #[arg(long)]
        radius_m: Option<f64>,
        #[arg(long)]
        major_m: Option<f64>,
        #[arg(long)]
        minor_m: Option<f64>,
        #[arg(long)]
        bearing_deg: Option<f64>,
        #[arg(long)]
        lng2: Option<f64>,
        #[arg(long)]
        lat2: Option<f64>,
        #[arg(long)]
        segments: Option<usize>,
        #[arg(long)]
        output_layer: Option<String>,
        #[arg(long)]
        db: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Forge a map from a MapSpec JSON file (dry-run builds QL; --live executes, keyless)
    ForgeFromSpec {
        #[arg(long)]
        path: String,
        #[arg(long)]
        live: bool,
        #[arg(long)]
        ingest: bool,
        #[arg(long)]
        db: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Show WKT geometry as a layer (persists to db)
    WktShow {
        #[arg(long)]
        wkt: String,
        #[arg(long)]
        layer_id: Option<String>,
        #[arg(long)]
        db: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Doppler geolocation: rank grid candidates vs ADS-B tracks (persists to db)
    DopplerLocate {
        #[arg(long)]
        path: String,
        #[arg(long)]
        south: Option<f64>,
        #[arg(long)]
        west: Option<f64>,
        #[arg(long)]
        north: Option<f64>,
        #[arg(long)]
        east: Option<f64>,
        #[arg(long)]
        step_deg: Option<f64>,
        #[arg(long)]
        top_n: Option<usize>,
        #[arg(long)]
        terrain_m: Option<f64>,
        #[arg(long)]
        output_layer: Option<String>,
        #[arg(long)]
        db: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// List the map-project board (optionally one column)
    TaskList {
        #[arg(long)]
        column: Option<String>,
        #[arg(long)]
        db: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Add a card to the map-project board
    TaskAdd {
        #[arg(long)]
        title: String,
        #[arg(long, default_value = "todo")]
        column: String,
        #[arg(long, default_value = "")]
        note: String,
        /// Layer id to link the card to
        #[arg(long)]
        layer: Option<String>,
        #[arg(long)]
        db: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Move a board card to another column
    TaskMove {
        #[arg(long)]
        id: i64,
        #[arg(long)]
        column: String,
        #[arg(long)]
        db: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Remove a board card
    TaskRemove {
        #[arg(long)]
        id: i64,
        #[arg(long)]
        db: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Render the visible layers to a PNG file
    ExportPng {
        /// Output .png (default: temp folder)
        #[arg(long)]
        path: Option<String>,
        #[arg(long, default_value_t = 1280)]
        width: u32,
        #[arg(long, default_value_t = 860)]
        height: u32,
        /// Leave out the basemap (offline)
        #[arg(long)]
        no_tiles: bool,
        /// Frame and draw only this layer
        #[arg(long)]
        layer: Option<String>,
        /// Wrap the map in a print layout (scale bar, north arrow, legend, attribution)
        #[arg(long)]
        layout: bool,
        /// Optional title banner above the map (implies --layout)
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        db: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// List the plain-language place categories
    PlacesCategories {
        #[arg(long)]
        json: bool,
    },
    /// Find places of a category near a point or in a bbox (nearest first)
    PlacesFind {
        /// Category label, e.g. "Pharmacies" (see places-categories)
        #[arg(long)]
        category: String,
        /// Centre as "lat, lng" (with --radius-m)
        #[arg(long)]
        near: Option<String>,
        #[arg(long, default_value_t = 800.0)]
        radius_m: f64,
        #[arg(long, allow_hyphen_values = true)]
        south: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        west: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        north: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        east: Option<f64>,
        /// Only list, do not store a layer
        #[arg(long)]
        no_ingest: bool,
        #[arg(long)]
        db: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Show or hide a layer (id, or "all")
    LayerVisible {
        #[arg(long)]
        id: String,
        /// Hide instead of show
        #[arg(long)]
        hide: bool,
        #[arg(long)]
        db: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Point size, line width and/or opacity of a layer (or --reset)
    LayerStyle {
        #[arg(long)]
        id: String,
        /// Point marker radius in pixels (1..20)
        #[arg(long)]
        point_radius: Option<f32>,
        /// Line and outline width in pixels (0.5..12)
        #[arg(long)]
        line_width: Option<f32>,
        /// 0.05..1
        #[arg(long)]
        opacity: Option<f32>,
        /// Back to the default look (also clears a classification)
        #[arg(long)]
        reset: bool,
        /// Colour by attribute: single, categorized or graduated
        #[arg(long)]
        classify: Option<String>,
        /// Attribute to classify by
        #[arg(long)]
        field: Option<String>,
        /// Graduated classes (2..9, default 5)
        #[arg(long)]
        classes: Option<u64>,
        /// Graduated method: equal_interval (default) or quantile
        #[arg(long)]
        method: Option<String>,
        #[arg(long)]
        db: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Current device position (Windows location service; GPS, Wi-Fi or cell)
    PositionGet {
        #[arg(long, default_value = "15")]
        timeout: u64,
        #[arg(long)]
        json: bool,
    },
    /// Route between two places (walk, bike or car), offline on an .osm.pbf extract
    #[command(alias = "route-plan")]
    RouteWalk {
        /// Destination: place name, "lat, lng" or "here"
        #[arg(long)]
        to: String,
        /// Start: "here" (device position), place name or "lat, lng"
        #[arg(long, default_value = "here")]
        from: String,
        /// Known position as "lat, lng" (used for "here" and to rank place names)
        #[arg(long, allow_hyphen_values = true)]
        here: Option<String>,
        /// Extract to route on (default $GISCRAFT_ROUTING_PBF)
        #[arg(long)]
        pbf: Option<String>,
        #[arg(long)]
        layer_id: Option<String>,
        /// Prepare the whole extract instead of the area around the trip
        #[arg(long)]
        full: bool,
        /// walk (default), bike or car
        #[arg(long)]
        mode: Option<String>,
        #[arg(long)]
        db: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Public transport trip from a GTFS timetable (walk, ride, change, walk)
    RouteTransit {
        /// Destination: place name, "lat, lng" or "here"
        #[arg(long)]
        to: String,
        #[arg(long, default_value = "here")]
        from: String,
        /// Known position as "lat, lng"
        #[arg(long, allow_hyphen_values = true)]
        here: Option<String>,
        /// GTFS zip or folder (default $GISCRAFT_TRANSIT_GTFS)
        #[arg(long)]
        gtfs: Option<String>,
        /// Departure "HH:MM" (default now in the feed's time zone)
        #[arg(long)]
        depart: Option<String>,
        /// Service date "YYYY-MM-DD" (default today in the feed's time zone)
        #[arg(long)]
        date: Option<String>,
        /// OSM extract for walks along streets (default $GISCRAFT_ROUTING_PBF)
        #[arg(long)]
        pbf: Option<String>,
        #[arg(long)]
        layer_id: Option<String>,
        #[arg(long)]
        db: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Areas reachable within given times (walk, bike, car or public transport)
    RouteReach {
        /// Start: "here" (device position), place name or "lat, lng"
        #[arg(long, default_value = "here", allow_hyphen_values = true)]
        from: String,
        /// Known position as "lat, lng"
        #[arg(long, allow_hyphen_values = true)]
        here: Option<String>,
        /// Time limits in minutes, e.g. "20" or "10,20,30"
        #[arg(long, default_value = "10,20,30")]
        minutes: String,
        /// walk, bike, car or transit
        #[arg(long, default_value = "walk")]
        mode: String,
        /// Extract with the streets (default $GISCRAFT_ROUTING_PBF)
        #[arg(long)]
        pbf: Option<String>,
        /// GTFS zip for transit (default $GISCRAFT_TRANSIT_GTFS)
        #[arg(long)]
        gtfs: Option<String>,
        /// Leave at "HH:MM" (transit; default now in the feed's time zone)
        #[arg(long)]
        depart: Option<String>,
        /// Service date "YYYY-MM-DD" (transit; default today)
        #[arg(long)]
        date: Option<String>,
        #[arg(long)]
        layer_id: Option<String>,
        #[arg(long)]
        db: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Departures board: the next trains and buses from stops nearby
    TransitDepartures {
        /// "here" (device position), place name or "lat, lng"
        #[arg(long, default_value = "here", allow_hyphen_values = true)]
        near: String,
        /// Known position as "lat, lng"
        #[arg(long, allow_hyphen_values = true)]
        here: Option<String>,
        /// GTFS zip (default $GISCRAFT_TRANSIT_GTFS; several: separate with ';')
        #[arg(long)]
        gtfs: Option<String>,
        /// From "HH:MM" on (default now in the feed's time zone)
        #[arg(long)]
        at: Option<String>,
        /// Service date "YYYY-MM-DD" (default today)
        #[arg(long)]
        date: Option<String>,
        /// Stops up to this far away, metres
        #[arg(long, default_value = "500")]
        radius_m: f64,
        #[arg(long, default_value = "20")]
        limit: usize,
        /// Timetable times only, even where live times exist (Vienna)
        #[arg(long)]
        no_live: bool,
        #[arg(long)]
        json: bool,
    },
    /// List public timetables, or download one into the app's data folder
    TransitTimetables {
        /// Source to download, e.g. vienna; empty: list the sources
        #[arg(long)]
        id: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Import tag-filtered OSM features from a local .osm.pbf extract (offline)
    OsmPbfImport {
        #[arg(long)]
        path: String,
        /// e.g. "amenity=pharmacy,shop" (key or key=value, OR-combined)
        #[arg(long)]
        filter: String,
        #[arg(long, allow_hyphen_values = true)]
        south: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        west: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        north: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        east: Option<f64>,
        /// Skip ways (nodes only, one pass)
        #[arg(long)]
        nodes_only: bool,
        #[arg(long, default_value = "100000")]
        max_features: usize,
        #[arg(long)]
        layer_id: Option<String>,
        #[arg(long)]
        db: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Keep the parts of a layer inside (or outside) another layer's polygons
    ProcessingClip {
        #[arg(long)]
        layer_id: String,
        #[arg(long)]
        clip_layer: String,
        /// Keep what lies outside instead
        #[arg(long)]
        invert: bool,
        #[arg(long)]
        output_layer: Option<String>,
        #[arg(long)]
        db: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Merge a layer's polygons, optionally one area per attribute value
    ProcessingDissolve {
        #[arg(long)]
        layer_id: String,
        #[arg(long)]
        by_field: Option<String>,
        #[arg(long)]
        output_layer: Option<String>,
        #[arg(long)]
        db: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Write a layer as GeoJSON, optionally in another coordinate system
    LayerExport {
        #[arg(long)]
        id: String,
        #[arg(long)]
        path: String,
        /// Target system, e.g. EPSG:31256 (default WGS84)
        #[arg(long)]
        crs: Option<String>,
        #[arg(long)]
        db: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Transform coordinates between EPSG systems ("x,y" pairs separated by ';')
    CrsTransform {
        #[arg(long)]
        from: String,
        #[arg(long)]
        to: String,
        /// e.g. "16.3738,48.2082;16.36,48.21"
        #[arg(long, allow_hyphen_values = true)]
        points: String,
        #[arg(long)]
        json: bool,
    },
    /// Show the saved first-run setup
    SetupShow {
        #[arg(long)]
        json: bool,
    },
    /// Check Photon, the tile server and the Overpass mirrors for real
    SetupCheck {
        #[arg(long)]
        json: bool,
    },
    /// Change the saved setup ("" clears a value)
    SetupSet {
        #[arg(long)]
        project_db: Option<String>,
        #[arg(long)]
        overpass_url: Option<String>,
        #[arg(long)]
        photon_url: Option<String>,
        /// City from the offline table or "lat, lng"
        #[arg(long)]
        home: Option<String>,
        #[arg(long)]
        home_zoom: Option<f32>,
        #[arg(long)]
        json: bool,
    },
    /// Run the MCP server over stdio (logs on stderr, JSON-RPC on stdout).
    /// With --connect PORT, the DB-touching tools run in the live app.
    Mcp {
        #[arg(long)]
        connect: Option<u16>,
    },
}

/// One shared runtime. A failed build is a fatal startup error (exit 1).
fn rt() -> &'static Runtime {
    static RT: OnceLock<Runtime> = OnceLock::new();
    RT.get_or_init(|| match Runtime::new() {
        Ok(runtime) => runtime,
        Err(e) => {
            eprintln!("failed to start async runtime: {e}");
            std::process::exit(1);
        }
    })
}

fn run(cmd: Command) -> Value {
    rt().block_on(dispatch(cmd))
}

/// L2 persistence owner: core dispatch validates, SQLite stores.
/// `db=None` resolves to `$GISCRAFT_DB` or `./giscraft.db`.
/// Forward one tool call to the live app over the control channel.
/// Returns the app's `result` verbatim, or a typed error object.
fn forward_control(port: u16, method: &str, params: Value) -> Value {
    match control::roundtrip(port, &Value::Null, method, &params) {
        Ok(reply) => match reply.get("ok").and_then(|v| v.as_bool()) {
            Some(true) => reply.get("result").cloned().unwrap_or(Value::Null),
            _ => {
                let err = reply
                    .get("error")
                    .and_then(|v| v.as_str())
                    .unwrap_or("control error");
                serde_json::json!({"error": err.to_string(), "op": method})
            }
        },
        Err(e) => serde_json::json!({"error": e, "op": method}),
    }
}

fn layer_add(
    db: Option<&str>,
    id: &str,
    name: &str,
    source: Option<String>,
    geom_type: Option<String>,
    crs: Option<String>,
    visible: Option<bool>,
) -> Value {
    if id.trim().is_empty() || name.trim().is_empty() {
        return json!({"error": "invalid input: id and name must not be empty", "op": "layer.add"});
    }
    let conn = match store::open_at(db) {
        Ok(conn) => conn,
        Err(e) => return json!({"error": e.to_string(), "op": "layer.add"}),
    };
    let mut row = store::StoredLayer::new(id.to_string(), name.to_string(), source, geom_type, crs);
    row.visible = visible.unwrap_or(true);
    match store::add_layer(&conn, &row) {
        Ok(()) => {
            json!({"id": row.id, "name": row.name, "source": row.source, "geom_type": row.geom_type, "crs": row.crs, "visible": row.visible, "added": true})
        }
        Err(e) => json!({"error": e.to_string(), "op": "layer.add"}),
    }
}

fn layer_list(db: Option<&str>) -> Value {
    let conn = match store::open_at(db) {
        Ok(conn) => conn,
        Err(e) => return json!({"error": e.to_string(), "op": "layer.list"}),
    };
    let layers = match store::list_layers(&conn) {
        Ok(layers) => layers,
        Err(e) => return json!({"error": e.to_string(), "op": "layer.list"}),
    };
    let counts = match store::feature_counts(&conn) {
        Ok(counts) => counts,
        Err(e) => return json!({"error": e.to_string(), "op": "layer.list"}),
    };
    let rows: Vec<Value> = layers
        .into_iter()
        .map(|l| {
            let n = counts
                .iter()
                .find(|(id, _)| *id == l.id)
                .map(|(_, n)| *n)
                .unwrap_or(0);
            json!({"id": l.id, "name": l.name, "source": l.source, "geom_type": l.geom_type, "crs": l.crs, "visible": l.visible, "color": l.color, "features": n})
        })
        .collect();
    json!({"count": rows.len(), "layers": rows})
}

/// Real project DB status. Reports only what the store holds; there is no project-wide
/// CRS concept in the store, so the CRS values layers actually use are listed instead.
fn project_status(db: Option<&str>) -> Value {
    let op = "project.status";
    let conn = match store::open_at(db) {
        Ok(conn) => conn,
        Err(e) => return json!({"error": e.to_string(), "op": op}),
    };
    let layers = match store::list_layers(&conn) {
        Ok(layers) => layers,
        Err(e) => return json!({"error": e.to_string(), "op": op}),
    };
    let counts = match store::feature_counts(&conn) {
        Ok(counts) => counts,
        Err(e) => return json!({"error": e.to_string(), "op": op}),
    };
    let mut crs: Vec<String> = layers.iter().map(|l| l.crs.clone()).collect();
    crs.sort();
    crs.dedup();
    let ctx = store::get_project_context(&conn).unwrap_or_default();
    json!({
        "db": store::resolve_db_path(db).display().to_string(),
        "layers": layers.len(),
        "visible_layers": layers.iter().filter(|l| l.visible).count(),
        "features": counts.iter().map(|(_, n)| *n).sum::<u64>(),
        "layer_crs": crs,
        "context": ctx,
    })
}

/// True when a tool payload reports a failure: an "error" at the top level, or in a
/// direct child object (e.g. `{"layer": .., "ingest": {"error": ..}}`). Arrays are data,
/// not status, so an "error" key inside a list item does not count.
fn reports_error(v: &Value) -> bool {
    let set = |o: &serde_json::Map<String, Value>| o.get("error").is_some_and(|e| !e.is_null());
    match v.as_object() {
        Some(obj) => set(obj) || obj.values().any(|c| c.as_object().is_some_and(set)),
        None => false,
    }
}

/// Import summary for agents: counts, never the rows themselves (a 200k-row file must
/// not flood the caller).
fn import_summary(out: &Value, ingest: Value) -> Value {
    json!({
        "layer": out.get("layer"),
        "name": out.get("name"),
        "parsed": out.get("count"),
        "ingest": ingest,
    })
}
/// Project board (tasks table in the project DB): list, add, move, remove.
/// The app's kanban changes the same rows, so CLI, MCP and window agree.
fn task_op(
    op: &str,
    db: Option<&str>,
    f: impl FnOnce(&store::Connection) -> Result<Value, String>,
) -> Value {
    match store::open_at(db) {
        Ok(conn) => match f(&conn) {
            Ok(v) => v,
            Err(e) => json!({"error": e, "op": op}),
        },
        Err(e) => json!({"error": e.to_string(), "op": op}),
    }
}

fn task_list(db: Option<&str>, column: Option<&str>) -> Value {
    task_op("task.list", db, |conn| {
        let tasks =
            store::list_tasks(conn, column.filter(|c| !c.is_empty())).map_err(|e| e.to_string())?;
        Ok(json!({"count": tasks.len(), "tasks": tasks}))
    })
}

fn task_add(db: Option<&str>, column: &str, title: &str, note: &str, layer: Option<&str>) -> Value {
    task_op("task.add", db, |conn| {
        let t = store::add_task(conn, column, title, note, layer.filter(|l| !l.is_empty()))
            .map_err(|e| e.to_string())?;
        Ok(json!({"added": t}))
    })
}

fn task_move(db: Option<&str>, id: i64, column: &str) -> Value {
    task_op("task.move", db, |conn| {
        match store::move_task(conn, id, column, None) {
            Ok(true) => Ok(json!({"moved": id, "column": column})),
            Ok(false) => Err(format!("invalid input: no task with id {id}")),
            Err(e) => Err(e.to_string()),
        }
    })
}

fn task_remove(db: Option<&str>, id: i64) -> Value {
    task_op("task.remove", db, |conn| {
        match store::remove_task(conn, id) {
            Ok(true) => Ok(json!({"removed": id})),
            Ok(false) => Err(format!("invalid input: no task with id {id}")),
            Err(e) => Err(e.to_string()),
        }
    })
}

fn task_id_arg(args: &Value) -> Result<i64, String> {
    match args.get("id") {
        Some(Value::Number(n)) => n
            .as_i64()
            .ok_or_else(|| "invalid input: id must be an integer".to_string()),
        Some(Value::String(s)) => s
            .trim()
            .parse::<i64>()
            .map_err(|_| format!("invalid input: id '{s}' is not a number")),
        _ => Err("invalid input: id is required".to_string()),
    }
}

fn layer_remove(db: Option<&str>, id: &str) -> Value {
    if id.trim().is_empty() {
        return json!({"error": "invalid input: id must not be empty", "op": "layer.remove"});
    }
    let conn = match store::open_at(db) {
        Ok(conn) => conn,
        Err(e) => return json!({"error": e.to_string(), "op": "layer.remove"}),
    };
    match store::remove_layer(&conn, id) {
        Ok(removed) => json!({"id": id, "removed": removed}),
        Err(e) => json!({"error": e.to_string(), "op": "layer.remove"}),
    }
}

fn layer_color_set(db: Option<&str>, id: &str, color: &str) -> Value {
    let out = run(Command::LayerColor {
        layer_id: id.to_string(),
        color: Some(color.to_string()),
    });
    if out.get("error").is_some() {
        return out;
    }
    let conn = match store::open_at(db) {
        Ok(conn) => conn,
        Err(e) => return json!({"error": e.to_string(), "op": "layer.color"}),
    };
    match store::set_color(&conn, id, color.trim()) {
        Ok(updated) => json!({"id": id, "color": color.trim(), "updated": updated}),
        Err(e) => json!({"error": e.to_string(), "op": "layer.color"}),
    }
}

/// Sniff the layer geometry type from ingested hits: any Polygon wins,
/// else any LineString, else points. Shared by layer.import and wkt.show.
fn infer_geom_type(hits: &Value) -> &'static str {
    hits.as_array()
        .map(|arr| {
            let mut kind = "point";
            for h in arr {
                if let Some(t) = h
                    .get("geom")
                    .and_then(|g| g.get("type"))
                    .and_then(|t| t.as_str())
                {
                    if t == "Polygon" {
                        kind = "polygon";
                        break;
                    }
                    if t == "LineString" {
                        kind = "line";
                    }
                }
            }
            kind
        })
        .unwrap_or("point")
}

/// Ingest dispatch-result hits into the project DB under `layer_id`.
/// Pure-DB seam: tested with temp DBs, no network.
fn ingest_hits(
    db: Option<&str>,
    layer_id: &str,
    layer_name: &str,
    source: &str,
    geom_type: &str,
    hits: &Value,
    op: &str,
) -> Value {
    if layer_id.trim().is_empty() {
        return serde_json::json!({"error": "invalid input: layer id must not be empty", "op": op});
    }
    let conn = match store::open_at(db) {
        Ok(conn) => conn,
        Err(e) => return serde_json::json!({"error": e.to_string(), "op": op}),
    };
    let Some(items) = hits.as_array() else {
        return serde_json::json!({"error": "invalid input: hits must be an array", "op": op});
    };
    let mut feats = Vec::new();
    let mut skipped = 0usize;
    {
        for h in items {
            let name = h
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("(unnamed)")
                .to_string();
            let kind = h
                .get("kind")
                .and_then(|v| v.as_str())
                .unwrap_or("node")
                .to_string();
            let (lng, lat) = match (
                h.get("lng").and_then(|v| v.as_f64()),
                h.get("lat").and_then(|v| v.as_f64()),
            ) {
                (Some(lng), Some(lat)) => (lng, lat),
                _ => {
                    skipped += 1;
                    continue;
                }
            };
            feats.push(store::StoredFeature {
                layer_id: layer_id.to_string(),
                name,
                kind,
                lng,
                lat,
                geom_json: h
                    .get("geom")
                    .filter(|g| !g.is_null())
                    .map(|g| g.to_string()),
                props: h.get("props").and_then(|p| p.as_str()).map(str::to_string),
            });
        }
    }
    let layer = store::StoredLayer::new(
        layer_id.to_string(),
        layer_name.to_string(),
        Some(source.to_string()),
        Some(geom_type.to_string()),
        None,
    );
    if let Err(e) = store::add_layer(&conn, &layer) {
        return serde_json::json!({"error": e.to_string(), "op": op});
    }
    match store::replace_features(&conn, layer_id, &feats) {
        Ok(n) => serde_json::json!({"layer": layer_id, "ingested": n, "skipped": skipped}),
        Err(e) => serde_json::json!({"error": e.to_string(), "op": op}),
    }
}

fn features_list(db: Option<&str>, layer_id: Option<&str>) -> Value {
    let conn = match store::open_at(db) {
        Ok(conn) => conn,
        Err(e) => return json!({"error": e.to_string(), "op": "features.list"}),
    };
    match store::list_features(&conn, layer_id) {
        Ok(rows) => json!({"count": rows.len(), "features": rows}),
        Err(e) => json!({"error": e.to_string(), "op": "features.list"}),
    }
}

/// All four bbox edges or none.
fn pbf_bbox(
    south: Option<f64>,
    west: Option<f64>,
    north: Option<f64>,
    east: Option<f64>,
) -> Result<Option<giscraft_core::geo::Bbox>, String> {
    match (south, west, north, east) {
        (None, None, None, None) => Ok(None),
        (Some(s), Some(w), Some(n), Some(e)) => giscraft_core::geo::Bbox::new(w, s, e, n)
            .map(Some)
            .map_err(|e| e.to_string()),
        _ => Err("invalid input: give all of south, west, north, east or none".to_string()),
    }
}

fn layer_buffer(
    db: Option<&str>,
    layer_id: &str,
    distance_m: f64,
    segments: Option<usize>,
    output_layer: Option<&str>,
) -> Value {
    if layer_id.trim().is_empty() {
        return json!({"error": "invalid input: layer_id must not be empty", "op": "processing.buffer"});
    }
    if distance_m == 0.0 || !distance_m.is_finite() || distance_m.abs() > 1_000_000.0 {
        return json!({"error": "invalid input: distance must be non-zero, at most 1000000 m (negative shrinks polygons)", "op": "processing.buffer"});
    }
    let conn = match store::open_at(db) {
        Ok(c) => c,
        Err(e) => return json!({"error": e.to_string(), "op": "processing.buffer"}),
    };
    let feats = match store::list_features_all(&conn, Some(layer_id)) {
        Ok(f) => f,
        Err(e) => return json!({"error": e.to_string(), "op": "processing.buffer"}),
    };
    if feats.is_empty() {
        return json!({"error": format!("layer not found or empty: {layer_id}"), "op": "processing.buffer"});
    }
    let raw: Vec<giscraft_core::import::RawFeature> = feats
        .into_iter()
        .map(|f| giscraft_core::import::RawFeature {
            name: f.name,
            kind: f.kind,
            lng: f.lng,
            lat: f.lat,
            geom_json: f.geom_json,
            props: f.props.clone(),
        })
        .collect();
    let buffered =
        match giscraft_core::overlay::buffer_layer(&raw, distance_m, segments.unwrap_or(24)) {
            Ok(b) => b,
            Err(e) => return json!({"error": e.to_string(), "op": "processing.buffer"}),
        };
    let out_id = output_layer
        .unwrap_or(&format!("{layer_id}-buffer"))
        .to_string();
    let out_name = format!("{layer_id} buffer ({distance_m}m)");
    let new_layer = store::StoredLayer::new(
        out_id.clone(),
        out_name,
        Some("processing:buffer".to_string()),
        Some("polygon".to_string()),
        None,
    );
    if let Err(e) = store::add_layer(&conn, &new_layer) {
        return json!({"error": e.to_string(), "op": "processing.buffer"});
    }
    let stored_feats: Vec<store::StoredFeature> = buffered
        .into_iter()
        .map(|f| store::StoredFeature {
            layer_id: out_id.clone(),
            name: f.name,
            kind: f.kind,
            lng: f.lng,
            lat: f.lat,
            geom_json: f.geom_json,
            props: f.props.clone(),
        })
        .collect();
    match store::replace_features(&conn, &out_id, &stored_feats) {
        Ok(n) => json!({
            "input_layer": layer_id,
            "output_layer": out_id,
            "distance_m": distance_m,
            "buffered": n,
        }),
        Err(e) => json!({"error": e.to_string(), "op": "processing.buffer"}),
    }
}

fn print_json(value: &Value) {
    if let Ok(text) = serde_json::to_string_pretty(value) {
        println!("{text}");
    } else {
        println!("{{\"error\":\"encode output\"}}");
    }
}

fn show(value: Value, as_json: bool, header: &str) {
    if as_json {
        print_json(&value);
    } else {
        println!("{header}");
        print_json(&value);
    }
    if reports_error(&value) {
        use std::io::Write as _;
        let _ = std::io::stdout().flush();
        std::process::exit(1);
    }
}

/// Pure, testable tool catalog. Mirrors `tools/list` without I/O.
fn tools_list() -> Value {
    json!({
        "tools": [
            {"name": "status", "description": "Show app status (mode, commands, contract)", "inputSchema": {"type": "object", "properties": {}}},
            {"name": "project.status", "description": "Project DB status: db path, layer count, visible layers, feature count, CRS values in use, and saved spatial context (SQLite project DB; db optional)", "inputSchema": {"type": "object", "properties": {"db": {"type": "string"}}}},
            {"name": "project.context", "description": "Read, set, or clear the project's saved spatial context (default CRS and active bbox inherited by overpass.query when bbox is omitted)", "inputSchema": {"type": "object", "properties": {"crs": {"type": "string"}, "south": {"type": "number"}, "west": {"type": "number"}, "north": {"type": "number"}, "east": {"type": "number"}, "clear": {"type": "boolean"}, "db": {"type": "string"}}}},
            {"name": "photos.import", "description": "Scan a JPEG file or folder for EXIF GPS coordinates (plus altitude, compass heading, timestamp, camera) and persist geotagged photos as a point layer", "inputSchema": {"type": "object", "properties": {"path": {"type": "string", "description": "JPEG file or directory of JPEGs"}, "layer_id": {"type": "string"}, "db": {"type": "string"}}, "required": ["path"]}},
            {"name": "mbtiles.add", "description": "Inspect an offline MBTiles (.mbtiles) raster archive and add it as a visible basemap layer (source xyz:mbtiles://...)", "inputSchema": {"type": "object", "properties": {"path": {"type": "string", "description": "Path to .mbtiles SQLite file"}, "layer_id": {"type": "string"}, "db": {"type": "string"}}, "required": ["path"]}},
            {"name": "processing.hillshade", "description": "Render an Esri ASCII Grid (.asc) DEM to a 2D Horn hillshade + exponential valley-haze RGBA PNG", "inputSchema": {"type": "object", "properties": {"dem": {"type": "string", "description": "Path to .asc DEM file"}, "output": {"type": "string", "description": "Output .png path (default temp folder)"}, "azimuth": {"type": "number", "description": "Sun azimuth deg clockwise from N (default 315)"}, "altitude": {"type": "number", "description": "Sun altitude deg 0..90 (default 45)"}, "z_factor": {"type": "number", "description": "Vertical exaggeration (default 1.0)"}, "haze": {"type": "number", "description": "Valley haze strength 0..1 (default 0.35)"}}, "required": ["dem"]}},
            {"name": "export.gpx", "description": "Export a stored layer to GPX 1.1 XML (.gpx waypoints and tracks, WGS84)", "inputSchema": {"type": "object", "properties": {"id": {"type": "string", "description": "Layer id"}, "path": {"type": "string", "description": "Output .gpx file path"}, "db": {"type": "string"}}, "required": ["id", "path"]}},
            {"name": "processing.profile", "description": "Sample an elevation profile across an Esri ASCII (.asc) DEM transect (gain/loss/min/max) and optionally render a dark-slate alpine PNG chart", "inputSchema": {"type": "object", "properties": {"dem": {"type": "string", "description": "Path to .asc DEM file"}, "output": {"type": "string", "description": "Optional .png chart output path"}, "x0": {"type": "number", "description": "Start X normalized 0..1 (default 0.0)"}, "y0": {"type": "number", "description": "Start Y normalized 0..1 (default 0.5)"}, "x1": {"type": "number", "description": "End X normalized 0..1 (default 1.0)"}, "y1": {"type": "number", "description": "End Y normalized 0..1 (default 0.5)"}, "samples": {"type": "integer", "description": "Sample count 2..2000 (default 64)"}, "title": {"type": "string", "description": "Optional chart title"}}, "required": ["dem"]}},
            {"name": "gpkg.import", "description": "Import a vector feature table from an OGC GeoPackage (.gpkg) into the project DB", "inputSchema": {"type": "object", "properties": {"path": {"type": "string", "description": "Path to .gpkg file"}, "table": {"type": "string", "description": "Feature table name (default first)"}, "layer_id": {"type": "string", "description": "Target layer id"}, "db": {"type": "string"}}, "required": ["path"]}},
            {"name": "gpkg.export", "description": "Export a stored layer to an OGC GeoPackage (.gpkg) file", "inputSchema": {"type": "object", "properties": {"id": {"type": "string", "description": "Layer id"}, "path": {"type": "string", "description": "Output .gpkg file path"}, "table": {"type": "string", "description": "Table name (default layer id)"}, "db": {"type": "string"}}, "required": ["id", "path"]}},
            {"name": "xlsx.import", "description": "Import point features from an Excel (.xlsx) spreadsheet into the project DB (auto-detects lat/lng or x/y columns)", "inputSchema": {"type": "object", "properties": {"path": {"type": "string", "description": "Path to .xlsx file"}, "sheet": {"type": "integer", "description": "1-based worksheet index (default 1)"}, "crs": {"type": "string", "description": "Optional EPSG code if x/y are projected"}, "layer_id": {"type": "string", "description": "Target layer id"}, "db": {"type": "string"}}, "required": ["path"]}},
            {"name": "layer.add", "description": "Add a layer: id, name required; source, geom_type, crs, visible, db optional", "inputSchema": {"type": "object", "properties": {"id": {"type": "string"}, "name": {"type": "string"}, "source": {"type": "string"}, "geom_type": {"type": "string"}, "crs": {"type": "string"}, "visible": {"type": "boolean"}, "db": {"type": "string"}}, "required": ["id", "name"]}},
            {"name": "layer.list", "description": "List layers in draw order (SQLite project DB; db optional)", "inputSchema": {"type": "object", "properties": {"db": {"type": "string"}}}},
            {"name": "layer.remove", "description": "Remove a layer by id (db optional)", "inputSchema": {"type": "object", "properties": {"id": {"type": "string"}, "db": {"type": "string"}}, "required": ["id"]}},
            {"name": "layer.color", "description": "Set a layer display color: id required, color #rrggbb (empty clears to palette), db optional", "inputSchema": {"type": "object", "properties": {"id": {"type": "string"}, "color": {"type": "string"}, "db": {"type": "string"}}, "required": ["id"]}},
            {"name": "geocode.search", "description": "Search places: query required, limit 1..50; live=false uses the offline city table (15 cities, error if unknown), live=true uses Photon", "inputSchema": {"type": "object", "properties": {"query": {"type": "string"}, "limit": {"type": "integer"}, "live": {"type": "boolean"}}, "required": ["query"]}},
            {"name": "overpass.query", "description": "Overpass tag search: key/value required, bbox south/west/north/east optional, live=false dry-runs QL else executes; ingest=true writes hits to db", "inputSchema": {"type": "object", "properties": {"key": {"type": "string"}, "value": {"type": "string"}, "south": {"type": "number"}, "west": {"type": "number"}, "north": {"type": "number"}, "east": {"type": "number"}, "live": {"type": "boolean"}, "ingest": {"type": "boolean"}, "db": {"type": "string"}}, "required": ["key", "value"]}},
            {"name": "features.list", "description": "List ingested point features, optionally filtered to one layer (db optional)", "inputSchema": {"type": "object", "properties": {"layer_id": {"type": "string"}, "db": {"type": "string"}}}},
            {"name": "layer.import", "description": "Import a GeoJSON, CSV, GPX or KML file as a layer: format by extension or explicit (geojson|csv|gpx|kml); crs is the file's coordinate system (EPSG code, default WGS84 or what a GeoJSON declares), transformed to WGS84; layer_id defaults to the file stem; attributes are kept; persists to db", "inputSchema": {"type": "object", "properties": {"path": {"type": "string"}, "format": {"type": "string", "enum": ["auto", "geojson", "csv", "gpx", "kml"]}, "layer_id": {"type": "string"}, "crs": {"type": "string", "description": "e.g. EPSG:31256"}, "db": {"type": "string"}}, "required": ["path"]}},
            {"name": "layer.export", "description": "Write a layer (all features and attributes) as GeoJSON, in WGS84 or another coordinate system (crs, EPSG code; the file then names it in its crs member)", "inputSchema": {"type": "object", "properties": {"id": {"type": "string"}, "path": {"type": "string", "description": ".geojson or .json"}, "crs": {"type": "string"}, "db": {"type": "string"}}, "required": ["id", "path"]}},
            {"name": "crs.transform", "description": "Transform coordinates between EPSG systems (e.g. EPSG:4326 to EPSG:31256); geographic systems use degrees, x = longitude", "inputSchema": {"type": "object", "properties": {"from": {"type": "string"}, "to": {"type": "string"}, "points": {"type": "array", "items": {"type": "array", "items": {"type": "number"}}}}, "required": ["from", "to", "points"]}},
            {"name": "position.get", "description": "Current device position from the OS location service (Windows: GPS, Wi-Fi or cell; needs location allowed for desktop apps). Returns lng, lat, accuracy_m, source. timeout_s default 15", "inputSchema": {"type": "object", "properties": {"timeout_s": {"type": "integer"}}}},
            {"name": "route.transit", "description": "Public transport trip from GTFS timetables (gtfs: zip or folder, several separated by ';', or $GISCRAFT_TRANSIT_GTFS; Tokyo: the Toei train and Toei bus feeds are public). With pbf (or $GISCRAFT_ROUTING_PBF) the walks follow streets. Saves the trip as a layer", "inputSchema": {"type": "object", "properties": {"to": {"type": "string"}, "from": {"type": "string"}, "here": {"type": "string"}, "gtfs": {"type": "string"}, "pbf": {"type": "string"}, "depart": {"type": "string"}, "date": {"type": "string"}, "layer_id": {"type": "string"}, "db": {"type": "string"}}, "required": ["to"]}},
            {"name": "route.reach", "description": "How far can one get: areas reachable from a point within given times (minutes, e.g. '20' or '10,20,30', 1 to 120, default 10,20,30), offline. mode walk, bike or car spreads along the streets of an .osm.pbf extract (pbf or $GISCRAFT_ROUTING_PBF); mode transit rides GTFS timetables (gtfs or $GISCRAFT_TRANSIT_GTFS) leaving at depart (HH:MM, default now), with walks along streets when an extract is given. Saves nested polygons as layer layer_id (default reach) and returns the area per time in km2; cut_off=true when the prepared map area ended first", "inputSchema": {"type": "object", "properties": {"from": {"type": "string", "description": "here (default), a place name or 'lat, lng'"}, "here": {"type": "string"}, "minutes": {"type": "string"}, "mode": {"type": "string", "enum": ["walk", "bike", "car", "transit"]}, "pbf": {"type": "string"}, "gtfs": {"type": "string"}, "depart": {"type": "string"}, "date": {"type": "string"}, "layer_id": {"type": "string"}, "db": {"type": "string"}}}},
            {"name": "transit.departures", "description": "Departures board from GTFS timetables (gtfs or $GISCRAFT_TRANSIT_GTFS): the next trains and buses from stops within radius_m (default 500) of near ('here', a place name or 'lat, lng'), from at (HH:MM, default now) on date (default today), with line, direction, stop, walking minutes and whether it can still be reached on foot. Asked for now, stops in Vienna get live times (delay_s in seconds, null: timetable time; live names the source); warning tells when the timetable has ended", "inputSchema": {"type": "object", "properties": {"near": {"type": "string"}, "here": {"type": "string"}, "gtfs": {"type": "string"}, "at": {"type": "string"}, "date": {"type": "string"}, "radius_m": {"type": "number"}, "limit": {"type": "integer"}, "live": {"type": "boolean"}}}},
        {"name": "transit.timetables", "description": "Public timetables (GTFS): without id the list of sources (Vienna, Tokyo Toei; more when gtfs-mcp runs on this computer), with id download the current one into the app's data folder, prepare it and return its path (gtfs) for the other tools with its first and last day", "inputSchema": {"type": "object", "properties": {"id": {"type": "string"}}}},
            {"name": "route.plan", "description": "Route by mode, offline on an .osm.pbf extract: mode walk (4.8 km/h), bike (15 km/h, one-way streets respected unless signed for bikes, no footways unless allowed) or car (speed per road type or signed limit, one-way streets). Same arguments as route.walk plus mode; each mode keeps its own cached graph (<extract>.<mode>.graph)", "inputSchema": {"type": "object", "properties": {"mode": {"type": "string", "enum": ["walk", "bike", "car"]}, "to": {"type": "string"}, "from": {"type": "string"}, "here": {"type": "string"}, "pbf": {"type": "string"}, "layer_id": {"type": "string"}, "full": {"type": "boolean"}, "db": {"type": "string"}}, "required": ["mode", "to"]}},
            {"name": "route.walk", "description": "Walking route, offline, on an .osm.pbf extract (pbf or $GISCRAFT_ROUTING_PBF; only the area around the trip is prepared, at least 3 km around both ends, cached next to it and reused while it covers later trips; full=true prepares the whole extract). to required: place name (ranked near the start), 'lat, lng' or 'here'; from default 'here' (device position, or the 'here' argument as 'lat, lng'). Stores the line plus start and destination as layer layer_id (default route) and returns the summary (minutes at 4.8 km/h, meters)", "inputSchema": {"type": "object", "properties": {"to": {"type": "string"}, "from": {"type": "string"}, "here": {"type": "string"}, "pbf": {"type": "string"}, "layer_id": {"type": "string"}, "full": {"type": "boolean"}, "db": {"type": "string"}}, "required": ["to"]}},
            {"name": "osm.pbf_import", "description": "Offline bulk import from a local .osm.pbf extract (e.g. a Geofabrik download): filter is key or key=value rules, comma-separated (OR); optional bbox south/west/north/east; ways (default true) adds lines and polygons; max_features default 100000; layer_id, db optional. Relations are not assembled.", "inputSchema": {"type": "object", "properties": {"path": {"type": "string"}, "filter": {"type": "string"}, "south": {"type": "number"}, "west": {"type": "number"}, "north": {"type": "number"}, "east": {"type": "number"}, "ways": {"type": "boolean"}, "max_features": {"type": "integer"}, "layer_id": {"type": "string"}, "db": {"type": "string"}}, "required": ["path", "filter"]}},
            {"name": "processing.clip", "description": "Clip a layer by another layer's polygons: lines are cut, polygons intersected, points kept or dropped; invert keeps what lies outside. layer_id and clip_layer required; output_layer, db optional", "inputSchema": {"type": "object", "properties": {"layer_id": {"type": "string"}, "clip_layer": {"type": "string"}, "invert": {"type": "boolean"}, "output_layer": {"type": "string"}, "db": {"type": "string"}}, "required": ["layer_id", "clip_layer"]}},
            {"name": "processing.dissolve", "description": "Merge a layer's polygons into one area, or one area per value of by_field (props keep the value and a feature count). layer_id required; by_field, output_layer, db optional", "inputSchema": {"type": "object", "properties": {"layer_id": {"type": "string"}, "by_field": {"type": "string"}, "output_layer": {"type": "string"}, "db": {"type": "string"}}, "required": ["layer_id"]}},
            {"name": "processing.buffer", "description": "Buffer a layer (points become geodesic circles, lines and polygons are buffered in metres): layer_id required; distance (meters, default 200.0), segments (8..256, default 24), output_layer, db optional", "inputSchema": {"type": "object", "properties": {"layer_id": {"type": "string"}, "distance": {"type": "number"}, "segments": {"type": "integer"}, "output_layer": {"type": "string"}, "db": {"type": "string"}}, "required": ["layer_id"]}},
            {"name": "processing.grid", "description": "Build a rect or hex grid over a bbox: south/west/north/east required; cell_size meters (default 500), hex flag, output_layer, db optional; persists to db", "inputSchema": {"type": "object", "properties": {"south": {"type": "number"}, "west": {"type": "number"}, "north": {"type": "number"}, "east": {"type": "number"}, "cell_size": {"type": "number"}, "hex": {"type": "boolean"}, "output_layer": {"type": "string"}, "db": {"type": "string"}}, "required": ["south", "west", "north", "east"]}},
            {"name": "processing.nearest", "description": "Nearest-neighbor join: hub lines from source_layer to closest target_layer feature; output_layer, db optional; persists to db", "inputSchema": {"type": "object", "properties": {"source_layer": {"type": "string"}, "target_layer": {"type": "string"}, "output_layer": {"type": "string"}, "db": {"type": "string"}}, "required": ["source_layer", "target_layer"]}},
            {"name": "processing.geodesic", "description": "True-distance shape: circle (radius_m), ellipse (major_m/minor_m/bearing_deg) or line (lng2/lat2) around lng/lat; segments, output_layer, db optional; persists to db", "inputSchema": {"type": "object", "properties": {"shape": {"type": "string"}, "lng": {"type": "number"}, "lat": {"type": "number"}, "radius_m": {"type": "number"}, "major_m": {"type": "number"}, "minor_m": {"type": "number"}, "bearing_deg": {"type": "number"}, "lng2": {"type": "number"}, "lat2": {"type": "number"}, "segments": {"type": "integer"}, "output_layer": {"type": "string"}, "db": {"type": "string"}}, "required": ["shape", "lng", "lat"]}},
            {"name": "map.forge", "description": "Forge a map from a MapSpec JSON file: path required; live=false dry-runs QL per layer else executes; ingest=true writes live hits to db", "inputSchema": {"type": "object", "properties": {"path": {"type": "string"}, "live": {"type": "boolean"}, "ingest": {"type": "boolean"}, "db": {"type": "string"}}, "required": ["path"]}},
            {"name": "wkt.show", "description": "Show WKT geometry as a layer: wkt required (POINT/LINESTRING/POLYGON + MULTI, 2D only); layer_id, db optional; persists to db", "inputSchema": {"type": "object", "properties": {"wkt": {"type": "string"}, "layer_id": {"type": "string"}, "db": {"type": "string"}}, "required": ["wkt"]}},
            {"name": "doppler.locate", "description": "Doppler geolocation: rank grid candidates by matching curves to ADS-B tracks; path to capture JSON required; bbox, step_deg, top_n, terrain_m, output_layer, db optional; persists top candidates to db", "inputSchema": {"type": "object", "properties": {"path": {"type": "string"}, "south": {"type": "number"}, "west": {"type": "number"}, "north": {"type": "number"}, "east": {"type": "number"}, "step_deg": {"type": "number"}, "top_n": {"type": "integer"}, "terrain_m": {"type": "number"}, "output_layer": {"type": "string"}, "db": {"type": "string"}}, "required": ["path"]}},
            {"name": "export.png", "description": "Render the visible layers (polygons, lines, points over the basemap) to a PNG file; optional print layout with title, legend, scale bar and north arrow", "inputSchema": {"type": "object", "properties": {"path": {"type": "string", "description": "output .png; default: temp folder"}, "width": {"type": "integer", "minimum": 64, "maximum": 4096}, "height": {"type": "integer", "minimum": 64, "maximum": 4096}, "tiles": {"type": "boolean", "description": "draw the basemap (default true)"}, "layer": {"type": "string", "description": "frame and draw only this layer"}, "layout": {"type": "boolean", "description": "add print layout chrome: scale bar, north arrow, legend, attribution (default false)"}, "title": {"type": "string", "description": "optional title banner above the map (implies layout=true)"}, "db": {"type": "string"}}}},
            {"name": "places.categories", "description": "Plain-language place categories for places.find (Pharmacies, Supermarkets, Playgrounds...) with their OSM tags", "inputSchema": {"type": "object", "properties": {}}},
            {"name": "places.find", "description": "Find places of one category near a point (lat, lng, radius_m) or in a bbox (south, west, north, east); nearest first; ingest=true (default) stores them as a plainly named layer", "inputSchema": {"type": "object", "properties": {"category": {"type": "string"}, "lat": {"type": "number"}, "lng": {"type": "number"}, "radius_m": {"type": "number", "minimum": 50, "maximum": 5000}, "south": {"type": "number"}, "west": {"type": "number"}, "north": {"type": "number"}, "east": {"type": "number"}, "ingest": {"type": "boolean"}, "db": {"type": "string"}}, "required": ["category"]}},
            {"name": "layer.visible", "description": "Show or hide a layer (id, or \"all\")", "inputSchema": {"type": "object", "properties": {"id": {"type": "string"}, "visible": {"type": "boolean"}, "db": {"type": "string"}}, "required": ["id", "visible"]}},
        {"name": "layer.style", "description": "Set a layer's point size, line width and/or opacity (only what is given changes), colour it by an attribute (categorized or graduated, returns the legend), or reset to the default look", "inputSchema": {"type": "object", "properties": {"id": {"type": "string"}, "point_radius": {"type": "number", "description": "1..20 px"}, "line_width": {"type": "number", "description": "0.5..12 px"}, "opacity": {"type": "number", "description": "0.05..1"}, "reset": {"type": "boolean", "description": "default look, clears a classification"}, "classify_mode": {"type": "string", "enum": ["single", "categorized", "graduated"]}, "classify_field": {"type": "string", "description": "attribute (GeoJSON property, CSV column, OSM tag)"}, "classes": {"type": "integer", "description": "graduated: 2..9, default 5"}, "method": {"type": "string", "enum": ["equal_interval", "quantile"]}, "db": {"type": "string"}}, "required": ["id"]}},
            {"name": "setup.show", "description": "The saved first-run setup (project file, Overpass/Photon URLs, home view) and its path", "inputSchema": {"type": "object", "properties": {}}},
            {"name": "setup.check", "description": "Real requests to Photon, the tile server and each Overpass mirror; reports which answer", "inputSchema": {"type": "object", "properties": {}}},
            {"name": "setup.set", "description": "Change the saved setup; empty string clears a value. home is a city from the offline table or \"lat, lng\"", "inputSchema": {"type": "object", "properties": {"project_db": {"type": "string"}, "overpass_url": {"type": "string"}, "photon_url": {"type": "string"}, "home": {"type": "string"}, "home_zoom": {"type": "number", "minimum": 2, "maximum": 19}}}},
            {"name": "task.list", "description": "List the map-project board (columns ideas, todo, doing, review, done), optionally one column (SQLite project DB; db optional)", "inputSchema": {"type": "object", "properties": {"column": {"type": "string"}, "db": {"type": "string"}}}},
            {"name": "task.add", "description": "Add a card to the map-project board; column defaults to todo; layer links it to a layer id that must exist", "inputSchema": {"type": "object", "properties": {"title": {"type": "string"}, "column": {"type": "string", "enum": ["ideas", "todo", "doing", "review", "done"]}, "note": {"type": "string"}, "layer": {"type": "string"}, "db": {"type": "string"}}, "required": ["title"]}},
            {"name": "task.move", "description": "Move a board card to another column (appended at the end)", "inputSchema": {"type": "object", "properties": {"id": {"type": "integer"}, "column": {"type": "string", "enum": ["ideas", "todo", "doing", "review", "done"]}, "db": {"type": "string"}}, "required": ["id", "column"]}},
            {"name": "task.remove", "description": "Remove a board card", "inputSchema": {"type": "object", "properties": {"id": {"type": "integer"}, "db": {"type": "string"}}, "required": ["id"]}},
            {"name": "giscraft_skill_read", "description": "Read a bundled GisCraft domain skill (SKILL.md) by name", "inputSchema": {"type": "object", "properties": {"name": {"type": "string"}}, "required": ["name"]}},
        ]
    })
}

fn str_arg(args: &Value, key: &str) -> Option<String> {
    args.get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
}

/// Run a tool and mark failures with MCP `isError`, so a client never sees an error
/// payload dressed up as a success. The payload itself is unchanged.
fn call_tool(name: &str, args: &Value, connect: Option<u16>) -> Value {
    let mut resp = call_tool_inner(name, args, connect);
    let failed = resp
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .and_then(|t| serde_json::from_str::<Value>(t).ok())
        .is_some_and(|payload| reports_error(&payload));
    if failed {
        resp["isError"] = Value::Bool(true);
    }
    resp
}

fn call_tool_inner(name: &str, args: &Value, connect: Option<u16>) -> Value {
    // Connected mode: the DB-touching tools run in the LIVE app instead of
    // the local headless path, so there is exactly one writer. Everything
    // else (network tools, feature reads, export) stays local.
    if let Some(port) = connect {
        let forward = matches!(
            name,
            "project.status"
                | "layer.add"
                | "layer.list"
                | "layer.remove"
                | "layer.color"
                | "layer.style"
                | "layer.visible"
                | "layer.import"
                | "processing.buffer"
        );
        if forward {
            let result = forward_control(port, name, args.clone());
            return json!({"content": [{"type": "text", "text": result.to_string()}]});
        }
    }
    let result = match name {
        "status" => run(Command::Status),
        "project.status" => project_status(str_arg(args, "db").as_deref()),
        "project.context" => {
            let f = |k: &str| args.get(k).and_then(|v| v.as_f64());
            extras::project_context(
                str_arg(args, "db").as_deref(),
                str_arg(args, "crs").as_deref(),
                f("south"),
                f("west"),
                f("north"),
                f("east"),
                args.get("clear").and_then(|v| v.as_bool()).unwrap_or(false),
            )
        }
        "photos.import" => extras::photos_import(
            str_arg(args, "db").as_deref(),
            str_arg(args, "path").unwrap_or_default().as_str(),
            str_arg(args, "layer_id").as_deref(),
        ),
        "mbtiles.add" => extras::mbtiles_add(
            str_arg(args, "db").as_deref(),
            str_arg(args, "path").unwrap_or_default().as_str(),
            str_arg(args, "layer_id").as_deref(),
        ),
        "processing.hillshade" => {
            let f = |k: &str| args.get(k).and_then(|v| v.as_f64());
            extras::processing_hillshade(
                str_arg(args, "dem").unwrap_or_default().as_str(),
                str_arg(args, "output").as_deref(),
                f("azimuth"),
                f("altitude"),
                f("z_factor"),
                f("haze").map(|v| v as f32),
            )
        }
        "export.gpx" => extras::export_gpx(
            str_arg(args, "db").as_deref(),
            str_arg(args, "id").unwrap_or_default().as_str(),
            str_arg(args, "path").unwrap_or_default().as_str(),
        ),
        "processing.profile" => {
            let f = |k: &str, d: f64| args.get(k).and_then(|v| v.as_f64()).unwrap_or(d);
            let samples = args
                .get("samples")
                .and_then(|v| v.as_u64())
                .map(|n| n as usize)
                .unwrap_or(64);
            extras::processing_profile(
                str_arg(args, "dem").unwrap_or_default().as_str(),
                str_arg(args, "output").as_deref(),
                (f("x0", 0.0), f("y0", 0.5)),
                (f("x1", 1.0), f("y1", 0.5)),
                samples,
                str_arg(args, "title").as_deref(),
            )
        }
        "gpkg.import" => extras::gpkg_import(
            str_arg(args, "db").as_deref(),
            str_arg(args, "path").unwrap_or_default().as_str(),
            str_arg(args, "table").as_deref(),
            str_arg(args, "layer_id").as_deref(),
        ),
        "gpkg.export" => extras::gpkg_export(
            str_arg(args, "db").as_deref(),
            str_arg(args, "id").unwrap_or_default().as_str(),
            str_arg(args, "path").unwrap_or_default().as_str(),
            str_arg(args, "table").as_deref(),
        ),
        "xlsx.import" => extras::xlsx_import(
            str_arg(args, "db").as_deref(),
            str_arg(args, "path").unwrap_or_default().as_str(),
            args.get("sheet")
                .and_then(|v| v.as_u64())
                .map(|n| n as usize),
            str_arg(args, "crs").as_deref(),
            str_arg(args, "layer_id").as_deref(),
        ),
        "layer.add" => {
            let db = str_arg(args, "db");
            layer_add(
                db.as_deref(),
                str_arg(args, "id").unwrap_or_default().as_str(),
                str_arg(args, "name").unwrap_or_default().as_str(),
                str_arg(args, "source"),
                str_arg(args, "geom_type"),
                str_arg(args, "crs"),
                args.get("visible").and_then(|v| v.as_bool()),
            )
        }
        "layer.list" => {
            let db = str_arg(args, "db");
            layer_list(db.as_deref())
        }
        "layer.remove" => {
            let db = str_arg(args, "db");
            layer_remove(
                db.as_deref(),
                str_arg(args, "id").unwrap_or_default().as_str(),
            )
        }
        "layer.color" => {
            let db = str_arg(args, "db");
            layer_color_set(
                db.as_deref(),
                str_arg(args, "id").unwrap_or_default().as_str(),
                str_arg(args, "color").unwrap_or_default().as_str(),
            )
        }
        "geocode.search" => {
            let limit = args.get("limit").and_then(|v| v.as_u64()).and_then(|n| {
                if (1..=50).contains(&n) {
                    u8::try_from(n).ok()
                } else {
                    None
                }
            });
            // Out-of-range limit is a typed error, not a silent clamp.
            if args.get("limit").is_some() && limit.is_none() {
                json!({"error": "invalid input: limit must be 1..50", "op": "geocode.search"})
            } else {
                run(Command::GeocodeSearch {
                    query: str_arg(args, "query").unwrap_or_default(),
                    limit,
                    live: args.get("live").and_then(|v| v.as_bool()).unwrap_or(false),
                })
            }
        }
        "overpass.query" => {
            let f = |k: &str| args.get(k).and_then(|v| v.as_f64());
            let live = args.get("live").and_then(|v| v.as_bool()).unwrap_or(false);
            let ingest = args
                .get("ingest")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let db = str_arg(args, "db");
            if ingest && !live {
                return json!({"content": [{"type": "text", "text": json!({"error": "invalid input: ingest requires live=true (nothing to ingest from a dry-run)", "op": "overpass.query"}).to_string()}]});
            }
            let (south, west, north, east) =
                extras::inherit_bbox(db.as_deref(), f("south"), f("west"), f("north"), f("east"));
            let out = run(Command::OverpassQuery {
                key: str_arg(args, "key").unwrap_or_default(),
                value: str_arg(args, "value").unwrap_or_default(),
                south,
                west,
                north,
                east,
                live,
            });
            if ingest && live && out.get("error").is_none() {
                let key = out
                    .get("key")
                    .and_then(|v| v.as_str())
                    .unwrap_or("overpass");
                let value = out
                    .get("value")
                    .and_then(|v| v.as_str())
                    .unwrap_or("result");
                let slug = format!("{key}-{value}")
                    .chars()
                    .map(|c| if c.is_whitespace() { '_' } else { c })
                    .collect::<String>();
                let hits = out.get("hits").cloned().unwrap_or(Value::Null);
                let stored = ingest_hits(
                    db.as_deref(),
                    &slug,
                    format!("{key}={value}").as_str(),
                    "overpass",
                    "point",
                    &hits,
                    "overpass.query",
                );
                return json!({"content": [{"type": "text", "text": json!({"query_result": out, "ingest": stored}).to_string()}]});
            }
            out
        }
        "features.list" => {
            let db = str_arg(args, "db");
            features_list(db.as_deref(), str_arg(args, "layer_id").as_deref())
        }
        "layer.import" => {
            let out = run(Command::LayerImport {
                path: str_arg(args, "path").unwrap_or_default(),
                format: str_arg(args, "format"),
                layer_id: str_arg(args, "layer_id"),
                crs: str_arg(args, "crs"),
            });
            if out.get("error").is_some() {
                return json!({"content": [{"type": "text", "text": out.to_string()}]});
            }
            let db = str_arg(args, "db");
            let layer = out
                .get("layer")
                .and_then(|v| v.as_str())
                .unwrap_or("import");
            let name = out.get("name").and_then(|v| v.as_str()).unwrap_or("import");
            let hits = out.get("hits").cloned().unwrap_or(Value::Null);
            let geom = infer_geom_type(&hits);
            let stored = ingest_hits(
                db.as_deref(),
                layer,
                name,
                "import",
                geom,
                &hits,
                "layer.import",
            );
            import_summary(&out, stored)
        }
        "wkt.show" => {
            let out = run(Command::WktShow {
                wkt: str_arg(args, "wkt").unwrap_or_default(),
                layer_id: str_arg(args, "layer_id"),
            });
            if out.get("error").is_some() {
                return json!({"content": [{"type": "text", "text": out.to_string()}]});
            }
            let db = str_arg(args, "db");
            let layer = out.get("layer").and_then(|v| v.as_str()).unwrap_or("wkt");
            let name = out.get("name").and_then(|v| v.as_str()).unwrap_or("wkt");
            let hits = out.get("hits").cloned().unwrap_or(Value::Null);
            let geom = infer_geom_type(&hits);
            let stored = ingest_hits(db.as_deref(), layer, name, "wkt", geom, &hits, "wkt.show");
            json!({"wkt_result": out, "ingest": stored})
        }
        "doppler.locate" => {
            let out = run(Command::DopplerLocate {
                path: str_arg(args, "path").unwrap_or_default(),
                south: args.get("south").and_then(|v| v.as_f64()),
                west: args.get("west").and_then(|v| v.as_f64()),
                north: args.get("north").and_then(|v| v.as_f64()),
                east: args.get("east").and_then(|v| v.as_f64()),
                step_deg: args.get("step_deg").and_then(|v| v.as_f64()),
                top_n: args
                    .get("top_n")
                    .and_then(|v| v.as_u64())
                    .and_then(|n| usize::try_from(n).ok()),
                terrain_m: args.get("terrain_m").and_then(|v| v.as_f64()),
                output_layer: str_arg(args, "output_layer"),
            });
            if out.get("error").is_some() {
                return json!({"content": [{"type": "text", "text": out.to_string()}]});
            }
            let db = str_arg(args, "db");
            let layer = out
                .get("layer")
                .and_then(|v| v.as_str())
                .unwrap_or("doppler-hits");
            let name = out
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("doppler-hits");
            let hits = out.get("hits").cloned().unwrap_or(Value::Null);
            let stored = ingest_hits(
                db.as_deref(),
                layer,
                name,
                "doppler",
                "point",
                &hits,
                "doppler.locate",
            );
            json!({"doppler_result": out, "ingest": stored})
        }
        "processing.buffer" => {
            let layer_id = str_arg(args, "layer_id").unwrap_or_default();
            let distance = args
                .get("distance")
                .or_else(|| args.get("distance_m"))
                .and_then(|v| v.as_f64())
                .unwrap_or(200.0);
            let segments = args
                .get("segments")
                .and_then(|v| v.as_u64())
                .and_then(|n| usize::try_from(n).ok());
            let output_layer = str_arg(args, "output_layer");
            let db = str_arg(args, "db");
            layer_buffer(
                db.as_deref(),
                &layer_id,
                distance,
                segments,
                output_layer.as_deref(),
            )
        }
        "processing.grid" => {
            let out = run(Command::ProcessingGrid {
                south: args.get("south").and_then(|v| v.as_f64()),
                west: args.get("west").and_then(|v| v.as_f64()),
                north: args.get("north").and_then(|v| v.as_f64()),
                east: args.get("east").and_then(|v| v.as_f64()),
                cell_size_m: args
                    .get("cell_size")
                    .or_else(|| args.get("cell_size_m"))
                    .and_then(|v| v.as_f64()),
                hex: args.get("hex").and_then(|v| v.as_bool()).unwrap_or(false),
                output_layer: str_arg(args, "output_layer"),
            });
            if out.get("error").is_some() {
                return json!({"content": [{"type": "text", "text": out.to_string()}]});
            }
            let db = str_arg(args, "db");
            let layer = out.get("layer").and_then(|v| v.as_str()).unwrap_or("grid");
            let name = out.get("name").and_then(|v| v.as_str()).unwrap_or("grid");
            let hits = out.get("hits").cloned().unwrap_or(Value::Null);
            let stored = ingest_hits(
                db.as_deref(),
                layer,
                name,
                "processing:grid",
                "polygon",
                &hits,
                "processing.grid",
            );
            json!({"grid_result": out, "ingest": stored})
        }
        "processing.nearest" => {
            let out = run(Command::ProcessingNearest {
                source_layer: str_arg(args, "source_layer").unwrap_or_default(),
                target_layer: str_arg(args, "target_layer").unwrap_or_default(),
                output_layer: str_arg(args, "output_layer"),
            });
            if out.get("error").is_some() {
                return json!({"content": [{"type": "text", "text": out.to_string()}]});
            }
            let db = str_arg(args, "db");
            let source = out
                .get("source_layer")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            let target = out
                .get("target_layer")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            let out_id = out
                .get("output_layer")
                .and_then(|v| v.as_str())
                .unwrap_or("nearest")
                .to_string();
            let conn = match store::open_at(db.as_deref()) {
                Ok(c) => c,
                Err(e) => return json!({"error": e.to_string(), "op": "processing.nearest"}),
            };
            let load = |id: &str| -> Result<Vec<giscraft_core::import::RawFeature>, String> {
                match store::list_features_all(&conn, Some(id)) {
                    Ok(rows) => Ok(rows
                        .into_iter()
                        .map(|f| giscraft_core::import::RawFeature {
                            name: f.name,
                            kind: f.kind,
                            lng: f.lng,
                            lat: f.lat,
                            geom_json: f.geom_json,
                            props: f.props.clone(),
                        })
                        .collect()),
                    Err(e) => Err(e.to_string()),
                }
            };
            let src_feats = match load(&source) {
                Ok(f) => f,
                Err(e) => return json!({"error": e, "op": "processing.nearest"}),
            };
            let tgt_feats = match load(&target) {
                Ok(f) => f,
                Err(e) => return json!({"error": e, "op": "processing.nearest"}),
            };
            let lines = match giscraft_core::processing::nearest_join(&src_feats, &tgt_feats) {
                Ok(l) => l,
                Err(e) => return json!({"error": e.to_string(), "op": "processing.nearest"}),
            };
            let count = lines.len();
            let hits_vec: Vec<Value> = lines
                .iter()
                .map(|f| {
                    let geom: Value = serde_json::from_str(
                        f.geom_json.as_deref().unwrap_or("null"),
                    )
                    .unwrap_or(Value::Null);
                    json!({"name": f.name, "kind": f.kind, "lng": f.lng, "lat": f.lat, "geom": geom})
                })
                .collect();
            let hits = Value::Array(hits_vec);
            let stored = ingest_hits(
                db.as_deref(),
                &out_id,
                &out_id,
                "processing:nearest",
                "line",
                &hits,
                "processing.nearest",
            );
            json!({"nearest_result": out, "layer": out_id, "count": count, "ingest": stored})
        }
        "processing.geodesic" => {
            let out = run(Command::ProcessingGeodesic {
                shape: str_arg(args, "shape").unwrap_or_default(),
                lng: args.get("lng").and_then(|v| v.as_f64()),
                lat: args.get("lat").and_then(|v| v.as_f64()),
                radius_m: args.get("radius_m").and_then(|v| v.as_f64()),
                major_m: args.get("major_m").and_then(|v| v.as_f64()),
                minor_m: args.get("minor_m").and_then(|v| v.as_f64()),
                bearing_deg: args.get("bearing_deg").and_then(|v| v.as_f64()),
                lng2: args.get("lng2").and_then(|v| v.as_f64()),
                lat2: args.get("lat2").and_then(|v| v.as_f64()),
                segments: args
                    .get("segments")
                    .and_then(|v| v.as_u64())
                    .and_then(|n| usize::try_from(n).ok()),
                output_layer: str_arg(args, "output_layer"),
            });
            if out.get("error").is_some() {
                return json!({"content": [{"type": "text", "text": out.to_string()}]});
            }
            let db = str_arg(args, "db");
            let layer = out
                .get("layer")
                .and_then(|v| v.as_str())
                .unwrap_or("geodesic");
            let name = out
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("geodesic");
            let hits = out.get("hits").cloned().unwrap_or(Value::Null);
            let geom = infer_geom_type(&hits);
            let stored = ingest_hits(
                db.as_deref(),
                layer,
                name,
                "processing:geodesic",
                geom,
                &hits,
                "processing.geodesic",
            );
            json!({"geodesic_result": out, "ingest": stored})
        }
        "map.forge" => {
            let live = args.get("live").and_then(|v| v.as_bool()).unwrap_or(false);
            let ingest = args
                .get("ingest")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let db = str_arg(args, "db");
            if ingest && !live {
                return json!({"content": [{"type": "text", "text": json!({"error": "invalid input: ingest requires live=true (nothing to ingest from a dry-run)", "op": "map.forge"}).to_string()}]});
            }
            let out = run(Command::MapForge {
                path: str_arg(args, "path").unwrap_or_default(),
                live,
            });
            if out.get("error").is_some() {
                return out;
            }
            if ingest && live {
                let slug = out
                    .get("slug")
                    .and_then(|v| v.as_str())
                    .unwrap_or("mapforge")
                    .to_string();
                let mut ingested: Vec<Value> = Vec::new();
                if let Some(layers) = out.get("layers").and_then(|v| v.as_array()) {
                    for layer in layers {
                        let id = layer.get("id").and_then(|v| v.as_str()).unwrap_or("layer");
                        let name = layer.get("name").and_then(|v| v.as_str()).unwrap_or(id);
                        let hits = layer.get("hits").cloned().unwrap_or(Value::Null);
                        ingested.push(ingest_hits(
                            db.as_deref(),
                            id,
                            name,
                            format!("mapforge:{slug}").as_str(),
                            "point",
                            &hits,
                            "map.forge",
                        ));
                    }
                }
                return json!({"content": [{"type": "text", "text": json!({"forge_result": out, "ingest": ingested}).to_string()}]});
            }
            out
        }
        "export.png" => {
            let dim = |k: &str, d: u32| {
                args.get(k)
                    .and_then(Value::as_u64)
                    .and_then(|n| u32::try_from(n).ok())
                    .unwrap_or(d)
            };
            let (w, h) = (dim("width", 1280), dim("height", 860));
            if !(64..=4096).contains(&w) || !(64..=4096).contains(&h) {
                json!({"error": "invalid input: width and height must be 64..4096", "op": "export.png"})
            } else {
                extras::export_png_with_layout(
                    str_arg(args, "db").as_deref(),
                    str_arg(args, "path").as_deref(),
                    w,
                    h,
                    args.get("tiles").and_then(Value::as_bool).unwrap_or(true),
                    str_arg(args, "layer").as_deref().filter(|l| !l.is_empty()),
                    args.get("layout").and_then(Value::as_bool).unwrap_or(false),
                    str_arg(args, "title")
                        .as_deref()
                        .filter(|t| !t.trim().is_empty()),
                )
            }
        }
        "places.categories" => extras::places_categories(),
        "places.find" => {
            let f = |k: &str| args.get(k).and_then(Value::as_f64);
            let area = match (f("lat"), f("lng"), f("south"), f("west"), f("north"), f("east")) {
                (Some(lat), Some(lng), None, None, None, None) => Ok(extras::Area::Near {
                    lat,
                    lng,
                    radius_m: f("radius_m").unwrap_or(800.0),
                }),
                (None, None, Some(south), Some(west), Some(north), Some(east)) => {
                    Ok(extras::Area::Bbox {
                        south,
                        west,
                        north,
                        east,
                    })
                }
                _ => Err("invalid input: give lat and lng (and radius_m), or south, west, north and east"),
            };
            match area {
                Ok(a) => extras::places_find(
                    str_arg(args, "db").as_deref(),
                    str_arg(args, "category").unwrap_or_default().as_str(),
                    a,
                    args.get("ingest").and_then(Value::as_bool).unwrap_or(true),
                ),
                Err(e) => json!({"error": e, "op": "places.find"}),
            }
        }
        "layer.visible" => match args.get("visible").and_then(Value::as_bool) {
            Some(v) => extras::layer_visible(
                str_arg(args, "db").as_deref(),
                str_arg(args, "id").unwrap_or_default().as_str(),
                v,
            ),
            None => {
                json!({"error": "invalid input: visible must be true or false", "op": "layer.visible"})
            }
        },
        "layer.style" => {
            let f = |k: &str| args.get(k).and_then(Value::as_f64).map(|v| v as f32);
            extras::layer_style(
                str_arg(args, "db").as_deref(),
                str_arg(args, "id").unwrap_or_default().as_str(),
                f("point_radius"),
                f("line_width"),
                f("opacity"),
                args.get("reset").and_then(Value::as_bool).unwrap_or(false),
                &extras::ClassifyArgs {
                    mode: str_arg(args, "classify_mode"),
                    field: str_arg(args, "classify_field"),
                    classes: args.get("classes").and_then(Value::as_u64),
                    method: str_arg(args, "method"),
                },
            )
        }
        "position.get" => {
            route_ops::position_get(args.get("timeout_s").and_then(|v| v.as_u64()).unwrap_or(15))
        }
        "route.walk" | "route.plan" => {
            let (db, pbf, from, to, here, layer) = (
                str_arg(args, "db"),
                str_arg(args, "pbf"),
                str_arg(args, "from").unwrap_or_else(|| "here".to_string()),
                str_arg(args, "to").unwrap_or_default(),
                str_arg(args, "here"),
                str_arg(args, "layer_id"),
            );
            let trip = route_ops::Trip {
                db: db.as_deref(),
                pbf: pbf.as_deref(),
                from: &from,
                to: &to,
                here: here.as_deref(),
                layer_id: layer.as_deref(),
                full: args.get("full").and_then(|v| v.as_bool()).unwrap_or(false),
            };
            if name == "route.walk" {
                route_ops::route_walk(&trip)
            } else {
                route_ops::route_plan(&trip, &str_arg(args, "mode").unwrap_or_default())
            }
        }
        "route.transit" => {
            let g = |k: &str| str_arg(args, k);
            let (db, gtfs, from, to, here, depart, date, layer) = (
                g("db"),
                g("gtfs"),
                g("from"),
                g("to"),
                g("here"),
                g("depart"),
                g("date"),
                g("layer_id"),
            );
            route_ops::route_transit(&route_ops::TransitArgs {
                db: db.as_deref(),
                gtfs: gtfs.as_deref(),
                from: from.as_deref().unwrap_or("here"),
                to: to.as_deref().unwrap_or_default(),
                here: here.as_deref(),
                depart: depart.as_deref(),
                date: date.as_deref(),
                layer_id: layer.as_deref(),
                pbf: g("pbf").as_deref(),
            })
        }
        "route.reach" => {
            let g = |k: &str| str_arg(args, k);
            // Accept minutes as "10,20", 20 or [10, 20].
            let minutes = match args.get("minutes") {
                Some(Value::Array(a)) => a
                    .iter()
                    .map(|v| v.to_string())
                    .collect::<Vec<_>>()
                    .join(","),
                Some(Value::Number(n)) => n.to_string(),
                _ => g("minutes").unwrap_or_else(|| "10,20,30".to_string()),
            };
            let (gtfs, depart, date) = (g("gtfs"), g("depart"), g("date"));
            reach_ops::route_reach(&reach_ops::ReachArgs {
                db: g("db").as_deref(),
                from: g("from").as_deref().unwrap_or("here"),
                here: g("here").as_deref(),
                minutes: &minutes,
                mode: g("mode").as_deref().unwrap_or("walk"),
                pbf: g("pbf").as_deref(),
                when: reach_ops::When {
                    gtfs: gtfs.as_deref(),
                    depart: depart.as_deref(),
                    date: date.as_deref(),
                },
                layer_id: g("layer_id").as_deref(),
            })
        }
        "transit.departures" => {
            let g = |k: &str| str_arg(args, k);
            let (gtfs, at, date) = (g("gtfs"), g("at"), g("date"));
            reach_ops::transit_departures(&reach_ops::BoardArgs {
                near: g("near").as_deref().unwrap_or("here"),
                here: g("here").as_deref(),
                when: reach_ops::When {
                    gtfs: gtfs.as_deref(),
                    depart: at.as_deref(),
                    date: date.as_deref(),
                },
                radius_m: args
                    .get("radius_m")
                    .and_then(Value::as_f64)
                    .unwrap_or(500.0),
                limit: args
                    .get("limit")
                    .and_then(Value::as_u64)
                    .and_then(|n| usize::try_from(n).ok())
                    .unwrap_or(20),
                live: args.get("live").and_then(Value::as_bool).unwrap_or(true),
            })
        }
        "transit.timetables" => reach_ops::transit_timetables(str_arg(args, "id").as_deref()),
        "osm.pbf_import" => {
            let f = |k: &str| args.get(k).and_then(|v| v.as_f64());
            match pbf_bbox(f("south"), f("west"), f("north"), f("east")) {
                Ok(bbox) => overlay_ops::pbf_import(
                    str_arg(args, "db").as_deref(),
                    &str_arg(args, "path").unwrap_or_default(),
                    &str_arg(args, "filter").unwrap_or_default(),
                    bbox,
                    args.get("ways").and_then(|v| v.as_bool()).unwrap_or(true),
                    args.get("max_features")
                        .and_then(|v| v.as_u64())
                        .and_then(|n| usize::try_from(n).ok())
                        .unwrap_or(100_000),
                    str_arg(args, "layer_id").as_deref(),
                ),
                Err(e) => json!({"error": e, "op": "osm.pbf_import"}),
            }
        }
        "processing.clip" => overlay_ops::clip(
            str_arg(args, "db").as_deref(),
            &str_arg(args, "layer_id").unwrap_or_default(),
            &str_arg(args, "clip_layer").unwrap_or_default(),
            args.get("invert")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            str_arg(args, "output_layer").as_deref(),
        ),
        "processing.dissolve" => overlay_ops::dissolve(
            str_arg(args, "db").as_deref(),
            &str_arg(args, "layer_id").unwrap_or_default(),
            str_arg(args, "by_field").as_deref(),
            str_arg(args, "output_layer").as_deref(),
        ),
        "layer.export" => extras::layer_export(
            str_arg(args, "db").as_deref(),
            str_arg(args, "id").unwrap_or_default().as_str(),
            str_arg(args, "path").unwrap_or_default().as_str(),
            str_arg(args, "crs").as_deref(),
        ),
        "crs.transform" => {
            let pts: Option<Vec<(f64, f64)>> =
                args.get("points").and_then(Value::as_array).map(|a| {
                    a.iter()
                        .filter_map(|p| {
                            let p = p.as_array()?;
                            Some((p.first()?.as_f64()?, p.get(1)?.as_f64()?))
                        })
                        .collect()
                });
            match pts {
                Some(p) if !p.is_empty() => extras::crs_transform(
                    str_arg(args, "from").unwrap_or_default().as_str(),
                    str_arg(args, "to").unwrap_or_default().as_str(),
                    &p,
                ),
                _ => {
                    json!({"error": "invalid input: points must be [[x, y], ...]", "op": "crs.transform"})
                }
            }
        }
        "setup.show" => extras::setup_show(),
        "setup.check" => extras::setup_check(),
        "setup.set" => extras::setup_set(&extras::SetupChange {
            project_db: str_arg(args, "project_db"),
            overpass_url: str_arg(args, "overpass_url"),
            photon_url: str_arg(args, "photon_url"),
            home: str_arg(args, "home"),
            home_zoom: args
                .get("home_zoom")
                .and_then(Value::as_f64)
                .map(|z| z as f32),
        }),
        "giscraft_skill_read" => {
            let n = str_arg(args, "name").unwrap_or_default();
            match giscraft_core::skills::skill_read(&n) {
                Ok(v) => v,
                Err(e) => json!({"error": e}),
            }
        }
        "task.list" => task_list(
            str_arg(args, "db").as_deref(),
            str_arg(args, "column").as_deref(),
        ),
        "task.add" => task_add(
            str_arg(args, "db").as_deref(),
            str_arg(args, "column")
                .filter(|c| !c.is_empty())
                .as_deref()
                .unwrap_or("todo"),
            str_arg(args, "title").unwrap_or_default().as_str(),
            str_arg(args, "note").unwrap_or_default().as_str(),
            str_arg(args, "layer").as_deref(),
        ),
        "task.move" => match task_id_arg(args) {
            Ok(id) => task_move(
                str_arg(args, "db").as_deref(),
                id,
                str_arg(args, "column").unwrap_or_default().as_str(),
            ),
            Err(e) => json!({"error": e, "op": "task.move"}),
        },
        "task.remove" => match task_id_arg(args) {
            Ok(id) => task_remove(str_arg(args, "db").as_deref(), id),
            Err(e) => json!({"error": e, "op": "task.remove"}),
        },
        _ => json!({"error": format!("unknown tool: {name}")}),
    };
    json!({"content": [{"type": "text", "text": result.to_string()}]})
}

/// Minimal MCP 2026-07-28 server over stdio. Line-delimited JSON-RPC.
/// With `connect`, the DB-touching tools run in the live app instead.
fn run_mcp_stdio(connect: Option<u16>) {
    if let Some(port) = connect {
        eprintln!("giscraft-mcp: MCP server on stdio, connected to app 127.0.0.1:{port}");
    } else {
        eprintln!("giscraft-mcp: MCP server listening on stdio");
    }
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    for line in stdin.lock().lines() {
        let line = match line {
            Ok(line) => line,
            Err(_) => break,
        };
        if line.trim().is_empty() {
            continue;
        }
        let req: Value = match serde_json::from_str(&line) {
            Ok(value) => value,
            Err(e) => {
                let resp = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": {"code": -32700, "message": format!("parse error: {e}")}
                });
                if let Ok(text) = serde_json::to_string(&resp) {
                    let _ = writeln!(out, "{text}");
                    let _ = out.flush();
                }
                continue;
            }
        };
        let id = req.get("id").cloned().unwrap_or(Value::Null);
        let method = req.get("method").and_then(|m| m.as_str()).unwrap_or("");
        let is_notification = req.get("id").is_none();

        let result: Option<Value> = match method {
            "initialize" => Some(json!({
                "protocolVersion": negotiate_protocol(req.get("params")),
                "capabilities": {"tools": {}, "resources": {"listChanged": false}},
                "serverInfo": {"name": "giscraft-mcp", "version": env!("CARGO_PKG_VERSION")},
            })),
            "tools/list" => Some(tools_list()),
            "tools/call" => {
                let params = req.get("params").cloned().unwrap_or(json!({}));
                let tname = params.get("name").and_then(|n| n.as_str()).unwrap_or("");
                let targs = params.get("arguments").cloned().unwrap_or(json!({}));
                Some(call_tool(tname, &targs, connect))
            }
            "resources/list" => Some(json!({"resources": giscraft_core::skills::mcp_resources()})),
            "resources/read" => {
                let uri = req
                    .get("params")
                    .and_then(|p| p.get("uri"))
                    .and_then(|u| u.as_str())
                    .unwrap_or("");
                if let Some(s) = giscraft_core::skills::skill_by_uri(uri) {
                    Some(json!({
                        "contents": [{"uri": s.uri, "mimeType": "text/markdown", "text": s.content}]
                    }))
                } else {
                    let resp = json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": {"code": -32002, "message": format!("Resource not found: {uri}")}
                    });
                    if let Ok(text) = serde_json::to_string(&resp) {
                        let _ = writeln!(out, "{text}");
                        let _ = out.flush();
                    }
                    continue;
                }
            }
            "ping" => Some(json!({})),
            _ => {
                if is_notification {
                    None
                } else {
                    let resp = json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": {"code": -32601, "message": format!("unknown method: {method}")}
                    });
                    if let Ok(text) = serde_json::to_string(&resp) {
                        let _ = writeln!(out, "{text}");
                        let _ = out.flush();
                    }
                    continue;
                }
            }
        };

        if is_notification {
            continue;
        }
        let body = result.unwrap_or(json!({}));
        let resp = json!({"jsonrpc": "2.0", "id": id, "result": body});
        if let Ok(text) = serde_json::to_string(&resp) {
            let _ = writeln!(out, "{text}");
            let _ = out.flush();
        }
    }
}

/// Newest MCP revision this server speaks.
const PROTOCOL_VERSION: &str = "2026-07-28";
/// Revisions this server can answer in. On `initialize` the client's requested version is
/// echoed when listed, else [`PROTOCOL_VERSION`] (MCP version negotiation, as in craft-biz).
/// Claude Desktop rejects a fixed 2026-07-28 reply ("protocol version is not supported").
const SUPPORTED_PROTOCOL_VERSIONS: &[&str] = &[
    PROTOCOL_VERSION,
    "2025-11-25",
    "2025-06-18",
    "2025-03-26",
    "2024-11-05",
];

fn negotiate_protocol(params: Option<&Value>) -> &'static str {
    let asked = params
        .and_then(|p| p.get("protocolVersion"))
        .and_then(Value::as_str);
    SUPPORTED_PROTOCOL_VERSIONS
        .iter()
        .copied()
        .find(|v| Some(*v) == asked)
        .unwrap_or(PROTOCOL_VERSION)
}
/// Windows gives the main thread 1 MB of stack. In debug builds the CLI dispatch below
/// (one large match full of `json!` temporaries) needs more than that and overflowed,
/// so the real entry point runs on a thread with an explicit 16 MB stack.
fn main() {
    let worker = std::thread::Builder::new()
        .name("giscraft-mcp".to_string())
        .stack_size(16 * 1024 * 1024)
        .spawn(real_main);
    match worker.map(|h| h.join()) {
        Ok(Ok(())) => {}
        Ok(Err(_)) => std::process::exit(101),
        Err(e) => {
            eprintln!("giscraft-mcp: could not start: {e}");
            std::process::exit(1);
        }
    }
}

fn real_main() {
    let cli = Cli::parse();
    match cli.command {
        Commands::Status { json } => show(run(Command::Status), json, "giscraft-mcp status"),
        Commands::ProjectStatus { db, json } => {
            show(project_status(db.as_deref()), json, "project")
        }
        Commands::LayerAdd {
            id,
            name,
            source,
            geom_type,
            crs,
            visible,
            db,
            json,
        } => show(
            layer_add(
                db.as_deref(),
                &id,
                &name,
                Some(source),
                Some(geom_type),
                crs,
                Some(visible),
            ),
            json,
            "layer.add",
        ),
        Commands::LayerList { db, json } => {
            show(layer_list(db.as_deref()), json, "layers");
        }
        Commands::ProjectContext {
            crs,
            south,
            west,
            north,
            east,
            clear,
            db,
            json,
        } => {
            show(
                extras::project_context(
                    db.as_deref(),
                    crs.as_deref(),
                    south,
                    west,
                    north,
                    east,
                    clear,
                ),
                json,
                "project.context",
            );
        }
        Commands::PhotosImport {
            path,
            layer_id,
            db,
            json,
        } => {
            show(
                extras::photos_import(db.as_deref(), &path, layer_id.as_deref()),
                json,
                "photos.import",
            );
        }
        Commands::MbtilesAdd {
            path,
            layer_id,
            db,
            json,
        } => {
            show(
                extras::mbtiles_add(db.as_deref(), &path, layer_id.as_deref()),
                json,
                "mbtiles.add",
            );
        }
        Commands::ProcessingHillshade {
            dem,
            output,
            azimuth,
            altitude,
            z_factor,
            haze,
            json,
        } => {
            show(
                extras::processing_hillshade(
                    &dem,
                    output.as_deref(),
                    azimuth,
                    altitude,
                    z_factor,
                    haze,
                ),
                json,
                "processing.hillshade",
            );
        }
        Commands::ExportGpx { id, path, db, json } => {
            show(
                extras::export_gpx(db.as_deref(), &id, &path),
                json,
                "export.gpx",
            );
        }
        Commands::ProcessingProfile {
            dem,
            output,
            x0,
            y0,
            x1,
            y1,
            samples,
            title,
            json,
        } => {
            show(
                extras::processing_profile(
                    &dem,
                    output.as_deref(),
                    (x0, y0),
                    (x1, y1),
                    samples,
                    title.as_deref(),
                ),
                json,
                "processing.profile",
            );
        }
        Commands::GpkgImport {
            path,
            table,
            layer_id,
            db,
            json,
        } => {
            show(
                extras::gpkg_import(db.as_deref(), &path, table.as_deref(), layer_id.as_deref()),
                json,
                "gpkg.import",
            );
        }
        Commands::GpkgExport {
            id,
            path,
            table,
            db,
            json,
        } => {
            show(
                extras::gpkg_export(db.as_deref(), &id, &path, table.as_deref()),
                json,
                "gpkg.export",
            );
        }
        Commands::XlsxImport {
            path,
            sheet,
            crs,
            layer_id,
            db,
            json,
        } => {
            show(
                extras::xlsx_import(
                    db.as_deref(),
                    &path,
                    sheet,
                    crs.as_deref(),
                    layer_id.as_deref(),
                ),
                json,
                "xlsx.import",
            );
        }
        Commands::LayerRemove { id, db, json } => {
            show(layer_remove(db.as_deref(), &id), json, "layer.remove");
        }
        Commands::LayerColor {
            id,
            color,
            db,
            json,
        } => {
            show(
                layer_color_set(db.as_deref(), &id, &color),
                json,
                "layer.color",
            );
        }
        Commands::GeocodeSearch {
            query,
            limit,
            live,
            json,
        } => show(
            run(Command::GeocodeSearch { query, limit, live }),
            json,
            "geocode.search",
        ),
        Commands::OverpassQuery {
            key,
            value,
            south,
            west,
            north,
            east,
            live,
            ingest,
            db,
            json,
        } => {
            if ingest && !live {
                show(
                    json!({"error": "invalid input: ingest requires --live (nothing to ingest from a dry-run)", "op": "overpass.query"}),
                    json,
                    "overpass.query",
                );
            } else {
                let (south, west, north, east) =
                    extras::inherit_bbox(db.as_deref(), south, west, north, east);
                let out = run(Command::OverpassQuery {
                    key: key.clone(),
                    value: value.clone(),
                    south,
                    west,
                    north,
                    east,
                    live,
                });
                if ingest && live && out.get("error").is_none() {
                    let slug = format!("{key}-{value}")
                        .chars()
                        .map(|c| if c.is_whitespace() { '_' } else { c })
                        .collect::<String>();
                    let hits = out.get("hits").cloned().unwrap_or(Value::Null);
                    let stored = ingest_hits(
                        db.as_deref(),
                        &slug,
                        format!("{key}={value}").as_str(),
                        "overpass",
                        "point",
                        &hits,
                        "overpass.query",
                    );
                    show(
                        json!({"query_result": out, "ingest": stored}),
                        json,
                        "overpass.query",
                    );
                } else {
                    show(out, json, "overpass.query");
                }
            }
        }
        Commands::FeaturesList { layer_id, db, json } => show(
            features_list(db.as_deref(), layer_id.as_deref()),
            json,
            "features.list",
        ),
        Commands::LayerImport {
            path,
            format,
            layer_id,
            crs,
            db,
            json,
        } => {
            let out = run(Command::LayerImport {
                path,
                format,
                layer_id,
                crs,
            });
            if out.get("error").is_some() {
                show(out, json, "layer.import");
            } else {
                let layer = out
                    .get("layer")
                    .and_then(|v| v.as_str())
                    .unwrap_or("import")
                    .to_string();
                let name = out
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("import")
                    .to_string();
                let hits = out.get("hits").cloned().unwrap_or(Value::Null);
                let geom = infer_geom_type(&hits);
                let stored = ingest_hits(
                    db.as_deref(),
                    &layer,
                    &name,
                    "import",
                    geom,
                    &hits,
                    "layer.import",
                );
                show(import_summary(&out, stored), json, "layer.import");
            }
        }
        Commands::ProcessingBuffer {
            layer_id,
            distance,
            segments,
            output_layer,
            db,
            json,
        } => {
            let result = layer_buffer(
                db.as_deref(),
                &layer_id,
                distance,
                segments,
                output_layer.as_deref(),
            );
            show(result, json, "processing.buffer");
        }
        Commands::ProcessingGrid {
            south,
            west,
            north,
            east,
            cell_size,
            hex,
            output_layer,
            db,
            json,
        } => {
            let out = run(Command::ProcessingGrid {
                south: Some(south),
                west: Some(west),
                north: Some(north),
                east: Some(east),
                cell_size_m: Some(cell_size),
                hex,
                output_layer,
            });
            if out.get("error").is_some() {
                show(out, json, "processing.grid");
            } else {
                let layer = out
                    .get("layer")
                    .and_then(|v| v.as_str())
                    .unwrap_or("grid")
                    .to_string();
                let name = out
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("grid")
                    .to_string();
                let hits = out.get("hits").cloned().unwrap_or(Value::Null);
                let stored = ingest_hits(
                    db.as_deref(),
                    &layer,
                    &name,
                    "processing:grid",
                    "polygon",
                    &hits,
                    "processing.grid",
                );
                show(
                    json!({"grid_result": out, "ingest": stored}),
                    json,
                    "processing.grid",
                );
            }
        }
        Commands::ProcessingNearest {
            source_layer,
            target_layer,
            output_layer,
            db,
            json,
        } => {
            let out = run(Command::ProcessingNearest {
                source_layer: source_layer.clone(),
                target_layer: target_layer.clone(),
                output_layer: output_layer.clone(),
            });
            if out.get("error").is_some() {
                show(out, json, "processing.nearest");
            } else {
                let out_id = out
                    .get("output_layer")
                    .and_then(|v| v.as_str())
                    .unwrap_or("nearest")
                    .to_string();
                let conn = match store::open_at(db.as_deref()) {
                    Ok(c) => c,
                    Err(e) => {
                        show(
                            json!({"error": e.to_string(), "op": "processing.nearest"}),
                            json,
                            "processing.nearest",
                        );
                        return;
                    }
                };
                let load = |id: &str| -> Result<Vec<giscraft_core::import::RawFeature>, String> {
                    match store::list_features_all(&conn, Some(id)) {
                        Ok(rows) => Ok(rows
                            .into_iter()
                            .map(|f| giscraft_core::import::RawFeature {
                                name: f.name,
                                kind: f.kind,
                                lng: f.lng,
                                lat: f.lat,
                                geom_json: f.geom_json,
                                props: f.props.clone(),
                            })
                            .collect()),
                        Err(e) => Err(e.to_string()),
                    }
                };
                let joined = load(&source_layer)
                    .and_then(|s| load(&target_layer).map(|t| (s, t)))
                    .and_then(|(s, t)| {
                        giscraft_core::processing::nearest_join(&s, &t).map_err(|e| e.to_string())
                    });
                match joined {
                    Err(e) => show(
                        json!({"error": e, "op": "processing.nearest"}),
                        json,
                        "processing.nearest",
                    ),
                    Ok(lines) => {
                        let count = lines.len();
                        let hits_vec: Vec<Value> = lines
                            .iter()
                            .map(|f| {
                                let geom: Value = serde_json::from_str(
                                    f.geom_json.as_deref().unwrap_or("null"),
                                )
                                .unwrap_or(Value::Null);
                                json!({"name": f.name, "kind": f.kind, "lng": f.lng, "lat": f.lat, "geom": geom})
                            })
                            .collect();
                        let hits = Value::Array(hits_vec);
                        let stored = ingest_hits(
                            db.as_deref(),
                            &out_id,
                            &out_id,
                            "processing:nearest",
                            "line",
                            &hits,
                            "processing.nearest",
                        );
                        show(
                            json!({"nearest_result": out, "layer": out_id, "count": count, "ingest": stored}),
                            json,
                            "processing.nearest",
                        );
                    }
                }
            }
        }
        Commands::ProcessingGeodesic {
            shape,
            lng,
            lat,
            radius_m,
            major_m,
            minor_m,
            bearing_deg,
            lng2,
            lat2,
            segments,
            output_layer,
            db,
            json,
        } => {
            let out = run(Command::ProcessingGeodesic {
                shape,
                lng,
                lat,
                radius_m,
                major_m,
                minor_m,
                bearing_deg,
                lng2,
                lat2,
                segments,
                output_layer,
            });
            if out.get("error").is_some() {
                show(out, json, "processing.geodesic");
            } else {
                let layer = out
                    .get("layer")
                    .and_then(|v| v.as_str())
                    .unwrap_or("geodesic")
                    .to_string();
                let name = out
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("geodesic")
                    .to_string();
                let hits = out.get("hits").cloned().unwrap_or(Value::Null);
                let geom = infer_geom_type(&hits);
                let stored = ingest_hits(
                    db.as_deref(),
                    &layer,
                    &name,
                    "processing:geodesic",
                    geom,
                    &hits,
                    "processing.geodesic",
                );
                show(
                    json!({"geodesic_result": out, "ingest": stored}),
                    json,
                    "processing.geodesic",
                );
            }
        }
        Commands::ForgeFromSpec {
            path,
            live,
            ingest,
            db,
            json,
        } => {
            if ingest && !live {
                show(
                    json!({"error": "invalid input: ingest requires --live (nothing to ingest from a dry-run)", "op": "map.forge"}),
                    json,
                    "map.forge",
                );
            } else {
                let out = run(Command::MapForge { path, live });
                if out.get("error").is_some() || !(ingest && live) {
                    show(out, json, "map.forge");
                } else {
                    let slug = out
                        .get("slug")
                        .and_then(|v| v.as_str())
                        .unwrap_or("mapforge")
                        .to_string();
                    let mut ingested: Vec<Value> = Vec::new();
                    if let Some(layers) = out.get("layers").and_then(|v| v.as_array()) {
                        for layer in layers {
                            let id = layer.get("id").and_then(|v| v.as_str()).unwrap_or("layer");
                            let name = layer.get("name").and_then(|v| v.as_str()).unwrap_or(id);
                            let hits = layer.get("hits").cloned().unwrap_or(Value::Null);
                            ingested.push(ingest_hits(
                                db.as_deref(),
                                id,
                                name,
                                format!("mapforge:{slug}").as_str(),
                                "point",
                                &hits,
                                "map.forge",
                            ));
                        }
                    }
                    show(
                        json!({"forge_result": out, "ingest": ingested}),
                        json,
                        "map.forge",
                    );
                }
            }
        }
        Commands::WktShow {
            wkt,
            layer_id,
            db,
            json,
        } => {
            let out = run(Command::WktShow { wkt, layer_id });
            if out.get("error").is_some() {
                show(out, json, "wkt.show");
            } else {
                let layer = out
                    .get("layer")
                    .and_then(|v| v.as_str())
                    .unwrap_or("wkt")
                    .to_string();
                let name = out
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("wkt")
                    .to_string();
                let hits = out.get("hits").cloned().unwrap_or(Value::Null);
                let geom = infer_geom_type(&hits);
                let stored =
                    ingest_hits(db.as_deref(), &layer, &name, "wkt", geom, &hits, "wkt.show");
                show(
                    json!({"wkt_result": out, "ingest": stored}),
                    json,
                    "wkt.show",
                );
            }
        }
        Commands::DopplerLocate {
            path,
            south,
            west,
            north,
            east,
            step_deg,
            top_n,
            terrain_m,
            output_layer,
            db,
            json,
        } => {
            let out = run(Command::DopplerLocate {
                path,
                south,
                west,
                north,
                east,
                step_deg,
                top_n,
                terrain_m,
                output_layer,
            });
            if out.get("error").is_some() {
                show(out, json, "doppler.locate");
            } else {
                let layer = out
                    .get("layer")
                    .and_then(|v| v.as_str())
                    .unwrap_or("doppler-hits")
                    .to_string();
                let name = out
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("doppler-hits")
                    .to_string();
                let hits = out.get("hits").cloned().unwrap_or(Value::Null);
                let stored = ingest_hits(
                    db.as_deref(),
                    &layer,
                    &name,
                    "doppler",
                    "point",
                    &hits,
                    "doppler.locate",
                );
                show(
                    json!({"doppler_result": out, "ingest": stored}),
                    json,
                    "doppler.locate",
                );
            }
        }
        Commands::TaskList { column, db, json } => {
            show(
                task_list(db.as_deref(), column.as_deref()),
                json,
                "task.list",
            );
        }
        Commands::TaskAdd {
            title,
            column,
            note,
            layer,
            db,
            json,
        } => {
            show(
                task_add(db.as_deref(), &column, &title, &note, layer.as_deref()),
                json,
                "task.add",
            );
        }
        Commands::TaskMove {
            id,
            column,
            db,
            json,
        } => {
            show(task_move(db.as_deref(), id, &column), json, "task.move");
        }
        Commands::TaskRemove { id, db, json } => {
            show(task_remove(db.as_deref(), id), json, "task.remove");
        }
        Commands::ExportPng {
            path,
            width,
            height,
            no_tiles,
            layer,
            layout,
            title,
            db,
            json,
        } => {
            let out = if (64..=4096).contains(&width) && (64..=4096).contains(&height) {
                extras::export_png_with_layout(
                    db.as_deref(),
                    path.as_deref(),
                    width,
                    height,
                    !no_tiles,
                    layer.as_deref(),
                    layout,
                    title.as_deref(),
                )
            } else {
                json!({"error": "invalid input: width and height must be 64..4096", "op": "export.png"})
            };
            show(out, json, "export.png");
        }
        Commands::PlacesCategories { json } => {
            show(extras::places_categories(), json, "places.categories");
        }
        Commands::PlacesFind {
            category,
            near,
            radius_m,
            south,
            west,
            north,
            east,
            no_ingest,
            db,
            json,
        } => {
            let area = match (near, south, west, north, east) {
                (Some(n), None, None, None, None) => giscraft_core::geo::parse_latlng(&n)
                    .map(|p| extras::Area::Near {
                        lat: p.lat,
                        lng: p.lng,
                        radius_m,
                    })
                    .map_err(|e| e.to_string()),
                (None, Some(south), Some(west), Some(north), Some(east)) => Ok(extras::Area::Bbox {
                    south,
                    west,
                    north,
                    east,
                }),
                _ => Err("invalid input: give --near \"lat, lng\" or all of --south --west --north --east".to_string()),
            };
            let out = match area {
                Ok(a) => extras::places_find(db.as_deref(), &category, a, !no_ingest),
                Err(e) => json!({"error": e, "op": "places.find"}),
            };
            show(out, json, "places.find");
        }
        Commands::LayerVisible { id, hide, db, json } => {
            show(
                extras::layer_visible(db.as_deref(), &id, !hide),
                json,
                "layer.visible",
            );
        }
        Commands::LayerStyle {
            id,
            point_radius,
            line_width,
            opacity,
            reset,
            classify,
            field,
            classes,
            method,
            db,
            json,
        } => show(
            extras::layer_style(
                db.as_deref(),
                &id,
                point_radius,
                line_width,
                opacity,
                reset,
                &extras::ClassifyArgs {
                    mode: classify,
                    field,
                    classes,
                    method,
                },
            ),
            json,
            "layer.style",
        ),
        Commands::PositionGet { timeout, json } => {
            show(route_ops::position_get(timeout), json, "position.get")
        }
        Commands::RouteWalk {
            to,
            from,
            here,
            pbf,
            layer_id,
            full,
            mode,
            db,
            json,
        } => {
            let trip = route_ops::Trip {
                db: db.as_deref(),
                pbf: pbf.as_deref(),
                from: &from,
                to: &to,
                here: here.as_deref(),
                layer_id: layer_id.as_deref(),
                full,
            };
            match mode {
                Some(m) => show(route_ops::route_plan(&trip, &m), json, "route.plan"),
                None => show(route_ops::route_walk(&trip), json, "route.walk"),
            }
        }
        Commands::RouteTransit {
            to,
            from,
            here,
            gtfs,
            depart,
            date,
            layer_id,
            pbf,
            db,
            json,
        } => show(
            route_ops::route_transit(&route_ops::TransitArgs {
                db: db.as_deref(),
                gtfs: gtfs.as_deref(),
                from: &from,
                to: &to,
                here: here.as_deref(),
                depart: depart.as_deref(),
                date: date.as_deref(),
                layer_id: layer_id.as_deref(),
                pbf: pbf.as_deref(),
            }),
            json,
            "route.transit",
        ),
        Commands::RouteReach {
            from,
            here,
            minutes,
            mode,
            pbf,
            gtfs,
            depart,
            date,
            layer_id,
            db,
            json,
        } => show(
            reach_ops::route_reach(&reach_ops::ReachArgs {
                db: db.as_deref(),
                from: &from,
                here: here.as_deref(),
                minutes: &minutes,
                mode: &mode,
                pbf: pbf.as_deref(),
                when: reach_ops::When {
                    gtfs: gtfs.as_deref(),
                    depart: depart.as_deref(),
                    date: date.as_deref(),
                },
                layer_id: layer_id.as_deref(),
            }),
            json,
            "route.reach",
        ),
        Commands::TransitDepartures {
            near,
            here,
            gtfs,
            at,
            date,
            radius_m,
            limit,
            no_live,
            json,
        } => show(
            reach_ops::transit_departures(&reach_ops::BoardArgs {
                near: &near,
                here: here.as_deref(),
                when: reach_ops::When {
                    gtfs: gtfs.as_deref(),
                    depart: at.as_deref(),
                    date: date.as_deref(),
                },
                radius_m,
                limit,
                live: !no_live,
            }),
            json,
            "transit.departures",
        ),
        Commands::TransitTimetables { id, json } => show(
            reach_ops::transit_timetables(id.as_deref()),
            json,
            "transit.timetables",
        ),
        Commands::OsmPbfImport {
            path,
            filter,
            south,
            west,
            north,
            east,
            nodes_only,
            max_features,
            layer_id,
            db,
            json,
        } => {
            let out = match pbf_bbox(south, west, north, east) {
                Ok(bbox) => overlay_ops::pbf_import(
                    db.as_deref(),
                    &path,
                    &filter,
                    bbox,
                    !nodes_only,
                    max_features,
                    layer_id.as_deref(),
                ),
                Err(e) => json!({"error": e, "op": "osm.pbf_import"}),
            };
            show(out, json, "osm.pbf_import");
        }
        Commands::ProcessingClip {
            layer_id,
            clip_layer,
            invert,
            output_layer,
            db,
            json,
        } => show(
            overlay_ops::clip(
                db.as_deref(),
                &layer_id,
                &clip_layer,
                invert,
                output_layer.as_deref(),
            ),
            json,
            "processing.clip",
        ),
        Commands::ProcessingDissolve {
            layer_id,
            by_field,
            output_layer,
            db,
            json,
        } => show(
            overlay_ops::dissolve(
                db.as_deref(),
                &layer_id,
                by_field.as_deref(),
                output_layer.as_deref(),
            ),
            json,
            "processing.dissolve",
        ),
        Commands::LayerExport {
            id,
            path,
            crs,
            db,
            json,
        } => show(
            extras::layer_export(db.as_deref(), &id, &path, crs.as_deref()),
            json,
            "layer.export",
        ),
        Commands::CrsTransform {
            from,
            to,
            points,
            json,
        } => {
            let pts: Result<Vec<(f64, f64)>, String> = points
                .split(';')
                .filter(|p| !p.trim().is_empty())
                .map(|p| {
                    let mut it = p.split(',').map(|v| v.trim().parse::<f64>());
                    match (it.next(), it.next(), it.next()) {
                        (Some(Ok(x)), Some(Ok(y)), None) => Ok((x, y)),
                        _ => Err(format!("bad point '{p}' (want x,y)")),
                    }
                })
                .collect();
            let out = match pts {
                Ok(p) => extras::crs_transform(&from, &to, &p),
                Err(e) => json!({"error": format!("invalid input: {e}"), "op": "crs.transform"}),
            };
            show(out, json, "crs.transform");
        }
        Commands::SetupShow { json } => show(extras::setup_show(), json, "setup.show"),
        Commands::SetupCheck { json } => show(extras::setup_check(), json, "setup.check"),
        Commands::SetupSet {
            project_db,
            overpass_url,
            photon_url,
            home,
            home_zoom,
            json,
        } => {
            let change = extras::SetupChange {
                project_db,
                overpass_url,
                photon_url,
                home,
                home_zoom,
            };
            show(extras::setup_set(&change), json, "setup.set");
        }
        Commands::Mcp { connect } => run_mcp_stdio(connect),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initialize_echoes_a_supported_client_version() {
        let p = |v: &str| json!({ "protocolVersion": v });
        assert_eq!(negotiate_protocol(Some(&p("2024-11-05"))), "2024-11-05");
        assert_eq!(negotiate_protocol(Some(&p("1999-01-01"))), PROTOCOL_VERSION);
        assert_eq!(negotiate_protocol(None), PROTOCOL_VERSION);
    }
    #[test]
    fn catalog_lists_eleven_tools() {
        let catalog = tools_list();
        let tools = catalog
            .get("tools")
            .and_then(|t| t.as_array())
            .cloned()
            .unwrap_or_default();
        assert_eq!(tools.len(), 51);
    }

    #[test]
    fn cli_version_flag_displays_package_version() {
        // 50+ clap subcommands allocate a large debug stack frame; run on an 8 MiB thread.
        let handle = std::thread::Builder::new()
            .stack_size(8 * 1024 * 1024)
            .spawn(|| {
                let err = Cli::try_parse_from(["giscraft-mcp", "--version"]).err();
                (
                    err.as_ref().map(clap::Error::kind),
                    err.map(|e| e.to_string()).unwrap_or_default(),
                )
            });
        assert!(handle.is_ok());
        if let Ok(h) = handle {
            if let Ok((kind, text)) = h.join() {
                assert_eq!(kind, Some(clap::error::ErrorKind::DisplayVersion));
                assert!(text.contains(env!("CARGO_PKG_VERSION")));
            }
        }
    }

    #[test]
    fn unknown_tool_becomes_error_content_not_panic() {
        let result = call_tool("nope.missing", &json!({}), None);
        let text = result
            .get("content")
            .and_then(|c| c.as_array())
            .and_then(|a| a.first())
            .and_then(|i| i.get("text"))
            .and_then(|t| t.as_str())
            .unwrap_or("");
        assert!(text.contains("unknown tool"));
    }

    #[test]
    fn layer_add_empty_id_is_typed_error() {
        let result = call_tool("layer.add", &json!({"id": "", "name": "x"}), None);
        assert!(content_text(&result).contains("invalid input"));
    }

    #[test]
    fn map_forge_dry_run_returns_single_envelope() {
        let mut p = std::env::temp_dir();
        p.push(format!("giscraft-test-forge-{}.json", std::process::id()));
        let doc = r#"{"title":"T","slug":"t-spot","bbox":{"south":48.19,"west":16.35,"north":48.23,"east":16.40},"layers":[{"id":"pharm","key":"amenity","value":"pharmacy"}]}"#;
        if std::fs::write(&p, doc).is_err() {
            return;
        }
        let result = call_tool(
            "map.forge",
            &json!({"path": p.to_string_lossy().to_string()}),
            None,
        );
        let _ = std::fs::remove_file(&p);
        let text = content_text(&result);
        assert!(text.contains("t-spot"));
        assert!(text.contains("out geom 100"));
    }

    #[test]
    fn map_forge_ingest_without_live_is_typed_error() {
        let result = call_tool(
            "map.forge",
            &json!({"path": "x.json", "live": false, "ingest": true}),
            None,
        );
        assert!(content_text(&result).contains("ingest requires live"));
    }

    #[test]
    fn wkt_show_persists_point_to_temp_db() {
        let db = temp_db("wkt");
        let result = call_tool(
            "wkt.show",
            &json!({"wkt": "POINT (16.3738 48.2082)", "db": db}),
            None,
        );
        let text = content_text(&result);
        assert!(text.contains("wkt-1"));
        let _ = std::fs::remove_file(temp_db("wkt"));
    }

    #[test]
    fn wkt_show_bad_input_is_typed_error() {
        let result = call_tool("wkt.show", &json!({"wkt": "POINT (16.3)"}), None);
        assert!(content_text(&result).contains("invalid input"));
    }

    #[test]
    fn doppler_locate_persists_candidates_to_temp_db() {
        let mut cap_path = std::env::temp_dir();
        cap_path.push(format!("giscraft-test-cap-{}.json", std::process::id()));
        let mut doc = String::from("{\"tracks\": [[");
        for i in 0..30 {
            if i > 0 {
                doc.push(',');
            }
            doc.push_str(&format!(
                "{{\"t\":{i},\"lng\":{},\"lat\":48.2,\"alt_m\":500.0,\"speed_ms\":60.0,\"heading_deg\":90.0}}",
                16.30 + i as f64 * 0.001
            ));
        }
        doc.push_str("]], \"curves\": [{\"f0\": 120.0, \"samples\": [[5.0,125.0],[10.0,122.0],[15.0,118.0],[20.0,114.0],[25.0,110.0]]}]}");
        let _ = std::fs::write(&cap_path, &doc);
        let db = temp_db("doppler");
        let result = call_tool(
            "doppler.locate",
            &json!({"path": cap_path.to_string_lossy().to_string(), "south": 48.19, "west": 16.31, "north": 48.23, "east": 16.35, "step_deg": 0.01, "top_n": 5, "db": db}),
            None,
        );
        let text = content_text(&result);
        assert!(text.contains("doppler-hits"));
        assert!(text.contains("\"count\":5"));
        let _ = std::fs::remove_file(&cap_path);
        let _ = std::fs::remove_file(temp_db("doppler"));
    }

    #[test]
    fn doppler_locate_missing_file_is_typed_error() {
        let result = call_tool(
            "doppler.locate",
            &json!({"path": "definitely-not-here-doppler-xyz.json", "south": 48.19, "west": 16.31, "north": 48.23, "east": 16.35}),
            None,
        );
        assert!(content_text(&result).contains("read failed"));
    }

    #[test]
    fn processing_geodesic_circle_persists_to_temp_db() {
        let db = temp_db("geodesic");
        let result = call_tool(
            "processing.geodesic",
            &json!({"shape": "circle", "lng": 16.3738, "lat": 48.2082, "radius_m": 1000.0, "db": db}),
            None,
        );
        let text = content_text(&result);
        assert!(text.contains("geodesic-circle"));
        assert!(text.contains("\"count\":1"));
        let _ = std::fs::remove_file(temp_db("geodesic"));
    }

    #[test]
    fn processing_geodesic_bad_shape_is_typed_error() {
        let result = call_tool(
            "processing.geodesic",
            &json!({"shape": "square", "lng": 16.3, "lat": 48.2, "radius_m": 100.0}),
            None,
        );
        assert!(content_text(&result).contains("circle, ellipse or line"));
    }

    #[test]
    fn layer_color_roundtrip_in_temp_db() {
        let db = temp_db("color");
        let _ = call_tool(
            "layer.add",
            &json!({"id": "c1", "name": "C1", "db": db}),
            None,
        );
        let set = call_tool(
            "layer.color",
            &json!({"id": "c1", "color": "#ff0000", "db": db}),
            None,
        );
        assert!(content_text(&set).contains("#ff0000"));
        let listed = call_tool("layer.list", &json!({"db": db}), None);
        assert!(content_text(&listed).contains("#ff0000"));
        let cleared = call_tool(
            "layer.color",
            &json!({"id": "c1", "color": "", "db": db}),
            None,
        );
        assert!(content_text(&cleared).contains("\"updated\":true"));
        let _ = std::fs::remove_file(&db);
    }

    #[test]
    fn layer_color_bad_hex_is_typed_error() {
        let result = call_tool("layer.color", &json!({"id": "c1", "color": "red"}), None);
        assert!(content_text(&result).contains("invalid input"));
    }

    #[test]
    fn processing_grid_persists_cells_to_temp_db() {
        let db = temp_db("grid");
        let result = call_tool(
            "processing.grid",
            &json!({"south": 48.20, "west": 16.36, "north": 48.21, "east": 16.37, "cell_size": 500.0, "db": db}),
            None,
        );
        let text = content_text(&result);
        assert!(text.contains("cell-0-0"));
        let _ = std::fs::remove_file(temp_db("grid"));
    }

    #[test]
    fn processing_grid_missing_bbox_is_typed_error() {
        let result = call_tool("processing.grid", &json!({}), None);
        assert!(content_text(&result).contains("south/west/north/east"));
    }

    #[test]
    fn processing_nearest_joins_layers_in_temp_db() {
        let db = temp_db("nearest");
        let src = json!([{"name": "bike-1", "kind": "point", "lng": 16.37, "lat": 48.20}]);
        let tgt = json!([
            {"name": "near-pharm", "kind": "point", "lng": 16.371, "lat": 48.2005},
            {"name": "far-pharm", "kind": "point", "lng": 16.40, "lat": 48.22},
        ]);
        let _ = ingest_hits(
            Some(db.as_str()),
            "bikes",
            "bikes",
            "test",
            "point",
            &src,
            "test",
        );
        let _ = ingest_hits(
            Some(db.as_str()),
            "pharms",
            "pharms",
            "test",
            "point",
            &tgt,
            "test",
        );
        let result = call_tool(
            "processing.nearest",
            &json!({"source_layer": "bikes", "target_layer": "pharms", "db": db}),
            None,
        );
        let text = content_text(&result);
        assert!(text.contains("bikes-nearest"));
        assert!(text.contains("\"count\":1"));
        let _ = std::fs::remove_file(temp_db("nearest"));
    }

    #[test]
    fn processing_nearest_empty_source_is_typed_error() {
        let result = call_tool(
            "processing.nearest",
            &json!({"source_layer": "", "target_layer": "x"}),
            None,
        );
        assert!(content_text(&result).contains("invalid input"));
    }

    fn content_text(result: &Value) -> String {
        result
            .get("content")
            .and_then(|c| c.as_array())
            .and_then(|a| a.first())
            .and_then(|i| i.get("text"))
            .and_then(|t| t.as_str())
            .unwrap_or("")
            .to_string()
    }

    fn temp_db(tag: &str) -> String {
        let mut p = std::env::temp_dir();
        p.push(format!("giscraft-test-{}-{tag}.db", std::process::id()));
        let s = p.to_string_lossy().to_string();
        let _ = std::fs::remove_file(&p);
        s
    }

    #[test]
    fn task_board_roundtrip_through_mcp() -> Result<(), String> {
        let db = temp_db("board");
        let call = |name: &str, args: Value| -> Result<Value, String> {
            let wrapped = call_tool_inner(name, &args, None);
            let text = wrapped
                .pointer("/content/0/text")
                .and_then(Value::as_str)
                .ok_or_else(|| format!("no text content: {wrapped}"))?;
            serde_json::from_str(text).map_err(|e| e.to_string())
        };
        let added = call(
            "task.add",
            json!({"title": "Digitise tram lines", "db": db}),
        )?;
        let id = added
            .pointer("/added/id")
            .and_then(Value::as_i64)
            .ok_or_else(|| format!("task.add returned no id: {added}"))?;
        let moved = call("task.move", json!({"id": id, "column": "done", "db": db}))?;
        assert_eq!(
            moved.get("moved").and_then(Value::as_i64),
            Some(id),
            "{moved}"
        );
        let listed = call("task.list", json!({"column": "done", "db": db}))?;
        assert_eq!(
            listed.get("count").and_then(Value::as_u64),
            Some(1),
            "{listed}"
        );
        let bad = call(
            "task.move",
            json!({"id": "abc", "column": "done", "db": db}),
        )?;
        assert!(bad.get("error").is_some(), "{bad}");
        let gone = call("task.remove", json!({"id": id, "db": db}))?;
        assert_eq!(
            gone.get("removed").and_then(Value::as_i64),
            Some(id),
            "{gone}"
        );
        let again = call("task.remove", json!({"id": id, "db": db}))?;
        assert!(again.get("error").is_some(), "{again}");
        let _ = std::fs::remove_file(&db);
        Ok(())
    }
    #[test]
    fn layer_persist_roundtrip_in_temp_db() {
        let db = temp_db("persist");
        let added = layer_add(
            Some(db.as_str()),
            "t1",
            "Test One",
            Some("osm".to_string()),
            Some("point".to_string()),
            None,
            Some(true),
        );
        assert!(added
            .get("added")
            .and_then(|v| v.as_bool())
            .unwrap_or(false));
        let listed = layer_list(Some(db.as_str()));
        assert_eq!(listed.get("count").and_then(|v| v.as_u64()), Some(1));
        let removed = layer_remove(Some(db.as_str()), "t1");
        assert_eq!(removed.get("removed").and_then(|v| v.as_bool()), Some(true));
        let _ = std::fs::remove_file(&db);
    }

    #[test]
    fn overpass_dry_run_returns_ql_offline() {
        let result = call_tool(
            "overpass.query",
            &json!({"key": "amenity", "value": "pharmacy"}),
            None,
        );
        let text = content_text(&result);
        assert!(text.contains("amenity"));
        assert!(text.contains("\"live\":false"));
    }

    #[test]
    fn overpass_hostile_key_rejected_without_network() {
        let result = call_tool(
            "overpass.query",
            &json!({"key": "amenity\";", "value": "x"}),
            None,
        );
        let text = content_text(&result);
        assert!(text.contains("invalid input"));
    }

    #[test]
    fn overpass_ingest_requires_live() {
        let result = call_tool(
            "overpass.query",
            &json!({"key": "amenity", "value": "pharmacy", "ingest": true}),
            None,
        );
        assert!(content_text(&result).contains("ingest requires live=true"));
    }

    #[test]
    fn ingest_hits_roundtrip_in_temp_db() {
        let db = temp_db("ingest");
        let hits = json!([
            {"name": "A", "kind": "node", "lng": 16.3, "lat": 48.2},
            {"name": "Broken", "kind": "node", "lng": "east", "lat": 48.2},
        ]);
        let stored = ingest_hits(
            Some(db.as_str()),
            "amenity-pharmacy",
            "amenity=pharmacy",
            "overpass",
            "point",
            &hits,
            "overpass.query",
        );
        assert_eq!(stored.get("ingested").and_then(|v| v.as_u64()), Some(1));
        assert_eq!(stored.get("skipped").and_then(|v| v.as_u64()), Some(1));
        let listed = features_list(Some(db.as_str()), Some("amenity-pharmacy"));
        assert_eq!(listed.get("count").and_then(|v| v.as_u64()), Some(1));
        let _ = std::fs::remove_file(&db);
    }

    #[test]
    fn connected_mode_forwards_to_live_app() {
        use std::io::{BufRead, BufReader, Write};
        let listener = match std::net::TcpListener::bind("127.0.0.1:0") {
            Ok(l) => l,
            Err(_) => return,
        };
        let port = match listener.local_addr() {
            Ok(a) => a.port(),
            Err(_) => return,
        };
        std::thread::spawn(move || {
            let (mut stream, _) = match listener.accept() {
                Ok(v) => v,
                Err(_) => return,
            };
            let mut reader = match stream.try_clone() {
                Ok(s) => BufReader::new(s),
                Err(_) => return,
            };
            let mut line = String::new();
            if reader.read_line(&mut line).is_err() {
                return;
            }
            let req: Value = serde_json::from_str(line.trim()).unwrap_or(Value::Null);
            let id = req.get("id").cloned().unwrap_or(Value::Null);
            let resp = serde_json::json!({"id": id, "ok": true, "result": {"count": 3}});
            if let Ok(text) = serde_json::to_string(&resp) {
                let _ = writeln!(stream, "{text}");
                let _ = stream.flush();
            }
        });
        // With connect=Some the result must come from the stub app even
        // though the local DB path does not exist.
        let result = call_tool(
            "layer.list",
            &serde_json::json!({"db": "no-such-db-xyz.db"}),
            Some(port),
        );
        let text = content_text(&result);
        assert!(text.contains("\"count\":3"), "got: {text}");
    }

    #[test]
    fn connected_mode_unreachable_is_typed_error() {
        let port = match std::net::TcpListener::bind("127.0.0.1:0") {
            Ok(l) => match l.local_addr() {
                Ok(a) => a.port(),
                Err(_) => return,
            },
            Err(_) => return,
        };
        // Listener dropped: nothing listens on this port anymore.
        let result = call_tool("layer.list", &serde_json::json!({}), Some(port));
        let text = content_text(&result);
        assert!(
            text.contains("control unreachable") || text.contains("error"),
            "got: {text}"
        );
    }

    #[test]
    fn layer_import_roundtrip_in_temp_db() {
        let dir = std::env::temp_dir();
        let mut src = dir.clone();
        src.push(format!("qgis-test-import-{}.geojson", std::process::id()));
        let doc = r#"{"type":"FeatureCollection","features":[{"type":"Feature","properties":{"name":"A"},"geometry":{"type":"Point","coordinates":[16.3,48.2]}},{"type":"Feature","properties":{},"geometry":{"type":"LineString","coordinates":[[16.3,48.2],[16.4,48.25]]}}]}"#;
        if std::fs::write(&src, doc).is_err() {
            return;
        }
        let db = temp_db("import");
        let result = call_tool(
            "layer.import",
            &serde_json::json!({"path": src.to_string_lossy(), "db": db}),
            None,
        );
        let text = content_text(&result);
        let _ = std::fs::remove_file(&src);
        assert!(text.contains("\"ingested\":2"), "got: {text}");
        let _ = std::fs::remove_file(temp_db("import"));
    }

    #[test]
    fn layer_import_missing_file_is_typed_error() {
        let result = call_tool(
            "layer.import",
            &serde_json::json!({"path": "definitely-not-here-xyz.geojson"}),
            None,
        );
        assert!(content_text(&result).contains("read failed"));
    }

    #[test]
    fn project_status_reports_real_db_counts() {
        let db = temp_db("pstatus");
        let empty = project_status(Some(db.as_str()));
        assert!(empty.get("error").is_none(), "got: {empty}");
        assert_eq!(empty.get("layers").and_then(|v| v.as_u64()), Some(0));
        let hidden = layer_add(Some(db.as_str()), "b", "B", None, None, None, Some(false));
        assert!(hidden.get("error").is_none(), "got: {hidden}");
        let hits = json!([{"name": "P", "kind": "node", "lng": 16.3, "lat": 48.2}]);
        let stored = ingest_hits(Some(db.as_str()), "a", "A", "test", "point", &hits, "test");
        assert_eq!(stored.get("ingested").and_then(|v| v.as_u64()), Some(1));
        let s = project_status(Some(db.as_str()));
        assert_eq!(
            s.get("layers").and_then(|v| v.as_u64()),
            Some(2),
            "got: {s}"
        );
        assert_eq!(s.get("visible_layers").and_then(|v| v.as_u64()), Some(1));
        assert_eq!(s.get("features").and_then(|v| v.as_u64()), Some(1));
        assert!(!s.to_string().contains("wien-demo"));
        let _ = std::fs::remove_file(&db);
    }

    #[test]
    fn project_status_over_mcp_is_real_and_not_flagged() {
        let db = temp_db("pstatus-mcp");
        let result = call_tool("project.status", &json!({"db": db}), None);
        let text = content_text(&result);
        assert!(text.contains("\"layers\":0"), "got: {text}");
        assert!(!text.contains("wien-demo") && !text.contains("scaffold"));
        assert!(result.get("isError").is_none());
        let _ = std::fs::remove_file(&db);
    }

    #[test]
    fn failures_are_flagged_is_error_and_successes_are_not() {
        let unknown = call_tool("no.such.tool", &json!({}), None);
        assert_eq!(unknown.get("isError"), Some(&Value::Bool(true)));
        let bad = call_tool("layer.add", &json!({"id": "", "name": ""}), None);
        assert_eq!(bad.get("isError"), Some(&Value::Bool(true)), "got: {bad}");
        let missing = call_tool(
            "layer.import",
            &json!({"path": "definitely-not-here-xyz.geojson"}),
            None,
        );
        assert_eq!(missing.get("isError"), Some(&Value::Bool(true)));
        let db = temp_db("iserr");
        let ok = call_tool("layer.list", &json!({"db": db}), None);
        assert!(ok.get("isError").is_none(), "got: {ok}");
        let _ = std::fs::remove_file(&db);
    }

    #[test]
    fn reports_error_sees_nested_failures_but_not_data() {
        assert!(reports_error(&json!({"error": "x"})));
        assert!(reports_error(
            &json!({"layer": "a", "ingest": {"error": "disk full"}})
        ));
        assert!(!reports_error(&json!({"error": null, "count": 1})));
        assert!(!reports_error(
            &json!({"layers": [{"error": "a layer called error"}]})
        ));
        assert!(!reports_error(&json!([1, 2])));
    }

    #[test]
    fn ingest_refuses_non_array_hits_instead_of_creating_an_empty_layer() {
        let db = temp_db("nonarray");
        let out = ingest_hits(
            Some(db.as_str()),
            "x",
            "X",
            "test",
            "point",
            &Value::Null,
            "test",
        );
        assert!(out.get("error").is_some(), "got: {out}");
        let listed = layer_list(Some(db.as_str()));
        assert_eq!(
            listed.get("count").and_then(|v| v.as_u64()),
            Some(0),
            "got: {listed}"
        );
        let _ = std::fs::remove_file(&db);
    }

    #[test]
    fn layer_import_returns_a_summary_not_the_rows() {
        let mut src = std::env::temp_dir();
        src.push(format!(
            "giscraft-test-summary-{}.geojson",
            std::process::id()
        ));
        let doc = r#"{"type":"FeatureCollection","features":[{"type":"Feature","properties":{"name":"A"},"geometry":{"type":"Point","coordinates":[16.3,48.2]}},{"type":"Feature","properties":{},"geometry":{"type":"LineString","coordinates":[[16.3,48.2],[16.4,48.25]]}}]}"#;
        if std::fs::write(&src, doc).is_err() {
            return;
        }
        let db = temp_db("summary");
        let result = call_tool(
            "layer.import",
            &json!({"path": src.to_string_lossy(), "db": db}),
            None,
        );
        let text = content_text(&result);
        let _ = std::fs::remove_file(&src);
        assert!(!text.contains("\"hits\""), "rows were echoed: {text}");
        assert!(!text.contains("coordinates"), "geometry was echoed: {text}");
        assert!(text.contains("\"parsed\":2"), "got: {text}");
        assert!(text.contains("\"ingested\":2"), "got: {text}");
        assert!(text.contains("\"skipped\":0"), "got: {text}");
        assert!(result.get("isError").is_none());
        let _ = std::fs::remove_file(&db);
    }
    #[test]
    fn geocode_out_of_range_limit_rejected() {
        let result = call_tool(
            "geocode.search",
            &json!({"query": "Wien", "limit": 99}),
            None,
        );
        let text = result
            .get("content")
            .and_then(|c| c.as_array())
            .and_then(|a| a.first())
            .and_then(|i| i.get("text"))
            .and_then(|t| t.as_str())
            .unwrap_or("");
        assert!(text.contains("limit must be 1..50"));
    }

    #[test]
    fn processing_buffer_roundtrip_in_temp_db() {
        let db = temp_db("buffer");
        let hits = json!([
            {"name": "Point1", "kind": "node", "lng": 16.37, "lat": 48.21},
        ]);
        let _ = ingest_hits(
            Some(db.as_str()),
            "source-layer",
            "Source Layer",
            "test",
            "point",
            &hits,
            "test",
        );
        let result = call_tool(
            "processing.buffer",
            &json!({
                "layer_id": "source-layer",
                "distance": 150.0,
                "segments": 16,
                "output_layer": "buffered-out",
                "db": db.as_str(),
            }),
            None,
        );
        let text = content_text(&result);
        assert!(text.contains("\"buffered\":1"), "got: {text}");
        assert!(
            text.contains("\"output_layer\":\"buffered-out\""),
            "got: {text}"
        );

        let listed = features_list(Some(db.as_str()), Some("buffered-out"));
        assert_eq!(listed.get("count").and_then(|v| v.as_u64()), Some(1));
        let _ = std::fs::remove_file(&db);
    }
}
