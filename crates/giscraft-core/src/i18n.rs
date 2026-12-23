//! GISCraft interface translations, on `craft-i18n` (storytold/craft-libs).
//!
//! English text is the key: `tr("Layers")` looks the active locale up in the
//! catalogs under `crates/giscraft-core/i18n/<code>.tsv` (one row per string:
//! context, English, translation) and falls back to the English itself, so a
//! missing translation never fails. The app stamps the active locale once per
//! frame (`set_active`); code without a locale handle calls `tr`, code that has
//! one calls `tr_in`. Plurals (`trn`) and `{name}` placeholders (`fmt`) come
//! from craft-i18n with CLDR rules.
#![deny(clippy::unwrap_used)]
#![deny(clippy::expect_used)]
#![deny(clippy::panic)]
#![deny(clippy::unimplemented)]
#![deny(clippy::todo)]

use serde::{Deserialize, Serialize};
use std::sync::{
    atomic::{AtomicU8, Ordering},
    LazyLock,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AppLocale {
    #[default]
    En,
    De,
    Fr,
    Es,
    Ja,
    Ko,
    Zh,
}

impl AppLocale {
    pub fn all() -> &'static [AppLocale] {
        &[
            AppLocale::En,
            AppLocale::De,
            AppLocale::Fr,
            AppLocale::Es,
            AppLocale::Ja,
            AppLocale::Ko,
            AppLocale::Zh,
        ]
    }

    pub fn code(&self) -> &'static str {
        match self {
            AppLocale::En => "en",
            AppLocale::De => "de",
            AppLocale::Fr => "fr",
            AppLocale::Es => "es",
            AppLocale::Ja => "ja",
            AppLocale::Ko => "ko",
            AppLocale::Zh => "zh",
        }
    }

    /// Parse a saved code or system tag (`de-AT`, `ja_JP`); unknown is English.
    pub fn from_code(code: &str) -> Self {
        let base = code
            .trim()
            .split(['-', '_'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        match base.as_str() {
            "de" => AppLocale::De,
            "fr" => AppLocale::Fr,
            "es" => AppLocale::Es,
            "ja" => AppLocale::Ja,
            "ko" => AppLocale::Ko,
            "zh" => AppLocale::Zh,
            _ => AppLocale::En,
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            AppLocale::En => "English (US/UK)",
            AppLocale::De => "Deutsch (DE/AT/CH)",
            AppLocale::Fr => "Fran\u{e7}ais (FR)",
            AppLocale::Es => "Espa\u{f1}ol (ES/LATAM)",
            AppLocale::Ja => "\u{65e5}\u{672c}\u{8a9e} (JA)",
            AppLocale::Ko => "\u{d55c}\u{ad6d}\u{c5b4} (KO)",
            AppLocale::Zh => "\u{4e2d}\u{6587} (ZH)",
        }
    }

    pub fn flag(&self) -> &'static str {
        match self {
            AppLocale::En => "GB",
            AppLocale::De => "DE",
            AppLocale::Fr => "FR",
            AppLocale::Es => "ES",
            AppLocale::Ja => "JP",
            AppLocale::Ko => "KR",
            AppLocale::Zh => "CN",
        }
    }

    fn to_craft(self) -> craft_i18n::Lang {
        ENGINE
            .from_code(self.code())
            .unwrap_or(craft_i18n::Lang::EN)
    }
}

/// The catalogs, one entry per locale.
static EMBEDDED: &craft_i18n::Embedded = &[
    ("en", "", include_str!("../i18n/en.tsv")),
    ("de", "", include_str!("../i18n/de.tsv")),
    ("fr", "", include_str!("../i18n/fr.tsv")),
    ("es", "", include_str!("../i18n/es.tsv")),
    ("ja", "", include_str!("../i18n/ja.tsv")),
    ("ko", "", include_str!("../i18n/ko.tsv")),
    ("zh", "", include_str!("../i18n/zh.tsv")),
];

static ENGINE: LazyLock<craft_i18n::I18n> = LazyLock::new(|| {
    let offered: Vec<&str> = AppLocale::all().iter().map(|l| l.code()).collect();
    let (i18n, problems) = craft_i18n::I18n::new(EMBEDDED, &offered);
    for p in &problems {
        if !p.starts_with("en") {
            eprintln!("translation catalog: {p}");
        }
    }
    i18n
});

/// Parse the catalogs at startup so the first frame does not pay for it.
pub fn init() {
    LazyLock::force(&ENGINE);
}

