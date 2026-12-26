//! Offline routing on OpenStreetMap data: walking, cycling and driving.
//!
//! A graph is built from the ways of an `.osm.pbf` extract that the chosen
//! profile may use, compressed to junctions (the geometry between junctions
//! is kept per edge), and prepared with contraction hierarchies
//! (`fast_paths`). Weights are travel time in tenths of a second: walking
//! and cycling at a fixed speed, driving at a speed per road type (or the
//! signed `maxspeed`). Cycling and driving respect one-way streets and wait
//! at mapped traffic signals (`SIGNAL_WAIT_S`); without that, city driving
//! came out at motorway pace (Shibuya to Ueno 11 km in 12 min).
//!
//! A prepared graph is cached next to the extract (`<extract>.<profile>.graph`),
//! so later routes start in milliseconds. A whole region (all of Kanto: 3.7
//! million walking junctions) takes minutes to prepare, so by default only
//! the area around the trip is prepared (`area_for`), padded so nearby trips
//! reuse it. Everything here is pure Rust with no I/O beyond the files, so it
//! builds for desktop, iOS and wasm alike.
//!
//! Start and end points are snapped to the nearest point on a usable way (a
//! projection onto the segment, not just the nearest vertex) and enter the
//! search through the ends of that edge the profile may drive or walk to.
use crate::error::GisError;
use crate::geo::Bbox;
use fast_paths::{FastGraph, InputGraph};
use osmpbf::{Element, ElementReader};
use rstar::{
    primitives::{GeomWithData, Line},
    RTree,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Walking speed used for the time estimate.
pub const WALK_KMH: f64 = 4.8;
/// Cycling speed used for the time estimate.
pub const BIKE_KMH: f64 = 15.0;
/// Points further than this from any usable way are refused.
pub const MAX_SNAP_M: f64 = 2_000.0;
/// Extra margin when an area is prepared: a city's worth around the trip.
pub const BUILD_PAD_M: f64 = 8_000.0;
const CACHE_VERSION: u32 = 3;

/// How the trip is made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Profile {
    Foot,
    Bike,
    Car,
}

impl Profile {
    /// Average wait at a traffic signal, seconds (walking times leave it out,
    /// as the usual walking estimates do).
    pub fn signal_wait_s(self) -> f64 {
        match self {
            Profile::Foot => 0.0,
            Profile::Bike => 10.0,
            Profile::Car => 15.0,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Profile::Foot => "foot",
            Profile::Bike => "bike",
            Profile::Car => "car",
        }
    }

    /// "walk", "foot", "bike", "bicycle", "car", "drive" (any case).
    pub fn parse(text: &str) -> Result<Self, GisError> {
        match text.trim().to_lowercase().as_str() {
            "" | "walk" | "foot" | "walking" | "zu fuss" => Ok(Profile::Foot),
            "bike" | "bicycle" | "cycle" | "cycling" | "rad" | "fahrrad" => Ok(Profile::Bike),
            "car" | "drive" | "driving" | "auto" => Ok(Profile::Car),
            other => Err(GisError::InvalidInput(format!(
                "mode must be walk, bike or car, not '{other}'"
            ))),
        }
    }

    fn verb(self) -> &'static str {
        match self {
            Profile::Foot => "walk",
            Profile::Bike => "by bike",
            Profile::Car => "drive",
        }
    }
}

/// Great-circle distance in metres between two lng/lat points.
pub fn hav(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (la1, la2) = (a.1.to_radians(), b.1.to_radians());
    let dla = la2 - la1;
    let dlo = (b.0 - a.0).to_radians();
    let h = (dla / 2.0).sin().powi(2) + la1.cos() * la2.cos() * (dlo / 2.0).sin().powi(2);
    2.0 * 6_371_008.8 * h.sqrt().min(1.0).asin()
}

fn line_m(pts: &[(f64, f64)]) -> f64 {
    pts.windows(2).map(|w| hav(w[0], w[1])).sum()
}

/// Points along a line at most `step_m` metres apart, both ends included,
/// each with its share (0..1) of the line's length.
fn along(pts: &[(f64, f64)], step_m: f64) -> Vec<((f64, f64), f64)> {
    let total = line_m(pts).max(1e-9);
    let mut out = Vec::new();
    let mut done = 0.0;
    for w in pts.windows(2) {
        let len = hav(w[0], w[1]);
        let n = (len / step_m.max(1.0)).ceil().max(1.0) as usize;
        for i in 0..n {
            let f = i as f64 / n as f64;
            out.push((
                (
                    w[0].0 + (w[1].0 - w[0].0) * f,
                    w[0].1 + (w[1].1 - w[0].1) * f,
                ),
                (done + len * f) / total,
            ));
        }
        done += len;
    }
    if let Some(l) = pts.last() {
        out.push((*l, 1.0));
    }
    out
}

/// How a profile may use a way: speed in km/h and the allowed directions.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Usage {
    pub kmh: f64,
    pub forward: bool,
    pub backward: bool,
}

fn kmh_of(maxspeed: Option<&str>) -> Option<f64> {
    let m = maxspeed?.trim();
    let (num, mph) = match m.strip_suffix("mph") {
        Some(n) => (n.trim(), true),
        None => (m.trim_end_matches("km/h").trim(), false),
    };
    let v: f64 = num.parse().ok()?;
    (v > 0.0 && v < 200.0).then_some(if mph { v * 1.609 } else { v })
}

