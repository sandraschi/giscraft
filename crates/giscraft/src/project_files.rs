//! Project files: New, Open, Save As, Open Recent, and File > Export Map as PNG.
//!
//! A project is one SQLite file. The app works on `db_path`; switching projects
//! points every operation (and the Project Board) at the new file.
#[allow(unused_imports)]
use super::*;
use std::path::{Path, PathBuf};

/// Entries kept in Open Recent.
pub(crate) const MAX_RECENT: usize = 8;

/// `recent.json` next to `setup.json` (`%LOCALAPPDATA%\giscraft`, `GISCRAFT_HOME`).
pub(crate) fn recent_file() -> PathBuf {
    giscraft_core::setup::data_dir().join("recent.json")
}

/// Recent project paths, newest first. A missing or damaged file is an empty list:
/// the list is a convenience, never a reason to refuse to start.
pub(crate) fn load_recent(path: &Path) -> Vec<String> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok())
        .unwrap_or_default()
}

pub(crate) fn save_recent(path: &Path, paths: &[String]) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let json = serde_json::to_string_pretty(paths).map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| format!("{}: {e}", path.display()))
}

fn same_path(a: &str, b: &str) -> bool {
    let n = |p: &str| p.trim().replace('/', "\\").to_lowercase();
    n(a) == n(b)
}

/// Move `path` to the front without duplicates, keeping at most [`MAX_RECENT`].
pub(crate) fn push_recent(list: &mut Vec<String>, path: &str) {
    list.retain(|p| !same_path(p, path));
    list.insert(0, path.to_string());
    list.truncate(MAX_RECENT);
}

/// A file is opened as a project only when it is SQLite and already has the
/// `layers` table: opening runs the schema setup, which would otherwise add our
/// tables to somebody else's database.
pub(crate) fn check_project_file(path: &Path) -> Result<(), String> {
    let mut head = [0u8; 16];
    let read = std::fs::File::open(path)
        .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut head))
        .map_err(|e| format!("{}: {e}", path.display()));
    read?;
    if &head != b"SQLite format 3\0" {
        return Err(format!("{} is not a SQLite file", path.display()));
    }
    let conn = store::Connection::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let has_layers: i64 = conn
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'layers'",
            [],
            |r| r.get(0),
        )
        .map_err(|e| format!("{}: {e}", path.display()))?;
    if has_layers == 0 {
        return Err(format!(
            "{} is a SQLite file but not a GISCraft project (no layers table)",
            path.display()
        ));
    }
    Ok(())
}

/// The default basemap a new project starts with.
pub(crate) fn seed_basemap(conn: &store::Connection) -> Result<(), store::StoreError> {
    let seed = store::StoredLayer::new(
        "osm-basemap".to_string(),
        "osm-basemap".to_string(),
        Some(format!("xyz:{}", tiles::tile_url_template())),
        Some("raster".to_string()),
        Some("EPSG:3857".to_string()),
    );
    store::add_layer(conn, &seed)
}

fn project_dialog() -> rfd::FileDialog {
    rfd::FileDialog::new().add_filter("GISCraft project", &["db", "giscraft"])
}

impl GisCraftApp {
    /// Point the whole app at another project file: layers, features, board.
    pub(crate) fn switch_project(&mut self, path: &str) {
        if let Err(e) = store::open_at(Some(path)) {
            self.push_log(format!("could not open {path}: {e}"));
            return;
        }
        self.db_path = path.to_string();
        self.selected = None;
        self.selected_feature = None;
        self.confirm_new = false;
        let board_open = self.board.open;
        self.board = board_ui::ProjectBoardUi::new(Some(path.to_string()));
        self.board.open = board_open;
        if board_open {
            self.board.reload();
        }
        self.fit_only = None;
        self.fit_requested = true;
        self.reset_history();
        self.refresh();
        push_recent(&mut self.recent, path);
        if let Err(e) = save_recent(&recent_file(), &self.recent) {
            self.push_log(format!("recent list not saved: {e}"));
        }
        self.push_log(format!("project: {path}"));
    }

