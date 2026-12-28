//! L3 native egui shell (layers left, tools right, project DB backed).
//! Track A: menu + Browser/Layers docks + canvas + status bar.
//! No HTTP, no MCP subprocess: owns the SQLite project file directly.
//! The DB file IS the project.
#![forbid(unsafe_code)]
// No console window beside the app when it is started from the Start menu.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![deny(clippy::unwrap_used)]
#![deny(clippy::expect_used)]
#![deny(clippy::panic)]
#![deny(clippy::unimplemented)]
#![deny(clippy::todo)]

/// Interface text in the active locale (English is the key; see
/// `giscraft_core::i18n`).
pub(crate) fn tr(english: &str) -> String {
    giscraft_core::i18n::tr(english)
}

/// Translate a template, then fill its `{name}` placeholders.
pub(crate) fn trf(english: &str, args: &[(&str, &str)]) -> String {
    giscraft_core::i18n::trf(english, args)
}

/// Marks English text that is translated later, where it is shown (tables of
/// labels); returns it unchanged so the catalog check can find it.
pub(crate) const fn n_(english: &'static str) -> &'static str {
    english
}

mod alsergrund_3d;
mod attribute_table;
mod board_ui;
mod canvas_tiles;
mod chat_dock;
mod classify_ui;
mod control_bridge;
mod departures_ui;
mod dialogs;
mod feeds_ui;
mod find_ui;
mod help_text;
mod help_view;
mod locate;
mod look;
mod menu_bar;
mod onboard;
mod ops_layers;
mod ops_processing;
mod preview;
mod project_files;
mod reach_ui;
mod region_ui;
mod settings_view;
mod start_ui;
mod tile_worker;
mod toast_kind;
mod ui_panels;
mod undo;

use craft_biz_ui::skins::{self, SkinId, SkinState};
use eframe::egui;
use giscraft_core::control;
use giscraft_core::geo;
use giscraft_core::import;
use giscraft_core::tiles;
use giscraft_core::triangulate;
use giscraft_core::wkt;
use giscraft_store as store;
use std::collections::HashMap;

use dialogs::Dialog;
use giscraft_core::geometry::Part;
use preview::{fit_view, render_preview};
use toast_kind::{toast_kind, ToastKind};

/// One finished background download, ready to ingest on the UI thread.
struct IngestBatch {
    layer_id: String,
    layer_name: String,
    /// What made it, as in `StoredLayer::source`.
    source: String,
    features: Vec<store::StoredFeature>,
}

/// Resolve the active tile template: first visible raster layer whose
/// source is a *usable* `xyz:<template>` wins; anything else (legacy stubs
/// like `xyz:osm`, user typos) is skipped so it can never shadow the
/// default basemap with a broken URL.
fn resolve_tile_template(layers: &[LayerRow]) -> String {
    for l in layers {
        if l.visible && l.geom_type == "raster" {
            if let Some(t) = l.source.strip_prefix("xyz:") {
                if tiles::is_usable_template(t) {
                    return t.to_string();
                }
            }
        }
    }
    tiles::tile_url_template()
}

const GEOM_KINDS: [&str; 3] = ["point", "line", "polygon"];

const XYZ_PRESETS: [(&str, &str); 4] = [
    (
        "xyz-osm",
        "https://tile.openstreetmap.org/{z}/{x}/{y}.png",
    ),
    (
        "xyz-hot",
        "https://tile.openstreetmap.fr/hot/{z}/{x}/{y}.png",
    ),
    (
        "xyz-carto-dark",
        "https://basemaps.cartocdn.com/dark_all/{z}/{x}/{y}.png",
    ),
    (
        "xyz-esri-imagery",
        "https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}",
    ),
];

struct LayerRow {
    id: String,
    name: String,
    source: String,
    geom_type: String,
    visible: bool,
    color: String,
    symbology: store::Symbology,
    /// Classification JSON (empty: single symbol).
    classify: String,
    features: u64,
}

struct GisCraftApp {
    db_path: String,
    locale: giscraft_core::i18n::AppLocale,
    /// The tile textures in memory are the night (darkened) version.
    tiles_dark: bool,
    /// The start page covers the map (F2).
    show_start: bool,
    /// Place search typed on the start page.
    start_query: String,
    /// Interactive 3D Vienna Alsergrund hero camera on the start page.
    alsergrund: alsergrund_3d::AlsergrundView,
    /// No finished first-run setup yet: the start page offers it.
    first_run: bool,
    /// CJK faces were moved onto the Latin line (`look::level_cjk_fonts`).
    fonts_levelled: bool,
    layers: Vec<LayerRow>,
    features: Vec<store::StoredFeature>,
    selected: Option<String>,
    status: String,
    log: Vec<String>,
    zoom: f32,
    center_lng: f64,
    center_lat: f64,
    fit_requested: bool,
    fit_only: Option<String>,
    confirm_new: bool,
    show_about: bool,
    help: help_view::HelpState,
    show_settings: bool,
    dialog: Dialog,
    toolbox_query: String,
    pending: Option<std::sync::mpsc::Receiver<Result<IngestBatch, String>>>,
    /// Go-to-place geocode in flight: (lat, lng, display name) or an error text.
    jump_rx: Option<std::sync::mpsc::Receiver<JumpResult>>,
    tile_template: String,
    textures: HashMap<String, egui::TextureHandle>,
    /// None in headless unit fixtures. The desktop app always spawns one.
    tile_worker: Option<tile_worker::TileWorker>,
    /// Index into `features` for the attribute-table highlight.
    selected_feature: Option<usize>,
    show_attributes: bool,
    show_left_panel: bool,
    show_right_panel: bool,
    control_rx: Option<std::sync::mpsc::Receiver<control::ControlRequest>>,
    last_rect: Option<egui::Rect>,
    chat_dock: chat_dock::ChatDockState,
    settings: settings_view::SettingsState,
    show_llm_settings: bool,
    /// Skin engine shared with devcraft (craft-biz-ui); saved in %LOCALAPPDATA%\giscraft.
    skin: SkinState,
    /// Project board (kanban) over the tasks table of the project DB.
    board: board_ui::ProjectBoardUi,
    onboard: onboard::Onboarding,
    setup: giscraft_core::setup::GisSetup,
    /// Endpoint variables the user set at launch; the saved setup never overrides them.
    user_env: Vec<String>,
    /// Find places panel (plain-language categories in the visible map area).
    find: find_ui::FindState,
    /// Open Recent, newest first (`recent.json`).
    recent: Vec<String>,
    /// Project of an older version found at start, offered on the start page.
    earlier_project: Option<String>,
    /// File > Export Map as PNG result from the render worker.
    export_rx: Option<std::sync::mpsc::Receiver<String>>,
    /// Failures and a few milestones as toasts; the log keeps everything.
    toasts: craft_biz_ui::shell::Toasts,
    /// Undo/redo of layer edits.
    history: undo::History,
    /// Set while undo/redo or a project switch refreshes, so re-appearing layers
    /// are not recorded as new edits.
    history_quiet: bool,
    /// Layer ids at the last refresh; None until the first one (no steps for
    /// what a project already holds when it opens).
    known_layer_ids: Option<std::collections::HashSet<String>>,
    /// Classified colour per feature (aligned with `features`); None: layer colour.
    class_colors: Vec<Option<(u8, u8, u8)>>,
    /// Legend and notes of each classified layer.
    class_results: HashMap<String, giscraft_core::classify::Classified>,
    /// Bounding boxes of `features` for picking and drawing what is in view.
    feature_index: giscraft_core::spatial::BboxIndex,
    /// My position (device, typed or map centre).
    here: Option<giscraft_core::position::Fix>,
    here_rx: Option<std::sync::mpsc::Receiver<Result<giscraft_core::position::Fix, String>>>,
    /// Prepared walking graph, kept between routes.
    walk_graph: locate::GraphSlot,
    /// Extract last used for directions.
    routing_pbf: String,
    /// Follow me: refresh the position every few seconds and keep it in view.
    follow: bool,
    last_locate: Option<std::time::Instant>,
    /// The last follow-me fix failed (log the first failure only).
    locate_failing: bool,
    /// GTFS feed last used for public transport.
    transit_gtfs: String,
    /// Prepared timetable, kept between trips.
    transit_net: locate::TransitSlot,
    /// Departures nearby (Ctrl+Shift+D).
    departures: departures_ui::Board,
    /// Timetable downloads.
    fetch: feeds_ui::Fetch,
    region_fetch: region_ui::RegionFetch,
}

/// Screen projection, shared with the web preview via `tiles`.
/// Thin egui wrappers: the math lives in core so both renderers agree.
fn project(
    lng: f64,
    lat: f64,
    center_lng: f64,
    center_lat: f64,
    zoom: f32,
    rect: &egui::Rect,
) -> egui::Pos2 {
    let c = rect.center();
    let (x, y) = tiles::project(lng, lat, center_lng, center_lat, zoom, c.x, c.y);
    egui::Pos2::new(x, y)
}

fn unproject(
    pos: egui::Pos2,
    center_lng: f64,
    center_lat: f64,
    zoom: f32,
    rect: &egui::Rect,
) -> (f64, f64) {
    let c = rect.center();
    tiles::unproject(pos.x, pos.y, center_lng, center_lat, zoom, c.x, c.y)
}

/// Go-to-place lookup outcome: (lat, lng, display name) or an error text.
type JumpResult = Result<(f64, f64, String), String>;

impl GisCraftApp {
    fn open_with_seed(
        control_rx: Option<std::sync::mpsc::Receiver<control::ControlRequest>>,
    ) -> Self {
        let db_path = store::default_db_path().to_string_lossy().to_string();
        let recent = project_files::load_recent(&project_files::recent_file());
        let mut app = Self {
            db_path: db_path.clone(),
            locale: giscraft_core::i18n::AppLocale::default(),
            tiles_dark: false,
            show_start: false,
            start_query: String::new(),
            alsergrund: alsergrund_3d::AlsergrundView::default(),
            first_run: false,
            fonts_levelled: false,
            layers: Vec::new(),
            features: Vec::new(),
            selected: None,
            status: "render on".to_string(),
            log: Vec::new(),
            zoom: 15.0,
            center_lng: 16.3738,
            center_lat: 48.2082,
            fit_requested: true,
            fit_only: None,
            confirm_new: false,
            show_about: false,
            help: help_view::HelpState::default(),
            show_settings: false,
            dialog: Dialog::None,
            toolbox_query: String::new(),
            pending: None,
            jump_rx: None,
            tile_template: tiles::tile_url_template(),
            textures: HashMap::new(),
            tile_worker: Some(tile_worker::TileWorker::spawn()),
            selected_feature: None,
            show_attributes: false,
            show_left_panel: true,
            show_right_panel: true,
            control_rx,
            last_rect: None,
            chat_dock: chat_dock::ChatDockState::default(),
            settings: settings_view::SettingsState::default(),
            show_llm_settings: false,
            skin: SkinState::load("giscraft"),
            board: board_ui::ProjectBoardUi::new(Some(db_path.clone())),
            onboard: onboard::Onboarding::closed(),
            setup: giscraft_core::setup::GisSetup::default(),
            user_env: Vec::new(),
            find: find_ui::FindState::default(),
            recent,
            earlier_project: None,
            export_rx: None,
            toasts: craft_biz_ui::shell::Toasts::default(),
            history: undo::History::default(),
            history_quiet: false,
            known_layer_ids: None,
            class_colors: Vec::new(),
            class_results: HashMap::new(),
            feature_index: giscraft_core::spatial::BboxIndex::default(),
            here: None,
            here_rx: None,
            walk_graph: locate::GraphSlot::default(),
            routing_pbf: std::env::var("GISCRAFT_ROUTING_PBF").unwrap_or_default(),
            follow: false,
            last_locate: None,
            locate_failing: false,
            transit_gtfs: std::env::var("GISCRAFT_TRANSIT_GTFS").unwrap_or_default(),
            transit_net: locate::TransitSlot::default(),
            departures: departures_ui::Board::default(),
            fetch: feeds_ui::Fetch::default(),
            region_fetch: region_ui::RegionFetch::default(),
        };
        // Seed an empty project with a default basemap.
        match app.open_db() {
            Ok(conn) => {
                let empty = match store::list_layers(&conn) {
                    Ok(layers) => layers.is_empty(),
                    Err(_) => false,
                };
                if empty {
                    let seed = store::StoredLayer::new(
                        "osm-basemap".to_string(),
                        "osm-basemap".to_string(),
                        Some(format!("xyz:{}", tiles::tile_url_template())),
                        Some("raster".to_string()),
                        Some("EPSG:3857".to_string()),
                    );
                    match store::add_layer(&conn, &seed) {
                        Ok(()) => app.push_log("seeded osm-basemap".to_string()),
                        Err(e) => app.push_log(format!("seed failed: {e}")),
                    }
                }
            }
            Err(e) => app.push_log(format!("db open failed: {e}")),
        }
        app.refresh();
        app
    }

    /// The open project database (db_path), schema ensured. Every app operation
    /// goes through here so File > Open switches the whole app at once.
    pub(crate) fn open_db(&self) -> Result<store::Connection, store::StoreError> {
        store::open_at(Some(&self.db_path))
    }

    fn refresh(&mut self) {
        let pinned = self.selected_feature.and_then(|idx| {
            self.features.get(idx).map(|f| {
                (
                    f.layer_id.clone(),
                    f.name.clone(),
                    f.lng.to_bits(),
                    f.lat.to_bits(),
                )
            })
        });
        match self.open_db() {
            Ok(conn) => {
                match store::list_layers(&conn) {
                    Ok(layers) => {
                        let counts = store::feature_counts(&conn).unwrap_or_default();
                        self.layers = layers
                            .into_iter()
                            .map(|l| {
                                let n = counts
                                    .iter()
                                    .find(|(id, _)| *id == l.id)
                                    .map(|(_, n)| *n)
                                    .unwrap_or(0);
                                LayerRow {
                                    id: l.id,
                                    name: l.name,
                                    source: l.source,
                                    geom_type: l.geom_type,
                                    visible: l.visible,
                                    color: l.color,
                                    symbology: l.symbology,
                                    classify: l.classify,
                                    features: n,
                                }
                            })
                            .collect();
                    }
                    Err(e) => self.push_log(format!("list failed: {e}")),
                }
                match store::list_features_all(&conn, None) {
                    Ok(feats) => self.features = feats,
                    Err(e) => self.push_log(format!("features failed: {e}")),
                }
            }
            Err(e) => self.push_log(format!("db open failed: {e}")),
        }
        self.selected_feature = pinned.and_then(|(layer, name, lng_bits, lat_bits)| {
            self.features.iter().position(|f| {
                f.layer_id == layer
                    && f.name == name
                    && f.lng.to_bits() == lng_bits
                    && f.lat.to_bits() == lat_bits
            })
        });
        self.note_new_layers();
        self.recompute_classes();
        self.rebuild_index();
    }

    /// Rebuild the bbox index after `features` changed.
    pub(crate) fn rebuild_index(&mut self) {
        self.feature_index = giscraft_core::spatial::BboxIndex::build(
            self.features.iter().enumerate().map(|(i, f)| {
                (
                    i,
                    giscraft_core::spatial::feature_bbox(f.lng, f.lat, f.geom_json.as_deref()),
                )
            }),
        );
    }

    /// Feature indices whose bbox meets the box, ascending. Falls back to all
    /// features when the index is out of step, so nothing silently vanishes.
    pub(crate) fn features_in(
        &self,
        min_lng: f64,
        min_lat: f64,
        max_lng: f64,
        max_lat: f64,
    ) -> Vec<usize> {
        if self.feature_index.len() != self.features.len() {
            return (0..self.features.len()).collect();
        }
        self.feature_index.query(min_lng, min_lat, max_lng, max_lat)
    }

    /// Recolour classified layers (after a refresh or a style change).
    pub(crate) fn recompute_classes(&mut self) {
        let feats: Vec<(&str, Option<&str>)> = self
            .features
            .iter()
            .map(|f| (f.layer_id.as_str(), f.props.as_deref()))
            .collect();
        let layers: Vec<(&str, &str, (u8, u8, u8))> = self
            .layers
            .iter()
            .map(|l| {
                let c = layer_draw_color(&self.layers, &l.id);
                (l.id.as_str(), l.classify.as_str(), (c.r(), c.g(), c.b()))
            })
            .collect();
        let (colors, results) = giscraft_core::classify::feature_colors(&feats, &layers);
        self.class_colors = colors;
        self.class_results = results;
    }

    /// Point size, line width and opacity of a layer (defaults for unknown ids).
    fn layer_symbology(&self, layer_id: &str) -> store::Symbology {
        self.layers
            .iter()
            .find(|l| l.id == layer_id)
            .map(|l| l.symbology)
            .unwrap_or_default()
    }

    fn is_visible(&self, layer_id: &str) -> bool {
        self.layers
            .iter()
            .find(|l| l.id == layer_id)
            .map(|l| l.visible)
            .unwrap_or(false)
    }

    /// Canvas color: stored #rrggbb wins, else the deterministic palette.
    fn layer_draw_color(&self, layer_id: &str) -> egui::Color32 {
        layer_draw_color(&self.layers, layer_id)
    }
}

/// Filesystem/URL-safe layer id from a human name.
fn slug(name: &str) -> String {
    let mut out: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    while out.contains("--") {
        out = out.replace("--", "-");
    }
    let out = out.trim_matches('-').to_string();
    if out.is_empty() {
        "layer".to_string()
    } else {
        out
    }
}

/// Deterministic per-layer color from a fixed high-contrast palette.
/// Same layer id always maps to the same color (canvas + preview agree).
fn layer_color(id: &str) -> egui::Color32 {
    let (r, g, b) = tiles::layer_color(id);
    egui::Color32::from_rgb(r, g, b)
}

/// Stored #rrggbb wins; empty falls back to the palette. Shared by the
/// canvas (via the method above) and the headless BMP renderer.
fn layer_draw_color(layers: &[LayerRow], id: &str) -> egui::Color32 {
    if let Some(l) = layers.iter().find(|l| l.id == id) {
        if let Ok(Some((r, g, b))) = tiles::parse_layer_color(&l.color) {
            return egui::Color32::from_rgb(r, g, b);
        }
    }
    layer_color(id)
}

/// True when (lng, lat) is within `tol` degrees of a polyline
/// (or closed ring when `closed`). Segment math lives in core.
fn near_polyline(lng: f64, lat: f64, pts: &[(f64, f64)], closed: bool, tol: f64) -> bool {
    if pts.len() < 2 {
        return false;
    }
    let n = pts.len();
    let end = if closed { n } else { n - 1 };
    for i in 0..end {
        let a = match pts.get(i) {
            Some(&p) => p,
            None => continue,
        };
        let b = match pts.get((i + 1) % n) {
            Some(&p) => p,
            None => continue,
        };
        if tiles::dist_to_segment_deg(lng, lat, a.0, a.1, b.0, b.1) <= tol {
            return true;
        }
    }
    false
}

/// The parts of a feature to draw or hit; a dot at its centre when it has no
/// readable geometry.
fn geom_parts(feat: &store::StoredFeature) -> Vec<Part> {
    giscraft_core::geometry::feature_parts(feat.geom_json.as_deref(), feat.lng, feat.lat)
}

/// Hit-test result: what the cursor points at (module scope by necessity:
/// structs and impl blocks cannot nest inside another impl).
struct HitInfo {
    layer_id: String,
    name: String,
    kind: String,
    lng: f64,
    lat: f64,
}

/// Frame visible features with padding. No-op when nothing is visible.
impl GisCraftApp {
    /// Identify the topmost visible feature under a screen point.
    /// Points: within 12px (cos-corrected). Lines: within 12px of any
    /// segment. Polygons: inside, or within 12px of an edge.
    /// (The zoom-to-cursor helper `zoom_to` follows in this same impl.)
    fn pick_at(&self, pos: egui::Pos2, rect: &egui::Rect) -> Option<(usize, HitInfo)> {
        if !rect.contains(pos) {
            return None;
        }
        let (glng, glat) = unproject(pos, self.center_lng, self.center_lat, self.zoom, rect);
        if !glng.is_finite() || !glat.is_finite() {
            return None;
        }
        let cos_lat = self.center_lat.to_radians().cos().max(0.1);
        let tol = 12.0 * tiles::meters_per_pixel(self.center_lat, self.zoom) / 111320.0 / cos_lat;
        if tol <= 0.0 || !tol.is_finite() {
            return None;
        }
        let hit = |f: &store::StoredFeature| HitInfo {
            layer_id: f.layer_id.clone(),
            name: f.name.clone(),
            kind: f.kind.clone(),
            lng: f.lng,
            lat: f.lat,
        };
        // Candidates from the R-tree (topmost first), exact tests below.
        let candidates = self.features_in(glng - tol, glat - tol, glng + tol, glat + tol);
        for index in candidates.into_iter().rev() {
            let Some(f) = self.features.get(index) else {
                continue;
            };
            if !self.is_visible(f.layer_id.as_str()) {
                continue;
            }
            let on_part = |part: &Part| match part {
                Part::Poly(rings) => {
                    let within = |r: &Vec<(f64, f64)>| tiles::point_in_ring(glng, glat, r);
                    let mut holes = rings.iter();
                    (holes.next().is_some_and(within) && !holes.any(within))
                        || rings
                            .iter()
                            .any(|r| near_polyline(glng, glat, r, true, tol))
                }
                Part::Line(line) => near_polyline(glng, glat, line, false, tol),
                Part::Point(lng, lat) => {
                    let dx = (lng - glng) * cos_lat;
                    let dy = lat - glat;
                    dx * dx + dy * dy <= tol * tol
                }
            };
            if geom_parts(f).iter().any(on_part) {
                return Some((index, hit(f)));
            }
        }
        None
    }

    fn zoom_to(&mut self, anchor: egui::Pos2, target: f32, rect: &egui::Rect) {
        let (glng, glat) = unproject(anchor, self.center_lng, self.center_lat, self.zoom, rect);
        self.zoom = target.clamp(2.0, 19.0);
        let c = rect.center();
        let (nclng, nclat) = tiles::recenter(glng, glat, anchor.x, anchor.y, c.x, c.y, self.zoom);
        self.center_lng = nclng;
        self.center_lat = nclat;
        self.status = "zoom".to_string();
    }

    /// Frame visible features (or just `fit_only` for Zoom to layer).
    fn fit_to_data(&mut self, rect: &egui::Rect) {
        let only = self.fit_only.clone();
        if let Some((clng, clat, zoom)) = fit_view(
            &self.features,
            &self.layers,
            rect.width(),
            rect.height(),
            only.as_deref(),
        ) {
            self.center_lng = clng;
            self.center_lat = clat;
            self.zoom = zoom;
            self.status = "fit".to_string();
        }
        self.fit_only = None;
    }

    /// File > Clear Project: wipe all layers/features, reseed the basemap.
    /// The menu arms this (double-click); the function itself just runs.
    fn new_project(&mut self) {
        let outcome = match self.open_db() {
            Ok(conn) => match store::clear_all(&conn) {
                Ok(n) => {
                    let seed = store::StoredLayer::new(
                        "osm-basemap".to_string(),
                        "osm-basemap".to_string(),
                        Some(format!("xyz:{}", tiles::tile_url_template())),
                        Some("raster".to_string()),
                        Some("EPSG:3857".to_string()),
                    );
                    match store::add_layer(&conn, &seed) {
                        Ok(()) => format!("new project ({n} layers cleared)"),
                        Err(e) => format!("seed failed: {e}"),
                    }
                }
                Err(e) => format!("new failed: {e}"),
            },
            Err(e) => format!("db open failed: {e}"),
        };
        self.selected = None;
        self.selected_feature = None;
        self.confirm_new = false;
        self.reset_history();
        self.refresh();
        self.push_log(outcome);
    }

    /// Layer > Zoom to layer: fit the selected layer's features.
    fn zoom_to_selected(&mut self) {
        if let Some(id) = self.selected.clone() {
            self.fit_only = Some(id);
            self.fit_requested = true;
            self.push_log("zoom to layer".to_string());
        } else {
            self.push_log("nothing selected".to_string());
        }
    }

    /// Project board window and first-run wizard, plus what they ask of the main window.
    fn show_board_and_setup(&mut self, ctx: &egui::Context) {
        let layers: Vec<(String, String)> = self
            .layers
            .iter()
            .map(|l| (l.id.clone(), l.name.clone()))
            .collect();
        for out in self.board.show(ctx, &layers) {
            match out {
                board_ui::BoardOut::Status(m) => {
                    self.status = "board".to_string();
                    self.push_log(m);
                }
                board_ui::BoardOut::FocusLayer(id) => {
                    self.selected = Some(id.clone());
                    self.fit_only = Some(id.clone());
                    self.fit_requested = true;
                    self.push_log(format!("board: show layer {id}"));
                }
            }
        }
        let busy_elsewhere = self.pending.is_some() && !self.find.busy();
        let action = self
            .find
            .show(ctx, self.zoom, &self.features, busy_elsewhere);
        match action {
            Some(find_ui::FindAction::Search(c)) => self.search_places(&c),
            Some(find_ui::FindAction::FlyTo(lng, lat, name)) => {
                self.jump_view(lat, lng, 17.0, &name);
            }
            None => {}
        }
        if self.find.busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        match self.onboard.show(ctx, &mut self.skin) {
            onboard::Outcome::Finished(setup) => self.apply_setup(*setup),
            onboard::Outcome::Skipped => self.push_log(
                "setup skipped for this session; Help > First-run Setup opens it again".to_string(),
            ),
            onboard::Outcome::None => {}
        }
    }

    /// Find places: one category in the visible map area, into a layer named in plain
    /// words. A repeat search replaces that layer instead of piling up copies.
    fn search_places(&mut self, c: &giscraft_core::places::PlaceCategory) {
        if self.zoom < giscraft_core::places::MIN_SEARCH_ZOOM {
            self.push_log("find places: zoom in to a town or district first".to_string());
            return;
        }
        let Some(bbox) = self.view_bbox() else {
            self.push_log("find places: the map has not been drawn yet".to_string());
            return;
        };
        self.find.started(c, (self.center_lng, self.center_lat));
        self.start_tag_download(
            c.key.to_string(),
            c.value.to_string(),
            Some(bbox),
            giscraft_core::places::layer_id(c),
            c.label.to_string(),
        );
    }

    /// Use a just-saved setup. Photon and Overpass are read per request, so they switch
    /// now unless the user set that variable at launch; the project file switches at the
    /// next launch (the open project is never swapped under the user).
    fn apply_setup(&mut self, setup: giscraft_core::setup::GisSetup) {
        for (var, value) in [
            ("GISCRAFT_OVERPASS_URL", &setup.overpass_url),
            ("GISCRAFT_PHOTON_URL", &setup.photon_url),
        ] {
            if self.user_env.iter().any(|v| v == var) {
                self.push_log(format!("setup: {var} was set at launch and stays as it is"));
                continue;
            }
            match value {
                Some(v) => std::env::set_var(var, v),
                None => std::env::remove_var(var),
            }
        }
        if setup.project_db != self.setup.project_db {
            self.push_log("setup: the new project file is used from the next launch".to_string());
        }
        if let Some(h) = &setup.home {
            let (lat, lng, zoom, name) = (h.lat, h.lng, h.zoom, h.name.clone());
            self.jump_view(lat, lng, zoom, &format!("home {name}"));
        }
        self.push_log(format!(
            "setup saved to {}",
            giscraft_core::setup::setup_path().display()
        ));
        self.first_run = false;
        // The language picked on the menu bar while the tour was open wins.
        let mut setup = setup;
        let code = self.locale.code().to_string();
        if setup.locale.as_deref() != Some(code.as_str()) {
            setup.locale = Some(code);
            if let Err(e) = setup.save(&giscraft_core::setup::setup_path()) {
                self.push_log(format!("language not saved: {e}"));
            }
        }
        self.setup = setup;
    }

    /// Go to place: "lat, lng", a known city (offline), or any place name (live geocoder).
    /// Every outcome is logged; a failure never moves the map.
    fn go_to(&mut self, text: &str) {
        let text = text.trim();
        if text.is_empty() {
            self.push_log("go to: enter a place name or lat, lng".to_string());
            return;
        }
        if let Ok(p) = geo::parse_latlng(text) {
            self.jump_view(p.lat, p.lng, 15.0, &format!("{}, {}", p.lat, p.lng));
            return;
        }
        if let Some((name, lat, lng)) = giscraft_core::geocode::city_lookup(text) {
            self.jump_view(lat, lng, 11.0, name);
            return;
        }
        let query = text.to_string();
        let (tx, rx) = std::sync::mpsc::channel();
        self.jump_rx = Some(rx);
        self.push_log(format!("go to '{query}': looking up ..."));
        std::thread::spawn(move || {
            let out: JumpResult = (|| {
                let rt = tokio::runtime::Runtime::new().map_err(|e| format!("runtime: {e}"))?;
                let hits = rt
                    .block_on(giscraft_core::geocode::photon_search(&query, 1))
                    .map_err(|e| e.to_string())?;
                hits.into_iter()
                    .next()
                    .map(|h| (h.lat, h.lng, h.name))
                    .ok_or_else(|| format!("no place found for '{query}'"))
            })();
            let _ = tx.send(out);
        });
    }

    fn jump_view(&mut self, lat: f64, lng: f64, zoom: f32, label: &str) {
        self.center_lat = lat;
        self.center_lng = lng;
        self.zoom = zoom;
        self.status = "zoom".to_string();
        self.push_log(format!("go to {label} ({lat:.4}, {lng:.4})"));
    }

    /// Land a finished go-to lookup (or report why it failed).
    fn poll_jump(&mut self) {
        let done = self.jump_rx.as_ref().and_then(|rx| rx.try_recv().ok());
        if let Some(result) = done {
            self.jump_rx = None;
            match result {
                Ok((lat, lng, name)) => self.jump_view(lat, lng, 12.0, &name),
                Err(e) => {
                    self.status = "go to failed".to_string();
                    self.push_log(format!("go to failed: {e}"));
                }
            }
        }
    }

    fn push_log(&mut self, line: String) {
        match toast_kind(&line) {
            ToastKind::Error => self.toasts.err(line.clone()),
            ToastKind::Done => self.toasts.ok(line.clone()),
            ToastKind::None => {}
        }
        self.log.push(line);
        while self.log.len() > 50 {
            self.log.remove(0);
        }
    }
}

impl Default for GisCraftApp {
    fn default() -> Self {
        Self::open_with_seed(None)
    }
}

impl eframe::App for GisCraftApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.skin.apply_to_ctx(&ctx);
        self.fonts_levelled = self.fonts_levelled || crate::look::level_cjk_fonts(&ctx);
        let (wheel_y, zoom_reset) = ctx.input(|i| {
            let ctrl = i.modifiers.ctrl || i.modifiers.command;
            (
                if ctrl { i.smooth_scroll_delta.y } else { 0.0 },
                ctrl && i.key_pressed(egui::Key::Num0),
            )
        });
        if wheel_y.abs() > 0.1 {
            let step = if wheel_y > 0.0 {
                1.1_f32
            } else {
                1.0 / 1.1_f32
            };
            ctx.set_zoom_factor((ctx.zoom_factor() * step).clamp(0.75, 2.0));
        } else if zoom_reset {
            ctx.set_zoom_factor(1.0);
        }
        self.poll_control();
        self.poll_pending();
        self.poll_here();
        self.poll_jump();
        self.poll_export();
        if ui.input(|input| input.modifiers.ctrl && input.key_pressed(egui::Key::J)) {
            self.chat_dock.open = !self.chat_dock.open;
        }
        if ui.input(|input| {
            (input.modifiers.ctrl && input.modifiers.shift && input.key_pressed(egui::Key::P))
                || (input.modifiers.ctrl && input.key_pressed(egui::Key::K))
        }) {
            self.help.open_palette();
        }
        if ui.input(|input| {
            input.key_pressed(egui::Key::F1)
                || (input.modifiers.ctrl && input.key_pressed(egui::Key::Slash))
        }) {
            self.help.show_shortcuts = !self.help.show_shortcuts;
        }
        if self.chat_dock.busy || self.settings.scanning || self.settings.testing {
            ui.ctx().request_repaint();
        }
        let chat_status = crate::trf(
            "Layers: {n} | Center: ({center_lat}, {center_lng}) | Zoom: {zoom}",
            &[
                ("n", self.layers.len().to_string().as_str()),
                ("center_lat", format!("{:.4}", self.center_lat).as_str()),
                ("center_lng", format!("{:.4}", self.center_lng).as_str()),
                ("zoom", format!("{:.1}", self.zoom).as_str()),
            ],
        );
        self.chat_dock.db_path = Some(self.db_path.clone());
        giscraft_core::i18n::set_active(self.locale);
        self.chat_dock.sync_locale(self.locale);
        self.chat_dock.poll(&chat_status);
        self.settings.poll(&mut self.chat_dock);
        if self.chat_dock.open_settings_requested {
            self.chat_dock.open_settings_requested = false;
            self.chat_dock.maximized = false;
            self.show_llm_settings = true;
        }
        if ui.input(|input| input.modifiers.ctrl && input.key_pressed(egui::Key::L)) {
            if ui.input(|input| input.modifiers.shift) {
                self.toggle_follow();
            } else {
                self.locate_me();
            }
        }
        self.follow_tick(ui.ctx());
        if ui.input(|input| input.modifiers.ctrl && input.key_pressed(egui::Key::D)) {
            if ui.input(|input| input.modifiers.shift) {
                self.toggle_departures();
            } else {
                self.open_directions();
            }
        }
        if ui.input(|input| input.modifiers.ctrl && input.key_pressed(egui::Key::R)) {
            self.open_reach();
        }
        if ui.input(|input| input.modifiers.ctrl && input.key_pressed(egui::Key::G)) {
            self.dialog = Dialog::ZoomTo {
                text: String::new(),
            };
        }
        // Shortcuts: F5 refresh, Delete removes selection, Ctrl+Plus/Minus/0 zoom.
        if ui.input(|input| input.key_pressed(egui::Key::F5)) {
            self.refresh();
            self.push_log("refreshed (F5)".to_string());
        }
        if ui.input(|input| input.key_pressed(egui::Key::F6)) {
            self.show_attributes = !self.show_attributes;
        }
        if ui.input(|input| input.key_pressed(egui::Key::F7)) {
            self.show_left_panel = !self.show_left_panel;
        }
        if ui.input(|input| input.key_pressed(egui::Key::F8)) {
            self.show_right_panel = !self.show_right_panel;
        }
        if ui.input(|input| input.key_pressed(egui::Key::F9)) {
            self.board.toggle();
        }
        if ui.input(|input| input.key_pressed(egui::Key::F2)) {
            self.show_start = !self.show_start;
        }
        if ui.input(|input| input.key_pressed(egui::Key::F3)) {
            self.find.toggle();
        }
        if ui.input(|input| input.key_pressed(egui::Key::Delete)) {
            self.remove_selected();
        }
        let (ctrl, plus, minus, zero) = ui.input(|input| {
            (
                input.modifiers.ctrl,
                input.key_pressed(egui::Key::Plus) || input.key_pressed(egui::Key::Equals),
                input.key_pressed(egui::Key::Minus),
                input.key_pressed(egui::Key::Num0),
            )
        });
        if ctrl && plus {
            self.zoom = (self.zoom + 1.0).clamp(2.0, 19.0);
            self.status = "zoom".to_string();
        }
        if ctrl && minus {
            self.zoom = (self.zoom - 1.0).clamp(2.0, 19.0);
            self.status = "zoom".to_string();
        }
        if ctrl && zero {
            self.fit_only = None;
            self.fit_requested = true;
        }
        self.menu_bar(ui);
        self.show_windows(ui);
        self.show_dialog(ui);
        self.departures_window(&ctx);
        self.show_board_and_setup(&ctx);

        self.status_bar(ui);

        self.start_page_gives_way();
        if self.show_start {
            self.start_page(ui);
            self.handle_dropped_files(&ctx);
            self.drop_hint(&ctx);
            self.toasts.show(ui.ctx());
            return;
        }

        if self.show_attributes {
            egui::Panel::bottom("attribute_table")
                .resizable(true)
                .default_size(180.0)
                .show(ui, |ui| {
                    self.show_attribute_table(ui);
                });
        }

        if self.show_left_panel {
            self.left_docks(ui);
        }

        if self.show_right_panel {
            self.right_docks(ui);
        }

        // Center: map canvas. XYZ tiles under vector points; Ctrl+wheel
        // zooms to cursor (slippy zoom); drag pans.
        if self.chat_dock.open {
            let max_w = if self.chat_dock.maximized {
                760.0
            } else {
                480.0
            };
            let default_w = if self.chat_dock.maximized {
                620.0
            } else {
                360.0
            };
            egui::Panel::right("giscraft_chat_dock")
                .default_size(default_w)
                .min_size(280.0)
                .max_size(max_w)
                .resizable(true)
                .show(ui, |ui| {
                    self.chat_dock.ui(ui, &chat_status);
                });
        }
        self.map_canvas(ui);
        self.handle_dropped_files(&ctx);
        self.drop_hint(&ctx);
        self.toasts.show(ui.ctx());
    }
}

