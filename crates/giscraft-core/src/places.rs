//! Plain-language place categories for "Find places": what a person asks for
//! ("pharmacies") mapped to the OpenStreetMap tag that finds it (`amenity=pharmacy`).
//! Pure data and math, no network; the search itself is the Overpass tag query.
use crate::geo::{haversine_m, LonLat};

/// One searchable category.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaceCategory {
    /// Group heading in the panel.
    pub group: &'static str,
    /// What the user reads and clicks, also the layer name.
    pub label: &'static str,
    pub key: &'static str,
    pub value: &'static str,
}

const fn cat(
    group: &'static str,
    label: &'static str,
    key: &'static str,
    value: &'static str,
) -> PlaceCategory {
    PlaceCategory {
        group,
        label,
        key,
        value,
    }
}

/// Everyday categories, in panel order. Every tag is a standard, widely used OSM tag.
pub const PLACE_CATEGORIES: &[PlaceCategory] = &[
    cat("Food and drink", "Cafes", "amenity", "cafe"),
    cat("Food and drink", "Restaurants", "amenity", "restaurant"),
    cat("Food and drink", "Bars and pubs", "amenity", "bar"),
    cat("Food and drink", "Bakeries", "shop", "bakery"),
    cat("Food and drink", "Ice cream", "amenity", "ice_cream"),
    cat("Shopping", "Supermarkets", "shop", "supermarket"),
    cat("Shopping", "Bookshops", "shop", "books"),
    cat("Shopping", "Bike shops", "shop", "bicycle"),
    cat("Shopping", "Hairdressers", "shop", "hairdresser"),
    cat("Health", "Pharmacies", "amenity", "pharmacy"),
    cat("Health", "Doctors", "amenity", "doctors"),
    cat("Health", "Dentists", "amenity", "dentist"),
    cat("Health", "Vets", "amenity", "veterinary"),
    cat("Everyday", "Cash machines", "amenity", "atm"),
    cat("Everyday", "Post boxes", "amenity", "post_box"),
    cat("Everyday", "Public toilets", "amenity", "toilets"),
    cat("Everyday", "Drinking water", "amenity", "drinking_water"),
    cat("Everyday", "Bike parking", "amenity", "bicycle_parking"),
    cat("Outdoors", "Playgrounds", "leisure", "playground"),
    cat("Outdoors", "Parks", "leisure", "park"),
    cat("Outdoors", "Benches", "amenity", "bench"),
    cat("Outdoors", "Dog parks", "leisure", "dog_park"),
    cat("Culture", "Museums", "tourism", "museum"),
    cat("Culture", "Libraries", "amenity", "library"),
    cat("Culture", "Cinemas", "amenity", "cinema"),
    cat("Culture", "Viewpoints", "tourism", "viewpoint"),
];

/// Overpass answers at most this many places per search (`out geom 100`).
pub const MAX_RESULTS: usize = 100;

/// Below this zoom the visible area is too large for a quick, polite Overpass query.
pub const MIN_SEARCH_ZOOM: f32 = 11.0;

/// Look a category up by its label, case-insensitive.
/// A category by its label ("Pharmacies") or, failing that, its OSM value
/// ("pharmacy", "fast_food"), case-insensitive.
pub fn category(label: &str) -> Option<PlaceCategory> {
    let l = label.trim().to_lowercase();
    let all = || PLACE_CATEGORIES.iter().copied();
    all()
        .find(|c| c.label.to_lowercase() == l)
        .or_else(|| all().find(|c| c.value.to_lowercase() == l))
}

/// Categories whose label or tag contains the filter text (empty filter: all).
pub fn filter(text: &str) -> Vec<PlaceCategory> {
    let t = text.trim().to_lowercase();
    PLACE_CATEGORIES
        .iter()
        .copied()
        .filter(|c| {
            t.is_empty()
                || c.label.to_lowercase().contains(&t)
                || c.value.replace('_', " ").contains(&t)
                || c.group.to_lowercase().contains(&t)
        })
        .collect()
}

/// Layer id for a category's results, stable so a repeat search replaces the layer.
pub fn layer_id(c: &PlaceCategory) -> String {
    format!("places-{}", c.value.replace('_', "-"))
}

/// Distance in metres from `from` to (lng, lat); None for coordinates out of range.
pub fn distance_m(from: (f64, f64), lng: f64, lat: f64) -> Option<f64> {
    let a = LonLat::new(from.0, from.1).ok()?;
    let b = LonLat::new(lng, lat).ok()?;
    Some(haversine_m(a, b))
}

/// "120 m" / "1.4 km": distances as people say them.
pub fn human_distance(m: f64) -> String {
    if m < 1000.0 {
        format!("{} m", ((m / 10.0).round() * 10.0) as i64)
    } else {
        format!("{:.1} km", m / 1000.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_category_is_unique_and_has_a_clean_tag() {
        let mut labels = std::collections::HashSet::new();
        for c in PLACE_CATEGORIES {
            assert!(labels.insert(c.label), "duplicate label {}", c.label);
            for part in [c.key, c.value] {
                assert!(
                    !part.is_empty() && part.chars().all(|ch| ch.is_ascii_lowercase() || ch == '_'),
                    "odd tag part '{part}' in {}",
                    c.label
                );
            }
            // The tag must pass the same fence the Overpass builder applies.
            assert!(crate::overpass::build_tag_query(c.key, c.value, None).is_ok());
        }
    }

    #[test]
    fn lookup_and_filter_use_plain_words() {
        assert_eq!(category("pharmacies").map(|c| c.value), Some("pharmacy"));
        assert_eq!(
            category(" PHARMACY ").map(|c| c.label),
            Some("Pharmacies"),
            "OSM value works too"
        );
        let values: std::collections::HashSet<_> =
            PLACE_CATEGORIES.iter().map(|c| c.value).collect();
        assert_eq!(
            values.len(),
            PLACE_CATEGORIES.len(),
            "OSM values are unique, so a value names one category"
        );
        assert!(category("nope").is_none());
        let f = filter("toilet");
        assert_eq!(f.len(), 1);
        assert_eq!(filter("").len(), PLACE_CATEGORIES.len());
        assert!(filter("health").len() >= 3, "group names match too");
    }

    #[test]
    fn layer_ids_and_distances_read_well() {
        let c = category("Public toilets").unwrap_or(PLACE_CATEGORIES[0]);
        assert_eq!(layer_id(&c), "places-toilets");
        assert_eq!(human_distance(123.0), "120 m");
        assert_eq!(human_distance(1430.0), "1.4 km");
        // Stephansplatz to Karlsplatz is roughly 900 m.
        let d = distance_m((16.3725, 48.2085), 16.3700, 48.2009).unwrap_or(0.0);
        assert!((700.0..1100.0).contains(&d), "{d}");
        assert!(distance_m((500.0, 0.0), 0.0, 0.0).is_none());
    }
}
