//! Tools that close the gap between the desktop app and the CLI/MCP: map export,
//! Find places, layer visibility and the first-run setup (show, check, set).
//! Every tool returns a JSON value; failures carry `error` and `op`, which the
//! MCP layer turns into `isError` and the CLI into exit code 1.
use crate::{ingest_hits, run};
use giscraft_core::{geo, places, render, setup, tiles, Command};
use giscraft_store as store;
use serde_json::{json, Value};

/// True when the caller named the layer id.
fn named(id: Option<&str>) -> bool {
    id.is_some_and(|s| !s.trim().is_empty())
}

fn fail(op: &str, e: impl std::fmt::Display) -> Value {
    json!({"error": e.to_string(), "op": op})
}

// ---------------------------------------------------------------- mbtiles.add

/// Inspect an offline MBTiles archive and add it as a visible raster basemap
/// layer (`source = "xyz:mbtiles://<abs_path>"`) in the SQLite project DB.
pub fn mbtiles_add(db: Option<&str>, path: &str, layer_id: Option<&str>) -> Value {
    let op = "mbtiles.add";
    if path.trim().is_empty() {
        return fail(op, "invalid input: path must not be empty");
    }
    let target = std::path::Path::new(path.trim());
    let meta = match giscraft_core::mbtiles::inspect(target) {
        Ok(m) => m,
        Err(e) => return fail(op, e),
    };
    let abs = std::path::absolute(target).unwrap_or_else(|_| target.to_path_buf());
    let conn = match store::open_at(db) {
        Ok(c) => c,
        Err(e) => return fail(op, e),
    };
    let stem = target
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("mbtiles");
    let lid = layer_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            let s: String = stem
                .chars()
                .map(|c| {
                    if c.is_alphanumeric() {
                        c.to_ascii_lowercase()
                    } else {
                        '-'
                    }
                })
                .collect::<String>()
                .trim_matches('-')
                .to_string();
            if s.is_empty() {
                "mbtiles-basemap".to_string()
            } else {
                s
            }
        });
    let display_name = meta
        .name
        .clone()
        .unwrap_or_else(|| format!("MBTiles: {stem}"));
    let source = format!("xyz:mbtiles://{}", abs.display());
    let layer = store::StoredLayer::new(
        lid.clone(),
        display_name,
        Some(source.clone()),
        Some("raster".to_string()),
        Some("EPSG:3857".to_string()),
    );
    let saved = match store::save_layer(&conn, &layer, &[], named(layer_id)) {
        Ok(s) => s,
        Err(e) => return fail(op, e),
    };
    json!({
        "layer": saved.id,
        "source": source,
        "meta": meta,
    })
}

// ---------------------------------------------------------------- processing.hillshade

/// Render an Esri ASCII Grid (`.asc`) DEM to a 2D hillshade + valley-haze RGBA PNG.
#[allow(clippy::too_many_arguments)]
pub fn processing_hillshade(
    dem_path: &str,
    out_path: Option<&str>,
    azimuth_deg: Option<f64>,
    altitude_deg: Option<f64>,
    z_factor: Option<f64>,
    haze_strength: Option<f32>,
) -> Value {
    let op = "processing.hillshade";
    if dem_path.trim().is_empty() {
        return fail(op, "invalid input: dem path must not be empty");
    }
    let text = match std::fs::read_to_string(dem_path.trim()) {
        Ok(t) => t,
        Err(e) => return fail(op, format!("read DEM {}: {e}", dem_path.trim())),
    };
    let grid = match giscraft_core::hillshade::DemGrid::parse_esri_ascii(&text) {
        Ok(g) => g,
        Err(e) => return fail(op, e),
    };
    let mut cfg = giscraft_core::hillshade::HillshadeConfig::default();
    if let Some(a) = azimuth_deg {
        cfg.azimuth_deg = a;
    }
    if let Some(a) = altitude_deg {
        cfg.altitude_deg = a;
    }
    if let Some(z) = z_factor {
        cfg.z_factor = z;
    }
    if let Some(h) = haze_strength {
        cfg.haze_strength = h;
    }
    let (raster, stats) = match giscraft_core::hillshade::render_hillshade(&grid, &cfg) {
        Ok(r) => r,
        Err(e) => return fail(op, e),
    };
    let png = match raster.to_png() {
        Ok(p) => p,
        Err(e) => return fail(op, e),
    };
    let out = match out_path.map(str::trim).filter(|p| !p.is_empty()) {
        Some(p) => std::path::PathBuf::from(p),
        None => {
            let secs = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            std::env::temp_dir().join(format!("giscraft-hillshade-{secs}.png"))
        }
    };
    if out
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_lowercase)
        != Some("png".to_string())
    {
        return fail(op, "invalid input: output path must end in .png");
    }
    if let Err(e) = std::fs::write(&out, &png) {
        return fail(op, format!("writing {}: {e}", out.display()));
    }
    json!({
        "path": std::path::absolute(&out).unwrap_or(out).display().to_string(),
        "bytes": png.len(),
        "stats": stats,
        "config": cfg,
    })
}

/// Sample a DEM elevation profile across an Esri ASCII (`.asc`) grid and
/// optionally render a dark-slate alpine profile chart PNG.
#[allow(clippy::too_many_arguments)]
pub fn processing_profile(
    dem_path: &str,
    out_path: Option<&str>,
    start: (f64, f64),
    end: (f64, f64),
    samples: usize,
    title: Option<&str>,
) -> Value {
    let op = "processing.profile";
    if dem_path.trim().is_empty() {
        return fail(op, "invalid input: dem path must not be empty");
    }
    let text = match std::fs::read_to_string(dem_path.trim()) {
        Ok(t) => t,
        Err(e) => return fail(op, format!("read DEM {}: {e}", dem_path.trim())),
    };
    let grid = match giscraft_core::hillshade::DemGrid::parse_esri_ascii(&text) {
        Ok(g) => g,
        Err(e) => return fail(op, e),
    };
    let profile = match giscraft_core::hillshade::sample_profile(&grid, start, end, samples) {
        Ok(p) => p,
        Err(e) => return fail(op, e),
    };
    let chart_path = if let Some(p) = out_path.map(str::trim).filter(|s| !s.is_empty()) {
        let out = std::path::PathBuf::from(p);
        if out
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_lowercase)
            != Some("png".to_string())
        {
            return fail(op, "invalid input: output path must end in .png");
        }
        let png = match giscraft_core::hillshade::render_profile_png(&profile, 720, 320, title) {
            Ok(bytes) => bytes,
            Err(e) => return fail(op, e),
        };
        if let Err(e) = std::fs::write(&out, &png) {
            return fail(op, format!("writing {}: {e}", out.display()));
        }
        Some(
            std::path::absolute(&out)
                .unwrap_or(out)
                .display()
                .to_string(),
        )
    } else {
        None
    };
    json!({
        "samples": profile.points.len(),
        "total_distance_m": profile.total_distance_m,
        "min_elev_m": profile.min_elev_m,
        "max_elev_m": profile.max_elev_m,
        "gain_m": profile.gain_m,
        "loss_m": profile.loss_m,
        "chart_path": chart_path,
        "points": profile.points,
    })
}

