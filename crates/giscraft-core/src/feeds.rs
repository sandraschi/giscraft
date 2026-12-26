//! Where timetables come from: a short built-in list, longer when the fleet's
//! gtfs-mcp runs on this computer (its curated sources), and the download
//! into the app's data folder.
use crate::error::GisError;
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::time::Duration;

/// gtfs-mcp's address; `GISCRAFT_GTFS_MCP_URL` overrides it.
const GTFS_MCP: &str = "http://127.0.0.1:10913";
/// Downloads larger than this are refused.
const MAX_BYTES: u64 = 1_500_000_000;

/// A public timetable.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Source {
    pub id: String,
    pub city: String,
    #[serde(default)]
    pub country: String,
    #[serde(default)]
    pub agency: String,
    pub url: String,
    /// Known to work; others are community links that may have moved.
    #[serde(default)]
    pub verified: bool,
    #[serde(default)]
    pub needs_key: bool,
}

/// The sources that need nothing else.
pub fn builtin() -> Vec<Source> {
    [
        (
            "vienna",
            "Vienna",
            "Austria",
            "Wiener Linien",
            "https://www.wienerlinien.at/ogd_realtime/doku/ogd/gtfs/gtfs.zip",
        ),
        (
            "tokyo-toei-train",
            "Tokyo",
            "Japan",
            "Toei (train)",
            "https://api-public.odpt.org/api/v4/files/Toei/data/Toei-Train-GTFS.zip",
        ),
        (
            "tokyo-toei-bus",
            "Tokyo",
            "Japan",
            "Toei (bus)",
            "https://api-public.odpt.org/api/v4/files/Toei/data/ToeiBus-GTFS.zip",
        ),
    ]
    .into_iter()
    .map(|(id, city, country, agency, url)| Source {
        id: id.to_string(),
        city: city.to_string(),
        country: country.to_string(),
        agency: agency.to_string(),
        url: url.to_string(),
        verified: true,
        needs_key: false,
    })
    .collect()
}

/// Add what gtfs-mcp knows; the built-in entries win.
fn merge(mut mine: Vec<Source>, more: Vec<Source>) -> Vec<Source> {
    for s in more {
        let web = s.url.starts_with("https://") || s.url.starts_with("http://");
        let known = mine.iter().any(|m| m.id == s.id || m.url == s.url);
        if web && !s.needs_key && !known && !file_name(&s.id).is_empty() {
            mine.push(s);
        }
    }
    mine
}

/// All sources, asking gtfs-mcp briefly. The flag tells whether it answered.
/// Call it from a worker thread.
pub fn sources() -> (Vec<Source>, bool) {
    let base = std::env::var("GISCRAFT_GTFS_MCP_URL")
        .ok()
        .filter(|u| !u.trim().is_empty())
        .unwrap_or_else(|| GTFS_MCP.to_string());
    let more = client(Duration::from_secs(2))
        .ok()
        .and_then(|c| {
            c.get(format!("{}/v1/presets", base.trim().trim_end_matches('/')))
                .send()
                .ok()
        })
        .filter(|r| r.status().is_success())
        .and_then(|r| r.json::<Vec<Source>>().ok());
    let answered = more.is_some();
    (merge(builtin(), more.unwrap_or_default()), answered)
}

pub(crate) fn client(timeout: Duration) -> Result<reqwest::blocking::Client, GisError> {
    reqwest::blocking::Client::builder()
        .timeout(timeout)
        .connect_timeout(Duration::from_secs(10))
        .user_agent(crate::overpass::USER_AGENT)
        .build()
        .map_err(|e| GisError::Offline(format!("http client: {e}")))
}

/// The id as a safe file name.
fn file_name(id: &str) -> String {
    id.chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(60)
        .collect()
}

/// Folder of downloaded timetables.
pub fn folder() -> PathBuf {
    crate::setup::data_dir().join("timetables")
}

/// Download `s` into `folder()`, replacing an older copy only when the new
/// one is complete and looks like a timetable. `progress` gets the bytes so
/// far and, when known, the total.
pub fn download(s: &Source, progress: impl Fn(u64, Option<u64>)) -> Result<PathBuf, GisError> {
    let wanted = Wanted {
        url: &s.url,
        label: &s.city,
        target: folder().join(format!("{}.zip", file_name(&s.id))),
        max_bytes: MAX_BYTES,
        timeout: Duration::from_secs(900),
    };
    fetch(
        &wanted,
        |done, total| {
            progress(done, total);
            true
        },
        check,
    )
}

/// A file to download.
pub(crate) struct Wanted<'a> {
    pub url: &'a str,
    /// Named in error messages.
    pub label: &'a str,
    pub target: PathBuf,
    pub max_bytes: u64,
    pub timeout: Duration,
}

