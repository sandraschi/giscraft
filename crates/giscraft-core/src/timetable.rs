//! A GTFS timetable prepared for fast opening.
//!
//! Reading a big city's feed takes long (Vienna: hundreds of MB of stop
//! times, 20 seconds), but most trips repeat a few thousand patterns: the
//! same stops with the same running times, only leaving later. The prepared
//! copy keeps each pattern once and per trip only its start, line and
//! service. It is written next to the feed (`<feed>.timetable`), checked
//! against the feed's size and time, and holds every day of the feed; only
//! the trips of the asked day are unpacked.
use crate::error::GisError;
use crate::transit::{read_feeds, service_days, TransitNet};
use gtfs_structures::{
    Agency, CalendarDate, Exception, Frequency, Gtfs, PickupDropOffType, Route, Stop, StopTime,
    Trip,
};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
struct PStop {
    id: String,
    name: Option<String>,
    parent: Option<String>,
    at: Option<(f64, f64)>,
}

#[derive(Serialize, Deserialize)]
struct PRoute {
    id: String,
    short: Option<String>,
    long: Option<String>,
    color: Option<(u8, u8, u8)>,
}

/// One stop of a pattern; times count from the trip's start.
#[derive(Serialize, Deserialize, PartialEq, Eq, Hash)]
struct PCall {
    stop: u32,
    arrive: Option<u32>,
    depart: Option<u32>,
    no_pickup: bool,
    no_drop_off: bool,
    headsign: Option<u32>,
}

#[derive(Serialize, Deserialize)]
struct PTrip {
    pattern: u32,
    start: u32,
    service: u32,
    route: u32,
    headsign: Option<u32>,
    /// (first, last, every) seconds.
    frequencies: Vec<(u32, u32, u32)>,
}

#[derive(Serialize, Deserialize)]
struct Packed {
    version: u32,
    /// Size and time of every feed it was made from.
    sources: Vec<(u64, u64)>,
    timezone: String,
    stops: Vec<PStop>,
    routes: Vec<PRoute>,
    /// Service id and the days it runs (days since 1970, ascending).
    services: Vec<(String, Vec<i32>)>,
    texts: Vec<String>,
    patterns: Vec<Vec<PCall>>,
    trips: Vec<PTrip>,
}

/// A timetable for any of its days.
pub struct Timetable {
    p: Packed,
}

/// Days since 1970-01-01.
pub(crate) fn day_number(d: Date) -> i32 {
    let at = d.at(0, 0, 0, 0).to_zoned(jiff::tz::TimeZone::UTC);
    at.map_or(0, |z| (z.timestamp().as_second() / 86_400) as i32)
}

pub(crate) fn date_of(day: i32) -> Option<Date> {
    jiff::Timestamp::from_second(i64::from(day) * 86_400)
        .ok()
        .map(|t| t.to_zoned(jiff::tz::TimeZone::UTC).date())
}

/// Size and modification time of a feed (a folder: over its files).
fn stamp(path: &Path) -> Result<(u64, u64), GisError> {
    let io = |e: std::io::Error| GisError::InvalidInput(format!("{}: {e}", path.display()));
    let secs = |m: &std::fs::Metadata| {
        m.modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs())
    };
    let m = std::fs::metadata(path).map_err(io)?;
    if !m.is_dir() {
        return Ok((m.len(), secs(&m)));
    }
    let (mut len, mut time) = (0, 0);
    for e in std::fs::read_dir(path).map_err(io)? {
        let m = e.and_then(|e| e.metadata()).map_err(io)?;
        if m.is_file() {
            len += m.len();
            time = time.max(secs(&m));
        }
    }
    Ok((len, time))
}

/// Where the prepared copy of these feeds goes: next to the first one.
pub fn prepared_path(feeds: &[PathBuf]) -> Option<PathBuf> {
    let first = feeds.first()?;
    let names: Vec<String> = feeds
        .iter()
        .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
        .collect();
    let mut name = names.join("+");
    if name.len() > 120 {
        name = format!("{}+{}", names.first()?, names.len() - 1);
    }
    Some(first.with_file_name(format!("{name}.timetable")))
}

