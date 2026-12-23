# GISCraft - Tiered Execution Plan

**Refreshed:** 2026-11-14 (Claude Fable 5.2), replacing the 2026-11-11 version whose Tier 1-3 boxes
were ticked for things the code does not do. Rule for this file: a box is ticked only when the code
does it today and a test or gate proves it. Open work lives in `docs/gaps.md` and `docs/TODO.md`.
**Checked:** 2026-12-04 (Claude Opus 5.5) against the code; boxes below ticked only where code and a test or gate prove it.
**Parent Standard:** [`RUST_ARTCRAFT_STANDARD.md`](../../mcp-central-docs/standards/RUST_ARTCRAFT_STANDARD.md)
**Menu Bar Standard:** [`CRAFT_MENU_BAR_STANDARD.md`](../../mcp-central-docs/standards/rust-artcraft/CRAFT_MENU_BAR_STANDARD.md)
**Assessment behind this plan:** [`assessment-2026-11-12-fable.md`](assessment-2026-11-12-fable.md)

## State on 2026-11-14
- Rust sources are unchanged since 2026-11-08 (release 0.2.1). Everything since is docs and build
  scaffold: `scripts/release.ps1`, `installer/craft-installer.nsi`, `mcpb/manifest.json`, `start.ps1`.
- The new release scaffold has not cut a release yet. 0.2.1 on GitHub is still a zip.

## Tier 0 - Truth and hygiene (done 2026-11-14)
- [x] `docs/PRD.md`: sections 1 and 2 now separate "works today" from goals.
- [x] `geocode.search` with `live=false` answers from the offline city table and returns an
      `offline` error for anything else. `demo_search` is gone; travelcraft `travel_geocode` uses
      the same `offline_search`.
- [x] App help text no longer claims an "Offline Vienna Index".
- [x] Dirty files committed, README is LF.
- [x] Old assessments moved to `docs/archive/`; docs index points at this plan.
- [ ] Still to fold: `PLAN-power-gis.md` and `TODO.md` overlap with `gaps.md`.
## Tier 1 - Core engine (`giscraft-core`, `giscraft-store`)
- [x] `Command::dispatch` bus; store-backed ops return a typed error in the stateless core.
- [x] Points, lines, polygons; WKT and GeoJSON parse; ear-clip triangulation.
- [x] Web Mercator projection for display, shared by app, headless preview and web.
- [x] Deny lints: unwrap, expect, panic, todo, unimplemented. Typed `GisError` everywhere.
- [x] Fenced Overpass builder with retries; Photon geocoding; offline city table (15 cities).
- [x] Processing: buffer (points), grid, nearest hub, geodesic shapes, doppler.locate MVP.
- [x] `#![forbid(unsafe_code)]` in every crate (2026-12-04; there was no unsafe code).
- [x] Spatial index (R-tree, rstar): canvas draws and picks what is in view; nearest join on a unit-sphere tree (2026-12-05).
- [x] Layer reprojection (CRS to CRS) with proj4rs: import in any EPSG, export in another, `crs.transform` (2026-12-05).
- [x] GPX, KML, GeoPackage (`.gpkg` read/write), Excel (`.xlsx`), EXIF GPS photo import (`photos.import`), and offline MBTiles tile source (`mbtiles.add`, `mbtiles://`) (2026-12-05..2026-12-23).
- [x] Clip, dissolve, buffer for lines and polygons (geo 0.34; 2026-12-05).
- [x] OSM PBF bulk loader for offline country extracts (osmpbf; 2026-12-05) including multipolygon/boundary relation ring assembly (2026-12-23).

## Tier 2 - Headless driver (`giscraft-mcp`)
- [x] One binary: CLI subcommands with `--json`, and `mcp` for the stdio server (18 tools).
      There is no `giscraft-cli` binary and no FastMCP; the stdio loop is hand-rolled.
