# Changelog - giscraft

## Unreleased

## 0.7.1 - 2026-12-30

- Security: zbus 5.19.2 and zvariant 5.15.2 in the Linux package (RUSTSEC-2026-0740, RUSTSEC-2026-0741).
- Fixed: the programs start on a Windows without the Visual C++ runtime. 0.7.0 needs `VCRUNTIME140.dll` and does not start on a fresh Windows.
- Fixed: no black console window opens beside the app.

## 0.7.0 - 2026-12-26

- Fixed: an assistant's first import failed when the project folder did not exist yet and its path has two spellings, such as a short Windows name (`RUNNER~1`) or a link on macOS.
- Fixed: the MCP server refused the first message when it was started from Windows PowerShell 5.1, which puts a byte-order mark before it.
- Changed: an AI assistant can no longer change the Overpass and Photon servers that place searches go to; the app's setup and `giscraft-mcp setup-set` still can.
- New: CSV files with the headings Breitengrad and Laengengrad (also with an umlaut), latitud and longitud are read. When no coordinate column is found, the message names the headings.
- Fixed: on Linux and macOS the chat settings and transcripts went into the folder the app was started from. They are now in the app data folder like everything else, and follow `GISCRAFT_HOME`.
- Fixed: GeoJSON, KML and GeoPackage files with multi-part shapes (MultiPoint, MultiLineString, MultiPolygon, collections) were refused or lost parts. All parts are now imported, drawn, clickable and used by buffer, clip and dissolve. Entries without a position are skipped and counted in the log.
- Fixed: CSV files with quoted commas, line breaks inside cells, semicolons with decimal commas, or Windows text encoding are read correctly. Rows that cannot be placed are named instead of disappearing.
- Fixed: a layer is never overwritten in silence. Opening a second file of the same name makes `name-2`; a tool that is given the id of an existing layer answers with an error. New routes and repeated searches still replace their own last result, and keep its colours.
- Fixed: files saved by GISCraft open again with the same ids, attributes, heights and holes. GPX exports say what that format cannot hold. Excel text with `&` stays complete.
- Changed: the MCP server for AI assistants starts only with `--automation-read-root` and `--automation-write-root` and opens no file outside these folders, except GISCraft's own project and caches. **Existing client setups need the two arguments**; Settings in the app shows and copies the new setup, and the Claude Desktop bundle asks for the folders. The bundle now lists all 51 tools.
- Fixed: with `--connect`, importing a file failed, and tools the app does not run itself worked on another project than the one open.
- Changed: the project is now one file in the app data folder (`%LOCALAPPDATA%\giscraft\projects\giscraft.db`), the same for the app, the command line and AI assistants. It used to be `giscraft.db` in whatever folder the program was started from. A project from before is not moved or changed: the start page offers to open it, and it is listed under recent projects.
- New: the Directions and How far can I get windows offer the map data for your region (74 regions, OpenStreetMap extracts from download.geofabrik.de). The size and the source are shown first; nothing is downloaded before you press Download, and it can be stopped.
- New: a welcome screen with three cards and three marks that tell what is ready: offline routes, trains and buses, and the server for assistants. `Esc` closes it, Help > Welcome Screen opens it, and `giscraft --welcome` starts with it.
- New: an app icon, and the window is called GISCraft.
- Changed: every map picture carries "(c) OpenStreetMap contributors", not only those with a print layout. Very small ones say "(c) OSM".
- Changed: a server on 127.0.0.1:11264 is no longer asked by default. Set `GISCRAFT_OVERPASS_LOCAL` to use an Overpass server of your own.
- Changed: data files may hold 50,000 features (was 10,000).
- Fixed: `processing-buffer --distance -100` was refused by the command line and by a connected app, although negative distances shrink polygons. `status` lists all commands, not 18. The control port reads at most 4 MiB for one line.
- Changed: Linux and macOS downloads are `.tar.gz` files named by version and system; the macOS one no longer says "universal", it runs on Apple silicon only.
- Fixed: undoing the removal of a layer could overwrite a newer layer with the same id.

## 0.6.3 - 2026-12-26

- Timetables that have ended or start later say so, with the date, on the departures board, in reach areas, trips and the tools (`warning`). Before, the board was just empty.
- Download a timetable in the app (Departures nearby > Timetable) or with `transit.timetables` / `transit-timetables --id vienna`: Vienna and Tokyo (Toei) are built in; when gtfs-mcp runs on the same computer its other sources are listed too. The timetable and map extract used last are remembered.
- Live delays on the departures board in Vienna, from the open data of Wiener Linien (Data source: City of Vienna, data.wien.gv.at, CC BY 4.0). Offline, or with live times switched off, the board shows timetable times; with an ended timetable it shows the live times alone.
- Big timetables open much faster: the first time writes a prepared copy next to the feed (`.timetable`), later ones read that. A changed feed is prepared again.
- OSM PBF multipolygon / boundary relation assembly (`giscraft_core::pbf`): chains open outer/inner way segments into closed `Polygon` / `MultiPolygon` rings during offline `.osm.pbf` imports.
- Pure-Rust Excel (`.xlsx`) spreadsheet point layer import (`giscraft_core::xlsx`, MCP `xlsx.import`, CLI `xlsx-import`, **50 MCP tools** total) using cached `zip` + `quick-xml`, plus GUI drag-and-drop and Start Page `Open data` support.
- Pure-Rust OGC GeoPackage (`.gpkg`) vector reader and writer (`giscraft_core::gpkg`, MCP `gpkg.import` / `gpkg.export`, CLI `gpkg-import` / `gpkg-export`, 49 MCP tools total) using bundled SQLite and GP+WKB Point/LineString/Polygon/Multi* codec, plus GUI drag-and-drop and Start Page `Open data` support.

## 0.6.2 - 2026-12-23

- Start Page 3D Vienna Alsergrund (9. Bezirk) hero (`alsergrund_3d.rs`): interactive pure-Rust perspective cityscape with drag-to-orbit camera, gentle idle turntable, Donaukanal, Liechtensteinpark, Sigmund-Freud-Park, extruded Gruenderzeit blocks, and 6 clickable landmarks (Votivkirche twin spires, AKH twin towers, Palais Liechtenstein, Volksoper, Servitenkirche copper dome, Franz-Josefs-Bahnhof) that jump the 2D map straight to those WGS84 coordinates.
- Start Page quick-launch button for `Project Board (F9)` and live quick search/filter bar on the Kanban board toolbar.

## 0.6.1 - 2026-12-23

- How far can I get (Ctrl+R, View menu, toolbox): the area reachable in one or several times (1 to 120 minutes), on foot, by bike, by car or by train and bus. It spreads along the streets of an `.osm.pbf` extract from every stop reached in time; without an extract the walks from stops are circles. One colour per time with a legend, lakes and fenced grounds stay open. MCP `route.reach`, CLI `route-reach`; `giscraft_core::reach`, `Graph::spread`, `TransitNet::arrivals`. Borders are drawn by the `contour` crate (marching squares).
- Departures nearby (Ctrl+Shift+D): a board of the next trains and buses from stops within 300 m, 500 m or 1 km, counting down, in the lines' own colours, without those that can no longer be reached on foot. It knows runs past midnight and frequency-based timetables. Timetable times, no live delays. MCP `transit.departures`, CLI `transit-departures` (47 MCP tools).
- The help center, the shortcut list and the command palette are translated into all seven languages, rewritten in plainer words and brought up to date, with a new part on finding your way. Crate notices and the bundled project documents stay English. The test for untranslated text now covers the help too.
- Fixed: polygons on the map canvas were drawn as outlines only; their fill was computed but never shown. Holes in polygons are left open, on the canvas, in PNG exports and when clicking.
- Styling: "Colours from the data" uses the `#rrggbb` attribute the features bring (`color`). The style boxes have names for screen readers.
- Release workflow: `SHA256SUMS.txt` lists every file of the release (the workflow used to replace it with its own files only), and a missing macOS machine no longer holds back the other systems.
- Image tests open graphics devices one at a time and give up on a software renderer that fails: several at once could hang for good.

