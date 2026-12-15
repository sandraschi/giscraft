//! Pure-Rust 2D DEM hillshade and exponential valley-haze RGBA renderer.
//!
//! Reads standard Esri ASCII Grid (`.asc`) elevation rasters, computes Horn's
//! 3x3 gradient hillshade illuminated by `(azimuth_deg, altitude_deg)`, and
//! blends exponential valley haze for hiking/terrain readability. Zero new
//! dependencies, `#![forbid(unsafe_code)]`, panic-free.
use crate::error::GisError;
use crate::render::{Raster, MAX_SIZE};
use serde::{Deserialize, Serialize};

/// Regular elevation grid (meters, row-major top-down).
#[derive(Debug, Clone, PartialEq)]
pub struct DemGrid {
    pub width: usize,
    pub height: usize,
    pub cell_size_m: f64,
    pub nodata: Option<f64>,
    pub elevations: Vec<f64>,
}

/// Summary statistics of a DEM grid.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DemStats {
    pub width: usize,
    pub height: usize,
    pub min_elev_m: f64,
    pub max_elev_m: f64,
}

/// Illumination and valley-haze configuration.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HillshadeConfig {
    /// Sun azimuth in degrees clockwise from north (default 315, NW).
    pub azimuth_deg: f64,
    /// Sun elevation above horizon in degrees (default 45).
    pub altitude_deg: f64,
    /// Vertical exaggeration factor (default 1.0).
    pub z_factor: f64,
    /// Valley-haze strength 0..=1 (default 0.35).
    pub haze_strength: f32,
    /// Exponential decay rate with normalized elevation (default 3.0).
    pub haze_decay: f64,
}

impl Default for HillshadeConfig {
    fn default() -> Self {
        Self {
            azimuth_deg: 315.0,
            altitude_deg: 45.0,
            z_factor: 1.0,
            haze_strength: 0.35,
            haze_decay: 3.0,
        }
    }
}

impl HillshadeConfig {
    pub fn validate(&self) -> Result<(), GisError> {
        if !self.azimuth_deg.is_finite()
            || !self.altitude_deg.is_finite()
            || !(0.0..=90.0).contains(&self.altitude_deg)
        {
            return Err(GisError::InvalidInput(
                "altitude_deg must be finite in 0..=90".to_string(),
            ));
        }
        if !self.z_factor.is_finite() || self.z_factor <= 0.0 || self.z_factor > 100.0 {
            return Err(GisError::InvalidInput(
                "z_factor must be in (0, 100]".to_string(),
            ));
        }
        if !self.haze_strength.is_finite() || !(0.0..=1.0).contains(&self.haze_strength) {
            return Err(GisError::InvalidInput(
                "haze_strength must be in 0..=1".to_string(),
            ));
        }
        if !self.haze_decay.is_finite() || self.haze_decay < 0.0 || self.haze_decay > 50.0 {
            return Err(GisError::InvalidInput(
                "haze_decay must be in 0..=50".to_string(),
            ));
        }
        Ok(())
    }
}

impl DemGrid {
    /// Parse an Esri ASCII Grid (`.asc`) elevation file.
    pub fn parse_esri_ascii(text: &str) -> Result<Self, GisError> {
        let mut ncols: Option<usize> = None;
        let mut nrows: Option<usize> = None;
        let mut cellsize: Option<f64> = None;
        let mut nodata: Option<f64> = None;
        let mut elevations = Vec::new();

        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let mut parts = trimmed.split_whitespace();
            let Some(first) = parts.next() else {
                continue;
            };
            match first.to_ascii_lowercase().as_str() {
                "ncols" => {
                    ncols = parts.next().and_then(|v| v.parse::<usize>().ok());
                    continue;
                }
                "nrows" => {
                    nrows = parts.next().and_then(|v| v.parse::<usize>().ok());
                    continue;
                }
                "xllcorner" | "yllcorner" | "xllcenter" | "yllcenter" => {
                    continue;
                }
                "cellsize" => {
                    cellsize = parts.next().and_then(|v| v.parse::<f64>().ok());
                    continue;
                }
                "nodata_value" => {
                    nodata = parts.next().and_then(|v| v.parse::<f64>().ok());
                    continue;
                }
                _ => {}
            }
            for tok in std::iter::once(first).chain(parts) {
                let val = tok.parse::<f64>().map_err(|_| {
                    GisError::InvalidInput(format!("invalid elevation token: {tok}"))
                })?;
                if !val.is_finite() {
                    return Err(GisError::InvalidInput(
                        "non-finite elevation value".to_string(),
                    ));
                }
                elevations.push(val);
            }
        }

