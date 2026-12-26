//! Thin HTTP sidecar (Track B seed): the same command bus over REST.
//! No new capabilities here - every handler dispatches into
//! `giscraft-core` / `giscraft-store` exactly like the MCP layer does.
//! Serves the built console from `web/dist` when present (Vite build output);
//! in dev, run Vite on :11253 with its proxy pointed here (:11254).
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used)]
#![deny(clippy::expect_used)]
#![deny(clippy::panic)]
#![deny(clippy::unimplemented)]
#![deny(clippy::todo)]

use axum::{
    extract::Query,
    http::{header, StatusCode},
    response::{IntoResponse, Json},
    routing::get,
    Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use tower_http::cors::CorsLayer;
use tower_http::services::ServeDir;

fn db_path(param: Option<String>) -> Option<String> {
    param.filter(|s| !s.trim().is_empty())
}

fn open_db(db: &Option<String>) -> Result<rusqlite::Connection, String> {
    giscraft_store::open_at(db.as_deref()).map_err(|e| e.to_string())
}

async fn health() -> impl IntoResponse {
    Json(json!({
        "status": "ok",
        "app": "giscraft-web",
        "version": env!("CARGO_PKG_VERSION"),
        "db": giscraft_store::default_db_path().to_string_lossy(),
    }))
}

async fn layers(Query(q): Query<HashMap<String, String>>) -> impl IntoResponse {
    let db = db_path(q.get("db").cloned());
    let conn = match open_db(&db) {
        Ok(c) => c,
        Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e}))),
    };
    let layers = match giscraft_store::list_layers(&conn) {
        Ok(l) => l,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({"error": e.to_string()})),
            )
        }
    };
    let counts = giscraft_store::feature_counts(&conn).unwrap_or_default();
    let rows: Vec<Value> = layers
        .into_iter()
        .map(|l| {
            let n = counts
                .iter()
                .find(|(id, _)| *id == l.id)
                .map(|(_, n)| *n)
                .unwrap_or(0);
            json!({"id": l.id, "name": l.name, "source": l.source, "geom_type": l.geom_type, "visible": l.visible, "color": l.color, "features": n})
        })
        .collect();
    (
        StatusCode::OK,
        Json(json!({"count": rows.len(), "layers": rows})),
    )
}

#[derive(Debug, Deserialize, Default)]
struct FeaturesQuery {
    layer_id: Option<String>,
    db: Option<String>,
}

async fn features(Query(q): Query<FeaturesQuery>) -> impl IntoResponse {
    let conn = match open_db(&q.db) {
        Ok(c) => c,
        Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e}))),
    };
    match giscraft_store::list_features(&conn, q.layer_id.as_deref()) {
        Ok(rows) => (
            StatusCode::OK,
            Json(json!({"count": rows.len(), "features": rows})),
        ),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": e.to_string()})),
        ),
    }
}

#[derive(Debug, Deserialize, Default)]
struct GeocodeQuery {
    query: Option<String>,
    limit: Option<u8>,
    live: Option<bool>,
}

async fn geocode(Query(q): Query<GeocodeQuery>) -> impl IntoResponse {
    let query = q.query.unwrap_or_default();
    if query.trim().is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "invalid input: query required", "op": "geocode.search"})),
        );
    }
    let v = giscraft_core::dispatch(giscraft_core::Command::GeocodeSearch {
        query,
        limit: q.limit,
        live: q.live.unwrap_or(false),
    })
    .await;
    if v.get("error").is_some() {
        return (StatusCode::BAD_GATEWAY, Json(v));
    }
    (StatusCode::OK, Json(v))
}

#[derive(Debug, Deserialize, Default)]
#[allow(dead_code)]
struct OverpassQuery {
    key: Option<String>,
    value: Option<String>,
    south: Option<f64>,
    west: Option<f64>,
    north: Option<f64>,
    east: Option<f64>,
    live: Option<bool>,
    ingest: Option<bool>,
    db: Option<String>,
}

