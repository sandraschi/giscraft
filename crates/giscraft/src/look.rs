//! The skinned look of the workbench: section headers, tool rows, the
//! navigation card on the map, route line colours and the dark map filter.
//! Colours come from the active craft-biz-ui skin palette.

use craft_biz_ui::skins::SkinPalette;
use eframe::egui::{self, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, Vec2};

/// Heading of a dock section: an accent bar, the title, a hairline below.
pub(crate) fn section_header(ui: &mut egui::Ui, pal: &SkinPalette, title: &str) {
    ui.add_space(4.0);
    let font = FontId::proportional(16.0);
    let galley = ui
        .painter()
        .layout_no_wrap(title.to_string(), font, pal.text_primary);
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, galley.size().y + 8.0), Sense::hover());
    let painter = ui.painter();
    let bar = Rect::from_min_size(
        rect.min + Vec2::new(0.0, 3.0),
        Vec2::new(3.0, galley.size().y + 2.0),
    );
    painter.rect_filled(bar, CornerRadius::same(1), pal.accent_a);
    painter.galley(rect.min + Vec2::new(10.0, 3.0), galley, pal.text_primary);
    painter.line_segment(
        [rect.left_bottom(), rect.right_bottom()],
        Stroke::new(1.0, pal.card_border),
    );
    ui.add_space(2.0);
}

/// One processing tool: name and a one-line description on a card that
/// lights its border on hover. Returns the click response.
pub(crate) fn tool_row(
    ui: &mut egui::Ui,
    pal: &SkinPalette,
    name: &str,
    about: &str,
) -> egui::Response {
    let width = ui.available_width();
    let name_g = ui.painter().layout(
        name.to_string(),
        FontId::proportional(14.0),
        pal.text_primary,
        width - 20.0,
    );
    let about_g = ui.painter().layout(
        about.to_string(),
        FontId::proportional(12.0),
        pal.text_secondary,
        width - 20.0,
    );
    let height = name_g.size().y + about_g.size().y + 12.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let hovered = response.hovered();
    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same(6),
        pal.card_fill,
        Stroke::new(
            if hovered { 1.5 } else { 1.0 },
            if hovered {
                pal.accent_a
            } else {
                pal.card_border
            },
        ),
        egui::StrokeKind::Inside,
    );
    painter.circle_filled(
        rect.min + Vec2::new(9.0, 6.0 + name_g.size().y / 2.0),
        3.0,
        pal.accent_a,
    );
    let name_h = name_g.size().y;
    painter.galley(rect.min + Vec2::new(16.0, 5.0), name_g, pal.text_primary);
    painter.galley(
        rect.min + Vec2::new(16.0, 6.0 + name_h),
        about_g,
        pal.text_secondary,
    );
    ui.add_space(3.0);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// What the navigation card says about the trip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NavKind {
    OnRoute,
    OffRoute,
    Arrived,
}

/// The navigation card at the top left of the map while following a route.
pub(crate) fn nav_card(
    painter: &egui::Painter,
    map: Rect,
    pal: &SkinPalette,
    kind: NavKind,
    headline: &str,
    sub: Option<&str>,
) {
    let accent = match kind {
        NavKind::OnRoute => pal.accent_a,
        NavKind::OffRoute => pal.accent_warn,
        NavKind::Arrived => pal.accent_ok,
    };
    let max_w = (map.width() - 40.0).clamp(160.0, 420.0);
    let head = painter.layout(
        headline.to_string(),
        FontId::proportional(18.0),
        pal.text_primary,
        max_w,
    );
    let sub = sub.map(|s| {
        painter.layout(
            s.to_string(),
            FontId::proportional(13.0),
            pal.text_secondary,
            max_w,
        )
    });
    let w = head.size().x.max(sub.as_ref().map_or(0.0, |g| g.size().x));
    let h = head.size().y + sub.as_ref().map_or(0.0, |g| g.size().y + 4.0);
    let card = Rect::from_min_size(
        map.left_top() + Vec2::new(12.0, 12.0),
        Vec2::new(w + 30.0, h + 20.0),
    );
    painter.add(egui::epaint::RectShape::filled(
        card.translate(Vec2::new(2.0, 3.0)),
        CornerRadius::same(10),
        Color32::from_black_alpha(90),
    ));
    painter.rect(
        card,
        CornerRadius::same(10),
        pal.card_fill,
        Stroke::new(1.0, pal.card_border),
        egui::StrokeKind::Inside,
    );
    let strip = Rect::from_min_size(card.min, Vec2::new(5.0, card.height()));
    painter.rect_filled(
        strip,
        CornerRadius {
            nw: 10,
            sw: 10,
            ne: 0,
            se: 0,
        },
        accent,
    );
    let head_h = head.size().y;
    painter.galley(card.min + Vec2::new(18.0, 10.0), head, pal.text_primary);
    if let Some(g) = sub {
        painter.galley(
            card.min + Vec2::new(18.0, 14.0 + head_h),
            g,
            pal.text_secondary,
        );
    }
}

