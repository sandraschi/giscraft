//! Public transport trips from GTFS timetables: walk to a stop, ride, maybe
//! change, walk to the destination.
//!
//! The timetable search is RAPTOR (`vulture`) over one GTFS feed for one
//! service day; the feed is read with `gtfs-structures`. Start and
//! destination connect to every stop within `ACCESS_M` (straight line times
//! `DETOUR` at walking speed), and transfers walk between stops up to
//! `TRANSFER_M` apart. A trip that is not faster than walking is reported as
//! a walk. With a `Walker` (the street router over an OSM extract) the walks
//! to the first stop and from the last stop are timed on streets and drawn
//! along them; without one they are straight lines times `DETOUR`.
//!
//! Several feeds can be read at once (`read_feeds`): each feed's ids get a
//! prefix so they cannot collide, and walking transfers connect stops of
//! different feeds (train to bus).
//!
//! Tokyo: Toei (subway lines, Nippori-Toneri Liner, Arakawa tram) publishes
//! its GTFS without a key (CC-BY-4.0, public transport open data centre);
//! Tokyo Metro needs a free developer key.
use crate::error::GisError;
use crate::routing::{hav, WALK_KMH};
use gtfs_structures::Gtfs;
use jiff::civil::Date;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vulture::gtfs::GtfsTimetable;
use vulture::{Duration, SecondOfDay, StopIdx, Timetable};

/// Stops this close to the start or destination are reachable on foot.
pub const ACCESS_M: f64 = 1_200.0;
/// Walking transfers between stops up to this far apart.
pub const TRANSFER_M: f64 = 400.0;
/// Street distance is about this much longer than the straight line.
pub const DETOUR: f64 = 1.3;

pub(crate) fn walk_s(m: f64) -> u32 {
    (m * DETOUR / (WALK_KMH / 3.6)).round() as u32
}

/// One part of a trip.
#[derive(Debug, Clone, PartialEq)]
pub enum Leg {
    Walk {
        from: String,
        to: String,
        meters: f64,
        depart_s: u32,
        arrive_s: u32,
        coords: Vec<(f64, f64)>,
    },
    Ride {
        line: String,
        /// "#RRGGBB" when the feed gives one.
        color: Option<String>,
        headsign: Option<String>,
        board: String,
        alight: String,
        stops: usize,
        depart_s: u32,
        arrive_s: u32,
        coords: Vec<(f64, f64)>,
    },
}

impl Leg {
    pub fn depart_s(&self) -> u32 {
        match self {
            Leg::Walk { depart_s, .. } | Leg::Ride { depart_s, .. } => *depart_s,
        }
    }
    pub fn arrive_s(&self) -> u32 {
        match self {
            Leg::Walk { arrive_s, .. } | Leg::Ride { arrive_s, .. } => *arrive_s,
        }
    }
    pub fn coords(&self) -> &[(f64, f64)] {
        match self {
            Leg::Walk { coords, .. } | Leg::Ride { coords, .. } => coords,
        }
    }
}

/// A planned trip.
#[derive(Debug, Clone, PartialEq)]
pub struct Trip {
    pub legs: Vec<Leg>,
    pub depart_s: u32,
    pub arrive_s: u32,
}

/// "09:05" (hours past 24 stay, as in GTFS: "25:10").
pub fn hhmm(s: u32) -> String {
    format!("{:02}:{:02}", s / 3600, (s % 3600) / 60)
}

/// "HH:MM" or "HH:MM:SS" to seconds of the day.
pub fn parse_hhmm(text: &str) -> Option<u32> {
    let mut it = text.trim().split(':');
    let h: u32 = it.next()?.trim().parse().ok()?;
    let m: u32 = it.next()?.trim().parse().ok()?;
    let s: u32 = it.next().map_or(Some(0), |s| s.trim().parse().ok())?;
    (h < 48 && m < 60 && s < 60).then_some(h * 3600 + m * 60 + s)
}

/// "2026-12-24" to a date.
pub fn parse_date(text: &str) -> Option<Date> {
    text.trim().parse().ok()
}

/// The present date and second of the day in the feed's time zone.
pub fn now_in(tz: &str) -> Result<(Date, u32), GisError> {
    let zone = jiff::tz::TimeZone::get(tz)
        .map_err(|e| GisError::InvalidInput(format!("time zone {tz}: {e}")))?;
    let now = jiff::Timestamp::now().to_zoned(zone);
    let t = now.time();
    Ok((
        now.date(),
        t.hour() as u32 * 3600 + t.minute() as u32 * 60 + t.second() as u32,
    ))
}

impl Trip {
    pub fn minutes(&self) -> u32 {
        (self.arrive_s.saturating_sub(self.depart_s) + 30) / 60
    }

    /// "34 min, 09:02 to 09:36: walk 5 min, Oedo line Roppongi to Ueno-okachimachi (6 stops), walk 7 min"
    pub fn describe(&self) -> String {
        let parts: Vec<String> = self
            .legs
            .iter()
            .map(|l| match l {
                Leg::Walk {
                    depart_s, arrive_s, ..
                } => {
                    format!(
                        "walk {} min",
                        ((arrive_s.saturating_sub(*depart_s)) + 30) / 60
                    )
                }
                Leg::Ride {
                    line,
                    board,
                    alight,
                    stops,
                    ..
                } => {
                    format!("{line} {board} to {alight} ({stops} stops)")
                }
            })
            .collect();
        format!(
            "{} min, {} to {}: {}",
            self.minutes(),
            hhmm(self.depart_s),
            hhmm(self.arrive_s),
            parts.join(", ")
        )
    }
}

/// Fill stop times the feed leaves empty: a missing departure takes the
/// arrival and vice versa, and a stop with neither is interpolated between
/// its timed neighbours (GTFS allows untimed stops; Toei leaves the
/// departure empty at the last stop of some trips). Returns how many stop
/// times were filled.
pub fn fill_stop_times(gtfs: &mut Gtfs) -> usize {
    let mut filled = 0;
    for trip in gtfs.trips.values_mut() {
        let st = &mut trip.stop_times;
        for t in st.iter_mut() {
            match (t.arrival_time, t.departure_time) {
                (Some(a), None) => {
                    t.departure_time = Some(a);
                    filled += 1;
                }
                (None, Some(d)) => {
                    t.arrival_time = Some(d);
                    filled += 1;
                }
                _ => {}
            }
        }
        let timed: Vec<(usize, u32)> = st
            .iter()
            .enumerate()
            .filter_map(|(i, t)| t.departure_time.map(|d| (i, d)))
            .collect();
        for w in timed.windows(2) {
            let ((i0, t0), (i1, t1)) = (w[0], w[1]);
            for (k, t) in st.iter_mut().enumerate().take(i1).skip(i0 + 1) {
                let v = t0
                    + ((t1.saturating_sub(t0)) as u64 * (k - i0) as u64 / (i1 - i0) as u64) as u32;
                t.arrival_time = Some(v);
                t.departure_time = Some(v);
                filled += 1;
            }
        }
    }
    filled
}