async fn overpass(Query(q): Query<OverpassQuery>) -> impl IntoResponse {
    let key = q.key.clone().unwrap_or_default();
    let value = q.value.clone().unwrap_or_default();
    let live = q.live.unwrap_or(false);
    let ingest = q.ingest.unwrap_or(false);
    if ingest && !live {
        return (
            StatusCode::BAD_REQUEST,
            Json(
                json!({"error": "invalid input: ingest requires live=true", "op": "overpass.query"}),
            ),
        );
    }
    let out = giscraft_core::dispatch(giscraft_core::Command::OverpassQuery {
        key: key.clone(),
        value: value.clone(),
        south: q.south,
        west: q.west,
        north: q.north,
        east: q.east,
        live,
    })
    .await;
    if out.get("error").is_some() {
        return (StatusCode::BAD_GATEWAY, Json(out));
    }
    if !(ingest && live) {
        return (StatusCode::OK, Json(out));
    }
    let slug: String = format!("{key}-{value}")
        .chars()
        .map(|c| if c.is_whitespace() { '_' } else { c })
        .collect();
    let name = format!("{key}={value}");
    let hits = out.get("hits").cloned().unwrap_or(Value::Null);
    let stored = ingest_hits(q.db.as_deref(), &slug, &name, &hits);
    (
        StatusCode::OK,
        Json(json!({"query_result": out, "ingest": stored})),
    )
}

/// Shared ingest (mirrors the MCP layer): hits -> layer + features.
fn ingest_hits(db: Option<&str>, layer_id: &str, layer_name: &str, hits: &Value) -> Value {
    let conn = match giscraft_store::open_at(db) {
        Ok(c) => c,
        Err(e) => return json!({"error": e.to_string()}),
    };
    let items = match hits.as_array() {
        Some(a) => a,
        None => return json!({"error": "invalid input: hits must be an array"}),
    };
    let mut feats = Vec::new();
    for h in items {
        let (Some(lng), Some(lat)) = (
            h.get("lng").and_then(|v| v.as_f64()),
            h.get("lat").and_then(|v| v.as_f64()),
        ) else {
            continue;
        };
        if !(-180.0..=180.0).contains(&lng) || !(-90.0..=90.0).contains(&lat) {
            continue;
        }
        feats.push(giscraft_store::StoredFeature {
            layer_id: layer_id.to_string(),
            name: h
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("(unnamed)")
                .to_string(),
            kind: h
                .get("kind")
                .and_then(|v| v.as_str())
                .unwrap_or("node")
                .to_string(),
            lng,
            lat,
            geom_json: h
                .get("geom")
                .filter(|g| !g.is_null())
                .map(|g| g.to_string()),
            props: h.get("props").and_then(|p| p.as_str()).map(str::to_string),
        });
    }
    let layer = giscraft_store::StoredLayer::new(
        layer_id.to_string(),
        layer_name.to_string(),
        Some("http".to_string()),
        None,
        None,
    );
    match giscraft_store::save_layer(&conn, &layer, &feats, false) {
        Ok(s) => json!({"layer": s.id, "ingested": s.stored, "skipped": items.len() - s.stored}),
        Err(e) => json!({"error": e.to_string()}),
    }
}

#[derive(Debug, Deserialize, Default)]
struct PreviewQuery {
    width: Option<u32>,
    height: Option<u32>,
    tiles: Option<bool>,
    db: Option<String>,
}

/// Server-rendered map PNG (same projection math, headless BMP pipeline).
/// Lets a browser tab show exactly what the native canvas would draw.
async fn preview_png(Query(q): Query<PreviewQuery>) -> axum::response::Response {
    let err = |msg: String| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": msg})),
        )
            .into_response()
    };
    let w = q.width.unwrap_or(1280).clamp(64, 2048);
    let h = q.height.unwrap_or(860).clamp(64, 2048);
    let with_tiles = q.tiles.unwrap_or(true);
    let conn = match open_db(&q.db) {
        Ok(c) => c,
        Err(e) => return err(e),
    };
    let layers = match giscraft_store::list_layers(&conn) {
        Ok(l) => l,
        Err(e) => return err(e.to_string()),
    };
    let feats = match giscraft_store::list_features_all(&conn, None) {
        Ok(f) => f,
        Err(e) => return err(e.to_string()),
    };
    let template = layers
        .iter()
        .filter(|l| l.visible && l.geom_type == "raster")
        .filter_map(|l| l.source.strip_prefix("xyz:"))
        .find(|t| giscraft_core::tiles::is_usable_template(t))
        .map(|t| t.to_string())
        .unwrap_or_else(giscraft_core::tiles::tile_url_template);
    let styles: Vec<giscraft_core::render::LayerStyle> = layers
        .iter()
        .map(|l| {
            giscraft_core::render::LayerStyle::new(
                l.id.clone(),
                l.visible,
                giscraft_core::tiles::parse_layer_color(&l.color)
                    .ok()
                    .flatten(),
            )
            .with_symbology(
                l.symbology.point_radius,
                l.symbology.line_width,
                l.symbology.opacity,
            )
        })
        .collect();
    // The shared renderer (same picture as `giscraft-mcp export.png`). It does
    // blocking tile I/O, so it runs on the blocking pool: reqwest::blocking
    // panics when built or dropped inside an async context.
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
                giscraft_core::tiles::parse_layer_color(&l.color)
                    .ok()
                    .flatten()
                    .unwrap_or_else(|| giscraft_core::tiles::layer_color(&l.id)),
            )
        })
        .collect();
    let (class_colors, _) = giscraft_core::classify::feature_colors(&class_in, &layer_in);
    let png = match tokio::task::spawn_blocking(move || {
        let draw: Vec<giscraft_core::render::Feature<'_>> = feats
            .iter()
            .zip(&class_colors)
            .map(|(f, c)| giscraft_core::render::Feature {
                layer_id: &f.layer_id,
                lng: f.lng,
                lat: f.lat,
                geom_json: f.geom_json.as_deref(),
                color: *c,
            })
            .collect();
        giscraft_core::render::render(
            &draw,
            &styles,
            w,
            h,
            None,
            None,
            with_tiles.then_some(template.as_str()),
        )
        .and_then(|(img, _, _)| img.to_png())
        .map_err(|e| e.to_string())
    })
    .await
    {
        Ok(Ok(png)) => png,
        Ok(Err(e)) => return err(e),
        Err(e) => return err(format!("render task failed: {e}")),
    };
    match axum::response::Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "image/png")
        .body(axum::body::Body::from(png))
    {
        Ok(resp) => resp,
        Err(_) => err("response build failed".to_string()),
    }
}

