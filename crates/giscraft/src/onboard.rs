//! First-run onboarding: what GISCraft is, where the project file lives, real checks of
//! the three network services (Photon, Overpass, map tiles), a home view and the look.
//! Shown while `setup.json` is missing; "Skip for now" hides it for this session only and
//! it returns next launch (as in devcraft). Every check is a real request; nothing is
//! reported as working that was not tried.
use crate::tr;
use craft_biz_ui::skins::{self, SkinId, SkinState};
use egui::{Color32, Context, RichText};
use giscraft_core::setup::{self, GisSetup, HomeView, OVERPASS_MIRRORS};
use std::sync::mpsc::{channel, Receiver};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Welcome,
    Project,
    Network,
    Home,
    Look,
}

const STEPS: [Step; 5] = [
    Step::Welcome,
    Step::Project,
    Step::Network,
    Step::Home,
    Step::Look,
];

impl Step {
    fn title(self) -> &'static str {
        match self {
            Step::Welcome => crate::n_("Welcome"),
            Step::Project => crate::n_("Project file"),
            Step::Network => crate::n_("Network"),
            Step::Home => crate::n_("Home view"),
            Step::Look => crate::n_("Look"),
        }
    }
    fn index(self) -> usize {
        STEPS.iter().position(|s| *s == self).unwrap_or(0)
    }
}

pub enum Outcome {
    None,
    Finished(Box<GisSetup>),
    Skipped,
}

type Check = Option<Result<String, String>>;

/// One background check: the answer arrives on the receiver.
struct Pending {
    rx: Receiver<Result<String, String>>,
}

pub struct Onboarding {
    pub open: bool,
    step: Step,
    draft: GisSetup,
    db_text: String,
    photon_text: String,
    overpass_text: String,
    tiles_template: String,
    home_text: String,
    home_zoom: f32,
    photon: Check,
    overpass: Check,
    tiles: Check,
    home_msg: Check,
    photon_rx: Option<Pending>,
    overpass_rx: Option<Pending>,
    tiles_rx: Option<Pending>,
    error: Option<String>,
}

fn ok_color(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(74, 222, 128)
    } else {
        Color32::from_rgb(21, 128, 61)
    }
}

fn bad_color(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(248, 113, 113)
    } else {
        Color32::from_rgb(185, 28, 28)
    }
}

fn spawn(f: impl FnOnce() -> Result<String, String> + Send + 'static) -> Pending {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    Pending { rx }
}

fn poll(slot: &mut Option<Pending>, out: &mut Check) {
    if let Some(p) = slot {
        if let Ok(r) = p.rx.try_recv() {
            *out = Some(r);
            *slot = None;
        }
    }
}

/// Try each Overpass mirror in order; the first that answers wins.
fn find_overpass() -> Result<String, String> {
    let mut notes = Vec::new();
    for (name, url) in OVERPASS_MIRRORS {
        match setup::probe_overpass(url) {
            Ok(m) => return Ok(format!("{url}\n{m}")),
            Err(e) => notes.push(format!("{name}: {e}")),
        }
    }
    Err(format!("no mirror answered. {}", notes.join("; ")))
}

impl Onboarding {
    /// Open when no setup exists yet.
    pub fn new(existing: Option<&GisSetup>) -> Self {
        let draft = existing.cloned().unwrap_or_default();
        Self {
            open: existing.is_none(),
            step: Step::Welcome,
            db_text: draft.project_db.clone().unwrap_or_default(),
            photon_text: draft
                .photon_url
                .clone()
                .unwrap_or_else(giscraft_core::geocode::photon_base),
            overpass_text: draft
                .overpass_url
                .clone()
                .unwrap_or_else(giscraft_core::overpass::overpass_url),
            tiles_template: giscraft_core::tiles::tile_url_template(),
            home_text: draft
                .home
                .as_ref()
                .map(|h| h.name.clone())
                .unwrap_or_default(),
            home_zoom: draft.home.as_ref().map(|h| h.zoom).unwrap_or(11.0),
            draft,
            photon: None,
            overpass: None,
            tiles: None,
            home_msg: None,
            photon_rx: None,
            overpass_rx: None,
            tiles_rx: None,
            error: None,
        }
    }