/// Read a GTFS zip or folder (stop times without a time are filled).
pub fn read_feed(path: &Path) -> Result<Gtfs, GisError> {
    let p = path
        .to_str()
        .ok_or_else(|| GisError::InvalidInput("GTFS path is not valid UTF-8".to_string()))?;
    let mut gtfs =
        Gtfs::new(p).map_err(|e| GisError::Protocol(format!("GTFS {}: {e}", path.display())))?;
    fill_stop_times(&mut gtfs);
    Ok(gtfs)
}

/// The feed's time zone (first agency), e.g. "Asia/Tokyo".
pub fn feed_timezone(gtfs: &Gtfs) -> String {
    gtfs.agencies
        .first()
        .map_or_else(|| "UTC".to_string(), |a| a.timezone.clone())
}

/// Walks between two points along streets: (geometry, metres), or None when
/// the street network does not connect them.
pub type Walker<'a> = &'a dyn Fn((f64, f64), (f64, f64)) -> Option<(Vec<(f64, f64)>, f64)>;

/// At most this many nearby stops get a street-routed access walk.
pub const MAX_ACCESS_STOPS: usize = 30;

/// Give every id of `g` the prefix `p` (stops, parent stations, routes,
/// trips, services, shapes), so several feeds can share one timetable.
fn prefix_feed(g: &mut Gtfs, p: &str) {
    let pre = |id: &str| format!("{p}{id}");
    let mut stops: HashMap<String, Arc<gtfs_structures::Stop>> =
        HashMap::with_capacity(g.stops.len());
    for (id, st) in g.stops.drain() {
        let mut s = (*st).clone();
        s.id = pre(&s.id);
        s.parent_station = s.parent_station.as_deref().map(pre);
        stops.insert(pre(&id), Arc::new(s));
    }
    let mut trips = HashMap::with_capacity(g.trips.len());
    for (id, mut t) in g.trips.drain() {
        t.id = pre(&t.id);
        t.route_id = pre(&t.route_id);
        t.service_id = pre(&t.service_id);
        t.shape_id = t.shape_id.as_deref().map(pre);
        for st in &mut t.stop_times {
            if let Some(new) = stops.get(&pre(&st.stop.id)) {
                st.stop = new.clone();
            }
        }
        trips.insert(pre(&id), t);
    }
    let routes = g
        .routes
        .drain()
        .map(|(id, mut r)| {
            r.id = pre(&r.id);
            (pre(&id), r)
        })
        .collect();
    let calendar = g
        .calendar
        .drain()
        .map(|(id, mut c)| {
            c.id = pre(&c.id);
            (pre(&id), c)
        })
        .collect();
    let calendar_dates = g
        .calendar_dates
        .drain()
        .map(|(id, mut v)| {
            for d in &mut v {
                d.service_id = pre(&d.service_id);
            }
            (pre(&id), v)
        })
        .collect();
    let shapes = g
        .shapes
        .drain()
        .map(|(id, mut v)| {
            for sh in &mut v {
                sh.id = pre(&sh.id);
            }
            (pre(&id), v)
        })
        .collect();
    g.stops = stops;
    g.trips = trips;
    g.routes = routes;
    g.calendar = calendar;
    g.calendar_dates = calendar_dates;
    g.shapes = shapes;
}

/// Read one or more GTFS feeds as one. One feed is read as it is; with
/// several, each feed's ids get the prefix `f1:`, `f2:` ... The first
/// feed's agency (and so its time zone) comes first.
pub fn read_feeds(paths: &[PathBuf]) -> Result<Gtfs, GisError> {
    let Some((first, rest)) = paths.split_first() else {
        return Err(GisError::InvalidInput("no GTFS feed given".to_string()));
    };
    let mut base = read_feed(first)?;
    if rest.is_empty() {
        return Ok(base);
    }
    prefix_feed(&mut base, "f1:");
    for (i, path) in rest.iter().enumerate() {
        let mut g = read_feed(path)?;
        prefix_feed(&mut g, &format!("f{}:", i + 2));
        base.stops.extend(g.stops);
        base.trips.extend(g.trips);
        base.routes.extend(g.routes);
        base.calendar.extend(g.calendar);
        base.calendar_dates.extend(g.calendar_dates);
        base.shapes.extend(g.shapes);
        base.agencies.extend(g.agencies);
    }
    Ok(base)
}

