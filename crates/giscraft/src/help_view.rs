use crate::help_text::{self as text, Section};
use crate::{n_, tr};
use eframe::egui::{self, RichText};
use giscraft_core::skills::SKILLS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HelpTab {
    #[default]
    GetStarted,
    Functions,
    Usage,
    TipsTricks,
    PitfallsSafety,
    PlannedExtensions,
    OtherCrafts,
    BundledSkills,
    ProjectDocs,
}

impl HelpTab {
    pub const ALL: &'static [HelpTab] = &[
        HelpTab::GetStarted,
        HelpTab::Functions,
        HelpTab::Usage,
        HelpTab::TipsTricks,
        HelpTab::PitfallsSafety,
        HelpTab::PlannedExtensions,
        HelpTab::OtherCrafts,
        HelpTab::BundledSkills,
        HelpTab::ProjectDocs,
    ];

    pub fn label(self) -> &'static str {
        match self {
            HelpTab::GetStarted => n_("Get Started"),
            HelpTab::Functions => n_("Functions"),
            HelpTab::Usage => n_("Usage"),
            HelpTab::TipsTricks => n_("Tips & Tricks"),
            HelpTab::PitfallsSafety => n_("Pitfalls & Safety"),
            HelpTab::PlannedExtensions => n_("Planned Extensions"),
            HelpTab::OtherCrafts => n_("Other Crafts"),
            HelpTab::BundledSkills => n_("Bundled Skills"),
            HelpTab::ProjectDocs => n_("Project Files & Docs"),
        }
    }
}

struct DocEntry {
    name: &'static str,
    summary: &'static str,
    content: &'static str,
}

