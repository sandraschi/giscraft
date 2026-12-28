use crate::geocode::offline_search;
use crate::skills::{skill_read, skills_list};
use giscraft_store as store;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum LlmProvider {
    #[default]
    Ollama,
    LmStudio,
    Gemini,
    OpenAiCompat,
    Anthropic,
}

impl LlmProvider {
    pub const ALL: [Self; 5] = [
        Self::Ollama,
        Self::LmStudio,
        Self::Gemini,
        Self::OpenAiCompat,
        Self::Anthropic,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Ollama => "Ollama (Local)",
            Self::LmStudio => "LM Studio (Local)",
            Self::Gemini => "Google Gemini (Cloud)",
            Self::OpenAiCompat => "OpenAI-Compatible",
            Self::Anthropic => "Anthropic",
        }
    }

    pub fn default_base_url(self) -> &'static str {
        match self {
            Self::Ollama => "http://127.0.0.1:11434",
            Self::LmStudio => "http://127.0.0.1:1234",
            Self::Gemini => "https://generativelanguage.googleapis.com",
            Self::OpenAiCompat => "https://api.openai.com",
            Self::Anthropic => "https://api.anthropic.com",
        }
    }

    pub fn default_model_hint(self) -> &'static str {
        match self {
            Self::Ollama => "",
            Self::LmStudio => "",
            Self::Gemini => "gemini-2.5-flash",
            Self::OpenAiCompat => "gpt-4o-mini",
            Self::Anthropic => "claude-sonnet-4-20250514",
        }
    }

    pub fn is_local(self, base_url: &str) -> bool {
        match self {
            Self::Ollama | Self::LmStudio => true,
            Self::OpenAiCompat => base_url.contains("localhost") || base_url.contains("127.0.0.1"),
            Self::Gemini | Self::Anthropic => false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LlmConfig {
    pub provider: LlmProvider,
    pub base_url: String,
    pub model: String,
    pub api_key: String,
    pub user_extra_prompt: String,
    pub tools_enabled: bool,
    pub save_transcripts: bool,
}

impl Default for LlmConfig {
    fn default() -> Self {
        Self {
            provider: LlmProvider::Ollama,
            base_url: "http://127.0.0.1:11434".into(),
            model: String::new(),
            api_key: String::new(),
            user_extra_prompt: String::new(),
            tools_enabled: true,
            save_transcripts: true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct DiscoveredModel {
    pub name: String,
    pub parameter_size: String,
    pub quantization: String,
    pub supports_tools: bool,
    pub is_embedding: bool,
    pub is_loaded: bool,
    pub size_gb: f64,
}

#[derive(Debug, Clone, Default)]
pub struct DiscoveryReport {
    pub ollama_online: bool,
    pub ollama_url: String,
    pub ollama_error: Option<String>,
    pub ollama_models: Vec<DiscoveredModel>,
    pub lm_studio_online: bool,
    pub lm_studio_url: String,
    pub lm_studio_error: Option<String>,
    pub lm_studio_models: Vec<DiscoveredModel>,
    pub env_keys: Vec<(String, bool)>,
    pub recommended_provider: Option<LlmProvider>,
    pub recommended_model: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
    pub tool_name: Option<String>,
    pub tool_args: Option<Value>,
    pub tool_result: Option<String>,
    pub is_error: bool,
}

#[derive(Debug, Clone)]
pub struct PendingToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
    pub read_only: bool,
}

pub struct PrepromptParts {
    pub full_text: String,
    pub estimated_tokens: usize,
}

pub enum LlmTurnOutput {
    AssistantText(String),
    ToolCalls(Vec<PendingToolCall>),
}

pub use crate::setup::data_dir;

pub fn is_read_only_tool(name: &str) -> bool {
    matches!(
        name,
        "status"
            | "project.status"
            | "layer.list"
            | "features.list"
            | "geocode.search"
            | "giscraft_skill_read"
    )
}

pub fn load_llm_config() -> LlmConfig {
    let path = data_dir().join("chat_config.json");
    if let Ok(raw) = std::fs::read_to_string(path) {
        if let Ok(cfg) = serde_json::from_str::<LlmConfig>(&raw) {
            return cfg;
        }
    }
    LlmConfig::default()
}

pub fn save_llm_config(cfg: &LlmConfig) -> Result<(), String> {
    let dir = data_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("create dir failed: {e}"))?;
    let raw = serde_json::to_string_pretty(cfg).map_err(|e| format!("serialize failed: {e}"))?;
    std::fs::write(dir.join("chat_config.json"), raw).map_err(|e| format!("write failed: {e}"))
}

fn utc_date_ymd() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let z = secs.div_euclid(86_400) + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = y + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

pub fn append_chat_transcript(msg: &ChatMessage) {
    let dir = data_dir().join("chat");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join(format!("{}.jsonl", utc_date_ymd()));
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        if let Ok(line) = serde_json::to_string(msg) {
            let _ = writeln!(file, "{line}");
        }
    }
}

pub fn chat_tool_catalog() -> Vec<Value> {
    let t = |name: &str, desc: &str, props: Value, req: &[&str]| {
        json!({
            "name": name,
            "description": desc,
            "inputSchema": { "type": "object", "properties": props, "required": req }
        })
    };
    vec![
        t(
            "project.status",
            "Project DB status: layer count, visible layers, feature count.",
            json!({}),
            &[],
        ),
        t("layer.list", "List layers in draw order.", json!({}), &[]),
        t(
            "features.list",
            "List ingested point features, optionally filtered by layer_id.",
            json!({ "layer_id": { "type": "string" } }),
            &[],
        ),
        t(
            "geocode.search",
            "Search places offline (15 cities).",
            json!({ "query": { "type": "string" }, "limit": { "type": "integer" } }),
            &["query"],
        ),
        t(
            "giscraft_skill_read",
            "Read a bundled GisCraft domain skill by name.",
            json!({ "name": { "type": "string" } }),
            &["name"],
        ),
    ]
}

pub fn build_preprompt(active_status: &str, user_extra: &str) -> PrepromptParts {
    let header = "You are the GisCraft Spatial & Cartography Advisor. Answer in the user's language (German or English), concisely and accurately. Never invent coordinates or layer counts; use tools when inspecting the project DB or geocoding.\n\n";

    let mut skills_txt = String::from("## Bundled Domain Skills\n");
    for s in skills_list() {
        let content = skill_read(s.name)
            .ok()
            .and_then(|v| v["content"].as_str().map(str::to_string))
            .unwrap_or_default();
        skills_txt.push_str(&format!("### Skill: {}\n{}\n\n", s.name, content));
    }
    if skills_txt.len() > 28_000 {
        skills_txt.truncate(28_000);
        skills_txt.push_str("...[truncated]\n\n");
    }

    let mut tool_cat = String::from("## Available GisCraft Chat Tools\n");
    for t in chat_tool_catalog() {
        let name = t["name"].as_str().unwrap_or("");
        let desc = t["description"].as_str().unwrap_or("");
        let ro = if is_read_only_tool(name) {
            "read-only"
        } else {
            "mutating (needs confirm)"
        };
        tool_cat.push_str(&format!("- `{name}` [{ro}]: {desc}\n"));
    }

    let status_sec = format!("\n## Live Map & Project Status\n{active_status}\n");
    let extra = if user_extra.trim().is_empty() {
        String::new()
    } else {
        let mut e = format!("\n## User Instructions\n{user_extra}\n");
        if e.len() > 2_000 {
            e.truncate(2_000);
        }
        e
    };

    let full_text = format!("{header}{skills_txt}{tool_cat}{status_sec}{extra}");
    let estimated_tokens = (full_text.len() / 4).max(1);
    PrepromptParts {
        full_text,
        estimated_tokens,
    }
}

/// Call the configured LLM provider via `curl` passing body via stdin.
/// Never returns invented fallback text; errors are returned as `Err`.
pub fn resolve_api_key(cfg: &LlmConfig) -> Option<String> {
    let manual = cfg.api_key.trim();
    if !manual.is_empty() {
        return Some(manual.to_string());
    }
    let candidates: &[&str] = match cfg.provider {
        LlmProvider::Ollama | LlmProvider::LmStudio => &[],
        LlmProvider::Gemini => &["GEMINI_API_KEY", "GOOGLE_API_KEY"],
        LlmProvider::Anthropic => &["ANTHROPIC_API_KEY"],
        LlmProvider::OpenAiCompat => {
            let lower = cfg.base_url.to_lowercase();
            if lower.contains("openrouter.ai") {
                &["OPENROUTER_API_KEY", "OPENAI_API_KEY"]
            } else if lower.contains("groq.com") {
                &["GROQ_API_KEY", "OPENAI_API_KEY"]
            } else {
                &["OPENAI_API_KEY"]
            }
        }
    };
    for var in candidates {
        if let Ok(val) = std::env::var(var) {
            if !val.trim().is_empty() {
                return Some(val.trim().to_string());
            }
        }
    }
    None
}

/// curl without a console window: the desktop app has no console, so one would flash up.
fn curl_command() -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new("curl");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

fn curl_get_json(
    url: &str,
    connect_timeout_secs: u32,
    max_time_secs: u32,
) -> Result<Value, String> {
    let output = curl_command()
        .arg("-sS")
        .arg("--connect-timeout")
        .arg(connect_timeout_secs.to_string())
        .arg("--max-time")
        .arg(max_time_secs.to_string())
        .arg(url)
        .output()
        .map_err(|e| format!("curl launch failed: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            format!("HTTP/connect failed (exit {:?})", output.status.code())
        } else {
            stderr
        });
    }
    let raw = String::from_utf8_lossy(&output.stdout);
    serde_json::from_str(&raw).map_err(|e| format!("Invalid JSON: {e}"))
}

pub fn probe_ollama(base_url: &str) -> Result<Vec<DiscoveredModel>, String> {
    let base = base_url.trim_end_matches('/');
    let tags = curl_get_json(&format!("{base}/api/tags"), 2, 4)?;
    let loaded_names: Vec<String> = curl_get_json(&format!("{base}/api/ps"), 1, 2)
        .ok()
        .and_then(|ps| ps["models"].as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|m| m["name"].as_str().map(str::to_string))
        .collect();

    let models = tags["models"]
        .as_array()
        .ok_or_else(|| "Ollama /api/tags missing 'models' array".to_string())?;

    let mut out = Vec::new();
    for m in models {
        let name = m["name"].as_str().unwrap_or("").to_string();
        if name.is_empty() {
            continue;
        }
        let param = m["details"]["parameter_size"]
            .as_str()
            .unwrap_or("")
            .to_string();
        let quant = m["details"]["quantization_level"]
            .as_str()
            .unwrap_or("")
            .to_string();
        let caps: Vec<&str> = m["capabilities"]
            .as_array()
            .map(|arr| arr.iter().filter_map(|v| v.as_str()).collect())
            .unwrap_or_default();
        let supports_tools = caps.contains(&"tools");
        let is_embedding = name.to_lowercase().contains("embed")
            || (!caps.is_empty() && !caps.contains(&"completion"));
        let size_bytes = m["size"].as_u64().unwrap_or(0);
        let size_gb = (size_bytes as f64) / 1_073_741_824.0;
        let is_loaded = loaded_names.iter().any(|l| l == &name);

        out.push(DiscoveredModel {
            name,
            parameter_size: param,
            quantization: quant,
            supports_tools,
            is_embedding,
            is_loaded,
            size_gb,
        });
    }
    Ok(out)
}

pub fn probe_openai_models(base_url: &str) -> Result<Vec<DiscoveredModel>, String> {
    let base = base_url.trim_end_matches('/');
    let v = curl_get_json(&format!("{base}/v1/models"), 2, 4)?;
    let data = v["data"]
        .as_array()
        .ok_or_else(|| "/v1/models missing 'data' array".to_string())?;
    let mut out = Vec::new();
    for m in data {
        let name = m["id"].as_str().unwrap_or("").to_string();
        if name.is_empty() {
            continue;
        }
        let is_embedding = name.to_lowercase().contains("embed");
        out.push(DiscoveredModel {
            name,
            parameter_size: String::new(),
            quantization: String::new(),
            supports_tools: true,
            is_embedding,
            is_loaded: true,
            size_gb: 0.0,
        });
    }
    Ok(out)
}

pub fn pick_best_ollama_model(models: &[DiscoveredModel]) -> Option<String> {
    let chat_models: Vec<&DiscoveredModel> = models.iter().filter(|m| !m.is_embedding).collect();
    if let Some(m) = chat_models.iter().find(|m| m.is_loaded && m.supports_tools) {
        return Some(m.name.clone());
    }
    if let Some(m) = chat_models.iter().find(|m| m.is_loaded) {
        return Some(m.name.clone());
    }
    if let Some(m) = chat_models
        .iter()
        .find(|m| m.supports_tools && m.size_gb > 0.5 && m.size_gb <= 10.0)
    {
        return Some(m.name.clone());
    }
    if let Some(m) = chat_models.iter().find(|m| m.supports_tools) {
        return Some(m.name.clone());
    }
    chat_models.first().map(|m| m.name.clone())
}

pub fn discover_llms(ollama_url: &str, lm_studio_url: &str) -> DiscoveryReport {
    let ollama_base = if ollama_url.trim().is_empty() {
        std::env::var("OLLAMA_HOST").unwrap_or_else(|_| "http://127.0.0.1:11434".into())
    } else {
        ollama_url.trim().to_string()
    };
    let lm_base = if lm_studio_url.trim().is_empty() {
        std::env::var("LM_STUDIO_URL").unwrap_or_else(|_| "http://127.0.0.1:1234".into())
    } else {
        lm_studio_url.trim().to_string()
    };

    let mut report = DiscoveryReport {
        ollama_url: ollama_base.clone(),
        lm_studio_url: lm_base.clone(),
        ..DiscoveryReport::default()
    };

    match probe_ollama(&ollama_base) {
        Ok(models) => {
            report.ollama_online = true;
            report.ollama_models = models;
        }
        Err(e) => {
            report.ollama_error = Some(e);
        }
    }

    match probe_openai_models(&lm_base) {
        Ok(models) => {
            report.lm_studio_online = true;
            report.lm_studio_models = models;
        }
        Err(e) => {
            report.lm_studio_error = Some(e);
        }
    }

    let key_names = [
        "GEMINI_API_KEY",
        "GOOGLE_API_KEY",
        "OPENAI_API_KEY",
        "ANTHROPIC_API_KEY",
        "OPENROUTER_API_KEY",
        "GROQ_API_KEY",
    ];
    for k in key_names {
        let is_set = std::env::var(k)
            .map(|v| !v.trim().is_empty())
            .unwrap_or(false);
        report.env_keys.push((k.to_string(), is_set));
    }

    if let Some(m) = pick_best_ollama_model(&report.ollama_models) {
        report.recommended_provider = Some(LlmProvider::Ollama);
        report.recommended_model = Some(m);
    } else if let Some(m) = report.lm_studio_models.iter().find(|m| !m.is_embedding) {
        report.recommended_provider = Some(LlmProvider::LmStudio);
        report.recommended_model = Some(m.name.clone());
    } else if report
        .env_keys
        .iter()
        .any(|(k, ok)| *ok && (k == "GEMINI_API_KEY" || k == "GOOGLE_API_KEY"))
    {
        report.recommended_provider = Some(LlmProvider::Gemini);
        report.recommended_model = Some("gemini-2.5-flash".into());
    } else if report
        .env_keys
        .iter()
        .any(|(k, ok)| *ok && k == "OPENAI_API_KEY")
    {
        report.recommended_provider = Some(LlmProvider::OpenAiCompat);
        report.recommended_model = Some("gpt-4o-mini".into());
    } else if report
        .env_keys
        .iter()
        .any(|(k, ok)| *ok && k == "ANTHROPIC_API_KEY")
    {
        report.recommended_provider = Some(LlmProvider::Anthropic);
        report.recommended_model = Some("claude-sonnet-4-20250514".into());
    }

    report
}

pub fn test_llm_connection(cfg: &LlmConfig) -> Result<String, String> {
    let mut test_cfg = cfg.clone();
    test_cfg.tools_enabled = false;
    let started = Instant::now();
    let msg = ChatMessage {
        role: "user".into(),
        content: "Antworte nur mit: OK".into(),
        tool_name: None,
        tool_args: None,
        tool_result: None,
        is_error: false,
    };
    let out = call_llm_turn(&test_cfg, "You are a connectivity test.", &[msg])?;
    let ms = started.elapsed().as_millis();
    match out {
        LlmTurnOutput::AssistantText(txt) => Ok(format!("OK ({ms} ms): {txt}")),
        LlmTurnOutput::ToolCalls(_) => Ok(format!("OK ({ms} ms): tool call")),
    }
}

pub fn call_llm_turn(
    cfg: &LlmConfig,
    preprompt: &str,
    history: &[ChatMessage],
) -> Result<LlmTurnOutput, String> {
    let mut effective_model = cfg.model.trim().to_string();
    if effective_model.is_empty() {
        match cfg.provider {
            LlmProvider::Ollama => {
                if let Ok(models) = probe_ollama(&cfg.base_url) {
                    if let Some(best) = pick_best_ollama_model(&models) {
                        effective_model = best;
                    }
                }
            }
            LlmProvider::LmStudio => {
                if let Ok(models) = probe_openai_models(&cfg.base_url) {
                    if let Some(first) = models.into_iter().find(|m| !m.is_embedding) {
                        effective_model = first.name;
                    }
                }
            }
            LlmProvider::Gemini | LlmProvider::OpenAiCompat | LlmProvider::Anthropic => {
                effective_model = cfg.provider.default_model_hint().to_string();
            }
        }
    }

    if effective_model.is_empty() {
        return Err(
            "Kein Modell ausgewählt und kein lokales Chat-Modell gefunden. Bitte in 'LLM & Settings' ein Modell wählen.".into(),
        );
    }

    let api_key = resolve_api_key(cfg);

    let (url, body, auth_header) = match cfg.provider {
        LlmProvider::Ollama => {
            let base = cfg.base_url.trim_end_matches('/');
            let url = format!("{base}/api/chat");
            let mut msgs = vec![json!({ "role": "system", "content": preprompt })];
            for m in history {
                msgs.push(json!({ "role": m.role, "content": m.content }));
            }
            let mut payload = json!({
                "model": effective_model,
                "messages": msgs,
                "stream": false,
                "think": false,
                "options": { "num_ctx": 16384 }
            });
            if cfg.tools_enabled {
                let tool_defs: Vec<Value> = chat_tool_catalog()
                    .into_iter()
                    .map(|t| {
                        json!({
                            "type": "function",
                            "function": {
                                "name": t["name"],
                                "description": t["description"],
                                "parameters": t["inputSchema"]
                            }
                        })
                    })
                    .collect();
                payload["tools"] = Value::Array(tool_defs);
            }
            (url, payload.to_string(), None)
        }
        LlmProvider::LmStudio | LlmProvider::OpenAiCompat => {
            if cfg.provider == LlmProvider::OpenAiCompat
                && !cfg.provider.is_local(&cfg.base_url)
                && api_key.is_none()
            {
                return Err(
                    "API-Key fehlt für OpenAI-Compat Cloud-Provider (BYOK in Settings eintragen oder Env-Key setzen)."
                        .into(),
                );
            }
            let base = cfg.base_url.trim_end_matches('/');
            let url = format!("{base}/v1/chat/completions");
            let mut msgs = vec![json!({ "role": "system", "content": preprompt })];
            for m in history {
                let role = if m.role == "tool" { "user" } else { &m.role };
                msgs.push(json!({ "role": role, "content": m.content }));
            }
            let mut payload = json!({
                "model": effective_model,
                "messages": msgs,
                "stream": false
            });
            if cfg.tools_enabled {
                let tool_defs: Vec<Value> = chat_tool_catalog()
                    .into_iter()
                    .map(|t| {
                        json!({
                            "type": "function",
                            "function": {
                                "name": t["name"],
                                "description": t["description"],
                                "parameters": t["inputSchema"]
                            }
                        })
                    })
                    .collect();
                payload["tools"] = Value::Array(tool_defs);
            }
            let hdr = api_key.map(|k| format!("Authorization: Bearer {k}"));
            (url, payload.to_string(), hdr)
        }
        LlmProvider::Gemini => {
            let key = api_key.ok_or_else(|| {
                "Gemini API-Key fehlt. Bitte in 'LLM & Settings' eintragen oder GEMINI_API_KEY setzen.".to_string()
            })?;
            let base = cfg.base_url.trim_end_matches('/');
            let url = format!("{base}/v1beta/models/{effective_model}:generateContent");
            let contents: Vec<Value> = history
                .iter()
                .map(|m| {
                    let role = if m.role == "assistant" {
                        "model"
                    } else {
                        "user"
                    };
                    json!({
                        "role": role,
                        "parts": [{ "text": m.content }]
                    })
                })
                .collect();
            let mut payload = json!({
                "systemInstruction": {
                    "parts": [{ "text": preprompt }]
                },
                "contents": contents
            });
            if cfg.tools_enabled {
                let decls: Vec<Value> = chat_tool_catalog()
                    .into_iter()
                    .map(|t| {
                        json!({
                            "name": t["name"],
                            "description": t["description"],
                            "parameters": t["inputSchema"]
                        })
                    })
                    .collect();
                payload["tools"] = json!([{ "functionDeclarations": decls }]);
            }
            (
                url,
                payload.to_string(),
                Some(format!("x-goog-api-key: {key}")),
            )
        }
        LlmProvider::Anthropic => {
            let key = api_key.ok_or_else(|| {
                "Anthropic API-Key fehlt. Bitte in 'LLM & Settings' eintragen oder ANTHROPIC_API_KEY setzen.".to_string()
            })?;
            let url = "https://api.anthropic.com/v1/messages".to_string();
            let msgs: Vec<Value> = history
                .iter()
                .map(|m| {
                    json!({
                        "role": if m.role == "tool" { "user" } else { &m.role },
                        "content": m.content
                    })
                })
                .collect();
            let payload = json!({
                "model": effective_model,
                "max_tokens": 2048,
                "system": preprompt,
                "messages": msgs
            });
            let hdr = format!("x-api-key: {key}");
            (url, payload.to_string(), Some(hdr))
        }
    };

    let mut cmd = curl_command();
    cmd.arg("-sS")
        .arg("--connect-timeout")
        .arg("5")
        .arg("--max-time")
        .arg("120")
        .arg("-X")
        .arg("POST")
        .arg("-H")
        .arg("Content-Type: application/json");

    if cfg.provider == LlmProvider::Anthropic {
        cmd.arg("-H").arg("anthropic-version: 2023-06-01");
    }

    let mut auth_tmp: Option<PathBuf> = None;
    if let Some(h) = auth_header {
        let dir = data_dir();
        let _ = std::fs::create_dir_all(&dir);
        let tmp = dir.join(format!("curl_hdr_{}.tmp", std::process::id()));
        let escaped = h.replace('\\', "\\\\").replace('"', "\\\"");
        std::fs::write(&tmp, format!("header = \"{escaped}\"\n"))
            .map_err(|e| format!("header config write failed: {e}"))?;
        cmd.arg("-K").arg(&tmp);
        auth_tmp = Some(tmp);
    }

    cmd.arg("--data-binary")
        .arg("@-")
        .arg(&url)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            if let Some(p) = auth_tmp {
                let _ = std::fs::remove_file(p);
            }
            return Err(format!("curl launch failed: {e}"));
        }
    };

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(body.as_bytes());
    }

    let output = child.wait_with_output();
    if let Some(p) = auth_tmp {
        let _ = std::fs::remove_file(p);
    }
    let output = output.map_err(|e| format!("curl wait failed: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "HTTP request failed (curl exit {:?}): {stderr}",
            output.status.code()
        ));
    }

    let raw = String::from_utf8_lossy(&output.stdout).to_string();
    let v: Value = serde_json::from_str(&raw)
        .map_err(|e| format!("Invalid JSON from provider: {e} - raw: {raw}"))?;

    if let Some(err) = v.get("error") {
        return Err(format!("Provider error: {err}"));
    }

    match cfg.provider {
        LlmProvider::Ollama => {
            let msg = &v["message"];
            if let Some(calls) = msg.get("tool_calls").and_then(|c| c.as_array()) {
                if !calls.is_empty() {
                    let mut pending = Vec::new();
                    for (idx, c) in calls.iter().enumerate() {
                        let name = c["function"]["name"].as_str().unwrap_or("").to_string();
                        let args = c["function"]["arguments"].clone();
                        pending.push(PendingToolCall {
                            id: format!("call_{idx}"),
                            read_only: is_read_only_tool(&name),
                            name,
                            arguments: args,
                        });
                    }
                    return Ok(LlmTurnOutput::ToolCalls(pending));
                }
            }
            let content = msg["content"].as_str().unwrap_or("").trim().to_string();
            if content.is_empty() {
                return Err("Leere Antwort vom Modell erhalten.".into());
            }
            Ok(LlmTurnOutput::AssistantText(content))
        }
        LlmProvider::LmStudio | LlmProvider::OpenAiCompat => {
            let msg = &v["choices"][0]["message"];
            if let Some(calls) = msg.get("tool_calls").and_then(|c| c.as_array()) {
                if !calls.is_empty() {
                    let mut pending = Vec::new();
                    for (idx, c) in calls.iter().enumerate() {
                        let name = c["function"]["name"].as_str().unwrap_or("").to_string();
                        let args_val = match &c["function"]["arguments"] {
                            Value::String(s) => serde_json::from_str(s).unwrap_or(json!({})),
                            other => other.clone(),
                        };
                        pending.push(PendingToolCall {
                            id: c["id"]
                                .as_str()
                                .map(str::to_string)
                                .unwrap_or_else(|| format!("call_{idx}")),
                            read_only: is_read_only_tool(&name),
                            name,
                            arguments: args_val,
                        });
                    }
                    return Ok(LlmTurnOutput::ToolCalls(pending));
                }
            }
            let content = msg["content"].as_str().unwrap_or("").trim().to_string();
            if content.is_empty() {
                return Err("Leere Antwort vom Modell erhalten.".into());
            }
            Ok(LlmTurnOutput::AssistantText(content))
        }
        LlmProvider::Gemini => {
            let parts = v["candidates"][0]["content"]["parts"]
                .as_array()
                .ok_or_else(|| format!("Unerwartete Gemini-Antwort: {raw}"))?;
            let mut pending = Vec::new();
            let mut text_out = String::new();
            for (idx, p) in parts.iter().enumerate() {
                if let Some(fc) = p.get("functionCall") {
                    let name = fc["name"].as_str().unwrap_or("").to_string();
                    let args = fc["args"].clone();
                    pending.push(PendingToolCall {
                        id: format!("gemini_call_{idx}"),
                        read_only: is_read_only_tool(&name),
                        name,
                        arguments: args,
                    });
                } else if let Some(t) = p.get("text").and_then(|x| x.as_str()) {
                    if !text_out.is_empty() {
                        text_out.push('\n');
                    }
                    text_out.push_str(t);
                }
            }
            if !pending.is_empty() {
                return Ok(LlmTurnOutput::ToolCalls(pending));
            }
            let content = text_out.trim().to_string();
            if content.is_empty() {
                return Err("Leere Antwort von Gemini erhalten.".into());
            }
            Ok(LlmTurnOutput::AssistantText(content))
        }
        LlmProvider::Anthropic => {
            let content = v["content"][0]["text"]
                .as_str()
                .unwrap_or("")
                .trim()
                .to_string();
            if content.is_empty() {
                return Err("Leere Antwort von Anthropic erhalten.".into());
            }
            Ok(LlmTurnOutput::AssistantText(content))
        }
    }
}