    /// Closed and empty (unit fixtures).
    pub fn closed() -> Self {
        let mut s = Self::new(Some(&GisSetup::default()));
        s.open = false;
        s
    }

    /// Run the wizard again (Help menu), starting from the current answers.
    pub fn reopen(&mut self, current: &GisSetup) {
        *self = Self::new(Some(current));
        self.open = true;
    }

    fn busy(&self) -> bool {
        self.photon_rx.is_some() || self.overpass_rx.is_some() || self.tiles_rx.is_some()
    }

    /// Resolve the home text: "lat, lng" or a city from the offline table.
    fn set_home(&mut self) {
        let text = self.home_text.trim().to_string();
        if text.is_empty() {
            self.draft.home = None;
            self.home_msg = Some(Ok(crate::tr(
                "No home view: empty projects open on Vienna.",
            )
            .to_string()));
            return;
        }
        let found = if let Ok(p) = giscraft_core::geo::parse_latlng(&text) {
            Some((text.clone(), p.lat, p.lng))
        } else {
            giscraft_core::geocode::city_lookup(&text)
                .map(|(n, lat, lng)| (n.to_string(), lat, lng))
        };
        match found {
            Some((name, lat, lng)) => {
                self.draft.home = Some(HomeView {
                    name: name.clone(),
                    lat,
                    lng,
                    zoom: self.home_zoom,
                });
                self.home_msg = Some(Ok(crate::trf(
                    "Home: {name} ({lat}, {lng})",
                    &[
                        ("name", name.to_string().as_str()),
                        ("lat", format!("{:.4}", lat).as_str()),
                        ("lng", format!("{:.4}", lng).as_str()),
                    ],
                )));
            }
            None => {
                self.home_msg = Some(Err(crate::trf("'{text}' is not in the offline city table. Type it as lat, lng (for example 48.2082, 16.3738).", &[("text", text.to_string().as_str())])));
            }
        }
    }

    /// Collect the text fields into the draft (empty means "keep the default").
    fn collect(&mut self) -> GisSetup {
        let mut d = self.draft.clone();
        d.project_db = Some(self.db_text.trim().to_string()).filter(|s| !s.is_empty());
        let photon = self.photon_text.trim();
        d.photon_url = (!photon.is_empty() && photon != giscraft_core::geocode::photon_base())
            .then(|| photon.to_string());
        let overpass = self.overpass_text.trim();
        d.overpass_url = (!overpass.is_empty() && overpass != OVERPASS_MIRRORS[0].1)
            .then(|| overpass.to_string());
        if let Some(h) = &mut d.home {
            h.zoom = self.home_zoom;
        }
        d.setup_pending = false;
        d
    }