/// one-line summary, exit 0. Opens no window. Also renders a BMP map
/// preview next to the DB temp dir so windowless runs can see the map.
fn smoke() {
    let app = GisCraftApp::open_with_seed(None);
    let total_features: u64 = app.layers.iter().map(|l| l.features).sum();
    println!(
        "giscraft smoke: {} layers, {} features, db={}",
        app.layers.len(),
        total_features,
        app.db_path
    );
    for layer in &app.layers {
        println!(
            "  layer {} visible={} features={}",
            layer.id, layer.visible, layer.features
        );
    }
    let mut preview_path = std::env::temp_dir();
    preview_path.push(format!("giscraft-preview-{}.bmp", std::process::id()));
    match render_preview(
        &app.features,
        &app.layers,
        1280,
        860,
        true,
        &resolve_tile_template(&app.layers),
    ) {
        Ok(bytes) => match std::fs::write(&preview_path, &bytes) {
            Ok(()) => println!("preview: {}", preview_path.to_string_lossy()),
            Err(e) => println!("preview write failed: {e}"),
        },
        Err(e) => println!("preview render failed: {e}"),
    }
}

fn control_port_from_args() -> Option<u16> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--control" {
            if let Some(port) = args.next() {
                if let Ok(port) = port.parse::<u16>() {
                    if port != 0 {
                        return Some(port);
                    }
                }
            }
            return None;
        }
    }
    std::env::var("GISCRAFT_CONTROL_PORT")
        .ok()
        .and_then(|raw| raw.trim().parse::<u16>().ok())
        .filter(|port| *port != 0)
}