// ---------------------------------------------------------------- photos.import

/// Scan a JPEG file or folder of JPEGs for EXIF GPS metadata and persist
/// geotagged photos as a point layer in the SQLite project DB.
pub fn photos_import(db: Option<&str>, path: &str, layer_id: Option<&str>) -> Value {
    let op = "photos.import";
    if path.trim().is_empty() {
        return fail(op, "invalid input: path must not be empty");
    }
    let target = std::path::Path::new(path.trim());
    let report = match giscraft_core::photos::scan_path(target, giscraft_core::photos::MAX_PHOTOS) {
        Ok(r) => r,
        Err(e) => return fail(op, e),
    };
    if report.photos.is_empty() {
        return fail(
            op,
            format!(
                "no geotagged JPEG photos found in {} (scanned {}, skipped_no_gps {}, skipped_other {})",
                target.display(),
                report.scanned,
                report.skipped_no_gps,
                report.skipped_other
            ),
        );
    }
    let conn = match store::open_at(db) {
        Ok(c) => c,
        Err(e) => return fail(op, e),
    };
    let stem = target
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("photos");
    let lid = layer_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            let s: String = stem
                .chars()
                .map(|c| {
                    if c.is_alphanumeric() {
                        c.to_ascii_lowercase()
                    } else {
                        '-'
                    }
                })
                .collect::<String>()
                .trim_matches('-')
                .to_string();
            if s.is_empty() {
                "photos".to_string()
            } else {
                s
            }
        });
    let layer = store::StoredLayer::new(
        lid.clone(),
        format!("Photos: {stem}"),
        Some("photos:exif".to_string()),
        Some("point".to_string()),
        None,
    );
    let feats: Vec<store::StoredFeature> = report
        .photos
        .iter()
        .map(|p| {
            let mut props = serde_json::Map::new();
            props.insert("path".to_string(), json!(p.path));
            if let Some(a) = p.altitude_m {
                props.insert("altitude_m".to_string(), json!(a));
            }
            if let Some(h) = p.heading_deg {
                props.insert("heading_deg".to_string(), json!(h));
            }
            if let Some(t) = &p.taken_at {
                props.insert("taken_at".to_string(), json!(t));
            }
            if let Some(c) = &p.camera {
                props.insert("camera".to_string(), json!(c));
            }
            store::StoredFeature {
                layer_id: lid.clone(),
                name: p.filename.clone(),
                kind: "photo".to_string(),
                lng: p.lng,
                lat: p.lat,
                geom_json: None,
                props: Some(Value::Object(props).to_string()),
            }
        })
        .collect();
    match store::save_layer(&conn, &layer, &feats, named(layer_id)) {
        Ok(s) => json!({
            "layer": s.id,
            "ingested": s.stored,
            "scanned": report.scanned,
            "skipped_no_gps": report.skipped_no_gps,
            "skipped_other": report.skipped_other,
        }),
        Err(e) => fail(op, e),
    }
}

// ---------------------------------------------------------------- project.context

/// Read, update, or clear the project's saved spatial context (CRS + active bbox).
pub fn project_context(
    db: Option<&str>,
    crs: Option<&str>,
    south: Option<f64>,
    west: Option<f64>,
    north: Option<f64>,
    east: Option<f64>,
    clear: bool,
) -> Value {
    let op = "project.context";
    let conn = match store::open_at(db) {
        Ok(c) => c,
        Err(e) => return fail(op, e),
    };
    if clear {
        if let Err(e) = store::clear_project_context(&conn) {
            return fail(op, e);
        }
        return json!({"cleared": true, "context": store::ProjectContext::default()});
    }
    let has_write =
        crs.is_some() || south.is_some() || west.is_some() || north.is_some() || east.is_some();
    if !has_write {
        return match store::get_project_context(&conn) {
            Ok(ctx) => json!({"context": ctx}),
            Err(e) => fail(op, e),
        };
    }
    let mut ctx = match store::get_project_context(&conn) {
        Ok(c) => c,
        Err(e) => return fail(op, e),
    };
    if let Some(c) = crs {
        ctx.crs = Some(c.trim().to_string());
    }
    if south.is_some() || west.is_some() || north.is_some() || east.is_some() {
        ctx.south = south;
        ctx.west = west;
        ctx.north = north;
        ctx.east = east;
    }
    if let Err(e) = store::set_project_context(&conn, &ctx) {
        return fail(op, e);
    }
    json!({"updated": true, "context": ctx})
}

/// Inherit the project's stored bounding box when the caller supplied none.
pub fn inherit_bbox(
    db: Option<&str>,
    south: Option<f64>,
    west: Option<f64>,
    north: Option<f64>,
    east: Option<f64>,
) -> (Option<f64>, Option<f64>, Option<f64>, Option<f64>) {
    if south.is_some() || west.is_some() || north.is_some() || east.is_some() {
        return (south, west, north, east);
    }
    let stored = store::open_at(db)
        .ok()
        .and_then(|c| store::get_project_context(&c).ok())
        .and_then(|ctx| ctx.bbox());
    match stored {
        Some((s, w, n, e)) => (Some(s), Some(w), Some(n), Some(e)),
        None => (None, None, None, None),
    }
}

// ---------------------------------------------------------------- export.png

/// Render the visible layers of the project to a PNG file (test shorthand).
#[cfg(test)]
pub fn export_png(
    db: Option<&str>,
    path: Option<&str>,
    width: u32,
    height: u32,
    with_tiles: bool,
    only: Option<&str>,
) -> Value {
    export_png_with_layout(db, path, width, height, with_tiles, only, false, None)
}

