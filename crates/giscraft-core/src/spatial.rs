//! Spatial indexes (R-tree, `rstar`):
//! - [`BboxIndex`]: feature bounding boxes in lng/lat, for picking under the
//!   cursor and drawing only what is in view;
//! - [`NearestIndex`]: points on the unit sphere, so the straight-line nearest
//!   neighbour is the great-circle nearest neighbour (exact, no lat/lng skew).
use rstar::primitives::{GeomWithData, Rectangle};
use rstar::{RTree, AABB};

type BoxItem = GeomWithData<Rectangle<[f64; 2]>, usize>;

/// Feature bounding boxes `(min_lng, min_lat, max_lng, max_lat)` by index.
#[derive(Debug, Default)]
pub struct BboxIndex {
    tree: RTree<BoxItem>,
}

impl BboxIndex {
    /// Bulk-load `(index, bbox)` pairs; non-finite boxes are skipped.
    pub fn build(items: impl IntoIterator<Item = (usize, (f64, f64, f64, f64))>) -> Self {
        let boxes: Vec<BoxItem> = items
            .into_iter()
            .filter(|(_, b)| {
                b.0.is_finite() && b.1.is_finite() && b.2.is_finite() && b.3.is_finite()
            })
            .map(|(i, (x0, y0, x1, y1))| {
                GeomWithData::new(
                    Rectangle::from_corners([x0.min(x1), y0.min(y1)], [x0.max(x1), y0.max(y1)]),
                    i,
                )
            })
            .collect();
        Self {
            tree: RTree::bulk_load(boxes),
        }
    }

    pub fn len(&self) -> usize {
        self.tree.size()
    }

    pub fn is_empty(&self) -> bool {
        self.tree.size() == 0
    }

    /// Indices whose box intersects the query box, ascending (draw order).
    pub fn query(&self, min_lng: f64, min_lat: f64, max_lng: f64, max_lat: f64) -> Vec<usize> {
        let env = AABB::from_corners([min_lng, min_lat], [max_lng, max_lat]);
        let mut out: Vec<usize> = self
            .tree
            .locate_in_envelope_intersecting(env)
            .map(|g| g.data)
            .collect();
        out.sort_unstable();
        out
    }
}

/// Bounding box of a feature: its GeoJSON coordinates, or the point itself.
pub fn feature_bbox(lng: f64, lat: f64, geom_json: Option<&str>) -> (f64, f64, f64, f64) {
    let mut b = (lng, lat, lng, lat);
    let Some(v) = geom_json.and_then(|g| serde_json::from_str::<serde_json::Value>(g).ok()) else {
        return b;
    };
    fn walk(v: &serde_json::Value, b: &mut (f64, f64, f64, f64), first: &mut bool) {
        if let Some(a) = v.as_array() {
            if let (Some(x), Some(y)) = (
                a.first().and_then(serde_json::Value::as_f64),
                a.get(1).and_then(serde_json::Value::as_f64),
            ) {
                if a.len() <= 3 {
                    if *first {
                        *b = (x, y, x, y);
                        *first = false;
                    } else {
                        *b = (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y));
                    }
                    return;
                }
            }
            for c in a {
                walk(c, b, first);
            }
        }
    }
    if let Some(c) = v.get("coordinates") {
        let mut first = true;
        walk(c, &mut b, &mut first);
    }
    b
}

fn to_xyz(lng: f64, lat: f64) -> [f64; 3] {
    let (la, lo) = (lat.to_radians(), lng.to_radians());
    [la.cos() * lo.cos(), la.cos() * lo.sin(), la.sin()]
}

/// Points for great-circle nearest-neighbour search.
#[derive(Debug, Default)]
pub struct NearestIndex {
    tree: RTree<GeomWithData<[f64; 3], usize>>,
}

impl NearestIndex {
    /// `(index, lng, lat)`; non-finite points are skipped.
    pub fn build(points: impl IntoIterator<Item = (usize, f64, f64)>) -> Self {
        let pts = points
            .into_iter()
            .filter(|(_, x, y)| x.is_finite() && y.is_finite())
            .map(|(i, lng, lat)| GeomWithData::new(to_xyz(lng, lat), i))
            .collect();
        Self {
            tree: RTree::bulk_load(pts),
        }
    }

    /// Index of the point nearest to (lng, lat) along the sphere.
    pub fn nearest(&self, lng: f64, lat: f64) -> Option<usize> {
        self.tree.nearest_neighbor(to_xyz(lng, lat)).map(|g| g.data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bbox_query_finds_only_what_intersects() {
        let idx = BboxIndex::build([
            (0, (16.30, 48.20, 16.30, 48.20)),
            (1, (16.35, 48.21, 16.40, 48.25)),
            (2, (139.7, 35.6, 139.8, 35.7)),
            (3, (f64::NAN, 0.0, 1.0, 1.0)),
        ]);
        assert_eq!(idx.len(), 3, "the NaN box is skipped");
        assert_eq!(idx.query(16.29, 48.19, 16.36, 48.22), vec![0, 1]);
        assert_eq!(
            idx.query(16.39, 48.24, 16.5, 48.3),
            vec![1],
            "touching a big box counts"
        );
        assert!(idx.query(0.0, 0.0, 1.0, 1.0).is_empty());
    }

    #[test]
    fn feature_bbox_covers_every_coordinate() {
        let poly = r#"{"type":"Polygon","coordinates":[[[16.3,48.2],[16.4,48.2],[16.4,48.25],[16.3,48.2]]]}"#;
        assert_eq!(
            feature_bbox(16.35, 48.22, Some(poly)),
            (16.3, 48.2, 16.4, 48.25)
        );
        assert_eq!(feature_bbox(1.0, 2.0, None), (1.0, 2.0, 1.0, 2.0));
        assert_eq!(feature_bbox(1.0, 2.0, Some("junk")), (1.0, 2.0, 1.0, 2.0));
    }

    #[test]
    fn nearest_is_great_circle_nearest() {
        // At 60 N a degree of longitude is half a degree of latitude: point 1
        // (0.15 deg east, about 8.4 km) is nearer than point 0 (0.1 deg north,
        // about 11.1 km), though a naive lng/lat distance says the opposite.
        let idx = NearestIndex::build([(0, 10.0, 60.1), (1, 10.15, 60.0), (2, -50.0, 0.0)]);
        assert_eq!(idx.nearest(10.0, 60.0), Some(1));
        assert_eq!(idx.nearest(-49.0, 1.0), Some(2));
        assert_eq!(NearestIndex::build([]).nearest(0.0, 0.0), None);
    }
}