/// Run one chat tool call against the project at `db` (None: `GISCRAFT_DB` or
/// the default path). The desktop app passes the project it has open.
pub fn execute_tool_call(name: &str, args: &Value, db: Option<&str>) -> Result<String, String> {
    let val = match name {
        "project.status" => {
            let conn = store::open_at(db).map_err(|e| e.to_string())?;
            let layers = store::list_layers(&conn).map_err(|e| e.to_string())?;
            let features = store::list_features_all(&conn, None).map_err(|e| e.to_string())?;
            json!({
                "layers": layers.len(),
                "visible_layers": layers.iter().filter(|l| l.visible).count(),
                "features": features.len(),
            })
        }
        "layer.list" => {
            let conn = store::open_at(db).map_err(|e| e.to_string())?;
            let layers = store::list_layers(&conn).map_err(|e| e.to_string())?;
            serde_json::to_value(layers).map_err(|e| e.to_string())?
        }
        "features.list" => {
            let conn = store::open_at(db).map_err(|e| e.to_string())?;
            let layer = args.get("layer_id").and_then(Value::as_str);
            let features = store::list_features(&conn, layer).map_err(|e| e.to_string())?;
            serde_json::to_value(features).map_err(|e| e.to_string())?
        }
        "geocode.search" => {
            let q = args
                .get("query")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing query".to_string())?;
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(5);
            let limit = u8::try_from(limit).unwrap_or(10);
            let hits = offline_search(q, limit).map_err(|e| e.to_string())?;
            serde_json::to_value(hits).map_err(|e| e.to_string())?
        }
        "giscraft_skill_read" => {
            let n = args
                .get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing name".to_string())?;
            skill_read(n)?
        }
        other => return Err(format!("unknown tool: {other}")),
    };
    serde_json::to_string_pretty(&val).map_err(|e| e.to_string())
}