/// Split "a.zip;b.zip" (also with newlines) into paths.
pub fn split_feeds(text: &str) -> Vec<PathBuf> {
    text.split([';', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .collect()
}

/// A feed prepared for one service day.
pub struct TransitNet {
    gtfs: Gtfs,
    tt: GtfsTimetable,
    /// Stops with coordinates (the timetable index and lng/lat).
    stops: Vec<(StopIdx, String, (f64, f64))>,
    date: Date,
    /// First and last day with service in the whole timetable.
    coverage: Option<(Date, Date)>,
}

impl TransitNet {
    /// Read a GTFS zip or folder and prepare `date`'s services.
    pub fn load(path: &Path, date: Date) -> Result<Self, GisError> {
        Self::from_feed(read_feed(path)?, date)
    }

    /// Prepare `date`'s services of a feed already read with `read_feed`.
    pub fn from_feed(gtfs: Gtfs, date: Date) -> Result<Self, GisError> {
        let coverage = coverage_of(&gtfs);
        Self::with_coverage(gtfs, date, coverage)
    }

    /// As `from_feed`, for a feed that holds only this day's trips.
    pub(crate) fn with_coverage(
        gtfs: Gtfs,
        date: Date,
        coverage: Option<(Date, Date)>,
    ) -> Result<Self, GisError> {
        let tt = GtfsTimetable::new(&gtfs, date)
            .map_err(|e| GisError::Protocol(format!("GTFS timetable: {e}")))?
            .with_walking_footpaths(&gtfs, TRANSFER_M, WALK_KMH / 3.6 / DETOUR);
        let stops = gtfs
            .stops
            .values()
            .filter_map(|s| {
                let idx = tt.stop_idx(&s.id)?;
                Some((idx, s.id.clone(), (s.longitude?, s.latitude?)))
            })
            .collect::<Vec<_>>();
        if stops.is_empty() {
            return Err(GisError::InvalidInput(
                "the GTFS feed has no stops with coordinates".to_string(),
            ));
        }
        Ok(Self {
            gtfs,
            tt,
            stops,
            date,
            coverage,
        })
    }

    /// Set when the timetable does not reach the asked day.
    pub fn day_note(&self) -> Option<DayNote> {
        match self.coverage {
            Some((_, last)) if self.date > last => Some(DayNote::Ended(last)),
            Some((first, _)) if self.date < first => Some(DayNote::Starts(first)),
            Some(_) => None,
            None => Some(DayNote::Empty),
        }
    }

    /// Stop ids within `radius_m` of a point, nearest first.
    pub fn stops_near(&self, near: (f64, f64), radius_m: f64) -> Vec<&str> {
        let mut v: Vec<(&str, f64)> = self
            .stops
            .iter()
            .map(|(_, id, q)| (id.as_str(), hav(near, *q)))
            .filter(|(_, m)| *m <= radius_m)
            .collect();
        v.sort_by(|a, b| a.1.total_cmp(&b.1));
        v.into_iter().map(|(id, _)| id).collect()
    }

    /// "#RRGGBB" of a line by its short name.
    pub fn line_color(&self, line: &str) -> Option<String> {
        self.gtfs
            .routes
            .values()
            .find(|r| r.short_name.as_deref() == Some(line))
            .and_then(|r| r.color)
            .map(|c| format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b))
    }

    /// The feed's time zone (first agency), e.g. "Asia/Tokyo".
    pub fn timezone(&self) -> String {
        self.gtfs
            .agencies
            .first()
            .map_or_else(|| "UTC".to_string(), |a| a.timezone.clone())
    }

    pub fn date(&self) -> Date {
        self.date
    }

    pub fn stop_count(&self) -> usize {
        self.stops.len()
    }

    fn stop_name(&self, idx: StopIdx) -> String {
        let id = self.tt.stop_id(idx);
        self.gtfs
            .stops
            .get(id)
            .and_then(|s| s.name.clone())
            .unwrap_or_else(|| id.to_string())
    }

    fn stop_pos(&self, idx: StopIdx) -> Option<(f64, f64)> {
        let s = self.gtfs.stops.get(self.tt.stop_id(idx))?;
        Some((s.longitude?, s.latitude?))
    }

    /// Stops within `ACCESS_M` (straight line) of `p`, nearest first, with
    /// the walk to or from each: along streets with a walker, else a straight
    /// line times `DETOUR`. Stops the streets do not reach are left out.
    fn access(&self, p: (f64, f64), walker: Option<Walker<'_>>, outbound: bool) -> Vec<Access> {
        let mut near: Vec<(StopIdx, (f64, f64), f64)> = self
            .stops
            .iter()
            .map(|(idx, _, q)| (*idx, *q, hav(p, *q)))
            .filter(|(_, _, m)| *m <= ACCESS_M)
            .collect();
        near.sort_by(|a, b| a.2.total_cmp(&b.2));
        near.truncate(MAX_ACCESS_STOPS);
        near.into_iter()
            .filter_map(|(stop, q, m)| {
                let (coords, meters, street) = match walker {
                    Some(w) => {
                        let (c, m) = if outbound { w(p, q)? } else { w(q, p)? };
                        (c, m, true)
                    }
                    None => (if outbound { vec![p, q] } else { vec![q, p] }, m, false),
                };
                let secs = if street {
                    (meters / (WALK_KMH / 3.6)).round() as u32
                } else {
                    walk_s(meters)
                };
                (meters <= ACCESS_M * 1.6).then_some(Access {
                    stop,
                    coords,
                    meters,
                    secs,
                })
            })
            .collect()
    }

    fn walk_leg(from: (&str, (f64, f64)), to: (&str, (f64, f64)), depart_s: u32) -> Leg {
        let meters = hav(from.1, to.1);
        Leg::Walk {
            from: from.0.to_string(),
            to: to.0.to_string(),
            meters,
            depart_s,
            arrive_s: depart_s + walk_s(meters),
            coords: vec![from.1, to.1],
        }
    }

    /// A walk between stops (a transfer), along streets when a walker is given.
    fn transfer_leg(
        &self,
        a: StopIdx,
        b: StopIdx,
        depart_s: u32,
        walker: Option<Walker<'_>>,
    ) -> Leg {
        let (pa, pb) = (
            self.stop_pos(a).unwrap_or_default(),
            self.stop_pos(b).unwrap_or_default(),
        );
        let (na, nb) = (self.stop_name(a), self.stop_name(b));
        match walker.and_then(|w| w(pa, pb)) {
            Some((coords, meters)) => Leg::Walk {
                from: na,
                to: nb,
                meters,
                depart_s,
                arrive_s: depart_s + (meters / (WALK_KMH / 3.6)).round() as u32,
                coords,
            },
            None => Self::walk_leg((&na, pa), (&nb, pb), depart_s),
        }
    }

    /// Stop positions of `trip_id` from `board` to `alight`.
    fn ride_coords(&self, trip_id: &str, board: &str, alight: &str) -> (Vec<(f64, f64)>, usize) {
        let Some(trip) = self.gtfs.trips.get(trip_id) else {
            return (Vec::new(), 0);
        };
        let mut on = false;
        let mut pts = Vec::new();
        for st in &trip.stop_times {
            if !on && st.stop.id == board {
                on = true;
            }
            if on {
                if let (Some(x), Some(y)) = (st.stop.longitude, st.stop.latitude) {
                    pts.push((x, y));
                }
                if st.stop.id == alight {
                    break;
                }
            }
        }
        let stops = pts.len().saturating_sub(1);
        (pts, stops)
    }

    /// Plan from `from` to `to` (lng/lat), leaving at `depart_s` seconds of
    /// the service day, with straight-line walks.
    pub fn plan(&self, from: (f64, f64), to: (f64, f64), depart_s: u32) -> Result<Trip, GisError> {
        self.plan_with(from, to, depart_s, None)
    }

    /// Plan with an optional street walker for the walks.
    pub fn plan_with(
        &self,
        from: (f64, f64),
        to: (f64, f64),
        depart_s: u32,
        walker: Option<Walker<'_>>,
    ) -> Result<Trip, GisError> {
        let walk_only = match walker.and_then(|w| w(from, to)) {
            Some((coords, meters)) => {
                let arrive_s = depart_s + (meters / (WALK_KMH / 3.6)).round() as u32;
                Trip {
                    legs: vec![Leg::Walk {
                        from: "start".to_string(),
                        to: "destination".to_string(),
                        meters,
                        depart_s,
                        arrive_s,
                        coords,
                    }],
                    depart_s,
                    arrive_s,
                }
            }
            None => Trip {
                legs: vec![Self::walk_leg(
                    ("start", from),
                    ("destination", to),
                    depart_s,
                )],
                depart_s,
                arrive_s: depart_s + walk_s(hav(from, to)),
            },
        };
        let origins = self.access(from, walker, true);
        let targets = self.access(to, walker, false);
        if origins.is_empty() || targets.is_empty() {
            let which = if origins.is_empty() {
                "start"
            } else {
                "destination"
            };
            if hav(from, to) <= 3.0 * ACCESS_M {
                return Ok(walk_only);
            }
            return Err(GisError::InvalidInput(format!(
                "no stop of this timetable within {:.1} km of the {which}",
                ACCESS_M / 1000.0
            )));
        }
        let from_ep: Vec<(StopIdx, Duration)> = origins
            .iter()
            .map(|a| (a.stop, Duration::from_secs(a.secs)))
            .collect();
        let to_ep: Vec<(StopIdx, Duration)> = targets
            .iter()
            .map(|a| (a.stop, Duration::from_secs(a.secs)))
            .collect();
        let journeys = self
            .tt
            .query()
            .from(from_ep)
            .to(to_ep)
            .max_transfers(6u8)
            .depart_at(SecondOfDay::from_secs(depart_s))
            .run();
        let best = journeys
            .iter()
            .min_by_key(|j| (j.arrival().as_secs(), j.plan.len()));
        let Some(j) = best else {
            if hav(from, to) <= 3.0 * ACCESS_M {
                return Ok(walk_only);
            }
            return Err(GisError::InvalidInput(match self.day_note() {
                Some(n) => n.to_string(),
                None => format!(
                    "no connection after {} on {} in this timetable",
                    hhmm(depart_s),
                    self.date
                ),
            }));
        };
        if j.arrival().as_secs() >= walk_only.arrive_s {
            return Ok(walk_only);
        }
        let Some(first) = origins.iter().find(|a| a.stop == j.origin) else {
            return Err(GisError::Protocol(
                "journey starts at an unknown stop".to_string(),
            ));
        };
        let timed = j
            .with_timing(
                &self.tt,
                SecondOfDay::from_secs(depart_s),
                Duration::from_secs(first.secs),
            )
            .map_err(|e| GisError::Protocol(format!("trip reconstruction: {e:?}")))?;
        let mut legs = vec![Leg::Walk {
            from: "start".to_string(),
            to: self.stop_name(j.origin),
            meters: first.meters,
            depart_s,
            arrive_s: depart_s + first.secs,
            coords: first.coords.clone(),
        }];
        let mut here = (j.origin, depart_s + first.secs);
        for t in &timed {
            if t.board != here.0 {
                legs.push(self.transfer_leg(here.0, t.board, here.1, walker));
            }
            let trip_id = self.tt.trip_id(t.trip).to_string();
            let route = self
                .gtfs
                .trips
                .get(&trip_id)
                .and_then(|tr| self.gtfs.routes.get(&tr.route_id));
            let line = route
                .and_then(|r| {
                    r.long_name
                        .clone()
                        .filter(|n| !n.is_empty())
                        .or_else(|| r.short_name.clone())
                })
                .unwrap_or_else(|| self.tt.route_id(t.route).to_string());
            let color = route
                .and_then(|r| r.color)
                .map(|c| format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b));
            let headsign = self
                .gtfs
                .trips
                .get(&trip_id)
                .and_then(|tr| tr.trip_headsign.clone());
            let (coords, stops) = self.ride_coords(
                &trip_id,
                self.tt.stop_id(t.board),
                self.tt.stop_id(t.alight),
            );
            legs.push(Leg::Ride {
                line,
                color,
                headsign,
                board: self.stop_name(t.board),
                alight: self.stop_name(t.alight),
                stops,
                depart_s: t.depart.as_secs(),
                arrive_s: t.arrive.as_secs(),
                coords,
            });
            here = (t.alight, t.arrive.as_secs());
        }
        // The last walk: the target access found for the stop we got off at
        // (or a transfer to the target stop the search chose, then that walk).
        if here.0 != j.target {
            legs.push(self.transfer_leg(here.0, j.target, here.1, walker));
            here.1 = legs.last().map_or(here.1, Leg::arrive_s);
        }
        match targets.iter().find(|a| a.stop == j.target) {
            Some(last) => legs.push(Leg::Walk {
                from: self.stop_name(j.target),
                to: "destination".to_string(),
                meters: last.meters,
                depart_s: here.1,
                arrive_s: here.1 + last.secs,
                coords: last.coords.clone(),
            }),
            None => {
                let d = self.stop_pos(j.target).unwrap_or(to);
                legs.push(Self::walk_leg(
                    (&self.stop_name(j.target), d),
                    ("destination", to),
                    here.1,
                ));
            }
        }
        let arrive_s = legs.last().map_or(depart_s, Leg::arrive_s);
        Ok(Trip {
            legs,
            depart_s,
            arrive_s,
        })
    }
}

