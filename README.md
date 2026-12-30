# GISCraft

**A desktop map workbench for everyday questions.** Which pharmacies are near me, how far can I get in 20 minutes, which tram can I still catch? GISCraft answers on a map, and keeps each answer as a layer you can style, analyse and export. No account and no API key.

![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)
![Rust 1.90+](https://img.shields.io/badge/rust-1.90%2B-orange?logo=rust)
![MCP stdio](https://img.shields.io/badge/MCP-stdio-purple)
![ArtCraft harness](https://img.shields.io/badge/ArtCraft-harness-green)

![Map with a cafe layer on the night map, layers left, styling and toolbox right](docs/screenshots/02_vienna_map_preview.png)
*Demo data on live tiles. Streets: (c) OpenStreetMap contributors.*

**What for:** a workbench for asking questions of the world's free map
(OpenStreetMap) and keeping the answers as your own map layers - scout
locations, audit POIs, plan walks and hikes, verify what's really there.
Type a question, get a layer, analyze it, export it - by hand or via an
AI agent (MCP). Full picture: [docs/ECOSYSTEM.md](docs/ECOSYSTEM.md).

## Install

**Windows 10 or 11:** download [giscraft-0.7.1-setup.exe](https://github.com/sandraschi/giscraft/releases/download/v0.7.1/giscraft-0.7.1-setup.exe) and run it. It needs no admin rights and adds a Start menu entry and an uninstaller. The file is not signed, so Windows may warn you: choose "More info", then "Run anyway".

The [release page](https://github.com/sandraschi/giscraft/releases/tag/v0.7.1) also has plain `.exe` files, a portable zip, a Claude Desktop bundle (`.mcpb`), checksums, and builds for Linux (x64) and Macs with Apple silicon. The Linux and Mac builds come from the automatic build and have not been tried by hand.

> **User Guide & Owner's Manual**: Start with the task-oriented [**User Guide**](docs/guide/index.md), or download the offline [**EPUB 3 e-book**](https://github.com/sandraschi/giscraft/releases/download/v0.6.2/giscraft-manual-v0.6.2.epub) (Apple Books, Kindle, Kobo, Calibre) or [**Print-Ready A5 PDF**](https://github.com/sandraschi/giscraft/releases/download/v0.6.2/giscraft-manual-v0.6.2.pdf) ([source files](docs/booklet/)).

## First steps

1. Start GISCraft. The start page opens. Type a place and press **Go**.
2. Press `F3`, pick "Pharmacies" or one of 25 other kinds of place. The results appear on the map and in a list, nearest first.
3. Click a layer on the left to change its colour and size on the right.
4. Export it from the **File** menu, or drop a file of your own onto the window to add it.

Directions and reach areas work offline, once you have the map data for your region. The Directions window offers it from [Geofabrik](https://download.geofabrik.de/) and shows the size before anything is downloaded; an `.osm.pbf` file you already have works too. Trains and buses need a timetable (GTFS), which **Departures nearby > Timetable** can download for Vienna and Tokyo.

## Preview

![Start page with place search, cards for the common jobs, recent projects and skins](docs/screenshots/01_giscraft_studio.png)

![The same map in the light Daylight skin, with German menus](docs/screenshots/03_map_light_german.png)
*Seven languages: English, German, French, Spanish, Japanese, Korean and Chinese. Eleven skins, light and dark. Demo data; streets: (c) OpenStreetMap contributors.*

![First light: 29 live Vienna pharmacies over OSM tiles](docs/map-preview.png)
*Rendered headless by the app itself (`--smoke` BMP preview). Streets: (c) OpenStreetMap contributors.*

## What You Can Do

- Start page (F2): place search, three cards for the common jobs, what is ready and what is missing, recent projects, language and skin
- Find places (F3): pick "Pharmacies", "Playgrounds", "Public toilets" and 23 more in plain words; results for the visible area appear on the map and in a nearest-first list
- Directions on foot, by bike, by car (Ctrl+D) from map data you download once for your region, or by train and bus from a GTFS timetable
- How far can I get (Ctrl+R): the area within 10, 20 or 30 minutes, any way you travel
- Departures nearby (Ctrl+Shift+D): the next trains and buses you can still reach on foot, from a timetable file
- Geocode places (Photon live, offline table of 15 cities), search the map
- Query OpenStreetMap via fenced Overpass builder (dry-run QL or live execute)
- Ingest hits as layers (points, lines, polygons) into the project DB
- Analyse: buffers, grids, clipping, merging, nearest neighbours, hillshade and elevation profiles
- Render vectors over cached XYZ tiles: per-layer colors, concave fills, labels
- Pan/zoom-to-cursor/Fit/F5, layers dock with counts, menus + shortcuts
- Plan the map work on a Project Board (F9): kanban cards stored in the project file, linkable to layers, same rows as the `task.*` MCP tools
- Drive all of it from Claude via 51 MCP tools (same bus as the GUI)
- First-run setup wizard (project file, real Photon/Overpass/tile checks with mirror finder, home view, skin) and the craft skins shared with devcraft (View > Skin, Sun/Moon button)

**How it runs**: native egui app + CLI + MCP server over stdio, one shared
command bus. The project is one SQLite file on your computer, the same for all three. Zero ports
for the native track; no accounts, no keys (Photon/Overpass/tiles are keyless).

**What goes online:** map tiles, place searches (Photon) and OpenStreetMap queries (Overpass) are fetched from public servers, so those see what you ask for. Map data and timetables are downloaded only when you press Download. Your layers and projects stay on your computer. The optional chat panel (`Ctrl+J`) uses a model on your own computer (Ollama) unless you set another service.

## File formats

| Format | Open | Save |
|---|---|---|
| GeoJSON | Yes | Yes |
| GPX | Yes | Yes |
| CSV, KML | Yes | No |
| Photos with a GPS position (JPEG) | Yes | No |
| Offline maps (MBTiles), OpenStreetMap extracts (`.osm.pbf`) | Yes | No |
| Map picture (PNG), with title, legend and scale bar | No | Yes |
| GeoPackage (`.gpkg`) | Yes | Yes |
| Excel (`.xlsx`) | Yes | No |
| Shapefile, GeoTIFF | No | No |

## Status

This is version 0.7.1. 381 automated tests pass on Windows (30 December 2026).

**Known limits:** live delays cover Vienna only. A live OpenStreetMap query returns at most 100 results, and a data file may hold up to 50,000 features. Apart from English, the languages have not been checked by native speakers.

**Non-goals:** GISCraft does not try to cover everything a professional desktop
GIS does; it is made for everyday map questions.

**Track B (reserved, not built):** ports 11253/11254 are claimed for a future
sandraschi webapp. The native app needs none.

## Example Prompts

GISCraft is also a tool server for AI assistants such as Claude. [INSTALL.md](INSTALL.md) shows how to connect one (you name the folders it may use), and [docs/TOOLS.md](docs/TOOLS.md) lists every tool. Then ask:

> "Search for Stephansplatz in Vienna and show it on the map"
> *(geocode.search with `live`; without it only 15 large cities are known)*

> "Find all pharmacies in Vienna's 1st district and ingest them as a layer"
> *(overpass.query key=amenity value=pharmacy + bbox, `--live --ingest`)*

> "List the project layers with feature counts"
> *(layer.list - sources, geometry, visibility, counts)*

## Documentation

| Doc | Contents |
|-----|----------|
| [Installation](INSTALL.md) | All install methods, prerequisites |
| [Help](HELP.md) | Shortcuts, tips and pitfalls |
| [Onboarding](docs/ONBOARDING.md) | First run: keyless services, smoke test |
| [Workflows](docs/WORKFLOWS.md) | Worked example: from a question to a map |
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
| [Background](docs/BACKGROUND.md) | Earlier status notes and next steps |
| [Changelog](CHANGELOG.md) | What changed in each version |

## Build from source

```powershell
winget install Rustlang.Rustup
# + "Desktop development with C++" (MSVC linker, required on Windows)
cargo run -p giscraft --
```

From a checkout, this script builds and installs the app:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\install-craft.ps1
```

Installs the Windows app and the CLI (Start Menu shortcut, CLI on the user PATH). `-RegisterClients` also registers the MCP exe with the IDEs that are installed. `-Clients cursor,claude-desktop` limits that list. `-Mcpb` installs the Claude Desktop extension bundle.

Tell Claude, Cursor, Antigravity, or OpenCode: **Install giscraft from github sandraschi.**

Everything else - Claude Desktop wiring, env vars, verification prompt -
is in [INSTALL.md](INSTALL.md). Developers: [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).

## Requirements

To run it: Windows 10/11 64-bit. No accounts, no API keys, no Docker.
To build it: also Rust stable via rustup and the MSVC linker
("Desktop development with C++").

## Clean-room & interoperability

GISCraft is a clean-room native Rust implementation. No external GPL/LGPL GIS code ships here and none is needed to run. It reads and writes the open formats [listed above](#file-formats). Background: [docs/WRAPPEE.md](docs/WRAPPEE.md) and [docs/feature-names.md](docs/feature-names.md).

## Lineage - the Storytold craft-app pattern

Storytold ArtCraft ([storytold/artcraft](https://github.com/storytold/artcraft) - "the IDE for artists") was the starting point. The 16 craft apps in the Storytold stable each ship one binary that is both the human CLI and the agent MCP server (stdio), headless-first, with `run.json` + report artifacts. That modus operandi and harness is what this repo implements; the code here is independent, the pattern is shared.

## License

MIT OR Apache-2.0. QGIS itself is GPLv2+ and not included; map tiles
(c) OpenStreetMap contributors (ODbL) - attribution shown in-app.
