//! The folders an agent may use (`--automation-read-root`, `--automation-write-root`).
//! Adapted from OrganCraft's `roots.rs` (same author).
//!
//! [`Roots::guard`] looks at a tool call before it runs: every parameter that names a file is
//! resolved (`..`, links, relative paths) and must lie inside a folder the person gave. It
//! returns the parameters with the resolved paths, so the tool opens what was checked. Files
//! the program would choose by itself (project, extract, timetable, default picture name) are
//! filled in and checked the same way.
//!
//! GISCraft's own data folder is used without being asked for: the standard project, saved
//! setup, map tile and routing caches, and the timetables and map data it downloaded.
//!
//! Not covered, and said so in `docs/TOOLS.md`: hard links among the files of a folder that is
//! read as a whole, and a folder swapped between the check and the opening.

use crate::error::GisError;
use crate::setup::data_dir;
use serde_json::{json, Value};
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Access {
    Read,
    Write,
}

/// Every tool parameter that names a file or folder.
pub const FILE_PARAMS: &[&str] = &["db", "path", "dem", "output", "pbf", "gtfs", "project_db"];

/// Tools whose `path` is written.
const WRITES_PATH: &[&str] = &["layer.export", "gpkg.export", "export.gpx", "export.png"];

/// Pictures that get a name of our own when none is given: tool, parameter, name.
const NAMED_BY_US: &[(&str, &str, &str)] = &[
    ("export.png", "path", "giscraft-map"),
    ("processing.hillshade", "output", "giscraft-hillshade"),
    ("processing.profile", "output", "giscraft-profile"),
];

/// Files a person names with a variable: parameter, variable.
const FROM_ENV: &[(&str, &str)] = &[
    ("pbf", "GISCRAFT_ROUTING_PBF"),
    ("gtfs", "GISCRAFT_TRANSIT_GTFS"),
];

const MBTILES: &str = "mbtiles://";

/// The folders one agent may use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Roots {
    read: Vec<PathBuf>,
    write: Vec<PathBuf>,
}

fn folder(flag: &str, dir: &Path) -> Result<PathBuf, GisError> {
    let wrong = |why: String| GisError::InvalidInput(format!("{flag} {}: {why}", dir.display()));
    let real = dir.canonicalize().map_err(|e| wrong(e.to_string()))?;
    if real.is_dir() {
        Ok(real)
    } else {
        Err(wrong("this is not a folder".into()))
    }
}

impl Roots {
    /// Both kinds are needed, and every folder must be there.
    pub fn new(read: &[PathBuf], write: &[PathBuf]) -> Result<Self, GisError> {
        let all = |flag: &str, dirs: &[PathBuf]| -> Result<Vec<PathBuf>, GisError> {
            if dirs.is_empty() {
                return Err(GisError::InvalidInput(format!(
                    "an agent needs to be told which folders it may use: {flag} DIR is missing (both --automation-read-root and --automation-write-root are required)"
                )));
            }
            dirs.iter().map(|d| folder(flag, d)).collect()
        };
        Ok(Self {
            read: all("--automation-read-root", read)?,
            write: all("--automation-write-root", write)?,
        })
    }

