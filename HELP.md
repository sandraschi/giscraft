# GISCraft Comprehensive Manual & Spatial Intelligence Handbook

**A desktop map workbench: find places, plan routes offline, keep the answers as layers**  
**Version**: 0.7.0  
**Domain**: Geographic Information Systems (GIS), Geodesy, OpenStreetMap/Overpass Harvesting, Vector Spatial Processing, Doppler Emitter Localization  
**Architecture**: 5-Crate Pure-Rust Workspace (`giscraft`, `giscraft-core`, `giscraft-store`, `giscraft-mcp`, `giscraft-web`)  
**Control Port / Track B**: Native SQLite Project Track (zero ports) | Optional `--control PORT` (`127.0.0.1`) | Reserved Web Track B (`11253` / `11254`)

---

## 1. What GISCraft Is & Does + Get Started

### What GISCraft Is
**GISCraft** is a local-first map workbench and spatial processing engine written in pure Rust, clean room, without GDAL, PROJ or GEOS. The desktop app, the command line and the MCP `stdio` server for AI assistants share a single typed command bus and one self-contained SQLite project database (`giscraft.db`).

All workspace crates enforce `#![deny(clippy::unwrap_used)]`, `#![deny(clippy::expect_used)]`, and `#![deny(clippy::panic)]`, and require zero API keys or accounts (Photon geocoding, Overpass API, and OSM XYZ basemap tiles are keyless).

### 5-Step Get Started Tour
1. **Start**: Launch GISCraft from the Start menu (from source: `cargo run -p giscraft --`). The start page (`F2`) has a place search, three cards, and three marks that tell what is ready; `Esc` or **Go to the map** closes it. An empty project opens with an `osm-basemap` tile layer.
2. **Navigate & Geocode (`Ctrl+G`)**: Drag to pan, scroll to zoom at cursor, or press `Ctrl+G` (**View -> Go to place...**) to jump to any city in the 15-city offline index or query Photon live. You can also enter coordinates directly in `lat, lng` format (e.g., `48.2082, 16.3738`).
3. **Ingest or Import Data**:
   - **Live OSM**: Open **Processing -> Download OSM features...**, enter a tag pair such as `amenity` = `pharmacy`, and ingest features within the current viewport bounding box.
   - **Local Files**: Drop a file on the window, or use **Open data** on the start page: GeoJSON, CSV, Excel, GPX, KML, GeoPackage, photos with a position, MBTiles, `.osm.pbf`.
4. **Analyze & Inspect (`F6`, Processing, `Ctrl+J`)**: Run geodesic buffers, rectangular/hex grids, nearest-neighbor hub lines, or WKT previews. Press `F6` to open the **Attribute Table** dock - clicking any row highlights that feature on the canvas. Press `Ctrl+J` to open the built-in **AI Spatial Advisor** chat dock.
5. **Export & Share**: Select a vector layer and choose **Vector -> Export Layer as GeoJSON...** or **as GPX...**; `giscraft-mcp gpkg-export` writes GeoPackage. `Ctrl+E` saves the map as a picture. Every picture carries "(c) OpenStreetMap contributors".

### Your project

The project is `giscraft.db` in the app data folder
(`%LOCALAPPDATA%\giscraft\projects\giscraft.db` on Windows). The app, the command
line and AI assistants use the same one, wherever you start them. Before 0.7.0 it
was a `giscraft.db` in the folder the program was started from. Such a file is not
moved or changed: the start page offers to open it.

---

## 2. Functions

GISCraft is organized into five workspace crates sharing one domain model and command bus:

