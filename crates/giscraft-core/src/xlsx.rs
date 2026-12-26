//! Pure-Rust Excel spreadsheet (`.xlsx`) point layer importer.
//!
//! Reads OpenXML `.xlsx` workbooks using the workspace's cached `zip` and
//! `quick-xml` crates (zero new dependencies, `#![forbid(unsafe_code)]`,
//! panic-free). Extracts `xl/sharedStrings.xml` and `xl/worksheets/sheetN.xml`,
//! converts rows to RFC 4180 CSV, and delegates coordinate-column detection and
//! optional EPSG reprojection to `formats::parse_file(..., Format::Csv, crs)`.

use crate::error::GisError;
use crate::formats::{parse_file_report, Format};
use crate::import::{Parsed, RawFeature, MAX_FEATURES};
use quick_xml::events::Event;
use quick_xml::Reader;
use std::io::Read;
use std::path::Path;
use zip::ZipArchive;

/// Maximum uncompressed XML bytes read from one workbook part (16 MiB safety cap).
const MAX_XML_BYTES: u64 = 16 * 1024 * 1024;
/// Widest sheet read; a wider one is an error, not a cut-off table.
const MAX_COLUMNS: usize = 1024;

fn broken(what: &str, e: impl std::fmt::Display) -> GisError {
    GisError::InvalidInput(format!("xlsx {what} is damaged: {e}"))
}

/// The character of `&amp;`, `&#233;` and the like; the XML reader reports
/// them apart from the text around them.
fn entity(r: &quick_xml::events::BytesRef<'_>) -> Option<String> {
    if let Ok(Some(c)) = r.resolve_char_ref() {
        return Some(c.to_string());
    }
    let name = r.decode().ok()?;
    quick_xml::escape::resolve_predefined_entity(&name).map(str::to_string)
}

fn read_zip_text(
    archive: &mut ZipArchive<std::fs::File>,
    name: &str,
) -> Result<Option<String>, GisError> {
    let entry = match archive.by_name(name) {
        Ok(f) => f,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(e) => return Err(GisError::InvalidInput(format!("xlsx read {name}: {e}"))),
    };
    if entry.size() > MAX_XML_BYTES {
        return Err(GisError::InvalidInput(format!(
            "xlsx part {name} exceeds 16 MiB safety cap"
        )));
    }
    let mut text = String::new();
    entry
        .take(MAX_XML_BYTES)
        .read_to_string(&mut text)
        .map_err(|e| GisError::InvalidInput(format!("xlsx decode {name}: {e}")))?;
    Ok(Some(text))
}

fn parse_shared_strings(xml: &str) -> Result<Vec<String>, GisError> {
    let mut reader = Reader::from_str(xml);
    let mut out = Vec::new();
    let mut in_si = false;
    let mut in_t = false;
    let mut cur = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => match e.local_name().as_ref() {
                b"si" => {
                    in_si = true;
                    cur.clear();
                }
                b"t" if in_si => in_t = true,
                _ => {}
            },
            Ok(Event::Text(e)) if in_si && in_t => {
                if let Ok(s) = e.decode() {
                    cur.push_str(&s);
                }
            }
            Ok(Event::GeneralRef(r)) if in_si && in_t => {
                cur.push_str(&entity(&r).unwrap_or_default());
            }
            Ok(Event::End(e)) => match e.local_name().as_ref() {
                b"t" => in_t = false,
                b"si" => {
                    in_si = false;
                    out.push(cur.clone());
                    cur.clear();
                }
                _ => {}
            },
            Ok(Event::Eof) => break,
            Err(e) => return Err(broken("text table", e)),
            _ => {}
        }
    }
    Ok(out)
}