/// One line of a departures board.
#[derive(Debug, Clone, PartialEq)]
pub struct Departure {
    /// Short line name ("U6", "10"), else the long one.
    pub line: String,
    /// "#RRGGBB" when the feed gives one.
    pub color: Option<String>,
    /// Where it goes: the headsign, else the last stop.
    pub toward: String,
    pub stop: String,
    pub stop_id: String,
    pub stop_at: (f64, f64),
    /// Straight-line distance to the stop and the walk there.
    pub meters: f64,
    pub walk_s: u32,
    /// Seconds of the service day; the live time when `delay_s` is set.
    pub depart_s: u32,
    /// Seconds late (negative: early) from live data; None: timetable only.
    pub delay_s: Option<i32>,
}

/// Why a day has no departures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DayNote {
    /// The timetable's last day is over.
    Ended(Date),
    /// It begins later.
    Starts(Date),
    /// It has no service at all.
    Empty,
}

impl std::fmt::Display for DayNote {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DayNote::Ended(d) => {
                write!(f, "this timetable ended on {d}; get the current one")
            }
            DayNote::Starts(d) => write!(f, "this timetable starts on {d}"),
            DayNote::Empty => write!(f, "this timetable has no services"),
        }
    }
}

/// The days each service runs (days since 1970, ascending): calendar plus
/// exceptions. Services that never run are left out.
pub(crate) fn service_days(gtfs: &Gtfs) -> HashMap<String, Vec<i32>> {
    use crate::timetable::day_number;
    use gtfs_structures::Exception;
    let number = |d: String| d.parse::<Date>().ok().map(day_number);
    let mut out: HashMap<String, std::collections::BTreeSet<i32>> = HashMap::new();
    for (id, c) in &gtfs.calendar {
        let (Some(a), Some(b)) = (
            number(c.start_date.to_string()),
            number(c.end_date.to_string()),
        ) else {
            continue;
        };
        // 1970-01-01 was a Thursday.
        let week = [
            c.thursday,
            c.friday,
            c.saturday,
            c.sunday,
            c.monday,
            c.tuesday,
            c.wednesday,
        ];
        // A calendar of more than twenty years is a typing error.
        let days = (a..=b.min(a + 7_500)).filter(|d| week[d.rem_euclid(7) as usize]);
        out.entry(id.clone()).or_default().extend(days);
    }
    for (id, list) in &gtfs.calendar_dates {
        let set = out.entry(id.clone()).or_default();
        for x in list {
            if let Some(d) = number(x.date.to_string()) {
                if x.exception_type == Exception::Added {
                    set.insert(d);
                } else {
                    set.remove(&d);
                }
            }
        }
    }
    out.into_iter()
        .filter(|(_, d)| !d.is_empty())
        .map(|(id, d)| (id, d.into_iter().collect()))
        .collect()
}

