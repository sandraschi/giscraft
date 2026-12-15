//! Pure-Rust JPEG EXIF GPS reader (`photos.import`): extracts WGS84 coordinates,
//! optional altitude, compass heading (`GPSImgDirection`), timestamp, and camera
//! model from geotagged JPEG files or folders, with zero external dependencies
//! and `#![forbid(unsafe_code)]`.
use crate::error::{require_lon_lat, GisError};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Maximum files inspected in one folder scan.
pub const MAX_PHOTOS: usize = 5_000;
/// Maximum JPEG bytes read per file (16 MiB cap for EXIF header scanning; APP1 is near start).
const MAX_READ_BYTES: usize = 1024 * 1024;

/// One geotagged photo extracted from JPEG EXIF metadata.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PhotoPoint {
    pub path: String,
    pub filename: String,
    pub lng: f64,
    pub lat: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub altitude_m: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taken_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<String>,
}

/// Summary of scanning a file or directory for geotagged JPEGs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScanReport {
    pub photos: Vec<PhotoPoint>,
    pub scanned: usize,
    pub skipped_no_gps: usize,
    pub skipped_other: usize,
}

/// Parse EXIF GPS metadata from raw JPEG bytes. Returns `Ok(None)` when the
/// JPEG is valid (or has no EXIF) but contains no GPS coordinates.
pub fn parse_jpeg_exif(
    bytes: &[u8],
    path: &str,
    filename: &str,
) -> Result<Option<PhotoPoint>, GisError> {
    if bytes.len() < 4 || bytes.get(0..2) != Some(&[0xFF, 0xD8]) {
        return Err(GisError::InvalidInput("not a JPEG file".to_string()));
    }
    let Some(tiff) = find_exif_tiff(bytes) else {
        return Ok(None);
    };
    parse_tiff_gps(tiff, path, filename)
}

/// Scan a single JPEG file or a directory (non-recursive) for geotagged photos.
pub fn scan_path(target: &Path, limit: usize) -> Result<ScanReport, GisError> {
    let cap = limit.clamp(1, MAX_PHOTOS);
    if !target.exists() {
        return Err(GisError::InvalidInput(format!(
            "path does not exist: {}",
            target.display()
        )));
    }
    let mut files = Vec::new();
    if target.is_file() {
        files.push(target.to_path_buf());
    } else if target.is_dir() {
        let entries = std::fs::read_dir(target)
            .map_err(|e| GisError::Protocol(format!("read_dir {}: {e}", target.display())))?;
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() {
                files.push(p);
                if files.len() >= cap {
                    break;
                }
            }
        }
        files.sort();
    } else {
        return Err(GisError::InvalidInput(format!(
            "path is neither a file nor a directory: {}",
            target.display()
        )));
    }

    let mut photos = Vec::new();
    let mut scanned = 0usize;
    let mut skipped_no_gps = 0usize;
    let mut skipped_other = 0usize;

    for file in files {
        let ext = file
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        if ext != "jpg" && ext != "jpeg" {
            skipped_other += 1;
            continue;
        }
        scanned += 1;
        let Ok(bytes) = read_head(&file, MAX_READ_BYTES) else {
            skipped_other += 1;
            continue;
        };
        let filename = file
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("photo.jpg")
            .to_string();
        let full = std::path::absolute(&file)
            .unwrap_or(file)
            .display()
            .to_string();
        match parse_jpeg_exif(&bytes, &full, &filename) {
            Ok(Some(pt)) => photos.push(pt),
            Ok(None) => skipped_no_gps += 1,
            Err(_) => skipped_other += 1,
        }
    }

    Ok(ScanReport {
        photos,
        scanned,
        skipped_no_gps,
        skipped_other,
    })
}

fn read_head(path: &Path, max_bytes: usize) -> Result<Vec<u8>, std::io::Error> {
    use std::io::Read;
    let file = std::fs::File::open(path)?;
    let mut buf = Vec::new();
    file.take(max_bytes as u64).read_to_end(&mut buf)?;
    Ok(buf)
}