/// Same as [`export_png`], with optional cartographic print layout chrome
/// (title banner, scale bar, north arrow, layer legend, OSM attribution).
#[allow(clippy::too_many_arguments)]
pub fn export_png_with_layout(
    db: Option<&str>,
    path: Option<&str>,
    width: u32,
    height: u32,
    with_tiles: bool,
    only: Option<&str>,
    with_layout: bool,
    title: Option<&str>,
) -> Value {
    let op = "export.png";
    let conn = match store::open_at(db) {
        Ok(c) => c,
        Err(e) => return fail(op, e),
    };
    let layers = match store::list_layers(&conn) {
        Ok(l) => l,
        Err(e) => return fail(op, e),
    };
    if let Some(o) = only {
        if !layers.iter().any(|l| l.id == o) {
            return fail(op, format!("invalid input: no layer with id '{o}'"));
        }
    }
    let feats = match store::list_features_all(&conn, None) {
        Ok(f) => f,
        Err(e) => return fail(op, e),
    };
    let styles: Vec<render::LayerStyle> = layers
        .iter()
        .map(|l| {
            render::LayerStyle::new(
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
    // Basemap: the first visible raster layer with a usable template, else the default.
    let template = layers
        .iter()
        .filter(|l| l.visible && l.geom_type == "raster")
        .filter_map(|l| l.source.strip_prefix("xyz:"))
        .find(|t| tiles::is_usable_template(t))
        .map(str::to_string)
        .unwrap_or_else(tiles::tile_url_template);
    let class_in: Vec<(&str, Option<&str>)> = feats
        .iter()
        .map(|f| (f.layer_id.as_str(), f.props.as_deref()))
        .collect();
    let layer_in: Vec<(&str, &str, (u8, u8, u8))> = layers
        .iter()
        .map(|l| {
            (
                l.id.as_str(),
                l.classify.as_str(),
                tiles::parse_layer_color(&l.color)
                    .ok()
                    .flatten()
                    .unwrap_or_else(|| tiles::layer_color(&l.id)),
            )
        })
        .collect();
    let (class_colors, _) = giscraft_core::classify::feature_colors(&class_in, &layer_in);
    let draw: Vec<render::Feature<'_>> = feats
        .iter()
        .zip(&class_colors)
        .map(|(f, c)| render::Feature {
            layer_id: &f.layer_id,
            lng: f.lng,
            lat: f.lat,
            geom_json: f.geom_json.as_deref(),
            color: *c,
        })
        .collect();
    let rendered = render::render(
        &draw,
        &styles,
        width,
        height,
        None,
        only,
        with_tiles.then_some(template.as_str()),
    );
    let (mut img, view, stats) = match rendered {
        Ok(r) => r,
        Err(e) => return fail(op, e),
    };
    let use_layout = with_layout || title.is_some_and(|t| !t.trim().is_empty());
    if use_layout {
        let legend: Vec<giscraft_core::layout::LegendItem> = layers
            .iter()
            .filter(|l| {
                l.visible && l.geom_type != "raster" && only.is_none_or(|o| o == l.id.as_str())
            })
            .map(|l| {
                let color = tiles::parse_layer_color(&l.color)
                    .ok()
                    .flatten()
                    .unwrap_or_else(|| tiles::layer_color(&l.id));
                let count = feats.iter().filter(|f| f.layer_id == l.id).count();
                giscraft_core::layout::LegendItem {
                    label: l.name.clone(),
                    color,
                    count,
                }
            })
            .filter(|item| item.count > 0)
            .collect();
        let cfg = giscraft_core::layout::PrintLayout::standard(title.map(str::to_string));
        img = match giscraft_core::layout::compose(&img, view, &cfg, &legend) {
            Ok(composed) => composed,
            Err(e) => return fail(op, e),
        };
    }
    let png = match img.to_png() {
        Ok(p) => p,
        Err(e) => return fail(op, e),
    };
    let out = match path.map(str::trim).filter(|p| !p.is_empty()) {
        Some(p) => std::path::PathBuf::from(p),
        None => {
            let secs = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            std::env::temp_dir().join(format!("giscraft-export-{secs}.png"))
        }
    };
    if out
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_lowercase)
        != Some("png".to_string())
    {
        return fail(op, "invalid input: path must end in .png");
    }
    if let Err(e) = std::fs::write(&out, &png) {
        return fail(op, format!("writing {}: {e}", out.display()));
    }
    let mut res = json!({
        "path": std::path::absolute(&out).unwrap_or(out).display().to_string(),
        "bytes": png.len(),
        "width": img.width,
        "height": img.height,
        "layout": use_layout,
        "view": {"lng": view.lng, "lat": view.lat, "zoom": view.zoom},
        "features_drawn": stats.features_drawn,
        "tiles_drawn": stats.tiles_drawn,
        "tiles_failed": stats.tiles_failed,
    });
    if with_tiles && stats.tiles_failed > 0 {
        res["note"] = json!(format!(
            "{} basemap tiles could not be loaded and are dark in the image",
            stats.tiles_failed
        ));
    }
    res
}

// ---------------------------------------------------------------- places

/// The plain-language categories Find places offers.
pub fn places_categories() -> Value {
    let cats: Vec<Value> = places::PLACE_CATEGORIES
        .iter()
        .map(|c| json!({"label": c.label, "group": c.group, "tag": format!("{}={}", c.key, c.value)}))
        .collect();
    json!({"count": cats.len(), "categories": cats})
}

/// Where to search: an explicit box, or a radius around a point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Area {
    Bbox {
        south: f64,
        west: f64,
        north: f64,
        east: f64,
    },
    Near {
        lat: f64,
        lng: f64,
        radius_m: f64,
    },
}

pub const MAX_RADIUS_M: f64 = 5000.0;

/// The bounding box for an area (radius boxes are approximate, fine for search).
pub fn area_bbox(area: Area) -> Result<geo::Bbox, String> {
    match area {
        Area::Bbox {
            south,
            west,
            north,
            east,
        } => geo::Bbox::new(west, south, east, north).map_err(|e| e.to_string()),
        Area::Near { lat, lng, radius_m } => {
            if !(50.0..=MAX_RADIUS_M).contains(&radius_m) {
                return Err(format!(
                    "invalid input: radius_m must be 50..{MAX_RADIUS_M}"
                ));
            }
            geo::LonLat::new(lng, lat).map_err(|e| e.to_string())?;
            let dlat = radius_m / 111_320.0;
            let dlng = radius_m / (111_320.0 * lat.to_radians().cos().max(0.01));
            geo::Bbox::new(lng - dlng, lat - dlat, lng + dlng, lat + dlat)
                .map_err(|e| e.to_string())
        }
    }
}

/// Search one category in an area. With `ingest`, the results become (or
/// replace) the layer `places-<value>` named by the category label, as in the app.
pub fn places_find(db: Option<&str>, category: &str, area: Area, ingest: bool) -> Value {
    let op = "places.find";
    let Some(c) = places::category(category) else {
        return fail(
            op,
            format!("invalid input: unknown category '{category}'; see places.categories"),
        );
    };
    let bbox = match area_bbox(area) {
        Ok(b) => b,
        Err(e) => return fail(op, e),
    };
    let out = run(Command::OverpassQuery {
        key: c.key.to_string(),
        value: c.value.to_string(),
        south: Some(bbox.min_lat),
        west: Some(bbox.min_lng),
        north: Some(bbox.max_lat),
        east: Some(bbox.max_lng),
        live: true,
    });
    if let Some(e) = out.get("error") {
        return json!({"error": e, "op": op});
    }
    let mut hits = out.get("hits").cloned().unwrap_or(Value::Null);
    let capped = hits
        .as_array()
        .is_some_and(|a| a.len() >= places::MAX_RESULTS);
    let from = match area {
        Area::Near { lat, lng, .. } => (lng, lat),
        Area::Bbox { .. } => (
            (bbox.min_lng + bbox.max_lng) / 2.0,
            (bbox.min_lat + bbox.max_lat) / 2.0,
        ),
    };
    let mut rows: Vec<(f64, Value)> = hits
        .as_array()
        .map(|a| a.as_slice())
        .unwrap_or_default()
        .iter()
        .filter_map(|h| {
            let lng = h.get("lng")?.as_f64()?;
            let lat = h.get("lat")?.as_f64()?;
            let d = places::distance_m(from, lng, lat)?;
            let name = h.get("name").and_then(Value::as_str).unwrap_or("");
            Some((
                d,
                json!({"name": name, "distance_m": d.round(), "distance": places::human_distance(d), "lat": lat, "lng": lng}),
            ))
        })
        .collect();
    if let Area::Near { radius_m, .. } = area {
        rows.retain(|(d, _)| *d <= radius_m);
        // The lookup asks for a box; the corners are farther away.
        if let Some(a) = hits.as_array_mut() {
            a.retain(|h| {
                let at = |k: &str| h.get(k).and_then(Value::as_f64);
                at("lng")
                    .zip(at("lat"))
                    .and_then(|(lng, lat)| places::distance_m(from, lng, lat))
                    .is_some_and(|d| d <= radius_m)
            });
        }
    }
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    let count = rows.len();
    let mut res = json!({
        "category": c.label,
        "tag": format!("{}={}", c.key, c.value),
        "count": count,
        "capped": capped,
        "distances_from": {"lng": from.0, "lat": from.1},
        "nearest": rows.into_iter().take(20).map(|(_, v)| v).collect::<Vec<_>>(),
    });
    if ingest {
        let layer = places::layer_id(&c);
        res["ingest"] = ingest_hits(db, &layer, c.label, "places", "point", &hits, op);
    }
    res
}

// ---------------------------------------------------------------- visibility

/// Show or hide one layer, or every layer with id "all".
pub fn layer_visible(db: Option<&str>, id: &str, visible: bool) -> Value {
    let op = "layer.visible";
    let id = id.trim();
    if id.is_empty() {
        return fail(op, "invalid input: id must not be empty (or 'all')");
    }
    let conn = match store::open_at(db) {
        Ok(c) => c,
        Err(e) => return fail(op, e),
    };
    let ids: Vec<String> = if id == "all" {
        match store::list_layers(&conn) {
            Ok(l) => l.into_iter().map(|l| l.id).collect(),
            Err(e) => return fail(op, e),
        }
    } else {
        vec![id.to_string()]
    };
    let mut changed = Vec::new();
    for lid in &ids {
        match store::set_visible(&conn, lid, visible) {
            Ok(true) => changed.push(lid.clone()),
            Ok(false) => return fail(op, format!("invalid input: no layer with id '{lid}'")),
            Err(e) => return fail(op, e),
        }
    }
    json!({"visible": visible, "layers": changed})
}

/// Set a layer's point size, line width and/or opacity (the rest stays), or
/// `reset` to the default look. Returns the style before and after.
/// Write layer `id` as GeoJSON at `path`, in `crs` (EPSG; default WGS84).
pub fn layer_export(db: Option<&str>, id: &str, path: &str, crs: Option<&str>) -> Value {
    let op = "layer.export";
    let (id, path) = (id.trim(), path.trim());
    if id.is_empty() || path.is_empty() {
        return fail(op, "invalid input: id and path are required");
    }
    let lower = path.to_lowercase();
    if !(lower.ends_with(".geojson") || lower.ends_with(".json")) {
        return fail(op, "invalid input: path must end in .geojson or .json");
    }
    let to = match crs.map(str::trim).filter(|c| !c.is_empty()) {
        Some(c) => match giscraft_core::crs::parse_code(c) {
            Ok(code) => code,
            Err(e) => return fail(op, e),
        },
        None => giscraft_core::crs::WGS84,
    };
    let conn = match store::open_at(db) {
        Ok(c) => c,
        Err(e) => return fail(op, e),
    };
    match store::list_layers(&conn) {
        Ok(l) if l.iter().any(|l| l.id == id) => {}
        Ok(_) => return fail(op, format!("invalid input: no layer with id '{id}'")),
        Err(e) => return fail(op, e),
    }
    let feats = match store::list_features_all(&conn, Some(id)) {
        Ok(f) => f,
        Err(e) => return fail(op, e),
    };
    let rows: Vec<giscraft_core::import::ExportRow<'_>> = feats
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
        .collect();
    let text = match giscraft_core::formats::export_geojson_crs(&rows, to) {
        Ok(t) => t,
        Err(e) => return fail(op, e),
    };
    match std::fs::write(path, &text) {
        Ok(()) => {
            json!({"id": id, "path": path, "features": rows.len(), "crs": format!("EPSG:{to}"),
            "crs_name": giscraft_core::crs::name(to), "bytes": text.len()})
        }
        Err(e) => fail(op, format!("{path}: {e}")),
    }
}

/// Export one stored layer to a WGS84 GPX 1.1 file (`<wpt>` and `<trk>`).
pub fn export_gpx(db: Option<&str>, id: &str, path: &str) -> Value {
    let op = "export.gpx";
    let id = id.trim();
    if id.is_empty() {
        return fail(op, "invalid input: id must not be empty");
    }
    let path = path.trim();
    if path.is_empty() {
        return fail(op, "invalid input: path must not be empty");
    }
    let conn = match store::open_at(db) {
        Ok(c) => c,
        Err(e) => return fail(op, e),
    };
    match store::list_layers(&conn) {
        Ok(l) if l.iter().any(|l| l.id == id) => {}
        Ok(_) => return fail(op, format!("invalid input: no layer with id '{id}'")),
        Err(e) => return fail(op, e),
    }
    let feats = match store::list_features_all(&conn, Some(id)) {
        Ok(f) => f,
        Err(e) => return fail(op, e),
    };
    let rows: Vec<giscraft_core::import::ExportRow<'_>> = feats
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
        .collect();
    let text = match giscraft_core::formats::export_gpx(&rows, "giscraft") {
        Ok(t) => t,
        Err(e) => return fail(op, e),
    };
    match std::fs::write(path, &text) {
        Ok(()) => json!({
            "id": id,
            "path": path,
            "features": rows.len(),
            "format": "gpx",
            "note": giscraft_core::formats::gpx_loss(&rows),
            "bytes": text.len(),
        }),
        Err(e) => fail(op, format!("{path}: {e}")),
    }
}

/// Import a feature table from an OGC GeoPackage (`.gpkg`) into the project DB.
pub fn gpkg_import(
    db: Option<&str>,
    path: &str,
    table: Option<&str>,
    layer_id: Option<&str>,
) -> Value {
    let op = "gpkg.import";
    let p = path.trim();
    if p.is_empty() {
        return fail(op, "invalid input: path must not be empty");
    }
    let (info, parsed) = match giscraft_core::gpkg::read_gpkg_report(
        std::path::Path::new(p),
        table,
        giscraft_core::gpkg::MAX_GPKG_FEATURES,
    ) {
        Ok(r) => r,
        Err(e) => return fail(op, e),
    };
    let id = layer_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            let s: String = info
                .table_name
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() {
                        c.to_ascii_lowercase()
                    } else {
                        '-'
                    }
                })
                .collect();
            if s.is_empty() {
                "gpkg-layer".to_string()
            } else {
                s
            }
        });
    let feats = &parsed.features;
    let geom_type = giscraft_core::formats::geom_type_of(feats);
    let conn = match store::open_at(db) {
        Ok(c) => c,
        Err(e) => return fail(op, e),
    };
    let layer = store::StoredLayer::new(
        id.clone(),
        info.table_name.clone(),
        Some(format!("gpkg:{p}")),
        Some(geom_type.to_string()),
        Some("EPSG:4326".to_string()),
    );
    let stored: Vec<store::StoredFeature> = feats
        .iter()
        .map(|f| store::StoredFeature {
            layer_id: id.clone(),
            name: f.name.clone(),
            kind: f.kind.clone(),
            lng: f.lng,
            lat: f.lat,
            geom_json: f.geom_json.clone(),
            props: f.props.clone(),
        })
        .collect();
    let saved = match store::save_layer(&conn, &layer, &stored, named(layer_id)) {
        Ok(s) => s,
        Err(e) => return fail(op, e),
    };
    json!({
        "layer_id": saved.id,
        "notes": parsed.notes,
        "table": info.table_name,
        "srs_id": info.srs_id,
        "geom_type": geom_type,
        "features": saved.stored,
    })
}

