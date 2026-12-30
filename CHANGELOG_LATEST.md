# GISCraft v0.7.1

Small and important: 0.7.0 did not start on every Windows.

- The programs start on a Windows without the Visual C++ runtime. 0.7.0
  stopped with "VCRUNTIME140.dll was not found" on a fresh PC.
- No black console window opens beside the app any more.
- The Linux package contains corrected versions of zbus and zvariant
  (RUSTSEC-2026-0740, RUSTSEC-2026-0741).

Your project and settings stay as they are.

## Install

Download the per-user `giscraft-0.7.1-setup.exe` (no admin rights, adds a
Start Menu entry and an uninstaller) or the plain `.exe` files below.
`SHA256SUMS.txt` lists the checksums. The owner's manual of 0.6.2 is with
that release (PDF and EPUB). The exes are unsigned: Windows SmartScreen may
ask, choose "More info" then "Run anyway".

---

# GISCraft v0.7.0

Your files stay whole, your project stays put, and assistants stay in the
folders you name.

- Offline routes without hunting for files: Directions offers the map data for
  your region and shows the size and the source first.
- A welcome screen that says what is ready and what is missing, and an icon.
- Files with multi-part shapes, real-world CSV files and GISCraft's own exports
  open without losing anything. What cannot be read is named.
- Nothing is overwritten in silence: a second file of the same name becomes
  `name-2`.
- One project for the app, the command line and assistants, wherever you start
  them. A project from before is not moved or changed: the start page offers to
  open it.
- Every exported map carries the OpenStreetMap credit.

**If you use GISCraft with Claude or another assistant:** the server now needs
two folders, `--automation-read-root` and `--automation-write-root`. The
settings in the app show the new setup and copy it. The Claude Desktop bundle
asks for the folders.

**If you use your own Overpass server on this computer:** set
`GISCRAFT_OVERPASS_LOCAL` to its address. It is no longer found by itself.

Details in CHANGELOG.md.

## Install

Download the per-user `giscraft-0.7.0-setup.exe` (no admin rights, adds a
Start Menu entry and an uninstaller) or the plain `.exe` files below.
`SHA256SUMS.txt` lists the checksums. The owner's manual of 0.6.2 is with
that release (PDF and EPUB). The exes are unsigned: Windows SmartScreen may
ask, choose "More info" then "Run anyway".

---

# GisCraft v0.6.3

Current timetables, live delays in Vienna, and two more file formats.

- Departures nearby (Ctrl+Shift+D) shows live delays in Vienna, from the open
  data of Wiener Linien (Data source: City of Vienna, data.wien.gv.at,
  CC BY 4.0). Offline it falls back to timetable times.
- Download a current timetable inside the app: Departures nearby > Timetable.
  Vienna and Tokyo (Toei) are built in.
- A timetable that has ended says so, with the date. Before, the departures
  board was just empty.
- Big timetables open much faster after the first time: a Vienna board took
  1.5 seconds instead of 7.3 in our test.
- GeoPackage (.gpkg): open and export. Excel (.xlsx): open a sheet of points.
- OpenStreetMap extracts: lakes, woods and borders made of several pieces are
  put together into whole areas.

51 tools for agents and the command line, new: `transit.timetables`,
`xlsx.import`, `gpkg.import`, `gpkg.export`. Details in CHANGELOG.md.

## Install

Download the per-user `giscraft-0.6.3-setup.exe` (no admin rights, adds a
Start Menu entry and an uninstaller) or the plain `.exe` files below.
`SHA256SUMS.txt` lists the checksums. The owner's manual of 0.6.2 is with
that release (PDF and EPUB). The exes are unsigned: Windows SmartScreen may
ask, choose "More info" then "Run anyway".

---

# GisCraft v0.6.2

Interactive 3D Vienna Alsergrund on the Start Page, plus faster Kanban filtering.

- **3D Vienna Alsergrund (9. Bezirk) Start Page hero**: pure-Rust perspective
  cityscape with drag-to-orbit camera, gentle idle turntable, Donaukanal,
  Liechtensteinpark, Sigmund-Freud-Park, extruded Gruenderzeit blocks, and 6
  clickable landmarks (Votivkirche twin spires, AKH twin towers, Palais
  Liechtenstein, Volksoper, Servitenkirche copper dome, Franz-Josefs-Bahnhof)
  that jump the 2D map straight to those coordinates.
- **Project Board (Kanban)**: one-click `Project Board (F9)` launch button on
  the Start Page and a live `Filter:` / `Clear` search bar across card titles,
  notes, and linked layers.
- Includes everything from 0.6.1: offline reach areas (`Ctrl+R`), departures
  nearby (`Ctrl+Shift+D`), and fully translated 7-language help. Details in
  CHANGELOG.md.

## Install

Download the per-user `giscraft-0.6.2-setup.exe` (no admin rights, adds a
Start Menu entry and an uninstaller) or the plain `.exe` files below.
`SHA256SUMS.txt` lists the checksums. The exes are unsigned: Windows
SmartScreen may ask, choose "More info" then "Run anyway".