        let (Some(w), Some(h)) = (ncols, nrows) else {
            return Err(GisError::InvalidInput(
                "Esri ASCII DEM missing ncols or nrows".to_string(),
            ));
        };
        if w < 2 || h < 2 || w > MAX_SIZE as usize || h > MAX_SIZE as usize {
            return Err(GisError::InvalidInput(format!(
                "DEM dimensions {w}x{h} must be 2..={MAX_SIZE}"
            )));
        }
        let cell_size_m = cellsize.unwrap_or(30.0);
        if !cell_size_m.is_finite() || cell_size_m <= 0.0 {
            return Err(GisError::InvalidInput(
                "cellsize must be positive and finite".to_string(),
            ));
        }
        let expected = w
            .checked_mul(h)
            .ok_or_else(|| GisError::InvalidInput("DEM size overflow".to_string()))?;
        if elevations.len() != expected {
            return Err(GisError::InvalidInput(format!(
                "DEM expected {expected} cells ({w}x{h}), got {}",
                elevations.len()
            )));
        }
        Ok(Self {
            width: w,
            height: h,
            cell_size_m,
            nodata,
            elevations,
        })
    }

    fn is_nodata(&self, v: f64) -> bool {
        self.nodata.is_some_and(|nd| (v - nd).abs() < 1e-6)
    }

    fn at(&self, x: usize, y: usize) -> f64 {
        let cx = x.min(self.width - 1);
        let cy = y.min(self.height - 1);
        self.elevations
            .get(cy * self.width + cx)
            .copied()
            .unwrap_or(0.0)
    }

    /// Min and max valid elevations in the grid.
    pub fn stats(&self) -> Option<DemStats> {
        let mut min_e = f64::INFINITY;
        let mut max_e = f64::NEG_INFINITY;
        for &e in &self.elevations {
            if !self.is_nodata(e) {
                min_e = min_e.min(e);
                max_e = max_e.max(e);
            }
        }
        if min_e.is_finite() && max_e.is_finite() {
            Some(DemStats {
                width: self.width,
                height: self.height,
                min_elev_m: min_e,
                max_elev_m: max_e,
            })
        } else {
            None
        }
    }
}

/// Render Horn's 3x3 hillshade + exponential valley haze to an RGBA [`Raster`].
pub fn render_hillshade(
    dem: &DemGrid,
    cfg: &HillshadeConfig,
) -> Result<(Raster, DemStats), GisError> {
    cfg.validate()?;
    let stats = dem
        .stats()
        .ok_or_else(|| GisError::InvalidInput("DEM contains no valid elevations".to_string()))?;
    let w = dem.width;
    let h = dem.height;
    let zenith = (90.0 - cfg.altitude_deg).to_radians();
    // Convert compass azimuth (0=N, clockwise) to math angle.
    let az_rad = (360.0 - cfg.azimuth_deg + 90.0).to_radians();
    let span = (stats.max_elev_m - stats.min_elev_m).max(1.0);
    let mut rgba = vec![0u8; w * h * 4];

    for y in 0..h {
        let ym = y.saturating_sub(1);
        let yp = (y + 1).min(h - 1);
        for x in 0..w {
            let center = dem.at(x, y);
            let out_i = (y * w + x) * 4;
            if dem.is_nodata(center) {
                continue;
            }
            let xm = x.saturating_sub(1);
            let xp = (x + 1).min(w - 1);
            let sample = |sx: usize, sy: usize| {
                let v = dem.at(sx, sy);
                if dem.is_nodata(v) {
                    center
                } else {
                    v
                }
            };
            let a = sample(xm, ym);
            let b = sample(x, ym);
            let c = sample(xp, ym);
            let d = sample(xm, y);
            let f = sample(xp, y);
            let g = sample(xm, yp);
            let hv = sample(x, yp);
            let iv = sample(xp, yp);

            let dz_dx = ((c + 2.0 * f + iv) - (a + 2.0 * d + g)) / (8.0 * dem.cell_size_m);
            let dz_dy = ((g + 2.0 * hv + iv) - (a + 2.0 * b + c)) / (8.0 * dem.cell_size_m);
            let slope = (cfg.z_factor * (dz_dx * dz_dx + dz_dy * dz_dy).sqrt()).atan();
            let aspect = if dz_dx != 0.0 || dz_dy != 0.0 {
                dz_dy.atan2(-dz_dx)
            } else {
                0.0
            };

            let illum = (zenith.cos() * slope.cos()
                + zenith.sin() * slope.sin() * (az_rad - aspect).cos())
            .clamp(0.0, 1.0);
            let shade = (illum * 255.0).round() as u8;

            // Exponential valley haze: strongest at lowest elevation, fades on peaks.
            let norm_e = ((center - stats.min_elev_m) / span).clamp(0.0, 1.0);
            let haze = (f64::from(cfg.haze_strength) * (-cfg.haze_decay * norm_e).exp())
                .clamp(0.0, 1.0) as f32;
            let inv = 1.0 - haze;
            let r = (f32::from(shade) * inv + 200.0 * haze).round() as u8;
            let g_c = (f32::from(shade) * inv + 215.0 * haze).round() as u8;
            let b_c = (f32::from(shade) * inv + 235.0 * haze).round() as u8;

            if let Some(p) = rgba.get_mut(out_i..out_i + 4) {
                p[0] = r;
                p[1] = g_c;
                p[2] = b_c;
                p[3] = 255;
            }
        }
    }

    Ok((
        Raster {
            width: w as u32,
            height: h as u32,
            rgba,
        },
        stats,
    ))
}