    /// File > New Project: a new file with the default basemap, then switch to it.
    pub(crate) fn new_project_file(&mut self) {
        let Some(path) = project_dialog().set_file_name("project.db").save_file() else {
            self.push_log("new project cancelled".to_string());
            return;
        };
        let p = path.to_string_lossy().to_string();
        if same_path(&p, &self.db_path) {
            self.push_log("that is the open project; File > Clear Project empties it".to_string());
            return;
        }
        // The save dialog already asked before overwriting an existing file.
        if path.exists() {
            if let Err(e) = std::fs::remove_file(&path) {
                self.push_log(format!("could not replace {p}: {e}"));
                return;
            }
        }
        let made = store::open_at(Some(&p))
            .map_err(|e| e.to_string())
            .and_then(|c| seed_basemap(&c).map_err(|e| e.to_string()));
        match made {
            Ok(()) => self.switch_project(&p),
            Err(e) => self.push_log(format!("new project failed: {e}")),
        }
    }

    /// Projects of 0.6.3 and older, found in the start folder: say so once and
    /// list them under recent projects. The files stay where and as they are.
    pub(crate) fn offer_earlier_projects(&mut self, found: &[PathBuf]) {
        for path in found {
            let p = path.to_string_lossy().to_string();
            if same_path(&p, &self.db_path) || self.recent.iter().any(|r| same_path(r, &p)) {
                continue;
            }
            self.push_log(store::old_project_note(path));
            push_recent(&mut self.recent, &p);
            self.earlier_project = Some(p);
            self.show_start = true;
            if self.skin.app.is_empty() {
                continue; // unit fixtures never write the user's files
            }
            if let Err(e) = save_recent(&recent_file(), &self.recent) {
                self.push_log(format!("recent list not saved: {e}"));
            }
        }
    }

    /// File > Open Project.
    pub(crate) fn open_project_dialog(&mut self) {
        let Some(path) = project_dialog().pick_file() else {
            self.push_log("open cancelled".to_string());
            return;
        };
        self.open_project_path(&path);
    }

    /// Open a project by path (File > Open Recent too). Refuses non-project files.
    pub(crate) fn open_project_path(&mut self, path: &Path) {
        match check_project_file(path) {
            Ok(()) => self.switch_project(&path.to_string_lossy()),
            Err(e) => self.push_log(format!("not opened: {e}")),
        }
    }

    /// File > Save Project As: a consistent copy (SQLite `VACUUM INTO`), then work on the copy.
    pub(crate) fn save_project_as(&mut self) {
        let Some(path) = project_dialog()
            .set_file_name("project-copy.db")
            .save_file()
        else {
            self.push_log("save as cancelled".to_string());
            return;
        };
        let p = path.to_string_lossy().to_string();
        if same_path(&p, &self.db_path) {
            self.push_log("that is the open project; it saves automatically".to_string());
            return;
        }
        if path.exists() {
            if let Err(e) = std::fs::remove_file(&path) {
                self.push_log(format!("could not replace {p}: {e}"));
                return;
            }
        }
        let copied = self.open_db().map_err(|e| e.to_string()).and_then(|c| {
            c.execute("VACUUM INTO ?1", [p.as_str()])
                .map_err(|e| e.to_string())
        });
        match copied {
            Ok(_) => self.switch_project(&p),
            Err(e) => self.push_log(format!("save as failed: {e}")),
        }
    }

    /// File > Open Recent > Clear Recent Projects.
    pub(crate) fn clear_recent(&mut self) {
        self.recent.clear();
        match save_recent(&recent_file(), &self.recent) {
            Ok(()) => self.push_log("recent projects cleared".to_string()),
            Err(e) => self.push_log(format!("recent list not saved: {e}")),
        }
    }