## 0.6.0 - 2026-12-22

- Start page (F2, View > Start Page): welcome and dashboard in one, shown at launch instead of a wizard popping up over the map. A place search, four large cards (Find places nearby, Get directions, Open data, Explore the map), the open project with up to four recent ones, and language and skin with small previews. It gives way to the map as soon as a dialog, a search or a file needs it; a tick box turns it off (`start_page` in setup.json). On a first run it offers the setup wizard; picking a language or a skin first no longer hides that offer (`setup_pending`).
- Open data accepts everything the drop zone does in one file dialog: GeoJSON, CSV, GPX, KML, geotagged JPEG, MBTiles, OSM extracts and projects.
- Skins use their real card shapes: the docks and the start page are drawn with the shared `skin_card` (brackets for Starship Console, double gold frames for Baroque, glow for Synthwave and Pink, drop shadows, flat cards in the light skins), and the start page paints the skin's backdrop at reduced strength.
- Processing Toolbox in four groups (Get data, Find the way, Edit shapes, Analyse) instead of ten equal cards; a search opens the groups with hits.
- Fixed: on a light map the OpenStreetMap credit, the scale bar and the north arrow were white and nearly invisible. Each now sits on a plate in skin colours and reads on light, night and aerial maps. Layer lines, outlines and points get a dark edge, so pale colours stay visible, and labels are dark with a white halo on a light map.
- Fixed: Japanese, Chinese and Korean text sat higher than the Latin letters beside it. On a machine without a font for one of these scripts, its name in the language lists is spelled in Latin letters; egui stops when it has no glyph.
- Layers dock: click the name to select a layer (was a small untranslated "sel" button); layers without features no longer show "(0)". The heading above the map is gone (zoom and scale are in the status bar and on the map). In narrow windows the quick buttons in the menu bar give way to the language box.
- `deny.toml` allows `sandraschi/aicraft`, which `craft-biz-ui` 0.3.6 brings in; CI was red on it.
- Tests no longer write to the shared `skin.json`. New reference image of the start page, a click-through test, and `shots`, an ignored test that renders the README pictures.
- 0.5.2 was prepared but never published; its changes below ship with this version.
- DEM elevation profile sampler and dark-slate alpine PNG chart renderer (`giscraft_core::hillshade::sample_profile`, `render_profile_png`, MCP `processing.profile`, CLI `processing-profile`, 45 MCP tools total).
- Desktop GUI polish: drag-and-drop support for `.mbtiles` archives and geotagged `.jpg`/`.jpeg` photos, accented drop-zone overlay frame, and refreshed Help Center capabilities list (45 MCP tools).
- GPX 1.1 export (`giscraft_core::formats::export_gpx`, MCP `export.gpx`, CLI `export-gpx`, 44 MCP tools total) and `--version` / `-V` flag on `giscraft-mcp`.
- Desktop GUI menu wiring (with 7-locale i18n translations): `File > Export > Selected Layer as GPX...`, `Vector > Export Layer as GPX...`, `Layer > Import Geotagged Photos (EXIF)...`, and `Raster > Add Offline MBTiles...`.
- Offline MBTiles raster tile source (`giscraft_core::mbtiles`, `mbtiles://` support in `tiles::fetch_tile_png_as`, MCP `mbtiles.add`, CLI `mbtiles-add`): read offline `.mbtiles` archives via bundled SQLite with TMS Y-flip across the GUI canvas, headless `export.png`, and web preview.
- 2D DEM hillshade and exponential valley-haze RGBA renderer (`giscraft_core::hillshade`, MCP `processing.hillshade`, CLI `processing-hillshade`): pure-Rust Esri ASCII Grid (`.asc`) parser, Horn's 3x3 gradient hillshade, atmospheric valley haze, and RGBA map compositor (43 MCP tools total).
- EXIF GPS photo import (`giscraft_core::photos`, MCP `photos.import`, CLI `photos-import`): pure-Rust, zero-dependency JPEG APP1 EXIF/GPS parser extracting WGS84 coordinates, altitude, compass heading (`GPSImgDirection`), timestamp, and camera model from a single JPEG or folder into a point layer (41 MCP tools total).
- Project-level spatial context (`project_meta` table in `giscraft-store`): new `project.context` MCP tool and `project-context` CLI subcommand to read, set, or clear a project's default CRS and active bounding box (40 MCP tools total). Surfaced in `project.status`, cleared on `clear_all`, and auto-inherited by `overpass.query` when bbox arguments are omitted.
- Print layout export (`giscraft_core::layout::compose`): pure-Rust cartographic layout compositor with optional title banner, north arrow, dynamic scale bar, visible-layer legend with counts, and OSM attribution using a built-in 5x7 bitmap font. Exposed via `export.png` (`layout`, `title`), CLI `export-png --layout --title`, and automatically applied to GUI `File > Export > Map as PNG... (Ctrl+E)`.

## 0.5.2 - 2026-12-15

- Night map: with a dark skin the OpenStreetMap tiles are shown in a night version (brightness inverted and compressed, hue kept at reduced saturation, so water stays blue and parks green and labels turn light). View > Map colours picks Follow the skin (default), Light map or Dark map; the choice is saved in the setup file. Tile styles that are already dark and aerial imagery are left alone. Exports and the preview keep the light map.
- Navigation card: while Follow me runs, the map shows a skinned card with the distance and time left, the arrival clock time ("Arrive about 12:16") and an accent strip that turns to the warning colour off route and to the OK colour on arrival.
- Route lines are drawn thicker with a casing, in the skin accent colour or, for train and bus legs, in the line's own colour from the timetable.
- Docks: section headers with the skin accent (Quick Start, Layers, Layer Styling, Processing Toolbox), and the toolbox lists each tool as a card with its description instead of a bare button with a tooltip. The toolbox search field now has a label (screen readers and the accessibility check).
- New reference images: follow-me navigation card on a route, and both side docks.

- Full interface translation on `craft-i18n` (the same engine as devcraft): English, German, French, Spanish, Japanese, Korean and Chinese. Every menu, dialog, panel, tooltip, the first-run tour, the settings and chat panes, the Find places categories, the project board templates and columns, the undo labels and the navigation status ("Off route by 85 m", "Arrived") come from `crates/giscraft-core/i18n/<lang>.tsv` (492 strings each; English is the key, a missing row falls back to English). The language picked on the menu bar is saved in the setup file; without a saved choice the app follows the system language. The LLM settings pane and the chat dock were partly hard-coded German; their source text is English now, with the German as a translation.
- Two tests keep it that way: every string the app looks up (`tr`, `trf`, `n_`) must have a row in all seven catalogs, and no button, label, heading or tooltip may carry a hard-coded English literal (help prose excepted). New snapshot images show the menu bar in Japanese and the Directions dialog in German.
- Still English for now: the long help prose (headings are translated), log lines (the toast colouring reads their English prefixes) and MCP/CLI output.

## 0.5.1 - 2026-12-13

