//! Offline bulk import from an OpenStreetMap `.osm.pbf` extract (`osmpbf`).
//!
//! Two passes over the file (plus a third only when matching multipolygon
//! relations reference extra way nodes): the first keeps tagged nodes, ways,
//! and `type=multipolygon`/`boundary` relations that match the tag filter; the
//! following pass collects referenced way node chains and coordinates. Closed
//! ways become polygons unless they are linear features (highway, barrier,
//! `area=no`); `area=yes` forces a polygon. Multipolygon relations chain open
//! outer/inner way segments into closed `Polygon` / `MultiPolygon` rings.
use crate::error::GisError;
use crate::geo::Bbox;
use crate::import::RawFeature;
use osmpbf::{Element, ElementReader, RelMemberType};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// `key=value` or `key` (any value) rules, matched with OR.
#[derive(Debug, Clone, PartialEq)]
pub struct TagFilter {
    rules: Vec<(String, Option<String>)>,
}

impl TagFilter {
    /// Parse `amenity=pharmacy,shop,building=yes`.
    pub fn parse(text: &str) -> Result<Self, GisError> {
        let mut rules = Vec::new();
        for part in text.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            let (k, v) = match part.split_once('=') {
                Some((k, v)) => (k.trim(), Some(v.trim())),
                None => (part, None),
            };
            if k.is_empty() || v.is_some_and(str::is_empty) {
                return Err(GisError::InvalidInput(format!(
                    "bad tag rule '{part}' (use key or key=value)"
                )));
            }
            rules.push((k.to_string(), v.map(str::to_string)));
        }
        if rules.is_empty() {
            return Err(GisError::InvalidInput(
                "a tag filter is required, e.g. amenity=pharmacy or building (a whole extract is too big)".to_string(),
            ));
        }
        Ok(Self { rules })
    }

    fn matches<'a>(&self, mut tags: impl Iterator<Item = (&'a str, &'a str)>) -> bool {
        tags.any(|(k, v)| {
            self.rules
                .iter()
                .any(|(rk, rv)| rk == k && rv.as_deref().is_none_or(|rv| rv == v))
        })
    }
}

/// What to read.
#[derive(Debug, Clone)]
pub struct PbfOptions {
    pub filter: TagFilter,
    pub bbox: Option<Bbox>,
    /// Also read ways (needs the second pass).
    pub ways: bool,
    pub max_features: usize,
}

/// Result of a load.
#[derive(Debug, Clone, Default)]
pub struct PbfLoad {
    pub features: Vec<RawFeature>,
    pub nodes: usize,
    pub ways: usize,
    /// Assembled multipolygon / boundary relations.
    pub relations: usize,
    /// Matching ways dropped because referenced nodes were missing.
    pub incomplete_ways: usize,
    /// True when `max_features` cut the result short.
    pub truncated: bool,
}

fn in_bbox(b: Option<&Bbox>, lng: f64, lat: f64) -> bool {
    b.is_none_or(|b| lng >= b.min_lng && lng <= b.max_lng && lat >= b.min_lat && lat <= b.max_lat)
}

fn props_and_name(tags: &[(String, String)], filter: &TagFilter) -> (String, Option<String>) {
    let map: serde_json::Map<String, serde_json::Value> = tags
        .iter()
        .map(|(k, v)| (k.clone(), serde_json::Value::String(v.clone())))
        .collect();
    let name = tags
        .iter()
        .find(|(k, _)| k == "name")
        .or_else(|| {
            tags.iter()
                .find(|(k, _)| filter.rules.iter().any(|(rk, _)| rk == k))
        })
        .map(|(k, v)| {
            if k == "name" {
                v.clone()
            } else {
                format!("{k}={v}")
            }
        })
        .unwrap_or_else(|| "(unnamed)".to_string());
    (name, Some(serde_json::Value::Object(map).to_string()))
}