    /// File > Export Map as PNG: the current view at canvas size, rendered by
    /// `giscraft_core::render` on a worker thread (tiles come from the network).
    pub(crate) fn export_map_png(&mut self) {
        let Some(rect) = self.last_rect else {
            self.push_log("nothing to export yet: the map has not been drawn".to_string());
            return;
        };
        let Some(path) = rfd::FileDialog::new()
            .add_filter(crate::tr("PNG image"), &["png"])
            .set_file_name("map.png")
            .save_file()
        else {
            self.push_log("export cancelled".to_string());
            return;
        };
        let styles: Vec<giscraft_core::render::LayerStyle> = self
            .layers
            .iter()
            .map(|l| {
                giscraft_core::render::LayerStyle::new(
                    l.id.clone(),
                    l.visible,
                    tiles::parse_layer_color(&l.color).ok().flatten(),
                )
                .with_symbology(
                    l.symbology.point_radius,
                    l.symbology.line_width,
                    l.symbology.opacity,
                )
            })
            .collect();
        let features: Vec<_> = self
            .features
            .iter()
            .enumerate()
            .map(|(i, f)| {
                (
                    f.layer_id.clone(),
                    f.lng,
                    f.lat,
                    f.geom_json.clone(),
                    self.class_colors.get(i).copied().flatten(),
                )
            })
            .collect();
        let view = giscraft_core::render::View {
            lng: self.center_lng,
            lat: self.center_lat,
            zoom: self.zoom,
        };
        let legend: Vec<giscraft_core::layout::LegendItem> = self
            .layers
            .iter()
            .filter(|l| l.visible && l.geom_type != "raster" && l.features > 0)
            .map(|l| {
                let color = tiles::parse_layer_color(&l.color)
                    .ok()
                    .flatten()
                    .unwrap_or_else(|| tiles::layer_color(&l.id));
                giscraft_core::layout::LegendItem {
                    label: l.name.clone(),
                    color,
                    count: l.features as usize,
                }
            })
            .collect();
        let (w, h) = (rect.width().round() as u32, rect.height().round() as u32);
        let template = self.tile_template.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        self.export_rx = Some(rx);
        self.push_log(format!("exporting {w}x{h} map to {} ...", path.display()));
        std::thread::spawn(move || {
            let draw: Vec<giscraft_core::render::Feature<'_>> = features
                .iter()
                .map(|(id, lng, lat, g, c)| giscraft_core::render::Feature {
                    layer_id: id,
                    lng: *lng,
                    lat: *lat,
                    geom_json: g.as_deref(),
                    color: *c,
                })
                .collect();
            let out = giscraft_core::render::render(
                &draw,
                &styles,
                w,
                h,
                Some(view),
                None,
                Some(template.as_str()),
            )
            .map_err(|e| e.to_string())
            .and_then(|(img, rendered_view, stats)| {
                let layout = giscraft_core::layout::PrintLayout::standard(None);
                let composed =
                    giscraft_core::layout::compose(&img, rendered_view, &layout, &legend)
                        .map_err(|e| e.to_string())?;
                let png = composed.to_png().map_err(|e| e.to_string())?;
                std::fs::write(&path, &png).map_err(|e| format!("{}: {e}", path.display()))?;
                let failed = if stats.tiles_failed > 0 {
                    format!(", {} tiles failed (offline?)", stats.tiles_failed)
                } else {
                    String::new()
                };
                Ok(format!(
                    "exported {} ({} features, {} tiles{failed})",
                    path.display(),
                    stats.features_drawn,
                    stats.tiles_drawn
                ))
            });
            let _ = tx.send(out.unwrap_or_else(|e| format!("export failed: {e}")));
        });
    }

    /// Log the export result when the worker is done.
    pub(crate) fn poll_export(&mut self) {
        let msg = match &self.export_rx {
            Some(rx) => match rx.try_recv() {
                Ok(m) => Some(m),
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    Some("export worker stopped without a result".to_string())
                }
            },
            None => return,
        };
        self.export_rx = None;
        if let Some(m) = msg {
            self.push_log(m);
        }
    }
}