/// Locate the TIFF payload inside a JPEG APP1 (`Exif\0\0`) segment.
fn find_exif_tiff(bytes: &[u8]) -> Option<&[u8]> {
    let mut i = 2usize;
    while i + 1 < bytes.len() {
        while i < bytes.len() && bytes.get(i).copied() != Some(0xFF) {
            i += 1;
        }
        while i < bytes.len() && bytes.get(i).copied() == Some(0xFF) {
            i += 1;
        }
        let marker = *bytes.get(i)?;
        i += 1;
        if marker == 0xD9 || marker == 0xDA {
            // EOI or SOS: stop before entropy-coded image data.
            return None;
        }
        if matches!(marker, 0x01 | 0xD0..=0xD8) {
            continue;
        }
        let len_hi = *bytes.get(i)? as usize;
        let len_lo = *bytes.get(i + 1)? as usize;
        let seg_len = (len_hi << 8) | len_lo;
        if seg_len < 2 {
            return None;
        }
        let seg_end = i.checked_add(seg_len)?;
        let payload = bytes.get(i + 2..seg_end)?;
        if marker == 0xE1 && payload.len() >= 14 && payload.get(0..6) == Some(b"Exif\0\0") {
            return payload.get(6..);
        }
        i = seg_end;
    }
    None
}

fn read_u16(buf: &[u8], off: usize, le: bool) -> Option<u16> {
    let b = buf.get(off..off + 2)?;
    let arr = [b[0], b[1]];
    Some(if le {
        u16::from_le_bytes(arr)
    } else {
        u16::from_be_bytes(arr)
    })
}

fn read_u32(buf: &[u8], off: usize, le: bool) -> Option<u32> {
    let b = buf.get(off..off + 4)?;
    let arr = [b[0], b[1], b[2], b[3]];
    Some(if le {
        u32::from_le_bytes(arr)
    } else {
        u32::from_be_bytes(arr)
    })
}

fn read_rational(tiff: &[u8], off: usize, le: bool) -> Option<f64> {
    let num = read_u32(tiff, off, le)?;
    let den = read_u32(tiff, off + 4, le)?;
    if den == 0 {
        return None;
    }
    Some(f64::from(num) / f64::from(den))
}

fn read_ascii(tiff: &[u8], le: bool, count: u32, raw_val: &[u8]) -> Option<String> {
    let n = usize::try_from(count).ok()?.min(256);
    if n == 0 {
        return None;
    }
    let slice = if n <= 4 {
        raw_val.get(..n)?
    } else {
        let off = usize::try_from(read_u32(raw_val, 0, le)?).ok()?;
        tiff.get(off..off.checked_add(n)?)?
    };
    let s = String::from_utf8_lossy(slice)
        .trim_end_matches('\0')
        .trim()
        .to_string();
    (!s.is_empty()).then_some(s)
}

fn read_dms(tiff: &[u8], le: bool, ty: u16, count: u32, raw_val: &[u8]) -> Option<f64> {
    if ty != 5 || count != 3 {
        return None;
    }
    let off = usize::try_from(read_u32(raw_val, 0, le)?).ok()?;
    let d = read_rational(tiff, off, le)?;
    let m = read_rational(tiff, off + 8, le)?;
    let s = read_rational(tiff, off + 16, le)?;
    let deg = d + m / 60.0 + s / 3600.0;
    deg.is_finite().then_some(deg)
}

