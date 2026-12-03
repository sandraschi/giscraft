//! Headless map renderer: XYZ tiles under polygons (35% fill + outline), lines
//! and points, in each layer's colour, fitted to the visible data. Pure CPU,
//! no UI dependency, so the CLI/MCP `export.png`, the web preview and tests all
//! draw the same picture. Tile failures are counted and reported, never hidden.
use crate::error::GisError;
use crate::tiles;
use crate::triangulate;

/// How one layer is drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct LayerStyle {
    pub id: String,
    pub visible: bool,
    /// Stored colour; None uses the palette colour for the id.
    pub color: Option<(u8, u8, u8)>,
}

/// One feature to draw: centroid plus optional GeoJSON geometry.
#[derive(Debug, Clone, PartialEq)]
pub struct Feature<'a> {
    pub layer_id: &'a str,
    pub lng: f64,
    pub lat: f64,
    pub geom_json: Option<&'a str>,
}

/// Map centre and zoom.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub lng: f64,
    pub lat: f64,
    pub zoom: f32,
}

/// What was actually drawn.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Stats {
    pub features_drawn: usize,
    pub tiles_drawn: usize,
    pub tiles_failed: usize,
}

/// RGBA8 pixels, row-major, top-down.
#[derive(Debug, Clone, PartialEq)]
pub struct Raster {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub const MAX_SIZE: u32 = 4096;
const BACKGROUND: (u8, u8, u8) = (5, 5, 7);

enum Geom {
    Line(Vec<(f64, f64)>),
    Poly(Vec<(f64, f64)>),
}

fn parse_geom(raw: Option<&str>) -> Option<Geom> {
    let v: serde_json::Value = serde_json::from_str(raw?).ok()?;
    let ty = v.get("type").and_then(|t| t.as_str())?;
    let coords = v.get("coordinates")?;
    let ring = match ty {
        "Polygon" => coords.get(0)?,
        "LineString" => coords,
        _ => return None,
    };
    let mut pts: Vec<(f64, f64)> = ring
        .as_array()?
        .iter()
        .filter_map(|p| Some((p.get(0)?.as_f64()?, p.get(1)?.as_f64()?)))
        .filter(|(lng, lat)| (-180.0..=180.0).contains(lng) && (-90.0..=90.0).contains(lat))
        .collect();
    if ty == "Polygon" {
        if pts.len() < 3 {
            return None;
        }
        if pts.first() != pts.last() {
            if let Some(f) = pts.first().copied() {
                pts.push(f);
            }
        }
        Some(Geom::Poly(pts))
    } else if pts.len() >= 2 {
        Some(Geom::Line(pts))
    } else {
        None
    }
}

fn style<'s>(styles: &'s [LayerStyle], id: &str) -> Option<&'s LayerStyle> {
    styles.iter().find(|s| s.id == id)
}

fn drawn(styles: &[LayerStyle], only: Option<&str>, id: &str) -> bool {
    only.is_none_or(|o| o == id) && style(styles, id).is_some_and(|s| s.visible)
}