/// Gives each distinct text a number.
#[derive(Default)]
struct Texts {
    list: Vec<String>,
    known: HashMap<String, u32>,
}

impl Texts {
    fn add(&mut self, t: &Option<String>) -> Option<u32> {
        let t = t.as_ref().filter(|t| !t.trim().is_empty())?;
        if let Some(i) = self.known.get(t) {
            return Some(*i);
        }
        let i = self.list.len() as u32;
        self.list.push(t.clone());
        self.known.insert(t.clone(), i);
        Some(i)
    }
}

fn pack(g: &Gtfs, sources: Vec<(u64, u64)>) -> Packed {
    let mut stops: Vec<&Arc<Stop>> = g.stops.values().collect();
    stops.sort_by(|a, b| a.id.cmp(&b.id));
    let stop_no: HashMap<&str, u32> = stops
        .iter()
        .enumerate()
        .map(|(i, s)| (s.id.as_str(), i as u32))
        .collect();
    let mut routes: Vec<&Route> = g.routes.values().collect();
    routes.sort_by(|a, b| a.id.cmp(&b.id));
    let route_no: HashMap<&str, u32> = routes
        .iter()
        .enumerate()
        .map(|(i, r)| (r.id.as_str(), i as u32))
        .collect();
    let mut services: Vec<(String, Vec<i32>)> = service_days(g).into_iter().collect();
    services.sort();
    let service_no: HashMap<String, u32> = services
        .iter()
        .enumerate()
        .map(|(i, (id, _))| (id.clone(), i as u32))
        .collect();
    let mut texts = Texts::default();
    let mut patterns: Vec<Vec<PCall>> = Vec::new();
    let mut pattern_no: HashMap<Vec<PCall>, u32> = HashMap::new();
    let mut trips = Vec::with_capacity(g.trips.len());
    for t in g.trips.values() {
        let (Some(&service), Some(&route)) = (
            service_no.get(&t.service_id),
            route_no.get(t.route_id.as_str()),
        ) else {
            continue; // never runs
        };
        let Some(start) = t
            .stop_times
            .iter()
            .flat_map(|s| [s.arrival_time, s.departure_time])
            .flatten()
            .min()
        else {
            continue;
        };
        let calls: Vec<PCall> = t
            .stop_times
            .iter()
            .filter_map(|s| {
                Some(PCall {
                    stop: *stop_no.get(s.stop.id.as_str())?,
                    arrive: s.arrival_time.map(|x| x - start),
                    depart: s.departure_time.map(|x| x - start),
                    no_pickup: s.pickup_type == PickupDropOffType::NotAvailable,
                    no_drop_off: s.drop_off_type == PickupDropOffType::NotAvailable,
                    headsign: texts.add(&s.stop_headsign),
                })
            })
            .collect();
        let pattern = match pattern_no.get(&calls) {
            Some(i) => *i,
            None => {
                let i = pattern_no.len() as u32;
                pattern_no.insert(calls, i);
                i
            }
        };
        trips.push(PTrip {
            pattern,
            start,
            service,
            route,
            headsign: texts.add(&t.trip_headsign),
            frequencies: t
                .frequencies
                .iter()
                .map(|f| (f.start_time, f.end_time, f.headway_secs))
                .collect(),
        });
    }
    let mut numbered: Vec<(u32, Vec<PCall>)> =
        pattern_no.into_iter().map(|(c, i)| (i, c)).collect();
    numbered.sort_by_key(|(i, _)| *i);
    patterns.extend(numbered.into_iter().map(|(_, c)| c));
    let full = |t: &Option<String>| t.clone().filter(|t| !t.trim().is_empty());
    Packed {
        version: VERSION,
        sources,
        timezone: crate::transit::feed_timezone(g),
        stops: stops
            .iter()
            .map(|s| PStop {
                id: s.id.clone(),
                name: s.name.clone(),
                parent: s.parent_station.clone(),
                at: s.longitude.zip(s.latitude),
            })
            .collect(),
        routes: routes
            .iter()
            .map(|r| PRoute {
                id: r.id.clone(),
                short: full(&r.short_name),
                long: full(&r.long_name),
                color: r.color.map(|c| (c.r, c.g, c.b)),
            })
            .collect(),
        services,
        texts: texts.list,
        patterns,
        trips,
    }
}