fn parse_tiff_gps(tiff: &[u8], path: &str, filename: &str) -> Result<Option<PhotoPoint>, GisError> {
    let le = match tiff.get(0..2) {
        Some(b"II") => true,
        Some(b"MM") => false,
        _ => return Ok(None),
    };
    if read_u16(tiff, 2, le) != Some(42) {
        return Ok(None);
    }
    let Some(ifd0_off) = read_u32(tiff, 4, le).and_then(|v| usize::try_from(v).ok()) else {
        return Ok(None);
    };
    let Some(n_ifd0) = read_u16(tiff, ifd0_off, le).map(|n| usize::from(n).min(512)) else {
        return Ok(None);
    };

    let mut gps_off: Option<usize> = None;
    let mut exif_off: Option<usize> = None;
    let mut taken_at: Option<String> = None;
    let mut make: Option<String> = None;
    let mut model: Option<String> = None;

    for idx in 0..n_ifd0 {
        let base = ifd0_off + 2 + idx * 12;
        let (Some(tag), Some(ty), Some(count), Some(val)) = (
            read_u16(tiff, base, le),
            read_u16(tiff, base + 2, le),
            read_u32(tiff, base + 4, le),
            tiff.get(base + 8..base + 12),
        ) else {
            break;
        };
        match tag {
            0x010F if ty == 2 => make = read_ascii(tiff, le, count, val),
            0x0110 if ty == 2 => model = read_ascii(tiff, le, count, val),
            0x0132 if ty == 2 => taken_at = read_ascii(tiff, le, count, val),
            0x8769 => exif_off = read_u32(val, 0, le).and_then(|v| usize::try_from(v).ok()),
            0x8825 => gps_off = read_u32(val, 0, le).and_then(|v| usize::try_from(v).ok()),
            _ => {}
        }
    }

    if let Some(eoff) = exif_off {
        if let Some(n_exif) = read_u16(tiff, eoff, le).map(|n| usize::from(n).min(512)) {
            for idx in 0..n_exif {
                let base = eoff + 2 + idx * 12;
                let (Some(tag), Some(ty), Some(count), Some(val)) = (
                    read_u16(tiff, base, le),
                    read_u16(tiff, base + 2, le),
                    read_u32(tiff, base + 4, le),
                    tiff.get(base + 8..base + 12),
                ) else {
                    break;
                };
                if tag == 0x9003 && ty == 2 {
                    if let Some(orig) = read_ascii(tiff, le, count, val) {
                        taken_at = Some(orig);
                    }
                }
            }
        }
    }

    let Some(goff) = gps_off else {
        return Ok(None);
    };
    let Some(n_gps) = read_u16(tiff, goff, le).map(|n| usize::from(n).min(128)) else {
        return Ok(None);
    };

    let mut lat_ref: Option<String> = None;
    let mut lat_val: Option<f64> = None;
    let mut lng_ref: Option<String> = None;
    let mut lng_val: Option<f64> = None;
    let mut alt_ref: u8 = 0;
    let mut alt_val: Option<f64> = None;
    let mut heading: Option<f64> = None;

    for idx in 0..n_gps {
        let base = goff + 2 + idx * 12;
        let (Some(tag), Some(ty), Some(count), Some(val)) = (
            read_u16(tiff, base, le),
            read_u16(tiff, base + 2, le),
            read_u32(tiff, base + 4, le),
            tiff.get(base + 8..base + 12),
        ) else {
            break;
        };
        match tag {
            0x0001 if ty == 2 => lat_ref = read_ascii(tiff, le, count, val),
            0x0002 => lat_val = read_dms(tiff, le, ty, count, val),
            0x0003 if ty == 2 => lng_ref = read_ascii(tiff, le, count, val),
            0x0004 => lng_val = read_dms(tiff, le, ty, count, val),
            0x0005 => alt_ref = val.first().copied().unwrap_or(0),
            0x0006 if ty == 5 && count == 1 => {
                alt_val = read_u32(val, 0, le)
                    .and_then(|o| usize::try_from(o).ok())
                    .and_then(|o| read_rational(tiff, o, le));
            }
            0x0011 if ty == 5 && count == 1 => {
                heading = read_u32(val, 0, le)
                    .and_then(|o| usize::try_from(o).ok())
                    .and_then(|o| read_rational(tiff, o, le))
                    .filter(|h| (0.0..=360.0).contains(h));
            }
            _ => {}
        }
    }

    let (Some(mut lat), Some(mut lng)) = (lat_val, lng_val) else {
        return Ok(None);
    };
    if lat_ref.as_deref() == Some("S") {
        lat = -lat;
    }
    if lng_ref.as_deref() == Some("W") {
        lng = -lng;
    }
    require_lon_lat(lng, lat)?;

    let altitude_m = alt_val.map(|a| if alt_ref == 1 { -a } else { a });
    let camera = match (make, model) {
        (Some(mk), Some(md)) if !md.to_lowercase().starts_with(&mk.to_lowercase()) => {
            Some(format!("{mk} {md}"))
        }
        (_, Some(md)) => Some(md),
        (Some(mk), None) => Some(mk),
        (None, None) => None,
    };

    Ok(Some(PhotoPoint {
        path: path.to_string(),
        filename: filename.to_string(),
        lng,
        lat,
        altitude_m,
        heading_deg: heading,
        taken_at,
        camera,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a minimal valid JPEG containing an EXIF GPS IFD in little-endian or big-endian.
    pub fn make_test_jpeg(le: bool, lat: f64, lng: f64, alt: f64, heading: f64) -> Vec<u8> {
        let u16b = |v: u16| if le { v.to_le_bytes() } else { v.to_be_bytes() };
        let u32b = |v: u32| if le { v.to_le_bytes() } else { v.to_be_bytes() };

        let to_dms = |v: f64| -> [(u32, u32); 3] {
            let a = v.abs();
            let d = a.floor();
            let m_full = (a - d) * 60.0;
            let m = m_full.floor();
            let s = ((m_full - m) * 60.0 * 100.0).round();
            [(d as u32, 1), (m as u32, 1), (s as u32, 100)]
        };
        let lat_ref = if lat < 0.0 { b"S\0\0\0" } else { b"N\0\0\0" };
        let lng_ref = if lng < 0.0 { b"W\0\0\0" } else { b"E\0\0\0" };

        let mut tiff = Vec::new();
        tiff.extend_from_slice(if le { b"II" } else { b"MM" });
        tiff.extend_from_slice(&u16b(42));
        tiff.extend_from_slice(&u32b(8)); // IFD0 at 8

        // IFD0: 2 entries (DateTime + GPSInfo) = 2 + 24 + 4 = 30 bytes -> ends at 38
        let dt_off = 38u32;
        let dt_bytes = b"2026:12:15 03:30:00\0"; // 20 bytes -> ends at 58
        let gps_off = 58u32;

        tiff.extend_from_slice(&u16b(2));
        // DateTime (0x0132, ASCII=2, count=20)
        tiff.extend_from_slice(&u16b(0x0132));
        tiff.extend_from_slice(&u16b(2));
        tiff.extend_from_slice(&u32b(20));
        tiff.extend_from_slice(&u32b(dt_off));
        // GPSInfo (0x8825, LONG=4, count=1)
        tiff.extend_from_slice(&u16b(0x8825));
        tiff.extend_from_slice(&u16b(4));
        tiff.extend_from_slice(&u32b(1));
        tiff.extend_from_slice(&u32b(gps_off));
        tiff.extend_from_slice(&u32b(0)); // next IFD
        tiff.extend_from_slice(dt_bytes);

        // GPS IFD at 58: 6 entries = 2 + 72 + 4 = 78 bytes -> ends at 136
        let lat_dms_off = 136u32;
        let lng_dms_off = 160u32;
        let alt_off = 184u32;
        let hdg_off = 192u32;

        tiff.extend_from_slice(&u16b(6));
        // 0x0001 GPSLatitudeRef
        tiff.extend_from_slice(&u16b(0x0001));
        tiff.extend_from_slice(&u16b(2));
        tiff.extend_from_slice(&u32b(2));
        tiff.extend_from_slice(lat_ref);
        // 0x0002 GPSLatitude
        tiff.extend_from_slice(&u16b(0x0002));
        tiff.extend_from_slice(&u16b(5));
        tiff.extend_from_slice(&u32b(3));
        tiff.extend_from_slice(&u32b(lat_dms_off));
        // 0x0003 GPSLongitudeRef
        tiff.extend_from_slice(&u16b(0x0003));
        tiff.extend_from_slice(&u16b(2));
        tiff.extend_from_slice(&u32b(2));
        tiff.extend_from_slice(lng_ref);
        // 0x0004 GPSLongitude
        tiff.extend_from_slice(&u16b(0x0004));
        tiff.extend_from_slice(&u16b(5));
        tiff.extend_from_slice(&u32b(3));
        tiff.extend_from_slice(&u32b(lng_dms_off));
        // 0x0006 GPSAltitude
        tiff.extend_from_slice(&u16b(0x0006));
        tiff.extend_from_slice(&u16b(5));
        tiff.extend_from_slice(&u32b(1));
        tiff.extend_from_slice(&u32b(alt_off));
        // 0x0011 GPSImgDirection
        tiff.extend_from_slice(&u16b(0x0011));
        tiff.extend_from_slice(&u16b(5));
        tiff.extend_from_slice(&u32b(1));
        tiff.extend_from_slice(&u32b(hdg_off));
        tiff.extend_from_slice(&u32b(0));

        for (n, d) in to_dms(lat) {
            tiff.extend_from_slice(&u32b(n));
            tiff.extend_from_slice(&u32b(d));
        }
        for (n, d) in to_dms(lng) {
            tiff.extend_from_slice(&u32b(n));
            tiff.extend_from_slice(&u32b(d));
        }
        tiff.extend_from_slice(&u32b((alt * 10.0).round() as u32));
        tiff.extend_from_slice(&u32b(10));
        tiff.extend_from_slice(&u32b((heading * 10.0).round() as u32));
        tiff.extend_from_slice(&u32b(10));

        let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE1];
        let seg_len = (2 + 6 + tiff.len()) as u16;
        jpeg.extend_from_slice(&seg_len.to_be_bytes());
        jpeg.extend_from_slice(b"Exif\0\0");
        jpeg.extend_from_slice(&tiff);
        jpeg.extend_from_slice(&[0xFF, 0xD9]);
        jpeg
    }

    #[test]
    fn parses_little_and_big_endian_gps_exif() {
        for le in [true, false] {
            let jpg = make_test_jpeg(le, 48.2082, 16.3738, 171.5, 90.0);
            let parsed = parse_jpeg_exif(&jpg, "/tmp/stephansplatz.jpg", "stephansplatz.jpg");
            assert!(parsed.is_ok(), "le={le}: {parsed:?}");
            let pt = parsed.ok().flatten();
            assert!(pt.is_some());
            if let Some(p) = pt {
                assert!((p.lat - 48.2082).abs() < 1e-4, "lat={}", p.lat);
                assert!((p.lng - 16.3738).abs() < 1e-4, "lng={}", p.lng);
                assert_eq!(p.altitude_m, Some(171.5));
                assert_eq!(p.heading_deg, Some(90.0));
                assert_eq!(p.taken_at.as_deref(), Some("2026:12:15 03:30:00"));
            }
        }
    }

    #[test]
    fn handles_southern_western_hemisphere_and_hostile_bytes() {
        let jpg = make_test_jpeg(true, -33.8688, -151.2093, 20.0, 270.0);
        let pt = parse_jpeg_exif(&jpg, "s.jpg", "s.jpg").ok().flatten();
        assert!(pt.is_some());
        if let Some(p) = pt {
            assert!(p.lat < -33.8 && p.lng < -151.2);
        }
        assert!(parse_jpeg_exif(b"not-a-jpeg", "x", "x").is_err());
        assert_eq!(
            parse_jpeg_exif(&[0xFF, 0xD8, 0xFF, 0xD9], "empty.jpg", "empty.jpg").ok(),
            Some(None)
        );
    }

    #[test]
    fn scan_directory_ingests_geotagged_and_skips_others() {
        let dir = std::env::temp_dir().join(format!("gis-photos-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(
            dir.join("vienna.jpg"),
            make_test_jpeg(true, 48.2082, 16.3738, 170.0, 45.0),
        );
        let _ = std::fs::write(dir.join("nogps.jpg"), [0xFF, 0xD8, 0xFF, 0xD9]);
        let _ = std::fs::write(dir.join("notes.txt"), b"hello");

        let report = scan_path(&dir, 100);
        assert!(report.is_ok(), "{report:?}");
        if let Ok(r) = report {
            assert_eq!(r.photos.len(), 1);
            assert_eq!(r.scanned, 2);
            assert_eq!(r.skipped_no_gps, 1);
            assert_eq!(r.skipped_other, 1);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
