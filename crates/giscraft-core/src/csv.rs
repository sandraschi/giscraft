//! Delimited text (comma, semicolon, tab or bar) to point features.
//!
//! Quoted cells may hold delimiters, doubled quotes and line breaks
//! (RFC 4180). Semicolon files may use a decimal comma. Every column ends as
//! an attribute; what cannot be placed on the map is counted in the notes.
use crate::error::GisError;
use crate::import::{valid, Parsed, RawFeature, XForm, MAX_FEATURES};

/// One row: the line it starts on, and its cells (text, was it quoted).
type Row = (usize, Vec<(String, bool)>);

/// Split text into rows. A quote only opens a quoted cell at the start of
/// the cell; elsewhere it is an ordinary character (5" pipe).
fn split(text: &str, delim: char) -> Result<Vec<Row>, GisError> {
    let mut rows = Vec::new();
    let mut cells: Vec<(String, bool)> = Vec::new();
    let mut cell = String::new();
    let (mut quoted, mut open) = (false, false);
    let (mut line, mut start, mut opened_at) = (1_usize, 1_usize, 1_usize);
    let mut it = text.chars().peekable();
    let finish = |cell: &mut String, quoted: &mut bool| {
        let raw = std::mem::take(cell);
        let q = std::mem::take(quoted);
        (if q { raw } else { raw.trim().to_string() }, q)
    };
    while let Some(ch) = it.next() {
        if open {
            match ch {
                '"' if it.peek() == Some(&'"') => {
                    it.next();
                    cell.push('"');
                }
                '"' => open = false,
                _ => {
                    if ch == '\n' {
                        line += 1;
                    }
                    cell.push(ch);
                }
            }
            continue;
        }
        match ch {
            '"' if !quoted && cell.trim().is_empty() => {
                cell.clear();
                (quoted, open, opened_at) = (true, true, line);
            }
            '\r' if it.peek() == Some(&'\n') => {}
            '\n' | '\r' => {
                cells.push(finish(&mut cell, &mut quoted));
                rows.push((start, std::mem::take(&mut cells)));
                line += 1;
                start = line;
            }
            c if c == delim => cells.push(finish(&mut cell, &mut quoted)),
            // Spaces between a closing quote and the delimiter are not text.
            c if quoted && c.is_whitespace() => {}
            c => cell.push(c),
        }
    }
    if open {
        return Err(GisError::InvalidInput(format!(
            "row {opened_at}: a quoted cell never ends (missing \")"
        )));
    }
    if !cell.is_empty() || !cells.is_empty() || quoted {
        cells.push(finish(&mut cell, &mut quoted));
        rows.push((start, cells));
    }
    rows.retain(|(_, c)| c.iter().any(|(t, _)| !t.trim().is_empty()));
    Ok(rows)
}

/// The delimiter that occurs most often outside quotes in the header line.
fn delimiter(text: &str) -> char {
    let mut open = false;
    let mut counts = [(',', 0_usize), (';', 0), ('\t', 0), ('|', 0)];
    for ch in text.trim_start().chars() {
        match ch {
            '"' => open = !open,
            '\n' | '\r' if !open => break,
            c if !open => {
                if let Some(n) = counts.iter_mut().find(|(d, _)| *d == c) {
                    n.1 += 1;
                }
            }
            _ => {}
        }
    }
    let mut best = counts[0];
    for c in counts {
        if c.1 > best.1 {
            best = c;
        }
    }
    best.0
}

/// A coordinate with a decimal point or a decimal comma.
fn coordinate(raw: &str) -> Option<f64> {
    let t = raw.trim();
    let v: f64 = match (t.matches(',').count(), t.contains('.')) {
        (0, _) => t.parse().ok()?,
        (1, false) => t.replace(',', ".").parse().ok()?,
        _ => return None,
    };
    v.is_finite().then_some(v)
}

