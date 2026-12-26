//! Cartographic print layout compositor: wraps a rendered map [`render::Raster`]
//! with a title banner, north arrow, dynamic scale bar and layer legend, plus the OSM
//! credit every map picture carries, using a pure-Rust, zero-dependency 5x7 bitmap font.
//!
//! Pure CPU, `#![forbid(unsafe_code)]`, panic-free, deterministic across OSes.
use crate::error::GisError;
use crate::render::{Raster, View, MAX_SIZE};
use crate::tiles;

/// Options controlling which cartographic chrome elements are drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrintLayout {
    /// Optional title banner added above the map frame.
    pub title: Option<String>,
    /// Draw a bottom-right legend box for visible vector layers.
    pub legend: bool,
    /// Draw a bottom-left scale bar computed from the view latitude and zoom.
    pub scale_bar: bool,
    /// Draw a top-right north arrow badge.
    pub north_arrow: bool,
}

impl PrintLayout {
    /// Standard print layout with all chrome enabled and an optional title.
    pub fn standard(title: Option<String>) -> Self {
        Self {
            title: title
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty()),
            legend: true,
            scale_bar: true,
            north_arrow: true,
        }
    }
}

/// One entry in the map legend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegendItem {
    pub label: String,
    pub color: (u8, u8, u8),
    pub count: usize,
}

const HEADER_H: u32 = 48;
const MAX_LEGEND_ITEMS: usize = 8;

/// Compose a print layout around `map`.
pub fn compose(
    map: &Raster,
    view: View,
    layout: &PrintLayout,
    legend: &[LegendItem],
) -> Result<Raster, GisError> {
    if map.width == 0 || map.height == 0 {
        return Err(GisError::InvalidInput(
            "layout input raster must be non-empty".to_string(),
        ));
    }
    let title = layout
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let header_h = if title.is_some() { HEADER_H } else { 0 };
    let out_h = map
        .height
        .checked_add(header_h)
        .ok_or_else(|| GisError::InvalidInput("layout height overflow".to_string()))?;
    if map.width > MAX_SIZE || out_h > MAX_SIZE {
        return Err(GisError::InvalidInput(format!(
            "layout output {w}x{out_h} exceeds {MAX_SIZE} px limit",
            w = map.width
        )));
    }

    let mut buf = PaintBuf::new(map.width, out_h);
    // Copy map pixels into the lower region.
    let row_bytes = (map.width as usize).saturating_mul(4);
    for y in 0..map.height {
        let src_start = (y as usize).saturating_mul(row_bytes);
        let dst_start = ((y + header_h) as usize).saturating_mul(row_bytes);
        if let (Some(src), Some(dst)) = (
            map.rgba.get(src_start..src_start + row_bytes),
            buf.px.get_mut(dst_start..dst_start + row_bytes),
        ) {
            dst.copy_from_slice(src);
        }
    }

    // 1. Title banner
    if let Some(text) = title {
        buf.fill_rect(0, 0, map.width as i32, header_h as i32, (18, 20, 26), 1.0);
        buf.fill_rect(
            0,
            header_h as i32 - 2,
            map.width as i32,
            2,
            (56, 189, 248),
            1.0,
        );
        let max_chars = ((map.width as i32 - 32).max(12) / 12) as usize;
        let clipped: String = text.chars().take(max_chars).collect();
        buf.draw_text(16, 17, &clipped, 2, (245, 247, 250));
    }

    let map_top = header_h as i32;
    let map_h = map.height as i32;
    let map_w = map.width as i32;

    // 2. North arrow (top-right inside map frame)
    if layout.north_arrow && map_w >= 80 && map_h >= 80 {
        let bx = map_w - 50;
        let by = map_top + 12;
        buf.fill_rect(bx, by, 38, 46, (16, 18, 24), 0.82);
        buf.stroke_rect(bx, by, 38, 46, (190, 198, 212));
        buf.draw_text(bx + 16, by + 6, "N", 1, (255, 255, 255));
        // Filled upward triangle
        let cx = bx + 19;
        let tip_y = by + 18;
        let base_y = by + 39;
        for dy in 0..=(base_y - tip_y) {
            let half = (dy * 8) / (base_y - tip_y).max(1);
            buf.fill_rect(cx - half, tip_y + dy, half * 2 + 1, 1, (255, 255, 255), 1.0);
        }
    }

    // 3. Scale bar (bottom-left inside map frame)
    if layout.scale_bar && map_w >= 160 && map_h >= 64 {
        let mpp = tiles::meters_per_pixel(view.lat, view.zoom);
        let max_bar = ((map_w as f32) * 0.25).clamp(60.0, 180.0);
        let (bar_m, bar_px) = tiles::nice_scale_bar(mpp, max_bar);
        let bar_w = (bar_px.round() as i32).clamp(24, map_w - 40);
        let label = if bar_m >= 1000.0 {
            format!("{:.0} km", bar_m / 1000.0)
        } else {
            format!("{:.0} m", bar_m)
        };
        let label_w = (label.chars().count() as i32) * 6;
        let pill_w = (bar_w + label_w + 26).min(map_w - 20);
        let pill_h = 26;
        let px = 12;
        let py = map_top + map_h - pill_h - 12;
        buf.fill_rect(px, py, pill_w, pill_h, (16, 18, 24), 0.82);
        buf.stroke_rect(px, py, pill_w, pill_h, (190, 198, 212));
        let bar_x = px + 8;
        let bar_y = py + 13;
        buf.fill_rect(bar_x, bar_y, bar_w, 3, (255, 255, 255), 1.0);
        buf.fill_rect(bar_x, bar_y - 4, 2, 10, (255, 255, 255), 1.0);
        buf.fill_rect(bar_x + bar_w - 2, bar_y - 4, 2, 10, (255, 255, 255), 1.0);
        buf.draw_text(bar_x + bar_w + 8, py + 10, &label, 1, (255, 255, 255));
    }

    // 4. Legend box (bottom-right inside map frame)
    if layout.legend && !legend.is_empty() && map_w >= 200 && map_h >= 100 {
        let shown: Vec<&LegendItem> = legend.iter().take(MAX_LEGEND_ITEMS).collect();
        let row_h = 16;
        let mut max_text = 6usize;
        let rows: Vec<(String, (u8, u8, u8))> = shown
            .iter()
            .map(|item| {
                let name: String = item.label.chars().take(22).collect();
                let line = format!("{name} ({})", item.count);
                max_text = max_text.max(line.chars().count());
                (line, item.color)
            })
            .collect();
        let box_w = ((max_text as i32) * 6 + 34).min(map_w / 2);
        let box_h = 22 + (rows.len() as i32) * row_h + 6;
        let bx = map_w - box_w - 12;
        let by = (map_top + map_h - box_h - 12).max(map_top + 64);
        buf.fill_rect(bx, by, box_w, box_h, (16, 18, 24), 0.85);
        buf.stroke_rect(bx, by, box_w, box_h, (190, 198, 212));
        buf.draw_text(bx + 8, by + 6, "LEGEND", 1, (56, 189, 248));
        for (idx, (line, col)) in rows.iter().enumerate() {
            let ry = by + 20 + (idx as i32) * row_h;
            buf.fill_rect(bx + 8, ry + 1, 10, 10, *col, 1.0);
            buf.stroke_rect(bx + 8, ry + 1, 10, 10, (255, 255, 255));
            buf.draw_text(bx + 24, ry + 3, line, 1, (240, 242, 248));
        }
    }

    Ok(Raster {
        width: map.width,
        height: out_h,
        rgba: buf.px,
    })
}