- Public transport walks follow streets: with an OSM extract (`pbf` argument, `$GISCRAFT_ROUTING_PBF`, or the extract set in the Directions dialog) the walk to the first stop, changes between stops and the walk from the last stop are routed on the walking graph and drawn along the streets, and timed from the real distance at 4.8 km/h instead of a straight line times 1.3. The 30 nearest stops within 1.2 km of each end are timed this way; stops the street network does not reach are skipped. Without an extract the walks stay straight lines. The app shares the walking graph with Directions, so a Train / bus trip after a walking route reuses it. Kanto extract with Toei train and bus, 14 Dec 10:00: Roppongi Station to Ueno Zoo 41 min (180 m walk, Oedo line to Ueno-okachimachi, 596 m walk); Asakusa Station to Tokyo Tower 36 min (Asakusa line to Daimon, Oedo line to Akabanebashi, 555 m walk). First trip in a new area 80 s (preparing the walking graph), later ones about 12 s from a cold CLI, most of it reading the two feeds.
- Several GTFS timetables at once: `gtfs` takes a list separated by `;` (MCP, CLI, `$GISCRAFT_TRANSIT_GTFS`, and the dialog's GTFS field). Each feed's ids get a prefix (`f1:`, `f2:` ...) so routes, trips, services and stops of different operators cannot overwrite each other, and walking changes connect stops of different feeds (train to bus). Toei train plus Toei bus (`https://api-public.odpt.org/api/v4/files/Toei/data/ToeiBus-GTFS.zip`, CC-BY-4.0): 5,514 stops, read and prepared in 3.9 s. Tokyo Metro and JR can be added the same way once their feeds are at hand (Metro needs a free ODPT developer key).
- `route.transit` reports whether the walks followed streets (`walks`).

## 0.5.0 - 2026-12-08

Changes since v0.4.0 (commit subjects, newest first):

- docs(todo): park rayshader 1.0 spatial context and hillshade ideas
- docs(agents): commit messages need a body, co-author and Agent/Model/Surface
- feat(board): civilian starter templates, pin map feature to board, and trio ecosystem doc
- feat(app): hidable sidebars (F7/F8), View > Panels, locale greeting, and CI gate fixes
- docs(booklet): add studio screenshots, DesignCraft A5 PDF + EPUB 3 manual and vendored builder
- feat: public transport trips from GTFS (Toei first), ranked place lookup
- feat(app): follow me with route progress; docs without machine paths
- feat(routing): bike and car profiles, one-way streets, traffic signals
- feat: offline walking directions and device position

## Unreleased
- Project Board civilian polish: added 4 one-click starter templates (`Weekend Trip`, `Apartment Hunt`, `Neighborhood Audit`, `Hike Prep`) under Project Board > Templates, plus "Pin selected to Board..." in the Layers dock to turn any clicked map feature into a linked Kanban card with coordinates. Updated `docs/ECOSYSTEM.md` with current v0.4.0 format/PBF status and the GISCraft / LensCraft / TravelCraft cooperation boundaries.
- Hidable sidebars and View > Panels: left Layers panel (`F7`) and right Styling & Toolbox panel (`F8`) can now be toggled from View > Panels, Window, or Command Palette; replaced the stale Phase 0.1 Browser placeholder with Quick Start buttons (`Find places (F3)`, `Go to... (Ctrl+G)`); fixed hardcoded German AI chat welcome and LLM settings back button to follow UI locale.
- Walking directions, offline: "show me the way to Ueno Zoo". A walking graph is built from a local `.osm.pbf` extract (footways, steps, streets; motorways, `foot=no` and private ways left out), compressed to junctions and prepared with contraction hierarchies (`fast_paths`); only the area around the trip is prepared (at least 3 km around both ends, plus 8 km so nearby trips reuse it), with both reading passes decoding blocks in parallel, and it is cached next to the extract as `<extract>.walk.graph`. Measured on the Geofabrik Kanto extract (529 MB): the first route in central Tokyo prepares 388,000 junctions in 52 s, every later route in that area takes under a second, even from a cold CLI. The whole of Kanto (`full`) is 3.7 million junctions, 8 minutes and an 870 MB cache. Akihabara to Ueno Zoo: 23 min walk (1.8 km); Shibuya to Ueno Zoo: 2 h 10 min (10.4 km). Start and destination snap onto the nearest way, not only the nearest junction. The destination name is ranked near the start (Photon location bias), so Ueno Zoo asked in Tokyo is Tokyo's. Result: a `route` layer with the line, start and destination, fitted on the map, and a summary like "19 min walk (1.6 km)" at 4.8 km/h. App: View > Walking Directions (Ctrl+D), toolbox entry; MCP `route.walk`, CLI `route-walk`.
- My position: View > Locate Me (Ctrl+L) asks the Windows location service (GPS where the device has one, else Wi-Fi, cell or IP; desktop apps must be allowed in Windows location settings) and draws a blue dot with its accuracy circle. Without a device fix, the directions dialog takes the map centre or a typed place. MCP `position.get`, CLI `position-get`. The routing and position code lives in giscraft-core with no UI dependency, so an iPhone shell (CoreLocation) can reuse it.
- Bike and car routes from the same extract: `route.plan` (mode walk, bike or car; CLI `route-plan --mode`), and a Walk / Bike / Car choice in the Directions dialog (Ctrl+D). Weights are travel time: bikes at 15 km/h on streets, cycleways and paths (footways only where `bicycle=yes`, never steps), cars at a speed per road type (motorway 100 km/h down to 10 in living streets) or 85 % of a signed `maxspeed`. Bikes and cars respect one-way streets and roundabouts (bikes may go against the flow where `oneway:bicycle=no` or a contraflow lane is mapped); motorways count as one-way; `motor_vehicle=no` and private roads are out. Bikes and cars wait at mapped traffic signals (10 s and 15 s on average); without that, Shibuya to Ueno came out at 12 min by car. There is no live traffic, so car times are free-flow estimates. Each mode has its own cached graph (`<extract>.bike.graph`, `<extract>.car.graph`; walking keeps `.walk.graph`, rebuilt once because the cache format changed). Kanto extract, Shibuya to Ueno Zoo: 18 min drive (12.0 km), 54 min by bike (11.5 km), 2 h 10 min walk (10.4 km); Akihabara to Ueno Zoo: 8 min drive (2.1 km). Preparing an area takes 20 to 45 s per mode, later routes under a second.
- Follow me (View menu, Ctrl+Shift+L, palette): the position is refreshed every 10 s and the map stays on it, for tablets and laptops carried along. With a route on the map, the canvas shows what is left ("1.2 km to Ueno Zoo, about 15 min", time pro rata of the route's estimate), "Off route by 85 m" beyond 50 m from the line (or the fix's accuracy, if worse) and "Arrived". A lost fix is logged once, not every 10 s. `giscraft_core::navigate::progress` measures a position along a route line.
- Docs: INSTALL.md's Claude Desktop example and the brochure no longer show this machine's `D:\Dev\repos` paths (placeholders and the GitHub repository instead). The code itself has no machine-specific paths; the regenerated brochure PDF still shows the old line until it is rebuilt.
- Public transport (Tokyo first): trips from a GTFS timetable with RAPTOR (`vulture`, feed read by `gtfs-structures`): walk to any stop within 1.2 km, ride, change (walking up to 400 m between stops), walk on; walking alone wins when it is faster. Toei's feed (Asakusa, Mita, Shinjuku and Oedo lines, Nippori-Toneri Liner, Arakawa tram) is public, CC-BY-4.0, from the public transport open data centre: `https://api-public.odpt.org/api/v4/files/Toei/data/Toei-Train-GTFS.zip`. Stop times the feed leaves empty (Toei: the last stop of some trips) are filled or interpolated before the timetable is built. MCP `route.transit` (depart `HH:MM` and date default to now in the feed's time zone), CLI `route-transit`; the Directions dialog (Ctrl+D) has a Train / bus choice with the GTFS file and a departure time; the legs become the `route` layer with line names, colours and times. Toei, 8 Dec 09:00: Roppongi to Ueno Zoo 43 min (Oedo line Roppongi to Ueno-okachimachi); 14:30: Asakusa Station to Tokyo Tower 40 min (Asakusa line to Daimon, Oedo line one stop to Akabanebashi). Tokyo Metro and JR are not in this feed (Metro needs a free ODPT developer key); walking legs are straight lines for now.
- Place names for directions are ranked, not taken as Photon's first hit: Latin-script queries ask for English names, an exact name match wins, and "... Station" / "...Úºà" prefers railway stations. Before, "Tokyo Tower" found an apartment block called The Tokyo Towers and "Asakusa Station" the Asakusa police station.
- cargo-deny: eight zip advisories (via gtfs-structures 0.47) are ignored with reasons in `deny.toml`: gtfs-structures reads the GTFS zip by index with only deflate compiled, so the affected extract, streaming, AES and legacy-decoder code is not used. To be dropped when gtfs-structures moves to zip 9.
- 38 MCP tools plus `giscraft_skill_read`.