/// A cell as a number where that loses nothing: 007, 12E3, +43 and 20-digit
/// codes stay text, and so does a separator the file does not use for
/// decimals (1.234 in a decimal-comma file may mean 1234).
fn cell_value(raw: &str, comma: bool) -> serde_json::Value {
    let text = || serde_json::json!(raw);
    let t = raw.trim();
    let body = t.strip_prefix('-').unwrap_or(t);
    let (mantissa, exponent) = match body.split_once(['e', 'E']) {
        Some((m, e)) => (m, Some(e)),
        None => (body, None),
    };
    let sep = if comma { ',' } else { '.' };
    let (whole, frac) = match mantissa.split_once(sep) {
        Some((w, f)) => (w, Some(f)),
        None => (mantissa, None),
    };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let plain = digits(whole)
        && frac.is_none_or(digits)
        && (whole == "0" || !whole.starts_with('0'))
        && match exponent {
            None => true,
            // 1.5E3 and 1E-3 are numbers, 12E3 is more likely a code.
            Some(e) => {
                digits(e.trim_start_matches(['+', '-']))
                    && (frac.is_some() || e.starts_with(['+', '-']))
            }
        };
    if !plain || t == "-0" {
        return text();
    }
    if frac.is_none() && exponent.is_none() {
        return match t.parse::<i64>() {
            Ok(n) if whole.len() <= 15 => serde_json::json!(n),
            _ => text(),
        };
    }
    match t.replace(',', ".").parse::<f64>() {
        Ok(v) if v.is_finite() => serde_json::json!(v),
        _ => text(),
    }
}

/// Column titles: blank ones become "column N", repeated ones get a number.
fn titles(header: &[(String, bool)], width: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for i in 0..width {
        let base = match header.get(i).map(|(t, _)| t.trim()) {
            Some(t) if !t.is_empty() => t.to_string(),
            _ => format!("column {}", i + 1),
        };
        let mut name = base.clone();
        let mut n = 2;
        while out.contains(&name) {
            name = format!("{base} ({n})");
            n += 1;
        }
        out.push(name);
    }
    out
}

/// "3 rows without coordinates were skipped (rows 4, 7, 9)".
fn rows_note(what: &str, rows: &[usize]) -> Option<String> {
    if rows.is_empty() {
        return None;
    }
    let mut shown: Vec<String> = rows.iter().take(5).map(usize::to_string).collect();
    if rows.len() > 5 {
        shown.push("...".to_string());
    }
    Some(format!("{} {what} (row {})", rows.len(), shown.join(", ")))
}