/// The credit OpenStreetMap's licence asks for, as opaque pixels for the
/// bottom right corner of a map picture `w` x `h`. Every renderer draws it
/// last; the print layout leaves this strip free.
pub fn credit_pixels(w: u32, h: u32) -> Vec<(i32, i32, (u8, u8, u8))> {
    const FULL: &str = "(c) OpenStreetMap contributors";
    let text_w = |t: &str| t.len() as u32 * 6 + 5;
    let text = if w >= text_w(FULL) { FULL } else { "(c) OSM" };
    let (tw, th) = (text_w(text), 11);
    if w < tw || h < th {
        return Vec::new();
    }
    let mut buf = PaintBuf::new(tw, th);
    buf.fill_rect(0, 0, tw as i32, th as i32, (16, 18, 24), 1.0);
    buf.draw_text(3, 2, text, 1, (225, 228, 235));
    let (x0, y0) = ((w - tw) as i32, (h - th) as i32);
    buf.px
        .as_chunks::<4>()
        .0
        .iter()
        .zip(0..)
        .map(|(p, i)| (x0 + i % tw as i32, y0 + i / tw as i32, (p[0], p[1], p[2])))
        .collect()
}

struct PaintBuf {
    w: i32,
    h: i32,
    px: Vec<u8>,
}

impl PaintBuf {
    fn new(w: u32, h: u32) -> Self {
        let len = (w as usize).saturating_mul(h as usize).saturating_mul(4);
        Self {
            w: w as i32,
            h: h as i32,
            px: vec![0u8; len],
        }
    }