## 0.4.0 (2026-12-05, alpha)
- Spatial index (rstar R-tree): the map canvas draws and picks only what is in view, nearest joins use a nearest-neighbour tree on the unit sphere (great-circle correct). Nearest join limit is now 200,000 features per side instead of a pair cap.
- Coordinate systems (proj4rs + crs-definitions, pure Rust): import GeoJSON or CSV in any EPSG system (`crs` on `layer.import`, `--crs` on the CLI, a CRS field in the import dialog; a GeoJSON `crs` member is honoured), export a layer in another system (`layer.export`, Vector > Export Layer in another CRS), transform points (`crs.transform`). Checked against MGI / Austria GK East (EPSG:31256): Stephansdom at 3098.2, 341086.5. A projected CSV without a CRS is refused with a hint to give the EPSG code. proj wraps longitudes, so data in one projected system labelled as another is not detected.
- GPX and KML import (gpx, kml crates): waypoints with elevation, time and description; one line per track segment with point count, elevation range, start and end; routes; KML placemarks with folders, MultiGeometry parts, polygon outer rings and ExtendedData. Layer > Add Layer from File takes all four formats, and GPX/KML files can be dropped on the window.
- Buffer lines and polygons in metres (geo 0.34, computed in the UTM zone of the data), negative distances shrink polygons; points still become geodesic circles. New: clip a layer by another layer's polygons (lines cut, polygons intersected, points kept or dropped; invert keeps the outside) and dissolve polygons into one area or one per attribute value. Attributes are carried to every output part. MCP `processing.clip`, `processing.dissolve` with CLI twins; Vector menu and toolbox entries.
- Offline OSM import from a local `.osm.pbf` extract (osmpbf): tag filter (`amenity=pharmacy,shop`), optional bbox, nodes plus ways (closed ways become polygons unless they are highways or barriers), feature cap. MCP `osm.pbf_import`, CLI `osm-pbf-import`, Layer > Import OSM Extract, or drop a `.pbf` on the window. Relations (multipolygons) are not assembled yet. The Geofabrik Liechtenstein extract: 17,914 buildings and pharmacies in about 2 s.
- Fixed: `layer.import` through MCP dropped CSV attribute columns (the core hit list carried no props).
- Image snapshot tests (egui_kittest + wgpu) for the menu bar, the map canvas and the Clip dialog; skipped with a log line where no adapter exists. The harness's accessibility check caught an unlabelled combo box in the new Clip dialog.
- 34 MCP tools plus `giscraft_skill_read` (new: `layer.export`, `crs.transform`, `processing.clip`, `processing.dissolve`, `osm.pbf_import`).