/// Export one stored layer to an OGC GeoPackage (`.gpkg`) file.
pub fn gpkg_export(db: Option<&str>, id: &str, path: &str, table: Option<&str>) -> Value {
    let op = "gpkg.export";
    let id = id.trim();
    let p = path.trim();
    if id.is_empty() || p.is_empty() {
        return fail(op, "invalid input: id and path must not be empty");
    }
    let conn = match store::open_at(db) {
        Ok(c) => c,
        Err(e) => return fail(op, e),
    };
    match store::list_layers(&conn) {
        Ok(l) if l.iter().any(|l| l.id == id) => {}
        Ok(_) => return fail(op, format!("invalid input: no layer with id '{id}'")),
        Err(e) => return fail(op, e),
    }
    let feats = match store::list_features_all(&conn, Some(id)) {
        Ok(f) => f,
        Err(e) => return fail(op, e),
    };
    let rows: Vec<giscraft_core::import::ExportRow<'_>> = feats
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
        .collect();
    let tbl = table.map(str::trim).filter(|s| !s.is_empty()).unwrap_or(id);
    match giscraft_core::gpkg::write_gpkg(std::path::Path::new(p), tbl, &rows) {
        Ok(n) => json!({
            "id": id,
            "table": tbl,
            "path": p,
            "features": n,
            "format": "gpkg",
        }),
        Err(e) => fail(op, e),
    }
}

