//! Where am I? A position fix from the device, typed in, or set on the map.
//!
//! `device_fix` asks the operating system's location service:
//! - Windows (desktop, laptop, Surface-style tablets): the Windows location
//!   service (`Windows.Devices.Geolocation`), which uses GPS where the device
//!   has one, otherwise Wi-Fi and cell positioning. Location must be allowed
//!   for desktop apps in Settings > Privacy & security > Location.
//! - iOS: planned through CoreLocation (`objc2-core-location`) in the iPhone
//!   app shell; the fix type and the routing code here are shared with it.
//! - Elsewhere: `Unsupported`, with a reason; type a place or click the map.
use crate::error::GisError;
use serde::{Deserialize, Serialize};

/// A position fix.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Fix {
    pub lng: f64,
    pub lat: f64,
    /// Radius of uncertainty in metres, when the source knows it.
    pub accuracy_m: Option<f64>,
    /// "gps", "wifi", "cell", "ip", "windows" (unknown kind), "manual", "map".
    pub source: String,
    /// Seconds since the Unix epoch.
    pub at: u64,
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl Fix {
    /// A fix the user gave (typed or clicked).
    pub fn manual(lng: f64, lat: f64, source: &str) -> Result<Self, GisError> {
        let (lng, lat) = crate::error::require_lon_lat(lng, lat)?;
        Ok(Self {
            lng,
            lat,
            accuracy_m: None,
            source: source.to_string(),
            at: now(),
        })
    }

    /// "Accuracy 35 m (wifi)" style label.
    pub fn label(&self) -> String {
        match self.accuracy_m {
            Some(a) => format!(
                "{:.5}, {:.5} (about {a:.0} m, {})",
                self.lat, self.lng, self.source
            ),
            None => format!("{:.5}, {:.5} ({})", self.lat, self.lng, self.source),
        }
    }
}

/// Parse "lat, lng" (the order people and Ctrl+G use) into a manual fix.
pub fn parse_lat_lng(text: &str) -> Option<(f64, f64)> {
    let mut it = text
        .split([',', ' ', ';'])
        .map(str::trim)
        .filter(|p| !p.is_empty());
    let lat: f64 = it.next()?.parse().ok()?;
    let lng: f64 = it.next()?.parse().ok()?;
    if it.next().is_some() || !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lng) {
        return None;
    }
    Some((lng, lat))
}

/// Ask the device for its position (blocking, at most `timeout_s` seconds).
pub fn device_fix(timeout_s: u64) -> Result<Fix, GisError> {
    #[cfg(windows)]
    {
        // The service's own timeout is not always honoured (a process without
        // a desktop session waited for minutes), so the call runs on a
        // thread and the wait here is bounded.
        let limit = timeout_s.clamp(1, 120);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(windows_fix(limit));
        });
        rx.recv_timeout(std::time::Duration::from_secs(limit + 2))
            .unwrap_or_else(|_| Err(GisError::Timeout(format!("no position within {limit} s"))))
    }
    #[cfg(not(windows))]
    {
        let _ = timeout_s;
        Err(GisError::Unsupported(
            "no device location on this platform yet (type a place or click the map)".to_string(),
        ))
    }
}

#[cfg(windows)]
fn windows_fix(timeout_s: u64) -> Result<Fix, GisError> {
    use windows::Devices::Geolocation::{GeolocationAccessStatus, Geolocator, PositionSource};
    use windows::Foundation::TimeSpan;
    let werr =
        |what: &str, e: windows::core::Error| GisError::Offline(format!("{what}: {}", e.message()));
    let access = Geolocator::RequestAccessAsync()
        .and_then(|op| op.join())
        .map_err(|e| werr("location access", e))?;
    if access != GeolocationAccessStatus::Allowed {
        return Err(GisError::Auth(
            "location is off for this app: Windows Settings > Privacy & security > Location, allow desktop apps"
                .to_string(),
        ));
    }
    let loc = Geolocator::new().map_err(|e| werr("location service", e))?;
    let ticks = |s: u64| TimeSpan {
        Duration: (s as i64).saturating_mul(10_000_000),
    };
    let pos = loc
        .GetGeopositionAsyncWithAgeAndTimeout(ticks(60), ticks(timeout_s.clamp(1, 120)))
        .and_then(|op| op.join())
        .map_err(|e| werr("no position", e))?;
    let coord = pos.Coordinate().map_err(|e| werr("position", e))?;
    let p = coord
        .Point()
        .and_then(|pt| pt.Position())
        .map_err(|e| werr("position", e))?;
    let source = match coord.PositionSource() {
        Ok(PositionSource::Satellite) => "gps",
        Ok(PositionSource::WiFi) => "wifi",
        Ok(PositionSource::Cellular) => "cell",
        Ok(PositionSource::IPAddress) => "ip",
        _ => "windows",
    };
    let (lng, lat) = crate::error::require_lon_lat(p.Longitude, p.Latitude)?;
    Ok(Fix {
        lng,
        lat,
        accuracy_m: coord.Accuracy().ok(),
        source: source.to_string(),
        at: now(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lat_lng_parsing() {
        assert_eq!(
            parse_lat_lng("35.7148, 139.7713"),
            Some((139.7713, 35.7148))
        );
        assert_eq!(parse_lat_lng("48.2 16.37"), Some((16.37, 48.2)));
        assert_eq!(parse_lat_lng("Ueno Zoo"), None);
        assert_eq!(parse_lat_lng("95, 10"), None);
        assert_eq!(parse_lat_lng("1, 2, 3"), None);
    }

    #[test]
    fn manual_fix_validates() {
        assert!(Fix::manual(139.77, 35.71, "manual").is_ok_and(|f| f.label().contains("manual")));
        assert!(Fix::manual(f64::NAN, 1.0, "manual").is_err());
    }

    #[test]
    fn device_fix_returns_a_value_or_a_reason() {
        // No assumption about the machine: a fix, or an error that says why.
        match device_fix(3) {
            Ok(f) => assert!(f.lat.abs() <= 90.0),
            Err(e) => assert!(!e.to_string().is_empty()),
        }
    }
}
