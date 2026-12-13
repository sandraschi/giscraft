use crate::tr;
use eframe::egui::{self, Color32, CornerRadius, Frame, Margin, RichText, ScrollArea, Stroke, Ui};
use giscraft_core::llm::{
    append_chat_transcript, build_preprompt, call_llm_turn, execute_tool_call, is_read_only_tool,
    load_llm_config, ChatMessage, LlmConfig, LlmTurnOutput, PendingToolCall,
};
use std::sync::mpsc::{self, Receiver};

pub enum ChatWorkerMsg {
    TurnDone(Result<LlmTurnOutput, String>),
}

pub struct ChatDockState {
    pub open: bool,
    pub maximized: bool,
    pub cfg: LlmConfig,
    pub input: String,
    pub messages: Vec<ChatMessage>,
    pub pending_confirm: Option<PendingToolCall>,
    pub last_error: Option<String>,
    pub show_prompt_modal: bool,
    pub open_settings_requested: bool,
    pub last_preprompt: String,
    pub last_tokens: usize,
    pub busy: bool,
    pub rx: Option<Receiver<ChatWorkerMsg>>,
    pub tool_rounds: u8,
    /// The project the app has open; tool calls read and write it.
    pub db_path: Option<String>,
    /// Locale last applied to the initial welcome message.
    pub welcome_locale: giscraft_core::i18n::AppLocale,
}

fn welcome_text(locale: giscraft_core::i18n::AppLocale) -> String {
    use giscraft_core::i18n::tr_in;
    [
        tr_in(locale, "Hello! I am the GISCraft Advisor (maps, places, layers, routing, Overpass). Try asking:"),
        format!("- '{}'", tr_in(locale, "What layers and features are in this project?")),
        format!("- '{}'", tr_in(locale, "Find pharmacies or cafes in the current map area.")),
        format!("- '{}'", tr_in(locale, "Look up coordinates for Vienna or Tokyo.")),
    ]
    .join("\n")
}

impl Default for ChatDockState {
    fn default() -> Self {
        let locale = giscraft_core::i18n::AppLocale::default();
        Self {
            open: false,
            maximized: false,
            cfg: load_llm_config(),
            input: String::new(),
            messages: vec![ChatMessage {
                role: "assistant".into(),
                content: welcome_text(locale),
                tool_name: None,
                tool_args: None,
                tool_result: None,
                is_error: false,
            }],
            pending_confirm: None,
            last_error: None,
            show_prompt_modal: false,
            open_settings_requested: false,
            last_preprompt: String::new(),
            last_tokens: 0,
            busy: false,
            rx: None,
            tool_rounds: 0,
            db_path: None,
            welcome_locale: locale,
        }
    }
}

impl ChatDockState {
    /// Update the untouched initial greeting when the user switches UI language.
    pub fn sync_locale(&mut self, locale: giscraft_core::i18n::AppLocale) {
        if self.welcome_locale == locale {
            return;
        }
        self.welcome_locale = locale;
        if self.messages.len() == 1 {
            if let Some(first) = self.messages.first_mut() {
                if first.role == "assistant" {
                    first.content = welcome_text(locale);
                }
            }
        }
    }
    pub fn poll(&mut self, active_status: &str) {
        let Some(rx) = self.rx.as_ref() else {
            return;
        };
        if let Ok(ChatWorkerMsg::TurnDone(res)) = rx.try_recv() {
            self.busy = false;
            self.rx = None;
            match res {
                Ok(LlmTurnOutput::AssistantText(txt)) => {
                    self.last_error = None;
                    self.tool_rounds = 0;
                    let msg = ChatMessage {
                        role: "assistant".into(),
                        content: txt,
                        tool_name: None,
                        tool_args: None,
                        tool_result: None,
                        is_error: false,
                    };
                    if self.cfg.save_transcripts {
                        append_chat_transcript(&msg);
                    }
                    self.messages.push(msg);
                }
                Ok(LlmTurnOutput::ToolCalls(tcs)) => {
                    if let Some(tc) = tcs.into_iter().next() {
                        if self.tool_rounds >= 6 {
                            self.last_error = Some(crate::tr("Maximum tool rounds (6) reached."));
                            self.tool_rounds = 0;
                            return;
                        }
                        if is_read_only_tool(&tc.name) {
                            self.run_tool_and_continue(active_status, &tc);
                        } else {
                            self.pending_confirm = Some(tc);
                        }
                    }
                }
                Err(e) => {
                    self.last_error = Some(e);
                }
            }
        }
    }