fn is_area(tags: &[(String, String)]) -> bool {
    let has = |k: &str, v: Option<&str>| {
        tags.iter()
            .any(|(tk, tv)| tk == k && v.is_none_or(|v| v == tv))
    };
    if has("area", Some("yes")) {
        return true;
    }
    !(has("area", Some("no")) || has("highway", None) || has("barrier", None))
}

struct PendingWay {
    tags: Vec<(String, String)>,
    refs: Vec<i64>,
}

struct PendingRelation {
    tags: Vec<(String, String)>,
    outers: Vec<i64>,
    inners: Vec<i64>,
}

fn same_pt(a: (f64, f64), b: (f64, f64)) -> bool {
    (a.0 - b.0).abs() <= 1e-9 && (a.1 - b.1).abs() <= 1e-9
}

/// Chain open way segments end-to-end into closed polygon rings.
pub(crate) fn stitch_rings(segments: &[Vec<(f64, f64)>]) -> Vec<Vec<(f64, f64)>> {
    let mut rings = Vec::new();
    let mut open: Vec<Vec<(f64, f64)>> = Vec::new();
    for seg in segments {
        if seg.len() < 2 {
            continue;
        }
        if seg.len() >= 4
            && seg
                .first()
                .zip(seg.last())
                .is_some_and(|(a, b)| same_pt(*a, *b))
        {
            rings.push(seg.clone());
        } else {
            open.push(seg.clone());
        }
    }
    while let Some(mut cur) = open.pop() {
        let mut progressed = true;
        while progressed {
            progressed = false;
            if cur.len() >= 4
                && cur
                    .first()
                    .zip(cur.last())
                    .is_some_and(|(a, b)| same_pt(*a, *b))
            {
                rings.push(cur);
                cur = Vec::new();
                break;
            }
            let Some(&tail) = cur.last() else {
                break;
            };
            let found = open.iter().position(|cand| {
                cand.first().is_some_and(|&f| same_pt(tail, f))
                    || cand.last().is_some_and(|&l| same_pt(tail, l))
            });
            if let Some(idx) = found {
                let mut next = open.swap_remove(idx);
                if next.last().is_some_and(|&l| same_pt(tail, l))
                    && !next.first().is_some_and(|&f| same_pt(tail, f))
                {
                    next.reverse();
                }
                cur.extend(next.into_iter().skip(1));
                progressed = true;
            }
        }
        if cur.len() >= 4
            && cur
                .first()
                .zip(cur.last())
                .is_some_and(|(a, b)| same_pt(*a, *b))
        {
            rings.push(cur);
        }
    }
    rings
}

fn owned<'a>(tags: impl Iterator<Item = (&'a str, &'a str)>) -> Vec<(String, String)> {
    tags.map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

fn err(e: osmpbf::Error) -> GisError {
    GisError::Protocol(format!("pbf: {e}"))
}

