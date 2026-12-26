//! Where the project file lives. App, command line and MCP server use the same
//! one, whatever folder they are started from. Up to 0.6.3 it was
//! `giscraft.db` in the start folder, so every folder had its own project;
//! such files are found and named, never moved or changed.
use std::path::{Path, PathBuf};

/// Name of the project file, in the old place and in the new one.
pub const PROJECT_FILE: &str = "giscraft.db";

/// App data folder: `$GISCRAFT_HOME`, else `%LOCALAPPDATA%\giscraft`, else
/// `$HOME/.giscraft`, else `./.giscraft`.
pub fn data_dir() -> PathBuf {
    data_dir_from(|v| std::env::var(v).ok())
}

fn data_dir_from(var: impl Fn(&str) -> Option<String>) -> PathBuf {
    for (name, sub) in [
        ("GISCRAFT_HOME", ""),
        ("LOCALAPPDATA", "giscraft"),
        ("HOME", ".giscraft"),
    ] {
        if let Some(v) = var(name).filter(|v| !v.trim().is_empty()) {
            let base = PathBuf::from(v.trim());
            return if sub.is_empty() { base } else { base.join(sub) };
        }
    }
    PathBuf::from(".giscraft")
}

/// The project used when none is named: `projects/giscraft.db` in the app
/// data folder.
fn standard_project(var: impl Fn(&str) -> Option<String>) -> PathBuf {
    data_dir_from(var).join("projects").join(PROJECT_FILE)
}

/// Project in use: `$GISCRAFT_DB`, else the standard one.
pub fn default_db_path() -> PathBuf {
    default_from(|v| std::env::var(v).ok())
}

fn default_from(var: impl Fn(&str) -> Option<String>) -> PathBuf {
    match var("GISCRAFT_DB").filter(|v| !v.trim().is_empty()) {
        Some(v) => PathBuf::from(v.trim()),
        None => standard_project(var),
    }
}

/// Create the folder of the standard project. Folders the user names are not
/// created: a typing error should be an error.
pub(crate) fn make_room(path: &Path) -> std::io::Result<()> {
    make_room_for(path, &standard_project(|v| std::env::var(v).ok()))
}

fn make_room_for(path: &Path, standard: &Path) -> std::io::Result<()> {
    if resolved(path) == resolved(standard) {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
    }
    Ok(())
}

/// The real name of a path whose last folders may not exist yet.
fn resolved(path: &Path) -> PathBuf {
    path.ancestors()
        .find_map(|there| {
            let real = std::fs::canonicalize(there).ok()?;
            Some(real.join(path.strip_prefix(there).ok()?))
        })
        .unwrap_or_else(|| path.to_path_buf())
}

/// Projects of 0.6.3 and older in the start folder and beside the program.
/// Empty when the project in use was named by the user or is one of them.
pub fn old_projects() -> Vec<PathBuf> {
    let active = default_db_path();
    if active != standard_project(|v| std::env::var(v).ok()) {
        return Vec::new();
    }
    let exe = std::env::current_exe().ok();
    let folders = [
        std::env::current_dir().ok(),
        exe.as_deref().and_then(Path::parent).map(Path::to_path_buf),
    ];
    old_projects_in(folders.into_iter().flatten(), &active)
}

fn old_projects_in(folders: impl Iterator<Item = PathBuf>, active: &Path) -> Vec<PathBuf> {
    let real = |p: &Path| std::fs::canonicalize(p).ok();
    let mut seen: Vec<PathBuf> = real(active).into_iter().collect();
    let mut found = Vec::new();
    for f in folders.map(|d| d.join(PROJECT_FILE)) {
        let Some(id) = real(&f) else { continue };
        if !seen.contains(&id) && holds_layers(&f) {
            seen.push(id);
            found.push(f);
        }
    }
    found
}

/// True for a GISCraft project with at least one layer that is not the
/// basemap every project starts with. Opens the file read-only.
fn holds_layers(path: &Path) -> bool {
    let flags =
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
    crate::Connection::open_with_flags(path, flags)
        .and_then(|c| {
            c.query_row(
                "SELECT count(*) FROM layers WHERE geom_type <> 'raster'",
                [],
                |r| r.get::<_, i64>(0),
            )
        })
        .is_ok_and(|n| n > 0)
}

/// What to tell somebody whose earlier project is not the one in use.
pub fn old_project_note(old: &Path) -> String {
    format!(
        "an earlier project is in {old}. It was not changed. GISCraft now keeps its project in {new}; to work on the earlier one, open that file in the app or pass --db \"{old}\"",
        old = old.display(),
        new = default_db_path().display()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{add_layer, open_at, StoredLayer};

    fn vars<'a>(v: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        |name| {
            v.iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| v.to_string())
        }
    }

    #[test]
    fn the_standard_project_does_not_depend_on_the_start_folder() {
        let p = default_from(vars(&[("LOCALAPPDATA", "C:/Users/x/AppData/Local")]));
        assert!(p.starts_with("C:/Users/x/AppData/Local/giscraft"), "{p:?}");
        assert!(p.ends_with(PROJECT_FILE));
        let own = [("LOCALAPPDATA", "C:/l"), ("GISCRAFT_DB", " D:/maps/a.db ")];
        assert_eq!(default_from(vars(&own)), PathBuf::from("D:/maps/a.db"));
        assert_ne!(default_db_path(), PathBuf::from(PROJECT_FILE));
    }

    /// An agent's paths arrive resolved: `RUNNER~1` as `runneradmin`, on macOS
    /// `/var` as `/private/var`. It is still the same project.
    #[test]
    fn the_project_folder_is_made_under_either_spelling() {
        let root = std::env::temp_dir().join(format!("gis-room-{}", std::process::id()));
        assert!(std::fs::create_dir_all(root.join("other")).is_ok());
        let standard = root.join("other/../home/projects").join(PROJECT_FILE);
        let resolved = std::fs::canonicalize(&root).map(|r| r.join("home/projects"));
        assert!(resolved.is_ok());
        if let Ok(dir) = resolved {
            assert!(make_room_for(&dir.join(PROJECT_FILE), &standard).is_ok());
            assert!(dir.is_dir(), "{dir:?} was not made");
            let typo = root.join("hoem/projects");
            assert!(make_room_for(&typo.join(PROJECT_FILE), &standard).is_ok());
            assert!(!typo.exists(), "a folder nobody meant was made");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn earlier_projects_are_found_and_left_alone() {
        let root = std::env::temp_dir().join(format!("gis-old-{}", std::process::id()));
        let (work, empty, new) = (root.join("work"), root.join("empty"), root.join("new"));
        for d in [&work, &empty, &new] {
            assert!(std::fs::create_dir_all(d).is_ok());
        }
        let db = |d: &Path| d.join(PROJECT_FILE);
        let add = |d: &Path, id: &str, kind: &str| {
            let layer = StoredLayer::new(id.into(), id.into(), None, Some(kind.to_string()), None);
            let made = open_at(Some(&db(d).to_string_lossy())).and_then(|c| add_layer(&c, &layer));
            assert!(made.is_ok(), "{made:?}");
        };
        add(&work, "cafes", "point");
        add(&empty, "osm-basemap", "raster");
        add(&new, "other", "point");
        let before = std::fs::read(db(&work)).ok();
        let folders = || {
            [&work, &empty, &new, &work, &root]
                .map(|p| p.clone())
                .into_iter()
        };
        assert_eq!(old_projects_in(folders(), &db(&new)), [db(&work)]);
        assert_eq!(std::fs::read(db(&work)).ok(), before);
        let _ = std::fs::remove_dir_all(&root);
    }
}