/// Alpha-blend a hillshade/haze RGBA overlay onto a base map [`Raster`].
pub fn composite_over(base: &Raster, overlay: &Raster, alpha: f32) -> Result<Raster, GisError> {
    if base.width == 0 || base.height == 0 || overlay.width == 0 || overlay.height == 0 {
        return Err(GisError::InvalidInput(
            "composite inputs must be non-empty".to_string(),
        ));
    }
    let a_scale = alpha.clamp(0.0, 1.0);
    let mut out = base.rgba.clone();
    let bw = base.width as usize;
    let bh = base.height as usize;
    let ow = overlay.width as usize;
    let oh = overlay.height as usize;
    for y in 0..bh {
        let oy = (y * oh) / bh;
        for x in 0..bw {
            let ox = (x * ow) / bw;
            let oi = (oy * ow + ox) * 4;
            let bi = (y * bw + x) * 4;
            if let (Some(op), Some(bp)) = (overlay.rgba.get(oi..oi + 4), out.get_mut(bi..bi + 4)) {
                let eff = (f32::from(op[3]) / 255.0) * a_scale;
                let inv = 1.0 - eff;
                bp[0] = (f32::from(bp[0]) * inv + f32::from(op[0]) * eff).round() as u8;
                bp[1] = (f32::from(bp[1]) * inv + f32::from(op[1]) * eff).round() as u8;
                bp[2] = (f32::from(bp[2]) * inv + f32::from(op[2]) * eff).round() as u8;
                bp[3] = 255;
            }
        }
    }
    Ok(Raster {
        width: base.width,
        height: base.height,
        rgba: out,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_asc() -> &'static str {
        "ncols 4\nnrows 4\nxllcorner 16.3\nyllcorner 48.2\ncellsize 30\nNODATA_value -9999\n\
         100 110 120 130\n\
         120 150 180 160\n\
         140 200 260 210\n\
         130 160 190 150\n"
    }

    #[test]
    fn parses_esri_ascii_and_renders_hillshade_with_haze() {
        let dem = DemGrid::parse_esri_ascii(sample_asc());
        assert!(dem.is_ok(), "{dem:?}");
        if let Ok(grid) = dem {
            let rendered = render_hillshade(&grid, &HillshadeConfig::default());
            assert!(rendered.is_ok(), "{rendered:?}");
            if let Ok((raster, stats)) = rendered {
                assert_eq!(stats.min_elev_m, 100.0);
                assert_eq!(stats.max_elev_m, 260.0);
                assert_eq!(raster.width, 4);
                assert_eq!(raster.height, 4);
                // Valley pixel has stronger blue haze tint than peak pixel.
                let valley = raster.rgb(0, 0).unwrap_or((0, 0, 0));
                assert!(valley.2 >= valley.0, "valley={valley:?}");
                assert!(raster.to_png().is_ok());
            }
        }
    }

    #[test]
    fn composite_blends_overlay_onto_base_map() {
        let base = Raster {
            width: 8,
            height: 8,
            rgba: [20u8, 40, 60, 255].repeat(64),
        };
        let overlay = Raster {
            width: 4,
            height: 4,
            rgba: [200u8, 200, 200, 255].repeat(16),
        };
        let out = composite_over(&base, &overlay, 0.5);
        assert!(out.is_ok());
        if let Ok(r) = out {
            assert_eq!(r.rgb(0, 0), Some((110, 120, 130)));
        }
    }

    #[test]
    fn rejects_invalid_dem_and_config() {
        assert!(DemGrid::parse_esri_ascii("ncols 2\nnrows 2\n1 2\n").is_err());
        let bad = HillshadeConfig {
            altitude_deg: 120.0,
            ..HillshadeConfig::default()
        };
        assert!(bad.validate().is_err());
    }
}