/// Read matching features from a `.osm.pbf` file.
pub fn load(path: &Path, opts: &PbfOptions) -> Result<PbfLoad, GisError> {
    if opts.max_features == 0 {
        return Err(GisError::InvalidInput(
            "max_features must be at least 1".to_string(),
        ));
    }
    let mut out = PbfLoad::default();
    let mut ways: Vec<PendingWay> = Vec::new();
    let mut relations: Vec<PendingRelation> = Vec::new();
    let point = |tags: Vec<(String, String)>, lng: f64, lat: f64, out: &mut PbfLoad| {
        if !in_bbox(opts.bbox.as_ref(), lng, lat) {
            return;
        }
        if out.features.len() >= opts.max_features {
            out.truncated = true;
            return;
        }
        let (name, props) = props_and_name(&tags, &opts.filter);
        out.features.push(RawFeature {
            name,
            kind: "node".to_string(),
            lng,
            lat,
            geom_json: None,
            props,
        });
        out.nodes += 1;
    };
    ElementReader::from_path(path)
        .map_err(err)?
        .for_each(|el| match el {
            Element::Node(n) if opts.filter.matches(n.tags()) => {
                point(owned(n.tags()), n.lon(), n.lat(), &mut out)
            }
            Element::DenseNode(n) if opts.filter.matches(n.tags()) => {
                point(owned(n.tags()), n.lon(), n.lat(), &mut out)
            }
            Element::Way(w) if opts.ways && opts.filter.matches(w.tags()) => {
                ways.push(PendingWay {
                    tags: owned(w.tags()),
                    refs: w.refs().collect(),
                })
            }
            Element::Relation(r)
                if opts.ways
                    && opts.filter.matches(r.tags())
                    && r.tags()
                        .any(|(k, v)| k == "type" && (v == "multipolygon" || v == "boundary")) =>
            {
                let mut outers = Vec::new();
                let mut inners = Vec::new();
                for m in r.members() {
                    if m.member_type == RelMemberType::Way {
                        let role = m.role().unwrap_or("");
                        if role == "inner" {
                            inners.push(m.member_id);
                        } else if role.is_empty() || role == "outer" {
                            outers.push(m.member_id);
                        }
                    }
                }
                if !outers.is_empty() {
                    relations.push(PendingRelation {
                        tags: owned(r.tags()),
                        outers,
                        inners,
                    });
                }
            }
            _ => {}
        })
        .map_err(err)?;
    if ways.is_empty() && relations.is_empty() {
        return Ok(out);
    }
    let needed_ways: HashSet<i64> = relations
        .iter()
        .flat_map(|r| r.outers.iter().chain(r.inners.iter()).copied())
        .collect();
    let mut needed: HashSet<i64> = ways.iter().flat_map(|w| w.refs.iter().copied()).collect();
    let mut rel_way_refs: HashMap<i64, Vec<i64>> = HashMap::with_capacity(needed_ways.len());
    let mut coords: HashMap<i64, (f64, f64)> = HashMap::with_capacity(needed.len());
    ElementReader::from_path(path)
        .map_err(err)?
        .for_each(|el| match el {
            Element::Node(n) if needed.contains(&n.id()) => {
                coords.insert(n.id(), (n.lon(), n.lat()));
            }
            Element::DenseNode(n) if needed.contains(&n.id()) => {
                coords.insert(n.id(), (n.lon(), n.lat()));
            }
            Element::Way(w) if needed_ways.contains(&w.id()) => {
                rel_way_refs.insert(w.id(), w.refs().collect());
            }
            _ => {}
        })
        .map_err(err)?;
    if !rel_way_refs.is_empty() {
        let extra_nodes: HashSet<i64> = rel_way_refs
            .values()
            .flat_map(|refs| refs.iter().copied())
            .filter(|id| !coords.contains_key(id))
            .collect();
        if !extra_nodes.is_empty() {
            needed.extend(extra_nodes.iter().copied());
            ElementReader::from_path(path)
                .map_err(err)?
                .for_each(|el| match el {
                    Element::Node(n) if extra_nodes.contains(&n.id()) => {
                        coords.insert(n.id(), (n.lon(), n.lat()));
                    }
                    Element::DenseNode(n) if extra_nodes.contains(&n.id()) => {
                        coords.insert(n.id(), (n.lon(), n.lat()));
                    }
                    _ => {}
                })
                .map_err(err)?;
        }
    }
    for w in ways {
        let pts: Option<Vec<(f64, f64)>> = w.refs.iter().map(|r| coords.get(r).copied()).collect();
        let Some(pts) = pts.filter(|p| p.len() >= 2) else {
            out.incomplete_ways += 1;
            continue;
        };
        if !pts.iter().any(|&(x, y)| in_bbox(opts.bbox.as_ref(), x, y)) {
            continue;
        }
        if out.features.len() >= opts.max_features {
            out.truncated = true;
            break;
        }
        let closed = pts.len() >= 4 && pts.first() == pts.last();
        let n = pts.len() as f64;
        let (sx, sy) = pts.iter().fold((0.0, 0.0), |a, p| (a.0 + p.0, a.1 + p.1));
        let line: Vec<serde_json::Value> =
            pts.iter().map(|(x, y)| serde_json::json!([x, y])).collect();
        let geom = if closed && is_area(&w.tags) {
            serde_json::json!({"type": "Polygon", "coordinates": [line]})
        } else {
            serde_json::json!({"type": "LineString", "coordinates": line})
        };
        let (name, props) = props_and_name(&w.tags, &opts.filter);
        out.features.push(RawFeature {
            name,
            kind: "way".to_string(),
            lng: sx / n,
            lat: sy / n,
            geom_json: Some(geom.to_string()),
            props,
        });
        out.ways += 1;
    }
    for rel in relations {
        if out.features.len() >= opts.max_features {
            out.truncated = true;
            break;
        }
        let resolve = |way_ids: &[i64]| -> Vec<Vec<(f64, f64)>> {
            way_ids
                .iter()
                .filter_map(|wid| rel_way_refs.get(wid))
                .filter_map(|refs| {
                    refs.iter()
                        .map(|nid| coords.get(nid).copied())
                        .collect::<Option<Vec<_>>>()
                })
                .collect()
        };
        let outer_rings = stitch_rings(&resolve(&rel.outers));
        if outer_rings.is_empty() {
            out.incomplete_ways += 1;
            continue;
        }
        let inner_rings = stitch_rings(&resolve(&rel.inners));
        let all_outer_pts: Vec<(f64, f64)> =
            outer_rings.iter().flat_map(|r| r.iter().copied()).collect();
        if !all_outer_pts
            .iter()
            .any(|&(x, y)| in_bbox(opts.bbox.as_ref(), x, y))
        {
            continue;
        }
        let ring_json = |r: &[(f64, f64)]| -> serde_json::Value {
            serde_json::Value::Array(r.iter().map(|(x, y)| serde_json::json!([x, y])).collect())
        };
        let geom = if outer_rings.len() == 1 {
            let mut rings = Vec::with_capacity(1 + inner_rings.len());
            rings.push(ring_json(&outer_rings[0]));
            for hole in &inner_rings {
                rings.push(ring_json(hole));
            }
            serde_json::json!({"type": "Polygon", "coordinates": rings})
        } else {
            let mut polys = Vec::with_capacity(outer_rings.len());
            for (idx, outer) in outer_rings.iter().enumerate() {
                let mut rings = vec![ring_json(outer)];
                if idx == 0 {
                    for hole in &inner_rings {
                        rings.push(ring_json(hole));
                    }
                }
                polys.push(serde_json::Value::Array(rings));
            }
            serde_json::json!({"type": "MultiPolygon", "coordinates": polys})
        };
        let n = all_outer_pts.len().max(1) as f64;
        let (sx, sy) = all_outer_pts
            .iter()
            .fold((0.0, 0.0), |a, p| (a.0 + p.0, a.1 + p.1));
        let (name, props) = props_and_name(&rel.tags, &opts.filter);
        out.features.push(RawFeature {
            name,
            kind: "polygon".to_string(),
            lng: sx / n,
            lat: sy / n,
            geom_json: Some(geom.to_string()),
            props,
        });
        out.relations += 1;
    }
    Ok(out)
}