/// Convert an Excel cell reference like `"B12"` or `"AA3"` to 0-based column index.
fn col_index_from_ref(cell_ref: &str) -> Option<usize> {
    let mut col = 0usize;
    let mut saw = false;
    for b in cell_ref.bytes() {
        if b.is_ascii_alphabetic() {
            saw = true;
            let v = (b.to_ascii_uppercase() - b'A') as usize + 1;
            col = col.checked_mul(26)?.checked_add(v)?;
        } else {
            break;
        }
    }
    if saw && col > 0 {
        Some(col - 1)
    } else {
        None
    }
}

fn parse_sheet_rows(xml: &str, shared: &[String]) -> Result<Vec<Vec<String>>, GisError> {
    let mut reader = Reader::from_str(xml);
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut cur_row: Vec<String> = Vec::new();
    let mut in_row = false;
    let mut in_cell = false;
    let mut in_v = false;
    let mut in_t = false;
    let mut cell_type = String::new();
    let mut cell_col: Option<usize> = None;
    let mut cell_buf = String::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => match e.local_name().as_ref() {
                b"row" => {
                    if rows.len() > MAX_FEATURES {
                        return Err(GisError::InvalidInput(format!(
                            "too many rows (cap {MAX_FEATURES}): split the sheet"
                        )));
                    }
                    in_row = true;
                    cur_row.clear();
                }
                b"c" if in_row => {
                    in_cell = true;
                    cell_type.clear();
                    cell_col = None;
                    cell_buf.clear();
                    for attr in e.attributes().flatten() {
                        match attr.key.local_name().as_ref() {
                            b"t" => {
                                cell_type = String::from_utf8_lossy(&attr.value).to_string();
                            }
                            b"r" => {
                                let r = String::from_utf8_lossy(&attr.value);
                                cell_col = col_index_from_ref(&r);
                            }
                            _ => {}
                        }
                    }
                }
                b"v" if in_cell => in_v = true,
                b"t" if in_cell => in_t = true,
                _ => {}
            },
            Ok(Event::Text(e)) if in_cell && (in_v || in_t) => {
                if let Ok(s) = e.decode() {
                    cell_buf.push_str(&s);
                }
            }
            Ok(Event::GeneralRef(r)) if in_cell && (in_v || in_t) => {
                cell_buf.push_str(&entity(&r).unwrap_or_default());
            }
            Ok(Event::End(e)) => match e.local_name().as_ref() {
                b"v" => in_v = false,
                b"t" => in_t = false,
                b"c" if in_cell => {
                    in_cell = false;
                    let val = if cell_type == "s" {
                        cell_buf
                            .trim()
                            .parse::<usize>()
                            .ok()
                            .and_then(|idx| shared.get(idx))
                            .cloned()
                            .unwrap_or_default()
                    } else {
                        cell_buf.clone()
                    };
                    let idx = cell_col.unwrap_or(cur_row.len());
                    if idx >= MAX_COLUMNS {
                        if val.trim().is_empty() {
                            continue;
                        }
                        return Err(GisError::InvalidInput(format!(
                            "the sheet has more than {MAX_COLUMNS} columns"
                        )));
                    }
                    if cur_row.len() <= idx {
                        cur_row.resize(idx + 1, String::new());
                    }
                    if let Some(slot) = cur_row.get_mut(idx) {
                        *slot = val;
                    }
                }
                b"row" if in_row => {
                    in_row = false;
                    if cur_row.iter().any(|c| !c.trim().is_empty()) {
                        rows.push(cur_row.clone());
                    }
                }
                _ => {}
            },
            Ok(Event::Eof) => break,
            Err(e) => return Err(broken("sheet", e)),
            _ => {}
        }
    }
    Ok(rows)
}

fn csv_escape(cell: &str) -> String {
    // Every possible delimiter, so a title with semicolons stays one cell.
    if cell.contains([',', ';', '\t', '|', '"', '\n', '\r']) {
        format!("\"{}\"", cell.replace('"', "\"\""))
    } else {
        cell.to_string()
    }
}

