//! Offline routing on OpenStreetMap data, walking first.
//!
//! A graph is built from the ways of an `.osm.pbf` extract that people may
//! walk on, compressed to junctions (the geometry between junctions is kept
//! per edge), and prepared with contraction hierarchies (`fast_paths`). A
//! prepared graph is cached next to the extract, so later routes start in
//! milliseconds. A whole region (all of Kanto: 3.7 million junctions) takes
//! minutes to prepare, so by default only the area around the trip is
//! prepared (`area_for`); a cached area that already covers a trip is reused. Everything here is pure Rust with no I/O beyond the files,
//! so it builds for desktop, iOS and wasm alike.
//!
//! Start and end points are snapped to the nearest point on a walkable way
//! (a projection onto the segment, not just the nearest vertex) and enter the
//! search from both ends of that edge, so a point in the middle of a long
//! street is not forced to its nearest junction.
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
/// Points further than this from any walkable way are refused.
pub const MAX_SNAP_M: f64 = 2_000.0;
const CACHE_VERSION: u32 = 1;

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

/// May people walk on this way? Motorways and `foot=no`/private ways are out,
/// `foot=yes` wins over the highway type.
pub fn walkable(tags: &[(String, String)]) -> bool {
    let borrowed: Vec<(&str, &str)> = tags.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    walkable_tags(&borrowed)
}

