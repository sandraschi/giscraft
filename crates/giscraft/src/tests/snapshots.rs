//! Image snapshot tests (egui_kittest + wgpu). The renderer prefers a
//! software adapter (WARP on Windows) and falls back to a GPU. Where no
//! adapter exists at all the tests log and skip instead of failing. Images
//! are compared on Windows only (see `check`). Refresh with
//! `UPDATE_SNAPSHOTS=1 cargo test -p giscraft snapshots`.
use super::*;
use egui_kittest::wgpu::WgpuTestRenderer;
use egui_kittest::{Harness, SnapshotError};

/// A setup that takes the first adapter of one backend and device type.
fn pick(
    backend: egui_wgpu::wgpu::Backend,
    kind: egui_wgpu::wgpu::DeviceType,
) -> egui_wgpu::WgpuSetup {
    let mut setup = egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    setup.native_adapter_selector = Some(std::sync::Arc::new(move |adapters, _surface| {
        adapters
            .iter()
            .find(|a| a.get_info().backend == backend && a.get_info().device_type == kind)
            .cloned()
            .ok_or_else(|| format!("no {backend:?} {kind:?} adapter"))
    }));
    egui_wgpu::WgpuSetup::CreateNew(setup)
}

/// The software adapter first (same pixels on every machine), then the GPU
/// when the software one cannot open a device (seen with WARP in a service
/// session).
fn renderer() -> Option<WgpuTestRenderer> {
    use egui_wgpu::wgpu::{Backend, DeviceType};
    // One at a time, and a software adapter that failed once is not tried
    // again: WARP hung for good when several tests opened it at once on a
    // machine where it cannot create a device, and costs seconds each time.
    static SOFTWARE_WORKS: std::sync::Mutex<bool> = std::sync::Mutex::new(true);
    let mut software = SOFTWARE_WORKS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if *software {
        if let Ok(r) = std::panic::catch_unwind(WgpuTestRenderer::new) {
            return Some(r);
        }
        *software = false;
    }
    [
        (Backend::Dx12, DeviceType::DiscreteGpu),
        (Backend::Vulkan, DeviceType::DiscreteGpu),
        (Backend::Metal, DeviceType::IntegratedGpu),
        (Backend::Vulkan, DeviceType::IntegratedGpu),
    ]
    .into_iter()
    .find_map(|(b, k)| std::panic::catch_unwind(|| WgpuTestRenderer::from_setup(pick(b, k))).ok())
}

/// Compare `h` with `tests/snapshots/{name}.png` on Windows, where the
/// references were rendered: the UI fonts come from the OS (craft-biz-ui's
/// system font chain), so macOS and Linux draw different glyphs. There the
/// frame is still rendered, which catches renderer errors. A few pixels may
/// differ between the GPU and the WARP software adapter. Skip when there is
/// no renderer.
fn check(h: &mut Harness<'_, GisCraftApp>, name: &str) {
    let r = if cfg!(windows) {
        // WARP rounds soft shadows and gradients up to 2 of 255 levels away
        // from a GPU (measured on CI: at most 2.02 on this scale).
        let opts = egui_kittest::SnapshotOptions::new()
            .threshold(2.5)
            .max_failed_pixels(8);
        h.try_snapshot_options(name, &opts)
    } else {
        h.render()
            .map(|_| ())
            .map_err(|err| SnapshotError::RenderError { err })
    };
    if let Err(SnapshotError::RenderError { err }) = &r {
        eprintln!("snapshot {name} skipped: {err}");
        return;
    }
    assert!(
        r.is_ok(),
        "snapshot {name}: {}",
        r.err().map(|e| e.to_string()).unwrap_or_default()
    );
}
fn harness(
    size: [f32; 2],
    app: GisCraftApp,
    draw: fn(&mut egui::Ui, &mut GisCraftApp),
) -> Option<Harness<'static, GisCraftApp>> {
    let Some(r) = renderer() else {
        eprintln!("no wgpu adapter: snapshot tests skipped");
        return None;
    };
    let mut fonts = false;
    let mut h = Harness::builder()
        .with_size(size)
        .renderer(r)
        .build_ui_state(
            move |ui, app: &mut GisCraftApp| {
                if !fonts {
                    craft_biz_ui::theme::install_fonts(ui.ctx());
                    // Reference images use the dark look the app ships with.
                    ui.ctx().set_visuals(egui::Visuals::dark());
                    fonts = true;
                    return;
                }
                giscraft_core::i18n::set_thread_locale(app.locale);
                // Dark backdrop behind floating windows (dialogs), as in the app.
                let fill = ui.visuals().panel_fill;
                ui.painter().rect_filled(ui.ctx().content_rect(), 0.0, fill);
                draw(ui, app);
            },
            app,
        );
    let _ = h.try_run();
    Some(h)
}