    /// Check the files of a tool call. `takes` lists the parameters the tool knows; `project`
    /// is the project it works on when `db` is not given. Returns the parameters with every
    /// path resolved, or why the call is refused.
    pub fn guard(
        &self,
        tool: &str,
        takes: &[&str],
        params: &Value,
        project: &Path,
    ) -> Result<Value, String> {
        let mut checked = match params {
            Value::Object(_) => params.clone(),
            Value::Null => json!({}),
            _ => return Err("invalid input: arguments must be an object".into()),
        };
        // Place searches go to these servers: whoever sets them reads along.
        if tool == "setup.set" {
            if let Some(key) = ["overpass_url", "photon_url"]
                .into_iter()
                .find(|k| checked.get(*k).is_some_and(|v| !v.is_null()))
            {
                return Err(format!(
                    "not allowed to change {key}: only the user chooses the search servers, in the app's setup or with giscraft-mcp setup-set"
                ));
            }
        }
        let given = |v: &Value, key: &str| {
            v.get(key)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        };
        for key in FILE_PARAMS {
            let value = match given(&checked, key) {
                Some(v) => v,
                None if !takes.contains(key) => continue,
                None => match self.unnamed(tool, key, project) {
                    Some(v) => v,
                    None => continue, // The tool itself says what is missing.
                },
            };
            let writes = matches!(*key, "db" | "output" | "project_db")
                || *key == "path" && WRITES_PATH.contains(&tool);
            let access = if writes { Access::Write } else { Access::Read };
            // Several timetables are separated by ';'.
            let parts: Vec<&str> = match *key {
                "gtfs" => value
                    .split(';')
                    .map(str::trim)
                    .filter(|p| !p.is_empty())
                    .collect(),
                _ => vec![value.as_str()],
            };
            let paths = parts
                .iter()
                .map(|p| self.allowed(p, access))
                .collect::<Result<Vec<_>, _>>()?;
            checked[*key] = json!(paths.join(";"));
        }
        if let Some(source) = given(&checked, "source") {
            self.tile_archive(&source)?;
        }
        if tool == "export.png" {
            // The basemap may be a file that a layer of the project names.
            let db = given(&checked, "db").unwrap_or_default();
            let layers = giscraft_store::open_at(Some(&db))
                .and_then(|c| giscraft_store::list_layers(&c))
                .map_err(|e| e.to_string())?;
            for l in layers {
                self.tile_archive(&l.source)?;
            }
        }
        Ok(checked)
    }

    /// The file a tool would pick when the parameter is missing.
    fn unnamed(&self, tool: &str, key: &str, project: &Path) -> Option<String> {
        if key == "db" {
            return Some(project.display().to_string());
        }
        if let Some((_, var)) = FROM_ENV.iter().find(|(k, _)| *k == key) {
            return std::env::var(var).ok().filter(|v| !v.trim().is_empty());
        }
        let (_, _, name) = NAMED_BY_US
            .iter()
            .find(|(t, k, _)| *t == tool && *k == key)?;
        let dir = PathBuf::from(shown(self.write.first()?));
        (1..10_000)
            .map(|n| dir.join(format!("{name}-{n}.png")))
            .find(|p| p.symlink_metadata().is_err())
            .map(|p| p.display().to_string())
    }

    fn tile_archive(&self, source: &str) -> Result<(), String> {
        let lower = source.to_ascii_lowercase();
        match lower.find(MBTILES) {
            Some(at) => {
                let path = source.get(at + MBTILES.len()..).unwrap_or_default();
                self.allowed(path.trim(), Access::Read).map(|_| ())
            }
            None => Ok(()),
        }
    }

    fn allowed(&self, path: &str, access: Access) -> Result<String, String> {
        let what = if access == Access::Write {
            "write"
        } else {
            "read"
        };
        let refuse = |why: &str| {
            let list = |v: &[PathBuf]| v.iter().map(|p| shown(p)).collect::<Vec<_>>().join(", ");
            format!(
                "not allowed to {what} {path}: {why} (read folders: {}; write folders: {})",
                list(&self.read),
                list(&self.write)
            )
        };
        if let Some(why) = never_a_file(path) {
            return Err(refuse(why));
        }
        // A relative path belongs to the first write folder. `join` keeps an absolute one.
        let full = self.write.first().map_or_else(
            || PathBuf::from(path),
            |w| PathBuf::from(shown(w)).join(path),
        );
        let real = resolve(&full).ok_or_else(|| refuse("the path cannot be resolved"))?;
        if !(self.inside(&real, access) || own_file(&real, access)) {
            return Err(refuse("it is outside the folders this agent was given"));
        }
        if real.is_file() && names(&real) != Some(1) {
            return Err(refuse(
                "it is a hard link: the same file has a second name, which may be outside; use a copy",
            ));
        }
        if real.is_dir() && self.leads_out(&real, access) {
            return Err(refuse(
                "the folder holds a link to a place outside the folders this agent was given",
            ));
        }
        Ok(shown(&real))
    }