fn coverage_of(gtfs: &Gtfs) -> Option<(Date, Date)> {
    let days = service_days(gtfs);
    let first = days.values().filter_map(|d| d.first()).min()?;
    let last = days.values().filter_map(|d| d.last()).max()?;
    crate::timetable::date_of(*first).zip(crate::timetable::date_of(*last))
}

/// Does a service run on this date (calendar plus exceptions)?
fn runs_on(gtfs: &Gtfs, service: &str, date: Date) -> bool {
    use gtfs_structures::Exception;
    let day = date.to_string();
    if let Some(x) = gtfs
        .calendar_dates
        .get(service)
        .and_then(|v| v.iter().find(|x| x.date.to_string() == day))
    {
        return x.exception_type == Exception::Added;
    }
    gtfs.calendar.get(service).is_some_and(|c| {
        use jiff::civil::Weekday::{
            Friday, Monday, Saturday, Sunday, Thursday, Tuesday, Wednesday,
        };
        let on = match date.weekday() {
            Monday => c.monday,
            Tuesday => c.tuesday,
            Wednesday => c.wednesday,
            Thursday => c.thursday,
            Friday => c.friday,
            Saturday => c.saturday,
            Sunday => c.sunday,
        };
        on && c.start_date.to_string() <= day && day <= c.end_date.to_string()
    })
}

impl TransitNet {
    /// Every run touching the service day, with the seconds to add to its
    /// timetable: the day's own trips, yesterday's that go past midnight,
    /// and frequency-based trips once per run.
    fn runs(&self) -> Vec<(&gtfs_structures::Trip, i64)> {
        let mut out = Vec::new();
        for (date, shift) in [(Ok(self.date), 0i64), (self.date.yesterday(), -86_400)] {
            let Ok(date) = date else { continue };
            let mut on: HashMap<&str, bool> = HashMap::new();
            for t in self.gtfs.trips.values() {
                let active = *on
                    .entry(t.service_id.as_str())
                    .or_insert_with(|| runs_on(&self.gtfs, &t.service_id, date));
                let Some(first) = t.stop_times.first().and_then(|s| s.departure_time) else {
                    continue;
                };
                if !active {
                    continue;
                }
                if t.frequencies.is_empty() {
                    let last = t.stop_times.last().and_then(|s| s.arrival_time);
                    if shift == 0 || last.is_some_and(|l| i64::from(l) + shift >= 0) {
                        out.push((t, shift));
                    }
                }
                for f in &t.frequencies {
                    let mut at = f.start_time;
                    while at < f.end_time {
                        out.push((t, shift + i64::from(at) - i64::from(first)));
                        at += f.headway_secs.max(30);
                    }
                }
            }
        }
        out
    }