/// The window and task bar icon, drawn by `giscraft-core/examples/icon.rs`.
fn app_icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/icon.png"))
        .unwrap_or_default()
}

fn main() {
    giscraft_core::i18n::init();
    if std::env::args().any(|arg| arg == "--smoke") {
        return smoke();
    }
    let control_port = control_port_from_args();
    let welcome = std::env::args().any(|arg| arg == "--welcome");
    let (control_tx, control_rx) = std::sync::mpsc::channel();
    if let Some(port) = control_port {
        match std::net::TcpListener::bind(format!("127.0.0.1:{port}")) {
            Ok(listener) => {
                eprintln!(
                    "giscraft control listening on 127.0.0.1:{port} (no auth: local use only)"
                );
                std::thread::spawn(move || control::serve(listener, control_tx));
            }
            Err(e) => eprintln!("control bind failed (continuing without): {e}"),
        }
    }
    let control_rx = control_port.map(|_| control_rx);
    // Saved first-run answers. Endpoint variables go into the environment here, before
    // any worker thread exists, and never over a variable the user set for this launch.
    let endpoint_vars = [
        "GISCRAFT_DB",
        "GISCRAFT_OVERPASS_URL",
        "GISCRAFT_PHOTON_URL",
    ];
    let user_env: Vec<String> = endpoint_vars
        .iter()
        .filter(|v| std::env::var(v).is_ok_and(|x| !x.trim().is_empty()))
        .map(|v| v.to_string())
        .collect();
    let (saved, setup_note) = match giscraft_core::setup::apply_saved() {
        Err(e) => (
            None,
            Some(format!("setup file unreadable ({e}); using defaults")),
        ),
        Ok((s, applied)) => {
            let note =
                (!applied.is_empty()).then(|| format!("setup applied: {}", applied.join(", ")));
            (s, note)
        }
    };
    let viewport = egui::ViewportBuilder::default()
        .with_title("GISCraft")
        .with_icon(app_icon())
        .with_inner_size([1280.0, 860.0])
        .with_min_inner_size([900.0, 600.0]);
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    let result = eframe::run_native(
        "giscraft",
        options,
        Box::new(move |cc| {
            // The shared kanban draws in a "semibold" family that only exists after this.
            craft_biz_ui::theme::install_fonts(&cc.egui_ctx);
            // Ctrl+minus/plus zoom the map (see the shortcut handler). egui's own keyboard
            // zoom would scale the whole UI at the same time; UI zoom stays on Ctrl+wheel.
            cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
            let mut app = GisCraftApp::open_with_seed(control_rx);
            app.skin.apply_to_ctx(&cc.egui_ctx);
            app.onboard = onboard::Onboarding::new(saved.as_ref());
            // The start page offers the wizard; it no longer pops up by itself.
            app.onboard.open = false;
            app.first_run = saved.as_ref().is_none_or(|s| s.setup_pending);
            app.show_start = app.first_run
                || welcome
                || saved.as_ref().is_none_or(|s| s.start_page.unwrap_or(true));
            app.user_env = user_env;
            if let Some(h) = saved.as_ref().and_then(|s| s.home.clone()) {
                // Empty projects open here; a project with data is still fitted to it.
                app.center_lat = h.lat;
                app.center_lng = h.lng;
                app.zoom = h.zoom;
            }
            if let Some(n) = setup_note {
                app.push_log(n);
            }
            // Interface language: the saved choice, else the system's.
            app.locale = saved
                .as_ref()
                .and_then(|s| s.locale.as_deref())
                .map(giscraft_core::i18n::AppLocale::from_code)
                .unwrap_or_else(giscraft_core::i18n::system_locale);
            giscraft_core::i18n::set_active(app.locale);
            app.setup = saved.unwrap_or_default();
            app.recall_files();
            app.offer_earlier_projects(&store::old_projects());
            Ok(Box::new(app))
        }),
    );
    if let Err(e) = result {
        eprintln!("giscraft exited: {e}");
    }
}