pub(crate) fn parse(
    text: &str,
    lng_col: Option<&str>,
    lat_col: Option<&str>,
    xform: XForm<'_>,
) -> Result<Parsed, GisError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    // Excel writes the delimiter in a first line of its own.
    let (declared, text, offset) = match text.split_once('\n') {
        Some((first, rest)) if first.trim_end().len() == 5 => {
            match first.strip_prefix("sep=").and_then(|s| s.chars().next()) {
                Some(d) => (Some(d), rest, 1),
                None => (None, text, 0),
            }
        }
        _ => (None, text, 0),
    };
    let delim = declared.unwrap_or_else(|| delimiter(text));
    let mut rows = split(text, delim)?.into_iter();
    let (_, header) = rows
        .next()
        .ok_or_else(|| GisError::InvalidInput("empty file (need a header row)".to_string()))?;
    let rows: Vec<Row> = rows.map(|(n, c)| (n + offset, c)).collect();
    let find = |want: &[&str], fallback: Option<&str>| -> Result<usize, GisError> {
        let at = |w: &str| {
            header
                .iter()
                .position(|(h, _)| h.trim().to_lowercase() == w.to_lowercase())
        };
        if let Some(name) = fallback {
            if name.trim().is_empty() {
                return Err(GisError::InvalidInput(
                    "column override must not be empty".to_string(),
                ));
            }
            return at(name.trim())
                .ok_or_else(|| GisError::InvalidInput(format!("column '{name}' not found")));
        }
        want.iter().find_map(|w| at(w)).ok_or_else(|| {
            let found: Vec<&str> = header.iter().map(|(h, _)| h.trim()).collect();
            GisError::InvalidInput(format!(
                "no longitude/latitude columns found (want lng/lon/long/x + lat/y); the headings are: {}. Rename the two coordinate columns to lat and lon",
                found.join(", ")
            ))
        })
    };
    // Not "Breite" and "Laenge": they also mean width and length.
    let lng_i = find(
        &[
            "lng",
            "lon",
            "long",
            "longitude",
            "longitud",
            "l\u{e4}ngengrad",
            "laengengrad",
            "x",
        ],
        lng_col,
    )?;
    let lat_i = find(&["lat", "latitude", "latitud", "breitengrad", "y"], lat_col)?;
    let name_i = ["name", "title", "label", "id"].iter().find_map(|w| {
        header
            .iter()
            .position(|(h, _)| h.trim().eq_ignore_ascii_case(w))
    });
    if rows.len() > MAX_FEATURES {
        return Err(GisError::InvalidInput(format!(
            "too many rows ({}, cap {MAX_FEATURES}): split the file",
            rows.len()
        )));
    }
    let width = rows
        .iter()
        .map(|(_, c)| c.len())
        .max()
        .unwrap_or(0)
        .max(header.len());
    let heads = titles(&header, width);
    let cell =
        |c: &[(String, bool)], i: usize| c.get(i).map(|(t, _)| t.clone()).unwrap_or_default();
    // Which decimal separator: the coordinates tell; whole-number
    // coordinates leave it to the other cells.
    let coords = || {
        rows.iter()
            .flat_map(|(_, c)| [lng_i, lat_i].map(|i| cell(c, i)))
    };
    let comma = if coords().any(|t| t.contains(',')) {
        true
    } else if delim == ',' || coords().any(|t| t.contains('.')) {
        false
    } else {
        rows.iter()
            .flat_map(|(_, c)| c.iter())
            .any(|(t, _)| t.contains(',') && cell_value(t, true).is_number())
    };
    let mut out = Parsed::default();
    let (mut placeless, mut wide) = (Vec::new(), Vec::new());
    for (n, cells) in &rows {
        let (raw_lng, raw_lat) = (cell(cells, lng_i), cell(cells, lat_i));
        if raw_lng.trim().is_empty() || raw_lat.trim().is_empty() {
            placeless.push(*n);
            continue;
        }
        let bad = |what: &str| GisError::InvalidInput(format!("row {n}: bad {what}"));
        let lng = coordinate(&raw_lng).ok_or_else(|| bad("longitude"))?;
        let lat = coordinate(&raw_lat).ok_or_else(|| bad("latitude"))?;
        let (lng, lat) =
            xform(lng, lat).map_err(|e| GisError::InvalidInput(format!("row {n}: {e}")))?;
        if !valid(lng, lat) {
            return Err(GisError::InvalidInput(format!(
                "row {n}: out of range {lng},{lat} (projected coordinates? give their EPSG code, e.g. EPSG:31256)"
            )));
        }
        let name = name_i
            .map(|i| cell(cells, i).trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("row {n}"));
        if cells
            .iter()
            .skip(header.len())
            .any(|(t, _)| !t.trim().is_empty())
        {
            wide.push(*n);
        }
        // Every other column becomes an attribute; numbers stay numbers so
        // graduated styles can use them.
        let mut attrs = serde_json::Map::new();
        for (ci, head) in heads.iter().enumerate() {
            let raw = cell(cells, ci);
            if ci == lng_i || ci == lat_i || raw.trim().is_empty() {
                continue;
            }
            attrs.insert(head.clone(), cell_value(&raw, comma));
        }
        let props = (!attrs.is_empty()).then(|| serde_json::Value::Object(attrs).to_string());
        out.features.push(RawFeature {
            name,
            kind: "point".to_string(),
            lng,
            lat,
            geom_json: None,
            props,
        });
    }
    out.notes.extend(rows_note(
        "rows without coordinates were skipped",
        &placeless,
    ));
    out.notes.extend(rows_note(
        "rows have more cells than the header; the extra cells are kept as numbered columns",
        &wide,
    ));
    if out.features.is_empty() {
        return Err(GisError::InvalidInput(if placeless.is_empty() {
            "no data rows".to_string()
        } else {
            "no row has coordinates".to_string()
        }));
    }
    Ok(out)
}
