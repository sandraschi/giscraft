//! Draws the app icon: a folded map with a route and a pin. Every shape is
//! computed here, so the picture is our own work. Run from the repo root:
//! `cargo run -p giscraft-core --example icon`
use image::codecs::ico::{IcoEncoder, IcoFrame};
use image::{ExtendedColorType, Rgba, RgbaImage};

type P = (f32, f32);
const SIZE: u32 = 256;
/// Samples per pixel edge.
const FINE: u32 = 4;

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t.clamp(0.0, 1.0))
}

fn in_rounded(p: P, inset: f32, radius: f32) -> bool {
    let half = 128.0 - inset - radius;
    let dx = ((p.0 - 128.0).abs() - half).max(0.0);
    let dy = ((p.1 - 128.0).abs() - half).max(0.0);
    dx.hypot(dy) <= radius
}

/// Distance from `p` to the line piece `a`..`b`.
fn to_piece(p: P, a: P, b: P) -> f32 {
    let (vx, vy) = (b.0 - a.0, b.1 - a.1);
    let t = ((p.0 - a.0) * vx + (p.1 - a.1) * vy) / (vx * vx + vy * vy);
    let t = t.clamp(0.0, 1.0);
    (p.0 - a.0 - t * vx).hypot(p.1 - a.1 - t * vy)
}

/// Height of the folded sheet's upper edge: up, down, up again.
fn fold(x: f32) -> f32 {
    let t = (x - 44.0) / 56.0;
    let saw = (t.rem_euclid(2.0) - 1.0).abs();
    70.0 + 20.0 * (1.0 - saw)
}

fn colour(p: P) -> [f32; 4] {
    if !in_rounded(p, 6.0, 50.0) {
        return [0.0; 4];
    }
    let mut c = mix([22.0, 66.0, 84.0], [10.0, 32.0, 48.0], p.1 / 256.0);
    let (x, y) = p;
    let top = fold(x);
    if (44.0..=212.0).contains(&x) && (top..=top + 116.0).contains(&y) {
        let panel = ((x - 44.0) / 56.0) as u32;
        let land = if panel == 1 {
            [196.0, 222.0, 170.0]
        } else {
            [226.0, 240.0, 200.0]
        };
        c = land;
        // A river across all three panels.
        let river = top + 88.0 - (x - 44.0) * 0.28;
        if (y - river).abs() < 8.0 {
            c = mix(land, [70.0, 160.0, 205.0], 0.85);
        }
    }
    let route: [P; 4] = [
        (66.0, 176.0),
        (100.0, 150.0),
        (128.0, 164.0),
        (160.0, 134.0),
    ];
    let near = route
        .windows(2)
        .map(|w| to_piece(p, w[0], w[1]))
        .fold(f32::MAX, f32::min);
    if near < 6.5 || (x - 66.0).hypot(y - 176.0) < 11.0 {
        c = [226.0, 84.0, 44.0];
    }
    // The pin: a round head and a point that touches the end of the route.
    let (head, tip) = ((160.0, 78.0), (160.0, 138.0));
    let from_head = (x - head.0).hypot(y - head.1);
    let t = ((y - head.1) / (tip.1 - head.1)).clamp(0.0, 1.0);
    let half = 32.0 * (1.0 - t * t).max(0.0).sqrt() * (1.0 - 0.35 * t);
    let body = |grow: f32| {
        from_head < 32.0 + grow || (y > head.1 && y < tip.1 && (x - tip.0).abs() < half + grow)
    };
    if body(5.0) {
        c = [255.0, 255.0, 255.0];
    }
    if body(0.0) {
        c = [214.0, 48.0, 56.0];
    }
    if from_head < 12.5 {
        c = [255.0, 255.0, 255.0];
    }
    [c[0], c[1], c[2], 255.0]
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let img = RgbaImage::from_fn(SIZE, SIZE, |px, py| {
        let mut sum = [0.0f32; 4];
        for i in 0..FINE * FINE {
            let at = |v: u32, k: u32| v as f32 + (k as f32 + 0.5) / FINE as f32;
            let s = colour((at(px, i % FINE), at(py, i / FINE)));
            for k in 0..3 {
                sum[k] += s[k] * s[3];
            }
            sum[3] += s[3];
        }
        let n = (FINE * FINE) as f32;
        let part = |k: usize| (sum[k] / sum[3].max(1.0)).round() as u8;
        Rgba([part(0), part(1), part(2), (sum[3] / n).round() as u8])
    });
    std::fs::create_dir_all("assets")?;
    img.save("assets/icon.png")?;
    let frames = [16, 24, 32, 48, 64, 256]
        .into_iter()
        .map(|s| {
            let small = image::imageops::resize(&img, s, s, image::imageops::FilterType::Lanczos3);
            IcoFrame::as_png(&small, s, s, ExtendedColorType::Rgba8)
        })
        .collect::<Result<Vec<_>, _>>()?;
    IcoEncoder::new(std::fs::File::create("assets/icon.ico")?).encode_images(&frames)?;
    Ok(())
}
