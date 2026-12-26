//! Start page: the first thing the app shows. Welcome and dashboard in one:
//! a place search, three big actions, what is ready and what is missing, the
//! open project with recent ones, and
//! language and skin. It gives way to the map as soon as work starts.

use super::dialogs::Dialog;
use super::tr;
use craft_biz_ui::skins::{self, SkinId, SkinPalette};
use eframe::egui::{
    self, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2,
};
use giscraft_core::i18n::AppLocale;

/// Widest the page content gets; beyond that it stays centred.
const PAGE_WIDTH: f32 = 1040.0;
const GAP: f32 = 14.0;
/// The backdrop is quieter here than in a club app: text comes first.
const BACKDROP_SHARE: f32 = 0.3;
/// Height of the two lower cards, so they end on one line.
const LOWER_CARD: f32 = 186.0;
/// Recent projects listed on the page (File > Open Recent has all).
const RECENT_SHOWN: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Icon {
    Pin,
    Route,
    Folder,
}

#[derive(Debug, Clone, PartialEq)]
enum Action {
    Go(String),
    JumpLandmark(super::alsergrund_3d::LandmarkHit),
    Find,
    Directions,
    OpenData,
    Board,
    Map,
    Help,
    Setup,
    Recent(String),
    KeepCurrent,
    Locale(AppLocale),
    Skin(SkinId),
}

impl super::GisCraftApp {
    /// Close the start page once something needs the map or its panels.
    pub(crate) fn start_page_gives_way(&mut self) {
        if self.show_start
            && (!matches!(self.dialog, Dialog::None)
                || self.find.open
                || self.board.open
                || self.departures.open
                || self.show_llm_settings
                || self.pending.is_some())
        {
            self.show_start = false;
        }
    }

    /// Save language, map colours and start page choices without ending the
    /// first run: the setup offer stays until the wizard is finished.
    pub(crate) fn save_choices(&mut self) {
        self.setup.setup_pending = self.first_run;
        if self.skin.app.is_empty() {
            return; // unit fixtures never write the user's files
        }
        if let Err(e) = self.setup.save(&giscraft_core::setup::setup_path()) {
            self.push_log(format!("settings not saved: {e}"));
        }
    }

    pub(crate) fn set_locale(&mut self, locale: AppLocale) {
        self.locale = locale;
        if cfg!(test) {
            giscraft_core::i18n::set_thread_locale(locale); // parallel tests keep theirs
        } else {
            giscraft_core::i18n::set_active(locale);
        }
        self.setup.locale = Some(locale.code().to_string());
        self.save_choices();
    }

