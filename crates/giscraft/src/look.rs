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
    let text_w = width - 22.0;
    let name_g = ui.painter().layout(
        name.to_string(),
        FontId::proportional(14.0),
        pal.text_primary,
        text_w,
    );
    let about_g = ui.painter().layout(
        about.to_string(),
        FontId::proportional(12.0),
        pal.text_secondary,
        text_w,
    );
    let name_h = name_g.size().y;
    let height = name_h + about_g.size().y + 10.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let painter = ui.painter();
    if response.hovered() || response.has_focus() {
        painter.rect(
            rect,
            CornerRadius::same(6),
            pal.accent_a.gamma_multiply(0.16),
            Stroke::new(1.0, pal.accent_a),
            egui::StrokeKind::Inside,
        );
    }
    painter.circle_filled(
        rect.min + Vec2::new(7.0, 5.0 + name_h / 2.0),
        2.5,
        pal.accent_a,
    );
    painter.galley(rect.min + Vec2::new(15.0, 4.0), name_g, pal.text_primary);
    painter.galley(
        rect.min + Vec2::new(15.0, 5.0 + name_h),
        about_g,
        pal.text_secondary,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Dark edge under layer lines and points, so a pale colour stays visible on
/// a light map.
pub(crate) fn casing(opacity: f32) -> Color32 {
    Color32::from_black_alpha(150).gamma_multiply(opacity)
}

/// Map label: white with a dark halo on a dark map, the reverse on a light one.
pub(crate) fn halo_text(
    painter: &egui::Painter,
    pos: Pos2,
    align: egui::Align2,
    text: &str,
    size: f32,
    dark_map: bool,
) {
    let font = FontId::proportional(size);
    let (ink, halo) = if dark_map {
        (Color32::WHITE, Color32::from_black_alpha(220))
    } else {
        (
            Color32::from_rgb(0x10, 0x16, 0x22),
            Color32::from_white_alpha(235),
        )
    };
    for (dx, dy) in [
        (-1.0, -1.0),
        (0.0, -1.3),
        (1.0, -1.0),
        (-1.3, 0.0),
        (1.3, 0.0),
        (-1.0, 1.0),
        (0.0, 1.3),
        (1.0, 1.0),
    ] {
        painter.text(pos + Vec2::new(dx, dy), align, text, font.clone(), halo);
    }
    painter.text(pos, align, text, font, ink);
}

/// Map credit, scale bar, north arrow and frame. Each sits on its own plate in
/// skin colours, so it reads the same on light, dark and aerial maps.
pub(crate) fn map_furniture(
    painter: &egui::Painter,
    map: Rect,
    pal: &SkinPalette,
    (bar_m, bar_px): (f64, f64),
) {
    let plate = |r: Rect| {
        painter.rect(
            r,
            CornerRadius::same(5),
            pal.card_fill.gamma_multiply(0.92),
            Stroke::new(1.0, pal.card_border),
            egui::StrokeKind::Inside,
        );
    };
    painter.rect_stroke(
        map,
        0.0,
        Stroke::new(1.0, pal.card_border),
        egui::StrokeKind::Inside,
    );

    let credit = painter.layout_no_wrap(
        "(c) OpenStreetMap contributors".to_string(),
        FontId::proportional(11.0),
        pal.text_primary,
    );
    let size = credit.size() + Vec2::new(14.0, 6.0);
    let r = Rect::from_min_size(map.right_bottom() - size - Vec2::splat(8.0), size);
    plate(r);
    painter.galley(r.min + Vec2::new(7.0, 3.0), credit, pal.text_primary);

    if bar_px > 20.0 {
        let label = if bar_m >= 1000.0 {
            format!("{:.0} km", bar_m / 1000.0)
        } else {
            format!("{bar_m:.0} m")
        };
        let text = painter.layout_no_wrap(label, FontId::proportional(12.0), pal.text_primary);
        let bar = bar_px as f32;
        let size = Vec2::new(bar + text.size().x + 26.0, text.size().y + 8.0);
        let r = Rect::from_min_size(
            Pos2::new(map.left() + 8.0, map.bottom() - size.y - 8.0),
            size,
        );
        plate(r);
        let line = Stroke::new(2.0, pal.text_primary);
        let a = Pos2::new(r.left() + 9.0, r.center().y);
        let b = a + Vec2::new(bar, 0.0);
        painter.line_segment([a, b], line);
        for p in [a, b] {
            painter.line_segment([p - Vec2::new(0.0, 4.0), p + Vec2::new(0.0, 4.0)], line);
        }
        painter.galley(
            Pos2::new(b.x + 8.0, r.center().y - text.size().y / 2.0),
            text,
            pal.text_primary,
        );
    }

    let r = Rect::from_min_size(
        Pos2::new(map.right() - 38.0, map.top() + 8.0),
        Vec2::new(30.0, 40.0),
    );
    plate(r);
    painter.text(
        r.center_top() + Vec2::new(0.0, 3.0),
        egui::Align2::CENTER_TOP,
        "N",
        FontId::proportional(12.0),
        pal.text_primary,
    );
    let c = r.center() + Vec2::new(0.0, 9.0);
    painter.add(egui::Shape::convex_polygon(
        vec![
            c + Vec2::new(0.0, -7.0),
            c + Vec2::new(-5.0, 6.0),
            c + Vec2::new(5.0, 6.0),
        ],
        pal.accent_a,
        Stroke::NONE,
    ));
}

/// A language's own name, or its Latin spelling where this machine has no
/// font for its script (egui refuses to draw a glyph no font has).
pub(crate) fn language_name(locale: giscraft_core::i18n::AppLocale) -> &'static str {
    static FOUND: std::sync::LazyLock<Vec<&'static str>> =
        std::sync::LazyLock::new(craft_biz_ui::theme::cjk_fonts_found);
    language_name_with(locale, &FOUND)
}