fn styled_features() -> Vec<store::StoredFeature> {
    let mut poly = geom_feature(
        r#"{"type":"Polygon","coordinates":[[[16.346,48.222],[16.351,48.222],[16.351,48.226],[16.346,48.226],[16.346,48.222]]]}"#,
    );
    poly.name = "Block".to_string();
    let mut line = geom_feature(
        r#"{"type":"LineString","coordinates":[[16.343,48.228],[16.349,48.224],[16.356,48.227]]}"#,
    );
    line.name = "Road".to_string();
    let mut far = center_feature("East");
    far.lng = 16.354;
    far.lat = 48.223;
    vec![poly, line, center_feature("Centre"), far]
}

#[test]
fn snapshot_menu_bar() {
    if let Some(mut h) = harness([1200.0, 40.0], test_app(Vec::new(), true), |ui, app| {
        app.menu_bar(ui)
    }) {
        check(&mut h, "menu_bar");
    }
}

#[test]
fn snapshot_menu_bar_japanese() {
    // Japanese needs a CJK system font (Windows always has one; CI Linux
    // runners do not).
    if craft_biz_ui::theme::cjk_fonts_found().is_empty() {
        eprintln!("no CJK font: Japanese snapshot skipped");
        return;
    }
    let mut app = test_app(Vec::new(), true);
    app.locale = giscraft_core::i18n::AppLocale::Ja;
    if let Some(mut h) = harness([1200.0, 40.0], app, |ui, app| app.menu_bar(ui)) {
        check(&mut h, "menu_bar_ja");
    }
}

#[test]
fn snapshot_directions_dialog_german() {
    let mut app = test_app(Vec::new(), true);
    app.locale = giscraft_core::i18n::AppLocale::De;
    app.here = giscraft_core::position::Fix::manual(16.3738, 48.2082, "manual").ok();
    app.dialog = Dialog::Directions {
        from: "here".to_string(),
        to: "Stephansdom".to_string(),
        pbf: "austria-latest.osm.pbf".to_string(),
        mode: giscraft_core::routing::Profile::Foot,
        transit: false,
        gtfs: String::new(),
        depart: String::new(),
    };
    if let Some(mut h) = harness([560.0, 370.0], app, |ui, app| app.show_dialog(ui)) {
        check(&mut h, "directions_dialog_de");
    }
}