    pub(crate) fn start_page(&mut self, ui: &mut egui::Ui) {
        let pal = self.skin.palette();
        let mut action: Option<Action> = None;
        egui::CentralPanel::default()
            .frame(egui::Frame::new())
            .show(ui, |ui| {
                self.backdrop(ui, &pal);
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let width = (ui.available_width() - 48.0).clamp(320.0, PAGE_WIDTH);
                        let side = ((ui.available_width() - width) / 2.0).max(0.0);
                        ui.add_space(22.0);
                        ui.horizontal_top(|ui| {
                            ui.add_space(side);
                            ui.vertical(|ui| {
                                ui.set_width(width);
                                self.start_content(ui, &pal, width, &mut action);
                                ui.add_space(20.0);
                            });
                        });
                    });
            });
        if action.is_none()
            && !(self.help.open
                || self.help.show_shortcuts
                || self.help.show_licenses
                || self.help.show_palette)
            && !self.onboard.open
            && !ui.ctx().egui_wants_keyboard_input()
            && ui.input(|i| i.key_pressed(egui::Key::Escape))
        {
            action = Some(Action::Map);
        }
        if let Some(a) = action {
            self.start_action(a);
        }
    }

    fn backdrop(&self, ui: &egui::Ui, pal: &SkinPalette) {
        let moving = self.skin.animate_backdrop && self.skin.backdrop.animated();
        let time = if moving && !cfg!(test) {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(66));
            ui.input(|i| i.time) as f32
        } else {
            4.0
        };
        skins::paint_backdrop(
            ui,
            pal,
            self.skin.backdrop,
            time,
            0.0,
            self.skin.backdrop_intensity * BACKDROP_SHARE,
        );
    }

    fn start_content(
        &mut self,
        ui: &mut egui::Ui,
        pal: &SkinPalette,
        width: f32,
        action: &mut Option<Action>,
    ) {
        self.hero(ui, pal, action);
        ui.add_space(GAP);
        if let Some(old) = self.earlier_project.clone() {
            skins::skin_card(ui, pal, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(tr("Your earlier project is still there"))
                        .size(15.0)
                        .strong()
                        .color(pal.text_primary),
                );
                ui.label(crate::trf(
                    "GISCraft now uses the same project wherever you start it. An older one was found at {path} and was not changed.",
                    &[("path", old.as_str())],
                ));
                ui.horizontal_wrapped(|ui| {
                    if ui.button(tr("Open the earlier project")).clicked() {
                        *action = Some(Action::Recent(old.clone()));
                    }
                    if ui.button(tr("Keep the current one")).clicked() {
                        *action = Some(Action::KeepCurrent);
                    }
                    ui.label(tr("It stays in the list of recent projects."));
                });
            });
            ui.add_space(GAP);
        }
        if self.first_run {
            skins::skin_card(ui, pal, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(tr("First time here?"))
                            .size(15.0)
                            .strong()
                            .color(pal.text_primary),
                    );
                    ui.label(tr(
                        "Check the online services and pick a home view. Takes a minute.",
                    ));
                    if ui.button(tr("Start setup")).clicked() {
                        *action = Some(Action::Setup);
                    }
                });
            });
            ui.add_space(GAP);
        }

        let cards = [
            (
                Icon::Pin,
                crate::n_("Find places nearby"),
                crate::n_("Cafes, pharmacies, playgrounds: pick one and see it on the map."),
                Action::Find,
            ),
            (
                Icon::Route,
                crate::n_("Get directions"),
                crate::n_("On foot, by bike, by car or by train. Works offline once you have the map data for your region."),
                Action::Directions,
            ),
            (
                Icon::Folder,
                crate::n_("Open data"),
                crate::n_("GeoJSON, CSV, GPX, KML, photos, offline maps or a project."),
                Action::OpenData,
            ),
        ];
        let per_row = if width >= 640.0 { 3 } else { 1 };
        for row in cards.chunks(per_row) {
            equal_columns(ui, per_row, |i, ui| {
                if let Some((icon, title, about, act)) = row.get(i) {
                    if action_card(ui, pal, *icon, &tr(title), &tr(about)).clicked() {
                        *action = Some(act.clone());
                    }
                }
            });
            ui.add_space(GAP);
        }

        ui.horizontal_wrapped(|ui| {
            for (ready, text) in self.readiness() {
                pill(ui, pal, ready, &text);
            }
        });
        ui.add_space(GAP);

        let columns = if width >= 760.0 { 2 } else { 1 };
        if columns == 2 {
            equal_columns(ui, 2, |i, ui| {
                if i == 0 {
                    self.project_card(ui, pal, action);
                } else {
                    self.look_card(ui, pal, action);
                }
            });
        } else {
            self.project_card(ui, pal, action);
            ui.add_space(GAP);
            self.look_card(ui, pal, action);
        }
        ui.add_space(GAP);
        egui::Frame::new()
            .fill(pal.card_fill)
            .corner_radius(CornerRadius::same(8))
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let mut at_start = self.setup.start_page.unwrap_or(true);
                    if ui
                        .checkbox(&mut at_start, tr("Show this page at start"))
                        .changed()
                    {
                        self.setup.start_page = Some(at_start);
                        self.save_choices();
                    }
                    ui.add_space(16.0);
                    if ui.button(tr("Help")).clicked() {
                        *action = Some(Action::Help);
                    }
                    if ui.button(tr("Go to the map")).clicked() {
                        *action = Some(Action::Map);
                    }
                    ui.add_space(16.0);
                    ui.label(tr("Tip: drop a file anywhere on the window to open it."));
                });
            });
    }

    /// What the app can do right now, looked up on disk as the page is drawn.
    fn readiness(&self) -> [(bool, String); 3] {
        let routes = std::path::Path::new(self.routing_pbf.trim()).is_file();
        let feeds = giscraft_core::transit::split_feeds(&self.transit_gtfs);
        let trains = !feeds.is_empty() && feeds.iter().all(|f| f.is_file());
        let agents = crate::settings_view::agent_server().is_some();
        let say = |ok: bool, yes: &str, no: &str| (ok, if ok { tr(yes) } else { tr(no) });
        [
            say(
                routes,
                crate::n_("Offline routes: ready"),
                crate::n_("Offline routes: no map data yet (see Get directions)"),
            ),
            say(
                trains,
                crate::n_("Trains and buses: ready"),
                crate::n_("Trains and buses: no timetable yet (see Departures)"),
            ),
            say(
                agents,
                crate::n_("Assistants (MCP): server found"),
                crate::n_("Assistants (MCP): giscraft-mcp is not next to the app"),
            ),
        ]
    }

    /// Title, tagline and place search beside an interactive 3D Vienna Alsergrund cityscape.
    fn hero(&mut self, ui: &mut egui::Ui, pal: &SkinPalette, action: &mut Option<Action>) {
        skins::skin_card(ui, pal, |ui| {
            let width = ui.available_width();
            let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 212.0), Sense::hover());
            let art_w = (width * 0.50).min(500.0);
            let art = Rect::from_min_max(
                Pos2::new(rect.right() - art_w, rect.top()),
                rect.right_bottom(),
            );
            if let Some(hit) =
                super::alsergrund_3d::show_alsergrund_3d(ui, art, &mut self.alsergrund, pal)
            {
                *action = Some(Action::JumpLandmark(hit));
            }
            let text = Rect::from_min_max(
                rect.min + Vec2::new(12.0, 18.0),
                Pos2::new(art.left() - 16.0, rect.bottom()),
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(text), |ui| {
                ui.label(
                    RichText::new("GISCraft")
                        .size(34.0)
                        .strong()
                        .color(pal.text_primary),
                );
                ui.label(
                    RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                        .small()
                        .color(pal.text_secondary),
                );
                ui.label(
                    RichText::new(tr(
                        "Explore, plan and find your way. Your maps stay on your machine.",
                    ))
                    .size(15.0)
                    .color(pal.text_secondary),
                );
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    let field = egui::TextEdit::singleline(&mut self.start_query)
                        .hint_text(tr("Place, address or lat, lng"))
                        .font(FontId::proportional(16.0))
                        .margin(egui::Margin::symmetric(10, 7))
                        .desired_width((ui.available_width() - 80.0).clamp(140.0, 380.0));
                    let r = ui.add(field);
                    r.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::Role::TextInput,
                            true,
                            tr("Place, address or lat, lng"),
                        )
                    });
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let go = ui
                        .add(
                            egui::Button::new(RichText::new(tr("Go")).size(15.0))
                                .min_size(Vec2::new(56.0, 33.0)),
                        )
                        .clicked();
                    if (enter || go) && !self.start_query.trim().is_empty() {
                        *action = Some(Action::Go(self.start_query.trim().to_string()));
                    }
                });
            });
        });
    }

    fn project_card(&self, ui: &mut egui::Ui, pal: &SkinPalette, action: &mut Option<Action>) {
        skins::skin_card(ui, pal, |ui| {
            ui.set_width(ui.available_width());
            ui.set_min_height(LOWER_CARD);
            crate::look::section_header(ui, pal, &tr("This project"));
            ui.label(
                RichText::new(file_stem(&self.db_path))
                    .size(17.0)
                    .strong()
                    .color(pal.text_primary),
            );
            let features: u64 = self.layers.iter().map(|l| l.features).sum();
            ui.label(crate::trf(
                "Layers: {layers}, features: {features}",
                &[
                    ("layers", self.layers.len().to_string().as_str()),
                    ("features", features.to_string().as_str()),
                ],
            ));
            ui.add_space(4.0);
            if ui.button(tr("Project Board (F9)")).clicked() {
                *action = Some(Action::Board);
            }
            ui.add_space(4.0);
            ui.label(RichText::new(tr("Recent projects")).strong());
            let current = std::path::Path::new(&self.db_path);
            let others: Vec<&String> = self
                .recent
                .iter()
                .filter(|p| std::path::Path::new(p) != current)
                .filter(|p| std::path::Path::new(p).is_file())
                .take(RECENT_SHOWN)
                .collect();
            if others.is_empty() {
                ui.label(tr("No recent projects yet"));
            }
            for p in others {
                if ui.link(file_stem(p)).on_hover_text(p.as_str()).clicked() {
                    *action = Some(Action::Recent(p.clone()));
                }
            }
        });
    }

    fn look_card(&self, ui: &mut egui::Ui, pal: &SkinPalette, action: &mut Option<Action>) {
        skins::skin_card(ui, pal, |ui| {
            ui.set_width(ui.available_width());
            ui.set_min_height(LOWER_CARD);
            crate::look::section_header(ui, pal, &tr("Language and look"));
            ui.horizontal_wrapped(|ui| {
                for &l in AppLocale::all() {
                    let name = crate::look::language_name(l);
                    if ui.selectable_label(self.locale == l, name).clicked() {
                        *action = Some(Action::Locale(l));
                    }
                }
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                for id in SkinId::ALL {
                    if skin_swatch(ui, pal, id, self.skin.skin == id).clicked() {
                        *action = Some(Action::Skin(id));
                    }
                }
            });
        });
    }

    fn start_action(&mut self, action: Action) {
        match action {
            Action::Go(text) => {
                self.go_to(&text);
                self.start_query.clear();
                self.show_start = false;
            }
            Action::JumpLandmark(hit) => {
                self.center_lng = hit.lng;
                self.center_lat = hit.lat;
                self.zoom = 16.0;
                self.show_start = false;
                self.push_log(format!("{} ({:.4}, {:.4})", hit.name, hit.lat, hit.lng));
            }
            Action::Board => {
                if !self.board.open {
                    self.board.toggle();
                }
                self.show_start = false;
            }
            Action::Find => {
                if !self.find.open {
                    self.find.toggle();
                }
                self.show_start = false;
            }
            Action::Directions => {
                self.open_directions();
                self.show_start = false;
            }
            Action::OpenData => {
                let picked = rfd::FileDialog::new()
                    .add_filter(
                        tr("Maps, data and projects"),
                        &[
                            "geojson", "json", "csv", "xlsx", "gpx", "kml", "gpkg", "jpg", "jpeg",
                            "mbtiles", "pbf", "db",
                        ],
                    )
                    .pick_files();
                if let Some(paths) = picked {
                    self.open_files(paths);
                    self.show_start = false;
                }
            }
            Action::Map => self.show_start = false,
            Action::Help => self.help.open_tab(super::help_view::HelpTab::GetStarted),
            Action::Setup => {
                let current = self.setup.clone();
                self.onboard.reopen(&current);
            }
            Action::KeepCurrent => self.earlier_project = None,
            Action::Recent(p) => {
                self.earlier_project = None;
                self.open_project_path(std::path::Path::new(&p));
                self.show_start = false;
            }
            Action::Locale(l) => self.set_locale(l),
            Action::Skin(id) => self.skin.select(id),
        }
    }
}