impl Timetable {
    /// Prepare a feed already read with `read_feeds`.
    pub fn from_feed(g: &Gtfs) -> Self {
        Self {
            p: pack(g, Vec::new()),
        }
    }

    /// Open the feeds: from the prepared copy when it fits them, else read
    /// them and write the copy. The flag tells whether the copy was used.
    pub fn open(feeds: &[PathBuf]) -> Result<(Self, bool), GisError> {
        if feeds.is_empty() {
            return Err(GisError::InvalidInput("no GTFS feed given".to_string()));
        }
        let sources: Vec<(u64, u64)> = feeds.iter().map(|p| stamp(p)).collect::<Result<_, _>>()?;
        let places = prepared_path(feeds)
            .map(crate::setup::copy_places)
            .unwrap_or_default();
        let fits = |p: &Packed| p.version == VERSION && p.sources == sources;
        if let Some(p) = places
            .iter()
            .filter_map(|p| std::fs::read(p).ok())
            .filter_map(|b| postcard::from_bytes::<Packed>(&b).ok())
            .find(fits)
        {
            return Ok((Self { p }, true));
        }
        let p = pack(&read_feeds(feeds)?, sources);
        // A copy that cannot be written only costs time next run.
        if let (Some(path), Ok(bytes)) = (places.first(), postcard::to_stdvec(&p)) {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let part = path.with_extension("timetable.part");
            if std::fs::write(&part, bytes).is_ok() {
                let _ = std::fs::rename(&part, path);
            }
        }
        Ok((Self { p }, false))
    }

    /// The time zone of the timetable, e.g. "Europe/Vienna".
    pub fn timezone(&self) -> &str {
        &self.p.timezone
    }

    /// First and last day with any service.
    pub fn coverage(&self) -> Option<(Date, Date)> {
        let days = || self.p.services.iter().map(|(_, d)| d);
        let first = days().filter_map(|d| d.first()).min()?;
        let last = days().filter_map(|d| d.last()).max()?;
        date_of(*first).zip(date_of(*last))
    }

    /// The network of one day (with the runs of the day before that go past
    /// midnight).
    pub fn net(&self, date: Date) -> Result<TransitNet, GisError> {
        TransitNet::with_coverage(self.unpack(date), date, self.coverage())
    }