fn language_name_with(locale: giscraft_core::i18n::AppLocale, fonts: &[&str]) -> &'static str {
    use giscraft_core::i18n::AppLocale;
    let (key, latin) = match locale {
        AppLocale::Ja => ("ui-cjk-ja", "Nihongo"),
        AppLocale::Ko => ("ui-cjk-ko", "Hangugeo"),
        AppLocale::Zh => ("ui-cjk-zh", "Zhongwen"),
        _ => return short_name(locale),
    };
    if fonts.contains(&key) {
        short_name(locale)
    } else {
        latin
    }
}

/// "Deutsch (DE/AT/CH)" without the regions.
fn short_name(locale: giscraft_core::i18n::AppLocale) -> &'static str {
    locale.display_name().split(" (").next().unwrap_or_default()
}

/// How far each CJK face is moved down (share of the font size) to sit on the
/// line of the Latin text next to it.
fn cjk_drop(key: &str) -> f32 {
    match key {
        "ui-cjk-ko" => 0.06,
        "ui-cjk-zh" => 0.24,
        _ => 0.22,
    }
}

/// Put Japanese, Chinese and Korean glyphs on the line of the Latin text next
/// to them. Returns true once done (the fonts exist from the second frame on).
pub(crate) fn level_cjk_fonts(ctx: &egui::Context) -> bool {
    let keys = craft_biz_ui::theme::cjk_fonts_found();
    if keys.is_empty() {
        return true;
    }
    let mut defs = ctx.fonts(|f| f.definitions().clone());
    let mut found = false;
    for key in keys {
        if let Some(data) = defs.font_data.get_mut(key) {
            std::sync::Arc::make_mut(data).tweak.y_offset_factor = cjk_drop(key);
            found = true;
        }
    }
    if found {
        ctx.set_fonts(defs);
    }
    found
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
    fn languages_without_a_font_are_spelled_in_latin() {
        use giscraft_core::i18n::AppLocale;
        for &l in AppLocale::all() {
            let name = language_name_with(l, &[]);
            assert!(name.chars().all(|c| (c as u32) < 0x250), "{name}");
        }
        assert_eq!(language_name_with(AppLocale::De, &[]), "Deutsch");
        assert_ne!(language_name_with(AppLocale::Ja, &["ui-cjk-ja"]), "Nihongo");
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