    pub fn show(&mut self, ctx: &Context, skin: &mut SkinState) -> Outcome {
        if !self.open {
            return Outcome::None;
        }
        poll(&mut self.photon_rx, &mut self.photon);
        poll(&mut self.tiles_rx, &mut self.tiles);
        if let Some(p) = &self.overpass_rx {
            if let Ok(r) = p.rx.try_recv() {
                // "Find a working mirror" answers with the URL on the first line.
                if let Ok(m) = &r {
                    if let Some((url, rest)) = m.split_once('\n') {
                        self.overpass_text = url.to_string();
                        self.overpass = Some(Ok(format!("{url}: {rest}")));
                    } else {
                        self.overpass = Some(r.clone());
                    }
                } else {
                    self.overpass = Some(r.clone());
                }
                self.overpass_rx = None;
            }
        }
        if self.busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        let mut outcome = Outcome::None;
        egui::Window::new(tr("Welcome to GISCraft"))
            .collapsible(false)
            .resizable(false)
            .default_width(640.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    for s in STEPS {
                        let label = format!("{}. {}", s.index() + 1, tr(s.title()));
                        if s == self.step {
                            ui.label(RichText::new(label).strong().underline());
                        } else {
                            ui.label(label);
                        }
                    }
                });
                ui.separator();
                match self.step {
                    Step::Welcome => welcome(ui),
                    Step::Project => self.project_step(ui),
                    Step::Network => self.network_step(ui),
                    Step::Home => self.home_step(ui),
                    Step::Look => look_step(ui, skin),
                }
                if let Some(e) = &self.error {
                    ui.colored_label(bad_color(ui), e);
                }
                ui.separator();
                ui.horizontal(|ui| {
                    if ui
                        .button(tr("Skip for now"))
                        .on_hover_text(tr("Shows again next launch"))
                        .clicked()
                    {
                        self.open = false;
                        outcome = Outcome::Skipped;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let i = self.step.index();
                        if i + 1 == STEPS.len() {
                            if ui.button(RichText::new(tr("Finish")).strong()).clicked() {
                                let mut done = self.collect();
                                match done.save(&setup::setup_path()) {
                                    Ok(()) => {
                                        self.open = false;
                                        outcome = Outcome::Finished(Box::new(done));
                                    }
                                    Err(e) => self.error = Some(e.to_string()),
                                }
                            }
                        } else if ui.button(tr("Next")).clicked() {
                            self.error = None;
                            self.step = STEPS[i + 1];
                        }
                        if i > 0 && ui.button(tr("Back")).clicked() {
                            self.error = None;
                            self.step = STEPS[i - 1];
                        }
                    });
                });
            });
        outcome
    }

    fn project_step(&mut self, ui: &mut egui::Ui) {
        ui.label(tr("A GISCraft project is one SQLite file: layers, features, styles and the project board. Copy the file to move or back up the project."));
        ui.label(crate::trf(
            "In use now: {path}",
            &[("path", current_db_path().to_string().as_str())],
        ));
        ui.horizontal(|ui| {
            let l = ui.label(tr("Project file:"));
            ui.add(egui::TextEdit::singleline(&mut self.db_text).desired_width(360.0))
                .labelled_by(l.id);
            if ui.button(tr("Browse...")).clicked() {
                if let Some(p) = rfd::FileDialog::new()
                    .add_filter(crate::tr("GISCraft project"), &["db"])
                    .set_file_name("giscraft.db")
                    .save_file()
                {
                    self.db_text = p.to_string_lossy().to_string();
                }
            }
        });
        ui.label(tr("Leave it empty to keep the default. A new path is used from the next launch; a GISCRAFT_DB set when starting the app always wins."));
    }

    fn network_step(&mut self, ui: &mut egui::Ui) {
        ui.label(tr("GISCraft works offline with its own data. Three optional services add place search, OpenStreetMap downloads and the basemap. Each check below is a real request."));
        ui.add_space(4.0);
        ui.label(RichText::new(tr("Place search (Photon)")).strong());
        ui.horizontal(|ui| {
            let l = ui.label(tr("URL:"));
            ui.add(egui::TextEdit::singleline(&mut self.photon_text).desired_width(360.0))
                .labelled_by(l.id);
            if ui
                .add_enabled(
                    self.photon_rx.is_none(),
                    egui::Button::new(tr("Check Photon")),
                )
                .clicked()
            {
                let url = self.photon_text.trim().to_string();
                self.photon = None;
                self.photon_rx = Some(spawn(move || {
                    setup::probe_photon(&url).map_err(|e| e.to_string())
                }));
            }
        });
        show_check(ui, &self.photon, self.photon_rx.is_some());
        ui.add_space(4.0);
        ui.label(RichText::new(tr("OpenStreetMap downloads (Overpass)")).strong());
        ui.horizontal(|ui| {
            let l = ui.label(tr("URL:"));
            ui.add(egui::TextEdit::singleline(&mut self.overpass_text).desired_width(360.0))
                .labelled_by(l.id);
            if ui
                .add_enabled(
                    self.overpass_rx.is_none(),
                    egui::Button::new(tr("Check Overpass")),
                )
                .clicked()
            {
                let url = self.overpass_text.trim().to_string();
                self.overpass = None;
                self.overpass_rx = Some(spawn(move || {
                    setup::probe_overpass(&url).map_err(|e| e.to_string())
                }));
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (name, url) in OVERPASS_MIRRORS {
                if ui.small_button(name).clicked() {
                    self.overpass_text = url.to_string();
                    self.overpass = None;
                }
            }
            if ui
                .add_enabled(
                    self.overpass_rx.is_none(),
                    egui::Button::new(tr("Find a working mirror")),
                )
                .on_hover_text(crate::tr(
                    "Tries each public mirror in turn and keeps the first that answers",
                ))
                .clicked()
            {
                self.overpass = None;
                self.overpass_rx = Some(spawn(find_overpass));
            }
        });
        show_check(ui, &self.overpass, self.overpass_rx.is_some());
        ui.add_space(4.0);
        ui.label(RichText::new(tr("Basemap tiles")).strong());
        ui.horizontal(|ui| {
            ui.monospace(&self.tiles_template);
            if ui
                .add_enabled(
                    self.tiles_rx.is_none(),
                    egui::Button::new(tr("Check tiles")),
                )
                .clicked()
            {
                let t = self.tiles_template.clone();
                self.tiles = None;
                self.tiles_rx = Some(spawn(move || {
                    setup::probe_tiles(&t).map_err(|e| e.to_string())
                }));
            }
        });
        show_check(ui, &self.tiles, self.tiles_rx.is_some());
        ui.label(tr("Services that fail here only switch off their own feature; the rest of the app is unaffected. Photon and Overpass changes apply as soon as you finish."));
    }

    fn home_step(&mut self, ui: &mut egui::Ui) {
        ui.label(tr("Optional. Where a project without data opens. Projects with data open fitted to their data. Type a city from the offline table or lat, lng."));
        ui.horizontal(|ui| {
            let l = ui.label(tr("City or lat, lng:"));
            let r = ui
                .add(egui::TextEdit::singleline(&mut self.home_text).desired_width(240.0))
                .labelled_by(l.id);
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.button(tr("Set")).clicked() || enter {
                self.set_home();
            }
        });
        ui.horizontal(|ui| {
            let l = ui.label(tr("Zoom:"));
            // trailing_fill: the bare rail is invisible on some dark skins.
            ui.add(
                egui::Slider::new(&mut self.home_zoom, 2.0..=19.0)
                    .step_by(1.0)
                    .trailing_fill(true),
            )
            .labelled_by(l.id);
        });
        if self.home_msg.is_none() {
            match &self.draft.home {
                Some(h) => ui.label(crate::trf(
                    "Home: {name} ({lat}, {lng})",
                    &[
                        ("name", h.name.to_string().as_str()),
                        ("lat", format!("{:.4}", h.lat).as_str()),
                        ("lng", format!("{:.4}", h.lng).as_str()),
                    ],
                )),
                None => ui.label(tr("No home view set: empty projects open on Vienna.")),
            };
        } else {
            show_check(ui, &self.home_msg, false);
        }
    }
}

