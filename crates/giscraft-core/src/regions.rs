//! Map data for offline routes: OpenStreetMap extracts of regions, made and
//! served by Geofabrik (download.geofabrik.de, data under the ODbL). Nothing
//! is fetched before the user has seen the size and said yes.
use crate::error::GisError;
use crate::feeds;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Who serves the files; shown before a download.
pub const SOURCE: &str = "download.geofabrik.de";
/// Downloads larger than this are refused.
const MAX_BYTES: u64 = 3_000_000_000;

/// One extract. The box (west, south, east, north) is rough: it only picks
/// the first suggestion.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Region {
    pub name: &'static str,
    path: &'static str,
    area: (f64, f64, f64, f64),
}

const fn r(name: &'static str, path: &'static str, w: f64, s: f64, e: f64, n: f64) -> Region {
    Region {
        name,
        path,
        area: (w, s, e, n),
    }
}

/// Every link answered on 2026-12-26.
#[rustfmt::skip]
pub const REGIONS: &[Region] = &[
    r("Australia", "australia-oceania/australia", 112.9, -43.7, 153.7, -10.6),
    r("Austria", "europe/austria", 9.5, 46.3, 17.2, 49.1),
    r("Belgium", "europe/belgium", 2.5, 49.5, 6.4, 51.6),
    r("Bulgaria", "europe/bulgaria", 22.3, 41.2, 28.7, 44.3),
    r("Canada: British Columbia", "north-america/canada/british-columbia", -139.1, 48.2, -114.0, 60.0),
    r("Canada: Ontario", "north-america/canada/ontario", -95.2, 41.6, -74.3, 56.9),
    r("Canada: Quebec", "north-america/canada/quebec", -79.8, 44.9, -57.1, 62.6),
    r("Croatia", "europe/croatia", 13.4, 42.3, 19.5, 46.6),
    r("Czech Republic", "europe/czech-republic", 12.0, 48.5, 18.9, 51.1),
    r("Denmark", "europe/denmark", 8.0, 54.5, 15.2, 57.8),
    r("Estonia", "europe/estonia", 21.7, 57.5, 28.2, 59.8),
    r("Finland", "europe/finland", 19.4, 59.7, 31.6, 70.1),
    r("France: Alsace", "europe/france/alsace", 6.8, 47.4, 8.3, 49.1),
    r("France: Paris region", "europe/france/ile-de-france", 1.4, 48.1, 3.6, 49.3),
    r("France: Provence and Riviera", "europe/france/provence-alpes-cote-d-azur", 4.2, 42.9, 7.8, 45.2),
    r("Germany: Baden-Wuerttemberg", "europe/germany/baden-wuerttemberg", 7.5, 47.5, 10.5, 49.8),
    r("Germany: Bavaria", "europe/germany/bayern", 8.9, 47.2, 13.9, 50.6),
    r("Germany: Berlin", "europe/germany/berlin", 13.0, 52.3, 13.8, 52.7),
    r("Germany: Brandenburg", "europe/germany/brandenburg", 11.2, 51.3, 14.8, 53.6),
    r("Germany: Bremen", "europe/germany/bremen", 8.4, 53.0, 9.0, 53.7),
    r("Germany: Hamburg", "europe/germany/hamburg", 9.7, 53.3, 10.4, 53.8),
    r("Germany: Hesse", "europe/germany/hessen", 7.7, 49.3, 10.3, 51.7),
    r("Germany: Lower Saxony", "europe/germany/niedersachsen", 6.6, 51.2, 11.6, 53.9),
    r("Germany: Mecklenburg-Vorpommern", "europe/germany/mecklenburg-vorpommern", 10.5, 53.1, 14.5, 54.7),
    r("Germany: North Rhine-Westphalia", "europe/germany/nordrhein-westfalen", 5.8, 50.3, 9.5, 52.6),
    r("Germany: Rhineland-Palatinate", "europe/germany/rheinland-pfalz", 6.1, 48.9, 8.6, 51.0),
    r("Germany: Saarland", "europe/germany/saarland", 6.3, 49.1, 7.5, 49.7),
    r("Germany: Saxony", "europe/germany/sachsen", 11.8, 50.1, 15.1, 51.7),
    r("Germany: Saxony-Anhalt", "europe/germany/sachsen-anhalt", 10.5, 50.9, 13.2, 53.1),
    r("Germany: Schleswig-Holstein", "europe/germany/schleswig-holstein", 7.8, 53.3, 11.4, 55.1),
    r("Germany: Thuringia", "europe/germany/thueringen", 9.8, 50.2, 12.7, 51.7),
    r("Greece", "europe/greece", 19.3, 34.7, 29.7, 41.8),
    r("Hungary", "europe/hungary", 16.1, 45.7, 22.9, 48.6),
    r("Iceland", "europe/iceland", -24.6, 63.2, -13.4, 66.6),
    r("Ireland", "europe/ireland-and-northern-ireland", -10.7, 51.3, -5.4, 55.5),
    r("Italy: Centre", "europe/italy/centro", 9.6, 41.2, 14.1, 44.5),
    r("Italy: Islands", "europe/italy/isole", 8.1, 35.4, 15.7, 41.4),
    r("Italy: North-East", "europe/italy/nord-est", 9.1, 43.7, 14.0, 47.1),
    r("Italy: North-West", "europe/italy/nord-ovest", 6.6, 43.7, 11.5, 46.7),
    r("Italy: South", "europe/italy/sud", 13.0, 37.9, 18.6, 42.9),
    r("Japan: Kansai (Kyoto, Osaka)", "asia/japan/kansai", 134.2, 33.4, 136.9, 35.8),
    r("Japan: Kanto (Tokyo)", "asia/japan/kanto", 138.4, 34.8, 140.9, 37.2),
    r("Latvia", "europe/latvia", 20.9, 55.6, 28.3, 58.1),
    r("Liechtenstein", "europe/liechtenstein", 9.47, 47.04, 9.64, 47.28),
    r("Lithuania", "europe/lithuania", 20.9, 53.9, 26.9, 56.5),
    r("Luxembourg", "europe/luxembourg", 5.7, 49.4, 6.6, 50.2),
    r("Malaysia, Singapore, Brunei", "asia/malaysia-singapore-brunei", 99.6, 0.8, 119.3, 7.4),
    r("Monaco", "europe/monaco", 7.40, 43.72, 7.44, 43.76),
    r("Netherlands", "europe/netherlands", 3.3, 50.7, 7.3, 53.6),
    r("New Zealand", "australia-oceania/new-zealand", 166.3, -47.4, 178.7, -34.3),
    r("Norway", "europe/norway", 4.4, 57.9, 31.2, 71.3),
    r("Poland", "europe/poland", 14.1, 49.0, 24.2, 54.9),
    r("Portugal", "europe/portugal", -9.6, 36.9, -6.1, 42.2),
    r("Romania", "europe/romania", 20.2, 43.6, 29.8, 48.3),
    r("Serbia", "europe/serbia", 18.8, 42.2, 23.1, 46.2),
    r("Slovakia", "europe/slovakia", 16.8, 47.7, 22.6, 49.7),
    r("Slovenia", "europe/slovenia", 13.3, 45.4, 16.7, 46.9),
    r("South Korea", "asia/south-korea", 125.8, 33.1, 129.7, 38.7),
    r("Spain: Andalusia", "europe/spain/andalucia", -7.6, 35.9, -1.6, 38.8),
    r("Spain: Catalonia", "europe/spain/cataluna", 0.1, 40.5, 3.4, 42.9),
    r("Spain: Madrid", "europe/spain/madrid", -4.6, 39.8, -3.0, 41.2),
    r("Sweden", "europe/sweden", 11.0, 55.3, 24.2, 69.1),
    r("Switzerland", "europe/switzerland", 5.9, 45.8, 10.5, 47.9),
    r("Taiwan", "asia/taiwan", 119.9, 21.8, 122.1, 25.4),
    r("UK: England", "europe/united-kingdom/england", -6.5, 49.8, 1.8, 55.9),
    r("UK: London", "europe/united-kingdom/england/greater-london", -0.52, 51.28, 0.34, 51.70),
    r("UK: Scotland", "europe/united-kingdom/scotland", -8.7, 54.6, -0.7, 60.9),
    r("UK: Wales", "europe/united-kingdom/wales", -5.4, 51.3, -2.6, 53.5),
    r("USA: Illinois", "north-america/us/illinois", -91.5, 36.9, -87.0, 42.5),
    r("USA: Massachusetts", "north-america/us/massachusetts", -73.6, 41.2, -69.9, 42.9),
    r("USA: New York", "north-america/us/new-york", -79.8, 40.4, -71.8, 45.1),
    r("USA: Northern California", "north-america/us/california/norcal", -124.5, 36.0, -118.0, 42.1),
    r("USA: Southern California", "north-america/us/california/socal", -122.0, 32.5, -114.1, 36.0),
    r("USA: Washington", "north-america/us/washington", -124.9, 45.5, -116.9, 49.1),
];