/// What a file dropped on the window does, by extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DropAction {
    ImportGeoJson,
    ImportCsv,
    /// GPX or KML.
    ImportOther,
    /// OSM extract: opens the import dialog (it needs a tag filter).
    OsmPbf,
    /// Offline MBTiles raster tile archive.
    MbTiles,
    /// OGC GeoPackage vector archive.
    Gpkg,
    /// Excel spreadsheet (.xlsx) with lat/lng columns.
    Xlsx,
    /// Geotagged JPEG photo (EXIF GPS).
    Photo,
    OpenProject,
    Unsupported,
}

pub(crate) fn drop_action(path: &Path) -> DropAction {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_lowercase)
        .unwrap_or_default();
    match ext.as_str() {
        "geojson" | "json" => DropAction::ImportGeoJson,
        "csv" | "txt" => DropAction::ImportCsv,
        "gpx" | "kml" => DropAction::ImportOther,
        "db" | "giscraft" => DropAction::OpenProject,
        "pbf" => DropAction::OsmPbf,
        "mbtiles" => DropAction::MbTiles,
        "gpkg" => DropAction::Gpkg,
        "xlsx" => DropAction::Xlsx,
        "jpg" | "jpeg" => DropAction::Photo,
        _ => DropAction::Unsupported,
    }
}