/// The path the store resolves right now (setup and env applied at launch).
fn current_db_path() -> String {
    giscraft_store::default_db_path().display().to_string()
}

fn welcome(ui: &mut egui::Ui) {
    ui.label(
        RichText::new(tr("A desktop GIS that stays on your machine"))
            .size(18.0)
            .strong(),
    );
    ui.label(tr("Find places, get directions, load GeoJSON, CSV, GPX, KML and photos, analyse and style them, and keep it all in one project file. The same commands work from the menus, the CLI (giscraft-mcp) and MCP clients such as Claude."));
    ui.add_space(6.0);
    ui.label(RichText::new(tr("Plan your map work")).strong());
    ui.label(tr("The Project Board (F9) keeps cards in the project file next to the layers. A card can point at a layer."));
    ui.add_space(6.0);
    ui.label(RichText::new(tr("Honest about the network")).strong());
    ui.label(tr("The next steps test the online services for real. If one is down you will see why, not a spinner."));
}

fn look_step(ui: &mut egui::Ui, skin: &mut SkinState) {
    ui.label(tr("Pick a skin for menus, panels and windows (with a dark skin the map gets a night version too). It applies at once and can be changed later under View > Skin or with the Sun/Moon button. Daylight Studio is the light skin with at least 7:1 text contrast."));
    ui.horizontal_wrapped(|ui| {
        for id in SkinId::ALL {
            if ui.selectable_label(skin.skin == id, id.label()).clicked() {
                skin.select(id);
            }
        }
    });
    ui.horizontal(|ui| {
        ui.label(tr("Light or dark:"));
        if skins::theme_toggle_button(ui, skin.skin.is_light()) {
            skin.toggle_daylight();
        }
    });
}