/// `walkable` on borrowed tags (the hot path while reading an extract).
pub fn walkable_tags(tags: &[(&str, &str)]) -> bool {
    let tag = |k: &str| tags.iter().find(|(tk, _)| *tk == k).map(|(_, v)| *v);
    let Some(hw) = tag("highway") else {
        return false;
    };
    match tag("foot") {
        Some("yes" | "designated" | "permissive") => return true,
        Some("no" | "private" | "use_sidepath") => return false,
        _ => {}
    }
    if matches!(tag("access"), Some("no" | "private")) {
        return false;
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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Edge {
    a: usize,
    b: usize,
    /// Geometry from `a` to `b`, both ends included.
    pts: Vec<(f64, f64)>,
}

#[derive(Serialize, Deserialize)]
struct Stored {
    version: u32,
    profile: String,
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

/// A prepared walking graph.
pub struct WalkGraph {
    s: Stored,
    by_pair: HashMap<(usize, usize), usize>,
    index: RTree<Segment>,
    /// Longitude scale (cos of the mean latitude) for the planar index.
    kx: f64,
}

/// A computed route.
#[derive(Debug, Clone, PartialEq)]
pub struct Route {
    /// Geometry, lng/lat, from the requested start to the requested end.
    pub coords: Vec<(f64, f64)>,
    pub meters: f64,
    pub seconds: f64,
    /// How far the start and end lay from the nearest walkable way.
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
    /// Position along the edge as (segment, t), comparable.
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

fn weight(m: f64) -> usize {
    // Decimetres; never zero (fast_paths wants positive weights).
    ((m * 10.0).round() as usize).max(1)
}

/// Cache file used for an extract: `<extract>.walk.graph`.
pub fn cache_path(pbf: &Path) -> PathBuf {
    let mut p = pbf.as_os_str().to_owned();
    p.push(".walk.graph");
    PathBuf::from(p)
}

impl WalkGraph {
    /// Build a walking graph from an extract, optionally only inside `bbox`.
    pub fn build(pbf: &Path, bbox: Option<Bbox>) -> Result<Self, GisError> {
        let (source_len, source_mtime) = meta(pbf)?;
        // Both passes decode blocks in parallel (rayon inside osmpbf): a
        // region extract is mostly decoding time.
        let ways: Vec<Vec<i64>> = ElementReader::from_path(pbf)
            .map_err(pbf_err)?
            .par_map_reduce(
                |el| match el {
                    Element::Way(w) => {
                        let tags: Vec<(&str, &str)> = w.tags().collect();
                        if walkable_tags(&tags) {
                            let refs: Vec<i64> = w.refs().collect();
                            if refs.len() >= 2 {
                                return vec![refs];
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
        let mut uses: HashMap<i64, u32> = HashMap::new();
        for refs in &ways {
            for (i, r) in refs.iter().enumerate() {
                // Ends count twice so they always become junctions.
                let add = if i == 0 || i + 1 == refs.len() { 2 } else { 1 };
                *uses.entry(*r).or_insert(0) += add;
            }
        }
        if ways.is_empty() {
            return Err(GisError::InvalidInput(
                "the extract has no walkable ways".to_string(),
            ));
        }
        let found: Vec<(i64, (f64, f64))> = ElementReader::from_path(pbf)
            .map_err(pbf_err)?
            .par_map_reduce(
                |el| match el {
                    Element::Node(n) if uses.contains_key(&n.id()) => {
                        vec![(n.id(), (n.lon(), n.lat()))]
                    }
                    Element::DenseNode(n) if uses.contains_key(&n.id()) => {
                        vec![(n.id(), (n.lon(), n.lat()))]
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
        let coords: HashMap<i64, (f64, f64)> = found.into_iter().collect();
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
        let mut best: HashMap<(usize, usize), Edge> = HashMap::new();
        for refs in &ways {
            let mut start: Option<usize> = None;
            let mut pts: Vec<(f64, f64)> = Vec::new();
            for r in refs {
                let Some(&p) = coords.get(r).filter(|p| inside(**p)) else {
                    // A gap (outside the bbox or missing): restart after it.
                    start = None;
                    pts.clear();
                    continue;
                };
                let junction = uses.get(r).is_some_and(|u| *u > 1);
                if start.is_none() {
                    // Mid-way start after a gap: treat this node as a junction.
                    start = Some(node_id(*r));
                    pts = vec![p];
                    continue;
                }
                pts.push(p);
                if junction {
                    let b = node_id(*r);
                    if let Some(a) = start {
                        if a != b {
                            let e = Edge {
                                a,
                                b,
                                pts: std::mem::take(&mut pts),
                            };
                            let key = (a.min(b), a.max(b));
                            let shorter = best
                                .get(&key)
                                .is_none_or(|old| line_m(&e.pts) < line_m(&old.pts));
                            if shorter {
                                best.insert(key, e);
                            }
                        }
                    }
                    start = Some(b);
                    pts = vec![p];
                }
            }
        }
        if best.is_empty() {
            return Err(GisError::InvalidInput(
                "no walkable ways inside the area".to_string(),
            ));
        }
        let edges: Vec<Edge> = best.into_values().collect();
        let mut input = InputGraph::new();
        for e in &edges {
            input.add_edge_bidir(e.a, e.b, weight(line_m(&e.pts)));
        }
        input.freeze();
        let fast = fast_paths::prepare(&input);
        let stored = Stored {
            version: CACHE_VERSION,
            profile: "foot".to_string(),
            source_len,
            source_mtime,
            bbox: bbox.map(|b| (b.min_lng, b.min_lat, b.max_lng, b.max_lat)),
            nodes: ids.len(),
            edges,
            fast,
        };
        Ok(Self::index(stored))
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
        let mut verts = Vec::new();
        let mut by_pair = HashMap::new();
        for (ei, e) in s.edges.iter().enumerate() {
            by_pair.insert((e.a.min(e.b), e.a.max(e.b)), ei);
            for (si, w) in e.pts.windows(2).enumerate() {
                let line = Line::new([w[0].0 * kx, w[0].1], [w[1].0 * kx, w[1].1]);
                verts.push(GeomWithData::new(line, (ei, si)));
            }
        }
        Self {
            s,
            by_pair,
            index: RTree::bulk_load(verts),
            kx,
        }
    }

    /// Junction count and edge count.
    pub fn size(&self) -> (usize, usize) {
        (self.s.nodes, self.s.edges.len())
    }

    /// Write the prepared graph to `path`.
    pub fn save(&self, path: &Path) -> Result<(), GisError> {
        let bytes = postcard::to_stdvec(&self.s)
            .map_err(|e| GisError::Protocol(format!("graph cache: {e}")))?;
        std::fs::write(path, bytes)
            .map_err(|e| GisError::Protocol(format!("{}: {e}", path.display())))
    }

    /// Read a prepared graph; refused when it is from another format version.
    pub fn load(path: &Path) -> Result<Self, GisError> {
        let bytes = std::fs::read(path)
            .map_err(|e| GisError::InvalidInput(format!("{}: {e}", path.display())))?;
        let s: Stored = postcard::from_bytes(&bytes)
            .map_err(|e| GisError::Protocol(format!("graph cache: {e}")))?;
        if s.version != CACHE_VERSION || s.profile != "foot" {
            return Err(GisError::Protocol(
                "graph cache is from another version".to_string(),
            ));
        }
        Ok(Self::index(s))
    }

    /// Does the graph cover `need` (a whole-extract graph covers everything)?
    pub fn covers(&self, need: &Bbox) -> bool {
        self.s.bbox.is_none_or(|(w, s, e, n)| {
            need.min_lng >= w && need.min_lat >= s && need.max_lng <= e && need.max_lat <= n
        })
    }

    /// Use the cached graph when it comes from this extract and covers `need`,
    /// else prepare `need` and write the cache. With `need` None the whole
    /// extract is prepared (slow for a region; fine for a city extract).
    pub fn open_covering(pbf: &Path, need: Option<Bbox>) -> Result<(Self, bool), GisError> {
        let cache = cache_path(pbf);
        let (len, mtime) = meta(pbf)?;
        if let Ok(g) = Self::load(&cache) {
            let same_source = g.s.source_len == len && g.s.source_mtime == mtime;
            let enough = match &need {
                Some(b) => g.covers(b),
                None => g.s.bbox.is_none(),
            };
            if same_source && enough {
                return Ok((g, true));
            }
        }
        // Prepare more than this trip needs, so the next trips nearby reuse it.
        let g = Self::build(pbf, need.and_then(|b| pad(&b, BUILD_PAD_M).ok()))?;
        let _ = g.save(&cache);
        Ok((g, false))
    }

    /// Use the cached graph when it was built from this extract (same size,
    /// time and area), else build it and write the cache. Returns the graph
    /// and whether it came from the cache.
    pub fn open(pbf: &Path, bbox: Option<Bbox>) -> Result<(Self, bool), GisError> {
        let cache = cache_path(pbf);
        let (len, mtime) = meta(pbf)?;
        let want = bbox.map(|b| (b.min_lng, b.min_lat, b.max_lng, b.max_lat));
        if let Ok(g) = Self::load(&cache) {
            if g.s.source_len == len && g.s.source_mtime == mtime && g.s.bbox == want {
                return Ok((g, true));
            }
        }
        let g = Self::build(pbf, bbox)?;
        // A cache that cannot be written only costs time next run.
        let _ = g.save(&cache);
        Ok((g, false))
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

    /// Walking route from `from` to `to` (lng/lat).
    pub fn route(&self, from: (f64, f64), to: (f64, f64)) -> Result<Route, GisError> {
        let far = |s: Option<Snap>, what: &str| match s {
            Some(s) if s.off_m <= MAX_SNAP_M => Ok(s),
            _ => Err(GisError::InvalidInput(format!(
                "no walkable way within 2 km of the {what} (is it inside the extract?)"
            ))),
        };
        let a = far(self.snap(from), "start")?;
        let b = far(self.snap(to), "destination")?;
        let ea = &self.s.edges[a.edge];
        let eb = &self.s.edges[b.edge];
        let sources = vec![
            (ea.a, weight(line_m(&self.toward_a(a)))),
            (ea.b, weight(line_m(&self.toward_b(a)))),
        ];
        let targets = vec![
            (eb.a, weight(line_m(&self.toward_a(b)))),
            (eb.b, weight(line_m(&self.toward_b(b)))),
        ];
        let path =
            fast_paths::calc_path_multiple_sources_and_targets(&self.s.fast, sources, targets);
        // Both points on one edge: walking along it may beat leaving it.
        let direct = (a.edge == b.edge).then(|| {
            let (lo, hi, flip) = if a.pos() <= b.pos() {
                (a, b, false)
            } else {
                (b, a, true)
            };
            let mut seg = vec![lo.q];
            seg.extend(ea.pts[lo.seg + 1..=hi.seg].iter().copied());
            seg.push(hi.q);
            if flip {
                seg.reverse();
            }
            seg
        });
        let mut line: Vec<(f64, f64)> = match (path, direct) {
            (Some(p), Some(d)) if weight(line_m(&d)) > p.get_weight() => self.assemble(&p, a, b)?,
            (_, Some(d)) => d,
            (Some(p), None) => self.assemble(&p, a, b)?,
            (None, None) => {
                return Err(GisError::InvalidInput(
                    "no walking connection between these points in this extract".to_string(),
                ))
            }
        };
        if a.off_m > 1.0 {
            line.insert(0, from);
        }
        if b.off_m > 1.0 {
            line.push(to);
        }
        let meters = line_m(&line);
        Ok(Route {
            coords: line,
            meters,
            seconds: meters / (WALK_KMH / 3.6),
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
            let Some(&ei) = self.by_pair.get(&(u.min(v), u.max(v))) else {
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

/// The area to prepare for a trip from `a` to `b` (lng/lat): their bounding
/// box plus a margin of half the trip, at least 3 km, so detours fit and
/// nearby trips reuse the same graph.
pub fn area_for(a: (f64, f64), b: (f64, f64)) -> Result<Bbox, GisError> {
    let margin_m = (hav(a, b) * 0.5).max(3_000.0);
    let tight = Bbox::new(a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1))?;
    pad(&tight, margin_m)
}

/// Extra margin when an area is prepared: a city's worth around the trip.
pub const BUILD_PAD_M: f64 = 8_000.0;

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

/// "12 min (950 m)" style summary.
pub fn describe(r: &Route) -> String {
    let min = (r.seconds / 60.0).round().max(1.0);
    let dist = if r.meters >= 1000.0 {
        format!("{:.1} km", r.meters / 1000.0)
    } else {
        format!("{:.0} m", r.meters)
    };
    if min >= 60.0 {
        format!(
            "{} h {:02} min walk ({dist})",
            (min / 60.0).floor(),
            (min % 60.0) as u32
        )
    } else {
        format!("{min:.0} min walk ({dist})")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pbf::testpbf;

    // A 3 x 3 grid of residential streets, 0.001 deg apart (about 74 m
    // east-west, 111 m north-south at 48 N), a motorway shortcut and a
    // private path that must both be ignored.
    fn grid_file(tag: &str) -> Result<PathBuf, GisError> {
        let mut nodes = Vec::new();
        for r in 0..3i64 {
            for c in 0..3i64 {
                nodes.push((
                    1 + r * 3 + c,
                    16.0 + c as f64 * 0.001,
                    48.0 + r as f64 * 0.001,
                    &[][..],
                ));
            }
        }
        let res: &[(&str, &str)] = &[("highway", "residential")];
        let mw: &[(&str, &str)] = &[("highway", "motorway")];
        let private: &[(&str, &str)] = &[("highway", "footway"), ("access", "private")];
        let ways: Vec<testpbf::WaySpec> = vec![
            (100, &[1, 2, 3], res),
            (101, &[4, 5, 6], res),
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

    #[test]
    fn walkable_rules() {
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
    }

    #[test]
    fn routes_around_the_block_and_ignores_motorway_and_private() -> Result<(), GisError> {
        let p = grid_file("grid")?;
        let g = WalkGraph::build(&p, None)?;
        // Corner 1 (south-west) to corner 9 (north-east): the motorway and
        // the private path are not walkable, so the walk goes around: two
        // blocks east (about 149 m) and two north (about 222 m).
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
        assert!((r.seconds - r.meters / (WALK_KMH / 3.6)).abs() < 1e-6);
        // Mid-block start (on the south street between 1 and 2), off-network
        // by a few metres: the start link is added.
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
        // Far away is refused with a reason.
        assert!(g.route((17.0, 48.0), (16.0, 48.0)).is_err());
        let _ = std::fs::remove_file(&p);
        Ok(())
    }

    #[test]
    fn cache_round_trip_and_reuse() -> Result<(), GisError> {
        let p = grid_file("cache")?;
        let _ = std::fs::remove_file(cache_path(&p));
        let (g1, cached1) = WalkGraph::open(&p, None)?;
        let (g2, cached2) = WalkGraph::open(&p, None)?;
        assert!(!cached1 && cached2);
        assert_eq!(g1.size(), g2.size());
        let a = g1.route((16.0, 48.0), (16.002, 48.002))?;
        let b = g2.route((16.0, 48.0), (16.002, 48.002))?;
        assert_eq!(a, b);
        let bbox = Bbox::new(15.99, 47.99, 16.0015, 48.0015)?;
        let (small, cached3) = WalkGraph::open(&p, Some(bbox))?;
        assert!(!cached3, "another area is not served from the cache");
        assert!(small.size().1 < g1.size().1);
        let _ = std::fs::remove_file(cache_path(&p));
        let _ = std::fs::remove_file(&p);
        Ok(())
    }

    #[test]
    fn trip_areas_cover_both_ends_with_a_margin() -> Result<(), GisError> {
        let a = (139.7731, 35.6984);
        let b = (139.7713, 35.7148);
        let area = area_for(a, b)?;
        assert!(area.min_lng < a.0 && area.max_lat > b.1);
        // About 3 km either side.
        assert!(hav((area.min_lng, a.1), (a.0.min(b.0), a.1)) > 2_900.0);
        let p = grid_file("area")?;
        let _ = std::fs::remove_file(cache_path(&p));
        let small = Bbox::new(15.999, 47.999, 16.0012, 48.0012)?;
        let (g1, c1) = WalkGraph::open_covering(&p, Some(small))?;
        assert!(!c1 && g1.covers(&small));
        let inner = Bbox::new(15.9995, 47.9995, 16.0005, 48.0005)?;
        let (_, c2) = WalkGraph::open_covering(&p, Some(inner))?;
        assert!(c2, "a covered area comes from the cache");
        let wider = Bbox::new(15.8, 47.8, 16.2, 48.2)?;
        let (g3, c3) = WalkGraph::open_covering(&p, Some(wider))?;
        assert!(
            !c3 && g3.covers(&wider),
            "beyond the padded area it is prepared again"
        );
        let _ = std::fs::remove_file(cache_path(&p));
        let _ = std::fs::remove_file(&p);
        Ok(())
    }

    #[test]
    fn describe_formats() {
        let r = |m: f64| Route {
            coords: vec![],
            meters: m,
            seconds: m / (WALK_KMH / 3.6),
            snap_from_m: 0.0,
            snap_to_m: 0.0,
        };
        assert_eq!(describe(&r(950.0)), "12 min walk (950 m)");
        assert!(describe(&r(6000.0)).starts_with("1 h 15 min"));
    }
}
