//! Which log lines also become a toast. Every outcome goes through `push_log`
//! as text; failures share a small vocabulary ("... failed: ...", "could not",
//! "not opened"), so they are recognised here instead of at 40 call sites.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ToastKind {
    /// Red toast, stays 9 s.
    Error,
    /// Green toast: a project opened, an export written.
    Done,
    /// Log only (progress, routine results).
    None,
}

pub(crate) fn toast_kind(line: &str) -> ToastKind {
    let l = line.to_lowercase();
    const FAIL: [&str; 6] = [
        "failed",
        "could not",
        "not opened",
        "not found",
        "not saved",
        "no overpass server answered",
    ];
    if FAIL.iter().any(|p| l.contains(p)) {
        ToastKind::Error
    } else if l.starts_with("project: ") || l.starts_with("exported ") {
        ToastKind::Done
    } else {
        ToastKind::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failures_toast_red_milestones_green_progress_not_at_all() {
        for l in [
            "download failed: no Overpass server answered (x: status 502)",
            "could not open C:\\p.db: locked",
            "not opened: C:\\notes.db is a SQLite file but not a GISCraft project",
            "export failed: render: nothing visible",
            "recent list not saved: denied",
            "Go To Failed: offline",
        ] {
            assert_eq!(toast_kind(l), ToastKind::Error, "{l}");
        }
        assert_eq!(toast_kind("project: D:\\maps\\wien.db"), ToastKind::Done);
        assert_eq!(
            toast_kind("exported D:\\map.png (12 features, 9 tiles)"),
            ToastKind::Done
        );
        for l in [
            "downloading amenity=cafe ...",
            "refreshed",
            "removed cafes",
            "color cafes -> #ff0000",
        ] {
            assert_eq!(toast_kind(l), ToastKind::None, "{l}");
        }
    }
}