/// English-as-key lookup in `locale`. Never fails.
pub fn tr_in(locale: AppLocale, english: &str) -> String {
    ENGINE.t(locale.to_craft(), english).to_string()
}

/// English-as-key lookup in the active locale.
pub fn tr(english: &str) -> String {
    tr_in(active(), english)
}

/// Lookup with a context row (`menu`, `@id`), else the plain row.
pub fn tc(context: &str, english: &str) -> String {
    ENGINE.tc(active().to_craft(), context, english).to_string()
}

/// Plural lookup in the active locale: English `one`/`other` forms, `{n}` filled.
pub fn trn(one: &str, other: &str, n: i64) -> String {
    let count = u64::try_from(n.max(0)).unwrap_or(0);
    ENGINE.trn(active().to_craft(), count, one, other)
}

/// Fill `{name}` placeholders in one pass.
pub fn fmt(template: &str, args: &[(&str, &str)]) -> String {
    craft_i18n::fmt(template, args)
}

/// Translate a template in the active locale, then fill its placeholders.
pub fn trf(english: &str, args: &[(&str, &str)]) -> String {
    fmt(&tr(english), args)
}

/// The machine's interface locale, English when nothing matches.
pub fn system_locale() -> AppLocale {
    AppLocale::from_code(ENGINE.code(ENGINE.system_lang()))
}

/// Every problem found in the translated catalogs (for tests).
pub fn check_all() -> Vec<String> {
    ENGINE
        .check_all()
        .into_iter()
        .filter(|p| !p.starts_with("en"))
        .collect()
}

static ACTIVE: AtomicU8 = AtomicU8::new(0);

thread_local! {
    /// The locale this thread stamped, so test harnesses on parallel
    /// threads do not see each other's language.
    static LOCAL: std::cell::Cell<u8> = const { std::cell::Cell::new(u8::MAX) };
}

/// Stamp the active locale; the app does this once per frame. Worker
/// threads that never stamp one read the app's.
pub fn set_active(locale: AppLocale) {
    ACTIVE.store(locale as u8, Ordering::Relaxed);
    LOCAL.with(|l| l.set(locale as u8));
}

/// Stamp a locale for this thread only, leaving the app-wide one alone
/// (test harnesses drawing in several languages at once).
pub fn set_thread_locale(locale: AppLocale) {
    LOCAL.with(|l| l.set(locale as u8));
}