    fn blend(&mut self, x: i32, y: i32, col: (u8, u8, u8), alpha: f32) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return;
        }
        let i = ((y as usize) * (self.w as usize) + (x as usize)) * 4;
        if let Some(p) = self.px.get_mut(i..i + 4) {
            let a = alpha.clamp(0.0, 1.0);
            let inv = 1.0 - a;
            p[0] = (p[0] as f32 * inv + col.0 as f32 * a).round() as u8;
            p[1] = (p[1] as f32 * inv + col.1 as f32 * a).round() as u8;
            p[2] = (p[2] as f32 * inv + col.2 as f32 * a).round() as u8;
            p[3] = 255;
        }
    }

    fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, col: (u8, u8, u8), alpha: f32) {
        for py in y..y.saturating_add(h) {
            for px in x..x.saturating_add(w) {
                self.blend(px, py, col, alpha);
            }
        }
    }

    fn stroke_rect(&mut self, x: i32, y: i32, w: i32, h: i32, col: (u8, u8, u8)) {
        self.fill_rect(x, y, w, 1, col, 1.0);
        self.fill_rect(x, y + h - 1, w, 1, col, 1.0);
        self.fill_rect(x, y, 1, h, col, 1.0);
        self.fill_rect(x + w - 1, y, 1, h, col, 1.0);
    }

    fn draw_text(&mut self, x: i32, y: i32, text: &str, scale: i32, col: (u8, u8, u8)) {
        let s = scale.max(1);
        let mut cursor = x;
        for ch in text.chars() {
            let glyph = glyph_5x7(ch);
            for (row_idx, row_bits) in glyph.iter().enumerate() {
                for bit in 0..5 {
                    if (row_bits >> (4 - bit)) & 1 == 1 {
                        self.fill_rect(cursor + bit * s, y + (row_idx as i32) * s, s, s, col, 1.0);
                    }
                }
            }
            cursor = cursor.saturating_add(6 * s);
        }
    }
}

/// Draw crisp 5x7 ASCII bitmap text directly onto a [`Raster`].
pub(crate) fn draw_text_on_raster(
    raster: &mut Raster,
    x: i32,
    y: i32,
    text: &str,
    scale: i32,
    col: (u8, u8, u8),
) {
    let mut buf = PaintBuf {
        w: raster.width as i32,
        h: raster.height as i32,
        px: std::mem::take(&mut raster.rgba),
    };
    buf.draw_text(x, y, text, scale, col);
    raster.rgba = buf.px;
}

/// Minimal 5x7 ASCII bitmap font (uppercase + digits + common punctuation).
/// Lowercase maps to uppercase; unknown characters render as a space.
fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x12, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
        '3' => [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x0E, 0x10, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x01, 0x0E],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '_' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1F],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        ',' => [0x00, 0x00, 0x00, 0x00, 0x04, 0x04, 0x08],
        ':' => [0x00, 0x0C, 0x0C, 0x00, 0x0C, 0x0C, 0x00],
        '/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        '!' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04],
        _ => [0x00; 7],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_map(w: u32, h: u32) -> Raster {
        Raster {
            width: w,
            height: h,
            rgba: [5u8, 5, 7, 255].repeat((w * h) as usize),
        }
    }

    fn vienna_view() -> View {
        View {
            lng: 16.3738,
            lat: 48.2082,
            zoom: 15.0,
        }
    }

    #[test]
    fn compose_adds_title_banner_and_chrome() {
        let map = sample_map(400, 300);
        let legend = vec![LegendItem {
            label: "Pharmacies".to_string(),
            color: (220, 40, 60),
            count: 29,
        }];
        let out = compose(
            &map,
            vienna_view(),
            &PrintLayout::standard(Some("Vienna Pharmacies".to_string())),
            &legend,
        );
        assert!(out.is_ok(), "{out:?}");
        if let Ok(r) = out {
            assert_eq!(r.width, 400);
            assert_eq!(r.height, 300 + HEADER_H);
            // Accent rule under title banner
            assert_eq!(r.rgb(10, HEADER_H - 1), Some((56, 189, 248)));
            // Valid PNG encoding
            let png = r.to_png();
            assert!(png.is_ok());
            assert!(png
                .map(|b| b.starts_with(&[137, 80, 78, 71]))
                .unwrap_or(false));
        }
    }

    #[test]
    fn compose_without_title_keeps_map_dimensions() {
        let map = sample_map(320, 240);
        let out = compose(&map, vienna_view(), &PrintLayout::standard(None), &[]);
        assert!(out.is_ok());
        if let Ok(r) = out {
            assert_eq!(r.width, 320);
            assert_eq!(r.height, 240);
        }
    }

    #[test]
    fn compose_rejects_oversized_height() {
        let map = sample_map(64, MAX_SIZE);
        let out = compose(
            &map,
            vienna_view(),
            &PrintLayout::standard(Some("Too tall".to_string())),
            &[],
        );
        assert!(out.is_err());
    }

    #[test]
    fn bitmap_text_handles_non_ascii_without_panic() {
        let map = sample_map(320, 200);
        let out = compose(
            &map,
            vienna_view(),
            &PrintLayout::standard(Some("Wien: Stephansplatz / 日本語".to_string())),
            &[],
        );
        assert!(out.is_ok());
    }
}