fn show_check(ui: &mut egui::Ui, result: &Check, busy: bool) {
    if busy {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(tr("Checking..."));
        });
        return;
    }
    match result {
        None => {
            ui.label(tr("Not checked yet."));
        }
        Some(Ok(msg)) => {
            ui.colored_label(ok_color(ui), msg);
        }
        Some(Err(msg)) => {
            ui.colored_label(bad_color(ui), msg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::kittest::Queryable;
    use egui_kittest::Harness;

    struct St {
        wizard: Onboarding,
        skin: SkinState,
        skipped: bool,
        fonts: bool,
    }

    #[test]
    fn first_run_opens_the_wizard_and_skip_only_closes_it() {
        let st = St {
            wizard: Onboarding::new(None),
            skin: SkinState::default(),
            skipped: false,
            fonts: false,
        };
        assert!(st.wizard.open, "no setup yet means the wizard opens");
        let mut h = Harness::builder()
            .with_size([1200.0, 900.0])
            .build_ui_state(
                |ui, st: &mut St| {
                    if !st.fonts {
                        craft_biz_ui::theme::install_fonts(ui.ctx());
                        st.fonts = true;
                        return;
                    }
                    if let Outcome::Skipped = st.wizard.show(ui.ctx(), &mut st.skin) {
                        st.skipped = true;
                    }
                },
                st,
            );
        h.run();
        assert!(h
            .query_by_label("A desktop GIS that stays on your machine")
            .is_some());
        h.get_by_label("Next").click();
        h.run();
        assert!(h.query_by_label("Project file:").is_some());
        h.get_by_label("Back").click();
        h.run();
        h.get_by_label("Skip for now").click();
        h.run();
        assert!(h.state().skipped);
        assert!(!h.state().wizard.open);
    }

    #[test]
    fn home_view_takes_a_city_or_lat_lng_and_refuses_unknowns() {
        let mut w = Onboarding::new(None);
        w.home_text = "Tokyo".to_string();
        w.set_home();
        assert_eq!(
            w.draft.home.as_ref().map(|h| h.name.as_str()),
            Some("Tokyo")
        );
        w.home_text = "47.0707, 15.4395".to_string();
        w.set_home();
        assert!(w
            .draft
            .home
            .as_ref()
            .is_some_and(|h| (h.lat - 47.0707).abs() < 1e-6));
        w.home_text = "Atlantis".to_string();
        w.set_home();
        assert!(matches!(w.home_msg, Some(Err(_))));
        assert!(
            w.draft
                .home
                .as_ref()
                .is_some_and(|h| (h.lat - 47.0707).abs() < 1e-6),
            "a failed lookup keeps the previous home"
        );
    }

    #[test]
    fn defaults_are_not_saved_as_overrides() {
        let mut w = Onboarding::new(None);
        w.overpass_text = OVERPASS_MIRRORS[0].1.to_string();
        let d = w.collect();
        assert_eq!(d.overpass_url, None);
        w.overpass_text = OVERPASS_MIRRORS[1].1.to_string();
        assert_eq!(
            w.collect().overpass_url.as_deref(),
            Some(OVERPASS_MIRRORS[1].1)
        );
    }

    #[test]
    fn an_existing_setup_does_not_open_the_wizard() {
        assert!(!Onboarding::new(Some(&GisSetup::default())).open);
    }
}