fn file_stem(path: &str) -> String {
    std::path::Path::new(path)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string())
}

/// `n` columns of the same width and, from the second frame on, the same
/// height is up to the content (`set_min_height`).
fn equal_columns(ui: &mut egui::Ui, n: usize, mut add: impl FnMut(usize, &mut egui::Ui)) {
    let width = (ui.available_width() - GAP * (n as f32 - 1.0)) / n as f32;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        for i in 0..n {
            ui.allocate_ui_with_layout(
                Vec2::new(width, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing.x = 8.0;
                    add(i, ui);
                },
            );
        }
    });
}

/// One thing the app needs: ready, or what is missing. A mark and words, so
/// colour is not the only signal.
fn pill(ui: &mut egui::Ui, pal: &SkinPalette, ready: bool, text: &str) {
    let (edge, mark) = if ready {
        (pal.accent_ok, "OK")
    } else {
        (pal.accent_warn, "!")
    };
    egui::Frame::new()
        .fill(pal.card_fill)
        .stroke(Stroke::new(1.5, edge))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::symmetric(10, 5))
        .show(ui, |ui| {
            ui.label(
                RichText::new(format!("{mark}  {text}"))
                    .size(12.5)
                    .color(pal.text_primary),
            );
        });
}

/// One big action: icon, title, one line. The whole card is the button.
fn action_card(
    ui: &mut egui::Ui,
    pal: &SkinPalette,
    icon: Icon,
    title: &str,
    about: &str,
) -> egui::Response {
    let inner = skins::skin_card(ui, pal, |ui| {
        ui.set_width(ui.available_width());
        ui.set_min_height(100.0);
        let (r, _) = ui.allocate_exact_size(Vec2::splat(38.0), Sense::hover());
        paint_icon(ui.painter(), r, icon, pal);
        ui.add_space(4.0);
        ui.add(
            egui::Label::new(
                RichText::new(title)
                    .size(16.0)
                    .strong()
                    .color(pal.text_primary),
            )
            .selectable(false),
        );
        ui.add(
            egui::Label::new(RichText::new(about).size(12.5).color(pal.text_secondary))
                .selectable(false),
        );
    });
    let rect = inner.response.rect;
    let r = ui
        .interact(
            rect,
            ui.scope_id().with(("start_card", title)),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
    if r.hovered() || r.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(9),
            Stroke::new(2.0, pal.accent_a),
            StrokeKind::Outside,
        );
    }
    r
}

