use crate::chat_dock::ChatDockState;
use crate::tr;
use eframe::egui::{self, Color32, Frame, RichText, ScrollArea, Ui};
use giscraft_core::llm::{
    discover_llms, resolve_api_key, save_llm_config, test_llm_connection, DiscoveryReport,
    LlmProvider,
};
use std::sync::mpsc::{self, Receiver};

pub enum SettingsWorkerMsg {
    ScanDone(DiscoveryReport),
    TestDone(Result<String, String>),
}

#[derive(Default)]
pub struct SettingsState {
    pub report: Option<DiscoveryReport>,
    pub scanning: bool,
    pub testing: bool,
    pub test_result: Option<Result<String, String>>,
    pub save_msg: String,
    pub rx: Option<Receiver<SettingsWorkerMsg>>,
    pub auto_scanned: bool,
}

impl SettingsState {
    pub fn start_scan(&mut self, ollama_url: &str, lm_url: &str) {
        if self.scanning || self.testing {
            return;
        }
        let o_url = ollama_url.to_string();
        let l_url = lm_url.to_string();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.scanning = true;
        std::thread::spawn(move || {
            let rep = discover_llms(&o_url, &l_url);
            let _ = tx.send(SettingsWorkerMsg::ScanDone(rep));
        });
    }

    pub fn start_test(&mut self, chat: &ChatDockState) {
        if self.scanning || self.testing {
            return;
        }
        let cfg = chat.cfg.clone();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.testing = true;
        self.test_result = None;
        std::thread::spawn(move || {
            let res = test_llm_connection(&cfg);
            let _ = tx.send(SettingsWorkerMsg::TestDone(res));
        });
    }

    pub fn poll(&mut self, chat: &mut ChatDockState) {
        if !self.auto_scanned {
            self.auto_scanned = true;
            let o_url = if chat.cfg.provider == LlmProvider::Ollama {
                chat.cfg.base_url.as_str()
            } else {
                "http://127.0.0.1:11434"
            };
            let l_url = if chat.cfg.provider == LlmProvider::LmStudio {
                chat.cfg.base_url.as_str()
            } else {
                "http://127.0.0.1:1234"
            };
            self.start_scan(o_url, l_url);
        }

        let Some(rx) = self.rx.as_ref() else {
            return;
        };
        if let Ok(msg) = rx.try_recv() {
            self.rx = None;
            match msg {
                SettingsWorkerMsg::ScanDone(rep) => {
                    self.scanning = false;
                    if chat.cfg.model.trim().is_empty() {
                        if let Some(prov) = rep.recommended_provider {
                            chat.cfg.provider = prov;
                            chat.cfg.base_url = prov.default_base_url().to_string();
                        }
                        if let Some(m) = &rep.recommended_model {
                            chat.cfg.model = m.clone();
                            let _ = save_llm_config(&chat.cfg);
                        }
                    }
                    self.report = Some(rep);
                }
                SettingsWorkerMsg::TestDone(res) => {
                    self.testing = false;
                    self.test_result = Some(res);
                }
            }
        }
    }
}