    /// The next departures after `from_s` from stops within `radius_m` of
    /// `near`, soonest first. A vehicle stopping at several of them is
    /// listed once, at the nearest.
    pub fn departures(
        &self,
        near: (f64, f64),
        radius_m: f64,
        from_s: u32,
        limit: usize,
    ) -> Vec<Departure> {
        let close: HashMap<&str, ((f64, f64), f64)> = self
            .stops
            .iter()
            .map(|(_, id, q)| (id.as_str(), (*q, hav(near, *q))))
            .filter(|(_, (_, m))| *m <= radius_m)
            .collect();
        let mut out = Vec::new();
        for (trip, shift) in self.runs() {
            let Some((end, stops)) = trip.stop_times.split_last() else {
                continue;
            };
            let best = stops
                .iter()
                .filter(|s| s.pickup_type != gtfs_structures::PickupDropOffType::NotAvailable)
                .filter_map(|s| {
                    let (q, m) = close.get(s.stop.id.as_str())?;
                    let at = u32::try_from(i64::from(s.departure_time?) + shift).ok()?;
                    (at >= from_s).then_some((s, *q, *m, at))
                })
                .min_by(|a, b| a.2.total_cmp(&b.2));
            let Some((s, q, m, at)) = best else { continue };
            let route = self.gtfs.routes.get(&trip.route_id);
            let named = |n: &Option<String>| n.clone().filter(|n| !n.trim().is_empty());
            out.push(Departure {
                line: route
                    .and_then(|r| named(&r.short_name).or_else(|| named(&r.long_name)))
                    .unwrap_or_else(|| trip.route_id.clone()),
                color: route
                    .and_then(|r| r.color)
                    .map(|c| format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b)),
                toward: named(&s.stop_headsign)
                    .or_else(|| named(&trip.trip_headsign))
                    .or_else(|| named(&end.stop.name))
                    .unwrap_or_default(),
                stop: named(&s.stop.name).unwrap_or_else(|| s.stop.id.clone()),
                stop_id: s.stop.id.clone(),
                stop_at: q,
                meters: m,
                walk_s: walk_s(m),
                depart_s: at,
                delay_s: None,
            });
        }
        out.sort_by(|a, b| (a.depart_s, &a.line, &a.toward).cmp(&(b.depart_s, &b.line, &b.toward)));
        out.truncate(limit);
        out
    }

    /// Earliest arrival at every stop reachable from `from` within
    /// `limit_s` seconds of leaving at `depart_s`: positions and seconds
    /// after leaving. Rides and changes on foot, one scan over the
    /// connections in order of departure.
    pub fn arrivals(
        &self,
        from: (f64, f64),
        depart_s: u32,
        limit_s: u32,
    ) -> Vec<((f64, f64), u32)> {
        struct Hop {
            dep: u32,
            arr: u32,
            run: usize,
            a: usize,
            b: usize,
            board: bool,
            alight: bool,
        }
        use gtfs_structures::PickupDropOffType::NotAvailable;
        let end = depart_s.saturating_add(limit_s);
        let index: HashMap<&str, usize> = self
            .stops
            .iter()
            .enumerate()
            .map(|(i, (_, id, _))| (id.as_str(), i))
            .collect();
        let mut hops = Vec::new();
        let runs = self.runs();
        for (run, (trip, shift)) in runs.iter().enumerate() {
            for w in trip.stop_times.windows(2) {
                let clock = |t: Option<u32>| u32::try_from(i64::from(t?) + shift).ok();
                let (Some(dep), Some(arr)) = (clock(w[0].departure_time), clock(w[1].arrival_time))
                else {
                    continue;
                };
                if dep < depart_s || arr > end {
                    continue;
                }
                if let (Some(&a), Some(&b)) = (
                    index.get(w[0].stop.id.as_str()),
                    index.get(w[1].stop.id.as_str()),
                ) {
                    hops.push(Hop {
                        dep,
                        arr,
                        run,
                        a,
                        b,
                        board: w[0].pickup_type != NotAvailable,
                        alight: w[1].drop_off_type != NotAvailable,
                    });
                }
            }
        }
        hops.sort_by_key(|h| (h.dep, h.arr));
        // Stops in metres around the start, for the changes on foot.
        let kx = 111_320.0 * from.1.to_radians().cos().max(0.05);
        let flat = |q: (f64, f64)| [q.0 * kx, q.1 * 111_320.0];
        let tree = rstar::RTree::bulk_load(
            self.stops
                .iter()
                .enumerate()
                .map(|(i, (_, _, q))| rstar::primitives::GeomWithData::new(flat(*q), i))
                .collect(),
        );
        let mut at = vec![u32::MAX; self.stops.len()];
        for a in self.access(from, None, true) {
            if let Some(&i) = index.get(self.tt.stop_id(a.stop)) {
                at[i] = at[i].min(depart_s + a.secs);
            }
        }
        let mut aboard = vec![false; runs.len()];
        for h in &hops {
            if h.board && at[h.a] <= h.dep {
                aboard[h.run] = true;
            }
            if !(aboard[h.run] && h.alight && h.arr < at[h.b]) {
                continue;
            }
            at[h.b] = h.arr;
            let here = self.stops[h.b].2;
            for n in tree.locate_within_distance(flat(here), TRANSFER_M * TRANSFER_M) {
                let t = h.arr + walk_s(hav(here, self.stops[n.data].2));
                at[n.data] = at[n.data].min(t);
            }
        }
        at.iter()
            .zip(&self.stops)
            .filter(|(t, _)| **t <= end)
            .map(|(t, (_, _, q))| (*q, t - depart_s))
            .collect()
    }
}

/// A walk between a point and a stop.
#[derive(Debug, Clone)]
struct Access {
    stop: StopIdx,
    coords: Vec<(f64, f64)>,
    meters: f64,
    secs: u32,
}

/// The trip as features: one line per leg (props: mode, line, colour,
/// times) plus start and destination points.
pub fn trip_features(
    t: &Trip,
    from: &crate::navigate::Resolved,
    to: &crate::navigate::Resolved,
) -> Vec<crate::import::RawFeature> {
    let mut out = Vec::new();
    for (i, leg) in t.legs.iter().enumerate() {
        let c = leg.coords();
        if c.len() < 2 {
            continue;
        }
        let (name, props) = match leg {
            Leg::Walk {
                from,
                to,
                meters,
                depart_s,
                arrive_s,
                ..
            } => (
                format!("walk {from} to {to}"),
                serde_json::json!({"leg": i + 1, "mode": "walk", "meters": meters.round(),
                    "depart": hhmm(*depart_s), "arrive": hhmm(*arrive_s)}),
            ),
            Leg::Ride {
                line,
                color,
                headsign,
                board,
                alight,
                stops,
                depart_s,
                arrive_s,
                ..
            } => (
                format!("{line} {board} to {alight}"),
                serde_json::json!({"leg": i + 1, "mode": "ride", "line": line, "color": color,
                    "headsign": headsign, "stops": stops, "depart": hhmm(*depart_s), "arrive": hhmm(*arrive_s)}),
            ),
        };
        let mid = c[c.len() / 2];
        let line: Vec<serde_json::Value> =
            c.iter().map(|(x, y)| serde_json::json!([x, y])).collect();
        out.push(crate::import::RawFeature {
            name,
            kind: "way".to_string(),
            lng: mid.0,
            lat: mid.1,
            geom_json: Some(
                serde_json::json!({"type": "LineString", "coordinates": line}).to_string(),
            ),
            props: Some(props.to_string()),
        });
    }
    let summary = t.describe();
    for (name, p) in [("start", from), ("destination", to)] {
        out.push(crate::import::RawFeature {
            name: name.to_string(),
            kind: "node".to_string(),
            lng: p.lng,
            lat: p.lat,
            geom_json: None,
            props: Some(serde_json::json!({"place": p.label, "summary": summary}).to_string()),
        });
    }
    out
}