/// Import point features from an Excel `.xlsx` spreadsheet into the project DB.
pub fn xlsx_import(
    db: Option<&str>,
    path: &str,
    sheet: Option<usize>,
    crs: Option<&str>,
    layer_id: Option<&str>,
) -> Value {
    let op = "xlsx.import";
    let p = path.trim();
    if p.is_empty() {
        return fail(op, "invalid input: path must not be empty");
    }
    let epsg = match crs.map(str::trim).filter(|s| !s.is_empty()) {
        Some(c) => match giscraft_core::crs::parse_code(c) {
            Ok(code) => Some(code),
            Err(e) => return fail(op, e),
        },
        None => None,
    };
    let parsed = match giscraft_core::xlsx::read_xlsx_report(std::path::Path::new(p), sheet, epsg) {
        Ok(f) => f,
        Err(e) => return fail(op, e),
    };
    let feats = &parsed.features;
    let stem = std::path::Path::new(p)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "spreadsheet".to_string());
    let id = layer_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            let s: String = stem
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() {
                        c.to_ascii_lowercase()
                    } else {
                        '-'
                    }
                })
                .collect();
            if s.is_empty() {
                "xlsx-layer".to_string()
            } else {
                s
            }
        });
    let conn = match store::open_at(db) {
        Ok(c) => c,
        Err(e) => return fail(op, e),
    };
    let layer = store::StoredLayer::new(
        id.clone(),
        stem,
        Some(format!("xlsx:{p}")),
        Some("point".to_string()),
        Some("EPSG:4326".to_string()),
    );
    let stored: Vec<store::StoredFeature> = feats
        .iter()
        .map(|f| store::StoredFeature {
            layer_id: id.clone(),
            name: f.name.clone(),
            kind: f.kind.clone(),
            lng: f.lng,
            lat: f.lat,
            geom_json: f.geom_json.clone(),
            props: f.props.clone(),
        })
        .collect();
    let saved = match store::save_layer(&conn, &layer, &stored, named(layer_id)) {
        Ok(s) => s,
        Err(e) => return fail(op, e),
    };
    json!({
        "layer_id": saved.id,
        "notes": parsed.notes,
        "path": p,
        "features": saved.stored,
        "format": "xlsx",
    })
}

/// Transform points between two EPSG systems.
pub fn crs_transform(from: &str, to: &str, points: &[(f64, f64)]) -> Value {
    let op = "crs.transform";
    let (f, t) = match (
        giscraft_core::crs::parse_code(from),
        giscraft_core::crs::parse_code(to),
    ) {
        (Ok(f), Ok(t)) => (f, t),
        (Err(e), _) | (_, Err(e)) => return fail(op, e),
    };
    let mut pts = points.to_vec();
    match giscraft_core::crs::transform(f, t, &mut pts) {
        Ok(()) => json!({
            "from": format!("EPSG:{f}"), "from_name": giscraft_core::crs::name(f),
            "to": format!("EPSG:{t}"), "to_name": giscraft_core::crs::name(t),
            "points": pts.iter().map(|(x, y)| json!([x, y])).collect::<Vec<_>>(),
        }),
        Err(e) => fail(op, e),
    }
}

/// Classification arguments of `layer.style`.
#[derive(Debug, Default, Clone)]
pub struct ClassifyArgs {
    pub mode: Option<String>,
    pub field: Option<String>,
    pub classes: Option<u64>,
    pub method: Option<String>,
}

