//! First-run setup answers (`setup.json` in the app data folder) and the real network
//! checks the onboarding wizard runs. The desktop app shows its wizard while the file is
//! missing; skipping only hides it for that session.
//!
//! Settings that pick an endpoint or the project file are applied as environment
//! variables at startup, and only where the user has not set that variable already, so an
//! explicit `GISCRAFT_DB=...` launch always wins over the saved answer.
use crate::error::GisError;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Public Overpass instances the wizard can test (the list the queries fall back through).
pub use crate::overpass::MIRRORS as OVERPASS_MIRRORS;

/// Where an empty project opens (a project with data opens fitted to its data).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HomeView {
    pub name: String,
    pub lat: f64,
    pub lng: f64,
    pub zoom: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GisSetup {
    #[serde(default = "one")]
    pub version: u32,
    /// Project database file. None keeps the default (see `giscraft_store::default_db_path`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_db: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overpass_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub photon_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home: Option<HomeView>,
    /// Interface language code (`en`, `de`, `ja` ...). None follows the system.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locale: Option<String>,
    /// Map colours: "light", "dark", or None to follow the skin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub map_style: Option<String>,
    /// Timetable used last (GTFS zip; several separated by ';').
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transit_gtfs: Option<String>,
    /// Map extract used last for routes (.osm.pbf).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub routing_pbf: Option<String>,
    /// Show the start page at launch. None means yes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_page: Option<bool>,
    /// Choices were saved (language, skin, start page) but the first-run setup
    /// was not finished, so the start page still offers it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub setup_pending: bool,
    #[serde(default)]
    pub completed_epoch: i64,
}

fn one() -> u32 {
    1
}

impl Default for GisSetup {
    fn default() -> Self {
        Self {
            version: 1,
            project_db: None,
            overpass_url: None,
            photon_url: None,
            home: None,
            locale: None,
            map_style: None,
            transit_gtfs: None,
            routing_pbf: None,
            start_page: None,
            setup_pending: false,
            completed_epoch: 0,
        }
    }
}

pub use giscraft_store::data_dir;
pub fn setup_path() -> PathBuf {
    data_dir().join("setup.json")
}

fn check_url(label: &str, url: &str) -> Result<String, GisError> {
    let u = url.trim();
    if !(u.starts_with("https://") || u.starts_with("http://")) || u.len() < 12 || u.len() > 300 {
        return Err(GisError::InvalidInput(format!(
            "{label} must be an http(s) URL, got '{u}'"
        )));
    }
    if u.chars().any(char::is_whitespace) {
        return Err(GisError::InvalidInput(format!(
            "{label} must not contain spaces"
        )));
    }
    Ok(u.to_string())
}

impl GisSetup {
    /// `Ok(None)` when setup has not been completed yet.
    pub fn load(path: &Path) -> Result<Option<Self>, GisError> {
        match std::fs::read_to_string(path) {
            Ok(s) => serde_json::from_str(&s).map(Some).map_err(|e| {
                GisError::Protocol(format!("setup file {} is not valid: {e}", path.display()))
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(GisError::Offline(format!(
                "reading {}: {e}",
                path.display()
            ))),
        }
    }

    /// Check every answer; empty optional strings become None.
    pub fn validate(&mut self) -> Result<(), GisError> {
        self.project_db = match self.project_db.as_deref().map(str::trim) {
            None | Some("") => None,
            Some(p) if p.len() > 500 => {
                return Err(GisError::InvalidInput(
                    "project file path is too long".to_string(),
                ))
            }
            Some(p) => Some(p.to_string()),
        };
        self.overpass_url = match self.overpass_url.as_deref().map(str::trim) {
            None | Some("") => None,
            Some(u) => Some(check_url("Overpass URL", u)?),
        };
        self.photon_url = match self.photon_url.as_deref().map(str::trim) {
            None | Some("") => None,
            Some(u) => Some(check_url("Photon URL", u)?),
        };
        if let Some(h) = &mut self.home {
            crate::error::require_lon_lat(h.lng, h.lat)?;
            if !(2.0..=19.0).contains(&h.zoom) {
                return Err(GisError::InvalidInput(format!(
                    "home zoom must be 2..19, got {}",
                    h.zoom
                )));
            }
            h.name = h.name.trim().chars().take(120).collect();
        }
        Ok(())
    }

    /// Validate and write. Stamps `completed_epoch`.
    pub fn save(&mut self, path: &Path) -> Result<(), GisError> {
        self.validate()?;
        self.completed_epoch = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
            .unwrap_or(0);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)
                .map_err(|e| GisError::Offline(format!("creating {}: {e}", dir.display())))?;
        }
        let body = serde_json::to_string_pretty(self)
            .map_err(|e| GisError::Protocol(format!("setup serialize: {e}")))?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, body)
            .map_err(|e| GisError::Offline(format!("writing {}: {e}", tmp.display())))?;
        std::fs::rename(&tmp, path)
            .map_err(|e| GisError::Offline(format!("writing {}: {e}", path.display())))
    }

    /// The (variable, value) pairs this setup would apply, skipping variables the user
    /// already set. Pure, so it is testable without touching the process environment.
    pub fn env_plan(
        &self,
        current: impl Fn(&str) -> Option<String>,
    ) -> Vec<(&'static str, String)> {
        let mut out = Vec::new();
        for (var, value) in [
            ("GISCRAFT_DB", &self.project_db),
            ("GISCRAFT_OVERPASS_URL", &self.overpass_url),
            ("GISCRAFT_PHOTON_URL", &self.photon_url),
        ] {
            let already = current(var).is_some_and(|v| !v.trim().is_empty());
            if let Some(v) = value {
                if !already {
                    out.push((var, v.clone()));
                }
            }
        }
        out
    }

    /// Apply the plan to this process. Call it in `main` before any thread starts.
    /// Returns the variables that were set, for the log.
    pub fn apply_env(&self) -> Vec<String> {
        let plan = self.env_plan(|v| std::env::var(v).ok());
        let mut applied = Vec::new();
        for (var, value) in plan {
            std::env::set_var(var, &value);
            applied.push(format!("{var}={value}"));
        }
        applied
    }
}

