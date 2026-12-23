//! Interactive pure-Rust 3D perspective cityscape of Vienna Alsergrund (9. Bezirk)
//! for the GISCraft Start Page hero card.
//!
//! Renders real Alsergrund geography (Donaukanal, Liechtensteinpark, Sigmund-Freud-Park,
//! Währinger Gürtel, Porzellangasse, Alserbachstraße) and depth-sorted 3D extruded
//! Gründerzeit blocks + iconic landmarks (Votivkirche twin spires, AKH twin towers,
//! Palais Liechtenstein, Volksoper, Servitenkirche copper dome, Franz-Josefs-Bahnhof)
//! directly on `egui::Painter` with zero external 3D dependencies.

use craft_biz_ui::skins::SkinPalette;
use eframe::egui::{
    self, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Vec2,
};

/// Reference center of Vienna Alsergrund (9. Bezirk) in WGS84.
pub const ORIGIN_LAT: f64 = 48.2215;
pub const ORIGIN_LNG: f64 = 16.3575;

/// A clickable 3D landmark in Vienna Alsergrund.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LandmarkHit {
    pub name: &'static str,
    pub lat: f64,
    pub lng: f64,
}

/// Interactive camera state for the Alsergrund 3D hero viewport.
#[derive(Debug, Clone)]
pub struct AlsergrundView {
    /// Horizontal orbit angle in radians.
    pub yaw: f32,
    /// Vertical tilt angle in radians (0.28..=1.05).
    pub pitch: f32,
    /// True once the user drags the camera (pauses gentle auto-orbit).
    pub user_orbited: bool,
}

impl Default for AlsergrundView {
    fn default() -> Self {
        Self {
            yaw: -0.46,
            pitch: 0.34,
            user_orbited: false,
        }
    }
}

#[derive(Clone, Copy)]
enum RoofStyle {
    Flat,
    Gable,
    CopperDome,
    TwinSpires,
}

#[derive(Clone, Copy)]
struct BlockSpec {
    /// Local East (m) and North (m) from Alsergrund origin.
    x: f32,
    z: f32,
    /// Width (E-W m), depth (N-S m), height (m).
    w: f32,
    d: f32,
    h: f32,
    roof: RoofStyle,
    /// Distinct tint group: 0 = Gründerzeit, 1 = Landmark stone, 2 = Glass/modern (AKH), 3 = Baroque ochre.
    material: u8,
}

#[derive(Clone, Copy)]
struct LandmarkSpec {
    name: &'static str,
    lat: f64,
    lng: f64,
    /// Visual beacon height above ground (m).
    height_m: f32,
}

const LANDMARKS: &[LandmarkSpec] = &[
    LandmarkSpec {
        name: "Votivkirche",
        lat: 48.2153,
        lng: 16.3586,
        height_m: 112.0,
    },
    LandmarkSpec {
        name: "AKH Wien",
        lat: 48.2206,
        lng: 16.3469,
        height_m: 102.0,
    },
    LandmarkSpec {
        name: "Palais Liechtenstein",
        lat: 48.2223,
        lng: 16.3596,
        height_m: 54.0,
    },
    LandmarkSpec {
        name: "Volksoper Wien",
        lat: 48.2244,
        lng: 16.3501,
        height_m: 62.0,
    },
    LandmarkSpec {
        name: "Servitenkirche",
        lat: 48.2194,
        lng: 16.3647,
        height_m: 74.0,
    },
    LandmarkSpec {
        name: "Franz-Josefs-Bahnhof",
        lat: 48.2265,
        lng: 16.3608,
        height_m: 56.0,
    },
];

/// Convert WGS84 `(lat, lng)` to local Alsergrund meters `(east_m, north_m)`.
pub fn wgs84_to_local(lat: f64, lng: f64) -> (f32, f32) {
    let m_per_deg_lat = 111_195.0;
    let m_per_deg_lng = 111_195.0 * ORIGIN_LAT.to_radians().cos();
    let east = ((lng - ORIGIN_LNG) * m_per_deg_lng) as f32;
    let north = ((lat - ORIGIN_LAT) * m_per_deg_lat) as f32;
    (east, north)
}

#[derive(Clone, Copy)]
struct Camera {
    yaw: f32,
    pitch: f32,
    dist: f32,
    focal: f32,
    center: Pos2,
}