impl GisCraftApp {
    /// Files dropped on the window: layers are imported, a project file opens
    /// (several projects in one drop: the last one wins, the rest are logged).
    pub(crate) fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        if !dropped.is_empty() {
            self.show_start = false;
            self.open_files(dropped);
        }
    }

    /// Open files by what they are, dropped or picked.
    pub(crate) fn open_files(&mut self, paths: Vec<PathBuf>) {
        let mut project = None;
        for path in paths {
            match drop_action(&path) {
                DropAction::ImportGeoJson => self.import_geojson_file(&path),
                DropAction::ImportCsv => self.import_csv_file(&path),
                DropAction::ImportOther => self.import_file(&path, None),
                DropAction::OsmPbf => {
                    self.dialog = crate::dialogs::Dialog::PbfImport {
                        path: path.to_string_lossy().to_string(),
                        filter: "amenity=pharmacy".to_string(),
                        nodes_only: false,
                        view_only: true,
                    };
                }
                DropAction::MbTiles => self.add_mbtiles_file(&path),
                DropAction::Gpkg => self.import_gpkg_file(&path),
                DropAction::Xlsx => self.import_xlsx_file(&path),
                DropAction::Photo => self.import_photos_path(&path),
                DropAction::OpenProject => {
                    if let Some(prev) = project.replace(path) {
                        self.push_log(format!("{} skipped: one project at a time", prev.display()));
                    }
                }
                DropAction::Unsupported => self.push_log(format!(
                    "not opened: {} (drop GeoJSON, CSV, GPX, KML, .mbtiles, .jpg, .osm.pbf or a .db project)",
                    path.display()
                )),
            }
        }
        if let Some(p) = project {
            self.open_project_path(&p);
        }
    }

    /// While files hover over the window, say what a drop will do.
    pub(crate) fn drop_hint(&self, ctx: &egui::Context) {
        let hovering: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .hovered_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if hovering.is_empty() {
            return;
        }
        let text = if hovering
            .iter()
            .all(|p| drop_action(p) == DropAction::Unsupported)
        {
            crate::tr("GISCraft opens GeoJSON, CSV, GPX, KML and .db projects").to_string()
        } else {
            crate::trf(
                "Drop to import {n} file(s)",
                &[("n", hovering.len().to_string().as_str())],
            )
        };
        egui::Area::new(egui::Id::unique("giscraft_drop_hint"))
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .inner_margin(egui::Margin::symmetric(24, 18))
                    .corner_radius(egui::CornerRadius::same(10))
                    .stroke(egui::Stroke::new(2.0, ui.visuals().selection.bg_fill))
                    .show(ui, |ui| {
                        ui.heading(text);
                    });
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("gis-project-{tag}-{}", std::process::id()))
    }

    #[test]
    fn drops_go_where_their_extension_says() {
        assert_eq!(
            drop_action(Path::new("a/B.GeoJSON")),
            DropAction::ImportGeoJson
        );
        assert_eq!(drop_action(Path::new("x.json")), DropAction::ImportGeoJson);
        assert_eq!(drop_action(Path::new("c.CSV")), DropAction::ImportCsv);
        assert_eq!(drop_action(Path::new("wien.db")), DropAction::OpenProject);
        assert_eq!(drop_action(Path::new("ride.GPX")), DropAction::ImportOther);
        assert_eq!(
            drop_action(Path::new("places.kml")),
            DropAction::ImportOther
        );
        assert_eq!(
            drop_action(Path::new("austria-latest.osm.pbf")),
            DropAction::OsmPbf
        );
        assert_eq!(
            drop_action(Path::new("vienna.mbtiles")),
            DropAction::MbTiles
        );
        assert_eq!(drop_action(Path::new("vienna.gpkg")), DropAction::Gpkg);
        assert_eq!(drop_action(Path::new("pois.xlsx")), DropAction::Xlsx);
        assert_eq!(drop_action(Path::new("IMG_001.JPG")), DropAction::Photo);
        assert_eq!(drop_action(Path::new("photo.png")), DropAction::Unsupported);
        assert_eq!(drop_action(Path::new("noext")), DropAction::Unsupported);
    }

    #[test]
    fn recent_list_dedupes_caps_and_round_trips() {
        let mut list = Vec::new();
        for i in 0..12 {
            push_recent(&mut list, &format!("C:\\p\\{i}.db"));
        }
        push_recent(&mut list, "c:/P/5.db");
        assert_eq!(list.len(), MAX_RECENT);
        assert_eq!(list[0], "c:/P/5.db", "re-opened project moves to the front");
        assert_eq!(
            list.iter().filter(|p| same_path(p, "C:\\p\\5.db")).count(),
            1
        );
        let f = temp("recent.json");
        assert!(save_recent(&f, &list).is_ok());
        assert_eq!(load_recent(&f), list);
        assert!(std::fs::write(&f, "not json").is_ok());
        assert!(load_recent(&f).is_empty(), "damaged file is an empty list");
        let _ = std::fs::remove_file(&f);
    }

    #[test]
    fn an_earlier_project_is_offered_once_and_opens() {
        let old = temp("earlier.db");
        let path = old.to_string_lossy().to_string();
        assert!(store::open_at(Some(&path))
            .and_then(|c| seed_basemap(&c))
            .is_ok());
        let mut app = crate::tests::test_app(Vec::new(), true);
        app.offer_earlier_projects(std::slice::from_ref(&old));
        assert_eq!(app.earlier_project.as_deref(), Some(path.as_str()));
        assert!(app.show_start && app.recent.contains(&path));
        assert_ne!(app.db_path, path, "opened only when the user says so");
        // Known from the recent list: not announced again.
        app.earlier_project = None;
        app.offer_earlier_projects(std::slice::from_ref(&old));
        assert_eq!(app.earlier_project, None);
        let _ = std::fs::remove_file(&old);
    }

    #[test]
    fn only_giscraft_projects_are_opened() {
        let text = temp("text.db");
        assert!(std::fs::write(&text, "hello").is_ok());
        assert!(check_project_file(&text).is_err(), "not SQLite");
        let foreign = temp("foreign.db");
        let made = store::Connection::open(&foreign)
            .and_then(|c| c.execute("CREATE TABLE notes (x TEXT)", []));
        assert!(made.is_ok());
        let e = check_project_file(&foreign).err().unwrap_or_default();
        assert!(e.contains("not a GISCraft project"), "{e}");
        let ours = temp("ours.db");
        let seeded = store::open_at(Some(&ours.to_string_lossy()))
            .map_err(|e| e.to_string())
            .and_then(|c| seed_basemap(&c).map_err(|e| e.to_string()));
        assert!(seeded.is_ok());
        assert!(check_project_file(&ours).is_ok());
        assert!(check_project_file(&temp("missing.db")).is_err());
        for f in [text, foreign, ours] {
            let _ = std::fs::remove_file(f);
        }
    }
}