pub fn layer_style(
    db: Option<&str>,
    id: &str,
    point_radius: Option<f32>,
    line_width: Option<f32>,
    opacity: Option<f32>,
    reset: bool,
    classify: &ClassifyArgs,
) -> Value {
    let op = "layer.style";
    let id = id.trim();
    if id.is_empty() {
        return fail(op, "invalid input: id must not be empty");
    }
    let class_change = match giscraft_core::classify::from_args(
        classify.mode.as_deref(),
        classify.field.as_deref(),
        classify.classes,
        classify.method.as_deref(),
    ) {
        Ok(c) => c,
        Err(e) => return fail(op, format!("invalid input: {e}")),
    };
    if !reset
        && point_radius.is_none()
        && line_width.is_none()
        && opacity.is_none()
        && class_change.is_none()
    {
        return fail(
            op,
            "invalid input: give point_radius, line_width, opacity, classify_mode or reset",
        );
    }
    let conn = match store::open_at(db) {
        Ok(c) => c,
        Err(e) => return fail(op, e),
    };
    let layer = match store::list_layers(&conn) {
        Ok(l) => match l.into_iter().find(|l| l.id == id) {
            Some(l) => l,
            None => return fail(op, format!("invalid input: no layer with id '{id}'")),
        },
        Err(e) => return fail(op, e),
    };
    let before = layer.symbology;
    let after = if reset {
        store::Symbology::default()
    } else {
        before.with(point_radius, line_width, opacity)
    };
    if let Err(e) = store::set_symbology(&conn, id, &after) {
        return fail(op, e);
    }
    // reset also clears a classification, unless one is given.
    let class_json = match (&class_change, reset) {
        (Some(c), _) => Some(c.as_ref().map(|c| c.to_json()).unwrap_or_default()),
        (None, true) => Some(String::new()),
        (None, false) => None,
    };
    let stored_class = match &class_json {
        Some(j) => match store::set_classify(&conn, id, j) {
            Ok(_) => j.clone(),
            Err(e) => return fail(op, e),
        },
        None => layer.classify.clone(),
    };
    let mut out = json!({"id": id, "before": before, "symbology": after});
    if let Ok(Some(c)) = giscraft_core::classify::Classification::from_json(&stored_class) {
        let feats = store::list_features_all(&conn, Some(id)).unwrap_or_default();
        let props: Vec<Option<&str>> = feats.iter().map(|f| f.props.as_deref()).collect();
        let base = tiles::parse_layer_color(&layer.color)
            .ok()
            .flatten()
            .unwrap_or_else(|| tiles::layer_color(id));
        let r = giscraft_core::classify::classify(&c, &props, base);
        out["classification"] = json!(c);
        out["legend"] = json!(r.legend);
        if let Some(n) = r.note {
            out["note"] = json!(n);
        }
    } else {
        out["classification"] = json!("single");
    }
    out
}

// ---------------------------------------------------------------- setup

/// The saved first-run setup and where it lives.
pub fn setup_show() -> Value {
    let path = setup::setup_path();
    match setup::GisSetup::load(&path) {
        Ok(Some(s)) => json!({"path": path.display().to_string(), "completed": true, "setup": s}),
        Ok(None) => {
            json!({"path": path.display().to_string(), "completed": false, "note": "no setup saved yet; the desktop app opens its wizard on next launch"})
        }
        Err(e) => fail("setup.show", e),
    }
}

/// Real requests to the Photon geocoder, the tile server and each Overpass
/// candidate (or the pinned URL). Nothing is reported as working unless it answered.
pub fn setup_check() -> Value {
    let res = |r: Result<String, giscraft_core::error::GisError>| match r {
        Ok(m) => json!({"ok": true, "detail": m}),
        Err(e) => json!({"ok": false, "detail": e.to_string()}),
    };
    let photon = giscraft_core::geocode::photon_base();
    let template = tiles::tile_url_template();
    let overpass: Vec<Value> = giscraft_core::overpass::candidate_urls()
        .into_iter()
        .map(|u| {
            let r = res(setup::probe_overpass(&u));
            json!({"url": u, "result": r})
        })
        .collect();
    let any_overpass = overpass
        .iter()
        .any(|o| o.pointer("/result/ok").and_then(Value::as_bool) == Some(true));
    json!({
        "photon": {"url": photon, "result": res(setup::probe_photon(&photon))},
        "tiles": {"template": template, "result": res(setup::probe_tiles(&template))},
        "overpass": overpass,
        "overpass_usable": any_overpass,
    })
}

/// Changes to the saved setup. `Some("")` clears a value; None keeps it.
#[derive(Debug, Default, Clone)]
pub struct SetupChange {
    pub project_db: Option<String>,
    pub overpass_url: Option<String>,
    pub photon_url: Option<String>,
    /// City from the offline table or "lat, lng"; "" clears the home view.
    pub home: Option<String>,
    pub home_zoom: Option<f32>,
}

pub fn setup_set(change: &SetupChange) -> Value {
    let op = "setup.set";
    let path = setup::setup_path();
    let mut s = match setup::GisSetup::load(&path) {
        Ok(s) => s.unwrap_or_default(),
        Err(e) => return fail(op, e),
    };
    if let Some(v) = &change.project_db {
        s.project_db = Some(v.clone());
    }
    if let Some(v) = &change.overpass_url {
        s.overpass_url = Some(v.clone());
    }
    if let Some(v) = &change.photon_url {
        s.photon_url = Some(v.clone());
    }
    if let Some(h) = &change.home {
        let h = h.trim();
        if h.is_empty() {
            s.home = None;
        } else {
            let found = match geo::parse_latlng(h) {
                Ok(p) => Some((h.to_string(), p.lat, p.lng)),
                Err(_) => giscraft_core::geocode::city_lookup(h)
                    .map(|(n, lat, lng)| (n.to_string(), lat, lng)),
            };
            let Some((name, lat, lng)) = found else {
                return fail(
                    op,
                    format!("invalid input: '{h}' is not in the offline city table; give lat, lng"),
                );
            };
            s.home = Some(setup::HomeView {
                name,
                lat,
                lng,
                zoom: change.home_zoom.unwrap_or(11.0),
            });
        }
    } else if let (Some(z), Some(home)) = (change.home_zoom, s.home.as_mut()) {
        home.zoom = z;
    }
    match s.save(&path) {
        Ok(()) => {
            json!({"path": path.display().to_string(), "setup": s, "note": "the desktop app applies endpoint changes at its next launch (or right away via its wizard)"})
        }
        Err(e) => fail(op, e),
    }
}

#[cfg(test)]
mod import_tests {
    use super::*;

    /// Through the real MCP path: a projected CSV with an extra column keeps
    /// the column and lands in Vienna; export writes it back in that system.
    #[test]
    fn import_keeps_attributes_and_crs_round_trips() {
        let dir = std::env::temp_dir();
        let db = dir.join(format!("gis-mcp-import-{}.db", std::process::id()));
        let csv = dir.join(format!("gis-mcp-gk-{}.csv", std::process::id()));
        let out = dir.join(format!("gis-mcp-gk-{}.geojson", std::process::id()));
        let _ = std::fs::remove_file(&db);
        assert!(std::fs::write(&csv, "name;x;y;floors\nDom;3098.218;341086.479;4\n").is_ok());
        let args =
            json!({"path": csv.to_string_lossy(), "crs": "EPSG:31256", "db": db.to_string_lossy()});
        let r = crate::call_tool("layer.import", &args, None);
        assert!(!r.to_string().contains("error"), "{r}");
        let id = csv
            .file_stem()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let feats = store::open_at(Some(&db.to_string_lossy()))
            .and_then(|c| store::list_features_all(&c, None))
            .unwrap_or_default();
        assert_eq!(feats.len(), 1, "{feats:?}");
        assert!((feats[0].lng - 16.3738).abs() < 1e-4 && (feats[0].lat - 48.2082).abs() < 1e-4);
        assert!(
            feats[0]
                .props
                .as_deref()
                .is_some_and(|p| p.contains("floors")),
            "{:?}",
            feats[0].props
        );
        let e = layer_export(
            Some(&db.to_string_lossy()),
            &feats[0].layer_id,
            &out.to_string_lossy(),
            Some("EPSG:31256"),
        );
        assert_eq!(e["features"], 1, "{e} (id {id})");
        let text = std::fs::read_to_string(&out).unwrap_or_default();
        assert!(
            text.contains("EPSG::31256") && text.contains("3098.2") && text.contains("floors"),
            "{text}"
        );
        for f in [&db, &csv, &out] {
            let _ = std::fs::remove_file(f);
        }
    }
}