| Crate | Role | Key Responsibilities |
| :--- | :--- | :--- |
| **`giscraft-core`** | Pure-Rust GIS Engine | Coordinate validation (`geo.rs`), Web Mercator math (`tiles.rs`), ear-clipping polygon triangulation (`triangulate.rs`), WKT 2D parser (`wkt.rs`), GeoJSON/CSV import & export (`import.rs`), fenced Overpass QL builder (`overpass.rs`), Photon geocoding (`geocode.rs`), geodesic buffers/grids/nearest-neighbor (`processing.rs`), Doppler localization (`doppler.rs`), MapSpec forge (`mapforge.rs`), JSON-lines control framing (`control.rs`), LLM chat & tool execution (`llm.rs`), embedded skills (`skills.rs`), and i18n (`i18n.rs`). |
| **`giscraft-store`** | SQLite Project Store | Single-file project (`giscraft.db`). Transactional layer and feature persistence, draw-order visibility, per-layer styling colors, and feature replacement. |
| **`giscraft-mcp`** | CLI & MCP `stdio` Server | Exposes all 51 tools over MCP 2026-07-28 (`initialize`, `tools/list`, `tools/call`, `ping`) and matching `--json` CLI subcommands. Supports `--connect PORT` to drive a live GUI instance. |
| **`giscraft`** | Native Desktop Studio | Immediate-mode `egui 0.37` / `eframe` app with menu bar, Layers dock, off-thread XYZ tile worker (`tile_worker.rs`), vector canvas (`canvas_tiles.rs`), attribute table (`attribute_table.rs`), LLM chat dock (`chat_dock.rs`), and Help Center (`help_view.rs`). |
| **`giscraft-web`** | HTTP Sidecar (Track B) | Thin `axum` REST + static web console seed sharing the same `giscraft-core` and `giscraft-store` primitives. |

### Core Spatial Capabilities
- **Keyless Geocoding (`geocode.search`)**: Offline table of 15 major cities for instant zero-network lookup, plus live Photon API search (`--live`).
- **Fenced Overpass Engine (`overpass.query`, `map.forge`)**: Validates tag keys/values against QL injection, builds dry-run Overpass QL by default, and executes live queries (capped at 100 elements per query) with automatic retry on `429`/`502`/`503`.
- **Geodesic & Vector Processing**:
  - `processing.buffer`: Buffer around points, lines and polygons (`distance` in meters, negative shrinks polygons; `segments` `8..=256`).
  - `processing.grid`: Rectangular or pointy-top hexagonal (`hex: true`) spatial grid over a `south/west/north/east` bbox (cap `10,000` cells).
  - `processing.nearest`: Computes closest target feature for each source feature and emits hub linestrings (cap `200,000` features per layer).
  - `processing.geodesic`: Generates true-distance geodesic circles, ellipses (major/minor axes + bearing), or great-circle lines (cap `20,000 km`).
  - `wkt.show`: Parses 2D `POINT`, `LINESTRING`, `POLYGON`, and `MULTI*` WKT strings and persists them as a map layer.
- **Doppler Emitter Localization (`doppler.locate`)**: Matches measured Doppler frequency-shift curves against ADS-B aircraft/satellite tracks over a candidate grid to rank probable emitter coordinates.
- **Finding your way**: routes on foot, by bike and by car (`route.plan`), trips by train and bus (`route.transit`), reachable areas (`route.reach`), departures (`transit.departures`).

---

## 3. Usage (GUI, CLI & MCP)