    fn unpack(&self, date: Date) -> Gtfs {
        let p = &self.p;
        let day = day_number(date);
        let stops: Vec<Arc<Stop>> = p
            .stops
            .iter()
            .map(|s| {
                Arc::new(Stop {
                    id: s.id.clone(),
                    name: s.name.clone(),
                    parent_station: s.parent.clone(),
                    longitude: s.at.map(|a| a.0),
                    latitude: s.at.map(|a| a.1),
                    ..Stop::default()
                })
            })
            .collect();
        let mut g = Gtfs {
            agencies: vec![Agency {
                timezone: p.timezone.clone(),
                ..Agency::default()
            }],
            stops: stops.iter().map(|s| (s.id.clone(), s.clone())).collect(),
            routes: p
                .routes
                .iter()
                .map(|r| {
                    let route = Route {
                        id: r.id.clone(),
                        short_name: r.short.clone(),
                        long_name: r.long.clone(),
                        color: r.color.map(|(r, g, b)| (r, g, b).into()),
                        ..Route::default()
                    };
                    (r.id.clone(), route)
                })
                .collect(),
            ..Gtfs::default()
        };
        let runs: Vec<bool> = p
            .services
            .iter()
            .map(|(id, days)| {
                let on: Vec<CalendarDate> = [day - 1, day]
                    .iter()
                    .filter(|d| days.binary_search(d).is_ok())
                    .filter_map(|d| {
                        Some(CalendarDate {
                            service_id: id.clone(),
                            date: date_of(*d)?.to_string().parse().ok()?,
                            exception_type: Exception::Added,
                        })
                    })
                    .collect();
                let any = !on.is_empty();
                if any {
                    g.calendar_dates.insert(id.clone(), on);
                }
                any
            })
            .collect();
        let text = |i: Option<u32>| i.and_then(|i| p.texts.get(i as usize).cloned());
        let kind = |no: bool| {
            if no {
                PickupDropOffType::NotAvailable
            } else {
                PickupDropOffType::Regular
            }
        };
        for (n, t) in p.trips.iter().enumerate() {
            if !runs.get(t.service as usize).copied().unwrap_or(false) {
                continue;
            }
            let (Some(calls), Some(route), Some((service, _))) = (
                p.patterns.get(t.pattern as usize),
                p.routes.get(t.route as usize),
                p.services.get(t.service as usize),
            ) else {
                continue;
            };
            let id = format!("t{n}");
            let stop_times = calls
                .iter()
                .enumerate()
                .filter_map(|(i, c)| {
                    Some(StopTime {
                        stop: stops.get(c.stop as usize)?.clone(),
                        arrival_time: c.arrive.map(|x| t.start + x),
                        departure_time: c.depart.map(|x| t.start + x),
                        pickup_type: kind(c.no_pickup),
                        drop_off_type: kind(c.no_drop_off),
                        stop_sequence: i as u32 + 1,
                        stop_headsign: text(c.headsign),
                        ..StopTime::default()
                    })
                })
                .collect();
            g.trips.insert(
                id.clone(),
                Trip {
                    id,
                    service_id: service.clone(),
                    route_id: route.id.clone(),
                    trip_headsign: text(t.headsign),
                    stop_times,
                    frequencies: t
                        .frequencies
                        .iter()
                        .map(|&(start_time, end_time, headway_secs)| Frequency {
                            start_time,
                            end_time,
                            headway_secs,
                            exact_times: None,
                        })
                        .collect(),
                    ..Trip::default()
                },
            );
        }
        g
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transit::{parse_date, testfeed};

    #[test]
    fn day_numbers_go_both_ways() {
        for d in ["1970-01-01", "2026-12-24", "2028-02-29"] {
            let date = parse_date(d).unwrap_or_default();
            assert_eq!(date_of(day_number(date)), Some(date));
        }
        assert_eq!(day_number(parse_date("1970-01-03").unwrap_or_default()), 2);
    }

    #[test]
    fn the_prepared_copy_gives_the_same_answers() -> Result<(), GisError> {
        let dir = testfeed("prepared")?;
        let feeds = [dir.clone()];
        let date =
            parse_date("2026-12-07").ok_or_else(|| GisError::InvalidInput("date".to_string()))?;
        let (first, used) = Timetable::open(&feeds)?;
        assert!(!used, "nothing prepared yet");
        let (second, used) = Timetable::open(&feeds)?;
        assert!(used, "the copy is used the second time");
        let plain = TransitNet::load(&dir, date)?;
        let (from, to, leave) = ((139.7005, 35.7), (139.7405, 35.7205), 7 * 3600 + 58 * 60);
        for t in [&first, &second] {
            assert_eq!(t.timezone(), "Asia/Tokyo");
            assert_eq!(
                t.coverage().map(|(a, b)| (a.to_string(), b.to_string())),
                Some(("2026-01-01".to_string(), "2026-12-31".to_string()))
            );
            let net = t.net(date)?;
            assert_eq!(net.plan(from, to, leave)?, plain.plan(from, to, leave)?);
            assert_eq!(
                net.departures(from, 5_000.0, leave, 20),
                plain.departures(from, 5_000.0, leave, 20)
            );
            assert!(net.day_note().is_none());
            let late = parse_date("2027-02-01").unwrap_or_default();
            let note = t.net(late)?.day_note().map(|n| n.to_string());
            assert_eq!(
                note.as_deref(),
                Some("this timetable ended on 2026-12-31; get the current one")
            );
        }
        // Twenty-four trips, two patterns.
        assert_eq!((second.p.trips.len(), second.p.patterns.len()), (24, 2));
        // A changed feed is read again.
        std::fs::write(dir.join("extra.txt"), "x")
            .map_err(|e| GisError::Protocol(e.to_string()))?;
        assert!(!Timetable::open(&feeds)?.1);
        if let Some(p) = prepared_path(&feeds) {
            let _ = std::fs::remove_file(p);
        }
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}