#[cfg(test)]
mod style_tests {
    use super::*;

    #[test]
    fn layer_style_changes_only_what_is_given_and_refuses_junk() {
        let path = std::env::temp_dir().join(format!("gis-mcp-style-{}.db", std::process::id()));
        let db = path.to_string_lossy().to_string();
        let _ = std::fs::remove_file(&path);
        let made = store::open_at(Some(&db)).and_then(|c| {
            store::add_layer(
                &c,
                &store::StoredLayer::new("pts".into(), "Pts".into(), None, None, None),
            )
        });
        assert!(made.is_ok());
        let none = ClassifyArgs::default();
        let v = layer_style(Some(&db), "pts", Some(9.0), None, Some(0.5), false, &none);
        assert_eq!(v["symbology"]["point_radius"], 9.0, "{v}");
        assert_eq!(v["symbology"]["line_width"], 2.0, "untouched");
        assert_eq!(v["symbology"]["opacity"], 0.5);
        let big = layer_style(Some(&db), "pts", Some(99.0), None, None, false, &none);
        assert!(big["error"]
            .as_str()
            .is_some_and(|e| e.contains("point_radius")));
        assert!(
            layer_style(Some(&db), "nope", Some(5.0), None, None, false, &none)["error"]
                .is_string()
        );
        assert!(layer_style(Some(&db), "pts", None, None, None, false, &none)["error"].is_string());
        // Classify by an attribute: the legend comes back.
        let feats: Vec<store::StoredFeature> = ["pizza", "pizza", "coffee"]
            .iter()
            .enumerate()
            .map(|(i, c)| store::StoredFeature {
                layer_id: "pts".into(),
                name: format!("p{i}"),
                kind: "node".into(),
                lng: 16.3,
                lat: 48.2,
                geom_json: None,
                props: Some(format!("{{\"cuisine\":\"{c}\"}}")),
            })
            .collect();
        let put =
            store::open_at(Some(&db)).and_then(|c| store::replace_features(&c, "pts", &feats));
        assert!(put.is_ok());
        let cat = ClassifyArgs {
            mode: Some("categorized".into()),
            field: Some("cuisine".into()),
            ..Default::default()
        };
        let c = layer_style(Some(&db), "pts", None, None, None, false, &cat);
        assert_eq!(c["legend"][0]["label"], "pizza", "{c}");
        assert_eq!(c["legend"][0]["count"], 2);
        let bad = ClassifyArgs {
            mode: Some("graduated".into()),
            field: Some("cuisine".into()),
            classes: Some(99),
            ..Default::default()
        };
        assert!(layer_style(Some(&db), "pts", None, None, None, false, &bad)["error"].is_string());
        let r = layer_style(Some(&db), "pts", None, None, None, true, &none);
        assert_eq!(r["symbology"]["point_radius"], 4.0, "{r}");
        assert_eq!(
            r["classification"], "single",
            "reset clears the classification"
        );
        let _ = std::fs::remove_file(&path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db(tag: &str) -> String {
        let p = std::env::temp_dir().join(format!("gis-extras-{tag}-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        p.to_string_lossy().to_string()
    }

    fn seed(db: &str) -> Result<(), String> {
        let conn = store::open_at(Some(db)).map_err(|e| e.to_string())?;
        let layer = store::StoredLayer::new("sq".into(), "Square".into(), None, None, None);
        store::add_layer(&conn, &layer).map_err(|e| e.to_string())?;
        store::replace_features(
            &conn,
            "sq",
            &[store::StoredFeature {
                layer_id: "sq".into(),
                name: "S".into(),
                kind: "way".into(),
                lng: 16.35,
                lat: 48.225,
                geom_json: Some(r#"{"type":"Polygon","coordinates":[[[16.3,48.2],[16.4,48.2],[16.4,48.25],[16.3,48.25],[16.3,48.2]]]}"#.into()),
                props: None,
            }],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    #[test]
    fn export_writes_a_real_png_offline() -> Result<(), String> {
        let db = temp_db("export");
        seed(&db)?;
        let out = std::env::temp_dir().join(format!("gis-export-{}.png", std::process::id()));
        let r = export_png(Some(&db), out.to_str(), 320, 200, false, None);
        assert!(r.get("error").is_none(), "{r}");
        assert_eq!(r.get("features_drawn").and_then(Value::as_u64), Some(1));
        let bytes = std::fs::read(&out).map_err(|e| e.to_string())?;
        assert_eq!(&bytes[1..4], b"PNG");
        assert!(export_png(Some(&db), Some("x.jpg"), 320, 200, false, None)
            .get("error")
            .is_some());
        assert!(
            export_png(Some(&db), out.to_str(), 320, 200, false, Some("nope"))
                .get("error")
                .is_some()
        );
        let _ = std::fs::remove_file(&out);
        let _ = std::fs::remove_file(&db);
        Ok(())
    }

    #[test]
    fn export_writes_a_real_png_with_print_layout() -> Result<(), String> {
        let db = temp_db("export-layout");
        seed(&db)?;
        let out = std::env::temp_dir().join(format!("gis-layout-{}.png", std::process::id()));
        let r = export_png_with_layout(
            Some(&db),
            out.to_str(),
            360,
            240,
            false,
            None,
            true,
            Some("Vienna Park"),
        );
        assert!(r.get("error").is_none(), "{r}");
        assert_eq!(r.get("layout").and_then(Value::as_bool), Some(true));
        assert_eq!(r.get("width").and_then(Value::as_u64), Some(360));
        assert_eq!(r.get("height").and_then(Value::as_u64), Some(288));
        let bytes = std::fs::read(&out).map_err(|e| e.to_string())?;
        assert_eq!(&bytes[1..4], b"PNG");
        let _ = std::fs::remove_file(&out);
        let _ = std::fs::remove_file(&db);
        Ok(())
    }

    #[test]
    fn project_context_roundtrip_and_bbox_inheritance() -> Result<(), String> {
        let db = temp_db("ctx");
        seed(&db)?;
        // Initially empty: inherit_bbox leaves None untouched.
        assert_eq!(
            inherit_bbox(Some(&db), None, None, None, None),
            (None, None, None, None)
        );
        let set = project_context(
            Some(&db),
            Some("EPSG:31256"),
            Some(48.195),
            Some(16.355),
            Some(48.225),
            Some(16.395),
            false,
        );
        assert_eq!(
            set.get("updated").and_then(Value::as_bool),
            Some(true),
            "{set}"
        );
        assert_eq!(
            inherit_bbox(Some(&db), None, None, None, None),
            (Some(48.195), Some(16.355), Some(48.225), Some(16.395))
        );
        // Explicit caller bbox overrides stored context.
        assert_eq!(
            inherit_bbox(Some(&db), Some(47.0), Some(15.0), Some(47.1), Some(15.1)),
            (Some(47.0), Some(15.0), Some(47.1), Some(15.1))
        );
        let cleared = project_context(Some(&db), None, None, None, None, None, true);
        assert_eq!(cleared.get("cleared").and_then(Value::as_bool), Some(true));
        assert_eq!(
            inherit_bbox(Some(&db), None, None, None, None),
            (None, None, None, None)
        );
        let _ = std::fs::remove_file(&db);
        Ok(())
    }

    #[test]
    fn photos_import_missing_path_is_typed_error() {
        let r = photos_import(None, "definitely-missing-photos-dir-xyz", None);
        assert!(r.get("error").is_some(), "{r}");
    }

    #[test]
    fn mbtiles_and_hillshade_reject_missing_files_and_render_asc() -> Result<(), String> {
        assert!(mbtiles_add(None, "no-such.mbtiles", None)
            .get("error")
            .is_some());
        assert!(
            processing_hillshade("no-such.asc", None, None, None, None, None)
                .get("error")
                .is_some()
        );

        let asc = std::env::temp_dir().join(format!("gis-dem-{}.asc", std::process::id()));
        let png = std::env::temp_dir().join(format!("gis-dem-{}.png", std::process::id()));
        let content = "ncols 3\nnrows 3\ncellsize 30\n100 120 140\n120 180 160\n110 150 130\n";
        std::fs::write(&asc, content).map_err(|e| e.to_string())?;
        let r = processing_hillshade(
            asc.to_string_lossy().as_ref(),
            png.to_str(),
            Some(315.0),
            Some(45.0),
            Some(1.5),
            Some(0.3),
        );
        assert!(r.get("error").is_none(), "{r}");
        let bytes = std::fs::read(&png).map_err(|e| e.to_string())?;
        assert_eq!(&bytes[1..4], b"PNG");
        let _ = std::fs::remove_file(&asc);
        let _ = std::fs::remove_file(&png);
        Ok(())
    }

    #[test]
    fn processing_profile_samples_asc_and_writes_chart_png() -> Result<(), String> {
        let asc = std::env::temp_dir().join(format!("gis-prof-{}.asc", std::process::id()));
        let png = std::env::temp_dir().join(format!("gis-prof-{}.png", std::process::id()));
        let content =
            "ncols 4\nnrows 3\ncellsize 50\n100 130 190 150\n110 160 220 170\n105 140 180 145\n";
        std::fs::write(&asc, content).map_err(|e| e.to_string())?;
        let r = processing_profile(
            asc.to_string_lossy().as_ref(),
            png.to_str(),
            (0.0, 0.5),
            (1.0, 0.5),
            12,
            Some("Ridge Walk"),
        );
        assert!(r.get("error").is_none(), "{r}");
        assert_eq!(r.get("samples").and_then(Value::as_u64), Some(12));
        let bytes = std::fs::read(&png).map_err(|e| e.to_string())?;
        assert_eq!(&bytes[1..4], b"PNG");
        let _ = std::fs::remove_file(&asc);
        let _ = std::fs::remove_file(&png);
        Ok(())
    }

    #[test]
    fn export_gpx_writes_valid_gpx_for_layer() -> Result<(), String> {
        let db = temp_db("export-gpx");
        seed(&db)?;
        let out = std::env::temp_dir().join(format!("gis-out-{}.gpx", std::process::id()));
        let r = export_gpx(Some(&db), "sq", out.to_string_lossy().as_ref());
        assert!(r.get("error").is_none(), "{r}");
        let xml = std::fs::read_to_string(&out).map_err(|e| e.to_string())?;
        assert!(xml.contains("<gpx ") && xml.contains("<trkseg>"));
        assert!(
            export_gpx(Some(&db), "missing", out.to_string_lossy().as_ref())
                .get("error")
                .is_some()
        );
        let _ = std::fs::remove_file(&db);
        let _ = std::fs::remove_file(&out);
        Ok(())
    }

    #[test]
    fn gpkg_export_and_import_roundtrip_in_temp_db() -> Result<(), String> {
        let db = temp_db("gpkg-rt");
        seed(&db)?;
        let gpkg = std::env::temp_dir().join(format!("gis-rt-{}.gpkg", std::process::id()));
        let exp = gpkg_export(Some(&db), "sq", gpkg.to_string_lossy().as_ref(), None);
        assert!(exp.get("error").is_none(), "{exp}");
        let imp = gpkg_import(
            Some(&db),
            gpkg.to_string_lossy().as_ref(),
            None,
            Some("sq-back"),
        );
        assert!(imp.get("error").is_none(), "{imp}");
        assert_eq!(imp.get("features").and_then(Value::as_u64), Some(1));
        let _ = std::fs::remove_file(&db);
        let _ = std::fs::remove_file(&gpkg);
        Ok(())
    }

    #[test]
    fn xlsx_import_rejects_missing_file() {
        let r = xlsx_import(None, "no-such-sheet.xlsx", None, None, None);
        assert!(r.get("error").is_some(), "{r}");
    }

    #[test]
    fn hiding_every_layer_leaves_nothing_to_export() -> Result<(), String> {
        let db = temp_db("visible");
        seed(&db)?;
        let r = layer_visible(Some(&db), "all", false);
        assert_eq!(
            r.get("layers").and_then(Value::as_array).map(Vec::len),
            Some(1),
            "{r}"
        );
        let e = export_png(Some(&db), None, 100, 100, false, None);
        assert!(e.get("error").is_some(), "{e}");
        assert!(layer_visible(Some(&db), "ghost", true)
            .get("error")
            .is_some());
        let _ = std::fs::remove_file(&db);
        Ok(())
    }

    #[test]
    fn places_input_is_checked_before_any_network() {
        let near = Area::Near {
            lat: 48.22,
            lng: 16.35,
            radius_m: 800.0,
        };
        assert!(places_find(None, "Unicorns", near, false)
            .get("error")
            .is_some());
        let wide = Area::Near {
            lat: 48.22,
            lng: 16.35,
            radius_m: 50_000.0,
        };
        assert!(places_find(None, "Pharmacies", wide, false)
            .get("error")
            .is_some());
        assert!(area_bbox(near)
            .is_ok_and(|b| b.max_lat - b.min_lat > 0.01 && b.max_lat - b.min_lat < 0.02));
        assert_eq!(
            places_categories().get("count").and_then(Value::as_u64),
            Some(places::PLACE_CATEGORIES.len() as u64)
        );
    }
}