/// The active locale: this thread's stamp, else the app's, else English.
pub fn active() -> AppLocale {
    let local = LOCAL.with(std::cell::Cell::get);
    let code = if local == u8::MAX {
        ACTIVE.load(Ordering::Relaxed)
    } else {
        local
    };
    AppLocale::all()
        .get(usize::from(code))
        .copied()
        .unwrap_or_default()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum I18nKey {
    // Menu Bar Top Level
    MenuProject,
    MenuEdit,
    MenuView,
    MenuLayer,
    MenuSettings,
    MenuPlugins,
    MenuVector,
    MenuRaster,
    MenuDatabase,
    MenuWeb,
    MenuProcessing,
    MenuHelp,

    // Project Actions
    ProjectNew,
    ProjectRefresh,
    ProjectQuit,

    // Layer Actions
    LayerAddVector,
    LayerAddCsv,
    LayerRemove,
    LayerZoomTo,
    LayerShowAll,
    LayerHideAll,

    // View Actions
    ViewZoomIn,
    ViewZoomOut,
    ViewFitData,
    ViewResetVienna,
    ViewAttributeTable,

    // Docks & Panels
    DockLayers,
    DockBrowser,
    DockToolbox,
    DockLog,
    StatusReady,

    // Dialogs & Tools
    ToolGeocode,
    ToolOsmDownload,
    ToolBuffer,
    ToolGrid,
    ToolNearest,
    ToolGeodesic,
    ToolDoppler,
}

impl I18nKey {
    /// Every key, for coverage tests (fonts, missing translations).
    pub const ALL: [I18nKey; 38] = [
        I18nKey::MenuProject,
        I18nKey::MenuEdit,
        I18nKey::MenuView,
        I18nKey::MenuLayer,
        I18nKey::MenuSettings,
        I18nKey::MenuPlugins,
        I18nKey::MenuVector,
        I18nKey::MenuRaster,
        I18nKey::MenuDatabase,
        I18nKey::MenuWeb,
        I18nKey::MenuProcessing,
        I18nKey::MenuHelp,
        I18nKey::ProjectNew,
        I18nKey::ProjectRefresh,
        I18nKey::ProjectQuit,
        I18nKey::LayerAddVector,
        I18nKey::LayerAddCsv,
        I18nKey::LayerRemove,
        I18nKey::LayerZoomTo,
        I18nKey::LayerShowAll,
        I18nKey::LayerHideAll,
        I18nKey::ViewZoomIn,
        I18nKey::ViewZoomOut,
        I18nKey::ViewFitData,
        I18nKey::ViewResetVienna,
        I18nKey::ViewAttributeTable,
        I18nKey::DockLayers,
        I18nKey::DockBrowser,
        I18nKey::DockToolbox,
        I18nKey::DockLog,
        I18nKey::StatusReady,
        I18nKey::ToolGeocode,
        I18nKey::ToolOsmDownload,
        I18nKey::ToolBuffer,
        I18nKey::ToolGrid,
        I18nKey::ToolNearest,
        I18nKey::ToolGeodesic,
        I18nKey::ToolDoppler,
    ];

    /// The English source text, which is also the catalog key.
    pub fn english(self) -> &'static str {
        match self {
            I18nKey::MenuProject => "Project",
            I18nKey::MenuEdit => "Edit",
            I18nKey::MenuView => "View",
            I18nKey::MenuLayer => "Layer",
            I18nKey::MenuSettings => "Settings",
            I18nKey::MenuPlugins => "Plugins",
            I18nKey::MenuVector => "Vector",
            I18nKey::MenuRaster => "Raster",
            I18nKey::MenuDatabase => "Database",
            I18nKey::MenuWeb => "Web",
            I18nKey::MenuProcessing => "Processing",
            I18nKey::MenuHelp => "Help",
            I18nKey::ProjectNew => "New (clears project)",
            I18nKey::ProjectRefresh => "Refresh (F5)",
            I18nKey::ProjectQuit => "Quit",
            I18nKey::LayerAddVector => "Add Vector Layer...",
            I18nKey::LayerAddCsv => "Add Delimited Text Layer...",
            I18nKey::LayerRemove => "Remove selected (Del)",
            I18nKey::LayerZoomTo => "Zoom to selected",
            I18nKey::LayerShowAll => "Show all",
            I18nKey::LayerHideAll => "Hide all",
            I18nKey::ViewZoomIn => "Zoom in (Ctrl++)",
            I18nKey::ViewZoomOut => "Zoom out (Ctrl+-)",
            I18nKey::ViewFitData => "Fit data (Ctrl+0)",
            I18nKey::ViewResetVienna => "Reset view (Wien)",
            I18nKey::ViewAttributeTable => "Attribute table (F6)",
            I18nKey::DockLayers => "Layers",
            I18nKey::DockBrowser => "Browser",
            I18nKey::DockToolbox => "Processing Toolbox",
            I18nKey::DockLog => "Log Messages",
            I18nKey::StatusReady => "Ready",
            I18nKey::ToolGeocode => "Geocode Places",
            I18nKey::ToolOsmDownload => "Download OSM Features",
            I18nKey::ToolBuffer => "Buffer Points",
            I18nKey::ToolGrid => "Create Grid",
            I18nKey::ToolNearest => "Nearest Neighbor",
            I18nKey::ToolGeodesic => "Geodesic Shape",
            I18nKey::ToolDoppler => "Doppler Locate",
        }
    }
}