    fn run_tool_and_continue(&mut self, active_status: &str, tc: &PendingToolCall) {
        self.tool_rounds += 1;
        let (out, is_err) =
            match execute_tool_call(&tc.name, &tc.arguments, self.db_path.as_deref()) {
                Ok(s) => (s, false),
                Err(e) => (format!("{{\"error\": \"{e}\"}}"), true),
            };
        let msg = ChatMessage {
            role: "tool".into(),
            content: format!("[Tool {} result]: {}", tc.name, out),
            tool_name: Some(tc.name.clone()),
            tool_args: Some(tc.arguments.clone()),
            tool_result: Some(out),
            is_error: is_err,
        };
        if self.cfg.save_transcripts {
            append_chat_transcript(&msg);
        }
        self.messages.push(msg);
        self.spawn_turn(active_status);
    }

    pub fn send_user_message(&mut self, active_status: &str) {
        let text = self.input.trim().to_string();
        if text.is_empty() || self.busy {
            return;
        }
        self.input.clear();
        self.last_error = None;
        self.tool_rounds = 0;
        let msg = ChatMessage {
            role: "user".into(),
            content: text,
            tool_name: None,
            tool_args: None,
            tool_result: None,
            is_error: false,
        };
        if self.cfg.save_transcripts {
            append_chat_transcript(&msg);
        }
        self.messages.push(msg);
        self.spawn_turn(active_status);
    }

    fn spawn_turn(&mut self, active_status: &str) {
        let prep = build_preprompt(active_status, &self.cfg.user_extra_prompt);
        self.last_preprompt = prep.full_text.clone();
        self.last_tokens = prep.estimated_tokens;
        let cfg = self.cfg.clone();
        let history = self.messages.clone();

        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.busy = true;
        std::thread::spawn(move || {
            let res = call_llm_turn(&cfg, &prep.full_text, &history);
            let _ = tx.send(ChatWorkerMsg::TurnDone(res));
        });
    }