/// Can `profile` use a way with these tags, how fast and in which direction?
pub fn usage(profile: Profile, tags: &[(&str, &str)]) -> Option<Usage> {
    let tag = |k: &str| tags.iter().find(|(tk, _)| *tk == k).map(|(_, v)| *v);
    let hw = tag("highway")?;
    let both = |kmh| {
        Some(Usage {
            kmh,
            forward: true,
            backward: true,
        })
    };
    let no = |v: Option<&str>| matches!(v, Some("no" | "private"));
    let yes = |v: Option<&str>| matches!(v, Some("yes" | "designated" | "permissive"));
    let oneway = match tag("oneway") {
        Some("yes" | "true" | "1") => Some(true),
        Some("-1" | "reverse") => Some(false),
        Some("no" | "false" | "0") => None,
        _ if matches!(tag("junction"), Some("roundabout" | "circular")) => Some(true),
        _ => None,
    };
    let directed = |kmh: f64, oneway: Option<bool>| {
        Some(match oneway {
            Some(true) => Usage {
                kmh,
                forward: true,
                backward: false,
            },
            Some(false) => Usage {
                kmh,
                forward: false,
                backward: true,
            },
            None => Usage {
                kmh,
                forward: true,
                backward: true,
            },
        })
    };
    match profile {
        Profile::Foot => {
            if yes(tag("foot")) {
                return both(WALK_KMH);
            }
            if no(tag("foot")) || tag("foot") == Some("use_sidepath") || no(tag("access")) {
                return None;
            }
            matches!(
                hw,
                "footway"
                    | "pedestrian"
                    | "path"
                    | "steps"
                    | "living_street"
                    | "residential"
                    | "service"
                    | "unclassified"
                    | "tertiary"
                    | "tertiary_link"
                    | "secondary"
                    | "secondary_link"
                    | "primary"
                    | "primary_link"
                    | "trunk"
                    | "trunk_link"
                    | "track"
                    | "cycleway"
                    | "bridleway"
                    | "corridor"
                    | "road"
            )
            .then_some(Usage {
                kmh: WALK_KMH,
                forward: true,
                backward: true,
            })
        }
        Profile::Bike => {
            let bicycle = tag("bicycle");
            if no(bicycle)
                || bicycle == Some("use_sidepath")
                || (no(tag("access")) && !yes(bicycle))
            {
                return None;
            }
            let allowed = yes(bicycle)
                || matches!(
                    hw,
                    "cycleway"
                        | "path"
                        | "track"
                        | "living_street"
                        | "residential"
                        | "service"
                        | "unclassified"
                        | "tertiary"
                        | "tertiary_link"
                        | "secondary"
                        | "secondary_link"
                        | "primary"
                        | "primary_link"
                        | "road"
                );
            if !allowed {
                return None;
            }
            let contraflow = matches!(tag("oneway:bicycle"), Some("no"))
                || tag("cycleway").is_some_and(|c| c.starts_with("opposite"));
            directed(BIKE_KMH, if contraflow { None } else { oneway })
        }
        Profile::Car => {
            if no(tag("access")) || no(tag("motor_vehicle")) || no(tag("motorcar")) {
                return None;
            }
            let base = match hw {
                "motorway" => 100.0,
                "motorway_link" => 60.0,
                "trunk" => 80.0,
                "trunk_link" => 50.0,
                "primary" => 50.0,
                "primary_link" => 40.0,
                "secondary" => 45.0,
                "secondary_link" => 35.0,
                "tertiary" => 40.0,
                "tertiary_link" => 30.0,
                "unclassified" => 30.0,
                "residential" | "road" => 25.0,
                "living_street" => 10.0,
                "service" => 15.0,
                _ => return None,
            };
            // A signed limit is driven at about 85 % on average (junctions, traffic).
            let kmh = kmh_of(tag("maxspeed")).map_or(base, |v| v * 0.85);
            let oneway = if hw == "motorway" && oneway.is_none() && tag("oneway") != Some("no") {
                Some(true)
            } else {
                oneway
            };
            directed(kmh, oneway)
        }
    }
}

