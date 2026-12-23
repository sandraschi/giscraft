//! Project board window: the shared craft-biz-ui kanban over the `tasks` table of the
//! project database. The widget never changes data itself; every event goes through the
//! same giscraft-store functions the CLI (`giscraft-mcp task-*`) and the MCP tools
//! (`task.*`) use, and the board re-reads the table afterwards, so all three agree.
use crate::tr;
use craft_biz_ui::kanban::{Board, Card, Column, Event};
use craft_biz_ui::Tone;
use egui::{Context, RichText};
use giscraft_store as store;
use store::{StoredTask, TASK_COLUMNS};

const UNDO_DEPTH: usize = 30;
pub const BOARD_ID: &str = "gis_project_board";

/// One starter card: `(column, title, note)`.
pub type TemplateCard = (&'static str, &'static str, &'static str);
/// Named starter board pack: `(name, cards)`.
pub type BoardTemplate = (&'static str, &'static [TemplateCard]);

/// Everyday starter card packs for non-GIS users.
pub const BOARD_TEMPLATES: &[BoardTemplate] = &[
    (
        crate::n_("Weekend Trip"),
        &[
            (
                "ideas",
                crate::n_("Pick neighborhood and must-see spots"),
                crate::n_("Use Find places (F3) to drop pins"),
            ),
            (
                "todo",
                crate::n_("Check transit or walking times"),
                crate::n_("Use View > Directions (Ctrl+D)"),
            ),
            (
                "todo",
                crate::n_("Export map PNG for offline sharing"),
                crate::n_("Use File > Export > Map as PNG (Ctrl+E)"),
            ),
        ],
    ),
    (
        crate::n_("Apartment Hunt"),
        &[
            (
                "ideas",
                crate::n_("Import shortlist CSV or drop pins"),
                crate::n_("Drag a CSV with lat/lng onto the map"),
            ),
            (
                "todo",
                crate::n_("Check nearby pharmacies, transit & parks"),
                crate::n_("Use Find places (F3) around each listing"),
            ),
            (
                "doing",
                crate::n_("Schedule viewings & note pros/cons"),
                crate::n_("Pin each listing to a card with notes"),
            ),
        ],
    ),
    (
        crate::n_("Neighborhood Audit"),
        &[
            (
                "ideas",
                crate::n_("Download local POIs from OpenStreetMap"),
                crate::n_("Use Find places (F3) or Processing > OSM"),
            ),
            (
                "todo",
                crate::n_("Walk route and verify opening hours"),
                crate::n_("Use View > Follow Me (Ctrl+Shift+L)"),
            ),
            (
                "review",
                crate::n_("Export verified GeoJSON for uMap / OSM"),
                crate::n_("Use File > Export > Selected Layer as GeoJSON"),
            ),
        ],
    ),
    (
        crate::n_("Hike Prep"),
        &[
            (
                "todo",
                crate::n_("Import GPX track"),
                crate::n_("Drag a .gpx file onto the map window"),
            ),
            (
                "todo",
                crate::n_("Check shelters, water & transit stops"),
                crate::n_("Use Find places (F3) along the trail"),
            ),
            (
                "todo",
                crate::n_("Save printable trail map PNG"),
                crate::n_("Use File > Export > Map as PNG (Ctrl+E)"),
            ),
        ],
    ),
];

#[derive(Debug, Clone, Default)]
struct AddDraft {
    column: String,
    title: String,
    note: String,
    layer: Option<String>,
}

/// How to reverse one change.
#[derive(Debug, Clone)]
enum Undo {
    Move {
        id: i64,
        column: String,
        index: usize,
    },
    Delete {
        id: i64,
    },
    Restore {
        task: StoredTask,
        index: usize,
    },
    Note {
        id: i64,
        note: String,
    },
}

/// What the board asks of the main window.
#[derive(Debug, Clone, PartialEq)]
pub enum BoardOut {
    Status(String),
    /// Select this layer and fit the map to it.
    FocusLayer(String),
}

pub struct ProjectBoardUi {
    pub open: bool,
    /// None means the default project database (the one the rest of the app uses).
    db: Option<String>,
    tasks: Vec<StoredTask>,
    /// Last read failed; shown in the window, and changes are refused until a read works.
    error: Option<String>,
    selected: Option<i64>,
    undo: Vec<Undo>,
    add: Option<AddDraft>,
    note_draft: String,
    filter: String,
}

fn tone(column: &str) -> Tone {
    match column {
        "ideas" => Tone::Violet,
        "todo" => Tone::Info,
        "doing" => Tone::Accent,
        "review" => Tone::Warn,
        "done" => Tone::Ok,
        _ => Tone::Neutral,
    }
}

fn title_of(column: &str) -> String {
    crate::tr(store::task_column_title(column).unwrap_or(column))
}

fn err(e: store::StoreError) -> String {
    e.to_string()
}

impl ProjectBoardUi {
    /// No IO here: the table is read when the window opens.
    pub fn new(db: Option<String>) -> Self {
        Self {
            open: false,
            db,
            tasks: Vec::new(),
            error: None,
            selected: None,
            undo: Vec::new(),
            add: None,
            note_draft: String::new(),
            filter: String::new(),
        }
    }

    fn conn(&self) -> Result<store::Connection, String> {
        store::open_at(self.db.as_deref()).map_err(err)
    }

    /// Re-read the table. Errors are kept for display, never turned into an empty board
    /// that could be mistaken for "no tasks".
    pub fn reload(&mut self) {
        match self
            .conn()
            .and_then(|c| store::list_tasks(&c, None).map_err(err))
        {
            Ok(t) => {
                self.tasks = t;
                self.error = None;
            }
            Err(e) => self.error = Some(e),
        }
        if let Some(id) = self.selected {
            if !self.tasks.iter().any(|t| t.id == id) {
                self.selected = None;
            }
        }
    }

    pub fn toggle(&mut self) {
        self.open = !self.open;
        if self.open {
            self.reload();
        }
    }

    /// Open the board pre-filled with a draft card from a clicked map feature.
    pub fn open_with_draft(&mut self, title: String, note: String, layer: Option<String>) {
        self.open = true;
        self.reload();
        self.add = Some(AddDraft {
            column: "todo".to_string(),
            title,
            note,
            layer,
        });
    }

    /// Seed starter cards from a named template in `BOARD_TEMPLATES`.
    pub fn seed_template(&mut self, template_name: &str) -> String {
        let Some((_, cards)) = BOARD_TEMPLATES.iter().find(|(n, _)| *n == template_name) else {
            return format!("Board: unknown template '{template_name}'.");
        };
        let mut count = 0usize;
        for (col, title, note) in *cards {
            let msg = self.add_task(col, &crate::tr(title), &crate::tr(note), None);
            if msg.starts_with("Added ") {
                count += 1;
            }
        }
        crate::trf(
            "Seeded {count} cards from '{template_name}'.",
            &[
                ("count", count.to_string().as_str()),
                ("template_name", template_name.to_string().as_str()),
            ],
        )
    }

    #[cfg(test)]
    pub fn tasks(&self) -> &[StoredTask] {
        &self.tasks
    }

    fn index_in_column(&self, id: i64) -> Option<(String, usize)> {
        let t = self.tasks.iter().find(|t| t.id == id)?;
        let idx = self
            .tasks
            .iter()
            .filter(|o| o.column == t.column)
            .position(|o| o.id == id)?;
        Some((t.column.clone(), idx))
    }

    fn push_undo(&mut self, u: Undo) {
        self.undo.push(u);
        if self.undo.len() > UNDO_DEPTH {
            self.undo.remove(0);
        }
    }

    /// Run one store change, then re-read. Returns the status line.
    fn run(&mut self, f: impl FnOnce(&store::Connection) -> Result<String, String>) -> String {
        if let Some(e) = &self.error {
            return format!("Board not changed: the project database could not be read ({e}).");
        }
        let out = self.conn().and_then(|c| f(&c));
        self.reload();
        match out {
            Ok(m) => m,
            Err(e) => format!("Board: {e}"),
        }
    }

    pub fn add_task(
        &mut self,
        column: &str,
        title: &str,
        note: &str,
        layer: Option<&str>,
    ) -> String {
        let (column, title, note, layer) = (
            column.to_string(),
            title.to_string(),
            note.to_string(),
            layer.map(str::to_string),
        );
        let mut added = None;
        let msg = self.run(|c| {
            let t = store::add_task(c, &column, &title, &note, layer.as_deref()).map_err(err)?;
            added = Some(t.id);
            Ok(format!("Added '{}' to {}.", t.title, title_of(&t.column)))
        });
        if let Some(id) = added {
            self.push_undo(Undo::Delete { id });
        }
        msg
    }

    fn move_to(&mut self, id: i64, to: &str, index: Option<usize>, record: bool) -> String {
        let before = self.index_in_column(id);
        let to_owned = to.to_string();
        let mut moved = false;
        let msg = self.run(
            |c| match store::move_task(c, id, &to_owned, index).map_err(err)? {
                true => {
                    moved = true;
                    Ok(format!("Moved to {}.", title_of(&to_owned)))
                }
                false => Err(format!("no task with id {id}")),
            },
        );
        if moved && record {
            if let Some((column, index)) = before {
                self.push_undo(Undo::Move { id, column, index });
            }
        }
        msg
    }

    fn remove(&mut self, id: i64) -> String {
        let before = self
            .tasks
            .iter()
            .find(|t| t.id == id)
            .cloned()
            .zip(self.index_in_column(id).map(|(_, i)| i));
        let mut gone = false;
        let msg = self.run(|c| match store::remove_task(c, id).map_err(err)? {
            true => {
                gone = true;
                Ok("Card removed.".to_string())
            }
            false => Err(format!("no task with id {id}")),
        });
        if gone {
            if let Some((task, index)) = before {
                self.push_undo(Undo::Restore { task, index });
            }
            if self.selected == Some(id) {
                self.selected = None;
            }
        }
        msg
    }

    fn set_note(&mut self, id: i64, note: &str) -> String {
        let old = self
            .tasks
            .iter()
            .find(|t| t.id == id)
            .map(|t| t.note.clone());
        let note_owned = note.to_string();
        let mut done = false;
        let msg = self.run(
            |c| match store::set_task_note(c, id, &note_owned).map_err(err)? {
                true => {
                    done = true;
                    Ok("Note saved.".to_string())
                }
                false => Err(format!("no task with id {id}")),
            },
        );
        if done {
            if let Some(note) = old {
                self.push_undo(Undo::Note { id, note });
            }
        }
        msg
    }

    /// Reverse the last change. A removed card comes back with a new id (the database
    /// hands out ids), in its old column and place.
    pub fn undo_last(&mut self) -> String {
        let Some(u) = self.undo.pop() else {
            return "Nothing to undo.".to_string();
        };
        match u {
            Undo::Move { id, column, index } => {
                let m = self.move_to(id, &column, Some(index), false);
                format!("Undone. {m}")
            }
            Undo::Delete { id } => {
                let m = self.run(|c| match store::remove_task(c, id).map_err(err)? {
                    true => Ok("Undone: card removed again.".to_string()),
                    false => Err(format!("no task with id {id}")),
                });
                m
            }
            Undo::Restore { task, index } => self.run(|c| {
                let t = store::add_task(
                    c,
                    &task.column,
                    &task.title,
                    &task.note,
                    task.layer_id.as_deref(),
                )
                .or_else(|_| store::add_task(c, &task.column, &task.title, &task.note, None))
                .map_err(err)?;
                store::move_task(c, t.id, &task.column, Some(index)).map_err(err)?;
                Ok(format!("Undone: '{}' is back.", t.title))
            }),
            Undo::Note { id, note } => self.run(|c| {
                store::set_task_note(c, id, &note).map_err(err)?;
                Ok("Undone: note restored.".to_string())
            }),
        }
    }

    fn cards(&self, layers: &[(String, String)]) -> Vec<Card> {
        let needle = self.filter.trim().to_lowercase();
        self.tasks
            .iter()
            .filter(|t| {
                if needle.is_empty() {
                    return true;
                }
                let layer_name = t.layer_id.as_deref().map(|l| {
                    layers
                        .iter()
                        .find(|(id, _)| id == l)
                        .map(|(_, n)| n.as_str())
                        .unwrap_or(l)
                });
                t.title.to_lowercase().contains(&needle)
                    || t.note.to_lowercase().contains(&needle)
                    || layer_name.is_some_and(|n| n.to_lowercase().contains(&needle))
            })
            .map(|t| {
                let mut tags = Vec::new();
                if let Some(l) = &t.layer_id {
                    let name = layers
                        .iter()
                        .find(|(id, _)| id == l)
                        .map(|(_, n)| n.clone())
                        .unwrap_or_else(|| l.clone());
                    tags.push((name, Tone::Teal));
                }
                let mut meta = Vec::new();
                if !t.note.is_empty() {
                    meta.push(t.note.chars().take(60).collect::<String>());
                }
                Card {
                    id: t.id.to_string(),
                    column: t.column.clone(),
                    lane: String::new(),
                    key: format!("#{}", t.id),
                    title: t.title.clone(),
                    tags,
                    accent: tone(&t.column),
                    badge: None,
                    assignee: None,
                    meta,
                    blocked: None,
                    done: t.column == "done",
                }
            })
            .collect()
    }

    /// Draw the window. `layers` is (id, name) of the project's layers, for linking cards.
    pub fn show(&mut self, ctx: &Context, layers: &[(String, String)]) -> Vec<BoardOut> {
        let mut out = Vec::new();
        if !self.open {
            return out;
        }
        let mut open = self.open;
        egui::Window::new(tr("Project Board"))
            .open(&mut open)
            .default_size([1100.0, 600.0])
            .resizable(true)
            .show(ctx, |ui| {
                if let Some(e) = &self.error {
                    let red = if ui.visuals().dark_mode {
                        egui::Color32::from_rgb(248, 113, 113)
                    } else {
                        egui::Color32::from_rgb(185, 28, 28)
                    };
                    ui.colored_label(red, format!("Could not read the board: {e}"));
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.button(tr("New card...")).clicked() {
                        self.add = Some(AddDraft {
                            column: "todo".to_string(),
                            ..AddDraft::default()
                        });
                    }
                    ui.menu_button(tr("Templates"), |ui| {
                        for (name, _) in BOARD_TEMPLATES {
                            if ui.button(*name).clicked() {
                                out.push(BoardOut::Status(self.seed_template(name)));
                                ui.close();
                            }
                        }
                    });
                    if ui
                        .add_enabled(!self.undo.is_empty(), egui::Button::new(tr("Undo")))
                        .clicked()
                    {
                        out.push(BoardOut::Status(self.undo_last()));
                    }
                    if ui.button(tr("Reload")).clicked() {
                        self.reload();
                    }
                    ui.separator();
                    ui.label(tr("Filter:"));
                    let f =
                        ui.add(egui::TextEdit::singleline(&mut self.filter).desired_width(140.0));
                    f.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr("Filter:"))
                    });
                    if !self.filter.is_empty() && ui.button(tr("Clear")).clicked() {
                        self.filter.clear();
                    }
                    ui.separator();
                    for (id, title) in TASK_COLUMNS {
                        let n = self.tasks.iter().filter(|t| t.column == id).count();
                        ui.label(format!("{title}: {n}"));
                    }
                });
                if let Some(m) = self.add_form(ui, layers) {
                    out.push(BoardOut::Status(m));
                }
                // The selected card sits above the board: the board scrolls and takes all
                // remaining height, so anything drawn after it ends up outside the window.
                out.extend(self.detail(ui, layers));
                ui.separator();
                let columns: Vec<Column> = TASK_COLUMNS
                    .iter()
                    .map(|(id, title)| Column::new(*id, *title, tone(id)))
                    .collect();
                let cards = self.cards(layers);
                let selected = self.selected.map(|s| s.to_string());
                let events = Board::new(BOARD_ID, &columns, &cards)
                    .selected(selected.as_deref())
                    .show(ui);
                for ev in events {
                    if let Some(m) = self.handle(ev) {
                        out.push(BoardOut::Status(m));
                    }
                }
            });
        self.open = open;
        out
    }

    fn handle(&mut self, ev: Event) -> Option<String> {
        let parse = |s: &str| s.parse::<i64>().ok();
        match ev {
            Event::Moved {
                card, to, index, ..
            } => {
                let id = parse(&card)?;
                Some(self.move_to(id, &to, Some(index), true))
            }
            Event::Refused { reason, .. } => Some(reason),
            Event::Select(id) | Event::Open(id) => {
                if let Some(id) = parse(&id) {
                    self.note_draft = self
                        .tasks
                        .iter()
                        .find(|t| t.id == id)
                        .map(|t| t.note.clone())
                        .unwrap_or_default();
                    self.selected = Some(id);
                }
                None
            }
            Event::Add { column, .. } => {
                self.add = Some(AddDraft {
                    column,
                    ..AddDraft::default()
                });
                None
            }
            Event::Undo => Some(self.undo_last()),
        }
    }

    fn add_form(&mut self, ui: &mut egui::Ui, layers: &[(String, String)]) -> Option<String> {
        let mut submit = false;
        let mut cancel = false;
        {
            let d = self.add.as_mut()?;
            ui.group(|ui| {
                ui.label(RichText::new(tr("New card")).strong());
                egui::Grid::new("gis_board_add")
                    .num_columns(2)
                    .show(ui, |ui| {
                        let l = ui.label(tr("Column"));
                        egui::ComboBox::from_id_salt("gis_board_add_col")
                            .selected_text(title_of(&d.column).to_string())
                            .show_ui(ui, |ui| {
                                for (id, title) in TASK_COLUMNS {
                                    ui.selectable_value(&mut d.column, id.to_string(), title);
                                }
                            })
                            .response
                            .labelled_by(l.id);
                        ui.end_row();
                        let l = ui.label(tr("Title"));
                        ui.text_edit_singleline(&mut d.title).labelled_by(l.id);
                        ui.end_row();
                        let l = ui.label(tr("Note"));
                        ui.text_edit_singleline(&mut d.note).labelled_by(l.id);
                        ui.end_row();
                        let l = ui.label(tr("Layer"));
                        let current = d
                            .layer
                            .as_deref()
                            .and_then(|id| layers.iter().find(|(l, _)| l == id))
                            .map(|(_, n)| n.clone())
                            .unwrap_or_else(|| "None".to_string());
                        egui::ComboBox::from_id_salt("gis_board_add_layer")
                            .selected_text(current)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut d.layer, None, tr("None"));
                                for (id, name) in layers {
                                    ui.selectable_value(&mut d.layer, Some(id.clone()), name);
                                }
                            })
                            .response
                            .labelled_by(l.id);
                        ui.end_row();
                    });
                ui.horizontal(|ui| {
                    submit = ui.button(tr("Add")).clicked();
                    cancel = ui.button(tr("Cancel")).clicked();
                });
            });
        }
        if cancel {
            self.add = None;
            return None;
        }
        if !submit {
            return None;
        }
        let d = self.add.clone().unwrap_or_default();
        let before = self.tasks.len();
        let m = self.add_task(&d.column, &d.title, &d.note, d.layer.as_deref());
        if self.tasks.len() > before {
            self.add = None;
        }
        Some(m)
    }

    fn detail(&mut self, ui: &mut egui::Ui, layers: &[(String, String)]) -> Vec<BoardOut> {
        let mut out = Vec::new();
        let Some(id) = self.selected else {
            return out;
        };
        let Some(task) = self.tasks.iter().find(|t| t.id == id).cloned() else {
            return out;
        };
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(format!("#{} {}", task.id, task.title)).strong());
            ui.label(format!("in {}", title_of(&task.column)));
            if let Some(l) = &task.layer_id {
                let name = layers
                    .iter()
                    .find(|(id, _)| id == l)
                    .map(|(_, n)| n.clone())
                    .unwrap_or_else(|| l.clone());
                if ui
                    .button(format!("Show layer '{name}'"))
                    .on_hover_text(tr("Select the layer and fit the map to it"))
                    .clicked()
                {
                    out.push(BoardOut::FocusLayer(l.clone()));
                }
            }
        });
        ui.horizontal(|ui| {
            let l = ui.label(tr("Note:"));
            ui.text_edit_singleline(&mut self.note_draft)
                .labelled_by(l.id);
            if ui.button(tr("Save note")).clicked() {
                let note = self.note_draft.clone();
                out.push(BoardOut::Status(self.set_note(id, &note)));
            }
            if ui.button(tr("Remove card")).clicked() {
                out.push(BoardOut::Status(self.remove(id)));
            }
        });
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use craft_biz_ui::kanban;
    use egui_kittest::kittest::Queryable;
    use egui_kittest::Harness;

    fn temp_db(tag: &str) -> String {
        let p = std::env::temp_dir().join(format!("gis-board-ui-{tag}-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        p.to_string_lossy().to_string()
    }

    fn board(tag: &str) -> (ProjectBoardUi, String) {
        let db = temp_db(tag);
        let mut b = ProjectBoardUi::new(Some(db.clone()));
        b.open = true;
        b.reload();
        (b, db)
    }

    #[test]
    fn the_window_draws_real_cards_and_opens_the_add_form() {
        let (mut b, db) = board("draw");
        b.add_task("todo", "Digitise tram lines", "", None);
        b.add_task("ideas", "Hillshade for the Wienerwald", "", None);
        let ids: Vec<String> = b.tasks().iter().map(|t| t.id.to_string()).collect();
        assert_eq!(ids.len(), 2);
        let mut fonts = false;
        let mut h = Harness::builder()
            .with_size([1300.0, 800.0])
            .build_ui_state(
                move |ui, st: &mut ProjectBoardUi| {
                    if !fonts {
                        craft_biz_ui::theme::install_fonts(ui.ctx());
                        fonts = true;
                        return;
                    }
                    st.show(ui.ctx(), &[]);
                },
                b,
            );
        h.run();
        for id in &ids {
            assert!(
                kanban::card_rect(&h.ctx, BOARD_ID, id).is_some(),
                "card {id} not drawn"
            );
        }
        h.get_by_label("New card...").click();
        h.run();
        assert!(h.query_by_label("Add").is_some(), "add form did not open");
        drop(h);
        let _ = std::fs::remove_file(&db);
    }

    #[test]
    fn moves_go_to_the_database_and_undo_reverses_them() {
        let (mut b, db) = board("move");
        b.add_task("todo", "Check CRS", "", None);
        let id = b.tasks().first().map(|t| t.id).unwrap_or_default();
        let m = b.handle(Event::Moved {
            card: id.to_string(),
            from: "todo".to_string(),
            to: "done".to_string(),
            from_lane: String::new(),
            to_lane: String::new(),
            index: 0,
        });
        assert_eq!(m.as_deref(), Some("Moved to Done."));
        let on_disk = store::open_at(Some(&db))
            .and_then(|c| store::list_tasks(&c, Some("done")))
            .map(|v| v.len())
            .unwrap_or(0);
        assert_eq!(on_disk, 1, "the move reached the project database");
        b.undo_last();
        assert_eq!(b.tasks().first().map(|t| t.column.as_str()), Some("todo"));
        b.remove(id);
        assert!(b.tasks().is_empty());
        b.undo_last();
        assert_eq!(
            b.tasks().first().map(|t| t.title.as_str()),
            Some("Check CRS")
        );
        let _ = std::fs::remove_file(&db);
    }

    #[test]
    fn an_unreadable_database_refuses_changes() {
        let dir = std::env::temp_dir().join(format!("gis-board-dir-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        // A directory is not a database file: open fails, the board must say so.
        let mut b = ProjectBoardUi::new(Some(dir.to_string_lossy().to_string()));
        b.toggle();
        assert!(b.error.is_some());
        let m = b.add_task("todo", "x", "", None);
        assert!(m.contains("could not be read"), "{m}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn templates_and_draft_open_populate_board() {
        let db = temp_db("tpl");
        let mut b = ProjectBoardUi::new(Some(db.clone()));
        b.toggle();
        let msg = b.seed_template("Weekend Trip");
        assert!(msg.contains("Seeded 3 cards"), "{msg}");
        assert_eq!(b.tasks().len(), 3);

        b.open_with_draft(
            "Cafe Central".to_string(),
            "48.21040, 16.36540 (node)".to_string(),
            Some("cafes".to_string()),
        );
        assert!(b.open);
        assert!(b.add.as_ref().is_some_and(|d| d.title == "Cafe Central"));
        let _ = std::fs::remove_file(&db);
    }
}