impl Camera {
    fn new(rect: Rect, yaw: f32, pitch: f32) -> Self {
        Self {
            yaw,
            pitch,
            dist: 2150.0,
            focal: rect.width().min(rect.height() * 2.3) * 1.24,
            center: Pos2::new(
                rect.center().x - rect.width() * 0.03,
                rect.center().y + rect.height() * 0.24,
            ),
        }
    }

    /// Project a 3D world point `(east, up, north)` to `(screen_pos, camera_depth)`.
    fn project(&self, x: f32, y: f32, z: f32) -> Option<(Pos2, f32)> {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        // Rotate around Y (yaw)
        let rx = x * cy - z * sy;
        let rz = x * sy + z * cy;
        // Tilt around X (pitch)
        let ry = y * cp - rz * sp;
        let depth = self.dist + (y * sp + rz * cp);
        if depth < 120.0 {
            return None;
        }
        let scale = self.focal / depth;
        Some((
            Pos2::new(self.center.x + rx * scale, self.center.y - ry * scale),
            depth,
        ))
    }
}

fn alsergrund_blocks() -> Vec<BlockSpec> {
    let (vx, vz) = wgs84_to_local(48.2153, 16.3586);
    let (ax, az) = wgs84_to_local(48.2206, 16.3469);
    let (px, pz) = wgs84_to_local(48.2223, 16.3596);
    let (ox, oz) = wgs84_to_local(48.2244, 16.3501);
    let (sx, sz) = wgs84_to_local(48.2194, 16.3647);
    let (fx, fz) = wgs84_to_local(48.2265, 16.3608);

    vec![
        // --- Hero Landmarks ---
        // Votivkirche: Gothic nave + twin spires
        BlockSpec {
            x: vx,
            z: vz,
            w: 58.0,
            d: 96.0,
            h: 44.0,
            roof: RoofStyle::TwinSpires,
            material: 1,
        },
        // AKH Wien: broad hospital podium + twin high-rise towers
        BlockSpec {
            x: ax,
            z: az,
            w: 190.0,
            d: 130.0,
            h: 28.0,
            roof: RoofStyle::Flat,
            material: 2,
        },
        BlockSpec {
            x: ax - 42.0,
            z: az + 12.0,
            w: 44.0,
            d: 58.0,
            h: 88.0,
            roof: RoofStyle::Flat,
            material: 2,
        },
        BlockSpec {
            x: ax + 42.0,
            z: az - 10.0,
            w: 44.0,
            d: 58.0,
            h: 88.0,
            roof: RoofStyle::Flat,
            material: 2,
        },
        // Palais Liechtenstein
        BlockSpec {
            x: px,
            z: pz,
            w: 112.0,
            d: 56.0,
            h: 36.0,
            roof: RoofStyle::Gable,
            material: 3,
        },
        // Volksoper Wien
        BlockSpec {
            x: ox,
            z: oz,
            w: 92.0,
            d: 72.0,
            h: 46.0,
            roof: RoofStyle::Gable,
            material: 3,
        },
        // Servitenkirche (baroque copper dome)
        BlockSpec {
            x: sx,
            z: sz,
            w: 56.0,
            d: 68.0,
            h: 36.0,
            roof: RoofStyle::CopperDome,
            material: 3,
        },
        // Franz-Josefs-Bahnhof
        BlockSpec {
            x: fx,
            z: fz,
            w: 145.0,
            d: 66.0,
            h: 36.0,
            roof: RoofStyle::Flat,
            material: 2,
        },
        // --- Gründerzeit urban fabric (Servitenviertel, Alservorstadt, Rossau, Lichtental) ---
        BlockSpec {
            x: -360.0,
            z: -360.0,
            w: 110.0,
            d: 88.0,
            h: 26.0,
            roof: RoofStyle::Gable,
            material: 0,
        },
        BlockSpec {
            x: -180.0,
            z: -420.0,
            w: 120.0,
            d: 92.0,
            h: 28.0,
            roof: RoofStyle::Gable,
            material: 0,
        },
        BlockSpec {
            x: 240.0,
            z: -480.0,
            w: 118.0,
            d: 84.0,
            h: 27.0,
            roof: RoofStyle::Gable,
            material: 0,
        },
        BlockSpec {
            x: 410.0,
            z: -360.0,
            w: 110.0,
            d: 88.0,
            h: 25.0,
            roof: RoofStyle::Gable,
            material: 0,
        },
        BlockSpec {
            x: -320.0,
            z: -140.0,
            w: 112.0,
            d: 86.0,
            h: 29.0,
            roof: RoofStyle::Gable,
            material: 0,
        },
        BlockSpec {
            x: -130.0,
            z: -160.0,
            w: 124.0,
            d: 90.0,
            h: 31.0,
            roof: RoofStyle::Gable,
            material: 0,
        },
        BlockSpec {
            x: 60.0,
            z: -210.0,
            w: 114.0,
            d: 84.0,
            h: 28.0,
            roof: RoofStyle::Gable,
            material: 0,
        },
        BlockSpec {
            x: 280.0,
            z: -190.0,
            w: 118.0,
            d: 90.0,
            h: 27.0,
            roof: RoofStyle::Gable,
            material: 0,
        },
        BlockSpec {
            x: 460.0,
            z: -140.0,
            w: 108.0,
            d: 82.0,
            h: 26.0,
            roof: RoofStyle::Gable,
            material: 0,
        },
        BlockSpec {
            x: -360.0,
            z: 120.0,
            w: 118.0,
            d: 88.0,
            h: 27.0,
            roof: RoofStyle::Gable,
            material: 0,
        },
        BlockSpec {
            x: -180.0,
            z: 80.0,
            w: 116.0,
            d: 92.0,
            h: 30.0,
            roof: RoofStyle::Gable,
            material: 0,
        },
        BlockSpec {
            x: -10.0,
            z: -20.0,
            w: 108.0,
            d: 82.0,
            h: 28.0,
            roof: RoofStyle::Gable,
            material: 0,
        },
        BlockSpec {
            x: 340.0,
            z: 30.0,
            w: 112.0,
            d: 86.0,
            h: 26.0,
            roof: RoofStyle::Gable,
            material: 0,
        },
        BlockSpec {
            x: 520.0,
            z: 90.0,
            w: 102.0,
            d: 78.0,
            h: 25.0,
            roof: RoofStyle::Gable,
            material: 0,
        },
        BlockSpec {
            x: -240.0,
            z: 320.0,
            w: 122.0,
            d: 90.0,
            h: 29.0,
            roof: RoofStyle::Gable,
            material: 0,
        },
        BlockSpec {
            x: -40.0,
            z: 340.0,
            w: 114.0,
            d: 84.0,
            h: 27.0,
            roof: RoofStyle::Gable,
            material: 0,
        },
        BlockSpec {
            x: 180.0,
            z: 270.0,
            w: 110.0,
            d: 82.0,
            h: 26.0,
            roof: RoofStyle::Gable,
            material: 0,
        },
        BlockSpec {
            x: 420.0,
            z: 310.0,
            w: 112.0,
            d: 84.0,
            h: 24.0,
            roof: RoofStyle::Gable,
            material: 0,
        },
        BlockSpec {
            x: -120.0,
            z: 520.0,
            w: 118.0,
            d: 86.0,
            h: 25.0,
            roof: RoofStyle::Gable,
            material: 0,
        },
        BlockSpec {
            x: 80.0,
            z: 540.0,
            w: 112.0,
            d: 80.0,
            h: 24.0,
            roof: RoofStyle::Gable,
            material: 0,
        },
    ]
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| (f32::from(x) * (1.0 - t) + f32::from(y) * t).round() as u8;
    Color32::from_rgb(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()))
}