### Desktop GUI Controls & Shortcuts
| Action | Shortcut / Menu | Behavior |
| :--- | :--- | :--- |
| **Pan / Zoom** | Left-drag / Mouse wheel | Smooth pan; wheel zooms centered at cursor (`zoom` `2.0..=19.0`). |
| **Window size** | `Ctrl` + mouse wheel | Makes the whole window larger or smaller. |
| **Start page** | `F2`, **Help > Welcome Screen** | Place search, cards, recent projects, language and look. |
| **Find places** | `F3` | Pharmacies, cafes and 24 more kinds of place in the visible map, nearest first. |
| **Zoom In / Out** | `Ctrl+=` / `Ctrl+-` | Step zoom in or out; also under **View**. |
| **Fit Data** | `Ctrl+0` | Fits viewport to all visible vector layers. |
| **Go to Place** | `Ctrl+G` | Opens geocoder / `lat, lng` jump dialog. |
| **Locate Me** | `Ctrl+L` | Asks the device for its position (Windows location service: GPS, Wi-Fi, cell or IP) and shows a blue dot with the accuracy circle. |
| **Follow Me** | `Ctrl+Shift+L` | Refreshes your position every 10 s and keeps it in view; with a route on the map it shows the distance and time left, "Off route" beyond 50 m, and "Arrived". |
| **Directions** | `Ctrl+D` | Offline route on foot, by bike, by car or by train / bus (GTFS timetable) from here (or a typed start) to a place, on a local `.osm.pbf` extract. |
| **How far can I get** | `Ctrl+R` | The area reachable within one or several times (1 to 120 minutes) on foot, by bike, by car or by train / bus, one colour per time; layer `reach` |
| **Departures nearby** | `Ctrl+Shift+D` | Board of the next trains and buses within 300 m to 1 km that can still be reached on foot (GTFS timetable, live delays in Vienna). Timetable > Download fetches a current one |
| **Refresh** | `F5` | Reloads layers and features from `giscraft.db`. |
| **Attribute Table** | `F6` | Toggles bottom attribute dock; clicking a row highlights the feature. |
| **Side panels** | `F7`, `F8` | Layers on the left, styling and toolbox on the right. |
| **Project board** | `F9` | Cards for the map work, kept in the project file. |
| **Remove Selected Layer** | `Delete` | Deletes the currently selected layer and its features. |
| **AI Spatial Chat Dock** | `Ctrl+J` | Toggles the right-hand LLM advisor with confirmation gates for mutating tools. |
| **Command Palette** | `Ctrl+Shift+P` or `Ctrl+K` | Fuzzy-search and execute any menu command or tool immediately. |
| **Keyboard Shortcuts** | `F1` or `Ctrl+/` | Opens the categorized hotkey reference modal. |

### Offline routes

Walking, cycling and driving need map data for your region. The Directions window
offers it when you have none: choose a region, press **Show size**, and decide. The
files come from download.geofabrik.de (OpenStreetMap data, ODbL), from 1 MB for
Monaco to about 2 GB for Poland, and are kept in the `regions` folder of the app
data. Nothing is downloaded before you press **Download**. You can also choose an
`.osm.pbf` file you already have. The first route in a new area prepares the
streets, about a minute; after that it is instant.

Trains and buses need a timetable (GTFS). **Departures nearby > Timetable** can
download one for Vienna and Tokyo (Toei).

### CLI Workflows (`giscraft-mcp --json`)
Every MCP tool has a matching CLI subcommand. It works on the same project as the app; `--db PATH` or `$GISCRAFT_DB` names another one.

```powershell
# 1. Inspect project CRS and layer inventory
giscraft-mcp project-status --json
giscraft-mcp layer-list --json

# 2. Geocode offline (fast) or live via Photon
giscraft-mcp geocode-search --query "Vienna" --json
giscraft-mcp geocode-search --query "Praterstern Vienna" --live --json

# 3. Dry-run Overpass QL first, then execute live and ingest into SQLite
giscraft-mcp overpass-query --key amenity --value pharmacy --south 48.20 --west 16.36 --north 48.22 --east 16.39 --json
giscraft-mcp overpass-query --key amenity --value pharmacy --south 48.20 --west 16.36 --north 48.22 --east 16.39 --live --ingest --json

# 4. Run spatial processing and style the output layer
giscraft-mcp processing-buffer --layer-id osm-amenity-pharmacy --distance 250 --segments 32 --output-layer pharmacy-250m --json
giscraft-mcp processing-grid --south 48.20 --west 16.36 --north 48.22 --east 16.39 --cell-size 300 --hex --output-layer hex-grid --json
giscraft-mcp layer-color --id pharmacy-250m --color "#e11d48" --json
```

### MCP `stdio` Server & Live GUI Bridge
Configure your MCP client (Claude Desktop, Cursor, Antigravity) to launch `giscraft-mcp mcp --automation-read-root FOLDER --automation-write-root FOLDER`. Without the two folders the server does not start, and it opens no file outside them, except GISCraft's own project and caches. The settings in the app show the setup and copy it. Details: [docs/TOOLS.md](docs/TOOLS.md#the-folders-an-agent-may-use).