/// Load the saved setup and apply it to this process. App, command line, MCP
/// and web server all call it first, so they work on the same project and
/// services. Call it before any thread starts.
pub fn apply_saved() -> Result<(Option<GisSetup>, Vec<String>), GisError> {
    let saved = GisSetup::load(&setup_path())?;
    let applied = saved.as_ref().map(GisSetup::apply_env).unwrap_or_default();
    Ok((saved, applied))
}

static COPIES: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// From now on keep prepared graphs and timetables in the app data folder
/// instead of beside the file they come from. For agents, which may read that
/// place but not write to it.
pub fn keep_copies_at_home() {
    let _ = COPIES.set(data_dir().join("prepared"));
}

/// Where a prepared copy may be: first the place to write it, then others to
/// look in. `beside` is the place next to its source.
pub(crate) fn copy_places(beside: PathBuf) -> Vec<PathBuf> {
    match COPIES.get() {
        Some(dir) if !beside.starts_with(data_dir()) => vec![copy_in(dir, &beside), beside],
        _ => vec![beside],
    }
}

/// Name of the copy in `dir`; different sources of one name do not meet.
pub fn copy_in(dir: &Path, beside: &Path) -> PathBuf {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    beside.hash(&mut h);
    let name = beside.file_name().unwrap_or_default().to_string_lossy();
    dir.join(format!("{:016x}-{name}", h.finish()))
}

fn client(timeout_s: u64) -> Result<reqwest::blocking::Client, GisError> {
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(timeout_s))
        .user_agent(crate::overpass::USER_AGENT)
        .build()
        .map_err(|e| GisError::Offline(format!("http client: {e}")))
}

/// Ask a Photon geocoder for one hit ("Wien"). Ok carries a human line with the timing.
pub fn probe_photon(base: &str) -> Result<String, GisError> {
    let base = check_url("Photon URL", base)?;
    let t = Instant::now();
    let resp = client(12)?
        .get(&base)
        .query(&[("q", "Wien"), ("limit", "1")])
        .send()
        .map_err(|e| GisError::Offline(format!("photon unreachable: {e}")))?;
    if !resp.status().is_success() {
        return Err(GisError::Offline(format!(
            "photon status {}",
            resp.status().as_u16()
        )));
    }
    let body: serde_json::Value = resp
        .json()
        .map_err(|e| GisError::Protocol(format!("photon json: {e}")))?;
    let n = body
        .get("features")
        .and_then(|f| f.as_array())
        .map(Vec::len)
        .ok_or_else(|| {
            GisError::Protocol("photon answered without a features array".to_string())
        })?;
    if n == 0 {
        return Err(GisError::Protocol(
            "photon answered but found nothing for 'Wien'".to_string(),
        ));
    }
    Ok(format!(
        "Photon answered in {} ms.",
        t.elapsed().as_millis()
    ))
}