fn shade(c: Color32, factor: f32) -> Color32 {
    let f = factor.clamp(0.0, 1.6);
    let s = |v: u8| (f32::from(v) * f).clamp(0.0, 255.0).round() as u8;
    Color32::from_rgb(s(c.r()), s(c.g()), s(c.b()))
}

fn block_colors(material: u8, pal: &SkinPalette) -> (Color32, Color32, Color32) {
    // Returns (sunlit_wall, shadow_wall, roof)
    if pal.is_light {
        match material {
            1 => (
                Color32::from_rgb(232, 224, 210),
                Color32::from_rgb(186, 177, 164),
                Color32::from_rgb(142, 152, 162),
            ),
            2 => (
                Color32::from_rgb(198, 214, 228),
                Color32::from_rgb(144, 166, 186),
                Color32::from_rgb(168, 186, 202),
            ),
            3 => (
                Color32::from_rgb(242, 220, 174),
                Color32::from_rgb(198, 174, 130),
                Color32::from_rgb(176, 98, 76),
            ),
            _ => (
                Color32::from_rgb(228, 222, 212),
                Color32::from_rgb(184, 178, 168),
                Color32::from_rgb(186, 114, 92),
            ),
        }
    } else {
        match material {
            1 => (
                Color32::from_rgb(122, 132, 154),
                Color32::from_rgb(76, 86, 108),
                Color32::from_rgb(154, 168, 192),
            ),
            2 => (
                Color32::from_rgb(74, 118, 154),
                Color32::from_rgb(44, 76, 106),
                Color32::from_rgb(98, 152, 192),
            ),
            3 => (
                Color32::from_rgb(156, 128, 96),
                Color32::from_rgb(104, 82, 60),
                Color32::from_rgb(148, 86, 72),
            ),
            _ => (
                Color32::from_rgb(90, 102, 126),
                Color32::from_rgb(56, 66, 86),
                Color32::from_rgb(112, 82, 86),
            ),
        }
    }
}