- **Headless Mode**: `giscraft-mcp mcp` reads/writes `giscraft.db` directly.
- **Live GUI Bridge (Single-Writer Safe)**: Start the desktop app with `giscraft --control 19250`, then add `--connect 19250` to the server. All DB-mutating MCP calls are forwarded over `127.0.0.1` JSON-lines to the GUI thread so the canvas updates live without SQLite lock contention.

**Available MCP Tools (51)**: listed with their parameters in [docs/TOOLS.md](docs/TOOLS.md); `giscraft-mcp status --json` names them all.

---

## 4. Tips & Tricks

- **Always Dry-Run Overpass & Forge First**: `overpass.query` and `map.forge` default to `live: false`, returning the generated Overpass QL without touching the network. Verify your bounding box and tag filter before passing `--live --ingest`.
- **Use `--connect PORT` for Interactive Agent Sessions**: Instead of closing the GUI to let an agent edit the project, start `giscraft --control 19250` and attach the server with `--connect 19250`. Every `layer.add`, `processing.*`, and `layer.color` call renders immediately on screen.
- **Instant Offline City Jumps**: `Ctrl+G` and `geocode.search` resolve 15 major world cities offline with zero latency - ideal for demos, air-gapped environments, and smoke tests.
- **Row-Click Feature Highlighting**: Press `F6` to open the Attribute Table, then click any row to highlight that feature on the map canvas and verify its coordinates/kind.
- **Custom XYZ Basemaps**: Use **Web** presets for one-click basemap switching (OSM Standard, CartoDB, etc.) or **Raster -> Add XYZ Tile Layer...** for custom `{z}/{x}/{y}` tile servers.
- **Environment Overrides**: Set `GISCRAFT_DB`, `GISCRAFT_TILES_URL`, `GISCRAFT_PHOTON_URL`, or `GISCRAFT_OVERPASS_URL` before launch to point at local tile caches or self-hosted Overpass/Photon instances.
- **Your own Overpass server**: Set `GISCRAFT_OVERPASS_LOCAL` to ask it before the public ones. See [docs/CONFIGURATION.md](docs/CONFIGURATION.md).

---

## 5. Common Pitfalls & Safety

### 1. CRS / EPSG Projection Mismatches
- **The Pitfall**: GISCraft stores all project coordinates in **WGS84 (`EPSG:4326`)** angular degrees and projects on-the-fly to **Web Mercator (`EPSG:3857`)** for tile and vector rendering (clamped at `±85.0511°` latitude). If you import a GeoJSON or CSV exported in a projected CRS (such as `EPSG:3857` meters or UTM Zone 33N `EPSG:32633`, where coordinates look like `1822740, 6141550`), coordinates will exceed `[-180..180]` / `[-90..90]` and fail validation - or worse, if small, plot at Null Island `(0, 0)`.
- **Safety Gate**: `giscraft-core::import` and `geo::require_lon_lat` reject `NaN`, `±inf`, `|lat| > 90`, and `|lng| > 180` with typed `invalid input` errors. Always reproject external files to `EPSG:4326` (e.g., `ogr2ogr -f GeoJSON -t_srs EPSG:4326 out.geojson in.shp`) before importing.

### 2. WGS84 `lat, lng` vs. GeoJSON / WKT `[lng, lat]` Order
- **The Pitfall**: Human GPS readouts, Google Maps URLs, and `Ctrl+G` (`parse_latlng`) use **`lat, lng`** (e.g., Vienna `48.2082, 16.3738`). By contrast, **RFC 7946 GeoJSON**, **WKT** (`POINT(16.3738 48.2082)`), and `LonLat::new(lng, lat)` use **`[lng, lat]`** (`X, Y` Cartesian order). Swapping them places Vienna (`16.37° N, 48.21° E`) in the Gulf of Aden, or triggers an immediate latitude-range error for coordinates above `90° E` (like Tokyo `139.7° E`).
- **Safety Gate**: CSV import inspects header names (`lng`/`lon`/`long`/`x` and `lat`/`y`) rather than assuming column order, and `geo::parse_latlng` accepts explicit hemisphere suffixes (`48.2082N, 16.3738E`) to prevent silent axis flips.