/// Read point features from an Excel `.xlsx` file (`sheet_index` is 1-based,
/// defaults to 1). Supports optional EPSG `crs` reprojection to WGS84.
pub fn read_xlsx(
    path: &Path,
    sheet_index: Option<usize>,
    crs: Option<u16>,
) -> Result<Vec<RawFeature>, GisError> {
    read_xlsx_report(path, sheet_index, crs).map(|p| p.features)
}

/// [`read_xlsx`] with what was left out, in plain words, for the user.
pub fn read_xlsx_report(
    path: &Path,
    sheet_index: Option<usize>,
    crs: Option<u16>,
) -> Result<Parsed, GisError> {
    if !path.is_file() {
        return Err(GisError::InvalidInput(format!(
            "xlsx file not found: {}",
            path.display()
        )));
    }
    let file = std::fs::File::open(path)
        .map_err(|e| GisError::InvalidInput(format!("open {}: {e}", path.display())))?;
    let mut archive = ZipArchive::new(file)
        .map_err(|e| GisError::InvalidInput(format!("not a valid .xlsx archive: {e}")))?;

    let shared = match read_zip_text(&mut archive, "xl/sharedStrings.xml")? {
        Some(xml) => parse_shared_strings(&xml)?,
        None => Vec::new(),
    };
    let idx = sheet_index.unwrap_or(1).max(1);
    let sheet_path = format!("xl/worksheets/sheet{idx}.xml");
    let sheet_xml = read_zip_text(&mut archive, &sheet_path)?.ok_or_else(|| {
        GisError::InvalidInput(format!("worksheet '{sheet_path}' not found in xlsx"))
    })?;

    let rows = parse_sheet_rows(&sheet_xml, &shared)?;
    if rows.len() < 2 {
        return Err(GisError::InvalidInput(
            "xlsx sheet needs a header row and at least one data row".to_string(),
        ));
    }
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut csv = String::new();
    for row in &rows {
        for c in 0..cols {
            if c > 0 {
                csv.push(',');
            }
            if let Some(cell) = row.get(c) {
                csv.push_str(&csv_escape(cell));
            }
        }
        csv.push('\n');
    }
    parse_file_report(&csv, Format::Csv, crs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    #[test]
    fn reads_xlsx_with_shared_strings_and_numbers() -> Result<(), String> {
        let p = std::env::temp_dir().join(format!("gis-test-{}.xlsx", std::process::id()));
        {
            let f = std::fs::File::create(&p).map_err(|e| e.to_string())?;
            let mut zw = zip::ZipWriter::new(f);
            let opt = SimpleFileOptions::default();
            zw.start_file("xl/sharedStrings.xml", opt)
                .map_err(|e| e.to_string())?;
            zw.write_all(
                br#"<?xml version="1.0"?><sst><si><t>name</t></si><si><t>lat</t></si><si><t>lng</t></si><si><t>Votivkirche</t></si></sst>"#,
            )
            .map_err(|e| e.to_string())?;
            zw.start_file("xl/worksheets/sheet1.xml", opt)
                .map_err(|e| e.to_string())?;
            zw.write_all(
                br#"<?xml version="1.0"?><worksheet><sheetData>
                <row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c><c r="C1" t="s"><v>2</v></c></row>
                <row r="2"><c r="A2" t="s"><v>3</v></c><c r="B2"><v>48.2153</v></c><c r="C2"><v>16.3586</v></c></row>
                </sheetData></worksheet>"#,
            )
            .map_err(|e| e.to_string())?;
            zw.finish().map_err(|e| e.to_string())?;
        }
        let feats = read_xlsx(&p, None, None).map_err(|e| e.to_string())?;
        assert_eq!(feats.len(), 1);
        assert_eq!(feats[0].name, "Votivkirche");
        assert!((feats[0].lat - 48.2153).abs() < 1e-6);
        assert!((feats[0].lng - 16.3586).abs() < 1e-6);
        let _ = std::fs::remove_file(&p);
        assert!(read_xlsx(&p, None, None).is_err());
        Ok(())
    }
}