fn draw_ground_poly(
    painter: &egui::Painter,
    cam: &Camera,
    pts: &[(f32, f32)],
    fill: Color32,
    stroke: Stroke,
) {
    let projected: Vec<Pos2> = pts
        .iter()
        .filter_map(|(x, z)| cam.project(*x, 0.0, *z).map(|(p, _)| p))
        .collect();
    if projected.len() >= 3 {
        painter.add(Shape::convex_polygon(projected, fill, stroke));
    }
}

fn draw_ground_line(painter: &egui::Painter, cam: &Camera, pts: &[(f32, f32)], stroke: Stroke) {
    let projected: Vec<Pos2> = pts
        .iter()
        .filter_map(|(x, z)| cam.project(*x, 1.0, *z).map(|(p, _)| p))
        .collect();
    if projected.len() >= 2 {
        painter.add(Shape::line(projected, stroke));
    }
}

fn draw_block(painter: &egui::Painter, cam: &Camera, b: &BlockSpec, pal: &SkinPalette) {
    let hw = b.w * 0.5;
    let hd = b.d * 0.5;
    let h = b.h * 1.55;
    let corners_b = [
        (b.x - hw, 0.0, b.z - hd),
        (b.x + hw, 0.0, b.z - hd),
        (b.x + hw, 0.0, b.z + hd),
        (b.x - hw, 0.0, b.z + hd),
    ];
    let corners_t = [
        (b.x - hw, h, b.z - hd),
        (b.x + hw, h, b.z - hd),
        (b.x + hw, h, b.z + hd),
        (b.x - hw, h, b.z + hd),
    ];
    let mut pb = [Pos2::ZERO; 4];
    let mut pt = [Pos2::ZERO; 4];
    for i in 0..4 {
        let Some((p0, _)) = cam.project(corners_b[i].0, corners_b[i].1, corners_b[i].2) else {
            return;
        };
        let Some((p1, _)) = cam.project(corners_t[i].0, corners_t[i].1, corners_t[i].2) else {
            return;
        };
        pb[i] = p0;
        pt[i] = p1;
    }

    let (sun_wall, shad_wall, roof_col) = block_colors(b.material, pal);
    let edge = Stroke::new(
        0.75,
        if pal.is_light {
            Color32::from_rgba_unmultiplied(60, 68, 82, 70)
        } else {
            Color32::from_rgba_unmultiplied(180, 210, 245, 55)
        },
    );

    // Draw front-facing vertical faces (in egui screen coords +Y is down, so cross > 0 is front-facing).
    let faces = [
        (0, 1, sun_wall),
        (1, 2, shad_wall),
        (2, 3, shad_wall),
        (3, 0, sun_wall),
    ];
    for (i0, i1, col) in faces {
        let poly = vec![pb[i0], pb[i1], pt[i1], pt[i0]];
        let v1 = poly[1] - poly[0];
        let v2 = poly[2] - poly[0];
        let cross = v1.x * v2.y - v1.y * v2.x;
        if cross > 0.0 {
            painter.add(Shape::convex_polygon(poly, col, edge));
            // Subtle warm illuminated windows on dark skins
            if !pal.is_light && b.h >= 24.0 {
                let win_col = if b.material == 2 {
                    Color32::from_rgba_unmultiplied(125, 211, 252, 165)
                } else {
                    Color32::from_rgba_unmultiplied(253, 224, 140, 145)
                };
                let floors = ((b.h / 16.0) as usize).clamp(2, 5);
                for f in 0..floors {
                    let frac = (f as f32 + 0.55) / (floors as f32 + 0.3);
                    let a = pb[i0].lerp(pt[i0], frac);
                    let c = pb[i1].lerp(pt[i1], frac);
                    painter.line_segment(
                        [a.lerp(c, 0.16), a.lerp(c, 0.84)],
                        Stroke::new(1.3, win_col),
                    );
                }
            }
        }
    }

    // Roof cap
    painter.add(Shape::convex_polygon(pt.to_vec(), roof_col, edge));

    // Special architectural roof silhouettes
    match b.roof {
        RoofStyle::Flat => {}
        RoofStyle::Gable => {
            if let (Some((r0, _)), Some((r1, _))) = (
                cam.project(b.x - hw * 0.68, h + 12.0, b.z),
                cam.project(b.x + hw * 0.68, h + 12.0, b.z),
            ) {
                painter.line_segment([r0, r1], Stroke::new(1.3, shade(roof_col, 1.2)));
            }
        }
        RoofStyle::CopperDome => {
            // Servitenkirche copper-green baroque dome + lantern
            let copper = if pal.is_light {
                Color32::from_rgb(78, 154, 132)
            } else {
                Color32::from_rgb(56, 178, 152)
            };
            if let Some((dome_c, d)) = cam.project(b.x, h + 22.0, b.z) {
                let rad = (28.0 * cam.focal / d).clamp(5.0, 22.0);
                painter.circle_filled(dome_c, rad, copper);
                painter.circle_stroke(dome_c, rad, Stroke::new(1.1, shade(copper, 1.25)));
            }
        }
        RoofStyle::TwinSpires => {
            // Votivkirche iconic twin 99m neo-Gothic spires
            let spire_col = shade(roof_col, 1.2);
            for offset in [-16.0_f32, 16.0_f32] {
                if let (Some((base_l, _)), Some((base_r, _)), Some((tip, _))) = (
                    cam.project(b.x + offset - 8.0, h, b.z - hd * 0.65),
                    cam.project(b.x + offset + 8.0, h, b.z - hd * 0.65),
                    cam.project(b.x + offset, h + 85.0, b.z - hd * 0.65),
                ) {
                    painter.add(Shape::convex_polygon(
                        vec![base_l, base_r, tip],
                        spire_col,
                        edge,
                    ));
                }
            }
        }
    }
}

