# Storytold Beta Request - GISCraft

**Target:** https://getartcraft.com/beta (four fields: app name, email, repo, description)
**Checked:** 2026-12-26 against version 0.7.0. The earlier list of 2026-11-21 is kept at the end; where the two differ, the upper part is right.
**Limit of this check:** the rules in `AGENTS.md` are a copy of `standards/app-agents.md`. The other Storytold standards (`naming.md`, `accessibility.md`, `licences.md`) were judged from that copy and from the fleet's summaries.

---

## The request (ready to paste after 0.7.0 is published)

**App name:** GISCraft

**Email:** (Sandra fills this in)

**Repo:** https://github.com/sandraschi/giscraft

**Description:**

> GISCraft is a desktop map workbench for everyday questions, in pure Rust. Which pharmacies are near me, how far can I get in 20 minutes, which tram can I still catch? The answers appear on an OpenStreetMap map and stay as layers you can style, analyse and export. Routes on foot, by bike and by car work offline once you have downloaded the map data for your region, which the app offers with its size and source; trains and buses work from public timetables, with live delays in Vienna. It opens GeoJSON, CSV, Excel, GPX, KML, GeoPackage, geotagged photos and offline MBTiles maps. For creative work it saves the map as a picture with title, legend and scale bar, as a base for a book, a game, a poster or a travel story. No account and no API key. The window, the command line and the MCP server share one project and 51 commands; an assistant only gets the folders you name. Seven interface languages. Clean room, MIT OR Apache-2.0, 377 automated tests. Beta: used and tested on Windows; Linux and macOS packages are built automatically, but nobody has tried them by hand yet.

**Pitch in one line (Discord or a reviewer, not the form):** questions of daily life, routes that work without a network, and maps as material for creative work.

Do not write that no other Craft app covers maps: that was not checked.

## In place

- [x] `LICENSE-MIT`, `LICENSE-APACHE`, `NOTICE`, `ATTRIBUTION.md` with one row per asset, enforced by `cargo xtask assets`.
- [x] Licences of all dependencies: `cargo deny` runs in `cargo xtask ci`.
- [x] No `unwrap`, `expect`, `panic`, `todo` in the code (lints set to deny); no sibling path dependency.
- [x] One command bus behind app, command line, control port and MCP.
- [x] Agent folders (rule 18): `giscraft-mcp mcp` refuses to start without `--automation-read-root` and `--automation-write-root`, and refuses files outside them. Tests cover `..`, links, streams, drive-relative and network paths.
- [x] The credit "(c) OpenStreetMap contributors" is on the map, on every exported picture and on the previews.
- [x] Welcome screen: one line of identity, three cards, three readiness marks, shown at start until switched off.
- [x] An icon of our own, drawn by code (`crates/giscraft-core/examples/icon.rs`).
- [x] Product names of others removed from the app, manual, bundle and metadata (`docs/feature-names.md`).
- [x] CI on Windows, Linux and macOS; a release workflow that names packages the way the launcher expects.
- [x] Interface in seven languages through `craft-i18n`, with a test for missing rows.
- [x] Screenshots in a dark and a light skin (`docs/screenshots/`).

## Open before Submit

- [ ] Push, tag and publish 0.7.0 (Sandra). The tag starts `release.yml`; the new package names have not run there yet.
- [ ] After the release: download each file once and check the names against the list in `INSTALL.md`.
- [ ] Email and Submit (Sandra).

## Known gaps a reviewer may ask about

- [ ] Linux and macOS: the packages are built, but the window was never tried by hand. macOS is not signed, and there is no `.dmg` or AppImage.
- [ ] Windows: the setup file is not signed.
- [ ] No use of the shared `craft-common-actions` workflows and no craft-libs crates besides `craft-i18n`.
- [ ] Accessibility: controls have names and work by keyboard, but the map canvas itself is not described to a screen reader. Not checked against the source text of the standard.
- [ ] Translations other than English were not checked by native speakers.
- [ ] Shapefile and GeoTIFF are not read.
- [ ] A PC without the development tools and without an earlier GISCraft: not tried.

## Named follow-up

- [ ] **Poster map:** save the visible map as an SVG with named layers (streets, water, buildings, own data), for editing in an illustration program. Not started.

---

Below: the list of 2026-11-21, unchanged, for the record.

# Storytold Beta Readiness TODO - GISCraft

**Target:** Submit to https://getartcraft.com/beta (Tier A Candidate #1 - closest to submission-ready)
**Audited:** 2026-11-21 (16.9k LOC, 148 tests, zero external sibling path deps)
**Reference:** `mcp-central-docs/integrations/storytold-artcraft/BETA_CANDIDATES.md`

---

## Already In Place
- [x] `LICENSE-MIT`, `LICENSE-APACHE`, `NOTICE`, `ATTRIBUTION.md`
- [x] `AGENTS.md`, `docs/target-app-parity.md`, `docs/gaps.md`
- [x] `xtask/Cargo.toml` and `.github/workflows/ci.yml`
- [x] Zero external `../sibling` path dependencies (fresh-clone safe)
- [x] 148 unit/integration tests + headless map previews (`docs/map-preview.png`, `docs/map-bikeshops.png`)

---

## P0 - Hard Submission Blockers (Must Complete Before Beta Form)

- [x] **RFC-0029 trademark & naming audit (`docs/feature-names.md`)**
  - Created `docs/feature-names.md` and scrubbed third-party GIS brand pitch from `README.md`, `main.rs` About dialog, `help_view.rs`, `giscraft-mcp/src/main.rs`, and `crates/giscraft/Cargo.toml` (keeping factual `.qgz`/GeoJSON/GeoPackage/Shapefile interop).
- [x] **Cross-platform CI & release artifacts**
  - Upgraded `.github/workflows/ci.yml` to `ubuntu-latest`, `macos-latest`, `windows-latest` matrix (`cargo xtask ci`).
  - Added `.github/workflows/release.yml` publishing native binaries for Windows/macOS/Linux + `SHA256SUMS.txt`.
- [x] **Add `packaging/env.sh`** (app ID, display name, binary names for Storytold launcher/packaging convention).
- [ ] **SPDX license allowlist verification**
  - Confirm `cargo xtask` checks `Cargo.lock` against Storytold `standards/licences.md` (zero GPL/LGPL/AGPL linked or bundled).

## P1 - Desktop UX & Core GIS Depth

- [ ] **Real desktop UI screenshots (dark + light modes)**
  - Capture full desktop window screenshots (canvas + layers dock + toolbar + menus) in both dark and light themes under `docs/images/` and link them in `README.md` (current PNGs are raw map renders, not full UI).
- [ ] **Core GIS I/O parity**
  - Verify end-to-end GeoJSON, GeoPackage (`.gpkg`), and Shapefile (`.shp`) import/export + basic CRS projection handling (WGS84 / Web Mercator / UTM) so non-OSM users have immediate value.
- [ ] **Sync `AGENTS.md`** with `storytold/craft-contrib/standards/app-agents.md` (RFC-0072) and verify `README.md` removes any sandraschi-specific Track B port references (`11253/11254`) from the main user pitch.

## P2 - Final Verification & Submission

- [ ] **Accessibility check (RFC-0014)**: keyboard navigation for all map/layer commands, numeric inputs for zoom/bbox/coordinates, high-contrast light mode.
- [ ] **Clean fresh-clone build**: clone to a temp directory, run `cargo xtask ci` and `--smoke`, confirm zero warnings and zero reachable `todo!()`/`unimplemented!()`.
- [ ] **Submit** 4-field form at https://getartcraft.com/beta (App name, Email, Repo URL, Description).
