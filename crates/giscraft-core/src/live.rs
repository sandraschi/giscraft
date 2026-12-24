//! Live departure times for Vienna from the open data of Wiener Linien
//! (`ogd_realtime/monitor`, no key; data source: City of Vienna,
//! data.wien.gv.at, CC BY 4.0). One request covers all stops of a board.
//!
//! Stops are asked by their DIVA number, which the GTFS stop ids carry:
//! `at:49:1510:0:10` belongs to stop 60201510.
use crate::error::GisError;
use crate::routing::hav;
use crate::transit::{Departure, TransitNet};
use jiff::civil::Date;

pub const MONITOR_URL: &str = "https://www.wienerlinien.at/ogd_realtime/monitor";
/// Shown wherever live times are.
pub const CREDIT: &str = "Wiener Linien, data.wien.gv.at (CC BY 4.0)";
/// Stops asked at once.
const MAX_STOPS: usize = 15;
/// How long before now a late vehicle may have been due.
pub const LATE_S: u32 = 20 * 60;

/// One departure as the monitor knows it; seconds of the service day.
#[derive(Debug, Clone, PartialEq)]
pub struct Live {
    pub diva: u32,
    pub line: String,
    pub toward: String,
    pub stop: String,
    pub at: (f64, f64),
    pub planned_s: u32,
    /// None: the vehicle sends no live time.
    pub real_s: Option<u32>,
}

/// The DIVA number of a Vienna GTFS stop id (also behind a feed prefix
/// such as `f1:`).
pub fn diva_of(stop_id: &str) -> Option<u32> {
    let rest = &stop_id[stop_id.find("at:49:")? + 6..];
    let n: u32 = rest.split(':').next()?.parse().ok()?;
    (n > 0 && n < 10_000).then_some(60_200_000 + n)
}

/// Seconds from midnight at the start of `date`, in local clock time.
fn clock(text: &str, date: Date) -> Option<u32> {
    // "2026-12-24T13:17:39.000+0100"; the wall clock is what timetables use.
    let local = text.get(..19)?;
    let t: jiff::civil::DateTime = local.parse().ok()?;
    let days = crate::timetable::day_number(t.date()) - crate::timetable::day_number(date);
    let s = i64::from(days) * 86_400
        + i64::from(t.hour()) * 3600
        + i64::from(t.minute()) * 60
        + i64::from(t.second());
    u32::try_from(s).ok()
}

/// Read a monitor answer.
pub fn parse_monitor(body: &str, date: Date) -> Result<Vec<Live>, GisError> {
    let v: serde_json::Value =
        serde_json::from_str(body).map_err(|e| GisError::Protocol(format!("live times: {e}")))?;
    let monitors = v
        .pointer("/data/monitors")
        .and_then(|m| m.as_array())
        .ok_or_else(|| {
            let why = v
                .pointer("/message/value")
                .and_then(|m| m.as_str())
                .unwrap_or("no departures in the answer");
            GisError::Protocol(format!("live times: {why}"))
        })?;
    let mut out = Vec::new();
    for m in monitors {
        let text = |p: &str| m.pointer(p).and_then(|x| x.as_str()).unwrap_or_default();
        let num = |p: &str| m.pointer(p).and_then(|x| x.as_f64());
        let (Ok(diva), Some(lng), Some(lat)) = (
            text("/locationStop/properties/name").parse::<u32>(),
            num("/locationStop/geometry/coordinates/0"),
            num("/locationStop/geometry/coordinates/1"),
        ) else {
            continue;
        };
        let stop = text("/locationStop/properties/title").to_string();
        for l in m
            .get("lines")
            .and_then(|l| l.as_array())
            .into_iter()
            .flatten()
        {
            let field = |k: &str| l.get(k).and_then(|x| x.as_str()).unwrap_or_default().trim();
            let deps = l
                .pointer("/departures/departure")
                .and_then(|d| d.as_array())
                .into_iter()
                .flatten();
            for d in deps {
                let time = |k: &str| {
                    d.pointer(&format!("/departureTime/{k}"))
                        .and_then(|x| x.as_str())
                        .and_then(|t| clock(t, date))
                };
                let real_s = time("timeReal");
                let Some(planned_s) = time("timePlanned").or(real_s) else {
                    continue;
                };
                // A short working names its own line and end.
                let own = |k: &str| {
                    d.pointer(&format!("/vehicle/{k}"))
                        .and_then(|x| x.as_str())
                        .map(str::trim)
                        .filter(|t| !t.is_empty())
                };
                out.push(Live {
                    diva,
                    line: own("name").unwrap_or(field("name")).to_string(),
                    toward: own("towards").unwrap_or(field("towards")).to_string(),
                    stop: stop.clone(),
                    at: (lng, lat),
                    planned_s,
                    real_s,
                });
            }
        }
    }
    Ok(out)
}