const PROJECT_DOCS: &[DocEntry] = &[
    DocEntry {
        name: "HELP.md",
        summary: n_("Comprehensive GISCraft Manual & Spatial Intelligence Handbook"),
        content: include_str!("../../../HELP.md"),
    },
    DocEntry {
        name: "README.md",
        summary: n_("Project overview, install, preview, and crate status"),
        content: include_str!("../../../README.md"),
    },
    DocEntry {
        name: "docs/TOOLS.md",
        summary: n_("Reference for all MCP tools and matching CLI subcommands"),
        content: include_str!("../../../docs/TOOLS.md"),
    },
    DocEntry {
        name: "docs/PRD.md",
        summary: n_("Product Requirements Document"),
        content: include_str!("../../../docs/PRD.md"),
    },
    DocEntry {
        name: "docs/TIERED_PLAN.md",
        summary: n_("Tiered implementation plan across L1/L2/L3"),
        content: include_str!("../../../docs/TIERED_PLAN.md"),
    },
    DocEntry {
        name: "docs/ECOSYSTEM.md",
        summary: n_("Data sources, OSM/GeoJSON/CRS standards, and output targets"),
        content: include_str!("../../../docs/ECOSYSTEM.md"),
    },
    DocEntry {
        name: "docs/ARCHITECTURE.md",
        summary: n_("L1/L2/L3 architecture, command bus, and SQLite project store"),
        content: include_str!("../../../docs/ARCHITECTURE.md"),
    },
    DocEntry {
        name: "docs/WRAPPEE.md",
        summary: n_("Clean-room desktop GIS reference scope and boundary"),
        content: include_str!("../../../docs/WRAPPEE.md"),
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteAction {
    OpenHelp(HelpTab),
    OpenShortcuts,
    OpenLicenses,
    OpenAbout,
    Refresh,
    ZoomIn,
    ZoomOut,
    FitData,
    GoToPlace,
    LocateMe,
    FollowMe,
    Directions,
    Reach,
    Departures,
    ToggleAttributes,
    ToggleLeftPanel,
    ToggleRightPanel,
    ResetVienna,
    ToggleChat,
    ShowAllLayers,
    HideAllLayers,
    RemoveSelectedLayer,
    ZoomToSelectedLayer,
    OpenOsmDownload,
    OpenGeocode,
    OpenWkt,
    OpenConfig,
    OpenLlmSettings,
    ToggleBoard,
    FindPlaces,
    ToggleTheme,
    OpenSetup,
}

pub struct PaletteEntry {
    pub label: &'static str,
    pub shortcut: &'static str,
    pub category: &'static str,
    pub action: PaletteAction,
}

pub const PALETTE_ENTRIES: &[PaletteEntry] = &[
    PaletteEntry {
        label: n_("Help: Getting Started"),
        shortcut: "",
        category: "Help",
        action: PaletteAction::OpenHelp(HelpTab::GetStarted),
    },
    PaletteEntry {
        label: n_("Help: Functions & Crates"),
        shortcut: "",
        category: "Help",
        action: PaletteAction::OpenHelp(HelpTab::Functions),
    },
    PaletteEntry {
        label: n_("Help: Usage (GUI, CLI & MCP)"),
        shortcut: "",
        category: "Help",
        action: PaletteAction::OpenHelp(HelpTab::Usage),
    },
    PaletteEntry {
        label: n_("Help: Tips & Tricks"),
        shortcut: "",
        category: "Help",
        action: PaletteAction::OpenHelp(HelpTab::TipsTricks),
    },
    PaletteEntry {
        label: n_("Help: Common Pitfalls & Safety"),
        shortcut: "",
        category: "Help",
        action: PaletteAction::OpenHelp(HelpTab::PitfallsSafety),
    },
    PaletteEntry {
        label: n_("Help: Planned Extensions"),
        shortcut: "",
        category: "Help",
        action: PaletteAction::OpenHelp(HelpTab::PlannedExtensions),
    },
    PaletteEntry {
        label: n_("Help: Bundled Skills"),
        shortcut: "",
        category: "Help",
        action: PaletteAction::OpenHelp(HelpTab::BundledSkills),
    },
    PaletteEntry {
        label: n_("Help: Project Files & Docs"),
        shortcut: "",
        category: "Help",
        action: PaletteAction::OpenHelp(HelpTab::ProjectDocs),
    },
    PaletteEntry {
        label: n_("Help: Keyboard Shortcuts"),
        shortcut: "F1 / Ctrl+/",
        category: "Help",
        action: PaletteAction::OpenShortcuts,
    },
    PaletteEntry {
        label: n_("Help: Licenses & Notices"),
        shortcut: "",
        category: "Help",
        action: PaletteAction::OpenLicenses,
    },
    PaletteEntry {
        label: n_("Help: About GISCraft"),
        shortcut: "",
        category: "Help",
        action: PaletteAction::OpenAbout,
    },
    PaletteEntry {
        label: n_("Project: Refresh Layers & Features"),
        shortcut: "F5",
        category: "Project",
        action: PaletteAction::Refresh,
    },
    PaletteEntry {
        label: n_("View: Zoom In"),
        shortcut: "Ctrl+=",
        category: "View",
        action: PaletteAction::ZoomIn,
    },
    PaletteEntry {
        label: n_("View: Zoom Out"),
        shortcut: "Ctrl+-",
        category: "View",
        action: PaletteAction::ZoomOut,
    },
    PaletteEntry {
        label: n_("View: Fit Data to Window"),
        shortcut: "Ctrl+0",
        category: "View",
        action: PaletteAction::FitData,
    },
    PaletteEntry {
        label: n_("View: Go to Place..."),
        shortcut: "Ctrl+G",
        category: "View",
        action: PaletteAction::GoToPlace,
    },
    PaletteEntry {
        label: n_("View: Locate Me"),
        shortcut: "Ctrl+L",
        category: "View",
        action: PaletteAction::LocateMe,
    },
    PaletteEntry {
        label: n_("View: Follow Me (on/off)"),
        shortcut: "Ctrl+Shift+L",
        category: "View",
        action: PaletteAction::FollowMe,
    },
    PaletteEntry {
        label: n_("View: Directions (walk, bike, car)..."),
        shortcut: "Ctrl+D",
        category: "View",
        action: PaletteAction::Directions,
    },
    PaletteEntry {
        label: n_("View: How Far Can I Get..."),
        shortcut: "Ctrl+R",
        category: "View",
        action: PaletteAction::Reach,
    },
    PaletteEntry {
        label: n_("View: Departures Nearby"),
        shortcut: "Ctrl+Shift+D",
        category: "View",
        action: PaletteAction::Departures,
    },
    PaletteEntry {
        label: n_("View: Toggle Attribute Table"),
        shortcut: "F6",
        category: "View",
        action: PaletteAction::ToggleAttributes,
    },
    PaletteEntry {
        label: n_("View: Toggle Layers Panel (Left Sidebar)"),
        shortcut: "F7",
        category: "View",
        action: PaletteAction::ToggleLeftPanel,
    },
    PaletteEntry {
        label: n_("View: Toggle Styling & Toolbox (Right Sidebar)"),
        shortcut: "F8",
        category: "View",
        action: PaletteAction::ToggleRightPanel,
    },
    PaletteEntry {
        label: n_("Find places (cafes, pharmacies, playgrounds...)"),
        shortcut: "F3",
        category: "View",
        action: PaletteAction::FindPlaces,
    },
    PaletteEntry {
        label: n_("View: Project Board"),
        shortcut: "F9",
        category: "View",
        action: PaletteAction::ToggleBoard,
    },
    PaletteEntry {
        label: n_("View: Toggle Daylight / dark skin"),
        shortcut: "",
        category: "View",
        action: PaletteAction::ToggleTheme,
    },
    PaletteEntry {
        label: n_("Help: First-run Setup..."),
        shortcut: "",
        category: "Help",
        action: PaletteAction::OpenSetup,
    },
    PaletteEntry {
        label: n_("View: Reset Canvas to Vienna"),
        shortcut: "",
        category: "View",
        action: PaletteAction::ResetVienna,
    },
    PaletteEntry {
        label: n_("AI: Toggle Spatial Chat Dock"),
        shortcut: "Ctrl+J",
        category: "AI",
        action: PaletteAction::ToggleChat,
    },
    PaletteEntry {
        label: n_("Layer: Show All Layers"),
        shortcut: "",
        category: "Layer",
        action: PaletteAction::ShowAllLayers,
    },
    PaletteEntry {
        label: n_("Layer: Hide All Layers"),
        shortcut: "",
        category: "Layer",
        action: PaletteAction::HideAllLayers,
    },
    PaletteEntry {
        label: n_("Layer: Remove Selected Layer"),
        shortcut: "Delete",
        category: "Layer",
        action: PaletteAction::RemoveSelectedLayer,
    },
    PaletteEntry {
        label: n_("Layer: Zoom to Selected Layer"),
        shortcut: "",
        category: "Layer",
        action: PaletteAction::ZoomToSelectedLayer,
    },
    PaletteEntry {
        label: n_("Processing: Download OSM Features (Overpass)..."),
        shortcut: "",
        category: "Processing",
        action: PaletteAction::OpenOsmDownload,
    },
    PaletteEntry {
        label: n_("Processing: Geocode Places to Layer..."),
        shortcut: "",
        category: "Processing",
        action: PaletteAction::OpenGeocode,
    },
    PaletteEntry {
        label: n_("Plugins: Show WKT Geometry..."),
        shortcut: "",
        category: "Plugins",
        action: PaletteAction::OpenWkt,
    },
    PaletteEntry {
        label: n_("Settings: Configuration..."),
        shortcut: "",
        category: "Settings",
        action: PaletteAction::OpenConfig,
    },
    PaletteEntry {
        label: n_("Settings: LLM & Chat Settings..."),
        shortcut: "",
        category: "Settings",
        action: PaletteAction::OpenLlmSettings,
    },
];

pub struct HelpState {
    pub open: bool,
    pub active_tab: HelpTab,
    pub selected_skill: usize,
    pub selected_doc: usize,
    pub show_shortcuts: bool,
    pub show_licenses: bool,
    pub show_palette: bool,
    pub palette_query: String,
    pub palette_focus_requested: bool,
}

impl Default for HelpState {
    fn default() -> Self {
        Self {
            open: false,
            active_tab: HelpTab::GetStarted,
            selected_skill: 0,
            selected_doc: 0,
            show_shortcuts: false,
            show_licenses: false,
            show_palette: false,
            palette_query: String::new(),
            palette_focus_requested: false,
        }
    }
}

impl HelpState {
    pub fn open_tab(&mut self, tab: HelpTab) {
        self.active_tab = tab;
        self.open = true;
    }

    pub fn open_palette(&mut self) {
        self.show_palette = true;
        self.palette_query.clear();
        self.palette_focus_requested = true;
    }

    pub fn show_help_center(&mut self, ctx: &egui::Context) {
        if !self.open {
            return;
        }
        let mut keep_open = self.open;
        egui::Window::new(tr("GISCraft Help Center"))
            .open(&mut keep_open)
            .default_width(780.0)
            .default_height(540.0)
            .min_width(620.0)
            .min_height(420.0)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for &tab in HelpTab::ALL {
                        let selected = self.active_tab == tab;
                        if ui.selectable_label(selected, tr(tab.label())).clicked() {
                            self.active_tab = tab;
                        }
                    }
                });
                ui.separator();

                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.active_tab {
                        HelpTab::GetStarted => render_get_started(ui),
                        HelpTab::Functions => render_functions(ui),
                        HelpTab::Usage => render_usage(ui),
                        HelpTab::TipsTricks => render_tips_tricks(ui),
                        HelpTab::PitfallsSafety => render_pitfalls_safety(ui),
                        HelpTab::PlannedExtensions => render_planned_extensions(ui),
                        HelpTab::OtherCrafts => render_other_crafts(ui),
                        HelpTab::BundledSkills => {
                            render_bundled_skills(ui, &mut self.selected_skill)
                        }
                        HelpTab::ProjectDocs => render_project_docs(ui, &mut self.selected_doc),
                    });
            });
        self.open = keep_open;
    }

    pub fn show_shortcuts_modal(&mut self, ctx: &egui::Context) {
        if !self.show_shortcuts {
            return;
        }
        let mut keep_open = self.show_shortcuts;
        egui::Window::new(tr("Keyboard Shortcuts"))
            .open(&mut keep_open)
            .default_width(520.0)
            .collapsible(false)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() - 160.0).max(200.0))
                    .show(ui, |ui| {
                        for (i, (title, rows)) in text::SHORTCUTS.iter().enumerate() {
                            if i > 0 {
                                ui.add_space(8.0);
                            }
                            ui.heading(tr(title));
                            egui::Grid::new(("shortcuts", i))
                                .num_columns(2)
                                .min_col_width(200.0)
                                .show(ui, |ui| {
                                    for (keys, about) in *rows {
                                        ui.monospace(tr(keys));
                                        ui.label(tr(about));
                                        ui.end_row();
                                    }
                                });
                        }
                    });

                ui.add_space(10.0);
                if ui.button(tr("Close")).clicked() {
                    self.show_shortcuts = false;
                }
            });
        if !keep_open {
            self.show_shortcuts = false;
        }
    }

    pub fn show_licenses_modal(&mut self, ctx: &egui::Context) {
        if !self.show_licenses {
            return;
        }
        let mut keep_open = self.show_licenses;
        egui::Window::new(tr("Licenses & Notices"))
            .open(&mut keep_open)
            .default_width(580.0)
            .collapsible(false)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    section(ui, &text::LICENSE);
                    section(ui, &text::DATA_LICENSE);
                    ui.heading(tr("Key Rust Crate Attributions"));
                    for line in text::CRATES {
                        ui.label(format!("\u{2022} {line}"));
                    }

                    ui.add_space(10.0);
                    if ui.button(tr("Close")).clicked() {
                        self.show_licenses = false;
                    }
                });
            });
        if !keep_open {
            self.show_licenses = false;
        }
    }

    pub fn show_command_palette(&mut self, ctx: &egui::Context) -> Option<PaletteAction> {
        if !self.show_palette {
            return None;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.show_palette = false;
            return None;
        }

        let query_lower = self.palette_query.trim().to_lowercase();
        let matches: Vec<&PaletteEntry> = PALETTE_ENTRIES
            .iter()
            .filter(|e| {
                query_lower.is_empty()
                    || e.label.to_lowercase().contains(&query_lower)
                    || tr(e.label).to_lowercase().contains(&query_lower)
                    || e.category.to_lowercase().contains(&query_lower)
                    || e.shortcut.to_lowercase().contains(&query_lower)
            })
            .collect();

        let mut triggered: Option<PaletteAction> = None;
        let mut keep_open = self.show_palette;

        egui::Window::new(tr("Command Palette"))
            .open(&mut keep_open)
            .default_width(520.0)
            .collapsible(false)
            .show(ctx, |ui| {
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut self.palette_query)
                        .hint_text(tr(
                            "Type a command (e.g. buffer, geocoder, shortcuts, skills)...",
                        ))
                        .desired_width(f32::INFINITY),
                );
                if self.palette_focus_requested {
                    resp.request_focus();
                    self.palette_focus_requested = false;
                }
                if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    if let Some(first) = matches.first() {
                        triggered = Some(first.action);
                    }
                }
                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .show(ui, |ui| {
                        if matches.is_empty() {
                            ui.label(tr("No matching commands."));
                        } else {
                            for entry in &matches {
                                ui.horizontal(|ui| {
                                    if ui.button(tr(entry.label)).clicked() {
                                        triggered = Some(entry.action);
                                    }
                                    if !entry.shortcut.is_empty() {
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.monospace(entry.shortcut);
                                            },
                                        );
                                    }
                                });
                            }
                        }
                    });
            });

        if triggered.is_some() || !keep_open {
            self.show_palette = false;
        }
        triggered
    }
}