/// Fit the visible features (whole line/polygon extent, not just centroids).
/// `only` frames one layer. None when nothing is visible.
pub fn fit(
    features: &[Feature<'_>],
    styles: &[LayerStyle],
    only: Option<&str>,
    width: u32,
    height: u32,
) -> Option<View> {
    let (mut w, mut e, mut s, mut n) = (
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
    );
    let mut any = false;
    let mut add = |lng: f64, lat: f64| {
        if lng.is_finite() && lat.is_finite() {
            any = true;
            w = w.min(lng);
            e = e.max(lng);
            s = s.min(lat);
            n = n.max(lat);
        }
    };
    for f in features {
        if !drawn(styles, only, f.layer_id) {
            continue;
        }
        add(f.lng, f.lat);
        if let Some(Geom::Line(pts) | Geom::Poly(pts)) = parse_geom(f.geom_json) {
            for (lng, lat) in pts {
                add(lng, lat);
            }
        }
    }
    if !any {
        return None;
    }
    tiles::fit_view(w, s, e, n, width as f32, height as f32).map(|(lng, lat, zoom)| View {
        lng,
        lat,
        zoom,
    })
}

struct Canvas {
    w: i32,
    h: i32,
    px: Vec<u8>,
}

impl Canvas {
    fn idx(&self, x: i32, y: i32) -> Option<usize> {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return None;
        }
        Some(((y * self.w + x) * 4) as usize)
    }
    fn put(&mut self, x: i32, y: i32, c: (u8, u8, u8)) {
        if let Some(i) = self.idx(x, y) {
            if let Some(p) = self.px.get_mut(i..i + 4) {
                p.copy_from_slice(&[c.0, c.1, c.2, 255]);
            }
        }
    }
    /// 35% colour over what is there.
    fn blend(&mut self, x: i32, y: i32, c: (u8, u8, u8)) {
        if let Some(i) = self.idx(x, y) {
            if let Some(p) = self.px.get_mut(i..i + 3) {
                for (dst, src) in p.iter_mut().zip([c.0, c.1, c.2]) {
                    *dst = ((u32::from(src) * 35 + u32::from(*dst) * 65) / 100) as u8;
                }
            }
        }
    }
    fn seg(&mut self, a: (i32, i32), b: (i32, i32), c: (u8, u8, u8), thick: bool) {
        let steps = (b.0 - a.0).abs().max((b.1 - a.1).abs()).max(1);
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let x = (a.0 as f32 + (b.0 - a.0) as f32 * t).round() as i32;
            let y = (a.1 as f32 + (b.1 - a.1) as f32 * t).round() as i32;
            self.put(x, y, c);
            if thick {
                self.put(x + 1, y, c);
                self.put(x, y + 1, c);
            }
        }
    }
    fn tri(&mut self, a: (i32, i32), b: (i32, i32), c: (i32, i32), col: (u8, u8, u8)) {
        let edge = |p: (i32, i32), q: (i32, i32), r: (i32, i32)| {
            i64::from(r.0 - p.0) * i64::from(q.1 - p.1)
                - i64::from(r.1 - p.1) * i64::from(q.0 - p.0)
        };
        let area = edge(a, b, c);
        if area == 0 {
            return;
        }
        let (x0, x1) = (
            a.0.min(b.0).min(c.0).max(0),
            a.0.max(b.0).max(c.0).min(self.w - 1),
        );
        let (y0, y1) = (
            a.1.min(b.1).min(c.1).max(0),
            a.1.max(b.1).max(c.1).min(self.h - 1),
        );
        for y in y0..=y1 {
            for x in x0..=x1 {
                let p = (x, y);
                let (w0, w1, w2) = (edge(b, c, p), edge(c, a, p), edge(a, b, p));
                let inside = if area > 0 {
                    w0 >= 0 && w1 >= 0 && w2 >= 0
                } else {
                    w0 <= 0 && w1 <= 0 && w2 <= 0
                };
                if inside {
                    self.blend(x, y, col);
                }
            }
        }
    }
}