/// Send a trivial query to an Overpass interpreter; needs a JSON `elements` array back.
pub fn probe_overpass(url: &str) -> Result<String, GisError> {
    use crate::overpass::{error_chain, explain_non_json};
    let url = check_url("Overpass URL", url)?;
    let t = Instant::now();
    let resp = client(25)?
        .post(&url)
        .form(&[("data", "[out:json][timeout:10];node(1);out ids;")])
        .send()
        .map_err(|e| GisError::Offline(format!("overpass unreachable: {}", error_chain(&e))))?;
    let status = resp.status();
    let text = resp
        .text()
        .map_err(|e| GisError::Offline(format!("overpass answer cut off: {}", error_chain(&e))))?;
    if !status.is_success() {
        let why = if text.contains("at capacity") {
            " (at capacity)"
        } else {
            ""
        };
        return Err(GisError::Offline(format!(
            "overpass status {}{why}",
            status.as_u16()
        )));
    }
    let body: serde_json::Value =
        serde_json::from_str(&text).map_err(|_| GisError::Protocol(explain_non_json(&text)))?;
    if body.get("elements").and_then(|e| e.as_array()).is_none() {
        return Err(GisError::Protocol(
            "overpass answered without an elements array".to_string(),
        ));
    }
    Ok(format!(
        "Overpass answered in {} ms.",
        t.elapsed().as_millis()
    ))
}
/// Fetch the world tile (z0) straight from the server, bypassing the disk cache, and
/// check that it decodes as an image.
pub fn probe_tiles(template: &str) -> Result<String, GisError> {
    if !crate::tiles::is_usable_template(template) {
        return Err(GisError::InvalidInput(format!(
            "tile template needs http(s) and {{z}}/{{x}}/{{y}}: '{template}'"
        )));
    }
    let url = crate::tiles::expand_template(template, crate::tiles::Tile { z: 0, x: 0, y: 0 });
    let t = Instant::now();
    let resp = client(20)?
        .get(&url)
        .send()
        .map_err(|e| GisError::Offline(format!("tile server unreachable: {e}")))?;
    if !resp.status().is_success() {
        return Err(GisError::Offline(format!(
            "tile server status {}",
            resp.status().as_u16()
        )));
    }
    let bytes = resp
        .bytes()
        .map_err(|e| GisError::Protocol(format!("tile body: {e}")))?;
    let (w, h, _) = crate::tiles::decode_png_rgba(&bytes)?;
    Ok(format!(
        "Tile server answered in {} ms ({w}x{h} image).",
        t.elapsed().as_millis()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("gis-setup-{tag}-{}.json", std::process::id()))
    }

    #[test]
    fn missing_means_not_done_and_a_saved_setup_reads_back() -> Result<(), GisError> {
        let path = temp("roundtrip");
        let _ = std::fs::remove_file(&path);
        assert_eq!(GisSetup::load(&path)?, None);
        let mut s = GisSetup {
            project_db: Some("  D:\\maps\\vienna.db ".to_string()),
            overpass_url: Some(OVERPASS_MIRRORS[1].1.to_string()),
            photon_url: Some(String::new()),
            home: Some(HomeView {
                name: "Tokyo".to_string(),
                lat: 35.6762,
                lng: 139.6503,
                zoom: 11.0,
            }),
            ..GisSetup::default()
        };
        s.save(&path)?;
        let back = GisSetup::load(&path)?.unwrap_or_default();
        assert_eq!(back.project_db.as_deref(), Some("D:\\maps\\vienna.db"));
        assert_eq!(back.photon_url, None, "empty strings are dropped");
        assert_eq!(back.home.map(|h| h.name), Some("Tokyo".to_string()));
        assert!(back.completed_epoch > 0);
        let _ = std::fs::remove_file(&path);
        Ok(())
    }

    #[test]
    fn bad_answers_are_refused_and_nothing_is_written() {
        let path = temp("never");
        let _ = std::fs::remove_file(&path);
        let mut bad_url = GisSetup {
            overpass_url: Some("ftp://example.org/x".to_string()),
            ..GisSetup::default()
        };
        assert!(bad_url.save(&path).is_err());
        let mut bad_home = GisSetup {
            home: Some(HomeView {
                name: "Nowhere".to_string(),
                lat: 123.0,
                lng: 0.0,
                zoom: 11.0,
            }),
            ..GisSetup::default()
        };
        assert!(bad_home.save(&path).is_err());
        assert!(!path.exists());
    }

    #[test]
    fn a_damaged_file_is_an_error_not_a_reset() {
        let path = temp("damaged");
        let _ = std::fs::write(&path, "{not json");
        assert!(GisSetup::load(&path).is_err());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn env_plan_never_overrides_what_the_user_set() {
        let s = GisSetup {
            project_db: Some("saved.db".to_string()),
            overpass_url: Some(OVERPASS_MIRRORS[1].1.to_string()),
            ..GisSetup::default()
        };
        let plan = s.env_plan(|v| (v == "GISCRAFT_DB").then(|| "explicit.db".to_string()));
        assert_eq!(
            plan,
            vec![("GISCRAFT_OVERPASS_URL", OVERPASS_MIRRORS[1].1.to_string())]
        );
    }

    #[test]
    fn probes_refuse_bad_input_without_network() {
        assert!(probe_photon("not a url").is_err());
        assert!(probe_overpass("ftp://x").is_err());
        assert!(probe_tiles("https://tiles.example/{z}.png").is_err());
    }
}
