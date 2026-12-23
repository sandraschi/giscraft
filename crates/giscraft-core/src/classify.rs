//! Feature attributes and classified symbology.
//!
//! Attributes are a JSON object per feature (GeoJSON properties, CSV columns,
//! OSM tags). A layer can colour its features by one attribute:
//! - categorized: one colour per value (the 12 most frequent; the rest "other"),
//! - graduated: numeric classes (equal interval or quantile) on a ramp from a
//!   pale tint to the layer colour,
//! - own: every feature brings its colour in a second attribute.
//!
//! Features without the attribute are grey and counted as "(no value)", never
//! dropped. Pure logic, no UI: the canvas, the renderer, MCP and the web
//! preview all colour through here.
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Colour for features without the attribute.
pub const NO_VALUE: (u8, u8, u8) = (140, 140, 140);
/// Colour for categories beyond the palette.
pub const OTHER: (u8, u8, u8) = (95, 95, 105);
/// At most this many categories get their own colour.
pub const MAX_CATEGORIES: usize = 12;

/// Qualitative palette, chosen for distinct hues on dark and light basemaps.
const PALETTE: [(u8, u8, u8); MAX_CATEGORIES] = [
    (230, 85, 13),
    (49, 130, 189),
    (49, 163, 84),
    (222, 45, 38),
    (117, 107, 177),
    (253, 174, 107),
    (99, 99, 99),
    (214, 97, 176),
    (188, 189, 34),
    (23, 190, 207),
    (140, 86, 75),
    (158, 202, 225),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    EqualInterval,
    Quantile,
}

/// How a layer colours its features by an attribute.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum Classification {
    Categorized {
        field: String,
    },
    Graduated {
        field: String,
        /// 2..=9
        classes: u8,
        method: Method,
    },
    /// Colours come with the data: `color` names the "#rrggbb" attribute,
    /// `field` the one that labels the legend.
    Own {
        field: String,
        color: String,
    },
}

impl Classification {
    pub fn field(&self) -> &str {
        match self {
            Classification::Categorized { field }
            | Classification::Graduated { field, .. }
            | Classification::Own { field, .. } => field,
        }
    }

    /// Stored form (`layers.classify`); empty means single symbol.
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// Parse the stored form. Empty is `Ok(None)`; junk is an error.
    pub fn from_json(raw: &str) -> Result<Option<Self>, String> {
        let raw = raw.trim();
        if raw.is_empty() {
            return Ok(None);
        }
        let c: Self = serde_json::from_str(raw).map_err(|e| format!("bad classification: {e}"))?;
        c.validate()?;
        Ok(Some(c))
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.field().trim().is_empty() {
            return Err("classification field must not be empty".to_string());
        }
        if let Classification::Graduated { classes, .. } = self {
            if !(2..=9).contains(classes) {
                return Err(format!("classes must be 2..9, got {classes}"));
            }
        }
        Ok(())
    }
}

/// A classification from tool arguments. `Ok(None)`: leave it as it is;
/// `Ok(Some(None))`: back to single symbol; `Ok(Some(Some(c)))`: classify.
/// Field, classes or method without a mode is an error.
pub fn from_args(
    mode: Option<&str>,
    field: Option<&str>,
    classes: Option<u64>,
    method: Option<&str>,
) -> Result<Option<Option<Classification>>, String> {
    let Some(mode) = mode.map(str::trim).filter(|m| !m.is_empty()) else {
        if field.is_some() || classes.is_some() || method.is_some() {
            return Err(
                "classify_mode is required with classify_field, classes or method".to_string(),
            );
        }
        return Ok(None);
    };
    let field = field.map(str::trim).unwrap_or_default().to_string();
    let c = match mode {
        "single" | "none" => return Ok(Some(None)),
        "categorized" => Classification::Categorized { field },
        "graduated" => {
            let classes = u8::try_from(classes.unwrap_or(5))
                .map_err(|_| "classes must be 2..9".to_string())?;
            let method = match method.map(str::trim).unwrap_or("equal_interval") {
                "equal_interval" => Method::EqualInterval,
                "quantile" => Method::Quantile,
                other => {
                    return Err(format!(
                        "method must be equal_interval or quantile, got '{other}'"
                    ))
                }
            };
            Classification::Graduated {
                field,
                classes,
                method,
            }
        }
        other => {
            return Err(format!(
                "classify_mode must be single, categorized or graduated, got '{other}'"
            ))
        }
    };
    c.validate()?;
    Ok(Some(Some(c)))
}