/// Download to `target`, replacing an older copy only when the new one is
/// complete and passes `check`. `go_on` gets the bytes so far and the total
/// when known, and stops the download by returning false.
pub(crate) fn fetch(
    want: &Wanted<'_>,
    go_on: impl Fn(u64, Option<u64>) -> bool,
    check: impl Fn(&std::path::Path) -> Result<(), String>,
) -> Result<PathBuf, GisError> {
    let label = want.label;
    let io = |e: std::io::Error| GisError::Offline(format!("{label}: {e}"));
    let web = |e: reqwest::Error| GisError::Offline(format!("{label}: {e}"));
    if let Some(dir) = want.target.parent() {
        std::fs::create_dir_all(dir).map_err(io)?;
    }
    let mut part = want.target.clone().into_os_string();
    part.push(".part");
    let part = PathBuf::from(part);
    let mut resp = client(want.timeout)?
        .get(want.url)
        .send()
        .and_then(reqwest::blocking::Response::error_for_status)
        .map_err(web)?;
    let total = resp.content_length().filter(|n| *n > 0);
    let result = (|| {
        let mut out = std::fs::File::create(&part).map_err(io)?;
        let mut buf = vec![0u8; 256 * 1024];
        let mut done = 0u64;
        loop {
            let n = resp.read(&mut buf).map_err(io)?;
            if n == 0 {
                break;
            }
            out.write_all(buf.get(..n).unwrap_or_default())
                .map_err(io)?;
            done += n as u64;
            if done > want.max_bytes {
                return Err(GisError::InvalidInput(format!(
                    "{label}: larger than {} MB, stopped",
                    want.max_bytes / 1_000_000
                )));
            }
            if !go_on(done, total) {
                return Err(GisError::InvalidInput(format!("{label}: stopped")));
            }
        }
        if total.is_some_and(|t| t != done) {
            return Err(GisError::Offline(format!(
                "{label}: the download broke off"
            )));
        }
        out.sync_all().map_err(io)?;
        check(&part).map_err(|e| GisError::InvalidInput(format!("{label}: {e}")))
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    std::fs::rename(&part, &want.target).map_err(io)?;
    Ok(want.target.clone())
}
/// Is this a GTFS zip (and not an error page)?
fn check(path: &std::path::Path) -> Result<(), String> {
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let z = zip::ZipArchive::new(f)
        .map_err(|_| "the link does not lead to a timetable (no zip file)".to_string())?;
    let has = |n: &str| {
        z.file_names()
            .any(|f| f.rsplit('/').next().is_some_and(|f| f == n))
    };
    if has("stops.txt") && has("trips.txt") && has("stop_times.txt") {
        Ok(())
    } else {
        Err("the zip file is not a GTFS timetable".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn src(id: &str, url: &str, needs_key: bool) -> Source {
        Source {
            id: id.to_string(),
            city: id.to_string(),
            country: String::new(),
            agency: String::new(),
            url: url.to_string(),
            verified: false,
            needs_key,
        }
    }

    /// A tiny server on this computer: nothing is asked from the internet.
    #[test]
    fn a_stopped_or_wrong_download_keeps_the_old_file() {
        let Ok(listener) = std::net::TcpListener::bind("127.0.0.1:0") else {
            return;
        };
        let port = listener.local_addr().map(|a| a.port()).unwrap_or_default();
        std::thread::spawn(move || {
            for mut s in listener.incoming().flatten() {
                let _ = s.read(&mut [0u8; 2048]);
                let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nnew");
            }
        });
        let target = std::env::temp_dir().join(format!("giscraft-fetch-{}", std::process::id()));
        assert!(std::fs::write(&target, "old").is_ok());
        let url = format!("http://127.0.0.1:{port}/x");
        let run = |go_on: bool, good: bool| {
            let want = Wanted {
                url: &url,
                label: "x",
                target: target.clone(),
                max_bytes: 10,
                timeout: Duration::from_secs(20),
            };
            let check = |_: &std::path::Path| good.then_some(()).ok_or("wrong".to_string());
            let done = fetch(&want, |_, _| go_on, check).is_ok();
            (done, std::fs::read_to_string(&target).unwrap_or_default())
        };
        assert_eq!(run(false, true), (false, "old".to_string()));
        assert_eq!(run(true, false), (false, "old".to_string()));
        assert_eq!(run(true, true), (true, "new".to_string()));
        let _ = std::fs::remove_file(&target);
    }
    #[test]
    fn more_sources_join_without_replacing_ours() {
        let more = vec![
            src("vienna", "https://example.org/other.zip", false),
            src("linz", "https://example.org/linz.zip", false),
            src("paid", "https://example.org/paid.zip", true),
            src("odd", "file:///c:/secret.zip", false),
            src("../..", "https://example.org/x.zip", false),
        ];
        let all = merge(builtin(), more);
        let ids: Vec<&str> = all.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(
            ids,
            ["vienna", "tokyo-toei-train", "tokyo-toei-bus", "linz"]
        );
        assert!(all[0].url.contains("wienerlinien.at"));
    }

    #[test]
    fn gtfs_mcp_presets_are_understood() {
        let json = r#"[{"id":"graz","city":"Graz","country":"Austria","region":"Austria","agency":"Holding Graz","url":"https://example.org/g.zip","timezone":"Europe/Vienna","language":"de","license_url":"https://example.org","verified":false,"needs_key":false,"notes":"n"}]"#;
        let s: Vec<Source> = serde_json::from_str(json).unwrap_or_default();
        assert_eq!(s.first().map(|s| s.agency.as_str()), Some("Holding Graz"));
    }

    #[test]
    fn an_error_page_is_not_a_timetable() {
        let p = std::env::temp_dir().join(format!("giscraft-feed-{}.zip", std::process::id()));
        let _ = std::fs::write(&p, "<html>moved</html>");
        assert!(check(&p).is_err_and(|e| e.contains("does not lead to a timetable")));
        let _ = std::fs::remove_file(&p);
    }
}