- [x] `--db` persistence; `--connect PORT` forwards to the live app.
- [x] Errors set `isError`; CLI exits 1 on error; import returns a summary.
- [x] GeoJSON and CSV import, GeoJSON export.
- [x] `export.png` / `export-png`: real PNG through the shared `giscraft_core::render` (2026-12-03); the app's File > Export > Map as PNG uses the same renderer (2026-12-04).
- [x] `places.categories`, `places.find`, `layer.visible`, `setup.show/check/set` with CLI twins (2026-12-03; 28 tools).
- [x] Print layout with legend, scale bar, north arrow, title (`giscraft_core::layout::compose`, `export.png` `layout`/`title`, CLI `--layout`/`--title`, and GUI `File > Export > Map as PNG`; 2026-12-15).
- [x] GPX 1.1 export (`giscraft_core::formats::export_gpx`, `export.gpx`, CLI `export-gpx`, GUI `File/Vector > Export Layer as GPX...`) plus GUI menu pickers for EXIF photos (`Layer > Import Geotagged Photos (EXIF)...`) and offline MBTiles (`Raster > Add Offline MBTiles...`) (2026-12-15).
- [ ] MCP twins for every processing dialog; xtask parity already guards the list.
- [x] `--version` / `-V` flag on `giscraft-mcp` binary (2026-12-15).

## Tier 3 - Desktop app (`giscraft`)
- [x] egui canvas: pan, wheel/Ctrl+wheel/pinch map zoom, tile underlay, scale bar, north arrow.
- [x] Layer dock with visibility and color; identify on hover and click; Go to place (Ctrl+G).
- [x] File pickers for import/export; processing toolbox dock; 7-locale menu strings.
- [x] Async tile worker (the frame uploads decoded textures; fetch runs off the UI thread).
- [x] Attribute table dock (F6) (name, kind, coordinates; row click highlights the feature).
- [x] Symbology: point size, line width, opacity per layer, in canvas, PNG export and web preview, with MCP/CLI `layer.style` (2026-12-04).
- [x] Categorized and graduated symbology (2026-12-04), on top of kept feature attributes (GeoJSON properties, CSV columns, OSM tags).
- [x] Undo/redo for layer edits: show/hide, color, style, remove, added layers (2026-12-04, unit tests plus an app-level flow test). Feature-level edits do not exist yet, so there is nothing to undo there.
- [x] Project files instead of one implicit DB: File > New, Open, Open Recent, Save As; every operation uses the open project (2026-12-04, tests for the recent list and the project-file check).
- [x] Drag and drop files: GeoJSON, CSV, GPX, KML, `.osm.pbf`, `.mbtiles`, geotagged `.jpg`/`.jpeg`, and `.db` projects (2026-12-04; extended 2026-12-15).
- [x] Errors surfaced as toasts, not only the log panel (2026-12-04).
- [x] Split `main.rs` (4,371 lines by then) into modules; about 1,400 lines left (2026-12-04).

## Tier 4 - Craft menu bar, help suite, look, packaging (2-3 days)
- [x] Bookend menus: File, Edit, View, then GIS domain menus (Layer, Vector, Raster, Processing,
      Web), then Window, Help (2026-12-04, kittest checks the order). README no longer says "1:1 QGIS clone".
- [x] Help suite: Command Palette (Ctrl+K), Keyboard Shortcuts (F1), Project Files and Docs,
      Licenses and Notices, About (landed before 2026-12-03; found unticked).
- [x] `switch_on_hover`, Preferences (Ctrl+,), Open Recent (2026-12-04; kittest checks the hover switch).
- [x] Light theme with high contrast and Ctrl+wheel UI zoom outside the canvas (craft-biz skins incl. Daylight Studio, 2026-12-02).
- [x] CJK coverage and a tofu guard test (2026-12-04): system Japanese, Chinese and Korean faces at the end of the craft-biz font chain (not bundled: about 45 MB of fonts); the test checks every translated string in all 7 locales, enforced where the faces exist (Windows always).
- [x] `egui_kittest` snapshot tests: menu bar, map canvas, Clip dialog (wgpu; skipped without an adapter; 2026-12-05).
- [x] First release cut through `scripts/release.ps1`: plain exes, launcher zip as an extra only,
      NSIS installer, mcpb. Scaffold exists since 2026-11-12. Dry run proven 2026-12-04 (preflight, release
      build, smoke of app, CLI and MCP initialize, giscraft.exe, giscraft-mcp.exe, setup.exe, portable zip
      as an extra, mcpb, SHA256SUMS). Published as v0.3.0 on 2026-12-04 via `release.ps1 -Publish`.

## Tier 5 - Lens (shared engine, decided 2026-11-14)
The lens engine is a shared crate set in its own repo (working name `lenscraft`), used by travelcraft
(owner of the SightLens tab and journal), by giscraft (venue lookup, bearing lens) and by a small
server for phone and GPD. Today's travelcraft SightLens matches a typed hint against a hardcoded
catalog and never opens the photo; it gets replaced, not extended.