/// The likeliest region around a place, as an index into [`REGIONS`]. Boxes of
/// neighbours overlap, so a place near the middle of a small one wins.
pub fn suggest(lng: f64, lat: f64) -> Option<usize> {
    let far = |r: &Region| {
        let (w, s, e, n) = r.area;
        let x = (2.0 * lng - w - e).abs() / (e - w);
        let y = (2.0 * lat - s - n).abs() / (n - s);
        x.max(y) * ((e - w) * (n - s)).sqrt()
    };
    REGIONS
        .iter()
        .enumerate()
        .filter(|(_, r)| {
            let (w, s, e, n) = r.area;
            (w..=e).contains(&lng) && (s..=n).contains(&lat)
        })
        .min_by(|a, b| far(a.1).total_cmp(&far(b.1)))
        .map(|(i, _)| i)
}

/// Folder of downloaded map data.
pub fn folder() -> PathBuf {
    crate::setup::data_dir().join("regions")
}

impl Region {
    pub fn url(&self) -> String {
        format!("https://{SOURCE}/{}-latest.osm.pbf", self.path)
    }

    /// Where the download is kept.
    pub fn file(&self) -> PathBuf {
        let name = self.path.rsplit('/').next().unwrap_or(self.path);
        folder().join(format!("{name}-latest.osm.pbf"))
    }