## 0.3.0 (2026-12-04, alpha)
- Feature attributes are kept: GeoJSON properties, extra CSV columns (numbers stay numbers) and every OSM tag from Overpass (cuisine, opening_hours, wheelchair...) are stored per feature (`features.props`, migrated on open), carried through buffer and undo, and written back by GeoJSON export. Before, everything except the name was dropped on import. The attribute table is now a grid with the attribute columns (the 12 most common keys).
- Categorized and graduated symbology: colour a layer by an attribute, one colour per value (the 12 most frequent; the rest as "other") or numeric classes (2..9, equal interval or quantile) on a ramp from a pale tint to the layer colour. Features without the attribute are grey and counted as "(no value)", never dropped. Styling dock with a legend (swatch, label, count); stored per layer (`layers.classify`), undoable, drawn by the canvas, PNG export, `export.png` and the web preview. `layer.style` / `layer-style` take `classify_mode`, `classify_field`, `classes`, `method` and return the legend.
- Fixed: the map, File > Export, `export.png`, the web preview, buffer and nearest read at most 500 features (the agent listing cap): a 2,000-point import showed 500 points, and undoing the removal of a large layer brought back 500 (undo is from yesterday). Everything that needs all features now reads them uncapped (`list_features_all`); only `features.list` keeps the 500-row listing. Feature writes run in one transaction.
- Fixed: chat dock tool calls opened `GISCRAFT_DB`, not the project open in the app (after File > Open they read and wrote the wrong file).
- Symbology: per-layer point size, line width and opacity, stored in the project (three new `layers` columns, migrated on open; old projects keep the old look). Styling dock sliders plus Reset style; the canvas, File > Export Map as PNG, `export.png` and the web preview all draw with it (canvas and renderer now agree: polygon outlines use the line width). Translucent lines blend each pixel once, so overlaps do not darken. New MCP tool `layer.style` and CLI `layer-style` (only what is given changes; out of range is an error, exit 1). In connected mode `layer.style` and `layer.visible` now go through the live app, so its canvas updates and the change is undoable there.
- Undo and redo for layer edits (Edit menu, Ctrl+Z, Ctrl+Y or Ctrl+Shift+Z; not while typing in a field or with the Project Board open): show/hide, color and style (a picker or slider drag is one step), remove (the row and every feature come back), and layers that appear from downloads, imports, processing or an agent. 50 steps; switching or clearing the project empties the history.
- Errors also show as toasts (red, 9 s), plus green toasts when a project opens or an export is written; the log keeps everything.
- Drag and drop: GeoJSON and CSV files become layers, a `.db` project opens; a hint shows while files hover; other files are refused with a reason.
- Menu bar follows the craft bookend standard: File, Edit, View, then Layer, Vector, Raster, Processing, Web, then Window, Help, with switch-on-hover (once a menu is open, hovering another title opens it). Nothing was dropped: Project became File; Settings > Configuration is Edit > Preferences (Ctrl+,); Database > New Scratch Layer and Plugins > Show WKT moved to Layer; panel toggles (Find places, Project Board, Attribute Table, Chat, LLM panel) are under Window. kittest checks the order, the hover switch and that hover alone opens nothing.
- Project files: File > New Project (Ctrl+N, a new file with the basemap), Open Project (Ctrl+O), Open Recent (last 8, `recent.json` next to `setup.json`; missing files greyed out; Clear Recent), Save Project As (Ctrl+Shift+S, SQLite `VACUUM INTO`, then work on the copy), Export > Map as PNG (Ctrl+E, the current view through `giscraft_core::render` on a worker thread) and Selected Layer as GeoJSON. The old wipe is File > Clear Project (two clicks). Every app operation and the Project Board now use the open project's path instead of `GISCRAFT_DB`, so switching projects switches everything. Open refuses files that are not SQLite or have no `layers` table, so a foreign database never gets our schema added.
- CJK text no longer renders as empty boxes: craft-biz-ui's font chain now ends with the system Japanese, Chinese and Korean faces (Yu Gothic, Microsoft YaHei, Malgun Gothic on Windows; Hiragino, PingFang, Apple SD Gothic Neo on macOS; Noto Sans CJK on Linux). The JA/KO/ZH locales showed tofu for every menu string, and so did Japanese place names. A test checks every translated string in all seven locales (plus a Japanese place name) against the installed fonts, enforced where the CJK faces exist (always on Windows).
- The language picker has an accessible name ("Language"); kittest's accessibility check flagged it.
- `main.rs` split from 4,371 to about 1,400 lines (dialogs, ops_processing, ops_layers, control_bridge, preview, menu_bar, ui_panels, project_files); `#![forbid(unsafe_code)]` in every crate.
- `places.find` / `places-find` accept the OSM value (`pharmacy`, `fast_food`) as well as the label (`Pharmacies`); the docs used the value and it was refused. Verified live against the local Overpass: Alsergrund pharmacies in 0.4 s from 127.0.0.1:11264, Tokyo still from the mirrors.
- Local Overpass: `deploy/overpass/compose.yaml` runs wiktorn/overpass-api with the Geofabrik Austria extract and hourly diffs on 127.0.0.1:11264 (named volume, survives restarts). Unpinned queries ask it first when every bbox in the query lies inside its coverage (default Austria's bbox; `GISCRAFT_OVERPASS_LOCAL`, `GISCRAFT_OVERPASS_LOCAL_BBOX`), so Vienna searches no longer depend on public servers and Tokyo still goes to the mirrors. Not running means connection refused in milliseconds and the mirrors as before. An empty local answer is checked against a mirror, because the extract can miss a strip at the border. `setup.check` probes it too.
- Overpass: overpass-api.de now mostly answers 502 'at capacity' (and takes ~45 s when it accepts a query); overpass-api.at does not exist; kumi.systems is gone. Queries now try a mirror chain, fastest first: overpass.openstreetmap.fr, overpass.private.coffee, overpass-api.de (one try each; `GISCRAFT_OVERPASS_URL` pins one server with 3 tries). Busy, timeout and non-JSON answers fall through to the next mirror; the final error lists what each server said, quoting the Overpass error text. Queries go as the form field `data=` with an identifying User-Agent (`giscraft/<version> (+repo URL)`; stock agents get 406). The setup wizard's mirror list and probe use the same chain and checks.
- New tools with CLI twins: `export.png` / `export-png` (was a typed `unsupported` stub), `places.categories`, `places.find` (Find places headless: near a point with a radius or in a bbox, nearest first, ingests the layer), `layer.visible`, `setup.show`, `setup.check`, `setup.set`. 28 tools plus `giscraft_skill_read`.
- Shared headless renderer `giscraft_core::render` (fit to the whole visible extent, basemap tiles, polygons with fill and outline, lines, points in layer colour, PNG out). Used by `export.png` and by giscraft-web's `/api/preview.png`, which now draws lines and polygons and skips hidden layers (it drew centroid dots of every layer). The app keeps its own preview path for now.
- giscraft-mcp runs on a 16 MB main thread: the debug CLI overflowed Windows' 1 MB main stack once the command enum grew.
- Find places (F3, menu bar button, View menu, palette): 26 everyday categories in plain words (Pharmacies, Supermarkets, Cafes, Public toilets, Playgrounds, Museums...) grouped and filterable, searched in the visible map area with one click. Results become a layer named in plain words (a repeat search replaces it), are fitted on the map and listed nearest first, measured from where the search started (so the list keeps its order while you fly around); a name flies the map there. Below zoom 11 search is disabled with a reason; empty results and Overpass failures say what to do next. Uses the same Overpass download as the expert dialog (refactored into one worker); categories live in `giscraft_core::places` with tests.
- Fit data, Zoom to layer and the board's Show layer now fit lines and polygons to their whole extent, not their centroid (a ring line used to open at z19). The polygon-fill preview test had a triangle where its comment promised a square and sampled a pixel on its edge; it now uses a square and samples a projected interior point.
- Ctrl+minus/plus zoom only the map; egui's built-in keyboard UI zoom is off (it scaled the whole interface at the same time). UI zoom stays on Ctrl+wheel, Ctrl+0 resets it.
- Go to place (Ctrl+G) focuses its field when it opens, so Ctrl+G, type, Enter works without a click.
- giscraft-mcp: MCP `initialize` now negotiates the protocol version: the client's requested version is echoed when supported (2026-07-28, 2025-11-25, 2025-06-18, 2025-03-26, 2024-11-05), else 2026-07-28. Claude Desktop rejected the fixed 2026-07-28 reply with 'Server's protocol version is not supported' and did not load the server for Cowork/Code sessions.
- Fixes from a live click-through on Goliath: the board's card detail (note, remove, Show layer) is drawn above the board, because the scrolling board took all remaining height and pushed it out of the window. The Sun/Moon button now treats every light skin as light (it only knew Daylight Studio). Home-view zoom slider gets a visible fill; the home step no longer says 'Not checked yet.'. (The fit and Ctrl+minus/plus issues noted here at first are fixed in the entries above.)
- Project Board (F9, View menu, palette): the craft-biz-ui kanban (same widget as devcraft) over a new `tasks` table in the project DB. Columns ideas, todo, doing, review, done; drag to move, add form, notes, remove, undo (moves, adds, removes, notes), cards can link a layer and `Show layer` selects and fits it. Removing a layer unlinks its cards. Twins: MCP `task.list`, `task.add`, `task.move`, `task.remove` and CLI `task-list`/`task-add`/`task-move`/`task-remove`; unknown ids and columns are errors (`isError`, exit 1). An unreadable DB shows the error and refuses changes instead of showing an empty board.
- First-run setup wizard (5 steps, as in devcraft): project file location (used from the next launch), real Photon, Overpass and tile checks (Find a working mirror tries the Overpass mirrors in turn; list updated in the Overpass entry above), home view from the offline city table or `lat, lng`, and the skin. Saved to `setup.json` in `%LOCALAPPDATA%\giscraft` (`GISCRAFT_HOME`); applied at launch as environment variables, never over ones the user set. Skip is for the session only; Help > First-run Setup reopens it. New core module `giscraft_core::setup` with the probes.
- Skins: the craft-biz-ui skin engine replaces the fixed high-contrast dark visuals. View > Skin (9 skins incl. Daylight Studio, the light skin), Sun/Moon toggle in the menu bar, skin card in Settings > Configuration; saved per app in `%LOCALAPPDATA%\giscraft\skin.json`. No animated backdrop: the central panel is the map.
- CI: workflow checks out the sibling `craft-biz` and `egui_gantt` repos and installs cargo-deny (xtask ci failed in CI on the missing cargo-deny since the deny step was added). Release workflow checks out the siblings too.
- Canvas tiles fetch and decode on a background worker. The frame only uploads textures that are already decoded, so a slow tile server no longer stalls panning. Switching basemap drops in-flight results from the previous template. Failed tiles wait 2 seconds before another try.
- Attribute table (View, Layer, the layers dock, or F6) lists the selected layer: name, kind, and coordinates. A row click highlights that feature and recenters the map when it is off screen.
- Tier 0 truth pass: `geocode.search` with `live=false` now answers from the offline city table and returns an `offline` error for unknown places (was: a canned Stephansplatz hit). `geocode::demo_search` replaced by `offline_search`. Help text, README and PRD no longer claim features that do not exist. `docs/TIERED_PLAN.md` rewritten with proven checkboxes and a lens tier; old assessments moved to `docs/archive/`.

## 0.2.1 (2026-11-08, alpha)
- Go to place (View menu, Ctrl+G, Plugins): jump the map by place name or `lat, lng`. Known cities (AT/JP plus a few world cities) resolve offline; any other name goes to the live Photon geocoder; failures are logged and never move the map. Replaces the coordinates-only dialog.
- Honesty fixes: success or a clear error, never invented data. Core dispatch (stateless) now returns a typed `unsupported` error for `project.status`, `layer.list`, `layer.add`, `layer.remove` instead of fake `wien-demo` / `added:true` / empty results. `project.status` in giscraft-mcp and the CLI reports the real project DB (path, layers, visible layers, features, CRS values in use; `--db` / `db`).
- MCP tool results that report an error now set `isError: true`; the CLI exits 1 when it prints an error. `layer.list` no longer hides a DB error as zero features. `layer.import` returns a summary (layer, parsed, ingest incl. `skipped`) instead of echoing every row; non-array hits are refused instead of creating an empty layer.

## 0.2.0 (2026-11-08, alpha)
Everything below, down to 0.1.0, ships in this release. The entry headings below still say Unreleased. Breaking: crates, binaries and env vars were renamed from qgiscraft to giscraft (see the rename entry).

## Unreleased - rename qgiscraft -> giscraft (repo, crates, binaries, env)
- GitHub `sandraschi/qgiscraft` -> `sandraschi/giscraft` (old URL redirects); local checkout `D:\Dev\repos\giscraft`.
- Crates/binaries: `giscraft` (egui app), `giscraft-core`, `giscraft-store`, `giscraft-mcp`, `giscraft-web`; `GisCraftApp`; display name GISCraft.
- Env vars `QGISCRAFT_*` -> `GISCRAFT_*` (DB, TILES_URL, PHOTON_URL, OVERPASS_URL, CONTROL_PORT, WEB_PORT); default DB `./giscraft.db`. No legacy fallback: rename an existing `qgiscraft.db` by hand.
- Entries below and dated assessments keep the old name as history. Gates: fmt, clippy -D warnings, 133 tests, xtask ci, app --smoke green.

## Unreleased - app binary renamed qgiscraft-app -> qgiscraft, repo hygiene
- Native app crate + binary are now `qgiscraft` (dir `crates/qgiscraft`): `cargo run -p qgiscraft`, `qgiscraft.exe`. justfile (run-app, run-app-smoke, dist), start.ps1, and live docs updated; dated assessments keep the old name as history.
- `.gitattributes` enforces LF (`*.bat` CRLF); whole tree normalized from CRLF. Em dashes replaced with hyphens repo-wide. AGENTS.md gains section 6 (LF, single trunk, no em dash).
- Fixed pre-existing gate breakage from the i18n commit: clippy single_element_loop on the Edit menu + fmt drift. Gates: fmt, clippy -D warnings, 133 tests, app --smoke all green.

## Unreleased - plugins round 2: geodesic + layer.color + doppler.locate (18 tools)
- New `processing.geodesic` tool + CLI: true-distance circle/ellipse/line (geodesic vertices via `destination_point`, densified XY-to-line), persists via `ingest_hits`. Completes the Now plugin backlog (QuickWKT, coords, grid, NNJoin, geodesic all shipped).
- New `layer.color` tool + CLI + app styling picker: per-layer `#rrggbb` persisted in a new `layers.color` column (migration included, empty = palette default), honored by canvas, headless BMP, web preview, and `/api/layers`. Styling panel: picker for the selected layer + reset-to-palette; `layer.color` also works over MCP connect (control arm refreshes the live app).
- New `doppler.locate` MVP (colsto method): offline curve-vs-track matcher - sound-travel iteration, terrain-corrected range, normalized shape correlation, grid rank to top-N scored points. Caveats documented: no 920s gap negative-evidence filter yet, single-capture JSON in, emission clamped to track ends.
- Gates: core 80 + mcp 28 green (geodesic/doppler hostile tests, dispatch + persist + stdio probes for grid/geodesic/doppler); full workspace link still blocked by the running app exe - close/reopen to pick up the new build.

## Unreleased - processing.grid + processing.nearest (grid hexagons, NNJoin hub lines)
- New `processing.grid` tool + CLI (15 tools total): rect/hex grids over a bbox (10k cell cap, geodesic hex vertices via `destination_point`, auto-closed rings), persists polygons; dry-run is the compute (no live needed). New `processing.nearest` tool + CLI: hub LineStrings from each source feature to its closest target (haversine, 1M pair cap, "A -> B (312 m)" names), persists lines. Backed by pure `processing::grid_features` / `nearest_join` + dispatch validation; L2/app own persistence.
- Toolbox: "Create grid" (prefills canvas bbox, hex checkbox) + "Nearest neighbor join" (source prefilled from selection) dialogs; both persist + auto-fit + log like the other algorithms.
- Gates: core 70 + mcp 22 green, fmt clean, xtask parity 13 + forge green, MCP stdio probe (wkt.show earlier; grid/nearest via CLI live runs). Full workspace link blocked again by the running app exe - close/reopen to pick up the new build.

## Unreleased - plugins go real: wkt.show + zoom-to-coords (QuickWKT/LatLon Tools)
- New `wkt.show` tool + `wkt-show` CLI (13 tools total): hand-rolled 2D WKT reader (POINT/LINESTRING/POLYGON + MULTI, SRID prefix tolerated, auto-closed rings, EMPTY -> zero features), persists via `ingest_hits` with shared geom-type sniff. Plugins menu: real "Show WKT..." + "Zoom to coordinates..." dialogs (lat,lng + N/S/E/W suffixes via `geo::parse_latlng`).
- Filed `docs/gaps.md` plugin backlog (capability, not code): Now (QuickWKT done, coords done, grid, NNJoin, geodesic), Next (QMS presets, xlsx, ImportPhotos, MBTiles), Later (profile/SRTM, Whitebox sidecar), Never (API-keyed, Mergin, PyQGIS).
- Gates: core 64 + mcp 18 green (parse/coord hostile tests, dispatch + persist tests), fmt clean; full workspace clippy/test re-run pending app restart (running exe locks the linker).


## Unreleased - repo rename qgiscraft-mcp -> qgiscraft (craft convention)
- GitHub `sandraschi/qgiscraft-mcp` renamed to `sandraschi/qgiscraft` (old URL redirects); local checkout moves to `D:\Dev\repos\qgiscraft`. Crate/binary names unchanged (`qgiscraft-mcp` L2 CLI/MCP, `qgiscraft-app`, `qgiscraft-web`): only the repo container, clone URLs, titles, and `glama.json` were renamed, like `gamecraft` (repo) vs `gamecraft-mcp` (crate).
- Gates re-verified after rename: clippy -D warnings, tests green, fmt clean.

## Unreleased - mapforge MVP (spec -> QL plan -> ingest, depot + forge gate)
- New `map.forge` tool + `forge-from-spec` CLI (12 tools total): MapSpec JSON (title/slug/bbox/1..8 layers) validates offline, dry-run returns deterministic Overpass QL per layer, `--live` executes (cap 100/layer), `--ingest` persists each layer to SQLite. Single content envelope over MCP (no double-wrap), hostile inputs are typed errors.
- New `crates/qgiscraft-core/src/mapforge.rs`: `parse_spec` + `compile_plan` (slug charset, 120-char titles, Bbox fence, duplicate ids, injection via `build_tag_query`), 3 unit tests.
- Depot: `depot/maps/innere-stadt-pharmacies/spec.json` + `depot/maps/innere-stadt-bikeshops/spec.json` (29-hit WORKFLOWS pair), verified by CLI dry-run + stdio probe.
- `xtask forge`: depot presence gate (required keys per spec), wired into `ci`; `parity` now covers 10 commands (added `features.list`, `layer.import`, `processing.buffer`, `map.forge`).
- Gates: 94 tests green (55 core + 16 mcp + 13 app + 8 store + 2 web), clippy -D warnings, fmt clean.

## Unreleased - doppler SPEC + hygiene (bak cleanup, gitignore both patterns)
- New `docs/SPEC-doppler-locate.md`: offline-first `doppler.locate` design (curves + tracks layer -> scored layer, no audio/FFT in core, no live ADS-B in v1, colsto 920s-pair method with sound-travel + terrain note).
- Hygiene: removed 4 stale `*.bak` from 2026-10-25 batch (app/main, core/lib, mcp/main, docs/TOOLS); `.gitignore` now covers both `*.bak` and `*.bak.*` per fleet gate.
- Gates: 87 tests green, clippy -D warnings, fmt clean.

## Unreleased - identify on hover/click, high-contrast dots, POI presets, glossary
- MCP twin for geoprocessing: new `processing.buffer` tool and `processing-buffer` CLI command (11 tools total); forwarded to live app via control channel with real-time canvas refresh (87 tests green).
- Hovering the map shows a name+kind+coords tooltip; clicking selects the layer and pins details; empty click deselects (QGIS Identify behavior).
- Picking lives in core (`point_in_ring`, `dist_to_segment_deg`), topmost-visible-wins, 12px tolerance; covered by unit + app tests.
- Dots: white halo underlay so they read on busy tiles; per-layer colors already differed (verified in render).
- Removed the meaningless "Add demo layer" buttons; Layer menu links to real import, dock has "Add OSM data...".
- OSM download dialog has one-click POI presets (Cafes, Pharmacies, Bike shops, Restaurants, Bars, ATMs, Locksmiths, Bakeries, Supermarkets).
- New `docs/GLOSSARY.md` (bbox, Overpass, tiles, CRS, ODbL...) linked from README + docs index.

## 2026-10-24 - Phase 2.5: worked recipe (bike shops) + basemap hardening
- New `docs/WORKFLOWS.md`: end-to-end "Innere Stadt bike repair shops" recipe (tag choice with `craft=bicycle_repair` zero-hit lesson, 3 integration paths, rendered map `docs/map-bikeshops.png`).
- Hardened basemap selection: raster layers need a *usable* template (`is_usable_template`: http(s) + {z}/{x}/{y}); legacy `xyz:osm` stubs no longer shadow the default with a broken URL. Seed writes full template.
- Gates green: 82 tests, clippy -D warnings, fmt, xtask ci.
- Single projection core: `tiles::{project, unproject, fit_view, recenter, meters_per_pixel, nice_scale_bar, layer_color}` with offline tests; app canvas/preview and web server use it (doubles as the fix for the degrees-vs-world01 fit bug class).
- Canvas chrome: scale bar (nice 1/2/5 m/km), north arrow, per-layer color dots in the Layers dock, live `1:N + bar` readout.
- Overpass retries (3 attempts, 2s/4s backoff) on 502/503/429/timeouts.
- `just dist`: naked-PC zip (release exes + README/INSTALL/CHANGELOG + START-HERE.txt).
- Gates green: 81 tests, clippy -D warnings, fmt, xtask ci.
- `qgiscraft-web` Axum sidecar on 11254 (Track B seed): GET /api/health|layers|features|geocode|overpass|preview.png, CORS open, serves `web/dist` when built.
- Map console (`web/`, Vite+React+Leaflet, dev on 11253 proxied): Leaflet map + live layers sidebar, geocode demo/live, one-click Overpass ingest + fit, server-rendered preview link.
- No new capability: same dispatch + store calls as MCP (duplicated thin glue; unify behind one service layer later - noted in gaps).
- Gates green: 75 tests + `cargo build` web crate + `vite build` clean (console serves at `/`, API verified live: layers, geocode, 585KB tiled preview.png).
- Fixed two real bugs found by looking: async-context panic (blocking reqwest inside handler now runs on `spawn_blocking`) and preview fit in degrees instead of world01 (continent view -> street view).

## 2026-10-24 - Phase 2.2: toolbox wired + buffer
- Processing Toolbox dock is real: search field + 3 runnable algorithms (OSM download, Geocode, Buffer points); dead Buffer/Clip/Dissolve buttons removed.
- New `processing.rs`: great-circle destination + `buffer_features` (circle polygons, closed rings, typed errors), 3 tests incl. C-shape area preservation pattern.
- Vector/Raster/Database/Web/Processing menus fully wired (import/export, XYZ layers + preset gallery, scratch layers, download/geocode dialogs).
- Gates green: 73 tests, clippy -D warnings, fmt, xtask ci.
- Vector: import GeoJSON/CSV via file picker (validated, auto-detected), export selected layer as GeoJSON. New core `import.rs` (parse + export, 6 tests).
- Raster: XYZ Tile Layer dialog (template validated); canvas renders the first visible raster layer, OSM default otherwise.
- Web: XYZ preset gallery (OSM Standard/Humanitarian, Carto Dark, Esri Imagery) - one click swaps the basemap.
- Database: New Scratch Layer dialog (point/line/polygon), QGIS equivalent.
- Processing: OSM download dialog (key/value/use-view, worker thread, auto-ingest+fit) + Geocode-to-layer dialog.
- New `layer.import` command + MCP tool + CLI (10/10). rfd native dialogs.
- Gates green: 70 tests, clippy -D warnings, fmt, xtask ci.
- App serves JSON-lines on 127.0.0.1 (`--control PORT`, `QGISCRAFT_CONTROL_PORT`): 7 methods (project.status, layer.add/list/remove, ui.inspect, map.fit, map.render), error+close on garbage, 4MB cap, 16-conn cap, no auth.
- `mcp --connect PORT` forwards the 4 DB-touching tools to the live app (single writer); network tools stay local.
- `core::control` owns framing/validation/client; app owns execution; live TCP tests (stub executor + garbage-closes-connection).
- `docs/control-protocol.md` mirrors the storytold contract.
- Gates green: 61 tests, clippy -D warnings, fmt, xtask ci.
- No grey on black: full-white body text (`override_text_color`), widget strokes, canvas frame, attribution; near-black surfaces kept.
- Settings menu: Configuration window shows effective endpoints (DB, tiles template, Photon, Overpass) + env override names; new `QGISCRAFT_{TILES,PHOTON,OVERPASS}_URL` overrides in core (offline-tested template expansion).
- Gates green: 56 tests, clippy -D warnings, fmt, xtask ci.

## 2026-10-24 - Phase 1.2: zoom that works + QGIS oracle installed
- Fixed dead Ctrl-wheel zoom: egui routes Ctrl+scroll into `zoom_delta()` and empties the scroll channel by design; now reads the factor path AND plain-wheel (QGIS default) smoothed deltas. Found by reading egui 0.37 wheel_state source, not by guessing.
- QGIS 3.44.15-Solothurn LTR installed side-by-side (`C:\Program Files\QGIS 3.44.15`, `qgis-ltr.bat`).
- Oracle rig: `plan/qgis/` (gitignored, local-only) with `02-ui-ux.md` observation checklist; `docs/ui-parity.md` starter scorecard, honest zero.
- Gates green: 54 tests, clippy -D warnings, fmt, xtask ci.
- Hand-rolled ear clipping in core (`triangulate.rs`, no new deps, panic-free, tested: square/triangle/C-shape area/concave/degenerate).
- Canvas: `Mesh` fill (35% alpha) + outline; preview: half-space scanline fill blended over tiles.
- Fill proven by pixel test (exact blended bytes at view center), not just eyeballing.
- Gates green: 54 tests, clippy -D warnings, fmt, xtask ci.
- Project menu: New (double-click armed wipe + reseed), Refresh, Quit.
- Layer menu: Add demo layer, Remove selected, Zoom to selected, Show/Hide all.
- View menu: Zoom in/out, Fit data, Reset view (Wien z15). F5/Del/Ctrl+Plus/Minus/0 shortcuts.
- Help > About window (version, OSM attribution, workflow hint).
- `clear_all` store fn + test; zoom-to-layer via `fit_view(only=)`.
- Gates green: 48 tests, clippy -D warnings, fmt, xtask ci.
- Overpass `out geom`: ways distill to LineString/Polygon (+centroid); nodes stay points. `element_to_hit` pure + tested.
- Store `geom_json` column (GeoJSON, 7->8 col migration); ingest passes geometry through; points keep None.
- Canvas: per-layer palette (FNV hash, 8 high-contrast colors), line strokes, polygon outlines (no fill yet - concave needs earcut), selected-layer name labels.
- Preview draws the same geometry (DDA lines/rings); first verified render: parks + primary roads over tiles.
- Gates green: 46 tests, clippy -D warnings, fmt, xtask ci.
- XYZ raster tiles (OSM, cache-first disk cache, max 2 fetches/frame, progressive paint-in) under vector points.
- Web Mercator throughout: canvas, fit, zoom (slippy 2..19), status shows z + 1:scale.
- Pull-model BMP preview (no more subpixel grid); OSM attribution on canvas + docs.
- First light with streets: 29 Vienna pharmacies over Innere Stadt tiles, `docs/map-preview.png`.
- Gates green: 39 tests (5 new tile math), clippy -D warnings, fmt, xtask ci.

## 2026-10-24 - Phase 0.7: hygiene batch (assessment findings)
- Env rename `QGISCRRAFT_DB` -> `QGISCRAFT_DB` (was misspelled since 0.1; fixed before anything depended on it).
- `parity-checklist.md` rewritten honestly: toolbars/box-zoom/F6/WMS dialogs unchecked, Overpass+Photon checked, `--smoke` BMP instead of kittest claim.
- `AGENTS.md` section 2 corrected: core deps + live I/O, L2 owns persistence (intentional seam, keeps dispatch tests hermetic).
- `.github/workflows/ci.yml`: Windows fmt+clippy+test+xtask.
- Gates green: 34 tests, clippy -D warnings, fmt, xtask ci, smoke with renamed env.

## 2026-10-24 - Phase 0.6: first map render
- Canvas draws ingested points (cyan, selected layer orange, off-canvas culled).
- Ctrl-wheel zooms to cursor, drag pans, Fit data frames visible layers, F5 refreshes from DB.
- Fit zoom range fixed 0.25..8 -> 0.25..64 with 20% padding (city bboxes no longer render tiny).
- Shared `fit_view` between canvas and headless BMP preview; `--smoke` writes `qgiscraft-preview-<pid>.bmp`.
- First light: 29 live Vienna pharmacies, see `docs/map-preview.png`.
- Gates green: 34 tests (6 app incl. projection/fit/BMP), clippy -D warnings, fmt, xtask ci.
- High-contrast dark visuals (near-black surfaces, bright selection/text).
- Ctrl+wheel zooms the canvas (0.25x-8x); status bar shows live `1:denom (pct%)` + project file name.
- Canvas has a zoom-scaled crosshair anchor + frame so zoom is visible pre-render.
- Gates green: 28 tests, clippy -D warnings, fmt, smoke.

## 2026-10-24 - Phase 0.4: GUI proven + live end-to-end
- `qgiscraft-app --smoke`: headless open/seed/list proof (no window, CI-safe); `just run-app-smoke`.
- Live verified by hand: Photon `Stephansplatz` -> 3 real hits; Overpass `amenity=pharmacy` Innere Stadt -> 29 ingested, read back via `features.list` and `layer.list` (features: 29).
- Gates green: 28 tests, clippy -D warnings, fmt, xtask ci.

## 2026-10-24 - Phase 0.3: ingest + DB-backed app
- Overpass `--ingest` writes live hits into the project DB (`db` param, slug layer id, replace semantics); dry-run + ingest is a typed error.
- New `features.list` tool + CLI (9 tools total); `layer.list` carries `visible` + per-layer feature counts.
- Store: `features` table, `visible` column, `set_visible`/`replace_features`/`list_features`/`feature_counts`, 3->7 col migration path.
- egui app owns the DB file directly: open/seed/counts/add/remove/visible persist; the DB file IS the project (`.qgz` equivalent).
- Tests hermetic via temp DBs: 28 green. Gates green: clippy -D warnings, fmt, xtask ci/layers/parity, stdio probe.

## 2026-10-24 - Phase 0.2: SQLite persistence + Overpass builder
- `--db` plumbing: CLI + MCP layer add/list/remove persist to SQLite (`$QGISCRRAFT_DB` or `./qgiscraft.db`); roundtrip proven via CLI smoke.
- Store 3->5 col migration (geom_type, crs) with duplicate-column-tolerant init; name validation; `resolve_db_path`/`open_at`.
- Overpass: fenced tag builder (quotes/semicolons/control rejected) + dry-run QL + live execute capped at 100 hits.
- Tests hermetic via unique temp DBs (no env mutation): 24 tests green.
- Gates green: clippy -D warnings, fmt, xtask ci/layers/parity, stdio probe.

## 2026-10-24 - Phase 0.1: real project model + Photon live path
- App owns a real `Project` (add/remove/visibility/select, typed log, 50-line cap).
- Store gains `remove_layer` + `default_db_path`/`open_default` (`QGISCRRAFT_DB` override); CLI/MCP->DB wiring deferred to keep tests hermetic.
- Geocode: `geocode.rs` demo default + `photon_search` live (`--live` CLI, `live` MCP param, 12s timeout, fenced parse).
- Gates green: clippy -D warnings, 19 tests, fmt, xtask ci/layers/parity, stdio probe.

## 2026-10-24 - Scaffold
- Pure-Rust ArtCraft workspace created (core/store/mcp/app + xtask).
- QGIS parity target locked: 1:1 clone for muscle memory, no backend cruft.
- Ports 11253/11254 claimed for Track B web parallel (egui native needs zero ports).
- Gates green: clippy -D warnings, 15 tests, fmt, xtask ci/layers/parity, stdio probe initialize/tools-list/tools-call.