### 3. Large GeoJSON, CSV & Shapefile Memory Bounds
- **The Pitfall**: Very large files can exhaust memory and freeze the window. Esri Shapefiles (`.shp`/`.dbf`/`.shx`) and GeoTIFF are not read by GISCraft; convert them to GeoJSON or GeoPackage.
- **Hard Safety Caps in `giscraft-core`**:
  - **Data files**: Capped at **`50,000`** features/rows per file. Split or spatially clip larger ones before importing.
  - **Spatial Grids (`processing.grid`)**: Capped at **`10,000`** cells. Increase `cell_size` or shrink the bounding box if rejected.
  - **Nearest-Neighbor (`processing.nearest`)**: Capped at **`200,000`** features per layer.
  - **Geodesic Lines (`processing.geodesic`)**: Capped at **`20,000 km`**.
  - **Overpass Live Queries**: Capped at **`100`** elements per query; **Feature List** capped at **`500`** features.
  - **Control Socket (`--control`)**: Localhost `127.0.0.1` only, **`4 MiB`** max line length, **`16`** max concurrent connections.

### 4. Licensing, Attribution & Single-Writer Discipline
- **ODbL & Tile Etiquette**: OpenStreetMap data and tiles are licensed under **ODbL** (`(c) OpenStreetMap contributors`). Never copy proprietary map data (e.g., Google Maps) into OSM. Avoid hammering public Overpass endpoints - use dry-run mode and tight bounding boxes.
- **Single-Writer SQLite**: Never run a headless `giscraft-mcp` write command against `giscraft.db` while the desktop GUI has the same file open without `--connect PORT`; use the `--control` bridge so the GUI remains the sole SQLite writer.

---

## 6. Planned Extensions

- **Done - Headless Cartographic Export (`export.png`)**: Map pictures with title, legend, scale bar and north arrow.
- **GeoTIFF & Terrain**: Hillshade and elevation profiles from Esri ASCII grids are done; GeoTIFF, slope and contour lines are planned.
- **Done - GPX & KML**: Import of tracks, waypoints and placemarks, GPX export, photos with a GPS position.
- **Done - GeoPackage (`.gpkg`) & PBF**: Offline GeoPackage read/write and `.osm.pbf` extracts without external GDAL/C dependencies.
- **TravelCraft Chrono-GIS Bridge & Track B Web Console**: Historical map overlays (e.g., Baedeker chronomaps) and completion of `giscraft-web` on reserved ports `11253`/`11254`.

---

## 7. Other Crafts

GISCraft is part of the **Storytold Craft** pure-Rust workstation family. Each Craft app ships a unified binary/workspace with headless CLI + MCP `stdio` parity and `Command` bus dispatch:

| Craft App | Domain | Relationship / Handoff with GISCraft |
| :--- | :--- | :--- |
| **`travelcraft`** | Travel Planning & Chrono-Cartography | Consumes geocoded POIs, GeoJSON routes, and historical map layers from GISCraft for itinerary & Baedeker chronomap views. |
| **`cadcraft`** | 2D/3D CAD & Technical Drafting | Complementary precision drafting; GISCraft handles geodetic `EPSG:4326`/`3857` coordinates while CADCraft handles local millimeter/architectural plans. |
| **`vectorcraft`** | Vector Illustration & SVG Studio | Receives exported map outlines/polygons (GeoJSON -> SVG) for editorial cartography and print styling. |
| **`celcraft` / `anicraft`** | 2D Animation & Exposure Sheets | Sibling reference implementations of the Storytold Craft Menu Bar & Help Center standard. |
| **`democraft`** | Automated Demo & Screen Capture | Drives `giscraft-mcp` / `--smoke` recipes (`geocode-layer`, `overpass-fenced`, `render-preview`) for reproducible walkthroughs. |