/// The small invented feed of the tests, for other modules' tests.
#[cfg(test)]
pub(crate) fn testfeed(tag: &str) -> Result<PathBuf, GisError> {
    tests::feed(tag)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tiny feed: line A runs west to east (S1, S2, S3), line B runs north
    /// from S3 (S3, S4), every 10 minutes from 08:00, all days of 2026.
    pub(super) fn feed(tag: &str) -> Result<std::path::PathBuf, GisError> {
        let dir = std::env::temp_dir().join(format!("giscraft-gtfs-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| GisError::Protocol(e.to_string()))?;
        let mut stop_times =
            String::from("trip_id,arrival_time,departure_time,stop_id,stop_sequence\n");
        let mut trips = String::from("route_id,service_id,trip_id,trip_headsign\n");
        for k in 0..12u32 {
            let t0 = 8 * 3600 + k * 600;
            trips.push_str(&format!("A,all,A{k},East\nB,all,B{k},North\n"));
            for (i, s) in ["S1", "S2", "S3"].iter().enumerate() {
                let t = hhmm(t0 + i as u32 * 180);
                // The last stop has no departure time (as in Toei's feed).
                let dep = if i == 2 {
                    String::new()
                } else {
                    format!("{t}:00")
                };
                stop_times.push_str(&format!("A{k},{t}:00,{dep},{s},{}\n", i + 1));
            }
            for (i, s) in ["S3", "S4"].iter().enumerate() {
                let t = hhmm(t0 + 420 + i as u32 * 240);
                stop_times.push_str(&format!("B{k},{t}:00,{t}:00,{s},{}\n", i + 1));
            }
        }
        let files = [
            ("agency.txt", "agency_id,agency_name,agency_url,agency_timezone\nT,Test,https://example.org,Asia/Tokyo\n".to_string()),
            (
                "stops.txt",
                "stop_id,stop_name,stop_lat,stop_lon\nS1,West,35.70,139.70\nS2,Middle,35.70,139.72\nS3,East,35.70,139.74\nS4,North,35.72,139.74\n"
                    .to_string(),
            ),
            (
                "routes.txt",
                "route_id,agency_id,route_short_name,route_long_name,route_type,route_color\nA,T,A,Line A,1,CF3366\nB,T,B,Line B,1,0067B0\n"
                    .to_string(),
            ),
            ("trips.txt", trips),
            ("stop_times.txt", stop_times),
            (
                "calendar.txt",
                "service_id,monday,tuesday,wednesday,thursday,friday,saturday,sunday,start_date,end_date\nall,1,1,1,1,1,1,1,20260101,20261231\n"
                    .to_string(),
            ),
        ];
        for (name, body) in files {
            std::fs::write(dir.join(name), body).map_err(|e| GisError::Protocol(e.to_string()))?;
        }
        Ok(dir)
    }

    /// A second feed: a bus from North (its own stop N1 next to S4) further
    /// north, with ids that collide with the first feed (route "A", trip ids).
    fn bus_feed(tag: &str) -> Result<std::path::PathBuf, GisError> {
        let dir =
            std::env::temp_dir().join(format!("giscraft-gtfs-bus-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| GisError::Protocol(e.to_string()))?;
        let mut stop_times =
            String::from("trip_id,arrival_time,departure_time,stop_id,stop_sequence\n");
        let mut trips = String::from("route_id,service_id,trip_id,trip_headsign\n");
        for k in 0..12u32 {
            let t0 = 8 * 3600 + 15 * 60 + k * 600;
            trips.push_str(&format!("A,all,A{k},Hill\n"));
            for (i, s) in ["S1", "S2"].iter().enumerate() {
                let t = hhmm(t0 + i as u32 * 300);
                stop_times.push_str(&format!("A{k},{t}:00,{t}:00,{s},{}\n", i + 1));
            }
        }
        let files = [
            ("agency.txt", "agency_id,agency_name,agency_url,agency_timezone\nB,Bus,https://example.org,Asia/Tokyo\n".to_string()),
            ("stops.txt", "stop_id,stop_name,stop_lat,stop_lon\nS1,North bus,35.7202,139.7402\nS2,Hill,35.74,139.74\n".to_string()),
            ("routes.txt", "route_id,agency_id,route_short_name,route_long_name,route_type\nA,B,10,Bus 10,3\n".to_string()),
            ("trips.txt", trips),
            ("stop_times.txt", stop_times),
            (
                "calendar.txt",
                "service_id,monday,tuesday,wednesday,thursday,friday,saturday,sunday,start_date,end_date\nall,1,1,1,1,1,1,1,20260101,20261231\n"
                    .to_string(),
            ),
        ];
        for (name, body) in files {
            std::fs::write(dir.join(name), body).map_err(|e| GisError::Protocol(e.to_string()))?;
        }
        Ok(dir)
    }

    #[test]
    fn two_feeds_with_colliding_ids_make_one_network() -> Result<(), GisError> {
        let (a, b) = (feed("multi")?, bus_feed("multi")?);
        let date = parse_date("2026-12-07").ok_or_else(|| GisError::InvalidInput("date".into()))?;
        let net = TransitNet::from_feed(read_feeds(&[a.clone(), b.clone()])?, date)?;
        assert_eq!(net.stop_count(), 6, "both feeds' stops, none overwritten");
        assert_eq!(net.timezone(), "Asia/Tokyo");
        // West to Hill: line A, line B to North, walk to the bus stop, bus 10.
        let trip = net.plan((139.7005, 35.7), (139.7401, 35.7401), 7 * 3600 + 58 * 60)?;
        let lines: Vec<&str> = trip
            .legs
            .iter()
            .filter_map(|l| match l {
                Leg::Ride { line, .. } => Some(line.as_str()),
                Leg::Walk { .. } => None,
            })
            .collect();
        assert_eq!(lines, ["Line A", "Line B", "Bus 10"], "{}", trip.describe());
        assert!(split_feeds("a.zip; b.zip\n").len() == 2);
        let _ = std::fs::remove_dir_all(&a);
        let _ = std::fs::remove_dir_all(&b);
        Ok(())
    }

    #[test]
    fn a_walker_shapes_and_times_the_walks() -> Result<(), GisError> {
        let dir = feed("walker")?;
        let date = parse_date("2026-12-07").ok_or_else(|| GisError::InvalidInput("date".into()))?;
        let net = TransitNet::load(&dir, date)?;
        // A pretend street network: every walk goes via a corner point and
        // is 1.5 times the straight line.
        let calls = std::cell::Cell::new(0);
        let walker = |a: (f64, f64), b: (f64, f64)| {
            calls.set(calls.get() + 1);
            Some((vec![a, (a.0, b.1), b], hav(a, b) * 1.5))
        };
        let trip = net.plan_with(
            (139.7005, 35.7),
            (139.7405, 35.7205),
            7 * 3600 + 58 * 60,
            Some(&walker),
        )?;
        assert!(calls.get() >= 2);
        let Some(Leg::Walk {
            coords,
            meters,
            depart_s,
            arrive_s,
            ..
        }) = trip.legs.first()
        else {
            return Err(GisError::Protocol(trip.describe()));
        };
        assert_eq!(coords.len(), 3, "the street geometry, not a straight line");
        let expect = (meters / (WALK_KMH / 3.6)).round() as u32;
        assert_eq!(arrive_s - depart_s, expect);
        assert!(matches!(trip.legs.last(), Some(Leg::Walk { coords, .. }) if coords.len() == 3));
        // Nothing reachable on the streets: no stop, so the trip is refused
        // (start and destination are far apart).
        let nowhere = |_: (f64, f64), _: (f64, f64)| None;
        assert!(net
            .plan_with((139.70, 35.70), (139.74, 35.75), 8 * 3600, Some(&nowhere))
            .is_err());
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn a_board_lists_the_next_departures_nearby() -> Result<(), GisError> {
        let dir = feed("board")?;
        // A night run of the day before: 24:30 is half past midnight today.
        let add = |name: &str, text: &str| -> Result<(), GisError> {
            let p = dir.join(name);
            let old = std::fs::read_to_string(&p).map_err(|e| GisError::Protocol(e.to_string()))?;
            std::fs::write(&p, old + text).map_err(|e| GisError::Protocol(e.to_string()))
        };
        add("trips.txt", "A,all,Night,Night\n")?;
        add(
            "stop_times.txt",
            "Night,24:30:00,24:30:00,S1,1\nNight,24:33:00,24:33:00,S2,2\n",
        )?;
        let date = parse_date("2026-12-07").ok_or_else(|| GisError::InvalidInput("date".into()))?;
        let net = TransitNet::load(&dir, date)?;
        let near_east = (139.7402, 35.7001);
        let b = net.departures(near_east, 500.0, 8 * 3600 + 60, 3);
        // Line A ends at East, so only line B leaves from there.
        let got: Vec<String> = b
            .iter()
            .map(|d| format!("{} {} {} {}", hhmm(d.depart_s), d.line, d.toward, d.stop))
            .collect();
        assert_eq!(
            got,
            [
                "08:07 B North East",
                "08:17 B North East",
                "08:27 B North East"
            ]
        );
        assert_eq!(b[0].color.as_deref(), Some("#0067B0"));
        assert!(b[0].meters < 50.0 && b[0].walk_s < 60);
        // The nearest of two stops served by the same train, once.
        let both = net.departures((139.70, 35.70), 5_000.0, 8 * 3600, 1);
        assert_eq!(both[0].stop, "West");
        let night = net.departures((139.70, 35.70), 300.0, 20 * 60, 5);
        assert_eq!(hhmm(night[0].depart_s), "00:30");
        assert_eq!(night[0].toward, "Night");
        // Outside the calendar nothing runs.
        let next_year =
            parse_date("2027-06-01").ok_or_else(|| GisError::InvalidInput("date".into()))?;
        assert!(!runs_on(&net.gtfs, "all", next_year));
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn arrivals_agree_with_the_trip_planner() -> Result<(), GisError> {
        let dir = feed("arrivals")?;
        let date = parse_date("2026-12-07").ok_or_else(|| GisError::InvalidInput("date".into()))?;
        let net = TransitNet::load(&dir, date)?;
        let (from, leave) = ((139.7005, 35.7), 7 * 3600 + 58 * 60);
        let within = |min: u32| net.arrivals(from, leave, min * 60);
        // 08:03 Middle, 08:06 East, 08:11 North.
        assert_eq!(within(4).len(), 1, "only the stop next door");
        assert_eq!(within(9).len(), 3);
        let all = within(15);
        assert_eq!(all.len(), 4);
        let north = all
            .iter()
            .find(|(p, _)| *p == (139.74, 35.72))
            .map(|(_, t)| *t);
        assert_eq!(north, Some(13 * 60));
        let trip = net.plan(from, (139.74, 35.72), leave)?;
        assert_eq!(trip.arrive_s, leave + 13 * 60, "{}", trip.describe());
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn time_helpers() {
        assert_eq!(parse_hhmm("09:05"), Some(9 * 3600 + 300));
        assert_eq!(parse_hhmm("25:10:30"), Some(25 * 3600 + 630));
        assert_eq!(parse_hhmm("9h"), None);
        assert_eq!(hhmm(9 * 3600 + 300), "09:05");
        assert!(parse_date("2026-12-24").is_some());
        assert!(now_in("Asia/Tokyo").is_ok_and(|(_, s)| s < 86_400));
    }

    #[test]
    fn plans_a_ride_with_a_change() -> Result<(), GisError> {
        let dir = feed("change")?;
        let date = parse_date("2026-12-07").ok_or_else(|| GisError::InvalidInput("date".into()))?;
        let net = TransitNet::load(&dir, date)?;
        assert_eq!(net.stop_count(), 4);
        assert_eq!(net.timezone(), "Asia/Tokyo");
        // From next to S1 to next to S4 at 07:58: walk to S1, line A to S3,
        // line B to S4, walk.
        let trip = net.plan((139.7005, 35.7), (139.7405, 35.7205), 7 * 3600 + 58 * 60)?;
        let rides: Vec<String> = trip
            .legs
            .iter()
            .filter_map(|l| match l {
                Leg::Ride {
                    line,
                    board,
                    alight,
                    ..
                } => Some(format!("{line}: {board}-{alight}")),
                Leg::Walk { .. } => None,
            })
            .collect();
        assert_eq!(
            rides,
            ["Line A: West-East", "Line B: East-North"],
            "{}",
            trip.describe()
        );
        // Board the 08:00 at S1, East 08:06, line B leaves East at 08:07,
        // North 08:11, then a short walk.
        assert_eq!(hhmm(trip.legs[1].depart_s()), "08:00");
        assert!(
            trip.arrive_s >= 8 * 3600 + 11 * 60 && trip.arrive_s < 8 * 3600 + 15 * 60,
            "{}",
            trip.describe()
        );
        assert!(trip.describe().contains("Line B"));
        // Near each other: walking wins.
        let short = net.plan((139.70, 35.70), (139.701, 35.7005), 8 * 3600)?;
        assert!(matches!(short.legs.as_slice(), [Leg::Walk { .. }]));
        // Far from every stop: refused with a reason.
        assert!(net.plan((140.5, 36.5), (139.74, 35.72), 8 * 3600).is_err());
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}
