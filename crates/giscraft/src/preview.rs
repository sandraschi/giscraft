//! Fit and headless BMP preview shared by the canvas and `--smoke`.
#[allow(unused_imports)]
use super::*;

/// Fit visible features into a WxH view. Shared by the canvas and the
/// headless BMP preview so pixels and preview agree. None when empty.
/// With `only`, frames just that layer (Zoom to layer).
pub(crate) fn fit_view(
    features: &[store::StoredFeature],
    layers: &[LayerRow],
    width: f32,
    height: f32,
    only: Option<&str>,
) -> Option<(f64, f64, f32)> {
    let visible = |id: &str| {
        only.is_none_or(|o| o == id)
            && layers
                .iter()
                .find(|l| l.id == id)
                .map(|l| l.visible)
                .unwrap_or(false)
    };
    let mut min_lng = f64::INFINITY;
    let mut max_lng = f64::NEG_INFINITY;
    let mut min_lat = f64::INFINITY;
    let mut max_lat = f64::NEG_INFINITY;
    let mut any = false;
    for feat in features {
        if !visible(feat.layer_id.as_str()) {
            continue;
        }
        if !feat.lng.is_finite() || !feat.lat.is_finite() {
            continue;
        }
        any = true;
        min_lng = min_lng.min(feat.lng);
        max_lng = max_lng.max(feat.lng);
        min_lat = min_lat.min(feat.lat);
        max_lat = max_lat.max(feat.lat);
        // Lines and polygons fit their whole extent, not just the centroid
        // (a ring road fitted to its centre point opened at z19 on empty streets).
        for (lng, lat) in geom_parts(feat).iter().flat_map(Part::outline) {
            min_lng = min_lng.min(lng);
            max_lng = max_lng.max(lng);
            min_lat = min_lat.min(lat);
            max_lat = max_lat.max(lat);
        }
    }
    if !any {
        return None;
    }
    tiles::fit_view(min_lng, min_lat, max_lng, max_lat, width, height)
}