/// Render the visible features. `view` None fits the data (error when nothing
/// is visible); `tile_template` None draws on a dark background (offline).
pub fn render(
    features: &[Feature<'_>],
    styles: &[LayerStyle],
    width: u32,
    height: u32,
    view: Option<View>,
    only: Option<&str>,
    tile_template: Option<&str>,
) -> Result<(Raster, View, Stats), GisError> {
    if width == 0 || height == 0 || width > MAX_SIZE || height > MAX_SIZE {
        return Err(GisError::InvalidInput(format!(
            "image size must be 1..{MAX_SIZE} pixels per side"
        )));
    }
    let view = match view {
        Some(v) => v,
        None => fit(features, styles, only, width, height).ok_or_else(|| {
            GisError::InvalidInput(
                "nothing visible to draw (no features in visible layers)".to_string(),
            )
        })?,
    };
    let (wf, hf) = (width as f32, height as f32);
    let proj = |lng: f64, lat: f64| -> (i32, i32) {
        let (x, y) = tiles::project(lng, lat, view.lng, view.lat, view.zoom, wf / 2.0, hf / 2.0);
        (x.round() as i32, y.round() as i32)
    };
    let mut cv = Canvas {
        w: width as i32,
        h: height as i32,
        px: [BACKGROUND.0, BACKGROUND.1, BACKGROUND.2, 255].repeat((width * height) as usize),
    };
    let mut stats = Stats::default();
    if let Some(template) = tile_template {
        let tile_z = (view.zoom.floor() as i64).clamp(0, 19) as u8;
        let (wlng, nlat) =
            tiles::unproject(0.0, 0.0, view.lng, view.lat, view.zoom, wf / 2.0, hf / 2.0);
        let (elng, slat) =
            tiles::unproject(wf, hf, view.lng, view.lat, view.zoom, wf / 2.0, hf / 2.0);
        for t in tiles::bbox_to_tiles(wlng, slat, elng, nlat, tile_z).unwrap_or_default() {
            let decoded =
                tiles::fetch_tile_png_as(t, template).and_then(|png| tiles::decode_png_rgba(&png));
            let Ok((tw, th, rgba)) = decoded else {
                stats.tiles_failed += 1;
                continue;
            };
            stats.tiles_drawn += 1;
            let (tw_, ts, te, tn) = tiles::tile_bounds(t);
            let (ax, ay) =
                tiles::project(tw_, tn, view.lng, view.lat, view.zoom, wf / 2.0, hf / 2.0);
            let (bx, by) =
                tiles::project(te, ts, view.lng, view.lat, view.zoom, wf / 2.0, hf / 2.0);
            let (dx_, dy_) = ((bx - ax).max(1.0), (by - ay).max(1.0));
            for y in (ay.floor() as i32)..=(by.ceil() as i32) {
                for x in (ax.floor() as i32)..=(bx.ceil() as i32) {
                    let sx =
                        (((x as f32 - ax) / dx_ * tw as f32) as i64).clamp(0, i64::from(tw) - 1);
                    let sy =
                        (((y as f32 - ay) / dy_ * th as f32) as i64).clamp(0, i64::from(th) - 1);
                    let si = ((sy * i64::from(tw) + sx) * 4) as usize;
                    if let Some(p) = rgba.get(si..si + 3) {
                        cv.put(x, y, (p[0], p[1], p[2]));
                    }
                }
            }
        }
    }
    for f in features {
        if !drawn(styles, only, f.layer_id) {
            continue;
        }
        let col = style(styles, f.layer_id)
            .and_then(|s| s.color)
            .unwrap_or_else(|| tiles::layer_color(f.layer_id));
        stats.features_drawn += 1;
        match parse_geom(f.geom_json) {
            Some(Geom::Poly(ring)) => {
                let idx = triangulate::earcut_tris(&ring);
                for t in idx.as_chunks::<3>().0 {
                    if let (Some(a), Some(b), Some(c)) =
                        (ring.get(t[0]), ring.get(t[1]), ring.get(t[2]))
                    {
                        cv.tri(proj(a.0, a.1), proj(b.0, b.1), proj(c.0, c.1), col);
                    }
                }
                for w in ring.windows(2) {
                    cv.seg(proj(w[0].0, w[0].1), proj(w[1].0, w[1].1), col, false);
                }
            }
            Some(Geom::Line(pts)) => {
                for w in pts.windows(2) {
                    cv.seg(proj(w[0].0, w[0].1), proj(w[1].0, w[1].1), col, true);
                }
            }
            None => {
                let (cx, cy) = proj(f.lng, f.lat);
                for dy in -3..=3 {
                    for dx in -3..=3 {
                        if dx * dx + dy * dy <= 9 {
                            cv.put(cx + dx, cy + dy, col);
                        }
                    }
                }
            }
        }
    }
    Ok((
        Raster {
            width,
            height,
            rgba: cv.px,
        },
        view,
        stats,
    ))
}

impl Raster {
    /// PNG bytes.
    pub fn to_png(&self) -> Result<Vec<u8>, GisError> {
        let img = image::RgbaImage::from_raw(self.width, self.height, self.rgba.clone())
            .ok_or_else(|| GisError::Protocol("raster size mismatch".to_string()))?;
        let mut out = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .map_err(|e| GisError::Protocol(format!("png encode: {e}")))?;
        Ok(out)
    }

    /// RGB of one pixel (tests, checks).
    pub fn rgb(&self, x: u32, y: u32) -> Option<(u8, u8, u8)> {
        let i = ((y * self.width + x) * 4) as usize;
        self.rgba.get(i..i + 3).map(|p| (p[0], p[1], p[2]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn styles() -> Vec<LayerStyle> {
        vec![
            LayerStyle {
                id: "sq".into(),
                visible: true,
                color: Some((255, 0, 0)),
            },
            LayerStyle {
                id: "hidden".into(),
                visible: false,
                color: Some((0, 255, 0)),
            },
        ]
    }

    const SQUARE: &str = r#"{"type":"Polygon","coordinates":[[[16.3,48.2],[16.4,48.2],[16.4,48.25],[16.3,48.25],[16.3,48.2]]]}"#;

    #[test]
    fn a_polygon_is_filled_inside_and_hidden_layers_stay_out() -> Result<(), GisError> {
        let feats = [
            Feature {
                layer_id: "sq",
                lng: 16.35,
                lat: 48.225,
                geom_json: Some(SQUARE),
            },
            Feature {
                layer_id: "hidden",
                lng: 0.0,
                lat: 0.0,
                geom_json: None,
            },
        ];
        let (img, view, stats) = render(&feats, &styles(), 320, 200, None, None, None)?;
        assert_eq!(stats.features_drawn, 1, "the hidden layer is not drawn");
        assert!(
            view.zoom > 8.0,
            "framed on the square, not on (0,0): z{}",
            view.zoom
        );
        let (x, y) = tiles::project(16.32, 48.21, view.lng, view.lat, view.zoom, 160.0, 100.0);
        let px = img.rgb(x.round() as u32, y.round() as u32);
        // 35% red over the dark background.
        assert_eq!(
            px,
            Some((
                ((255u32 * 35 + 5 * 65) / 100) as u8,
                ((5u32 * 65) / 100) as u8,
                ((7u32 * 65) / 100) as u8
            ))
        );
        let png = img.to_png()?;
        assert_eq!(&png[1..4], b"PNG");
        Ok(())
    }

    #[test]
    fn nothing_visible_and_bad_sizes_are_errors() {
        let hidden = [Feature {
            layer_id: "hidden",
            lng: 16.0,
            lat: 48.0,
            geom_json: None,
        }];
        assert!(render(&hidden, &styles(), 100, 100, None, None, None).is_err());
        assert!(render(&hidden, &styles(), 0, 100, None, None, None).is_err());
        assert!(render(&hidden, &styles(), 5000, 100, None, None, None).is_err());
    }

    #[test]
    fn fit_covers_a_whole_line() {
        let line =
            r#"{"type":"LineString","coordinates":[[139.70,35.69],[139.74,35.63],[139.78,35.71]]}"#;
        let feats = [Feature {
            layer_id: "sq",
            lng: 139.74,
            lat: 35.68,
            geom_json: Some(line),
        }];
        let v = fit(&feats, &styles(), None, 800, 600);
        assert!(v.is_some_and(|v| v.zoom < 15.0));
    }
}