/// Minimal uncompressed PBF writer for tests (plain nodes and ways).
#[cfg(test)]
pub(crate) mod testpbf {
    fn varint(mut v: u64, out: &mut Vec<u8>) {
        while v >= 0x80 {
            out.push((v as u8) | 0x80);
            v >>= 7;
        }
        out.push(v as u8);
    }
    fn zig(v: i64) -> u64 {
        ((v << 1) ^ (v >> 63)) as u64
    }
    fn field_bytes(n: u32, b: &[u8], out: &mut Vec<u8>) {
        varint(u64::from(n << 3 | 2), out);
        varint(b.len() as u64, out);
        out.extend_from_slice(b);
    }
    fn field_varint(n: u32, v: u64, out: &mut Vec<u8>) {
        varint(u64::from(n << 3), out);
        varint(v, out);
    }
    fn packed(vals: impl Iterator<Item = u64>) -> Vec<u8> {
        let mut b = Vec::new();
        for v in vals {
            varint(v, &mut b);
        }
        b
    }
    fn blob(kind: &str, data: &[u8], out: &mut Vec<u8>) {
        let mut blob = Vec::new();
        field_bytes(1, data, &mut blob);
        field_varint(2, data.len() as u64, &mut blob);
        let mut header = Vec::new();
        field_bytes(1, kind.as_bytes(), &mut header);
        field_varint(3, blob.len() as u64, &mut header);
        out.extend_from_slice(&(header.len() as u32).to_be_bytes());
        out.extend_from_slice(&header);
        out.extend_from_slice(&blob);
    }

