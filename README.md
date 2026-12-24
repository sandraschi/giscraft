# giscraft

![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)
![Rust 1.90+](https://img.shields.io/badge/rust-1.90%2B-orange?logo=rust)
![MCP stdio](https://img.shields.io/badge/MCP-stdio-purple)
![ArtCraft harness](https://img.shields.io/badge/ArtCraft-harness-green)

> **Owner's Manual (Read on iPhone / Tablet / Desktop)**: Download the [**EPUB 3 e-book**](https://github.com/sandraschi/giscraft/releases/download/v0.6.2/giscraft-manual-v0.6.2.epub) (Apple Books, Kindle, Kobo, Calibre) or the [**Print-Ready A5 PDF**](https://github.com/sandraschi/giscraft/releases/download/v0.6.2/giscraft-manual-v0.6.2.pdf) ([source files](docs/booklet/)).

## Install

Tell Claude, Cursor, Antigravity, or OpenCode: **Install giscraft from github sandraschi.**

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\install-craft.ps1
```

Installs the Windows app and the CLI (Start Menu shortcut, CLI on the user PATH). `-RegisterClients` also registers the MCP exe with the IDEs that are installed. `-Clients cursor,claude-desktop` limits that list. `-Mcpb` installs the Claude Desktop extension bundle.

Pure-Rust desktop GIS workbench: clean-room spatial core with CLI + MCP first, SQLite project storage, and zero legacy runtime dependencies.

**What for:** a workbench for asking questions of the world's free map
(OpenStreetMap) and keeping the answers as your own map layers - scout
locations, audit POIs, plan walks and hikes, verify what's really there.
Type a question, get a layer, analyze it, export it - by hand or via an
AI agent (MCP). Full picture: [docs/ECOSYSTEM.md](docs/ECOSYSTEM.md).

## Clean-room & interoperability

GISCraft is a clean-room native Rust implementation. No external GPL/LGPL GIS code ships here and none is needed to run. It supports standard open GIS formats (GeoJSON, GeoPackage, Shapefile, `.qgz` metadata interop). Background: [docs/WRAPPEE.md](docs/WRAPPEE.md) and [docs/feature-names.md](docs/feature-names.md).

## Preview

![Start page with place search, four large cards, recent projects and skins](docs/screenshots/01_giscraft_studio.png)

![Map with a cafe layer on the night map, layers left, styling and toolbox right](docs/screenshots/02_vienna_map_preview.png)
*Demo data on live tiles. Streets: (c) OpenStreetMap contributors.*

![First light: 29 live Vienna pharmacies over OSM tiles](docs/map-preview.png)
*Rendered headless by the app itself (`--smoke` BMP preview). Streets: (c) OpenStreetMap contributors.*

## What You Can Do

**How it runs**: native egui app + CLI + MCP server over stdio, one shared
command bus. SQLite project file *is* the project (our `.qgz`). Zero ports
for the native track; no accounts, no keys (Photon/Overpass/tiles are keyless).

- Start page (F2): place search, big cards for the common jobs, recent projects, language and skin
- Geocode places (Photon live, offline table of 15 cities), search the map
- Directions on foot, by bike, by car (Ctrl+D) from an offline `.osm.pbf` extract, or by train and bus from a GTFS timetable
- How far can I get (Ctrl+R): the area within 10, 20 or 30 minutes, any way you travel
- Departures nearby (Ctrl+Shift+D): the next trains and buses you can still reach on foot, with live delays in Vienna and a download for current timetables
- Find places (F3): pick "Pharmacies", "Playgrounds", "Public toilets" and 23 more in plain words; results for the visible area appear on the map and in a nearest-first list
- Query OpenStreetMap via fenced Overpass builder (dry-run QL or live execute)
- Ingest hits as layers (points, lines, polygons) into the project DB
- Render vectors over cached XYZ tiles: per-layer colors, concave fills, labels
- Pan/zoom-to-cursor/Fit/F5, layers dock with counts, menus + shortcuts
- Drive all of it from Claude via 51 MCP tools (same bus as the GUI)
- Plan the map work on a Project Board (F9): kanban cards stored in the project file, linkable to layers, same rows as the `task.*` MCP tools
- First-run setup wizard (project file, real Photon/Overpass/tile checks with mirror finder, home view, skin) and the craft skins shared with devcraft (View > Skin, Sun/Moon button)

**Track B (reserved, not built):** ports 11253/11254 are claimed for a future
sandraschi webapp for users who never learned QGIS. The native app needs none.

## Build from source

Pre-release: building from source is currently the only path (no installer,
no `.mcpb` yet). It takes one command chain:

```powershell
winget install Rustlang.Rustup
# + "Desktop development with C++" (MSVC linker, required on Windows)
cargo run -p giscraft --
```

Everything else - Claude Desktop wiring, env vars, verification prompt -
is in [INSTALL.md](INSTALL.md). Developers: [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).

## Example Prompts

> "Search for Stephansplatz and show it on the map"
> *(geocode.search, offline city table or live with `--live`)*

> "Find all pharmacies in Vienna's 1st district and ingest them as a layer"
> *(overpass.query key=amenity value=pharmacy + bbox, `--live --ingest`)*

> "List the project layers with feature counts"
> *(layer.list - sources, geometry, visibility, counts)*

## Documentation

| Doc | Contents |
|-----|----------|
| [Installation](INSTALL.md) | All install methods, prerequisites |
| [Onboarding](docs/ONBOARDING.md) | First run: QGIS side-by-side, keyless APIs, smoke test |
| [Wrapped app](docs/WRAPPEE.md) | QGIS: what it is, official links, community |
| [Plugin strategy](docs/plugins.md) | Why MCP tools are our plugin system |
| [Architecture](docs/ARCHITECTURE.md) | L1/L2/L3, command bus, DB-as-project, stdio framing |
| [Configuration](docs/CONFIGURATION.md) | Env vars, config options |
| [Tool Reference](docs/TOOLS.md) | All MCP tools |
| [Glossary](docs/GLOSSARY.md) | Plain-language terms: bbox, Overpass, tiles, CRS, ODbL... |
| [Parity target](docs/target-app-parity.md) | QGIS scope, oracle loop |
| [UI parity](docs/ui-parity.md) | Measured checklist vs running QGIS |
| [Development](docs/DEVELOPMENT.md) | Setup, recipes, gates |
| [Troubleshooting](docs/TROUBLESHOOTING.md) | Common issues |
| [Assessment](docs/assessment-2026-11-12-fable.md) | Current assessment; older ones in docs/archive |

## Requirements

Windows 10/11 64-bit (primary), Rust stable via rustup, MSVC linker
("Desktop development with C++"). No accounts, no API keys, no Docker.

## License

MIT OR Apache-2.0. QGIS itself is GPLv2+ and not included; map tiles
(c) OpenStreetMap contributors (ODbL) - attribution shown in-app.

## Status - does today / next week / non-goals

**Does today:** 5 crates + xtask; 25 docs files; 133 test fns; justfile;
clone-shell GUI (QGIS muscle memory) + headless MCP/CLI (51 tools);
`--smoke` BMP map preview; keyless Photon/Overpass, offline city table.

**Next week:** 3 democraft recipes (geocode-layer, overpass-fenced,
render-preview); travelcraft boundary paragraph; live-service
version/rate pinning.

**Non-goals:** not full QGIS parity (shell only, on purpose); web track
reserved, not built.

## Lineage - the Storytold craft-app pattern

Storytold ArtCraft ([storytold/artcraft](https://github.com/storytold/artcraft) - "the IDE for artists") was the starting point. The 16 craft apps in the Storytold stable each ship one binary that is both the human CLI and the agent MCP server (stdio), headless-first, with `run.json` + report artifacts. That modus operandi and harness is what this repo implements; the code here is independent, the pattern is shared.