fn main() {
    if let Err(e) = giscraft_core::setup::apply_saved() {
        eprintln!("giscraft-web: saved setup not used: {e}");
    }
    serve();
}

#[tokio::main]
async fn serve() {
    let port: u16 = std::env::var("GISCRAFT_WEB_PORT")
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(11254);
    let app = Router::new()
        .route("/api/health", get(health))
        .route("/api/layers", get(layers))
        .route("/api/features", get(features))
        .route("/api/geocode", get(geocode))
        .route("/api/overpass", get(overpass))
        .route("/api/preview.png", get(preview_png))
        .fallback_service(ServeDir::new("web/dist"))
        .layer(CorsLayer::permissive());
    let addr = format!("127.0.0.1:{port}");
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .unwrap_or_else(|e| {
            eprintln!("bind {addr} failed: {e}");
            std::process::exit(1);
        });
    println!("giscraft-web on http://{addr} (Track B seed; dev console via :11253)");
    axum::serve(listener, app).await.unwrap_or_else(|e| {
        eprintln!("serve failed: {e}");
        std::process::exit(1);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn demo_db(tag: &str, with_features: bool) -> Result<String, String> {
        let p = std::env::temp_dir().join(format!("gis-web-{tag}-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let db = p.to_string_lossy().to_string();
        let conn = giscraft_store::open_at(Some(&db)).map_err(|e| e.to_string())?;
        if with_features {
            let layer = giscraft_store::StoredLayer::new("t".into(), "T".into(), None, None, None);
            giscraft_store::add_layer(&conn, &layer).map_err(|e| e.to_string())?;
            let pt = |name: &str, lng: f64, lat: f64| giscraft_store::StoredFeature {
                layer_id: "t".to_string(),
                name: name.to_string(),
                kind: "node".to_string(),
                lng,
                lat,
                geom_json: None,
                props: None,
            };
            giscraft_store::replace_features(
                &conn,
                "t",
                &[pt("A", 16.3, 48.2), pt("B", 16.4, 48.25)],
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(db)
    }

    async fn preview(db: &str, width: u32) -> axum::response::Response {
        preview_png(Query(PreviewQuery {
            width: Some(width),
            height: Some(200),
            tiles: Some(false),
            db: Some(db.to_string()),
        }))
        .await
    }

    #[tokio::test]
    async fn preview_renders_offline_points_as_png() -> Result<(), String> {
        let db = demo_db("ok", true)?;
        let resp = preview(&db, 320).await;
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            resp.headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some("image/png")
        );
        let _ = std::fs::remove_file(&db);
        Ok(())
    }

    #[tokio::test]
    async fn preview_rejects_an_empty_project() -> Result<(), String> {
        let db = demo_db("empty", false)?;
        assert_eq!(
            preview(&db, 320).await.status(),
            StatusCode::INTERNAL_SERVER_ERROR
        );
        let _ = std::fs::remove_file(&db);
        Ok(())
    }
}