/// Typed lookup kept for the menu bar's top-level entries.
pub fn t(key: I18nKey, locale: AppLocale) -> String {
    tr_in(locale, key.english())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn catalogs_parse_clean() {
        assert!(check_all().is_empty(), "{:?}", check_all());
    }

    #[test]
    fn every_locale_resolves_and_missing_text_stays_english() {
        for &l in AppLocale::all() {
            assert!(!tr_in(l, "Layers").is_empty());
            assert_eq!(tr_in(l, "No such key anywhere"), "No such key anywhere");
        }
        assert_eq!(t(I18nKey::MenuProject, AppLocale::De), "Projekt");
        assert_eq!(tr_in(AppLocale::Ja, "Help"), "\u{30d8}\u{30eb}\u{30d7}");
    }

    /// The app's interface source, without its test modules.
    fn app_sources() -> Vec<(String, String)> {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../giscraft/src");
        let mut out = Vec::new();
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            let body = match text.find("#[cfg(test)]\nmod ") {
                Some(i) => text[..i].to_string(),
                None => text,
            };
            let name = path.file_name().unwrap().to_string_lossy().to_string();
            out.push((name, body));
        }
        out
    }

    /// The string literal starting at `s[i..]` after optional whitespace.
    fn literal_at(s: &str, i: usize) -> Option<String> {
        let rest = s[i..].trim_start();
        let rest = rest.strip_prefix('"')?;
        let mut out = String::new();
        let mut chars = rest.chars();
        while let Some(c) = chars.next() {
            match c {
                '"' => return Some(out),
                '\\' => match chars.next()? {
                    'n' => out.push('\n'),
                    other => out.push(other),
                },
                c => out.push(c),
            }
        }
        None
    }

    /// Every English text the app looks up: `tr`, `trf`, `n_` and
    /// `tr_in(locale, ...)` literals.
    fn app_keys() -> Vec<(String, String)> {
        let mut keys = Vec::new();
        for (file, body) in app_sources() {
            for name in ["tr(", "trf(", "n_(", "tr_in(locale,"] {
                let mut from = 0;
                while let Some(off) = body[from..].find(name) {
                    let at = from + off;
                    from = at + name.len();
                    let prev = body[..at].chars().next_back().unwrap_or(' ');
                    if prev.is_alphanumeric() || prev == '_' {
                        continue;
                    }
                    if let Some(k) = literal_at(&body, from) {
                        keys.push((file.clone(), k));
                    }
                }
            }
        }
        keys
    }

    fn catalog_keys(code: &str) -> std::collections::HashSet<String> {
        let text = EMBEDDED
            .iter()
            .find(|(c, _, _)| *c == code)
            .map(|(_, _, t)| *t)
            .unwrap_or("");
        text.lines()
            .filter(|l| !l.starts_with('#'))
            .filter_map(|l| l.split('\t').nth(1).map(str::to_string))
            .collect()
    }

    #[test]
    fn every_interface_string_is_translated_in_every_locale() {
        let keys = app_keys();
        assert!(
            keys.len() > 400,
            "found only {} interface strings",
            keys.len()
        );
        for &l in AppLocale::all() {
            let have = catalog_keys(l.code());
            let missing: Vec<String> = keys
                .iter()
                .filter(|(_, k)| !have.contains(k))
                .map(|(f, k)| format!("{f}: {k}"))
                .collect();
            assert!(
                missing.is_empty(),
                "{} strings missing from i18n/{}.tsv (add a row: context TAB English TAB translation):\n{}",
                missing.len(),
                l.code(),
                missing.join("\n")
            );
        }
    }

    #[test]
    fn no_hardcoded_english_in_widgets() {
        // Every label, button, heading and tooltip goes through tr(), the
        // help included (its texts live in help_text.rs).
        let calls = [
            ".button(",
            ".small_button(",
            ".label(",
            ".heading(",
            ".on_hover_text(",
            ".hint_text(",
            ".selectable_label(",
            "menu_button(",
        ];
        let mut found = Vec::new();
        for (file, body) in app_sources() {
            for call in calls {
                let mut from = 0;
                while let Some(off) = body[from..].find(call) {
                    let at = from + off + call.len();
                    from = at;
                    if let Some(k) = literal_at(&body, at) {
                        let words = k.trim_start_matches(|c: char| !c.is_alphabetic() && c != '{');
                        if words.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                            && k.chars().filter(|c| c.is_alphabetic()).count() > 2
                        {
                            found.push(format!("{file}: {call}\"{k}\""));
                        }
                    }
                }
            }
        }
        // `selectable_label(on, "text")`: the text is the second argument.
        for (file, body) in app_sources() {
            for (at, _) in body.match_indices(".selectable_label(") {
                let call: String = body[at..].chars().take(160).collect();
                let call = call.split(';').next().unwrap_or("");
                if let Some(c) = call.find(", \"") {
                    if let Some(k) = literal_at(call, c + 1) {
                        found.push(format!("{file}: selectable_label {k:?}"));
                    }
                }
            }
        }
        assert!(
            found.is_empty(),
            "wrap these in tr():\n{}",
            found.join("\n")
        );
    }

    #[test]
    fn active_locale_round_trips() {
        set_active(AppLocale::Ko);
        assert_eq!(active(), AppLocale::Ko);
        set_active(AppLocale::En);
        assert_eq!(active(), AppLocale::En);
        assert_eq!(AppLocale::from_code("de_AT"), AppLocale::De);
    }
}