/// One legend line.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LegendEntry {
    pub label: String,
    pub color: (u8, u8, u8),
    pub count: usize,
}

/// Colours per feature (same order as the input) and the legend.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Classified {
    pub colors: Vec<(u8, u8, u8)>,
    pub legend: Vec<LegendEntry>,
    /// Why nothing could be classified (e.g. no numeric values), if so.
    pub note: Option<String>,
}

/// The attributes of one feature (empty when there are none or they are junk).
pub fn attr_map(props: Option<&str>) -> Map<String, Value> {
    props
        .and_then(|p| serde_json::from_str::<Value>(p).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

/// A value as table text: strings bare, numbers without a trailing ".0".
pub fn attr_display(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => match n.as_f64() {
            Some(f) if f.fract() == 0.0 && f.abs() < 1e15 => format!("{}", f as i64),
            Some(f) => format!("{f}"),
            None => n.to_string(),
        },
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// A value as a number: JSON numbers and numeric strings (CSV often quotes).
pub fn attr_number(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    }
    .filter(|f| f.is_finite())
}

/// Attribute keys over many features with how often each occurs, most
/// frequent first, then by name.
pub fn attribute_keys<'a>(
    props: impl IntoIterator<Item = Option<&'a str>>,
) -> Vec<(String, usize)> {
    let mut counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for p in props {
        for k in attr_map(p).keys() {
            *counts.entry(k.clone()).or_default() += 1;
        }
    }
    let mut v: Vec<(String, usize)> = counts.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    v
}

fn lerp(a: (u8, u8, u8), b: (u8, u8, u8), t: f64) -> (u8, u8, u8) {
    let t = t.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (f64::from(x) + (f64::from(y) - f64::from(x)) * t).round() as u8;
    (m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
}

fn fmt_break(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else if v.abs() >= 100.0 {
        format!("{v:.0}")
    } else {
        format!("{v:.2}")
    }
}

/// Class breaks (n + 1 values from min to max) for sorted values.
fn breaks(sorted: &[f64], n: usize, method: Method) -> Vec<f64> {
    let (lo, hi) = (sorted[0], sorted[sorted.len() - 1]);
    match method {
        Method::EqualInterval => (0..=n)
            .map(|i| lo + (hi - lo) * i as f64 / n as f64)
            .collect(),
        Method::Quantile => (0..=n)
            .map(|i| {
                let idx = ((sorted.len() - 1) as f64 * i as f64 / n as f64).round() as usize;
                sorted[idx.min(sorted.len() - 1)]
            })
            .collect(),
    }
}

/// Colour each feature by `c`. `props` are the features' attribute JSON;
/// `base` is the layer colour (the dark end of the graduated ramp).
pub fn classify(c: &Classification, props: &[Option<&str>], base: (u8, u8, u8)) -> Classified {
    let field = c.field();
    let values: Vec<Option<Value>> = props
        .iter()
        .map(|p| attr_map(*p).remove(field).filter(|v| !v.is_null()))
        .collect();
    let missing = values.iter().filter(|v| v.is_none()).count();
    let mut out = Classified {
        colors: vec![NO_VALUE; props.len()],
        legend: Vec::new(),
        note: None,
    };
    match c {
        Classification::Own { color, .. } => {
            let mut seen: Vec<LegendEntry> = Vec::new();
            for (i, p) in props.iter().enumerate() {
                let own = attr_map(*p)
                    .get(color)
                    .and_then(Value::as_str)
                    .and_then(|s| crate::tiles::parse_layer_color(s).ok().flatten());
                let Some(rgb) = own else { continue };
                out.colors[i] = rgb;
                let Some(label) = values[i].as_ref().map(attr_display) else {
                    continue;
                };
                match seen.iter_mut().find(|e| e.label == label && e.color == rgb) {
                    Some(e) => e.count += 1,
                    None => seen.push(LegendEntry {
                        label,
                        color: rgb,
                        count: 1,
                    }),
                }
            }
            // Numbers in order of size, other labels as they come.
            seen.sort_by(
                |a, b| match (a.label.parse::<f64>(), b.label.parse::<f64>()) {
                    (Ok(x), Ok(y)) => x.total_cmp(&y),
                    _ => std::cmp::Ordering::Equal,
                },
            );
            if seen.is_empty() {
                out.note = Some(format!("no feature has a colour in '{color}'"));
            }
            out.legend = seen;
            return out;
        }
        Classification::Categorized { .. } => {
            let mut counts: std::collections::HashMap<String, usize> =
                std::collections::HashMap::new();
            for v in values.iter().flatten() {
                *counts.entry(attr_display(v)).or_default() += 1;
            }
            let mut cats: Vec<(String, usize)> = counts.into_iter().collect();
            cats.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            let colour_of = |label: &str| -> (u8, u8, u8) {
                cats.iter()
                    .take(MAX_CATEGORIES)
                    .position(|(l, _)| l == label)
                    .map(|i| PALETTE[i])
                    .unwrap_or(OTHER)
            };
            for (i, v) in values.iter().enumerate() {
                if let Some(v) = v {
                    out.colors[i] = colour_of(&attr_display(v));
                }
            }
            for (i, (label, count)) in cats.iter().enumerate().take(MAX_CATEGORIES) {
                out.legend.push(LegendEntry {
                    label: label.clone(),
                    color: PALETTE[i],
                    count: *count,
                });
            }
            let rest: usize = cats.iter().skip(MAX_CATEGORIES).map(|(_, n)| n).sum();
            if rest > 0 {
                out.legend.push(LegendEntry {
                    label: format!("other ({} values)", cats.len() - MAX_CATEGORIES),
                    color: OTHER,
                    count: rest,
                });
            }
            if cats.is_empty() {
                out.note = Some(format!("no feature has '{field}'"));
            }
        }
        Classification::Graduated {
            classes, method, ..
        } => {
            let nums: Vec<Option<f64>> = values
                .iter()
                .map(|v| v.as_ref().and_then(attr_number))
                .collect();
            let mut sorted: Vec<f64> = nums.iter().flatten().copied().collect();
            sorted.sort_by(|a, b| a.total_cmp(b));
            let non_numeric = values.iter().flatten().count() - sorted.len();
            if sorted.len() < 2 || sorted[0] == sorted[sorted.len() - 1] {
                out.note = Some(format!(
                    "'{field}' needs at least two different numbers to grade ({} numeric values)",
                    sorted.len()
                ));
            } else {
                let n = usize::from(*classes);
                let b = breaks(&sorted, n, *method);
                let pale = lerp(base, (255, 250, 230), 0.85);
                let ramp: Vec<(u8, u8, u8)> = (0..n)
                    .map(|i| lerp(pale, base, i as f64 / (n - 1) as f64))
                    .collect();
                let class_of =
                    |x: f64| -> usize { (0..n).find(|&i| x <= b[i + 1]).unwrap_or(n - 1) };
                let mut counts = vec![0_usize; n];
                for (i, x) in nums.iter().enumerate() {
                    if let Some(x) = x {
                        let k = class_of(*x);
                        counts[k] += 1;
                        out.colors[i] = ramp[k];
                    }
                }
                for k in 0..n {
                    out.legend.push(LegendEntry {
                        label: format!("{} - {}", fmt_break(b[k]), fmt_break(b[k + 1])),
                        color: ramp[k],
                        count: counts[k],
                    });
                }
                if non_numeric > 0 {
                    out.note = Some(format!(
                        "{non_numeric} non-numeric values of '{field}' are shown as no value"
                    ));
                }
            }
        }
    }
    if missing > 0 {
        out.legend.push(LegendEntry {
            label: "(no value)".to_string(),
            color: NO_VALUE,
            count: missing,
        });
    }
    out
}

/// Per-feature colour overrides plus each classified layer's result.
pub type FeatureColors = (
    Vec<Option<(u8, u8, u8)>>,
    std::collections::HashMap<String, Classified>,
);

/// Colour overrides for every feature of a classified layer, aligned with
/// `features` ((layer id, attributes)); None for features of single-symbol
/// layers. `layers` are (id, classification JSON, layer colour). Also returns
/// each classified layer's result (legend, note) by layer id. A stored
/// classification that does not parse leaves its layer single-symbol.
pub fn feature_colors(
    features: &[(&str, Option<&str>)],
    layers: &[(&str, &str, (u8, u8, u8))],
) -> FeatureColors {
    let mut colors = vec![None; features.len()];
    let mut per_layer = std::collections::HashMap::new();
    for (id, raw, base) in layers {
        let Ok(Some(c)) = Classification::from_json(raw) else {
            continue;
        };
        let idx: Vec<usize> = features
            .iter()
            .enumerate()
            .filter(|(_, f)| f.0 == *id)
            .map(|(i, _)| i)
            .collect();
        let props: Vec<Option<&str>> = idx.iter().map(|&i| features[i].1).collect();
        let r = classify(&c, &props, *base);
        for (k, &i) in idx.iter().enumerate() {
            colors[i] = r.colors.get(k).copied();
        }
        per_layer.insert(id.to_string(), r);
    }
    (colors, per_layer)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(v: &str) -> Option<String> {
        Some(v.to_string())
    }

    #[test]
    fn categorized_colours_by_value_most_frequent_first() {
        let raw = [
            p(r#"{"cuisine":"pizza"}"#),
            p(r#"{"cuisine":"coffee"}"#),
            p(r#"{"cuisine":"pizza"}"#),
            None,
            p(r#"{"other":1}"#),
        ];
        let props: Vec<Option<&str>> = raw.iter().map(|o| o.as_deref()).collect();
        let c = Classification::Categorized {
            field: "cuisine".into(),
        };
        let r = classify(&c, &props, (255, 0, 0));
        assert_eq!(r.colors[0], r.colors[2], "same value, same colour");
        assert_ne!(r.colors[0], r.colors[1]);
        assert_eq!(r.colors[3], NO_VALUE);
        assert_eq!(r.colors[4], NO_VALUE);
        let labels: Vec<(&str, usize)> = r
            .legend
            .iter()
            .map(|e| (e.label.as_str(), e.count))
            .collect();
        assert_eq!(labels, [("pizza", 2), ("coffee", 1), ("(no value)", 2)]);
    }

    #[test]
    fn categorized_beyond_the_palette_is_other() {
        let raw: Vec<Option<String>> = (0..20)
            .map(|i| p(&format!("{{\"k\":\"v{i:02}\"}}")))
            .collect();
        let props: Vec<Option<&str>> = raw.iter().map(|o| o.as_deref()).collect();
        let r = classify(
            &Classification::Categorized { field: "k".into() },
            &props,
            (0, 0, 0),
        );
        assert_eq!(r.legend.len(), MAX_CATEGORIES + 1);
        assert_eq!(r.legend.last().map(|e| e.count), Some(8));
        assert_eq!(r.colors.iter().filter(|c| **c == OTHER).count(), 8);
    }

    #[test]
    fn graduated_equal_interval_and_quantile() {
        let raw: Vec<Option<String>> = [0.0, 10.0, 20.0, 30.0, 40.0, 100.0]
            .iter()
            .map(|v| p(&format!("{{\"pop\":{v}}}")))
            .chain([p(r#"{"pop":"55"}"#), p(r#"{"pop":"n/a"}"#)])
            .collect();
        let props: Vec<Option<&str>> = raw.iter().map(|o| o.as_deref()).collect();
        let eq = classify(
            &Classification::Graduated {
                field: "pop".into(),
                classes: 2,
                method: Method::EqualInterval,
            },
            &props,
            (200, 0, 0),
        );
        // Breaks 0 - 50 - 100: six values low, 55 (a numeric string) and 100 high.
        assert_eq!(eq.legend[0].label, "0 - 50");
        assert_eq!(eq.legend[0].count, 5);
        assert_eq!(eq.legend[1].count, 2);
        assert_eq!(
            eq.colors[5],
            (200, 0, 0),
            "the top class is the layer colour"
        );
        assert_eq!(eq.colors[7], NO_VALUE, "non-numeric is no value");
        assert!(eq
            .note
            .as_deref()
            .is_some_and(|n| n.contains("non-numeric")));
        let q = classify(
            &Classification::Graduated {
                field: "pop".into(),
                classes: 2,
                method: Method::Quantile,
            },
            &props,
            (200, 0, 0),
        );
        let counts: Vec<usize> = q.legend.iter().take(2).map(|e| e.count).collect();
        assert!(
            counts[0].abs_diff(counts[1]) <= 1,
            "quantiles split evenly: {counts:?}"
        );
    }

    #[test]
    fn graduated_without_numbers_says_why() {
        let raw = [p(r#"{"name":"a"}"#), p(r#"{"pop":5}"#)];
        let props: Vec<Option<&str>> = raw.iter().map(|o| o.as_deref()).collect();
        let r = classify(
            &Classification::Graduated {
                field: "pop".into(),
                classes: 5,
                method: Method::EqualInterval,
            },
            &props,
            (0, 0, 0),
        );
        assert!(r.note.is_some_and(|n| n.contains("at least two")));
        assert!(r.colors.iter().all(|c| *c == NO_VALUE));
    }

    #[test]
    fn stored_form_round_trips_and_junk_is_refused() {
        let c = Classification::Graduated {
            field: "height".into(),
            classes: 5,
            method: Method::Quantile,
        };
        assert_eq!(Classification::from_json(&c.to_json()), Ok(Some(c)));
        assert_eq!(Classification::from_json(""), Ok(None));
        assert!(Classification::from_json(
            "{\"mode\":\"graduated\",\"field\":\"x\",\"classes\":40,\"method\":\"quantile\"}"
        )
        .is_err());
        assert!(Classification::from_json("{\"mode\":\"categorized\",\"field\":\" \"}").is_err());
        assert!(Classification::from_json("nonsense").is_err());
    }

    #[test]
    fn tool_arguments_parse_or_say_what_is_wrong() {
        assert_eq!(from_args(None, None, None, None), Ok(None));
        assert_eq!(from_args(Some("single"), None, None, None), Ok(Some(None)));
        assert!(
            from_args(None, Some("x"), None, None).is_err(),
            "field without mode"
        );
        assert!(
            from_args(Some("categorized"), None, None, None).is_err(),
            "no field"
        );
        assert_eq!(
            from_args(Some("graduated"), Some("pop"), Some(4), Some("quantile")),
            Ok(Some(Some(Classification::Graduated {
                field: "pop".into(),
                classes: 4,
                method: Method::Quantile
            })))
        );
        assert!(from_args(Some("graduated"), Some("pop"), Some(40), None).is_err());
        assert!(from_args(Some("graduated"), Some("pop"), None, Some("jenks")).is_err());
        assert!(from_args(Some("heatmap"), Some("pop"), None, None).is_err());
    }

    #[test]
    fn keys_and_display() {
        let raw = [p(r#"{"a":1,"b":"x"}"#), p(r#"{"a":2.5}"#), None];
        let keys = attribute_keys(raw.iter().map(|o| o.as_deref()));
        assert_eq!(keys, [("a".to_string(), 2), ("b".to_string(), 1)]);
        assert_eq!(attr_display(&serde_json::json!(3.0)), "3");
        assert_eq!(attr_display(&serde_json::json!(2.5)), "2.5");
        assert_eq!(attr_number(&serde_json::json!(" 12 ")), Some(12.0));
        assert_eq!(attr_number(&serde_json::json!("x")), None);
    }

    #[test]
    fn features_can_bring_their_own_colours() {
        let c = Classification::Own {
            field: "minutes".to_string(),
            color: "color".to_string(),
        };
        assert_eq!(Classification::from_json(&c.to_json()), Ok(Some(c.clone())));
        let props = [
            Some(r##"{"minutes":20,"color":"#0000ff"}"##),
            Some(r##"{"minutes":20,"color":"#0000ff"}"##),
            Some(r##"{"minutes":5,"color":"#00ff00"}"##),
            Some(r##"{"color":"#ff0000"}"##),
            None,
        ];
        let r = classify(&c, &props, (1, 2, 3));
        assert_eq!(r.colors[1], (0, 0, 255));
        assert_eq!(r.colors[3], (255, 0, 0), "coloured without a label");
        assert_eq!(r.colors[4], NO_VALUE);
        let legend: Vec<(&str, usize)> = r
            .legend
            .iter()
            .map(|e| (e.label.as_str(), e.count))
            .collect();
        assert_eq!(legend, [("5", 1), ("20", 2)]);
    }
}
