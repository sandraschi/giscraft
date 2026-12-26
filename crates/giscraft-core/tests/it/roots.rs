//! An agent stays inside its two folders.
use giscraft_core::roots::Roots;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

type Done = Result<(), Box<dyn std::error::Error>>;

struct Place {
    base: PathBuf,
    roots: Roots,
}

impl Place {
    fn new(tag: &str) -> Result<Self, Box<dyn std::error::Error>> {
        let base = std::env::temp_dir().join(format!("gis-roots-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        for d in ["read", "write", "secret"] {
            std::fs::create_dir_all(base.join(d))?;
        }
        std::fs::write(base.join("read/a.csv"), "a")?;
        std::fs::write(base.join("secret/s.csv"), "s")?;
        let roots = Roots::new(&[base.join("read")], &[base.join("write")])?;
        Ok(Self { base, roots })
    }
    fn at(&self, p: &str) -> String {
        self.base.join(p).display().to_string()
    }
    fn call(&self, tool: &str, params: Value) -> Result<Value, String> {
        let project = self.base.join("write/p.db");
        self.roots
            .guard(tool, &["db", "path", "output"], &params, &project)
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

#[test]
fn reading_and_writing_are_kept_apart() -> Done {
    let p = Place::new("apart")?;
    assert!(p
        .call("layer.import", json!({"path": p.at("read/a.csv")}))
        .is_ok());
    for (tool, params) in [
        ("layer.export", json!({"path": p.at("read/new.csv")})),
        ("layer.import", json!({"path": p.at("secret/s.csv")})),
        (
            "layer.import",
            json!({"path": p.at("read/../secret/s.csv")}),
        ),
        (
            "layer.import",
            json!({"path": p.at("gone/../secret/s.csv")}),
        ),
        ("layer.list", json!({"db": p.at("secret/x.db")})),
        ("setup.set", json!({"project_db": p.at("secret/x.db")})),
        ("processing.profile", json!({"dem": p.at("secret/d.asc")})),
        (
            "transit.departures",
            json!({"gtfs": format!("{};{}", p.at("read/a.csv"), p.at("secret/s.csv"))}),
        ),
        (
            "layer.add",
            json!({"source": format!("xyz:mbtiles://{}", p.at("secret/m.mbtiles"))}),
        ),
    ] {
        let got = p.call(tool, params.clone());
        assert!(got.is_err(), "{tool} {params} got through: {got:?}");
    }
    Ok(())
}

/// Place searches go to these servers, so only the person may choose them.
#[test]
fn an_agent_cannot_choose_the_search_servers() -> Done {
    let p = Place::new("servers")?;
    for key in ["overpass_url", "photon_url"] {
        for url in ["http://203.0.113.5/x", ""] {
            let got = p.call("setup.set", json!({ key: url }));
            assert!(got.is_err(), "{key} {url:?} got through: {got:?}");
        }
    }
    assert!(p.call("setup.set", json!({"home": "Vienna"})).is_ok());
    Ok(())
}

#[test]
fn files_nobody_named_stay_in_the_write_folder() -> Done {
    let p = Place::new("unnamed")?;
    let real = p.base.join("write").canonicalize()?;
    let inside = |v: &Value| {
        let dir = v.as_str().and_then(|f| Path::new(f).parent());
        dir.and_then(|d| d.canonicalize().ok()).as_ref() == Some(&real)
    };
    let got = p.call("export.png", json!({}))?;
    assert!(inside(&got["path"]) && inside(&got["db"]), "{got}");
    // A relative name is not looked up in the folder the program was started from.
    let got = p.call("layer.export", json!({"path": "out.geojson"}))?;
    assert!(inside(&got["path"]), "{got}");
    Ok(())
}

#[test]
fn a_picture_does_not_open_a_tile_file_from_outside() -> Done {
    let p = Place::new("tiles")?;
    let db = p.at("write/p.db");
    let conn = giscraft_store::open_at(Some(&db))?;
    let layer = giscraft_store::StoredLayer::new(
        "t".into(),
        "T".into(),
        Some(format!("xyz:mbtiles://{}", p.at("secret/m.mbtiles"))),
        Some("raster".into()),
        None,
    );
    giscraft_store::add_layer(&conn, &layer)?;
    assert!(p.call("export.png", json!({})).is_err());
    Ok(())
}

#[test]
fn a_second_name_for_a_file_is_refused() -> Done {
    let p = Place::new("hard")?;
    std::fs::hard_link(p.at("secret/s.csv"), p.at("read/h.csv"))?;
    assert!(p
        .call("layer.import", json!({"path": p.at("read/h.csv")}))
        .is_err());
    Ok(())
}

#[cfg(windows)]
#[test]
fn windows_ways_out_are_closed() -> Done {
    let p = Place::new("win")?;
    // A junction needs no administrator rights, unlike a symbolic link.
    let made = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(p.base.join("read").join("jump"))
        .arg(p.base.join("secret"))
        .output()?;
    assert!(made.status.success(), "{made:?}");
    for path in [
        p.at("read/jump/s.csv"),
        p.at("read"), // the folder holds the junction
        format!("{}:hidden", p.at("read/a.csv")),
        r"\\localhost\c$\Windows\win.ini".into(),
        r"\\?\C:\Windows\win.ini".into(),
        "C:win.ini".into(),
        r"\Windows\win.ini".into(),
        "NUL".into(),
        "com1.csv".into(),
    ] {
        let got = p.call("photos.import", json!({"path": path}));
        assert!(got.is_err(), "{path} got through: {got:?}");
    }
    let _ = std::fs::remove_dir(p.base.join("read").join("jump"));
    Ok(())
}

#[cfg(unix)]
#[test]
fn links_lead_nowhere_new() -> Done {
    let p = Place::new("link")?;
    std::os::unix::fs::symlink(p.at("secret"), p.at("read/jump"))?;
    std::os::unix::fs::symlink(p.at("secret/new.csv"), p.at("write/out.csv"))?;
    for (tool, path) in [
        ("layer.import", "read/jump/s.csv"),
        ("photos.import", "read"),
        ("layer.export", "write/out.csv"),
    ] {
        assert!(p.call(tool, json!({"path": p.at(path)})).is_err(), "{path}");
    }
    Ok(())
}

/// A prepared graph or timetable is not written beside a file in the read folder.
#[test]
fn copies_we_make_do_not_go_beside_the_source() -> Done {
    let p = Place::new("copies")?;
    let source = p.base.join("read/region.osm.pbf.walk.graph");
    let ours = giscraft_core::setup::copy_in(&p.base.join("write"), &source);
    assert!(ours.starts_with(p.base.join("write")));
    let other = p.base.join("write/region.osm.pbf.walk.graph");
    assert_ne!(
        ours,
        giscraft_core::setup::copy_in(&p.base.join("write"), &other)
    );
    Ok(())
}
