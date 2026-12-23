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
    /// Point marker radius in pixels.
    pub point_radius: f32,
    /// Line and polygon outline width in pixels (same as the app canvas).
    pub line_width: f32,
    /// 0..=1 for points and lines; polygon fill uses 35% of it.
    pub opacity: f32,
}

impl LayerStyle {
    /// The default look: 4 px points, 2 px lines, opaque.
    pub fn new(id: impl Into<String>, visible: bool, color: Option<(u8, u8, u8)>) -> Self {
        Self {
            id: id.into(),
            visible,
            color,
            point_radius: 4.0,
            line_width: 2.0,
            opacity: 1.0,
        }
    }

    /// The same with a stored point size, line width and opacity.
    pub fn with_symbology(mut self, point_radius: f32, line_width: f32, opacity: f32) -> Self {
        self.point_radius = point_radius;
        self.line_width = line_width;
        self.opacity = opacity;
        self
    }
}

/// One feature to draw: centroid plus optional GeoJSON geometry.
#[derive(Debug, Clone, PartialEq)]
pub struct Feature<'a> {
    pub layer_id: &'a str,
    pub lng: f64,
    pub lat: f64,
    pub geom_json: Option<&'a str>,
    /// Colour from a classified style; None uses the layer colour.
    pub color: Option<(u8, u8, u8)>,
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
    /// Closed rings, the outer one first, then holes.
    Poly(Vec<Vec<(f64, f64)>>),
}

fn points(v: &serde_json::Value) -> Option<Vec<(f64, f64)>> {
    Some(
        v.as_array()?
            .iter()
            .filter_map(|p| Some((p.get(0)?.as_f64()?, p.get(1)?.as_f64()?)))
            .filter(|(lng, lat)| (-180.0..=180.0).contains(lng) && (-90.0..=90.0).contains(lat))
            .collect(),
    )
}

/// The rings of GeoJSON Polygon coordinates, closed; the outer ring first.
/// None when the outer ring has fewer than three points; bad holes are
/// left out.
pub fn polygon_rings(coords: &serde_json::Value) -> Option<Vec<Vec<(f64, f64)>>> {
    let mut rings: Vec<Vec<(f64, f64)>> = Vec::new();
    for (i, r) in coords.as_array()?.iter().enumerate() {
        let mut pts = points(r).unwrap_or_default();
        if pts.len() < 3 {
            if i == 0 {
                return None;
            }
            continue;
        }
        if pts.first() != pts.last() {
            if let Some(f) = pts.first().copied() {
                pts.push(f);
            }
        }
        rings.push(pts);
    }
    (!rings.is_empty()).then_some(rings)
}