#[cfg(test)]
mod tests {
    mod snapshots;
    use super::*;

    fn test_rect() -> egui::Rect {
        egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(800.0, 600.0))
    }

    #[test]
    fn view_center_projects_to_rect_center() {
        let rect = test_rect();
        let pos = project(16.3738, 48.2082, 16.3738, 48.2082, 1.0, &rect);
        let center = rect.center();
        assert!((pos.x - center.x).abs() < 0.01);
        assert!((pos.y - center.y).abs() < 0.01);
    }

    #[test]
    fn unproject_inverts_project() {
        let rect = test_rect();
        let (lng, lat) = unproject(egui::Pos2::new(450.0, 280.0), 16.3738, 48.2082, 2.0, &rect);
        let back = project(lng, lat, 16.3738, 48.2082, 2.0, &rect);
        assert!((back.x - 450.0).abs() < 0.01);
        assert!((back.y - 280.0).abs() < 0.01);
    }

    #[test]
    fn zoom_doubles_scale_per_level() {
        let rect = test_rect();
        let a = project(16.3838, 48.2082, 16.3738, 48.2082, 15.0, &rect);
        let b = project(16.3838, 48.2082, 16.3738, 48.2082, 16.0, &rect);
        let center = rect.center();
        assert!(((b.x - center.x) / (a.x - center.x) - 2.0).abs() < 0.01);
    }

    fn test_layers() -> Vec<LayerRow> {
        vec![LayerRow {
            id: "rx".to_string(),
            name: "Rx".to_string(),
            source: "osm".to_string(),
            geom_type: "point".to_string(),
            visible: true,
            color: String::new(),
            features: 2,
            symbology: store::Symbology::default(),
            classify: String::new(),
        }]
    }

    fn test_features() -> Vec<store::StoredFeature> {
        vec![
            store::StoredFeature {
                layer_id: "rx".to_string(),
                name: "A".to_string(),
                kind: "node".to_string(),
                lng: 16.30,
                lat: 48.20,
                geom_json: None,
                props: None,
            },
            store::StoredFeature {
                layer_id: "rx".to_string(),
                name: "B".to_string(),
                kind: "node".to_string(),
                lng: 16.40,
                lat: 48.25,
                geom_json: None,
                props: None,
            },
        ]
    }

    #[test]
    fn fit_view_centers_data() {
        let fit = fit_view(&test_features(), &test_layers(), 800.0, 600.0, None);
        assert!(fit.is_some());
        if let Some((clng, clat, zoom)) = fit {
            assert!((clng - 16.35).abs() < 1e-6);
            assert!((clat - 48.225).abs() < 1e-3);
            assert!((2.0..=19.0).contains(&zoom));
        }
    }

    #[test]
    fn fit_view_covers_a_whole_line_not_its_centroid() {
        let line = store::StoredFeature {
            layer_id: "rx".to_string(),
            name: "loop".to_string(),
            kind: "way".to_string(),
            lng: 139.7367,
            lat: 35.6841,
            geom_json: Some(
                r#"{"type":"LineString","coordinates":[[139.7006,35.6896],[139.7387,35.6284],[139.7774,35.7138]]}"#
                    .to_string(),
            ),
            props: None,
        };
        let layers = vec![LayerRow {
            id: "rx".to_string(),
            name: "Rx".to_string(),
            source: "wkt".to_string(),
            geom_type: "line".to_string(),
            visible: true,
            color: String::new(),
            features: 1,
            symbology: store::Symbology::default(),
            classify: String::new(),
        }];
        let fit = fit_view(&[line], &layers, 800.0, 600.0, None);
        let zoom = fit.map(|(_, _, z)| z).unwrap_or(99.0);
        assert!(zoom < 15.0, "a 9 km loop must not open at z{zoom}");
    }

    #[test]
    fn fit_view_empty_is_none() {
        assert!(fit_view(&[], &test_layers(), 800.0, 600.0, None).is_none());
    }

    #[test]
    fn fit_view_only_unknown_layer_is_none() {
        assert!(fit_view(&test_features(), &test_layers(), 800.0, 600.0, Some("nope")).is_none());
    }

    #[test]
    fn stored_color_overrides_palette() {
        let plain = test_layers();
        let palette = layer_draw_color(&plain, "rx");
        assert_eq!(palette, layer_color("rx"));
        let mut styled = test_layers();
        if let Some(l) = styled.first_mut() {
            l.color = "#ff0000".to_string();
        }
        let custom = layer_draw_color(&styled, "rx");
        assert_eq!(custom, egui::Color32::from_rgb(255, 0, 0));
        assert_ne!(custom, palette);
        if let Some(l) = styled.first_mut() {
            l.color = "junk".to_string();
        }
        assert_eq!(layer_draw_color(&styled, "rx"), layer_color("rx"));
        assert_eq!(layer_draw_color(&styled, "missing"), layer_color("missing"));
    }

    #[test]
    fn render_preview_is_bmp_and_rejects_hostile_size() {
        assert!(render_preview(&test_features(), &test_layers(), 0, 600, false, "").is_err());
        assert!(render_preview(&test_features(), &test_layers(), 5000, 600, false, "").is_err());
        let bmp = render_preview(&test_features(), &test_layers(), 320, 200, false, "");
        assert!(bmp.is_ok());
        if let Ok(bytes) = bmp {
            assert!(bytes.len() > 54);
            assert_eq!(&bytes[0..2], b"BM");
        }
    }

    #[test]
    fn polygon_fill_paints_interior() {
        // One square polygon, no tiles: the view center must carry the
        // blended fill color (35% layer color over near-black bg).
        let feat = geom_feature(
            r#"{"type":"Polygon","coordinates":[[[16.3,48.2],[16.4,48.2],[16.4,48.25],[16.3,48.25],[16.3,48.2]]]}"#,
        );
        // Sample a point well inside the square, away from the outline and from the
        // centroid marker, projected with the same fit the preview uses.
        let fit = fit_view(
            std::slice::from_ref(&feat),
            &test_layers(),
            320.0,
            200.0,
            None,
        );
        let bmp = render_preview(&[feat], &test_layers(), 320, 200, false, "");
        assert!(bmp.is_ok());
        assert!(fit.is_some());
        if let (Ok(bytes), Some((clng, clat, zoom))) = (bmp, fit) {
            let w = 320_usize;
            let h = 200_usize;
            let stride = w * 3; // 960, already multiple of 4
            let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(320.0, 200.0));
            let pt = project(16.32, 48.21, clng, clat, zoom, &rect);
            let (cx, cy) = (pt.x.round() as usize, pt.y.round() as usize);
            let i = 54 + (h - 1 - cy) * stride + cx * 3;
            let c = layer_color("rx");
            let exp_b = (u32::from(c.b()) * 35 + 7 * 65) / 100;
            let exp_g = (u32::from(c.g()) * 35 + 5 * 65) / 100;
            let exp_r = (u32::from(c.r()) * 35 + 5 * 65) / 100;
            assert_eq!(bytes[i] as u32, exp_b, "fill blue channel");
            assert_eq!(bytes[i + 1] as u32, exp_g, "fill green channel");
            assert_eq!(bytes[i + 2] as u32, exp_r, "fill red channel");
        }
    }

    fn geom_feature(geom: &str) -> store::StoredFeature {
        store::StoredFeature {
            layer_id: "rx".to_string(),
            name: "G".to_string(),
            kind: "way".to_string(),
            lng: 16.35,
            lat: 48.225,
            geom_json: Some(geom.to_string()),
            props: None,
        }
    }

    #[test]
    fn geom_parts_reads_every_type() {
        let line =
            geom_feature(r#"{"type":"LineString","coordinates":[[16.3,48.2],[16.4,48.25]]}"#);
        assert!(matches!(geom_parts(&line)[..], [Part::Line(_)]));
        let poly = geom_feature(
            r#"{"type":"Polygon","coordinates":[[[16.3,48.2],[16.4,48.2],[16.4,48.25],[16.3,48.2]]]}"#,
        );
        assert!(matches!(geom_parts(&poly)[..], [Part::Poly(_)]));
        let two = geom_feature(r#"{"type":"MultiPoint","coordinates":[[16.3,48.2],[16.4,48.3]]}"#);
        assert_eq!(
            geom_parts(&two),
            [Part::Point(16.3, 48.2), Part::Point(16.4, 48.3)]
        );
    }

    #[test]
    fn every_part_of_a_multi_polygon_can_be_clicked() {
        let square = |x: f64| {
            format!(
                "[[[{x},48.0],[{},48.0],[{},48.1],[{x},48.1],[{x},48.0]]]",
                x + 0.1,
                x + 0.1
            )
        };
        let mut f = geom_feature(&format!(
            r#"{{"type":"MultiPolygon","coordinates":[{},{}]}}"#,
            square(16.0),
            square(16.4)
        ));
        (f.lng, f.lat) = (16.25, 48.05);
        let mut app = test_app(vec![f], true);
        app.layers[0].id = "rx".to_string();
        app.rebuild_index();
        (app.center_lng, app.center_lat, app.zoom) = (16.25, 48.05, 10.0);
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(800.0, 600.0));
        let at = |lng: f64| project(lng, 48.05, 16.25, 48.05, 10.0, &rect);
        assert!(app.pick_at(at(16.05), &rect).is_some(), "first part");
        assert!(app.pick_at(at(16.45), &rect).is_some(), "second part");
        assert!(app.pick_at(at(16.25), &rect).is_none(), "gap between them");
    }

    #[test]
    fn unreadable_geometry_is_a_dot_at_the_centre() {
        let dot = |f: &store::StoredFeature| geom_parts(f) == [Part::Point(f.lng, f.lat)];
        let no_geom = store::StoredFeature {
            geom_json: None,
            ..test_features()[0].clone()
        };
        assert!(dot(&no_geom));
        let bad_type = geom_feature(r#"{"type":"Blob","coordinates":[[16.3,48.2]]}"#);
        assert!(dot(&bad_type));
        let bad_json = geom_feature("{not json");
        assert!(dot(&bad_json));
        let short_line = geom_feature(r#"{"type":"LineString","coordinates":[[16.3,48.2]]}"#);
        assert!(dot(&short_line));
        let oob =
            geom_feature(r#"{"type":"LineString","coordinates":[[999.0,48.2],[16.4,48.25]]}"#);
        // One bad point skipped, one good point left -> too short.
        assert!(dot(&oob));
    }

    #[test]
    fn layer_color_is_deterministic() {
        assert_eq!(layer_color("a"), layer_color("a"));
    }

    pub(crate) fn test_app(features: Vec<store::StoredFeature>, visible: bool) -> GisCraftApp {
        GisCraftApp {
            db_path: ":memory:".to_string(),
            locale: giscraft_core::i18n::AppLocale::default(),
            tiles_dark: false,
            show_start: false,
            start_query: String::new(),
            alsergrund: alsergrund_3d::AlsergrundView::default(),
            first_run: false,
            fonts_levelled: false,
            layers: vec![LayerRow {
                id: "rx".to_string(),
                name: "Rx".to_string(),
                source: "osm".to_string(),
                geom_type: "point".to_string(),
                visible,
                color: String::new(),
                features: features.len() as u64,
                symbology: store::Symbology::default(),
                classify: String::new(),
            }],
            features,
            selected: None,
            status: String::new(),
            log: Vec::new(),
            zoom: 15.0,
            center_lng: 16.35,
            center_lat: 48.225,
            fit_requested: false,
            fit_only: None,
            confirm_new: false,
            show_about: false,
            help: help_view::HelpState::default(),
            show_settings: false,
            dialog: Dialog::None,
            toolbox_query: String::new(),
            pending: None,
            jump_rx: None,
            tile_template: String::new(),
            textures: HashMap::new(),
            tile_worker: None,
            selected_feature: None,
            show_attributes: false,
            show_left_panel: true,
            show_right_panel: true,
            control_rx: None,
            last_rect: None,
            chat_dock: chat_dock::ChatDockState::default(),
            settings: settings_view::SettingsState::default(),
            show_llm_settings: false,
            // An empty app name never writes skin.json.
            skin: SkinState {
                app: String::new(),
                ..SkinState::default()
            },
            board: board_ui::ProjectBoardUi::new(Some(":memory:".to_string())),
            onboard: onboard::Onboarding::closed(),
            setup: giscraft_core::setup::GisSetup::default(),
            user_env: Vec::new(),
            find: find_ui::FindState::default(),
            recent: Vec::new(),
            earlier_project: None,
            export_rx: None,
            toasts: craft_biz_ui::shell::Toasts::default(),
            history: undo::History::default(),
            history_quiet: false,
            known_layer_ids: None,
            class_colors: Vec::new(),
            class_results: HashMap::new(),
            feature_index: giscraft_core::spatial::BboxIndex::default(),
            here: None,
            here_rx: None,
            walk_graph: locate::GraphSlot::default(),
            routing_pbf: std::env::var("GISCRAFT_ROUTING_PBF").unwrap_or_default(),
            follow: false,
            last_locate: None,
            locate_failing: false,
            transit_gtfs: std::env::var("GISCRAFT_TRANSIT_GTFS").unwrap_or_default(),
            transit_net: locate::TransitSlot::default(),
            departures: departures_ui::Board::default(),
            fetch: feeds_ui::Fetch::default(),
            region_fetch: region_ui::RegionFetch::default(),
        }
    }

    fn center_feature(name: &str) -> store::StoredFeature {
        store::StoredFeature {
            layer_id: "rx".to_string(),
            name: name.to_string(),
            kind: "node".to_string(),
            lng: 16.35,
            lat: 48.225,
            geom_json: None,
            props: None,
        }
    }

    #[test]
    fn opening_two_files_of_the_same_name_keeps_both_layers() {
        let dir = std::env::temp_dir().join(format!("gis-app-twice-{}", std::process::id()));
        assert!(std::fs::create_dir_all(&dir).is_ok());
        let mut app = test_app(Vec::new(), true);
        app.db_path = dir.join("p.db").to_string_lossy().to_string();
        let file = dir.join("shops.csv");
        for name in ["first", "second"] {
            // The bad row must be reported, not dropped in silence.
            let text = format!("name,lat,lng\n{name},48.2,16.3\nnowhere,,\n");
            assert!(std::fs::write(&file, text).is_ok());
            app.import_file(&file, None);
        }
        let mut names: Vec<(String, String)> = app
            .features
            .iter()
            .map(|f| (f.layer_id.clone(), f.name.clone()))
            .collect();
        names.sort();
        let want = [("shops", "first"), ("shops-2", "second")];
        assert_eq!(names, want.map(|(a, b)| (a.to_string(), b.to_string())));
        assert_eq!(app.selected.as_deref(), Some("shops-2"));
        assert!(
            app.log.iter().any(|l| l.contains("without coordinates")),
            "{:?}",
            app.log
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pick_at_finds_points_and_respects_visibility() {
        let app = test_app(vec![center_feature("A")], true);
        let rect = test_rect();
        let pa = project(
            16.35,
            48.225,
            app.center_lng,
            app.center_lat,
            app.zoom,
            &rect,
        );
        assert!((pa.x - 400.0).abs() < 1.0 && (pa.y - 300.0).abs() < 1.0);
        let hit = app.pick_at(pa, &rect);
        assert!(hit.is_some());
        assert_eq!(hit.map(|(_, h)| h.name), Some("A".to_string()));
        assert!(app.pick_at(egui::Pos2::new(790.0, 590.0), &rect).is_none());
        let hidden = test_app(vec![center_feature("A")], false);
        assert!(hidden.pick_at(pa, &rect).is_none());
    }

    #[test]
    fn pick_at_finds_polygon_interior() {
        let feat = geom_feature(
            r#"{"type":"Polygon","coordinates":[[[16.348,48.223],[16.352,48.223],[16.352,48.227],[16.348,48.227],[16.348,48.223]]]}"#,
        );
        let app = test_app(vec![feat], true);
        let rect = test_rect();
        let inside = project(
            16.35,
            48.225,
            app.center_lng,
            app.center_lat,
            app.zoom,
            &rect,
        );
        assert!(app.pick_at(inside, &rect).is_some());
        assert!(app.pick_at(egui::Pos2::new(10.0, 590.0), &rect).is_none());
    }

    use egui_kittest::kittest::Queryable;

    fn menu_harness() -> egui_kittest::Harness<'static, GisCraftApp> {
        let mut fonts = false;
        egui_kittest::Harness::builder()
            .with_size([1600.0, 500.0])
            .build_ui_state(
                move |ui, app: &mut GisCraftApp| {
                    if !fonts {
                        craft_biz_ui::theme::install_fonts(ui.ctx());
                        fonts = true;
                        return;
                    }
                    app.menu_bar(ui);
                },
                test_app(Vec::new(), true),
            )
    }

    #[test]
    fn menu_bar_follows_the_bookend_order() {
        let mut h = menu_harness();
        h.run();
        let order = [
            "File",
            "Edit",
            "View",
            "Layer",
            "Vector",
            "Raster",
            "Processing",
            "Web",
            "Window",
            "Help",
        ];
        let xs: Vec<f32> = order
            .iter()
            .map(|l| h.get_by_label(l).rect().min.x)
            .collect();
        for (pair, names) in xs.windows(2).zip(order.windows(2)) {
            assert!(
                pair[0] < pair[1],
                "{} must come before {}",
                names[0],
                names[1]
            );
        }
        for gone in ["Settings", "Database", "Plugins", "Project"] {
            assert!(
                h.query_by_label(gone).is_none(),
                "old top menu {gone} still there"
            );
        }
    }

    #[test]
    fn menu_switches_on_hover_once_one_is_open() {
        let mut h = menu_harness();
        h.run();
        h.get_by_label("File").click();
        h.run();
        assert!(
            h.query_by_label("Open Project... (Ctrl+O)").is_some(),
            "File did not open"
        );
        h.get_by_label("Edit").hover();
        h.run();
        h.run();
        assert!(
            h.query_by_label("Preferences... (Ctrl+,)").is_some(),
            "hovering Edit did not switch the open menu"
        );
        assert!(h.query_by_label("Open Project... (Ctrl+O)").is_none());
    }

    #[test]
    fn menu_hover_alone_does_not_open_a_menu() {
        let mut h = menu_harness();
        h.run();
        h.get_by_label("Edit").hover();
        h.run();
        assert!(h.query_by_label("Preferences... (Ctrl+,)").is_none());
    }

    /// No tofu. Latin text must render everywhere. CJK text (the JA/KO/ZH locales,
    /// Japanese place names) needs a system CJK face; where the machine has them
    /// (Windows always, so Goliath) every string in every locale must render.
    #[test]
    fn fonts_cover_every_translated_string() {
        use giscraft_core::i18n::{t, AppLocale, I18nKey};
        let ctx = egui::Context::default();
        craft_biz_ui::theme::install_fonts(&ctx);
        let mut out = ctx.run_ui(egui::RawInput::default(), |_| {});
        out.textures_delta.clear();
        let cjk_found = craft_biz_ui::theme::cjk_fonts_found();
        let all_cjk = cjk_found.len() == 3;
        if !all_cjk {
            eprintln!("CJK faces found: {cjk_found:?}; CJK coverage not enforced here");
        }
        let cjk_locale = |l: &AppLocale| matches!(l.code(), "ja" | "ko" | "zh");
        let mut missing = Vec::new();
        for loc in AppLocale::all() {
            if cjk_locale(loc) && !all_cjk {
                continue;
            }
            let mut texts: Vec<String> = I18nKey::ALL
                .iter()
                .map(|k| t(*k, *loc).to_string())
                .collect();
            texts.push(loc.display_name().to_string());
            for s in texts {
                assert!(!s.trim().is_empty(), "empty {} text", loc.code());
                let gaps = craft_biz_ui::menu::missing_glyphs(&ctx, &s);
                if !gaps.is_empty() {
                    missing.push(format!("{}: '{s}' {gaps:?}", loc.code()));
                }
            }
        }
        let mut extra = vec![
            "File".to_string(),
            "Window".to_string(),
            "Open Recent".to_string(),
        ];
        if all_cjk {
            extra.push("\u{30c8}\u{30e2}\u{30ba} \u{85ac}\u{5c40}".to_string());
        }
        for s in extra {
            let gaps = craft_biz_ui::menu::missing_glyphs(&ctx, &s);
            if !gaps.is_empty() {
                missing.push(format!("'{s}' {gaps:?}"));
            }
        }
        let mut out = ctx.run_ui(egui::RawInput::default(), |_| {});
        out.textures_delta.clear();
        assert!(missing.is_empty(), "glyphs missing (tofu): {missing:?}");
    }

    /// The user flow on a real project file: remove a layer, undo, redo; a layer
    /// that appears (download, import, agent) is one undo away.
    #[test]
    fn undo_flow_on_a_project_file() {
        let path = std::env::temp_dir()
            .join(format!("gis-undo-flow-{}.db", std::process::id()))
            .to_string_lossy()
            .to_string();
        let _ = std::fs::remove_file(&path);
        let mut app = test_app(Vec::new(), true);
        app.db_path = path.clone();
        let made = store::open_at(Some(&path))
            .map_err(|e| e.to_string())
            .and_then(|c| {
                let l = store::StoredLayer::new(
                    "cafes".into(),
                    "Cafes".into(),
                    None,
                    Some("point".into()),
                    None,
                );
                store::add_layer(&c, &l).map_err(|e| e.to_string())?;
                let f = store::StoredFeature {
                    layer_id: "cafes".into(),
                    name: "Cafe Landtmann".into(),
                    kind: "node".into(),
                    lng: 16.361,
                    lat: 48.212,
                    geom_json: None,
                    props: None,
                };
                store::replace_features(&c, "cafes", &[f]).map_err(|e| e.to_string())
            });
        assert!(made.is_ok(), "{made:?}");
        app.reset_history();
        app.refresh();
        assert!(app.history.undo_label().is_none(), "opening is not an edit");

        app.remove_layer_undoable("cafes");
        assert!(!app.layers.iter().any(|l| l.id == "cafes"));
        assert_eq!(app.history.undo_label().as_deref(), Some("remove Cafes"));
        app.undo();
        assert!(app
            .layers
            .iter()
            .any(|l| l.id == "cafes" && l.features == 1));
        assert!(
            app.history.undo_label().is_none(),
            "undo did not record a new add"
        );
        app.redo();
        assert!(!app.layers.iter().any(|l| l.id == "cafes"));
        app.undo();

        // A layer arriving from outside the undo system (a download, an agent).
        let added = store::open_at(Some(&path))
            .map_err(|e| e.to_string())
            .and_then(|c| {
                let l = store::StoredLayer::new(
                    "bars".into(),
                    "Bars".into(),
                    None,
                    Some("point".into()),
                    None,
                );
                store::add_layer(&c, &l).map_err(|e| e.to_string())
            });
        assert!(added.is_ok());
        app.refresh();
        assert_eq!(app.history.undo_label().as_deref(), Some("add Bars"));
        app.undo();
        assert!(!app.layers.iter().any(|l| l.id == "bars"));
        app.redo();
        assert!(app.layers.iter().any(|l| l.id == "bars"));
        let _ = std::fs::remove_file(&path);
    }

    /// A classified layer colours its features through the normal refresh.
    #[test]
    fn classified_layer_colours_features_after_refresh() {
        let path = std::env::temp_dir()
            .join(format!("gis-classify-{}.db", std::process::id()))
            .to_string_lossy()
            .to_string();
        let _ = std::fs::remove_file(&path);
        let mut app = test_app(Vec::new(), true);
        app.db_path = path.clone();
        let made = store::open_at(Some(&path))
            .map_err(|e| e.to_string())
            .and_then(|c| {
                let l = store::StoredLayer::new("cafes".into(), "Cafes".into(), None, None, None);
                store::add_layer(&c, &l).map_err(|e| e.to_string())?;
                let feats: Vec<store::StoredFeature> = ["pizza", "coffee", "pizza"]
                    .iter()
                    .enumerate()
                    .map(|(i, k)| store::StoredFeature {
                        layer_id: "cafes".into(),
                        name: format!("c{i}"),
                        kind: "node".into(),
                        lng: 16.36,
                        lat: 48.21,
                        geom_json: None,
                        props: Some(format!("{{\"cuisine\":\"{k}\"}}")),
                    })
                    .collect();
                store::replace_features(&c, "cafes", &feats).map_err(|e| e.to_string())?;
                let cls = giscraft_core::classify::Classification::Categorized {
                    field: "cuisine".into(),
                };
                store::set_classify(&c, "cafes", &cls.to_json()).map_err(|e| e.to_string())
            });
        assert!(made.is_ok(), "{made:?}");
        app.refresh();
        let colors: Vec<Option<(u8, u8, u8)>> = app.class_colors.clone();
        assert_eq!(colors.len(), 3);
        assert!(
            colors.iter().all(Option::is_some),
            "every feature classified"
        );
        assert_eq!(colors[0], colors[2]);
        assert_ne!(colors[0], colors[1]);
        let legend = app.class_results.get("cafes").map(|r| r.legend.len());
        assert_eq!(legend, Some(2));
        let _ = std::fs::remove_file(&path);
    }

    /// Picking through the R-tree: the feature under the cursor is found among
    /// thousands far away, and only nearby ones are candidates.
    #[test]
    fn indexed_picking_finds_the_feature_under_the_cursor() {
        let mut feats: Vec<store::StoredFeature> = (0..2000)
            .map(|i| store::StoredFeature {
                layer_id: "rx".into(),
                name: format!("far{i}"),
                kind: "node".into(),
                lng: 139.0 + (i as f64) * 0.0001,
                lat: 35.0,
                geom_json: None,
                props: None,
            })
            .collect();
        let mut app = test_app(Vec::new(), true);
        let rect = test_rect();
        feats.push(store::StoredFeature {
            layer_id: "rx".into(),
            name: "here".into(),
            kind: "node".into(),
            lng: app.center_lng,
            lat: app.center_lat,
            geom_json: None,
            props: None,
        });
        app.features = feats;
        app.rebuild_index();
        assert_eq!(app.feature_index.len(), 2001);
        let near = app.features_in(
            app.center_lng - 0.01,
            app.center_lat - 0.01,
            app.center_lng + 0.01,
            app.center_lat + 0.01,
        );
        assert_eq!(near, vec![2000], "only the Vienna feature is a candidate");
        let hit = app.pick_at(rect.center(), &rect);
        assert_eq!(
            hit.map(|(i, h)| (i, h.name)),
            Some((2000, "here".to_string()))
        );
    }

    #[test]
    fn sidebars_default_visible_and_chat_welcome_tracks_locale() {
        let mut app = test_app(Vec::new(), true);
        assert!(app.show_left_panel);
        assert!(app.show_right_panel);
        app.show_left_panel = false;
        app.show_right_panel = false;
        assert!(!app.show_left_panel && !app.show_right_panel);

        // Default locale is English, switching to German updates untouched greeting.
        assert!(app
            .chat_dock
            .messages
            .first()
            .is_some_and(|m| m.content.starts_with("Hello!")));
        app.chat_dock
            .sync_locale(giscraft_core::i18n::AppLocale::De);
        assert!(app
            .chat_dock
            .messages
            .first()
            .is_some_and(|m| m.content.starts_with("Hallo!")));
        app.chat_dock
            .sync_locale(giscraft_core::i18n::AppLocale::En);
        assert!(app
            .chat_dock
            .messages
            .first()
            .is_some_and(|m| m.content.starts_with("Hello!")));
    }
}