---

# GisCraft v0.6.1

How far can I get, and what leaves next?

- How far can I get (Ctrl+R): colours the area you can reach in 10, 20 or 30
  minutes (or any times you like), on foot, by bike, by car or by train and
  bus. Works offline from an OpenStreetMap extract and a GTFS timetable.
- Departures nearby (Ctrl+Shift+D): a board that counts down to the next
  trains and buses you can still reach on foot. Timetable times, no live
  delays.
- The help is in all seven languages, in plainer words.
- Fixed: areas on the map are filled now, not only outlined.

Both are also there for agents and the command line: `route.reach` and
`transit.departures`. Details in CHANGELOG.md.

## Install

Download the per-user `giscraft-0.6.1-setup.exe` (no admin rights, adds a
Start Menu entry and an uninstaller) or the plain `.exe` files below.
`SHA256SUMS.txt` lists the checksums. The owner's manual of 0.6.0 is with
that release (PDF and EPUB). The exes are unsigned: Windows SmartScreen may
ask, choose "More info" then "Run anyway".

---

# GisCraft v0.6.0

A new start page, skins that look the part, and readable light maps.

- Start page (F2): place search, four large cards (Find places nearby, Get
  directions, Open data, Explore the map), recent projects, and language and
  skin with previews. It replaces the wizard that popped up on first launch
  and can be switched off.
- Skins now shape the cards and panels, not only the colours.
- The toolbox is grouped by what you want to do.
- Light maps: the map credit, scale bar, north arrow, layer lines and labels
  are readable.
- Night map for dark skins, a navigation card with arrival time, and the whole
  interface in seven languages (the help texts are still English).
- Open and save more: GPX export, geotagged photos, offline MBTiles maps, DEM
  hillshade and elevation profiles, print layout export.

0.5.2 was never published; everything in it is included here. Details in
CHANGELOG.md.

## Install

Download the per-user `giscraft-0.6.0-setup.exe` (no admin rights, adds a
Start Menu entry and an uninstaller) or the plain `.exe` files below.
`SHA256SUMS.txt` lists the checksums. The owner's manual is attached as PDF
(print, A5) and EPUB (phone, tablet, e-reader). The exes are unsigned:
Windows SmartScreen may ask, choose "More info" then "Run anyway".

---

# GisCraft v0.5.2

Look, navigation, full 7-language interface, and standalone builds:

- Night map: dark skins invert and compress OpenStreetMap tile brightness while keeping water blue and parks green (View > Map colours: Follow the skin, Light map, or Dark map; saved in setup.json).
- Follow-me navigation card: shows distance/time remaining, estimated arrival clock time, and warning/arrival accent states, with thicker cased route lines colored by skin accent or transit line.
- Skinned docks and toolbox cards: section headers use the skin accent and each processing tool shows its description directly.
- Full 7-language UI on `craft-i18n` (English, German, French, Spanish, Japanese, Korean, Chinese; 492 strings each, saved in setup.json) with automated catalog completeness and literal checks.
- Standalone build fix: `craft-biz` pinned to tag `v0.3.0` instead of a sibling checkout path, with `deny.toml` updated accordingly.

Details in CHANGELOG.md.

## Install

Download the per-user `giscraft-0.5.2-setup.exe` (no admin rights, adds a
Start Menu entry and an uninstaller) or the plain `.exe` files below.
`SHA256SUMS.txt` lists the checksums. The owner's manual is attached as PDF
(print, A5) and EPUB (phone, tablet, e-reader). The exes are unsigned:
Windows SmartScreen may ask, choose "More info" then "Run anyway".

---

# GisCraft v0.5.1

Tokyo transit, second step:

- Train and bus trips walk along streets: with an OSM extract the walks to
  the first stop, between stops and from the last stop follow the walking
  graph and are timed from the real distance, not a straight line.
- Several GTFS timetables at once: separate them with `;` (Toei train plus
  Toei bus, ready for Tokyo Metro or JR feeds). Ids are kept apart per feed
  and walking changes link stops across feeds.

Roppongi Station to Ueno Zoo, Mon 14 Dec 10:00: 41 min (180 m walk, Oedo
line, 596 m walk). Asakusa Station to Tokyo Tower: 36 min. Details in
CHANGELOG.md.

## Install

Download the per-user `giscraft-0.5.1-setup.exe` (no admin rights, adds a
Start Menu entry and an uninstaller) or the plain `.exe` files below.
`SHA256SUMS.txt` lists the checksums. The owner's manual is attached as PDF
(print, A5) and EPUB (phone, tablet, e-reader). The exes are unsigned:
Windows SmartScreen may ask, choose "More info" then "Run anyway".

---

# GisCraft v0.5.0

Changes since v0.4.0:

- docs(todo): park rayshader 1.0 spatial context and hillshade ideas
- docs(agents): commit messages need a body, co-author and Agent/Model/Surface
- feat(board): civilian starter templates, pin map feature to board, and trio ecosystem doc
- feat(app): hidable sidebars (F7/F8), View > Panels, locale greeting, and CI gate fixes
- docs(booklet): add studio screenshots, DesignCraft A5 PDF + EPUB 3 manual and vendored builder
- feat: public transport trips from GTFS (Toei first), ranked place lookup
- feat(app): follow me with route progress; docs without machine paths
- feat(routing): bike and car profiles, one-way streets, traffic signals
- feat: offline walking directions and device position

## Install

Download the per-user `giscraft-0.5.0-setup.exe` (no admin rights, adds a
Start Menu entry and an uninstaller) or the plain `.exe` files below.
`SHA256SUMS.txt` lists the checksums. The owner's manual is attached as PDF
(print, A5) and EPUB (phone, tablet, e-reader). The exes are unsigned:
Windows SmartScreen may ask, choose "More info" then "Run anyway".

---

_Previous release notes, kept for reference (full history in CHANGELOG.md):_

# giscraft 0.4.0 (2026-12-05, alpha)

The GIS core grows up: coordinate systems, GPS tracks, real overlay operations and offline OSM
extracts. Same downloads as 0.3.0: plain executables, a per-user setup.exe, the MCP bundle (.mcpb)
and SHA256SUMS; the portable zip is an extra.

## Highlights

- Coordinate systems: import GeoJSON or CSV in any EPSG system (for example Austria's GK East,
  EPSG:31256) and export a layer in another one. Pure Rust (proj4rs), no PROJ or GDAL install.
- GPX and KML: tracks, waypoints, routes and placemarks with their attributes; drop the file on the
  window or use Layer > Add Layer from File.
- Buffer now works on lines and polygons (in metres), plus clip and dissolve.
- Offline OSM: Layer > Import OSM Extract reads tagged features straight from a Geofabrik `.osm.pbf`
  file, no Overpass needed.
- Faster big layers: an R-tree draws and picks only what is in view.
- 34 MCP tools with CLI twins (new: `layer.export`, `crs.transform`, `processing.clip`,
  `processing.dissolve`, `osm.pbf_import`).

## Known limits

- OSM relations (multipolygons, routes) are not assembled from PBF extracts yet.
- Data in one projected system mislabelled as another is not detected (proj wraps longitudes).

## All changes

- Spatial index (rstar R-tree): the map canvas draws and picks only what is in view, nearest joins use a nearest-neighbour tree on the unit sphere (great-circle correct). Nearest join limit is now 200,000 features per side instead of a pair cap.
- Coordinate systems (proj4rs + crs-definitions, pure Rust): import GeoJSON or CSV in any EPSG system (`crs` on `layer.import`, `--crs` on the CLI, a CRS field in the import dialog; a GeoJSON `crs` member is honoured), export a layer in another system (`layer.export`, Vector > Export Layer in another CRS), transform points (`crs.transform`). Checked against MGI / Austria GK East (EPSG:31256): Stephansdom at 3098.2, 341086.5. A projected CSV without a CRS is refused with a hint to give the EPSG code. proj wraps longitudes, so data in one projected system labelled as another is not detected.
- GPX and KML import (gpx, kml crates): waypoints with elevation, time and description; one line per track segment with point count, elevation range, start and end; routes; KML placemarks with folders, MultiGeometry parts, polygon outer rings and ExtendedData. Layer > Add Layer from File takes all four formats, and GPX/KML files can be dropped on the window.
- Buffer lines and polygons in metres (geo 0.34, computed in the UTM zone of the data), negative distances shrink polygons; points still become geodesic circles. New: clip a layer by another layer's polygons (lines cut, polygons intersected, points kept or dropped; invert keeps the outside) and dissolve polygons into one area or one per attribute value. Attributes are carried to every output part. MCP `processing.clip`, `processing.dissolve` with CLI twins; Vector menu and toolbox entries.
- Offline OSM import from a local `.osm.pbf` extract (osmpbf): tag filter (`amenity=pharmacy,shop`), optional bbox, nodes plus ways (closed ways become polygons unless they are highways or barriers), feature cap. MCP `osm.pbf_import`, CLI `osm-pbf-import`, Layer > Import OSM Extract, or drop a `.pbf` on the window. Relations (multipolygons) are not assembled yet. The Geofabrik Liechtenstein extract: 17,914 buildings and pharmacies in about 2 s.
- Fixed: `layer.import` through MCP dropped CSV attribute columns (the core hit list carried no props).
- Image snapshot tests (egui_kittest + wgpu) for the menu bar, the map canvas and the Clip dialog; skipped with a log line where no adapter exists. The harness's accessibility check caught an unlabelled combo box in the new Clip dialog.
- 34 MCP tools plus `giscraft_skill_read` (new: `layer.export`, `crs.transform`, `processing.clip`, `processing.dissolve`, `osm.pbf_import`).

Notes of earlier releases: docs/releases/ (0.3.0) and CHANGELOG.md.