| Step | Work | Days |
|---|---|---|
| L1 | DONE 2026-11-14: `D:\Dev\repos\lenscraft` (`lenscraft-core` + `lenscraft-mcp`), photo in, ranked candidates with evidence out, verdict + basis, 27 tests, live-tested | 1 |
| L2 | DONE 2026-11-22: label-first mode, Overpass venue narrowing, Wikidata/Wikipedia grounding, 30s/3m/10m analysis with sourced fact verification | 1 |
| L3 | DONE 2026-11-22: sentence-streamed TTS via `speech-mcp` (`:10909`) | 0.5-1 |
| L4 | DONE 2026-11-22: `lens-server` (port `11265`) + mobile web UI + `scripts/tailscale-serve.ps1` | 1 |
| L5 | DONE 2026-11-22: push-to-talk STT (`speech-mcp`), grounded follow-up Q&A (`qa.rs`), web UI barge-in | 1 |
| L6 | PARTIAL 2026-11-22: `travelcraft-core/src/lens.rs` updated for L2 grounding/explain + L5 Q&A; egui tab UI polish open | 0.5 |
| L7 | DONE 2026-11-22: `giscraft-core/src/bearing_lens.rs` position + heading ray-cast against OSM building footprints | 1 |
| L8 | DONE 2026-11-22: `lenscraft-core/src/collection.rs` Wikidata SPARQL pack builder (KHM `Q95569` default) + 24-dim spatial color signature matcher | 2 |

Lens is usable in a museum after L4 (about 4 days). L5 to L8 raise quality.

L1 findings that shape L2 to L8 (live, gemma4:12b): about 3 s per photo warm; recognition alone
gave a confidently wrong title about one run in five, so `identified` needs text in the photo
that names the title, and L2 grounding (Wikidata) is the next lever. Text-dense photos make the
model loop; capped and retried once. Ollama reports `audio` capability for gemma4:12b and e4b,
so speech in (L5) may not need a separate STT engine: test before choosing speech-mcp or speechcraft.

## Order
State on 2026-12-05: Tier 0 to 4 done, including the Tier 1 leftovers (R-tree, reprojection, GPX/KML,
clip/dissolve/buffer, OSM PBF loader) and kittest image snapshots. Released as v0.4.0 (2026-12-05).

State on 2026-12-04 (same night, later): Tier 0 to 3 done. Tier 4 open item: kittest image snapshots (v0.3.0 published). Tier 1 leftovers: R-tree, reprojection, GPX/KML,
clip/dissolve, OSM PBF loader.

Original order (2026-11-14):
1. Tier 0 (0.5 day).
2. Lens L1 to L4 (4 days), in parallel with nothing else in giscraft sources.
3. Tier 4 (2-3 days), starting with the `main.rs` split.
4. Tier 3 QoL still open: error toasts, undo, drag-and-drop, recent projects.
   Async tiles and the F6 attribute table landed 2026-11-17.
5. Tier 2 PNG export, Tier 1 GPX.
6. Lens L5 to L8.
## Directions and position (started 2026-12-05)
- [x] Offline walking routes on an .osm.pbf extract (fast_paths, area around the trip, cached graph): `route.walk`, Ctrl+D.
- [x] Device position on Windows (location service: GPS, Wi-Fi, cell or IP): `position.get`, Ctrl+L, blue dot with accuracy.
- [ ] iPhone: CoreLocation fix (objc2-core-location) in the iOS shell; ship a prepared city graph instead of preparing on the phone.
- [x] Bike and car profiles from the same extract (one-way streets, speeds per road type): `route.plan`, Directions dialog (2026-12-06).
- [x] Tokyo transit, first step: Toei GTFS (public) with RAPTOR (vulture), walking access and transfers, `route.transit`, Train / bus in Directions (2026-12-07).
- [x] Transit walks along streets (walking graph) and several GTFS feeds at once, Toei train + Toei bus (2026-12-13, 0.5.1).
- [ ] Tokyo Metro (ODPT developer key needed) and several feeds at once; JR is not open data.
- [x] Walking legs of transit trips on streets (the foot graph) instead of straight lines (2026-12-13, 0.5.1).
- [x] Follow-me mode: position every 10 s, map follows, distance and time left, off route, arrived (Ctrl+Shift+L; 2026-12-06).