/// A skin as a tiny window: canvas, card, accent bars and its short name.
fn skin_swatch(
    ui: &mut egui::Ui,
    page: &SkinPalette,
    id: SkinId,
    selected: bool,
) -> egui::Response {
    let p = id.palette(id.recommended_decor());
    let (rect, r) = ui.allocate_exact_size(Vec2::new(66.0, 54.0), Sense::click());
    let window = Rect::from_min_size(rect.min, Vec2::new(66.0, 36.0));
    let painter = ui.painter();
    painter.rect_filled(window, CornerRadius::same(6), p.canvas);
    let card = Rect::from_min_size(window.min + Vec2::new(6.0, 7.0), Vec2::new(34.0, 22.0));
    painter.rect(
        card,
        CornerRadius::same(3),
        p.card_fill,
        Stroke::new(1.0, p.card_border),
        StrokeKind::Inside,
    );
    for (i, (color, w)) in [(p.text_primary, 20.0), (p.accent_a, 14.0)]
        .into_iter()
        .enumerate()
    {
        let y = card.top() + 7.0 + i as f32 * 7.0;
        painter.line_segment(
            [
                Pos2::new(card.left() + 6.0, y),
                Pos2::new(card.left() + 6.0 + w, y),
            ],
            Stroke::new(2.0, color),
        );
    }
    painter.circle_filled(
        window.right_center() + Vec2::new(-13.0, -5.0),
        5.0,
        p.accent_a,
    );
    painter.circle_filled(
        window.right_center() + Vec2::new(-13.0, 7.0),
        3.5,
        p.accent_b,
    );
    let (w, color) = if selected {
        (2.5, page.accent_a)
    } else if r.hovered() || r.has_focus() {
        (1.5, page.accent_a)
    } else {
        (1.0, page.card_border)
    };
    painter.rect_stroke(
        window,
        CornerRadius::same(6),
        Stroke::new(w, color),
        StrokeKind::Outside,
    );
    painter.text(
        Pos2::new(window.center().x, window.bottom() + 3.0),
        egui::Align2::CENTER_TOP,
        id.short_label(),
        FontId::proportional(11.0),
        if selected {
            page.text_primary
        } else {
            page.text_secondary
        },
    );
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, id.label()));
    r.on_hover_text(id.label())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn soft(c: Color32, k: f32) -> Color32 {
    c.gamma_multiply(k)
}