    /// Bytes to download, asked from the server (headers only).
    pub fn size(&self) -> Result<u64, GisError> {
        let web = |e: reqwest::Error| GisError::Offline(format!("{}: {e}", self.name));
        let resp = feeds::client(Duration::from_secs(20))?
            .head(self.url())
            .send()
            .and_then(reqwest::blocking::Response::error_for_status)
            .map_err(web)?;
        resp.headers()
            .get(reqwest::header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok()?.parse().ok())
            .ok_or_else(|| GisError::Offline(format!("{}: size unknown", self.name)))
    }

    /// Download into [`folder`]. `go_on` gets the bytes so far and stops the
    /// download by returning false.
    pub fn download(&self, go_on: impl Fn(u64) -> bool) -> Result<PathBuf, GisError> {
        feeds::fetch(
            &feeds::Wanted {
                url: &self.url(),
                label: self.name,
                target: self.file(),
                max_bytes: MAX_BYTES,
                timeout: Duration::from_secs(6 * 3600),
            },
            |n, _| go_on(n),
            check,
        )
    }
}

/// Is this an OpenStreetMap extract (and not an error page)?
pub fn check(path: &Path) -> Result<(), String> {
    let mut head = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(64).read_to_end(&mut head))
        .map_err(|e| e.to_string())?;
    if head.windows(9).any(|w| w == b"OSMHeader") {
        Ok(())
    } else {
        Err("the link does not lead to map data".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_region_around_a_place_is_suggested() {
        let at = |lng, lat| {
            suggest(lng, lat)
                .and_then(|i| REGIONS.get(i))
                .map(|r| r.name)
        };
        assert_eq!(at(16.37, 48.21), Some("Austria"));
        assert_eq!(at(13.40, 52.52), Some("Germany: Berlin"));
        assert_eq!(at(-0.12, 51.50), Some("UK: London"));
        assert_eq!(at(-30.0, 0.0), None);
    }

    #[test]
    fn an_error_page_is_not_map_data() {
        let p = std::env::temp_dir().join(format!("gis-region-{}", std::process::id()));
        assert!(std::fs::write(&p, "<html>moved</html>").is_ok());
        assert!(check(&p).is_err());
        assert!(std::fs::write(&p, b"\x00\x00\x00\x0d\x0a\x09OSMHeader\x18\x01").is_ok());
        assert!(check(&p).is_ok());
        let _ = std::fs::remove_file(&p);
    }
}