/// Paint and handle interaction for the 3D Vienna Alsergrund hero viewport.
/// Returns `Some(LandmarkHit)` if the user clicks a landmark pin.
pub fn show_alsergrund_3d(
    ui: &mut egui::Ui,
    rect: Rect,
    view: &mut AlsergrundView,
    pal: &SkinPalette,
) -> Option<LandmarkHit> {
    let resp = ui.interact(
        rect,
        ui.scope_id().with("alsergrund_3d"),
        Sense::click_and_drag(),
    );
    if resp.dragged() {
        let delta = resp.drag_delta();
        view.yaw += delta.x * 0.008;
        view.pitch = (view.pitch + delta.y * 0.006).clamp(0.28, 1.05);
        view.user_orbited = true;
    } else if !view.user_orbited && !cfg!(test) {
        // Gentle turntable orbit when idle in live app
        let dt = ui.input(|i| i.stable_dt).clamp(0.0, 0.05);
        view.yaw += dt * 0.09;
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(40));
    }

    let painter = ui.painter().with_clip_rect(rect);

    // 1. Atmospheric sky gradient
    let (sky_top, sky_bot) = if pal.is_light {
        (
            Color32::from_rgb(178, 210, 238),
            Color32::from_rgb(236, 240, 244),
        )
    } else {
        (Color32::from_rgb(12, 20, 38), Color32::from_rgb(28, 42, 68))
    };
    let bands = 14usize;
    for i in 0..bands {
        let y0 = rect.top() + rect.height() * (i as f32 / bands as f32);
        let y1 = rect.top() + rect.height() * ((i + 1) as f32 / bands as f32) + 0.5;
        let col = lerp_color(sky_top, sky_bot, i as f32 / (bands - 1) as f32);
        painter.rect_filled(
            Rect::from_min_max(Pos2::new(rect.left(), y0), Pos2::new(rect.right(), y1)),
            CornerRadius::ZERO,
            col,
        );
    }

    let cam = Camera::new(rect, view.yaw, view.pitch);

    // 2. Ground baseplate
    let ground = if pal.is_light {
        Color32::from_rgb(220, 218, 212)
    } else {
        Color32::from_rgb(22, 31, 48)
    };
    draw_ground_poly(
        &painter,
        &cam,
        &[
            (-900.0, -750.0),
            (920.0, -750.0),
            (920.0, 820.0),
            (-900.0, 820.0),
        ],
        ground,
        Stroke::NONE,
    );

    // 3. Parks (Liechtensteinpark + Sigmund-Freud-Park)
    let park = if pal.is_light {
        Color32::from_rgb(164, 206, 148)
    } else {
        Color32::from_rgb(30, 74, 54)
    };
    draw_ground_poly(
        &painter,
        &cam,
        &[(70.0, 40.0), (255.0, 40.0), (255.0, 230.0), (70.0, 230.0)],
        park,
        Stroke::NONE,
    );
    draw_ground_poly(
        &painter,
        &cam,
        &[
            (-40.0, -680.0),
            (180.0, -680.0),
            (180.0, -520.0),
            (-40.0, -520.0),
        ],
        park,
        Stroke::NONE,
    );

    // 4. Donaukanal along the eastern border + bridges
    let water = if pal.is_light {
        Color32::from_rgb(112, 176, 218)
    } else {
        Color32::from_rgb(24, 86, 134)
    };
    draw_ground_poly(
        &painter,
        &cam,
        &[
            (590.0, 820.0),
            (710.0, 820.0),
            (840.0, -750.0),
            (715.0, -750.0),
        ],
        water,
        Stroke::NONE,
    );
    draw_ground_line(
        &painter,
        &cam,
        &[(650.0, 800.0), (778.0, -730.0)],
        Stroke::new(
            1.4,
            if pal.is_light {
                Color32::from_rgba_unmultiplied(255, 255, 255, 130)
            } else {
                Color32::from_rgba_unmultiplied(125, 211, 252, 110)
            },
        ),
    );

    // 5. Major Alsergrund avenues (Währinger Gürtel, Währinger Str, Porzellangasse, Alserbachstr)
    let road = if pal.is_light {
        Color32::from_rgba_unmultiplied(120, 126, 138, 120)
    } else {
        Color32::from_rgba_unmultiplied(148, 163, 184, 70)
    };
    let roads: [&[(f32, f32)]; 4] = [
        &[(-620.0, -620.0), (-560.0, 620.0)], // Währinger Gürtel
        &[(-560.0, 320.0), (140.0, -640.0)],  // Währinger Straße
        &[(200.0, -620.0), (310.0, 560.0)],   // Porzellangasse
        &[(-520.0, 420.0), (700.0, 540.0)],   // Alserbachstraße
    ];
    for r in roads {
        draw_ground_line(&painter, &cam, r, Stroke::new(2.2, road));
    }

    // 6. Depth-sorted 3D extruded buildings (painter's algorithm: farthest first)
    let mut blocks = alsergrund_blocks();
    blocks.sort_by(|a, b| {
        let da = cam.project(a.x, 0.0, a.z).map_or(0.0, |(_, d)| d);
        let db = cam.project(b.x, 0.0, b.z).map_or(0.0, |(_, d)| d);
        db.total_cmp(&da)
    });
    for b in &blocks {
        draw_block(&painter, &cam, b, pal);
    }

    // 7. Interactive 3D Landmark Beacons
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let clicked = resp.clicked();
    let mut hit = None;
    let mut hovered_name: Option<(&'static str, Pos2)> = None;

    for lm in LANDMARKS {
        let (lx, lz) = wgs84_to_local(lm.lat, lm.lng);
        let Some((base, _)) = cam.project(lx, 12.0, lz) else {
            continue;
        };
        let Some((tip, _)) = cam.project(lx, lm.height_m * 1.45, lz) else {
            continue;
        };
        let near = pointer.is_some_and(|p| p.distance(tip) <= 13.0);
        let stem_col = if near {
            pal.accent_b
        } else {
            Color32::from_rgba_unmultiplied(
                pal.accent_a.r(),
                pal.accent_a.g(),
                pal.accent_a.b(),
                170,
            )
        };
        painter.line_segment(
            [base, tip],
            Stroke::new(if near { 2.0 } else { 1.2 }, stem_col),
        );
        let radius = if near { 5.5 } else { 3.8 };
        painter.circle_filled(tip, radius, if near { pal.accent_b } else { pal.accent_a });
        painter.circle_stroke(tip, radius, Stroke::new(1.2, Color32::WHITE));
        if near {
            hovered_name = Some((lm.name, tip));
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if clicked {
                hit = Some(LandmarkHit {
                    name: lm.name,
                    lat: lm.lat,
                    lng: lm.lng,
                });
            }
        }
    }

    // Hovered landmark pill tooltip
    if let Some((name, tip)) = hovered_name {
        let galley =
            painter.layout_no_wrap(name.to_string(), FontId::proportional(11.5), Color32::WHITE);
        let pad = Vec2::new(7.0, 3.0);
        let box_size = galley.size() + pad * 2.0;
        let box_pos = Pos2::new(
            (tip.x - box_size.x * 0.5).clamp(rect.left() + 6.0, rect.right() - box_size.x - 6.0),
            (tip.y - box_size.y - 8.0).max(rect.top() + 6.0),
        );
        let pill = Rect::from_min_size(box_pos, box_size);
        painter.rect_filled(
            pill,
            CornerRadius::same(5),
            Color32::from_rgba_unmultiplied(15, 23, 42, 220),
        );
        painter.rect_stroke(
            pill,
            CornerRadius::same(5),
            Stroke::new(1.0, pal.accent_a),
            StrokeKind::Inside,
        );
        painter.galley(box_pos + pad, galley, Color32::WHITE);
    }

    // 8. Subtle caption badge ("Wien 9 · Alsergrund 3D") + crisp outer frame
    let badge_galley = painter.layout_no_wrap(
        "Wien 9 · Alsergrund 3D".to_string(),
        FontId::proportional(11.0),
        if pal.is_light {
            Color32::from_rgb(30, 41, 59)
        } else {
            Color32::from_rgb(226, 232, 240)
        },
    );
    let badge_pad = Vec2::new(8.0, 3.5);
    let badge_rect = Rect::from_min_size(
        Pos2::new(
            rect.left() + 8.0,
            rect.bottom() - badge_galley.size().y - 14.0,
        ),
        badge_galley.size() + badge_pad * 2.0,
    );
    painter.rect_filled(
        badge_rect,
        CornerRadius::same(6),
        if pal.is_light {
            Color32::from_rgba_unmultiplied(255, 255, 255, 200)
        } else {
            Color32::from_rgba_unmultiplied(15, 23, 42, 190)
        },
    );
    painter.galley(badge_rect.min + badge_pad, badge_galley, Color32::WHITE);
    painter.rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0, pal.card_border),
        StrokeKind::Inside,
    );

    hit
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alsergrund_landmarks_project_inside_district_and_camera() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(480.0, 224.0));
        let view = AlsergrundView::default();
        let cam = Camera::new(rect, view.yaw, view.pitch);
        for lm in LANDMARKS {
            assert!((48.21..=48.24).contains(&lm.lat), "{} lat", lm.name);
            assert!((16.34..=16.37).contains(&lm.lng), "{} lng", lm.name);
            let (x, z) = wgs84_to_local(lm.lat, lm.lng);
            assert!(
                cam.project(x, lm.height_m, z).is_some(),
                "{} did not project",
                lm.name
            );
        }
        assert!(alsergrund_blocks().len() >= 25);
    }
}