/// Headless BMP preview (24-bit, hand-rolled): same `project` math as the
/// canvas, XYZ tiles under per-layer colors. Lets a windowless session see
/// the map. `with_tiles=false` keeps unit tests offline; smoke passes true.
pub(crate) fn render_preview(
    features: &[store::StoredFeature],
    layers: &[LayerRow],
    width: u32,
    height: u32,
    with_tiles: bool,
    template: &str,
) -> Result<Vec<u8>, String> {
    if width == 0 || height == 0 || width > 4096 || height > 4096 {
        return Err("preview size must be 1..4096".to_string());
    }
    let rect = egui::Rect::from_min_size(
        egui::Pos2::ZERO,
        egui::Vec2::new(width as f32, height as f32),
    );
    let (clng, clat, zoom) = fit_view(features, layers, width as f32, height as f32, None)
        .unwrap_or((16.3738, 48.2082, 15.0));
    // BGR pixels, near-black bg.
    let mut px = vec![8_u8; (width as usize) * (height as usize) * 3];
    for y in 0..height {
        for x in 0..width {
            let i = ((y * width + x) * 3) as usize;
            px[i] = 7;
            px[i + 1] = 5;
            px[i + 2] = 5;
        }
    }
    // Pixel writer: explicit buffer param so helpers stay borrow-free.
    let plot = |px: &mut [u8], x: i32, y: i32, b: u8, g: u8, r: u8| {
        if x < 0 || y < 0 || x >= width as i32 || y >= height as i32 {
            return;
        }
        // BMP rows are bottom-up.
        let i = (((height as i32 - 1 - y) as u32 * width + x as u32) * 3) as usize;
        if i + 2 < px.len() {
            px[i] = b;
            px[i + 1] = g;
            px[i + 2] = r;
        }
    };
    let blend_over = |px: &mut [u8], x: i32, y: i32, b: u8, g: u8, r: u8| {
        if x < 0 || y < 0 || x >= width as i32 || y >= height as i32 {
            return;
        }
        let i = (((height as i32 - 1 - y) as u32 * width + x as u32) * 3) as usize;
        if i + 2 < px.len() {
            // 35% foreground over background, integer math, no overflow.
            px[i] = ((b as u32 * 35 + px[i] as u32 * 65) / 100) as u8;
            px[i + 1] = ((g as u32 * 35 + px[i + 1] as u32 * 65) / 100) as u8;
            px[i + 2] = ((r as u32 * 35 + px[i + 2] as u32 * 65) / 100) as u8;
        }
    };
    // DDA segment rasterizer over an explicit buffer.
    let seg = |px: &mut [u8], x0: i32, y0: i32, x1: i32, y1: i32, b: u8, g: u8, r: u8| {
        let steps = (x1 - x0).abs().max((y1 - y0).abs()).max(1);
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            plot(
                px,
                (x0 as f32 + (x1 - x0) as f32 * t).round() as i32,
                (y0 as f32 + (y1 - y0) as f32 * t).round() as i32,
                b,
                g,
                r,
            );
        }
    };
    // Half-space triangle fill over an explicit buffer (either winding).
    let fill_tri = |px: &mut [u8],
                    ax: i32,
                    ay: i32,
                    bx: i32,
                    by: i32,
                    cx: i32,
                    cy: i32,
                    b: u8,
                    g: u8,
                    r: u8| {
        let edge = |px0: i32, py0: i32, qx: i32, qy: i32, rx: i32, ry: i32| {
            (rx - px0) * (qy - py0) - (ry - py0) * (qx - px0)
        };
        let area = edge(ax, ay, bx, by, cx, cy);
        if area == 0 {
            return;
        }
        let min_x = ax.min(bx).min(cx).max(0);
        let max_x = (ax.max(bx).max(cx) + 1).min(width as i32 - 1);
        let min_y = ay.min(by).min(cy).max(0);
        let max_y = (ay.max(by).max(cy) + 1).min(height as i32 - 1);
        for py in min_y..=max_y {
            for qx in min_x..=max_x {
                let w0 = edge(bx, by, cx, cy, qx, py);
                let w1 = edge(cx, cy, ax, ay, qx, py);
                let w2 = edge(ax, ay, bx, by, qx, py);
                let inside = if area > 0 {
                    w0 >= 0 && w1 >= 0 && w2 >= 0
                } else {
                    w0 <= 0 && w1 <= 0 && w2 <= 0
                };
                if inside {
                    blend_over(px, qx, py, b, g, r);
                }
            }
        }
    };
    // Tiles first (best-effort: any failure leaves dark bg, never aborts).
    // Pull-model: iterate destination pixels inside each tile's screen
    // rect and sample the source (nearest). Push-model (one plot per
    // source pixel) leaves subpixel gaps at non-integer zooms.
    if with_tiles {
        let tile_z = (zoom.floor() as i64).clamp(0, 19) as u8;
        let (wlng, nlat) = unproject(rect.min, clng, clat, zoom, &rect);
        let (elng, slat) = unproject(rect.max, clng, clat, zoom, &rect);
        if let Ok(list) = tiles::bbox_to_tiles(wlng, slat, elng, nlat, tile_z) {
            for t in list {
                let png = match tiles::fetch_tile_png_as(t, template) {
                    Ok(png) => png,
                    Err(_) => continue,
                };
                let (tw, th, rgba) = match tiles::decode_png_rgba(&png) {
                    Ok(v) => v,
                    Err(_) => continue,
                };
                let (tmin_lng, tmin_lat, tmax_lng, tmax_lat) = tiles::tile_bounds(t);
                let a = project(tmin_lng, tmax_lat, clng, clat, zoom, &rect);
                let b = project(tmax_lng, tmin_lat, clng, clat, zoom, &rect);
                let x0 = a.x.floor() as i32;
                let x1 = b.x.ceil() as i32;
                let y0 = a.y.floor() as i32;
                let y1 = b.y.ceil() as i32;
                let denom_x = (b.x - a.x).max(1.0);
                let denom_y = (b.y - a.y).max(1.0);
                for dy in y0..=y1 {
                    for dx in x0..=x1 {
                        let sxx = (((dx as f32 - a.x) / denom_x * tw as f32) as i64)
                            .clamp(0, tw as i64 - 1) as u32;
                        let syy = (((dy as f32 - a.y) / denom_y * th as f32) as i64)
                            .clamp(0, th as i64 - 1) as u32;
                        let si = ((syy * tw + sxx) * 4) as usize;
                        if si + 2 < rgba.len() {
                            plot(&mut px, dx, dy, rgba[si + 2], rgba[si + 1], rgba[si]);
                        }
                    }
                }
            }
        }
    }
    for feat in features {
        let vis = layers
            .iter()
            .find(|l| l.id == feat.layer_id)
            .map(|l| l.visible)
            .unwrap_or(false);
        if !vis {
            continue;
        }
        // Stored color wins, else the palette (same rule as the canvas).
        let c = layer_draw_color(layers, feat.layer_id.as_str());
        let (cr, cg, cb) = (c.r(), c.g(), c.b());
        for part in geom_parts(feat) {
            match part {
                Part::Poly(rings) => {
                    // Ear-clipped fill first, outline on top.
                    let (ring, tris) = triangulate::fill(&rings);
                    for t in tris.as_chunks::<3>().0 {
                        let [ia, ib, ic] = *t;
                        if let (Some(a), Some(b), Some(c)) =
                            (ring.get(ia), ring.get(ib), ring.get(ic))
                        {
                            let pa = project(a.0, a.1, clng, clat, zoom, &rect);
                            let pb = project(b.0, b.1, clng, clat, zoom, &rect);
                            let pc = project(c.0, c.1, clng, clat, zoom, &rect);
                            fill_tri(
                                &mut px,
                                pa.x.round() as i32,
                                pa.y.round() as i32,
                                pb.x.round() as i32,
                                pb.y.round() as i32,
                                pc.x.round() as i32,
                                pc.y.round() as i32,
                                cb,
                                cg,
                                cr,
                            );
                        }
                    }
                    for ring in &rings {
                        let pts: Vec<(i32, i32)> = ring
                            .iter()
                            .map(|(lng, lat)| {
                                let p = project(*lng, *lat, clng, clat, zoom, &rect);
                                (p.x.round() as i32, p.y.round() as i32)
                            })
                            .collect();
                        for w in pts.windows(2) {
                            seg(&mut px, w[0].0, w[0].1, w[1].0, w[1].1, cb, cg, cr);
                        }
                    }
                }
                Part::Line(line) => {
                    let pts: Vec<(i32, i32)> = line
                        .iter()
                        .map(|(lng, lat)| {
                            let p = project(*lng, *lat, clng, clat, zoom, &rect);
                            (p.x.round() as i32, p.y.round() as i32)
                        })
                        .collect();
                    let n = pts.len();
                    for i in 0..n.saturating_sub(1) {
                        seg(
                            &mut px,
                            pts[i].0,
                            pts[i].1,
                            pts[i + 1].0,
                            pts[i + 1].1,
                            cb,
                            cg,
                            cr,
                        );
                    }
                }
                Part::Point(lng, lat) => {
                    let pos = project(lng, lat, clng, clat, zoom, &rect);
                    let cx = pos.x.round() as i32;
                    let cy = pos.y.round() as i32;
                    // 4px disk.
                    for dy in -2..=2 {
                        for dx in -2..=2 {
                            if dx * dx + dy * dy <= 6 {
                                plot(&mut px, cx + dx, cy + dy, cb, cg, cr);
                            }
                        }
                    }
                }
            }
        }
    }
    for (x, y, (r, g, b)) in giscraft_core::layout::credit_pixels(width, height) {
        plot(&mut px, x, y, b, g, r);
    }
    // BMP file: 14-byte header + 40-byte DIB + BGR rows (padded to 4).
    let row_stride = (width * 3).div_ceil(4) * 4;
    let img_size = row_stride * height;
    let file_size = 14 + 40 + img_size;
    let mut out = Vec::with_capacity(file_size as usize);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&file_size.to_le_bytes());
    out.extend_from_slice(&[0, 0, 0, 0, 54, 0, 0, 0]);
    out.extend_from_slice(&[40, 0, 0, 0]);
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&height.to_le_bytes());
    out.extend_from_slice(&[1, 0, 24, 0, 0, 0, 0, 0]);
    out.extend_from_slice(&img_size.to_le_bytes());
    out.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    let pad = (row_stride - width * 3) as usize;
    for row in 0..height {
        let start = (row * width * 3) as usize;
        out.extend_from_slice(&px[start..start + (width * 3) as usize]);
        out.extend_from_slice(&vec![0_u8; pad]);
    }
    Ok(out)
}
