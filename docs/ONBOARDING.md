# Onboarding (first 10 minutes)

No accounts, no keys, no money. Everything the app touches is keyless
(Photon, Overpass, OSM tiles). The one optional install is QGIS itself,
for side-by-side comparison.

On first launch the start page (F2) offers a setup wizard (Start setup; later Help > First-run Setup): project file location, real checks of Photon, Overpass (with a mirror finder, since overpass-api.de is often unreachable) and the tile server, a home view for empty projects, and the skin. Answers go to `%LOCALAPPDATA%\giscraft\setup.json` (`GISCRAFT_HOME` overrides the folder). Skip shows it again next launch; Help > First-run Setup reopens it. Endpoint variables set at launch (`GISCRAFT_DB`, `GISCRAFT_OVERPASS_URL`, `GISCRAFT_PHOTON_URL`) always win over saved answers.

1. **Build & run** (see [INSTALL.md](../INSTALL.md)): `cargo run -p giscraft --`.
   The app creates its project in the app data folder (see [CONFIGURATION.md](CONFIGURATION.md)).
2. **Headless proof**: `cargo run -p giscraft -- --smoke` prints layers
   and writes a BMP map preview to temp. No window needed.
3. **First live map**: ingest Vienna pharmacies via CLI (`--live --ingest`),
   then Fit data (or F5) in the app. Tiles stream in progressively.
4. **(Optional) Install QGIS LTR** (`winget install -e --id OSGeo.QGIS_LTR`)
   to click-compare: same bbox, same layers via QuickOSM, screenshot both.
   Record mismatches in `plan/qgis/` (local-only) and `docs/ui-parity.md`.

Pitfalls: Overpass 502s mean "wait a minute" (public instance). A blank
canvas means the wrong DB file (check the status bar name). Zoom needs the
pointer over the canvas.