    pub fn ui(&mut self, ui: &mut Ui, active_status: &str) {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
        ui.horizontal(|ui| {
            ui.heading(tr("GISCraft Advisor"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("X").clicked() {
                    self.open = false;
                }
                if ui
                    .small_button(if self.maximized {
                        crate::tr("Normal")
                    } else {
                        crate::tr("Max")
                    })
                    .clicked()
                {
                    self.maximized = !self.maximized;
                }
                if ui.small_button(tr("Clear")).clicked() {
                    self.messages.truncate(1);
                    self.last_error = None;
                    self.pending_confirm = None;
                }
            });
        });

        ui.horizontal_wrapped(|ui| {
            let model_txt = if self.cfg.model.trim().is_empty() {
                crate::tr("Auto / Settings...")
            } else {
                self.cfg.model.clone()
            };
            let pill = format!("{} | {}", self.cfg.provider.label(), model_txt);
            if ui.small_button(pill).clicked() {
                self.open_settings_requested = true;
            }
            ui.checkbox(&mut self.cfg.tools_enabled, tr("Tools"));
            if ui.small_button(tr("View prompt")).clicked() {
                let prep = build_preprompt(active_status, &self.cfg.user_extra_prompt);
                self.last_preprompt = prep.full_text;
                self.last_tokens = prep.estimated_tokens;
                self.show_prompt_modal = true;
            }
            ui.label(
                RichText::new(format!("~{} tok / 16k", self.last_tokens))
                    .small()
                    .weak(),
            );
        });

        if !self.cfg.provider.is_local(&self.cfg.base_url) {
            ui.colored_label(
                Color32::from_rgb(210, 140, 40),
                crate::trf(
                    "Note: the chat sends GIS data to {label}.",
                    &[("label", self.cfg.provider.label().to_string().as_str())],
                ),
            );
        }

        ui.separator();

        let dark = ui.visuals().dark_mode;
        let (card_bg, card_alt, border, user_col, tool_col, assistant_col) = if dark {
            (
                Color32::from_rgb(30, 34, 44),
                Color32::from_rgb(24, 28, 36),
                Color32::from_rgb(65, 75, 95),
                Color32::from_rgb(130, 190, 255),
                Color32::from_rgb(110, 210, 150),
                Color32::from_rgb(235, 240, 248),
            )
        } else {
            (
                Color32::from_rgb(246, 248, 252),
                Color32::from_rgb(238, 244, 238),
                Color32::from_rgb(205, 212, 224),
                Color32::from_rgb(24, 90, 180),
                Color32::from_rgb(25, 125, 65),
                Color32::from_rgb(20, 24, 32),
            )
        };

        ScrollArea::vertical()
            .id_salt("gis_chat_scroll")
            .max_height((ui.available_height() - 115.0).max(120.0))
            .stick_to_bottom(true)
            .show(ui, |ui| {
                for m in &self.messages {
                    let (prefix, color, fill) = match m.role.as_str() {
                        "user" => ("Du", user_col, card_alt),
                        "tool" => ("Tool", tool_col, card_alt),
                        _ => ("GisCraft", assistant_col, card_bg),
                    };
                    Frame::new()
                        .fill(fill)
                        .stroke(Stroke::new(1.0, border))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(8))
                        .show(ui, |ui| {
                            ui.label(RichText::new(prefix).size(11.5).strong().color(color));
                            ui.label(&m.content);
                        });
                    ui.add_space(5.0);
                }

                if let Some(tc) = self.pending_confirm.clone() {
                    Frame::group(ui.style()).show(ui, |ui| {
                        ui.label(
                            RichText::new(format!("Schreib-Aktion bestätigen: {}", tc.name))
                                .strong()
                                .color(Color32::from_rgb(220, 150, 40)),
                        );
                        ui.label(tc.arguments.to_string());
                        ui.horizontal(|ui| {
                            if ui.button(tr("Allow once")).clicked() {
                                self.pending_confirm = None;
                                self.run_tool_and_continue(active_status, &tc);
                            }
                            if ui.button(tr("Deny")).clicked() {
                                self.pending_confirm = None;
                                self.messages.push(ChatMessage {
                                    role: "tool".into(),
                                    content: "Declined by the user.".into(),
                                    tool_name: Some(tc.name),
                                    tool_args: None,
                                    tool_result: None,
                                    is_error: false,
                                });
                            }
                        });
                    });
                }

                if let Some(err) = self.last_error.clone() {
                    Frame::group(ui.style()).show(ui, |ui| {
                        ui.colored_label(
                            Color32::from_rgb(210, 60, 60),
                            crate::trf("Error: {err}", &[("err", err.to_string().as_str())]),
                        );
                        ui.horizontal(|ui| {
                            if ui.small_button(tr("Retry")).clicked() {
                                self.last_error = None;
                                self.spawn_turn(active_status);
                            }
                            if ui.small_button(tr("LLM & Settings")).clicked() {
                                self.open_settings_requested = true;
                            }
                        });
                    });
                }
            });

        ui.separator();
        if self.busy {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(tr("Thinking..."));
            });
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let send_clicked = ui
                .add_enabled(!self.busy, egui::Button::new(tr("Send")))
                .clicked();
            let resp = ui.add(
                egui::TextEdit::singleline(&mut self.input)
                    .hint_text(tr("Ask about layers, CRS, WKT, buffers, grids..."))
                    .desired_width(ui.available_width()),
            );
            let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (send_clicked || enter) && !self.busy {
                self.send_user_message(active_status);
            }
        });

        if self.show_prompt_modal {
            egui::Window::new(tr("Chat preprompt (skills + live status)"))
                .open(&mut self.show_prompt_modal)
                .default_width(600.0)
                .show(ui.ctx(), |ui| {
                    ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                        ui.monospace(&self.last_preprompt);
                    });
                });
        }
    }
}