/// A heading and its points, in the active language.
fn section(ui: &mut egui::Ui, (title, points): &Section) {
    ui.heading(tr(title));
    ui.add_space(2.0);
    for p in *points {
        point(ui, "\u{2022}", &tr(p));
    }
    ui.add_space(10.0);
}

/// One point; wrapped lines stay clear of the bullet or number.
fn point(ui: &mut egui::Ui, mark: &str, words: &str) {
    ui.horizontal_top(|ui| {
        ui.add_space(4.0);
        ui.label(mark);
        ui.vertical(|ui| {
            ui.add(egui::Label::new(words).wrap());
        });
    });
}

fn render_get_started(ui: &mut egui::Ui) {
    section(ui, &text::ABOUT);
    ui.heading(tr(text::TOUR.0));
    ui.add_space(2.0);
    for (i, p) in text::TOUR.1.iter().enumerate() {
        point(ui, &format!("{}.", i + 1), &tr(p));
    }
    ui.add_space(10.0);
    section(ui, &text::WAY);
}

fn render_functions(ui: &mut egui::Ui) {
    for s in text::FUNCTIONS {
        section(ui, s);
    }
}

fn render_usage(ui: &mut egui::Ui) {
    section(ui, &text::USAGE_APP);
    ui.heading(tr("CLI (--json) Workflow"));
    ui.add_space(2.0);
    for line in text::USAGE_CLI {
        ui.monospace(*line);
    }
    ui.add_space(10.0);
    section(ui, &text::USAGE_MCP);
    ui.monospace(text::TOOL_NAMES);
}