/// Ask the monitor for these stops. Call it from a worker thread.
pub fn fetch(divas: &[u32], date: Date) -> Result<Vec<Live>, GisError> {
    if divas.is_empty() {
        return Ok(Vec::new());
    }
    let query: Vec<(&str, String)> = divas
        .iter()
        .take(MAX_STOPS)
        .map(|d| ("diva", d.to_string()))
        .collect();
    let resp = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(8))
        .user_agent(crate::overpass::USER_AGENT)
        .build()
        .and_then(|c| c.get(MONITOR_URL).query(&query).send())
        .map_err(|e| GisError::Offline(format!("live times: {e}")))?;
    if !resp.status().is_success() {
        return Err(GisError::Offline(format!(
            "live times: status {}",
            resp.status().as_u16()
        )));
    }
    let body = resp
        .text()
        .map_err(|e| GisError::Offline(format!("live times: {e}")))?;
    parse_monitor(&body, date)
}

/// Words that tell two destinations apart.
fn words(t: &str) -> Vec<String> {
    t.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 4 && *w != "wien")
        .map(str::to_string)
        .collect()
}

/// Put live times into timetable rows: same stop, line and planned time
/// (within 90 s), the likelier direction by name and platform.
pub fn apply(rows: &mut [Departure], live: &[Live]) {
    let mut used = vec![false; live.len()];
    for r in rows.iter_mut() {
        let Some(diva) = diva_of(&r.stop_id) else {
            continue;
        };
        let mine = words(&r.toward);
        let best = live
            .iter()
            .enumerate()
            .filter(|(i, l)| {
                !used[*i]
                    && l.diva == diva
                    && l.line.eq_ignore_ascii_case(&r.line)
                    && l.planned_s.abs_diff(r.depart_s) <= 90
            })
            .map(|(i, l)| {
                let theirs = words(&l.toward);
                let named = mine.iter().any(|w| theirs.contains(w));
                let score = f64::from(l.planned_s.abs_diff(r.depart_s))
                    + hav(l.at, r.stop_at)
                    + if named { 0.0 } else { 200.0 };
                (i, l, score)
            })
            .min_by(|a, b| a.2.total_cmp(&b.2));
        let Some((i, l, _)) = best else { continue };
        used[i] = true;
        if let Some(real) = l.real_s {
            r.delay_s = Some(i64::from(real) as i32 - r.depart_s as i32);
            r.depart_s = real;
        }
    }
}

/// A board from live times alone, for a day the timetable does not cover:
/// each line and direction at its nearest stop.
pub fn board(live: &[Live], near: (f64, f64), radius_m: f64, net: &TransitNet) -> Vec<Departure> {
    let mut nearest: std::collections::HashMap<(&str, &str), (u32, f64)> =
        std::collections::HashMap::new();
    for l in live {
        let m = hav(near, l.at);
        if m > radius_m {
            continue;
        }
        let e = nearest
            .entry((l.line.as_str(), l.toward.as_str()))
            .or_insert((l.diva, m));
        if m < e.1 {
            *e = (l.diva, m);
        }
    }
    live.iter()
        .filter_map(|l| {
            let (diva, m) = nearest.get(&(l.line.as_str(), l.toward.as_str()))?;
            (*diva == l.diva).then(|| {
                let real = l.real_s.unwrap_or(l.planned_s);
                Departure {
                    line: l.line.clone(),
                    color: net.line_color(&l.line),
                    toward: l.toward.clone(),
                    stop: l.stop.clone(),
                    stop_id: format!("at:49:{}", l.diva - 60_200_000),
                    stop_at: l.at,
                    meters: *m,
                    walk_s: crate::transit::walk_s(*m),
                    depart_s: real,
                    delay_s: l.real_s.map(|r| r as i32 - l.planned_s as i32),
                }
            })
        })
        .collect()
}

/// A departures board with live times where they exist.
pub struct Board {
    pub rows: Vec<Departure>,
    /// Any live time among the rows.
    pub live: bool,
    /// Why live times are missing although the stops have them.
    pub trouble: Option<String>,
}