fn paint_icon(painter: &egui::Painter, r: Rect, icon: Icon, pal: &SkinPalette) {
    let c = r.center();
    painter.circle_filled(c, 19.0, soft(pal.accent_a, 0.22));
    let line = Stroke::new(2.2, pal.accent_a);
    match icon {
        Icon::Pin => pin(
            painter,
            c + Vec2::new(0.0, 10.0),
            8.0,
            pal.accent_a,
            pal.card_fill,
        ),
        Icon::Route => {
            let a = c + Vec2::new(-8.0, 8.0);
            let b = c + Vec2::new(8.0, -8.0);
            painter.add(egui::Shape::line(
                vec![a, c + Vec2::new(-8.0, 0.0), c + Vec2::new(8.0, 0.0), b],
                line,
            ));
            painter.circle_filled(a, 4.0, pal.accent_a);
            painter.circle(b, 4.0, pal.card_fill, line);
        }
        Icon::Folder => {
            painter.add(egui::Shape::closed_line(
                vec![
                    c + Vec2::new(-10.0, 8.0),
                    c + Vec2::new(-10.0, -8.0),
                    c + Vec2::new(-3.0, -8.0),
                    c + Vec2::new(0.0, -5.0),
                    c + Vec2::new(10.0, -5.0),
                    c + Vec2::new(10.0, 8.0),
                ],
                line,
            ));
        }
    }
}

/// A map pin whose tip is at `tip`.
fn pin(painter: &egui::Painter, tip: Pos2, r: f32, color: Color32, hole: Color32) {
    let head = tip - Vec2::new(0.0, r * 1.7);
    painter.add(egui::Shape::convex_polygon(
        vec![
            tip,
            head + Vec2::new(-r * 0.86, r * 0.5),
            head + Vec2::new(r * 0.86, r * 0.5),
        ],
        color,
        Stroke::NONE,
    ));
    painter.circle_filled(head, r, color);
    painter.circle_filled(head, r * 0.42, hole);
}