/// May people walk on this way? (The foot profile of `usage`.)
pub fn walkable(tags: &[(String, String)]) -> bool {
    let borrowed: Vec<(&str, &str)> = tags.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    usage(Profile::Foot, &borrowed).is_some()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Edge {
    a: usize,
    b: usize,
    /// Geometry from `a` to `b`, both ends included.
    pts: Vec<(f64, f64)>,
    /// Travel time a to b and b to a, tenths of a second; None: not allowed.
    fwd: Option<usize>,
    bwd: Option<usize>,
}

impl Edge {
    fn time(&self, forward: bool) -> Option<usize> {
        if forward {
            self.fwd
        } else {
            self.bwd
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Stored {
    version: u32,
    profile: Profile,
    /// Extract size and modification time (seconds) the graph was built from.
    source_len: u64,
    source_mtime: u64,
    bbox: Option<(f64, f64, f64, f64)>,
    nodes: usize,
    edges: Vec<Edge>,
    fast: FastGraph,
}

/// A way segment in the planar index: (edge, index of its first vertex).
type Segment = GeomWithData<Line<[f64; 2]>, (usize, usize)>;

/// A prepared routing graph for one profile.
pub struct Graph {
    s: Stored,
    /// Directed (from, to) junction pair to the fastest edge between them.
    by_pair: HashMap<(usize, usize), usize>,
    index: RTree<Segment>,
    /// Longitude scale (cos of the mean latitude) for the planar index.
    kx: f64,
}

/// A computed route.
#[derive(Debug, Clone, PartialEq)]
pub struct Route {
    pub profile: Profile,
    /// Geometry, lng/lat, from the requested start to the requested end.
    pub coords: Vec<(f64, f64)>,
    pub meters: f64,
    pub seconds: f64,
    /// How far the start and end lay from the nearest usable way.
    pub snap_from_m: f64,
    pub snap_to_m: f64,
}

#[derive(Debug, Clone, Copy)]
struct Snap {
    edge: usize,
    /// Segment `pts[seg]..pts[seg + 1]` of the edge.
    seg: usize,
    /// Position along the segment, 0..1.
    t: f64,
    /// The snapped point.
    q: (f64, f64),
    off_m: f64,
}

impl Snap {
    fn pos(&self) -> (usize, f64) {
        (self.seg, self.t)
    }
}

fn meta(path: &Path) -> Result<(u64, u64), GisError> {
    let m = std::fs::metadata(path)
        .map_err(|e| GisError::InvalidInput(format!("{}: {e}", path.display())))?;
    let mtime = m
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    Ok((m.len(), mtime))
}

fn pbf_err(e: osmpbf::Error) -> GisError {
    GisError::Protocol(format!("pbf: {e}"))
}

/// Tenths of a second to cover `m` metres at `kmh`; never zero.
fn ticks(m: f64, kmh: f64) -> usize {
    ((m / (kmh / 3.6) * 10.0).round() as usize).max(1)
}

/// Cache file used for an extract and a profile: `<extract>.<profile>.graph`
/// (walking keeps the older `<extract>.walk.graph` name).
pub fn cache_path(pbf: &Path, profile: Profile) -> PathBuf {
    let mut p = pbf.as_os_str().to_owned();
    p.push(match profile {
        Profile::Foot => ".walk.graph",
        Profile::Bike => ".bike.graph",
        Profile::Car => ".car.graph",
    });
    PathBuf::from(p)
}

struct WayIn {
    refs: Vec<i64>,
    u: Usage,
}

impl Graph {
    /// Build a graph from an extract, optionally only inside `bbox`.
    pub fn build(pbf: &Path, bbox: Option<Bbox>, profile: Profile) -> Result<Self, GisError> {
        let (source_len, source_mtime) = meta(pbf)?;
        // Both passes decode blocks in parallel (rayon inside osmpbf): a
        // region extract is mostly decoding time.
        let ways: Vec<WayIn> = ElementReader::from_path(pbf)
            .map_err(pbf_err)?
            .par_map_reduce(
                |el| match el {
                    Element::Way(w) => {
                        let tags: Vec<(&str, &str)> = w.tags().collect();
                        if let Some(u) = usage(profile, &tags) {
                            let refs: Vec<i64> = w.refs().collect();
                            if refs.len() >= 2 {
                                return vec![WayIn { refs, u }];
                            }
                        }
                        Vec::new()
                    }
                    _ => Vec::new(),
                },
                Vec::new,
                |mut a, b| {
                    a.extend(b);
                    a
                },
            )
            .map_err(pbf_err)?;
        if ways.is_empty() {
            return Err(GisError::InvalidInput(format!(
                "the extract has no ways usable by {}",
                profile.name()
            )));
        }
        let mut uses: HashMap<i64, u32> = HashMap::new();
        for w in &ways {
            for (i, r) in w.refs.iter().enumerate() {
                // Ends count twice so they always become junctions.
                let add = if i == 0 || i + 1 == w.refs.len() {
                    2
                } else {
                    1
                };
                *uses.entry(*r).or_insert(0) += add;
            }
        }
        let found: Vec<(i64, (f64, f64), bool)> = ElementReader::from_path(pbf)
            .map_err(pbf_err)?
            .par_map_reduce(
                |el| match el {
                    Element::Node(n) if uses.contains_key(&n.id()) => {
                        let s = n
                            .tags()
                            .any(|(k, v)| k == "highway" && v == "traffic_signals");
                        vec![(n.id(), (n.lon(), n.lat()), s)]
                    }
                    Element::DenseNode(n) if uses.contains_key(&n.id()) => {
                        let s = n
                            .tags()
                            .any(|(k, v)| k == "highway" && v == "traffic_signals");
                        vec![(n.id(), (n.lon(), n.lat()), s)]
                    }
                    _ => Vec::new(),
                },
                Vec::new,
                |mut a, b| {
                    a.extend(b);
                    a
                },
            )
            .map_err(pbf_err)?;
        let signals: std::collections::HashSet<i64> = found
            .iter()
            .filter(|(_, _, s)| *s)
            .map(|(id, _, _)| *id)
            .collect();
        let coords: HashMap<i64, (f64, f64)> =
            found.into_iter().map(|(id, p, _)| (id, p)).collect();
        let wait = (profile.signal_wait_s() * 10.0).round() as usize;
        let inside = |p: (f64, f64)| {
            bbox.as_ref().is_none_or(|b| {
                p.0 >= b.min_lng && p.0 <= b.max_lng && p.1 >= b.min_lat && p.1 <= b.max_lat
            })
        };
        let mut ids: HashMap<i64, usize> = HashMap::new();
        let mut node_id = |osm: i64| {
            let n = ids.len();
            *ids.entry(osm).or_insert(n)
        };
        let mut edges: Vec<Edge> = Vec::new();
        for w in &ways {
            let mut start: Option<usize> = None;
            let mut pts: Vec<(f64, f64)> = Vec::new();
            // Signals passed on the current piece (its start node excluded, so
            // a signal at a junction counts once per edge entering it).
            let mut lights = 0usize;
            let mut push = |a: usize, b: usize, pts: Vec<(f64, f64)>, lights: usize| {
                if a == b {
                    return;
                }
                let t = ticks(line_m(&pts), w.u.kmh) + lights * wait;
                edges.push(Edge {
                    a,
                    b,
                    pts,
                    fwd: w.u.forward.then_some(t),
                    bwd: w.u.backward.then_some(t),
                });
            };
            for r in &w.refs {
                let Some(&p) = coords.get(r).filter(|p| inside(**p)) else {
                    // A gap (outside the bbox or missing): restart after it.
                    start = None;
                    pts.clear();
                    lights = 0;
                    continue;
                };
                if start.is_none() {
                    start = Some(node_id(*r));
                    pts = vec![p];
                    lights = 0;
                    continue;
                }
                pts.push(p);
                if signals.contains(r) {
                    lights += 1;
                }
                if uses.get(r).is_some_and(|u| *u > 1) {
                    let b = node_id(*r);
                    if let Some(a) = start {
                        push(a, b, std::mem::take(&mut pts), lights);
                    }
                    start = Some(b);
                    pts = vec![p];
                    lights = 0;
                }
            }
        }
        if edges.is_empty() {
            return Err(GisError::InvalidInput(format!(
                "no ways usable by {} inside the area",
                profile.name()
            )));
        }
        let by_pair = Self::pairs(&edges);
        let mut input = InputGraph::new();
        for (&(u, v), &ei) in &by_pair {
            let e = &edges[ei];
            if let Some(t) = e.time(e.a == u) {
                input.add_edge(u, v, t);
            }
        }
        input.freeze();
        let fast = fast_paths::prepare(&input);
        let stored = Stored {
            version: CACHE_VERSION,
            profile,
            source_len,
            source_mtime,
            bbox: bbox.map(|b| (b.min_lng, b.min_lat, b.max_lng, b.max_lat)),
            nodes: ids.len(),
            edges,
            fast,
        };
        Ok(Self::index(stored))
    }

    /// Fastest edge per allowed direction between two junctions.
    fn pairs(edges: &[Edge]) -> HashMap<(usize, usize), usize> {
        let mut best: HashMap<(usize, usize), (usize, usize)> = HashMap::new();
        for (ei, e) in edges.iter().enumerate() {
            for (u, v, t) in [(e.a, e.b, e.fwd), (e.b, e.a, e.bwd)] {
                if let Some(t) = t {
                    let slot = best.entry((u, v)).or_insert((t, ei));
                    if t < slot.0 {
                        *slot = (t, ei);
                    }
                }
            }
        }
        best.into_iter().map(|(k, (_, ei))| (k, ei)).collect()
    }

    fn index(s: Stored) -> Self {
        let (n, sum) = s
            .edges
            .iter()
            .flat_map(|e| e.pts.iter())
            .fold((0usize, 0.0), |a, p| (a.0 + 1, a.1 + p.1));
        let kx = if n == 0 {
            1.0
        } else {
            (sum / n as f64).to_radians().cos().max(0.05)
        };
        let mut segs = Vec::new();
        for (ei, e) in s.edges.iter().enumerate() {
            for (si, w) in e.pts.windows(2).enumerate() {
                let line = Line::new([w[0].0 * kx, w[0].1], [w[1].0 * kx, w[1].1]);
                segs.push(GeomWithData::new(line, (ei, si)));
            }
        }
        let by_pair = Self::pairs(&s.edges);
        Self {
            s,
            by_pair,
            index: RTree::bulk_load(segs),
            kx,
        }
    }

    pub fn profile(&self) -> Profile {
        self.s.profile
    }

    /// Junction count and edge count.
    pub fn size(&self) -> (usize, usize) {
        (self.s.nodes, self.s.edges.len())
    }

    /// Does the graph cover `need` (a whole-extract graph covers everything)?
    pub fn covers(&self, need: &Bbox) -> bool {
        self.s.bbox.is_none_or(|(w, s, e, n)| {
            need.min_lng >= w && need.min_lat >= s && need.max_lng <= e && need.max_lat <= n
        })
    }

    /// Write the prepared graph to `path`.
    pub fn save(&self, path: &Path) -> Result<(), GisError> {
        let bytes = postcard::to_stdvec(&self.s)
            .map_err(|e| GisError::Protocol(format!("graph cache: {e}")))?;
        std::fs::write(path, bytes)
            .map_err(|e| GisError::Protocol(format!("{}: {e}", path.display())))
    }

    /// Read a prepared graph; refused when it is from another format version
    /// or another profile.
    pub fn load(path: &Path, profile: Profile) -> Result<Self, GisError> {
        let bytes = std::fs::read(path)
            .map_err(|e| GisError::InvalidInput(format!("{}: {e}", path.display())))?;
        let s: Stored = postcard::from_bytes(&bytes)
            .map_err(|e| GisError::Protocol(format!("graph cache: {e}")))?;
        if s.version != CACHE_VERSION || s.profile != profile {
            return Err(GisError::Protocol(
                "graph cache is from another version or profile".to_string(),
            ));
        }
        Ok(Self::index(s))
    }

    /// Use the cached graph when it comes from this extract and covers `need`,
    /// else prepare `need` (padded, so nearby trips reuse it) and write the
    /// cache. With `need` None the whole extract is prepared. Returns the
    /// graph and whether it came from the cache.
    pub fn open_covering(
        pbf: &Path,
        need: Option<Bbox>,
        profile: Profile,
    ) -> Result<(Self, bool), GisError> {
        let places = crate::setup::copy_places(cache_path(pbf, profile));
        let (len, mtime) = meta(pbf)?;
        for g in places.iter().filter_map(|p| Self::load(p, profile).ok()) {
            let same_source = g.s.source_len == len && g.s.source_mtime == mtime;
            let enough = match &need {
                Some(b) => g.covers(b),
                None => g.s.bbox.is_none(),
            };
            if same_source && enough {
                return Ok((g, true));
            }
        }
        let g = Self::build(pbf, need.and_then(|b| pad(&b, BUILD_PAD_M).ok()), profile)?;
        // A cache that cannot be written only costs time next run.
        if let Some(cache) = places.first() {
            if let Some(dir) = cache.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = g.save(cache);
        }
        Ok((g, false))
    }

    /// The prepared area (west, south, east, north); None: the whole extract.
    pub fn bounds(&self) -> Option<(f64, f64, f64, f64)> {
        self.s.bbox
    }

    /// Spread out from `starts` (point, seconds already spent) for up to
    /// `limit_s` seconds. Returns points about every `step_m` metres along
    /// all streets reached, each with its earliest arrival time in seconds.
    pub fn spread(
        &self,
        starts: &[((f64, f64), f64)],
        limit_s: f64,
        step_m: f64,
    ) -> Vec<((f64, f64), f64)> {
        use std::cmp::Reverse;
        let limit = (limit_s * 10.0).max(0.0) as usize;
        let mut out = Vec::new();
        let mut best = vec![usize::MAX; self.s.nodes];
        let mut heap = std::collections::BinaryHeap::new();
        for &(p, spent) in starts {
            let Some(s) = self.snap(p).filter(|s| s.off_m <= MAX_SNAP_M) else {
                continue;
            };
            let mut t0 = (spent * 10.0).max(0.0) as usize;
            if s.off_m > 1.0 {
                t0 += ticks(s.off_m, WALK_KMH);
            }
            if t0 > limit {
                continue;
            }
            out.push((s.q, t0 as f64 / 10.0));
            let e = &self.s.edges[s.edge];
            for (line, node, forward) in [
                (self.toward_a(s), e.a, false),
                (self.toward_b(s), e.b, true),
            ] {
                let Some(t) = self.part(s.edge, line_m(&line), forward) else {
                    continue;
                };
                for (q, share) in along(&line, step_m) {
                    let at = t0 as f64 + t as f64 * share;
                    if at <= limit as f64 {
                        out.push((q, at / 10.0));
                    }
                }
                if t0 + t < best[node] && t0 + t <= limit {
                    best[node] = t0 + t;
                    heap.push(Reverse((t0 + t, node)));
                }
            }
        }
        // Outgoing edges per junction, packed: `to[from[n]..from[n + 1]]`.
        let mut from = vec![0usize; self.s.nodes + 1];
        let arcs = || {
            self.s.edges.iter().flat_map(|e| {
                [e.fwd.map(|t| (e.a, e.b, t)), e.bwd.map(|t| (e.b, e.a, t))]
                    .into_iter()
                    .flatten()
            })
        };
        for (u, _, _) in arcs() {
            from[u + 1] += 1;
        }
        for i in 1..from.len() {
            from[i] += from[i - 1];
        }
        let mut next = from.clone();
        let mut to = vec![(0usize, 0usize); from.last().copied().unwrap_or(0)];
        for (u, v, t) in arcs() {
            to[next[u]] = (v, t);
            next[u] += 1;
        }
        while let Some(Reverse((t, u))) = heap.pop() {
            if t > best[u] {
                continue;
            }
            for &(v, w) in &to[from[u]..from[u + 1]] {
                let nt = t + w;
                if nt <= limit && nt < best[v] {
                    best[v] = nt;
                    heap.push(Reverse((nt, v)));
                }
            }
        }
        for e in &self.s.edges {
            let a = e.fwd.filter(|_| best[e.a] <= limit);
            let b = e.bwd.filter(|_| best[e.b] <= limit);
            if a.is_none() && b.is_none() {
                continue;
            }
            for (q, share) in along(&e.pts, step_m) {
                let ta = a.map_or(f64::INFINITY, |w| best[e.a] as f64 + w as f64 * share);
                let tb = b.map_or(f64::INFINITY, |w| {
                    best[e.b] as f64 + w as f64 * (1.0 - share)
                });
                let t = ta.min(tb);
                if t <= limit as f64 {
                    out.push((q, t / 10.0));
                }
            }
        }
        out
    }

    fn snap(&self, p: (f64, f64)) -> Option<Snap> {
        let pp = [p.0 * self.kx, p.1];
        self.index
            .nearest_neighbor_iter(pp)
            .take(8)
            .map(|g| {
                let (edge, seg) = g.data;
                let (a, b) = (g.geom().from, g.geom().to);
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let len2 = dx * dx + dy * dy;
                let t = if len2 > 0.0 {
                    (((pp[0] - a[0]) * dx + (pp[1] - a[1]) * dy) / len2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let q = ((a[0] + t * dx) / self.kx, a[1] + t * dy);
                Snap {
                    edge,
                    seg,
                    t,
                    q,
                    off_m: hav(p, q),
                }
            })
            .min_by(|a, b| a.off_m.total_cmp(&b.off_m))
    }

    /// From the snapped point back to the edge's start `a`: q, pts[seg], .., pts[0].
    fn toward_a(&self, s: Snap) -> Vec<(f64, f64)> {
        let e = &self.s.edges[s.edge];
        std::iter::once(s.q)
            .chain(e.pts[..=s.seg].iter().rev().copied())
            .collect()
    }

    /// From the snapped point on to the edge's end `b`: q, pts[seg + 1], .., last.
    fn toward_b(&self, s: Snap) -> Vec<(f64, f64)> {
        let e = &self.s.edges[s.edge];
        std::iter::once(s.q)
            .chain(e.pts[s.seg + 1..].iter().copied())
            .collect()
    }

    /// Share `part_m` of an edge's travel time in `forward` direction.
    fn part(&self, edge: usize, part_m: f64, forward: bool) -> Option<usize> {
        let e = &self.s.edges[edge];
        let total = line_m(&e.pts).max(1e-9);
        e.time(forward)
            .map(|t| ((t as f64) * (part_m / total)).round() as usize)
    }

    /// Route from `from` to `to` (lng/lat).
    pub fn route(&self, from: (f64, f64), to: (f64, f64)) -> Result<Route, GisError> {
        let p = self.s.profile;
        let far = |s: Option<Snap>, what: &str| match s {
            Some(s) if s.off_m <= MAX_SNAP_M => Ok(s),
            _ => Err(GisError::InvalidInput(format!(
                "no way usable {} within 2 km of the {what} (is it inside the extract?)",
                p.verb()
            ))),
        };
        let a = far(self.snap(from), "start")?;
        let b = far(self.snap(to), "destination")?;
        let ea = &self.s.edges[a.edge];
        let eb = &self.s.edges[b.edge];
        // Leaving the start edge: to `a` means driving it backward.
        let mut sources = Vec::new();
        if let Some(t) = self.part(a.edge, line_m(&self.toward_a(a)), false) {
            sources.push((ea.a, t));
        }
        if let Some(t) = self.part(a.edge, line_m(&self.toward_b(a)), true) {
            sources.push((ea.b, t));
        }
        // Entering the end edge from `a` means driving it forward.
        let mut targets = Vec::new();
        if let Some(t) = self.part(b.edge, line_m(&self.toward_a(b)), true) {
            targets.push((eb.a, t));
        }
        if let Some(t) = self.part(b.edge, line_m(&self.toward_b(b)), false) {
            targets.push((eb.b, t));
        }
        let path = if sources.is_empty() || targets.is_empty() {
            None
        } else {
            fast_paths::calc_path_multiple_sources_and_targets(&self.s.fast, sources, targets)
        };
        // Both points on one edge: staying on it may beat leaving it.
        let direct = if a.edge == b.edge {
            let forward = a.pos() <= b.pos();
            let (lo, hi) = if forward { (a, b) } else { (b, a) };
            let mut seg = vec![lo.q];
            seg.extend(ea.pts[lo.seg + 1..=hi.seg].iter().copied());
            seg.push(hi.q);
            if !forward {
                seg.reverse();
            }
            self.part(a.edge, line_m(&seg), forward).map(|t| (seg, t))
        } else {
            None
        };
        let (mut line, mut tenths) = match (path, direct) {
            (Some(pth), Some((_, dt))) if dt > pth.get_weight() => {
                (self.assemble(&pth, a, b)?, pth.get_weight())
            }
            (_, Some((d, dt))) => (d, dt),
            (Some(pth), None) => (self.assemble(&pth, a, b)?, pth.get_weight()),
            (None, None) => {
                return Err(GisError::InvalidInput(format!(
                    "no {} connection between these points in this extract",
                    p.name()
                )))
            }
        };
        // Off-network links at both ends are walked.
        if a.off_m > 1.0 {
            line.insert(0, from);
            tenths += ticks(a.off_m, WALK_KMH);
        }
        if b.off_m > 1.0 {
            line.push(to);
            tenths += ticks(b.off_m, WALK_KMH);
        }
        let meters = line_m(&line);
        Ok(Route {
            profile: p,
            coords: line,
            meters,
            seconds: tenths as f64 / 10.0,
            snap_from_m: a.off_m,
            snap_to_m: b.off_m,
        })
    }

    fn assemble(
        &self,
        p: &fast_paths::ShortestPath,
        a: Snap,
        b: Snap,
    ) -> Result<Vec<(f64, f64)>, GisError> {
        let nodes = p.get_nodes();
        let (Some(&first), Some(&last)) = (nodes.first(), nodes.last()) else {
            return Err(GisError::Protocol("empty path".to_string()));
        };
        let ea = &self.s.edges[a.edge];
        let mut out: Vec<(f64, f64)> = if first == ea.a {
            self.toward_a(a)
        } else {
            self.toward_b(a)
        };
        for w in nodes.windows(2) {
            let (u, v) = (w[0], w[1]);
            let Some(&ei) = self.by_pair.get(&(u, v)) else {
                return Err(GisError::Protocol(format!("graph has no edge {u}-{v}")));
            };
            let e = &self.s.edges[ei];
            if e.a == u {
                out.extend(e.pts.iter().skip(1));
            } else {
                out.extend(e.pts.iter().rev().skip(1));
            }
        }
        let eb = &self.s.edges[b.edge];
        let tail = if last == eb.a {
            self.toward_a(b)
        } else {
            self.toward_b(b)
        };
        out.extend(tail.iter().rev().skip(1));
        Ok(out)
    }
}

fn pad(b: &Bbox, m: f64) -> Result<Bbox, GisError> {
    let lat_mid = (b.min_lat + b.max_lat) / 2.0;
    let dlat = m / 111_320.0;
    let dlng = m / (111_320.0 * lat_mid.to_radians().cos().max(0.05));
    Bbox::new(
        (b.min_lng - dlng).max(-180.0),
        (b.min_lat - dlat).max(-90.0),
        (b.max_lng + dlng).min(180.0),
        (b.max_lat + dlat).min(90.0),
    )
}

/// The area to prepare for a trip from `a` to `b` (lng/lat): their bounding
/// box plus a margin of half the trip, at least 3 km, so detours fit.
pub fn area_for(a: (f64, f64), b: (f64, f64)) -> Result<Bbox, GisError> {
    let margin_m = (hav(a, b) * 0.5).max(3_000.0);
    let tight = Bbox::new(a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1))?;
    pad(&tight, margin_m)
}

/// "12 min walk (950 m)" style summary.
pub fn describe(r: &Route) -> String {
    let min = (r.seconds / 60.0).round().max(1.0);
    let dist = if r.meters >= 1000.0 {
        format!("{:.1} km", r.meters / 1000.0)
    } else {
        format!("{:.0} m", r.meters)
    };
    let verb = r.profile.verb();
    if min >= 60.0 {
        format!(
            "{} h {:02} min {verb} ({dist})",
            (min / 60.0).floor(),
            (min % 60.0) as u32
        )
    } else {
        format!("{min:.0} min {verb} ({dist})")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pbf::testpbf;

    // A 3 x 3 grid of streets, 0.001 deg apart (about 74 m east-west, 111 m
    // north-south at 48 N), a motorway shortcut from 1 to 9 and a private
    // path from 2 to 8. The middle row (4-5-6) is a one-way street eastward
    // with traffic signals at 5.
    fn grid_file(tag: &str) -> Result<PathBuf, GisError> {
        let mut nodes = Vec::new();
        for r in 0..3i64 {
            for c in 0..3i64 {
                let tags: &[(&str, &str)] = if r == 1 && c == 1 {
                    &[("highway", "traffic_signals")]
                } else {
                    &[]
                };
                nodes.push((
                    1 + r * 3 + c,
                    16.0 + c as f64 * 0.001,
                    48.0 + r as f64 * 0.001,
                    tags,
                ));
            }
        }
        let res: &[(&str, &str)] = &[("highway", "residential")];
        let one: &[(&str, &str)] = &[("highway", "residential"), ("oneway", "yes")];
        let mw: &[(&str, &str)] = &[("highway", "motorway"), ("oneway", "no")];
        let private: &[(&str, &str)] = &[("highway", "footway"), ("access", "private")];
        let ways: Vec<testpbf::WaySpec> = vec![
            (100, &[1, 2, 3], res),
            (101, &[4, 5, 6], one),
            (102, &[7, 8, 9], res),
            (103, &[1, 4, 7], res),
            (104, &[3, 6, 9], res),
            (105, &[1, 9], mw),
            (106, &[2, 8], private),
        ];
        let p = std::env::temp_dir().join(format!(
            "giscraft-route-{tag}-{}.osm.pbf",
            std::process::id()
        ));
        std::fs::write(&p, testpbf::write(&nodes, &ways))
            .map_err(|e| GisError::Protocol(e.to_string()))?;
        Ok(p)
    }

    fn tags<'a>(kv: &'a [(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> {
        kv.to_vec()
    }

    #[test]
    fn usage_rules() {
        let t = |kv: &[(&str, &str)]| {
            kv.iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect::<Vec<_>>()
        };
        assert!(walkable(&t(&[("highway", "footway")])));
        assert!(!walkable(&t(&[("highway", "motorway")])));
        assert!(walkable(&t(&[("highway", "motorway"), ("foot", "yes")])));
        assert!(!walkable(&t(&[("highway", "primary"), ("foot", "no")])));
        assert!(!walkable(&t(&[("building", "yes")])));
        // Bikes: no footways unless signed, steps never, contraflow honoured.
        assert!(usage(Profile::Bike, &tags(&[("highway", "footway")])).is_none());
        assert!(usage(
            Profile::Bike,
            &tags(&[("highway", "footway"), ("bicycle", "yes")])
        )
        .is_some());
        assert!(usage(Profile::Bike, &tags(&[("highway", "steps")])).is_none());
        let one = usage(
            Profile::Bike,
            &tags(&[("highway", "residential"), ("oneway", "yes")]),
        );
        assert!(one.is_some_and(|u| u.forward && !u.backward));
        let contra = usage(
            Profile::Bike,
            &tags(&[
                ("highway", "residential"),
                ("oneway", "yes"),
                ("oneway:bicycle", "no"),
            ]),
        );
        assert!(contra.is_some_and(|u| u.forward && u.backward));
        // Cars: speed by road type or signed limit, motorways one-way, no footways.
        assert!(usage(Profile::Car, &tags(&[("highway", "footway")])).is_none());
        let mw = usage(Profile::Car, &tags(&[("highway", "motorway")]));
        assert!(mw.is_some_and(|u| u.kmh == 100.0 && u.forward && !u.backward));
        let signed = usage(
            Profile::Car,
            &tags(&[("highway", "primary"), ("maxspeed", "30")]),
        );
        assert!(signed.is_some_and(|u| (u.kmh - 25.5).abs() < 1e-9));
        let rev = usage(
            Profile::Car,
            &tags(&[("highway", "residential"), ("oneway", "-1")]),
        );
        assert!(rev.is_some_and(|u| !u.forward && u.backward));
        let round = usage(
            Profile::Car,
            &tags(&[("highway", "tertiary"), ("junction", "roundabout")]),
        );
        assert!(round.is_some_and(|u| u.forward && !u.backward));
        assert!(usage(
            Profile::Car,
            &tags(&[("highway", "residential"), ("motor_vehicle", "no")])
        )
        .is_none());
        assert_eq!(kmh_of(Some("30 mph")).map(|v| v.round()), Some(48.0));
        assert!(Profile::parse("Fahrrad").is_ok_and(|p| p == Profile::Bike));
        assert!(Profile::parse("plane").is_err());
    }

    #[test]
    fn walking_goes_around_the_block_and_ignores_motorway_and_private() -> Result<(), GisError> {
        let p = grid_file("walk")?;
        let g = Graph::build(&p, None, Profile::Foot)?;
        let r = g.route((16.0, 48.0), (16.002, 48.002))?;
        assert!((r.meters - 371.0).abs() < 3.0, "meters {}", r.meters);
        let near = |p: Option<&(f64, f64)>, q: (f64, f64)| p.is_some_and(|p| hav(*p, q) < 0.5);
        assert!(
            near(r.coords.first(), (16.0, 48.0)),
            "{:?}",
            r.coords.first()
        );
        assert!(
            near(r.coords.last(), (16.002, 48.002)),
            "{:?}",
            r.coords.last()
        );
        assert!(
            (r.seconds - r.meters / (WALK_KMH / 3.6)).abs() < 2.0,
            "{} s",
            r.seconds
        );
        assert!(describe(&r).contains("walk"));
        // Mid-block start a few metres off the south street.
        let r2 = g.route((16.0005, 47.99997), (16.0, 48.002))?;
        assert!(
            r2.snap_from_m > 1.0 && r2.snap_from_m < 10.0,
            "snap {}",
            r2.snap_from_m
        );
        assert!(
            r2.meters < 300.0,
            "goes west then north, not around: {}",
            r2.meters
        );
        assert!(g.route((17.0, 48.0), (16.0, 48.0)).is_err());
        let _ = std::fs::remove_file(&p);
        Ok(())
    }

    #[test]
    fn walkers_ignore_one_way_streets_bikes_and_cars_do_not() -> Result<(), GisError> {
        let p = grid_file("oneway")?;
        // From the east end of the one-way middle row (node 6) to its west
        // end (node 4): walking takes the street (148 m), a car or a bike has
        // to go round (at least 2 x 111 + 148 = 370 m).
        let (from, to) = ((16.002, 48.001), (16.0, 48.001));
        let walk = Graph::build(&p, None, Profile::Foot)?.route(from, to)?;
        assert!((walk.meters - 148.0).abs() < 3.0, "walk {}", walk.meters);
        let car_graph = Graph::build(&p, None, Profile::Car)?;
        let car = car_graph.route(from, to)?;
        // (It may take the fast motorway diagonal on the way round.)
        assert!(
            car.meters > 360.0,
            "the car may not drive the one-way backwards: {}",
            car.meters
        );
        assert!(describe(&car).contains("drive"));
        // With the one-way: the car takes it directly.
        let along = car_graph.route(to, from)?;
        assert!(
            (along.meters - 148.0).abs() < 3.0,
            "car along {}",
            along.meters
        );
        // Residential at 25 km/h: 148 m in about 21 s, plus 15 s at the
        // signal in the middle (node 5).
        assert!((along.seconds - 36.3).abs() < 1.0, "{} s", along.seconds);
        // The motorway shortcut (100 km/h) is the car's fastest way from 1 to 9.
        let mw = car_graph.route((16.0, 48.0), (16.002, 48.002))?;
        assert!(mw.meters < 300.0, "motorway diagonal: {}", mw.meters);
        let bike = Graph::build(&p, None, Profile::Bike)?.route(from, to)?;
        assert!((bike.meters - 371.0).abs() < 3.0, "bike {}", bike.meters);
        let _ = std::fs::remove_file(&p);
        Ok(())
    }

    #[test]
    fn cache_per_profile_and_area() -> Result<(), GisError> {
        let p = grid_file("cache")?;
        for prof in [Profile::Foot, Profile::Car] {
            let _ = std::fs::remove_file(cache_path(&p, prof));
        }
        let (g1, c1) = Graph::open_covering(&p, None, Profile::Foot)?;
        let (g2, c2) = Graph::open_covering(&p, None, Profile::Foot)?;
        assert!(!c1 && c2);
        assert_eq!(g1.size(), g2.size());
        let (car, c3) = Graph::open_covering(&p, None, Profile::Car)?;
        assert!(!c3, "another profile has its own cache");
        assert_eq!(car.profile(), Profile::Car);
        let small = Bbox::new(15.999, 47.999, 16.0012, 48.0012)?;
        let _ = std::fs::remove_file(cache_path(&p, Profile::Foot));
        let (g4, c4) = Graph::open_covering(&p, Some(small), Profile::Foot)?;
        assert!(!c4 && g4.covers(&small));
        let inner = Bbox::new(15.9995, 47.9995, 16.0005, 48.0005)?;
        assert!(
            Graph::open_covering(&p, Some(inner), Profile::Foot)?.1,
            "covered area from the cache"
        );
        let wider = Bbox::new(15.8, 47.8, 16.2, 48.2)?;
        let (g5, c5) = Graph::open_covering(&p, Some(wider), Profile::Foot)?;
        assert!(
            !c5 && g5.covers(&wider),
            "beyond the padded area it is prepared again"
        );
        for prof in [Profile::Foot, Profile::Car] {
            let _ = std::fs::remove_file(cache_path(&p, prof));
        }
        let _ = std::fs::remove_file(&p);
        Ok(())
    }

    #[test]
    fn trip_areas_cover_both_ends_with_a_margin() -> Result<(), GisError> {
        let a = (139.7731, 35.6984);
        let b = (139.7713, 35.7148);
        let area = area_for(a, b)?;
        assert!(area.min_lng < a.0 && area.max_lat > b.1);
        assert!(hav((area.min_lng, a.1), (a.0.min(b.0), a.1)) > 2_900.0);
        Ok(())
    }

    #[test]
    fn spreading_out_agrees_with_the_router() -> Result<(), GisError> {
        let f = grid_file("spread")?;
        for profile in [Profile::Foot, Profile::Car] {
            let g = Graph::build(&f, None, profile)?;
            let from = (16.0003, 48.0);
            let pts = g.spread(&[(from, 0.0)], 3_600.0, 20.0);
            assert!(pts.len() > 40);
            for &(q, t) in &pts {
                if profile == Profile::Car {
                    // The motorway crosses the middle junction on a bridge:
                    // one position, two arrival times.
                    break;
                }
                let r = g.route(from, q)?;
                // Never earlier than the route, and the earliest time listed
                // within 12 m (9 s) fits it (the start's own street
                // also lists the long way round).
                let first = pts
                    .iter()
                    .filter(|(p, _)| hav(*p, q) < 12.0)
                    .map(|(_, t)| *t)
                    .fold(f64::INFINITY, f64::min);
                assert!(
                    t >= r.seconds - 1.0 && first <= r.seconds + 9.0,
                    "{profile:?} {q:?}: spread {t} s, first {first} s, route {} s",
                    r.seconds
                );
            }
            // The earliest time at a junction is the route's time.
            let corner = (16.002, 48.002);
            let first = pts
                .iter()
                .filter(|(q, _)| hav(*q, corner) < 1.0)
                .map(|(_, t)| *t)
                .fold(f64::INFINITY, f64::min);
            let r = g.route(from, corner)?;
            assert!((first - r.seconds).abs() <= 1.0, "{first} {}", r.seconds);
            // A short limit stays near; time already spent counts.
            let near = g.spread(&[(from, 0.0)], 30.0, 20.0);
            assert!(!near.is_empty() && near.iter().all(|(_, t)| *t <= 30.0));
            assert!(near.len() < pts.len());
            assert!(g.spread(&[(from, 40.0)], 30.0, 20.0).is_empty());
        }
        let _ = std::fs::remove_file(&f);
        Ok(())
    }

    #[test]
    fn describe_formats() {
        let r = |m: f64, p: Profile, kmh: f64| Route {
            profile: p,
            coords: vec![],
            meters: m,
            seconds: m / (kmh / 3.6),
            snap_from_m: 0.0,
            snap_to_m: 0.0,
        };
        assert_eq!(
            describe(&r(950.0, Profile::Foot, WALK_KMH)),
            "12 min walk (950 m)"
        );
        assert!(describe(&r(6000.0, Profile::Foot, WALK_KMH)).starts_with("1 h 15 min walk"));
        assert_eq!(
            describe(&r(5000.0, Profile::Bike, BIKE_KMH)),
            "20 min by bike (5.0 km)"
        );
        assert_eq!(
            describe(&r(10000.0, Profile::Car, 50.0)),
            "12 min drive (10.0 km)"
        );
    }
}