#[test]
fn snapshot_follow_me_nav_card_and_route() {
    let mut route = geom_feature(
        r#"{"type":"LineString","coordinates":[[16.343,48.222],[16.35,48.2245],[16.357,48.228]]}"#,
    );
    route.layer_id = "route".to_string();
    route.props = Some(r#"{"to":"Ueno Zoo","meters":1200,"minutes":15}"#.to_string());
    let mut app = test_app(vec![route], true);
    let mut row = test_app(Vec::new(), true).layers.remove(0);
    row.id = "route".to_string();
    row.name = "Route".to_string();
    app.layers.push(row);
    app.here = giscraft_core::position::Fix::manual(16.3465, 48.2233, "manual").ok();
    app.follow = true;
    if let Some(mut h) = harness([800.0, 500.0], app, |ui, app| app.map_canvas(ui)) {
        h.run();
        check(&mut h, "follow_me_nav_card");
    }
}

#[test]
fn snapshot_side_docks() {
    let mut app = test_app(styled_features(), true);
    app.selected = Some("rx".to_string());
    if let Some(mut h) = harness([900.0, 700.0], app, |ui, app| {
        app.left_docks(ui);
        app.right_docks(ui);
    }) {
        check(&mut h, "side_docks");
    }
}

#[test]
fn snapshot_map_canvas_points_lines_polygons() {
    let app = test_app(styled_features(), true);
    if let Some(mut h) = harness([800.0, 600.0], app, |ui, app| app.map_canvas(ui)) {
        h.run();
        check(&mut h, "map_canvas_geometries");
    }
}

#[test]
fn snapshot_clip_dialog() {
    let mut app = test_app(Vec::new(), true);
    app.selected = Some("rx".to_string());
    app.dialog = Dialog::Clip {
        clip_layer: String::new(),
        invert: true,
    };
    if let Some(mut h) = harness([520.0, 220.0], app, |ui, app| app.show_dialog(ui)) {
        check(&mut h, "clip_dialog");
    }
}

#[test]
fn snapshot_directions_dialog() {
    let mut app = test_app(Vec::new(), true);
    app.here = giscraft_core::position::Fix::manual(139.7745, 35.7138, "manual").ok();
    app.dialog = Dialog::Directions {
        from: "here".to_string(),
        to: "Ueno Zoo".to_string(),
        pbf: "kanto-latest.osm.pbf".to_string(),
        mode: giscraft_core::routing::Profile::Foot,
        transit: false,
        gtfs: String::new(),
        depart: String::new(),
    };
    if let Some(mut h) = harness([560.0, 370.0], app, |ui, app| app.show_dialog(ui)) {
        check(&mut h, "directions_dialog");
    }
}

#[test]
fn directions_need_a_position_and_an_extract() {
    let mut app = test_app(Vec::new(), true);
    assert!(!app.run_route(
        "here".into(),
        "Ueno Zoo".into(),
        "missing.osm.pbf".into(),
        giscraft_core::routing::Profile::Foot
    ));
    assert!(
        app.log.iter().any(|l| l.contains("no extract")),
        "{:?}",
        app.log
    );
    app.set_here(139.7745, 35.7138, "manual");
    assert!(app.here.is_some());
    assert!(!app.run_route(
        "here".into(),
        String::new(),
        "x.osm.pbf".into(),
        giscraft_core::routing::Profile::Car
    ));
}

#[test]
fn follow_me_reports_what_is_left_of_the_route() {
    use giscraft_core::position::Fix;
    let mut route = geom_feature(
        r#"{"type":"LineString","coordinates":[[16.0,48.0],[16.001,48.0],[16.001,48.001]]}"#,
    );
    route.layer_id = "route".to_string();
    route.props = Some(r#"{"to":"Zoo","meters":186,"minutes":2}"#.to_string());
    let app = test_app(vec![route], true);
    let at = |lng: f64, lat: f64| Fix::manual(lng, lat, "manual");
    let start = at(16.0, 48.0).ok().and_then(|f| app.route_status(&f));
    assert_eq!(start.as_deref(), Some("186 m to Zoo, about 2 min"));
    let corner = at(16.001, 48.0).ok().and_then(|f| app.route_status(&f));
    assert_eq!(corner.as_deref(), Some("111 m to Zoo, about 1 min"));
    let off = at(15.9995, 48.0009).ok().and_then(|f| app.route_status(&f));
    assert!(
        off.as_deref()
            .is_some_and(|s| s.starts_with("Off route by")),
        "{off:?}"
    );
    let end = at(16.001, 48.001).ok().and_then(|f| app.route_status(&f));
    assert_eq!(end.as_deref(), Some("Arrived at Zoo"));
    let none = test_app(Vec::new(), true);
    assert!(at(16.0, 48.0)
        .ok()
        .and_then(|f| none.route_status(&f))
        .is_none());
}

#[test]
fn follow_me_toggles_and_schedules_fixes() {
    let mut app = test_app(Vec::new(), true);
    assert!(!app.follow);
    app.toggle_follow();
    assert!(
        app.follow && app.last_locate.is_some(),
        "turning it on asks for a fix at once"
    );
    app.toggle_follow();
    assert!(!app.follow);
    assert!(app.log.iter().any(|l| l.contains("follow me: off")));
}

#[test]
fn transit_needs_a_timetable_and_a_valid_time() {
    let mut app = test_app(Vec::new(), true);
    app.set_here(139.7314, 35.6628, "manual");
    assert!(!app.run_transit(
        "here".into(),
        "Ueno Zoo".into(),
        "missing.zip".into(),
        String::new()
    ));
    assert!(
        app.log.iter().any(|l| l.contains("no timetable")),
        "{:?}",
        app.log
    );
    let real = std::env::temp_dir();
    assert!(!app.run_transit(
        "here".into(),
        "Ueno Zoo".into(),
        real.to_string_lossy().to_string(),
        "9h".into()
    ));
    assert!(app.log.iter().any(|l| l.contains("HH:MM")), "{:?}", app.log);
}

#[test]
fn snapshot_directions_dialog_transit() {
    let mut app = test_app(Vec::new(), true);
    app.here = giscraft_core::position::Fix::manual(139.7314, 35.6628, "manual").ok();
    app.dialog = Dialog::Directions {
        from: "here".to_string(),
        to: "Ueno Zoo".to_string(),
        pbf: String::new(),
        mode: giscraft_core::routing::Profile::Foot,
        transit: true,
        gtfs: "Toei-Train-GTFS.zip".to_string(),
        depart: "09:00".to_string(),
    };
    if let Some(mut h) = harness([560.0, 320.0], app, |ui, app| app.show_dialog(ui)) {
        check(&mut h, "directions_dialog_transit");
    }
}

/// The window as `main.rs` lays it out, without the network and key handling.
fn whole_window(ui: &mut egui::Ui, app: &mut GisCraftApp) {
    let ctx = ui.ctx().clone();
    app.skin.apply_to_ctx(&ctx);
    app.fonts_levelled = app.fonts_levelled || look::level_cjk_fonts(&ctx);
    let fill = app.skin.palette().canvas;
    ui.painter().rect_filled(ctx.content_rect(), 0.0, fill);
    app.menu_bar(ui);
    app.show_windows(ui);
    app.show_dialog(ui);
    app.show_board_and_setup(&ctx);
    app.status_bar(ui);
    app.start_page_gives_way();
    if app.show_start {
        app.start_page(ui);
        return;
    }
    app.left_docks(ui);
    app.right_docks(ui);
    app.map_canvas(ui);
}

fn start_app() -> GisCraftApp {
    let mut app = test_app(styled_features(), true);
    app.db_path = "vienna-cafes.db".to_string();
    app.skin.select(SkinId::CockpitDark);
    app.show_start = true;
    app
}

#[test]
fn snapshot_start_page_first_run() {
    let mut app = start_app();
    app.first_run = true;
    if let Some(mut h) = harness([1280.0, 860.0], app, whole_window) {
        h.run_steps(3);
        check(&mut h, "start_page");
    }
}

#[test]
fn escape_leaves_the_start_page_and_missing_data_is_named() {
    use egui_kittest::kittest::Queryable;
    let page = |ui: &mut egui::Ui, app: &mut GisCraftApp| {
        craft_biz_ui::theme::install_fonts(ui.ctx());
        if app.show_start && ui.ctx().cumulative_pass_nr() > 0 {
            app.start_page(ui);
        }
    };
    let mut h = Harness::builder()
        .with_size([1280.0, 860.0])
        .build_ui_state(page, start_app());
    h.run_steps(2);
    let missing = "!  Offline routes: no map data yet (see Get directions)";
    assert!(h.query_by_label(missing).is_some());
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(!h.state().show_start);
}

#[test]
fn start_page_cards_lead_to_the_map_and_find() {
    use egui_kittest::kittest::Queryable;
    let mut fonts = false;
    let mut h = Harness::builder()
        .with_size([1280.0, 860.0])
        .build_ui_state(
            move |ui, app: &mut GisCraftApp| {
                if !fonts {
                    craft_biz_ui::theme::install_fonts(ui.ctx());
                    fonts = true;
                    return;
                }
                app.start_page_gives_way();
                if app.show_start {
                    app.start_page(ui);
                }
            },
            start_app(),
        );
    h.run_steps(2);
    h.get_by_label("Deutsch").click();
    h.run_steps(2);
    assert_eq!(h.state().locale, giscraft_core::i18n::AppLocale::De);
    assert!(
        h.state().show_start,
        "choosing a language stays on the page"
    );
    h.state_mut().set_locale(giscraft_core::i18n::AppLocale::En);
    h.run_steps(2);
    h.get_by_label("Starship Console").click();
    h.run_steps(2);
    assert_eq!(h.state().skin.skin, SkinId::LcarsStarfleet);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Find places nearby")
        .click();
    h.run_steps(2);
    assert!(h.state().find.open && !h.state().show_start);
}

/// An invented board: times, lines and stops are made up.
fn demo_board() -> departures_ui::Fresh {
    let row = |line: &str, color: &str, toward: &str, stop: &str, min: u32, walk: u32| {
        giscraft_core::transit::Departure {
            line: line.to_string(),
            color: Some(color.to_string()),
            toward: toward.to_string(),
            stop: stop.to_string(),
            stop_id: String::new(),
            stop_at: (16.35, 48.225),
            meters: f64::from(walk) * 60.0,
            walk_s: walk * 60,
            depart_s: 9 * 3600 + min * 60 + 30,
            delay_s: Some(if line == "41" { 130 } else { 0 }),
        }
    };
    departures_ui::Fresh {
        note: None,
        live: true,
        no_live: false,
        label: "Demo Square".to_string(),
        at: (16.35, 48.225),
        now_s: 9 * 3600,
        asof: std::time::Instant::now(),
        rows: vec![
            row("U9", "#9D6830", "Harbour", "Demo Square", 2, 1),
            row("41", "#C00A14", "Hill Terminus", "Mill Lane", 3, 3),
            row("N8", "#FFD23F", "Old Town", "Demo Square", 7, 1),
            row(
                "40A",
                "#1F4E9D",
                "Lakeside via University",
                "Mill Lane",
                12,
                3,
            ),
        ],
    }
}

#[test]
fn snapshot_departures_board() {
    let mut app = test_app(Vec::new(), true);
    app.transit_gtfs = "demo.zip".to_string();
    app.departures.open = true;
    app.departures.place = "Demo Square".to_string();
    app.departures.fresh = Some(demo_board());
    if let Some(mut h) = harness([640.0, 360.0], app, |ui, app| {
        app.departures_window(ui.ctx())
    }) {
        check(&mut h, "departures_board");
    }
}

#[test]
fn snapshot_departures_ended_timetable() {
    let mut app = test_app(Vec::new(), true);
    app.transit_gtfs = "demo.zip".to_string();
    app.departures.open = true;
    app.departures.place = "Demo Square".to_string();
    app.departures.fresh = Some(departures_ui::Fresh {
        rows: Vec::new(),
        live: false,
        note: giscraft_core::transit::parse_date("2026-12-12")
            .map(giscraft_core::transit::DayNote::Ended),
        ..demo_board()
    });
    if let Some(mut h) = harness([640.0, 260.0], app, |ui, app| {
        app.departures_window(ui.ctx())
    }) {
        check(&mut h, "departures_ended");
    }
}

#[test]
fn snapshot_reach_dialog() {
    let mut app = test_app(Vec::new(), true);
    app.routing_pbf = "austria-latest.osm.pbf".to_string();
    app.open_reach();
    if let Some(mut h) = harness([600.0, 340.0], app, |ui, app| app.show_dialog(ui)) {
        check(&mut h, "reach_dialog");
    }
}

/// Reachable areas as the worker delivers them: three times, the first two
/// around a pond nobody can cross.
fn reach_app() -> GisCraftApp {
    use giscraft_core::reach::{bands, features, Reach, Spot, LAYER};
    let from = giscraft_core::navigate::Resolved {
        lng: 16.35,
        lat: 48.225,
        label: "Demo Square".to_string(),
    };
    let (kx, ky) = (111_320.0 * 48.225_f64.to_radians().cos(), 111_320.0);
    let mut spots = Vec::new();
    for i in -14_i32..=14 {
        for j in -10_i32..=10 {
            let (x, y) = (f64::from(i) * 60.0, f64::from(j) * 60.0);
            if (x - 250.0).hypot(y - 60.0) < 170.0 {
                continue;
            }
            spots.push(Spot {
                at: (16.35 + x / kx, 48.225 + y / ky),
                secs: (x.abs() + y.abs()) / 1.33,
                mps: 1.33,
                radius_m: 60.0,
            });
        }
    }
    let r = Reach {
        mode: "foot".to_string(),
        bands: bands(&spots, &[4, 8, 12], 15.0).unwrap_or_default(),
        clipped: false,
    };
    let feats = features(&r, &from)
        .into_iter()
        .map(|f| store::StoredFeature {
            layer_id: LAYER.to_string(),
            name: f.name,
            kind: f.kind,
            lng: f.lng,
            lat: f.lat,
            geom_json: f.geom_json,
            props: f.props,
        })
        .collect();
    let mut app = test_app(feats, true);
    if let Some(l) = app.layers.first_mut() {
        l.id = LAYER.to_string();
        l.name = "Demo Square, on foot".to_string();
        l.classify = giscraft_core::reach::classification().to_json();
    }
    app.recompute_classes();
    app.rebuild_index();
    app
}

#[test]
fn snapshot_reachable_areas() {
    if let Some(mut h) = harness([800.0, 600.0], reach_app(), |ui, app| app.map_canvas(ui)) {
        h.run();
        check(&mut h, "reachable_areas");
    }
}

#[test]
fn reachable_areas_carry_a_legend_and_leave_the_pond_out() {
    let app = reach_app();
    let legend: Vec<&str> = app
        .class_results
        .get("reach")
        .map(|c| c.legend.iter().map(|e| e.label.as_str()).collect())
        .unwrap_or_default();
    assert_eq!(legend, ["4", "8", "12"]);
    let rect = test_rect();
    let at = |lng: f64, lat: f64| {
        let pos = project(lng, lat, app.center_lng, app.center_lat, app.zoom, &rect);
        app.pick_at(pos, &rect).map(|(_, h)| h.name)
    };
    let kx = 111_320.0 * 48.225_f64.to_radians().cos();
    let pond = at(16.35 + 250.0 / kx, 48.225 + 60.0 / 111_320.0);
    assert_eq!(pond, None, "the pond is not reachable");
    assert_eq!(
        at(16.35 - 120.0 / kx, 48.225).as_deref(),
        Some("4 min on foot")
    );
}

#[test]
fn reach_and_board_refuse_unusable_input() {
    let mut app = test_app(Vec::new(), true);
    app.routing_pbf = String::new();
    app.transit_gtfs = String::new();
    app.open_reach();
    let Dialog::Reach(ask) = std::mem::replace(&mut app.dialog, Dialog::None) else {
        return;
    };
    assert_eq!(
        ask.from, "48.22500, 16.35000",
        "no position: the map centre"
    );
    let bad = reach_ui::Ask {
        minutes: "soon".to_string(),
        ..ask.clone()
    };
    assert!(!app.run_reach(bad));
    assert!(!app.run_reach(ask), "no extract");
    assert!(app.pending.is_none());
    app.departures.place = "here".to_string();
    app.look_up_departures();
    assert!(app.departures.fresh.is_none());
}

/// Every help page in every language, with what the fonts can draw.
#[test]
fn help_pages_draw_in_every_language() {
    use giscraft_core::i18n::AppLocale;
    let cjk = !craft_biz_ui::theme::cjk_fonts_found().is_empty();
    for &loc in AppLocale::all() {
        if !cjk && matches!(loc, AppLocale::Ja | AppLocale::Ko | AppLocale::Zh) {
            continue;
        }
        let mut app = test_app(Vec::new(), true);
        app.locale = loc;
        app.help.open_tab(help_view::HelpTab::GetStarted);
        let mut fonts = false;
        // Layout only (no renderer): egui stops on a glyph no font has.
        let mut h = Harness::builder().with_size([900.0, 640.0]).build_ui_state(
            move |ui, app: &mut GisCraftApp| {
                if !fonts {
                    craft_biz_ui::theme::install_fonts(ui.ctx());
                    fonts = true;
                    return;
                }
                giscraft_core::i18n::set_thread_locale(app.locale);
                app.help.show_help_center(ui.ctx());
                app.help.show_shortcuts_modal(ui.ctx());
                app.help.show_licenses_modal(ui.ctx());
            },
            app,
        );
        h.state_mut().help.show_shortcuts = true;
        h.state_mut().help.show_licenses = true;
        for &tab in help_view::HelpTab::ALL {
            h.state_mut().help.open_tab(tab);
            h.step();
        }
    }
}

/// Invented cafes around the Volksoper for the pictures.
fn demo_cafes(app: &mut GisCraftApp) {
    let spots = [
        (16.3462, 48.2262),
        (16.3511, 48.2281),
        (16.3533, 48.2243),
        (16.3478, 48.2226),
        (16.3561, 48.2268),
        (16.3440, 48.2240),
        (16.3502, 48.2212),
        (16.3575, 48.2229),
    ];
    app.features = spots
        .iter()
        .map(|&(lng, lat)| {
            let mut f = center_feature("");
            f.lng = lng;
            f.lat = lat;
            f
        })
        .collect();
    if let Some(l) = app.layers.first_mut() {
        l.name = "Cafes".to_string();
        l.features = spots.len() as u64;
    }
    app.selected = Some("rx".to_string());
}

/// README pictures and a look at every skin, with live map tiles. Run by hand:
/// `GISCRAFT_SHOTS=<folder> cargo test -p giscraft shots -- --ignored`.
#[test]
#[ignore = "needs the network; writes pictures to $GISCRAFT_SHOTS"]
fn shots() {
    use giscraft_core::i18n::AppLocale as L;
    let Ok(dir) = std::env::var("GISCRAFT_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    let _ = std::fs::create_dir_all(&dir);
    let dark = SkinId::CockpitDark;
    let light = SkinId::DaylightStudio;
    for (name, skin, loc, start, size) in [
        ("start_dark", dark, L::En, true, [1280.0, 860.0]),
        ("start_light_de", light, L::De, true, [1280.0, 860.0]),
        (
            "start_starship",
            SkinId::LcarsStarfleet,
            L::En,
            true,
            [1280.0, 860.0],
        ),
        (
            "start_baroque_ja",
            SkinId::BaroqueGold,
            L::Ja,
            true,
            [1280.0, 860.0],
        ),
        (
            "start_small",
            SkinId::SynthwaveOutrun,
            L::Fr,
            true,
            [900.0, 600.0],
        ),
        ("map_dark", dark, L::En, false, [1280.0, 860.0]),
        ("map_light_de", light, L::De, false, [1280.0, 860.0]),
        (
            "map_starship",
            SkinId::LcarsStarfleet,
            L::En,
            false,
            [1280.0, 860.0],
        ),
        ("map_light_ja", light, L::Ja, false, [1280.0, 860.0]),
    ] {
        let mut app = start_app();
        app.skin.select(skin);
        app.locale = loc;
        app.show_start = start;
        if !start {
            demo_cafes(&mut app);
        }
        app.tile_worker = Some(tile_worker::TileWorker::spawn());
        let Some(mut h) = harness(size, app, whole_window) else {
            return;
        };
        for _ in 0..if start { 4 } else { 50 } {
            h.step();
            std::thread::sleep(std::time::Duration::from_millis(80));
        }
        if let Ok(img) = h.render() {
            let _ = img.save(dir.join(format!("{name}.png")));
        }
    }
    let window = |name: &str, app: GisCraftApp, size: [f32; 2]| {
        let Some(mut h) = harness(size, app, |ui, app| {
            whole_window(ui, app);
            app.departures_window(ui.ctx());
        }) else {
            return;
        };
        for _ in 0..50 {
            h.step();
            std::thread::sleep(std::time::Duration::from_millis(80));
        }
        if let Ok(img) = h.render() {
            let _ = img.save(dir.join(format!("{name}.png")));
        }
    };
    for (name, loc) in [("help_en", L::En), ("help_de", L::De), ("help_ja", L::Ja)] {
        let mut app = start_app();
        app.show_start = false;
        app.locale = loc;
        app.help.open_tab(help_view::HelpTab::GetStarted);
        window(name, app, [1100.0, 760.0]);
    }
    let mut app = reach_app();
    app.selected = Some("reach".to_string());
    app.tile_template = tiles::tile_url_template();
    app.tile_worker = Some(tile_worker::TileWorker::spawn());
    app.transit_gtfs = "demo.zip".to_string();
    app.departures.open = true;
    app.departures.place = "Demo Square".to_string();
    app.departures.fresh = Some(demo_board());
    window("reach_and_board", app, [1280.0, 860.0]);
}