pub fn ui_llm_settings(ui: &mut Ui, st: &mut SettingsState, chat: &mut ChatDockState) {
    ui.heading(crate::tr("LLM & chat settings (discovery, BYOK, agentic)"));
    ui.label(
        RichText::new(
            tr("No blind 'llama3': scans the local models you really have (Ollama, LM Studio), uses environment keys or BYOK, and shows how agentic IDEs connect over MCP."),
        )
        .weak(),
    );
    ui.add_space(6.0);

    ScrollArea::vertical().show(ui, |ui| {
        ui.columns(2, |cols| {
            Frame::group(cols[0].style()).show(&mut cols[0], |ui| {
                ui.horizontal(|ui| {
                    ui.heading(tr("1. Local LLMs and environment keys"));
                    if ui
                        .add_enabled(
                            !st.scanning && !st.testing,
                            egui::Button::new(if st.scanning {
                                crate::tr("Scanning...")
                            } else {
                                crate::tr("Scan now")
                            }),
                        )
                        .clicked()
                    {
                        st.start_scan("http://127.0.0.1:11434", "http://127.0.0.1:1234");
                    }
                });
                ui.separator();

                if let Some(rep) = &st.report {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(tr("Ollama:")).strong());
                        if rep.ollama_online {
                            ui.colored_label(
                                Color32::from_rgb(70, 180, 110),
                                crate::trf("ONLINE ({n} models)", &[("n", rep.ollama_models.len().to_string().as_str())]),
                            );
                        } else {
                            ui.colored_label(Color32::from_rgb(220, 150, 50), tr("OFFLINE"));
                        }
                    });
                    if let Some(err) = &rep.ollama_error {
                        ui.label(RichText::new(err).small().weak());
                    } else {
                        ui.label(RichText::new(tr("Click a model to select it:")).small().weak());
                        ScrollArea::vertical()
                            .id_salt("gis_ollama_model_list")
                            .max_height(190.0)
                            .show(ui, |ui| {
                                for m in &rep.ollama_models {
                                    let selected = chat.cfg.provider == LlmProvider::Ollama
                                        && chat.cfg.model == m.name;
                                    let mut badges = Vec::new();
                                    if m.is_loaded {
                                        badges.push("VRAM".to_string());
                                    }
                                    if !m.parameter_size.is_empty() {
                                        badges.push(m.parameter_size.clone());
                                    }
                                    if m.supports_tools {
                                        badges.push("tools".to_string());
                                    }
                                    if m.is_embedding {
                                        badges.push("embed".to_string());
                                    }
                                    if m.size_gb > 0.0 {
                                        badges.push(format!("{:.1} GB", m.size_gb));
                                    }
                                    let label = if badges.is_empty() {
                                        m.name.clone()
                                    } else {
                                        format!("{} [{}]", m.name, badges.join(" | "))
                                    };
                                    if ui
                                        .add_enabled(
                                            !m.is_embedding,
                                            egui::Button::selectable(selected, label),
                                        )
                                        .clicked()
                                    {
                                        chat.cfg.provider = LlmProvider::Ollama;
                                        chat.cfg.base_url = rep.ollama_url.clone();
                                        chat.cfg.model = m.name.clone();
                                        st.save_msg.clear();
                                    }
                                }
                            });
                    }

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(tr("LM Studio:")).strong());
                        if rep.lm_studio_online {
                            ui.colored_label(
                                Color32::from_rgb(70, 180, 110),
                                crate::trf("ONLINE ({n} models)", &[("n", rep.lm_studio_models.len().to_string().as_str())]),
                            );
                        } else {
                            ui.label(RichText::new(tr("OFFLINE")).weak());
                        }
                    });
                    if rep.lm_studio_online {
                        for m in &rep.lm_studio_models {
                            let selected = chat.cfg.provider == LlmProvider::LmStudio
                                && chat.cfg.model == m.name;
                            if ui.selectable_label(selected, &m.name).clicked() {
                                chat.cfg.provider = LlmProvider::LmStudio;
                                chat.cfg.base_url = rep.lm_studio_url.clone();
                                chat.cfg.model = m.name.clone();
                            }
                        }
                    }

                    ui.add_space(6.0);
                    ui.label(RichText::new(tr("Environment API-Keys:")).strong());
                    ui.horizontal_wrapped(|ui| {
                        for (k, ok) in &rep.env_keys {
                            if *ok {
                                ui.colored_label(
                                    Color32::from_rgb(70, 180, 110),
                                    format!("[{k}: SET]"),
                                );
                            } else {
                                ui.label(RichText::new(format!("[{k}: -]")).small().weak());
                            }
                        }
                    });
                } else {
                    ui.spinner();
                    ui.label(tr("Looking for local models and environment keys..."));
                }
            });

            Frame::group(cols[1].style()).show(&mut cols[1], |ui| {
                ui.heading(tr("2. Active provider and BYOK"));
                ui.separator();

                ui.horizontal_wrapped(|ui| {
                    for p in LlmProvider::ALL {
                        if ui
                            .selectable_label(chat.cfg.provider == p, p.label())
                            .clicked()
                        {
                            chat.cfg.provider = p;
                            chat.cfg.base_url = p.default_base_url().to_string();
                            let hint = p.default_model_hint();
                            if !hint.is_empty() {
                                chat.cfg.model = hint.to_string();
                            }
                            st.test_result = None;
                        }
                    }
                });

                if chat.cfg.provider == LlmProvider::OpenAiCompat {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(tr("Presets:")).small());
                        if ui.small_button(tr("OpenAI")).clicked() {
                            chat.cfg.base_url = "https://api.openai.com".into();
                            chat.cfg.model = "gpt-4o-mini".into();
                        }
                        if ui.small_button(tr("OpenRouter")).clicked() {
                            chat.cfg.base_url = "https://openrouter.ai/api".into();
                            chat.cfg.model = "google/gemini-2.5-flash".into();
                        }
                        if ui.small_button(tr("Groq")).clicked() {
                            chat.cfg.base_url = "https://api.groq.com/openai".into();
                            chat.cfg.model = "llama-3.3-70b-versatile".into();
                        }
                    });
                } else if chat.cfg.provider == LlmProvider::Gemini {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(tr("Gemini models:")).small());
                        for m in ["gemini-2.5-flash", "gemini-2.5-pro", "gemini-2.0-flash"] {
                            if ui.small_button(m).clicked() {
                                chat.cfg.model = m.into();
                            }
                        }
                    });
                }

                ui.add_space(4.0);
                egui::Grid::new("gis_llm_settings_grid")
                    .num_columns(2)
                    .spacing([10.0, 6.0])
                    .show(ui, |ui| {
                        ui.label(tr("Base URL:"));
                        ui.add(
                            egui::TextEdit::singleline(&mut chat.cfg.base_url)
                                .desired_width(260.0),
                        );
                        ui.end_row();

                        ui.label(tr("Model:"));
                        ui.add(
                            egui::TextEdit::singleline(&mut chat.cfg.model).desired_width(260.0),
                        );
                        ui.end_row();

                        ui.label(tr("API Key (BYOK):"));
                        ui.add(
                            egui::TextEdit::singleline(&mut chat.cfg.api_key)
                                .password(true)
                                .hint_text(tr("empty = use the environment key (if set)"))
                                .desired_width(260.0),
                        );
                        ui.end_row();
                    });

                let key_status = if chat.cfg.provider.is_local(&chat.cfg.base_url) {
                    crate::tr("Local: no API key needed.")
                } else if !chat.cfg.api_key.trim().is_empty() {
                    crate::tr("BYOK key entered.")
                } else if resolve_api_key(&chat.cfg).is_some() {
                    crate::tr("Key found in the environment (leaving this empty is fine).")
                } else {
                    crate::tr("No API key found: enter one here or set the environment variable.")
                };
                ui.label(RichText::new(key_status).small().weak());

                ui.add_space(6.0);
                ui.checkbox(&mut chat.cfg.tools_enabled, tr("Enable tool calling in the chat"));
                ui.checkbox(
                    &mut chat.cfg.save_transcripts,
                    tr("Save chat transcripts locally (.jsonl)"),
                );
                ui.label(tr("Extra system hint:"));
                ui.text_edit_multiline(&mut chat.cfg.user_extra_prompt);

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            !st.testing && !st.scanning,
                            egui::Button::new(if st.testing {
                                crate::tr("Testing...")
                            } else {
                                crate::tr("Test connection")
                            }),
                        )
                        .clicked()
                    {
                        st.start_test(chat);
                    }
                    if ui.button(tr("Save settings")).clicked() {
                        match save_llm_config(&chat.cfg) {
                            Ok(()) => st.save_msg = crate::tr("Saved."),
                            Err(e) => st.save_msg = crate::trf("Error: {e}", &[("e", e.to_string().as_str())]),
                        }
                    }
                    if !st.save_msg.is_empty() {
                        ui.colored_label(Color32::from_rgb(70, 180, 110), &st.save_msg);
                    }
                });

                if let Some(res) = &st.test_result {
                    ui.add_space(4.0);
                    match res {
                        Ok(msg) => {
                            ui.colored_label(Color32::from_rgb(70, 180, 110), msg);
                        }
                        Err(err) => {
                            ui.colored_label(
                                Color32::from_rgb(220, 70, 70),
                                crate::trf("Test failed: {err}", &[("err", err.to_string().as_str())]),
                            );
                        }
                    }
                }

                ui.add_space(10.0);
                ui.separator();
                ui.heading(tr("3. Working with agentic IDEs (MCP)"));
                ui.label(
                    RichText::new(
                        tr("GISCraft ships a full stdio MCP server (tools and bundled skills). Antigravity, Claude and Cursor need no separate API key:"),
                    )
                    .small()
                    .weak(),
                );
                let exe_hint = agent_server()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "giscraft-mcp".into());
                ui.label(tr("The server starts only with a folder to read and a folder to write. It opens nothing outside them, except GISCraft's own project. Replace the example folder with your folder:"));
                let setup = serde_json::json!({"mcpServers": {"giscraft": {
                    "command": exe_hint,
                    "args": ["mcp", "--automation-read-root", "C:\\maps", "--automation-write-root", "C:\\maps"],
                }}});
                let setup = serde_json::to_string_pretty(&setup).unwrap_or_default();
                ui.monospace(&setup);
                if ui.button(tr("Copy client setup")).clicked() {
                    ui.ctx().copy_text(setup);
                }
            });
        });
    });
}

/// The command line and MCP program that is installed next to the app.
pub(crate) fn agent_server() -> Option<std::path::PathBuf> {
    let name = format!("giscraft-mcp{}", std::env::consts::EXE_SUFFIX);
    let file = std::env::current_exe().ok()?.parent()?.join(name);
    file.is_file().then_some(file)
}