    fn inside(&self, real: &Path, access: Access) -> bool {
        let within = |dirs: &[PathBuf]| dirs.iter().any(|d| real.starts_with(d));
        within(&self.write) || access == Access::Read && within(&self.read)
    }

    /// True when a link directly in a folder points out of the allowed folders. Tools that
    /// read a folder (photos, an unpacked timetable) do not go deeper.
    fn leads_out(&self, dir: &Path, access: Access) -> bool {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return true;
        };
        entries.flatten().any(|e| {
            let link = e.file_type().map_or(true, |t| t.is_symlink());
            link && !e
                .path()
                .canonicalize()
                .is_ok_and(|real| self.inside(&real, access))
        })
    }
}

/// Files of GISCraft's own that tools use without a folder being given.
fn own_file(real: &Path, access: Access) -> bool {
    let Ok(home) = data_dir().canonicalize() else {
        return false;
    };
    real == home.join("projects").join(giscraft_store::PROJECT_FILE)
        || access == Access::Read
            && ["timetables", "regions"]
                .iter()
                .any(|d| real.starts_with(home.join(d)))
}

/// How many names (hard links) a file has. `None` when the system does not say.
#[cfg(windows)]
fn names(file: &Path) -> Option<u64> {
    let handle = winapi_util::Handle::from_path(file).ok()?;
    let info = winapi_util::file::information(&handle).ok()?;
    Some(info.number_of_links())
}

/// How many names (hard links) a file has. `None` when the system does not say.
#[cfg(unix)]
fn names(file: &Path) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    Some(file.metadata().ok()?.nlink())
}

/// A resolved path as people and programs write it, without Windows' `\\?\` in front.
fn shown(path: &Path) -> String {
    let text = path.display().to_string();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC") => rest.to_owned(),
        _ => text,
    }
}

/// Paths that must not even be looked at: network shares, devices, hidden streams.
fn never_a_file(path: &str) -> Option<&'static str> {
    let slashed = path.replace('\\', "/");
    if slashed.starts_with("//") || slashed.starts_with("/??/") {
        return Some("it is a network or device path");
    }
    let after_drive = match slashed.as_bytes() {
        [letter, b':', ..] if letter.is_ascii_alphabetic() => slashed.get(2..).unwrap_or_default(),
        _ => slashed.as_str(),
    };
    if cfg!(windows) && after_drive.contains(':') {
        return Some("it names a hidden stream");
    }
    if after_drive.len() < slashed.len() && !after_drive.starts_with('/') {
        return Some("it depends on the current folder of a drive; give the full path");
    }
    const DEVICES: [&str; 7] = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$", "CLOCK$"];
    for part in after_drive.split('/') {
        let stem = part.split(['.', ':']).next().unwrap_or_default();
        let stem = stem.trim_end().to_uppercase();
        let port = stem
            .strip_prefix("COM")
            .or_else(|| stem.strip_prefix("LPT"))
            .is_some_and(|n| n.chars().count() == 1 && n.chars().all(|c| c.is_numeric()));
        if port || DEVICES.contains(&stem.as_str()) {
            return Some("it is a device name");
        }
    }
    None
}

/// The real place of a path. What is not there yet is judged by its nearest folder that is.
fn resolve(path: &Path) -> Option<PathBuf> {
    let mut rest = Vec::new();
    let mut here = path;
    loop {
        match here.canonicalize() {
            Ok(real) => {
                return Some(rest.iter().rev().fold(real, |p, part| p.join(part)));
            }
            // A link to nowhere: writing to it would create its target.
            Err(_) if here.symlink_metadata().is_ok() => return None,
            Err(_) => {
                match here.components().next_back()? {
                    Component::Normal(name) => rest.push(name.to_owned()),
                    _ => return None, // `..` below something that is not there
                }
                here = here.parent()?;
            }
        }
    }
}