fn parse_geom(raw: Option<&str>) -> Option<Geom> {
    let v: serde_json::Value = serde_json::from_str(raw?).ok()?;
    let coords = v.get("coordinates")?;
    match v.get("type").and_then(|t| t.as_str())? {
        "Polygon" => polygon_rings(coords).map(Geom::Poly),
        "LineString" => points(coords).filter(|p| p.len() >= 2).map(Geom::Line),
        _ => None,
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
        let pts = match parse_geom(f.geom_json) {
            Some(Geom::Line(pts)) => pts,
            Some(Geom::Poly(mut rings)) => rings.swap_remove(0),
            None => Vec::new(),
        };
        for (lng, lat) in pts {
            add(lng, lat);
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
    /// `alpha` (0..=1) of the colour over what is there.
    fn blend(&mut self, x: i32, y: i32, c: (u8, u8, u8), alpha: f32) {
        let a = (alpha.clamp(0.0, 1.0) * 256.0) as u32;
        if let Some(i) = self.idx(x, y) {
            if let Some(p) = self.px.get_mut(i..i + 3) {
                for (dst, src) in p.iter_mut().zip([c.0, c.1, c.2]) {
                    *dst = ((u32::from(src) * a + u32::from(*dst) * (256 - a)) / 256) as u8;
                }
            }
        }
    }
    /// Pixels of a round brush of `radius` at (x, y).
    fn stamp(set: &mut std::collections::HashSet<(i32, i32)>, x: i32, y: i32, radius: f32) {
        let r = radius.max(0.0);
        let ri = r.ceil() as i32;
        let r2 = r * r + 0.25;
        for dy in -ri..=ri {
            for dx in -ri..=ri {
                if (dx * dx + dy * dy) as f32 <= r2 {
                    set.insert((x + dx, y + dy));
                }
            }
        }
    }
    /// A segment `width` pixels wide, added to `set`.
    fn seg(
        set: &mut std::collections::HashSet<(i32, i32)>,
        a: (i32, i32),
        b: (i32, i32),
        width: f32,
    ) {
        let steps = (b.0 - a.0).abs().max((b.1 - a.1).abs()).max(1);
        let r = (width - 1.0).max(0.0) / 2.0;
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let x = (a.0 as f32 + (b.0 - a.0) as f32 * t).round() as i32;
            let y = (a.1 as f32 + (b.1 - a.1) as f32 * t).round() as i32;
            Self::stamp(set, x, y, r);
        }
    }
    /// Blend every pixel of a shape once (overlapping brush stamps must not
    /// darken a translucent line).
    fn paint(&mut self, set: &std::collections::HashSet<(i32, i32)>, c: (u8, u8, u8), alpha: f32) {
        for &(x, y) in set {
            if alpha >= 1.0 {
                self.put(x, y, c);
            } else {
                self.blend(x, y, c, alpha);
            }
        }
    }
    fn tri(&mut self, a: (i32, i32), b: (i32, i32), c: (i32, i32), col: (u8, u8, u8), alpha: f32) {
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
                    self.blend(x, y, col, alpha);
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
        let st = style(styles, f.layer_id);
        let col = f
            .color
            .or_else(|| st.and_then(|s| s.color))
            .unwrap_or_else(|| tiles::layer_color(f.layer_id));
        let (radius, width, opacity) = st
            .map(|s| (s.point_radius, s.line_width, s.opacity))
            .unwrap_or((4.0, 2.0, 1.0));
        stats.features_drawn += 1;
        let mut px = std::collections::HashSet::new();
        match parse_geom(f.geom_json) {
            Some(Geom::Poly(rings)) => {
                let (ring, idx) = triangulate::fill(&rings);
                for t in idx.as_chunks::<3>().0 {
                    if let (Some(a), Some(b), Some(c)) =
                        (ring.get(t[0]), ring.get(t[1]), ring.get(t[2]))
                    {
                        cv.tri(
                            proj(a.0, a.1),
                            proj(b.0, b.1),
                            proj(c.0, c.1),
                            col,
                            0.35 * opacity,
                        );
                    }
                }
                for w in rings.iter().flat_map(|r| r.windows(2)) {
                    Canvas::seg(&mut px, proj(w[0].0, w[0].1), proj(w[1].0, w[1].1), width);
                }
            }
            Some(Geom::Line(pts)) => {
                for w in pts.windows(2) {
                    Canvas::seg(&mut px, proj(w[0].0, w[0].1), proj(w[1].0, w[1].1), width);
                }
            }
            None => {
                let (cx, cy) = proj(f.lng, f.lat);
                Canvas::stamp(&mut px, cx, cy, radius);
            }
        }
        cv.paint(&px, col, opacity);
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
            LayerStyle::new("sq", true, Some((255, 0, 0))),
            LayerStyle::new("hidden", false, Some((0, 255, 0))),
        ]
    }

    /// Count pixels of exactly this colour.
    fn count(r: &Raster, c: (u8, u8, u8)) -> usize {
        r.rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| (p[0], p[1], p[2]) == c)
            .count()
    }

    #[test]
    fn point_size_and_opacity_change_the_pixels() -> Result<(), GisError> {
        let feats = [Feature {
            layer_id: "pt",
            lng: 16.37,
            lat: 48.21,
            geom_json: None,
            color: None,
        }];
        let view = Some(View {
            lng: 16.37,
            lat: 48.21,
            zoom: 15.0,
        });
        let red = (255, 0, 0);
        let draw = |s: LayerStyle| render(&feats, &[s], 64, 64, view, None, None);
        let (small, _, _) =
            draw(LayerStyle::new("pt", true, Some(red)).with_symbology(2.0, 2.0, 1.0))?;
        let (big, _, _) =
            draw(LayerStyle::new("pt", true, Some(red)).with_symbology(8.0, 2.0, 1.0))?;
        let (n_small, n_big) = (count(&small, red), count(&big, red));
        assert!(n_small > 5 && n_big > n_small * 8, "{n_small} vs {n_big}");
        let (faint, _, _) =
            draw(LayerStyle::new("pt", true, Some(red)).with_symbology(8.0, 2.0, 0.5))?;
        assert_eq!(count(&faint, red), 0, "half opacity never reaches pure red");
        let centre = faint.rgb(32, 32).unwrap_or_default();
        assert!(centre.0 > 100 && centre.0 < 200, "blended, got {centre:?}");
        Ok(())
    }

    #[test]
    fn a_wide_line_is_wider_and_translucent_lines_are_even() -> Result<(), GisError> {
        const LINE: &str = r#"{"type":"LineString","coordinates":[[16.36,48.21],[16.38,48.21]]}"#;
        let feats = [Feature {
            layer_id: "ln",
            lng: 16.37,
            lat: 48.21,
            geom_json: Some(LINE),
            color: None,
        }];
        let view = Some(View {
            lng: 16.37,
            lat: 48.21,
            zoom: 15.0,
        });
        let c = (0, 0, 255);
        let draw = |w: f32, o: f32| {
            render(
                &feats,
                &[LayerStyle::new("ln", true, Some(c)).with_symbology(4.0, w, o)],
                200,
                40,
                view,
                None,
                None,
            )
        };
        let column = |r: &Raster, x: u32| {
            (0..r.height)
                .filter(|y| r.rgb(x, *y) != Some(BACKGROUND))
                .count()
        };
        let (thin, _, _) = draw(1.0, 1.0)?;
        let (wide, _, _) = draw(9.0, 1.0)?;
        assert_eq!(column(&thin, 100), 1);
        assert_eq!(column(&wide, 100), 9);
        // Translucent: every covered pixel gets the same colour (blended once).
        let (half, _, _) = draw(9.0, 0.5)?;
        let shades: std::collections::HashSet<_> = (0..half.height)
            .filter_map(|y| half.rgb(100, y))
            .filter(|p| *p != BACKGROUND)
            .collect();
        assert_eq!(shades.len(), 1, "{shades:?}");
        Ok(())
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
                color: None,
            },
            Feature {
                layer_id: "hidden",
                lng: 0.0,
                lat: 0.0,
                geom_json: None,
                color: None,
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
        // 35% red over the dark background (alpha in 256ths: 0.35 * 256 = 89).
        let a = (0.35f32 * 256.0) as u32;
        assert_eq!(
            px,
            Some((
                ((255 * a + 5 * (256 - a)) / 256) as u8,
                ((5 * (256 - a)) / 256) as u8,
                ((7 * (256 - a)) / 256) as u8
            ))
        );
        let png = img.to_png()?;
        assert_eq!(&png[1..4], b"PNG");
        Ok(())
    }

    #[test]
    fn a_hole_in_a_polygon_is_left_open() -> Result<(), GisError> {
        let g = r#"{"type":"Polygon","coordinates":[[[0,0],[10,0],[10,10],[0,10],[0,0]],[[4,4],[6,4],[6,6],[4,6],[4,4]]]}"#;
        let f = [Feature {
            layer_id: "a",
            lng: 5.0,
            lat: 5.0,
            geom_json: Some(g),
            color: Some((250, 10, 10)),
        }];
        let (r, _, _) = render(
            &f,
            &[LayerStyle::new("a", true, None)],
            200,
            200,
            None,
            None,
            None,
        )?;
        assert_eq!(r.rgb(100, 100), Some(BACKGROUND), "inside the hole");
        assert_ne!(r.rgb(60, 60), Some(BACKGROUND), "inside the polygon");
        Ok(())
    }

    #[test]
    fn nothing_visible_and_bad_sizes_are_errors() {
        let hidden = [Feature {
            layer_id: "hidden",
            lng: 16.0,
            lat: 48.0,
            geom_json: None,
            color: None,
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
            color: None,
        }];
        let v = fit(&feats, &styles(), None, 800, 600);
        assert!(v.is_some_and(|v| v.zoom < 15.0));
    }
}