    /// Nodes: (id, lng, lat, tags); ways: (id, refs, tags).
    pub(crate) type NodeSpec<'a> = (i64, f64, f64, &'a [(&'a str, &'a str)]);
    pub(crate) type WaySpec<'a> = (i64, &'a [i64], &'a [(&'a str, &'a str)]);

    pub(crate) fn write(nodes: &[NodeSpec], ways: &[WaySpec]) -> Vec<u8> {
        let mut strings: Vec<String> = vec![String::new()];
        let mut idx = |s: &str| -> u64 {
            if let Some(i) = strings.iter().position(|x| x == s) {
                return i as u64;
            }
            strings.push(s.to_string());
            (strings.len() - 1) as u64
        };
        let mut group = Vec::new();
        for (id, lng, lat, tags) in nodes {
            let keys: Vec<u64> = tags.iter().map(|(k, _)| idx(k)).collect();
            let vals: Vec<u64> = tags.iter().map(|(_, v)| idx(v)).collect();
            let mut n = Vec::new();
            field_varint(1, zig(*id), &mut n);
            field_bytes(2, &packed(keys.into_iter()), &mut n);
            field_bytes(3, &packed(vals.into_iter()), &mut n);
            field_varint(8, zig((lat * 1e7).round() as i64), &mut n);
            field_varint(9, zig((lng * 1e7).round() as i64), &mut n);
            field_bytes(1, &n, &mut group);
        }
        for (id, refs, tags) in ways {
            let keys: Vec<u64> = tags.iter().map(|(k, _)| idx(k)).collect();
            let vals: Vec<u64> = tags.iter().map(|(_, v)| idx(v)).collect();
            let mut w = Vec::new();
            field_varint(1, *id as u64, &mut w);
            field_bytes(2, &packed(keys.into_iter()), &mut w);
            field_bytes(3, &packed(vals.into_iter()), &mut w);
            let mut prev = 0i64;
            let deltas: Vec<u64> = refs
                .iter()
                .map(|r| {
                    let d = r - prev;
                    prev = *r;
                    zig(d)
                })
                .collect();
            field_bytes(8, &packed(deltas.into_iter()), &mut w);
            field_bytes(3, &w, &mut group);
        }
        let mut table = Vec::new();
        for s in &strings {
            field_bytes(1, s.as_bytes(), &mut table);
        }
        let mut block = Vec::new();
        field_bytes(1, &table, &mut block);
        field_bytes(2, &group, &mut block);
        let mut head = Vec::new();
        field_bytes(4, b"OsmSchema-V0.6", &mut head);
        let mut out = Vec::new();
        blob("OSMHeader", &head, &mut out);
        blob("OSMData", &block, &mut out);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        testpbf::write(
            &[
                (
                    1,
                    16.36,
                    48.21,
                    &[("amenity", "pharmacy"), ("name", "Apotheke Alsergrund")],
                ),
                (2, 16.37, 48.22, &[("amenity", "cafe")]),
                (3, 11.40, 47.26, &[("amenity", "pharmacy")]),
                (10, 16.35, 48.20, &[]),
                (11, 16.36, 48.20, &[]),
                (12, 16.36, 48.21, &[]),
            ],
            &[
                (
                    100,
                    &[10, 11, 12, 10],
                    &[("building", "yes"), ("name", "Block")],
                ),
                (101, &[10, 11], &[("highway", "residential")]),
                (102, &[10, 11, 12, 10], &[("highway", "pedestrian")]),
                (103, &[10, 99], &[("building", "yes")]),
            ],
        )
    }

    fn opts(filter: &str) -> Result<PbfOptions, GisError> {
        Ok(PbfOptions {
            filter: TagFilter::parse(filter)?,
            bbox: None,
            ways: true,
            max_features: 1000,
        })
    }

    fn file(tag: &str) -> Result<std::path::PathBuf, GisError> {
        let p = std::env::temp_dir().join(format!("giscraft-{tag}-{}.osm.pbf", std::process::id()));
        std::fs::write(&p, sample()).map_err(|e| GisError::Protocol(e.to_string()))?;
        Ok(p)
    }

    #[test]
    fn filter_parsing() {
        assert!(TagFilter::parse("").is_err());
        assert!(TagFilter::parse("amenity=").is_err());
        let f = TagFilter::parse("amenity=pharmacy, shop");
        assert!(f.is_ok_and(|f| f.rules.len() == 2));
    }

    #[test]
    fn nodes_match_by_key_and_value_and_bbox() -> Result<(), GisError> {
        let p = file("nodes")?;
        let all = load(&p, &opts("amenity=pharmacy")?)?;
        assert_eq!(all.nodes, 2);
        assert_eq!(all.features[0].name, "Apotheke Alsergrund");
        assert!(
            (all.features[0].lng - 16.36).abs() < 1e-7
                && (all.features[0].lat - 48.21).abs() < 1e-7
        );
        assert!(all.features[1].name.contains("amenity=pharmacy"));
        let mut vienna = opts("amenity")?;
        vienna.bbox = Some(Bbox::new(16.2, 48.1, 16.6, 48.4)?);
        let v = load(&p, &vienna)?;
        assert_eq!(
            v.nodes, 2,
            "the Innsbruck pharmacy is outside, the cafe inside"
        );
        let mut capped = opts("amenity")?;
        capped.max_features = 1;
        assert!(load(&p, &capped)?.truncated);
        let _ = std::fs::remove_file(&p);
        Ok(())
    }

    #[test]
    fn ways_become_polygons_or_lines_and_incomplete_ones_are_counted() -> Result<(), GisError> {
        let p = file("ways")?;
        let b = load(&p, &opts("building")?)?;
        assert_eq!((b.ways, b.incomplete_ways), (1, 1));
        assert!(b.features[0]
            .geom_json
            .as_deref()
            .is_some_and(|g| g.contains("Polygon")));
        assert!(b.features[0]
            .props
            .as_deref()
            .is_some_and(|g| g.contains("\"building\":\"yes\"")));
        let h = load(&p, &opts("highway")?)?;
        assert_eq!(h.ways, 2);
        assert!(
            h.features.iter().all(|f| f
                .geom_json
                .as_deref()
                .is_some_and(|g| g.contains("LineString"))),
            "a closed highway stays a line"
        );
        let mut no_ways = opts("building")?;
        no_ways.ways = false;
        assert!(load(&p, &no_ways)?.features.is_empty());
        let _ = std::fs::remove_file(&p);
        Ok(())
    }

    #[test]
    fn stitch_rings_chains_open_and_reversed_multipolygon_ways() {
        let seg1 = vec![(16.30, 48.20), (16.32, 48.20), (16.32, 48.22)];
        // Reversed second half completing the outer square
        let seg2 = vec![(16.30, 48.20), (16.30, 48.22), (16.32, 48.22)];
        let rings = stitch_rings(&[seg1, seg2]);
        assert_eq!(rings.len(), 1);
        assert_eq!(rings[0].len(), 5);
        assert_eq!(rings[0].first(), rings[0].last());
    }
}