/// The next departures around `near` from `from_s` on. With `live`, stops in
/// Vienna get their live times (one request).
pub fn departures(
    net: &TransitNet,
    near: (f64, f64),
    radius_m: f64,
    from_s: u32,
    limit: usize,
    live: bool,
) -> Board {
    // Late vehicles were due before now.
    let back = if live { LATE_S } else { 0 };
    let mut rows = net.departures(near, radius_m, from_s.saturating_sub(back), limit + 200);
    let mut trouble = None;
    let divas = if live {
        net.stops_near(near, radius_m)
            .iter()
            .filter_map(|id| diva_of(id))
            .fold(Vec::new(), |mut v, d| {
                if !v.contains(&d) {
                    v.push(d);
                }
                v
            })
    } else {
        Vec::new()
    };
    if !divas.is_empty() {
        match fetch(&divas, net.date()) {
            Ok(l) if rows.is_empty() => rows = board(&l, near, radius_m, net),
            Ok(l) => apply(&mut rows, &l),
            Err(e) => trouble = Some(e.to_string()),
        }
    }
    rows.retain(|r| r.depart_s >= from_s);
    rows.sort_by(|a, b| (a.depart_s, &a.line, &a.toward).cmp(&(b.depart_s, &b.line, &b.toward)));
    rows.truncate(limit);
    Board {
        live: rows.iter().any(|r| r.delay_s.is_some()),
        rows,
        trouble,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transit::parse_date;

    /// Shape of a real answer (24 December 2026), shortened, times invented.
    const ANSWER: &str = r#"{"data":{"monitors":[
      {"locationStop":{"geometry":{"coordinates":[16.3495627,48.2256656]},"properties":{"name":"60201510","title":"Test"}},
       "lines":[{"name":"U6","towards":"Floridsdorf","departures":{"departure":[
         {"departureTime":{"timePlanned":"2026-12-24T13:16:00.000+0100","timeReal":"2026-12-24T13:18:30.000+0100"}},
         {"departureTime":{"timePlanned":"2026-12-24T13:21:00.000+0100"}}]}}]},
      {"locationStop":{"geometry":{"coordinates":[16.3494909,48.2256776]},"properties":{"name":"60201510","title":"Test"}},
       "lines":[{"name":"U6","towards":"Siebenhirten","departures":{"departure":[
         {"departureTime":{"timePlanned":"2026-12-24T13:16:00.000+0100","timeReal":"2026-12-24T13:15:40.000+0100"}},
         {"departureTime":{"timePlanned":"2026-12-25T00:10:00.000+0100","timeReal":"2026-12-25T00:10:00.000+0100"}}]}}]}
    ]},"message":{"value":"OK"}}"#;

    fn day() -> Date {
        parse_date("2026-12-24").unwrap_or_default()
    }

    fn row(toward: &str, depart_s: u32) -> Departure {
        Departure {
            line: "U6".to_string(),
            color: None,
            toward: toward.to_string(),
            stop: "Test".to_string(),
            stop_id: "at:49:1510:0:10".to_string(),
            stop_at: (16.3495, 48.2256),
            meters: 10.0,
            walk_s: 10,
            depart_s,
            delay_s: None,
        }
    }

    #[test]
    fn stop_ids_lead_to_diva_numbers() {
        assert_eq!(diva_of("at:49:1510:0:10"), Some(60_201_510));
        assert_eq!(diva_of("f2:at:49:41:0:1"), Some(60_200_041));
        assert_eq!(diva_of("at:43:1510:0:10"), None, "not Vienna");
        assert_eq!(diva_of("S1"), None);
    }

    #[test]
    fn live_times_reach_the_right_direction() -> Result<(), GisError> {
        let live = parse_monitor(ANSWER, day())?;
        assert_eq!(live.len(), 4);
        let t = |h: u32, m: u32| h * 3600 + m * 60;
        assert_eq!(live[3].planned_s, t(24, 10), "past midnight counts on");
        // Both directions are due in the same minute.
        let mut rows = [
            row("Wien Siebenhirten", t(13, 16)),
            row("Wien Floridsdorf", t(13, 16)),
            row("Wien Floridsdorf", t(13, 21)),
            row("Wien Floridsdorf", t(13, 26)),
        ];
        apply(&mut rows, &live);
        assert_eq!(rows[0].delay_s, Some(-20));
        assert_eq!(
            (rows[1].delay_s, rows[1].depart_s),
            (Some(150), t(13, 18) + 30)
        );
        assert_eq!(rows[2].delay_s, None, "no live time sent");
        assert_eq!(rows[3].delay_s, None, "not in the answer");
        Ok(())
    }

    #[test]
    fn answers_without_departures_say_why() {
        let e = parse_monitor(r#"{"message":{"value":"Too many requests"}}"#, day());
        assert!(e.is_err_and(|e| e.to_string().contains("Too many requests")));
        assert!(parse_monitor("<html>", day()).is_err());
    }
}