fn render_tips_tricks(ui: &mut egui::Ui) {
    section(ui, &text::TIPS);
}

fn render_pitfalls_safety(ui: &mut egui::Ui) {
    for s in text::PITFALLS {
        section(ui, s);
    }
}

fn render_planned_extensions(ui: &mut egui::Ui) {
    section(ui, &text::PLANNED);
}

fn render_other_crafts(ui: &mut egui::Ui) {
    section(ui, &text::OTHER_CRAFTS);
}

fn render_bundled_skills(ui: &mut egui::Ui, selected_idx: &mut usize) {
    ui.heading(format!("{} ({})", tr("Bundled Skills"), SKILLS.len()));
    if SKILLS.is_empty() {
        ui.label(tr("No bundled skills found."));
        return;
    }
    if *selected_idx >= SKILLS.len() {
        *selected_idx = 0;
    }
    ui.horizontal_wrapped(|ui| {
        for (i, s) in SKILLS.iter().enumerate() {
            if ui.selectable_label(*selected_idx == i, s.name).clicked() {
                *selected_idx = i;
            }
        }
    });
    ui.separator();
    let skill = &SKILLS[*selected_idx];
    ui.label(RichText::new(skill.name).strong());
    ui.monospace(format!(
        "URI: {} ({} bytes)",
        skill.uri,
        skill.content.len()
    ));
    ui.label(skill.description);
    ui.add_space(6.0);
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.monospace(skill.content);
    });
}

fn render_project_docs(ui: &mut egui::Ui, selected_idx: &mut usize) {
    ui.heading(format!(
        "{} ({})",
        tr("Project Files & Docs"),
        PROJECT_DOCS.len()
    ));
    if *selected_idx >= PROJECT_DOCS.len() {
        *selected_idx = 0;
    }
    ui.horizontal_wrapped(|ui| {
        for (i, doc) in PROJECT_DOCS.iter().enumerate() {
            if ui.selectable_label(*selected_idx == i, doc.name).clicked() {
                *selected_idx = i;
            }
        }
    });
    ui.separator();
    let doc = &PROJECT_DOCS[*selected_idx];
    ui.label(RichText::new(doc.name).strong());
    ui.label(tr(doc.summary));
    ui.add_space(6.0);
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.monospace(doc.content);
    });
}