/// Route line colour and casing: a transit leg's own line colour when it
/// has one (`#RRGGBB` in `color`), else the skin accent; the casing is dark
/// on a dark map and white on a light one.
pub(crate) fn route_colors(
    pal: &SkinPalette,
    props_color: Option<&str>,
    dark_map: bool,
) -> (Color32, Color32) {
    let line = props_color.and_then(parse_hex).unwrap_or(pal.accent_a);
    let casing = if dark_map {
        Color32::from_black_alpha(200)
    } else {
        Color32::from_white_alpha(230)
    };
    (line, casing)
}

fn parse_hex(s: &str) -> Option<Color32> {
    let h = s.trim().trim_start_matches('#');
    if h.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some(Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

/// Whether a tile style gets the dark filter: plain map styles do, styles
/// that are already dark and aerial imagery do not.
pub(crate) fn darkens(template: &str) -> bool {
    let t = template.to_ascii_lowercase();
    ![
        "dark",
        "night",
        "arcgis",
        "imagery",
        "satellite",
        "aerial",
        "orthofoto",
    ]
    .iter()
    .any(|k| t.contains(k))
}

/// Night version of a light map tile (RGBA, in place): brightness is
/// inverted and compressed (white streets go near-black, dark labels go
/// light) while hue is kept at reduced saturation, so water stays blue and
/// parks stay green.
pub(crate) fn darken_tile(rgba: &mut [u8]) {
    for px in rgba.as_chunks_mut::<4>().0 {
        let (r, g, b) = (f32::from(px[0]), f32::from(px[1]), f32::from(px[2]));
        let y = 0.299 * r + 0.587 * g + 0.114 * b;
        let cb = (b - y) * 0.564;
        let cr = (r - y) * 0.713;
        let ny = 16.0 + (255.0 - y) * 0.70;
        let (cb, cr) = (cb * 0.7, cr * 0.7);
        let nr = ny + 1.403 * cr;
        let ng = ny - 0.344 * cb - 0.714 * cr;
        let nb = ny + 1.773 * cb;
        px[0] = nr.clamp(0.0, 255.0) as u8;
        px[1] = ng.clamp(0.0, 255.0) as u8;
        px[2] = nb.clamp(0.0, 255.0) as u8;
    }
}

/// Paint a route line with its casing.
pub(crate) fn route_line(
    painter: &egui::Painter,
    pts: Vec<Pos2>,
    width: f32,
    line: Color32,
    casing: Color32,
) {
    let w = width.max(5.0);
    painter.add(egui::Shape::line(pts.clone(), Stroke::new(w + 4.0, casing)));
    painter.add(egui::Shape::line(pts, Stroke::new(w, line)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn white_goes_dark_and_dark_goes_light() {
        let mut px = [255, 255, 255, 255, 30, 30, 30, 255];
        darken_tile(&mut px);
        assert!(px[0] < 40 && px[1] < 40 && px[2] < 40, "{px:?}");
        assert!(px[4] > 150, "{px:?}");
        assert_eq!(px[3], 255);
    }

    #[test]
    fn water_stays_blue() {
        // OSM water colour.
        let mut px = [170, 211, 223, 255];
        darken_tile(&mut px);
        assert!(px[2] > px[0], "{px:?}");
    }

    #[test]
    fn styles_that_are_already_dark_or_aerial_are_left_alone() {
        assert!(darkens("https://tile.openstreetmap.org/{z}/{x}/{y}.png"));
        assert!(!darkens(
            "https://basemaps.cartocdn.com/dark_all/{z}/{x}/{y}.png"
        ));
        assert!(!darkens(
            "https://server.arcgisonline.com/World_Imagery/{z}/{y}/{x}"
        ));
    }

    #[test]
    fn hex_colours_parse() {
        assert_eq!(
            parse_hex("#CF3366"),
            Some(Color32::from_rgb(0xCF, 0x33, 0x66))
        );
        assert_eq!(parse_hex("nope"), None);
    }
}
