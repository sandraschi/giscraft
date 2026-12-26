# Tool Reference (51 MCP tools including `giscraft_skill_read`, matching CLI)

`mcp --connect PORT` drives the running app (`giscraft -- --control PORT`)
for the DB-touching tools, so there is a single writer. See
[control-protocol.md](control-protocol.md). Without `--connect` everything
runs headless against the project DB file.

Every command is also a CLI subcommand (`--json` for agents). MCP transport:
stdio, MCP 2026-07-28, `initialize` / `tools/list` / `tools/call` / `ping`.

| Tool | Required | Optional | What |
|---|---|---|---|
| `status` | - | - | App mode, command list, agent contract |
| `project.status` | - | - | Project CRS + layer count |
| `layer.add` | `id`, `name` | `source`, `geom_type`, `crs`, `visible`, `db` | Add (upsert) a layer, persists to SQLite |
| `layer.list` | - | `db` | Layers in draw order + `visible` + per-layer feature counts |
| `layer.import` | `path` | `format` (auto\|geojson\|csv\|gpx\|kml), `crs` (e.g. EPSG:31256; GeoJSON and CSV), `layer_id`, `db` | GeoJSON/CSV file -> layer (auto-detected, validated, ingested) |
| `layer.export` | `id`, `path` (.geojson/.json) | `crs` (target EPSG, def WGS84), `db` | Write a layer as GeoJSON with attributes; a non-WGS84 target adds a `crs` member |
| `crs.transform` | `from`, `to`, `points` ([[x, y], ...]) | - | Transform coordinates between EPSG systems (geographic in degrees, x = longitude) |
| `osm.pbf_import` | `path`, `filter` (key or key=value, comma = or) | `south/west/north/east`, `ways` (def true), `max_features` (def 100000), `layer_id`, `db` | Offline import from a local .osm.pbf extract; closed ways become polygons unless linear; relations not assembled |
| `position.get` | - | `timeout_s` (def 15) | Device position from the OS location service (Windows: GPS, Wi-Fi, cell or IP): lng, lat, accuracy_m, source |
| `route.walk` | `to` (place, `lat, lng` or `here`) | `from` (def `here`), `here` (`lat, lng`), `pbf` (def `$GISCRAFT_ROUTING_PBF`), `layer_id` (def `route`), `full`, `db` | Offline walking route on an .osm.pbf extract (the area around the trip is prepared, cached as `<extract>.walk.graph` and reused while it covers later trips; `full` prepares the whole extract); stores line, start and destination; returns minutes and meters |
| `route.plan` | `mode` (walk, bike, car), `to` | same as `route.walk` | Route by mode: bikes 15 km/h (one-way streets unless signed for bikes, no footways unless allowed), cars by road type or signed limit (one-way streets, roundabouts); own cache per mode (`<extract>.<mode>.graph`) |
| `route.transit` | `to` | `from` (def `here`), `here`, `gtfs` (def `$GISCRAFT_TRANSIT_GTFS`; several separated by `;`), `pbf` (def `$GISCRAFT_ROUTING_PBF`; walks along streets), `depart` (`HH:MM`), `date` (`YYYY-MM-DD`; both default to now in the feed's time zone), `layer_id`, `db` | Public transport trip from one or more GTFS timetables (RAPTOR): walk, ride, change, walk, the walks along streets when an extract is given; returns the legs with lines, stops and times |
| `route.reach` | - | `from` (def `here`), `here`, `minutes` (`20` or `10,20,30`; 1 to 120, at most 6; def `10,20,30`), `mode` (walk, bike, car, transit; def walk), `pbf` (def `$GISCRAFT_ROUTING_PBF`; optional for transit), `gtfs` (def `$GISCRAFT_TRANSIT_GTFS`), `depart`, `date`, `layer_id` (def `reach`), `db` | Areas reachable within the times, as nested polygons with their size in km2; `cut_off` is true when the prepared map area ended first |
| `transit.departures` | - | `near` (def `here`), `here`, `gtfs` (def `$GISCRAFT_TRANSIT_GTFS`), `at` (`HH:MM`), `date`, `radius_m` (10 to 5000, def 500), `limit` (def 20), `live` (def true) | Next departures from stops nearby: time, line, direction, stop, walking minutes and whether it can still be reached. Asked for now, stops in Vienna get live times (`delay_s`; null: timetable time). `warning` tells when the timetable has ended |
| `transit.timetables` | - | `id` | Without `id`: public timetable sources (built in, plus those of gtfs-mcp when it runs on this computer; `$GISCRAFT_GTFS_MCP_URL`). With `id`: downloads the current one into the data folder and returns its path and first and last day |
| `layer.remove` | `id` | `db` | Remove a layer and its features |
| `geocode.search` | `query` | `limit` 1..50, `live` | Finds one of 15 large cities offline; with `live` any place or address (Photon) |
| `overpass.query` | `key`, `value` | `south/west/north/east`, `live`, `ingest`, `db` | Fenced tag builder; dry-run QL by default; `live` executes (cap 100); `ingest` writes hits to DB (requires `live`) |
| `features.list` | - | `layer_id`, `db` | Ingested point features (cap 500), GeoJSON in `geom_json` |
| `processing.buffer` | `layer_id` | `distance` (meters, def 200; negative shrinks polygons), `segments` (8..256, points), `output_layer`, `db` | Buffer a layer: points become great-circle circles, lines and polygons are buffered in meters (UTM zone of the data); attributes kept; persists to DB |
| `processing.clip` | `layer_id`, `clip_layer` | `invert`, `output_layer`, `db` | Clip a layer by another layer's polygons (lines cut, polygons intersected, points kept or dropped); attributes kept |
| `processing.dissolve` | `layer_id` | `by_field`, `output_layer`, `db` | Merge polygons into one area, or one per attribute value (props: value and feature count) |
| `map.forge` | `path` | `live`, `ingest`, `db` | MapSpec JSON file -> offline QL plan per layer; `live` executes (cap 100/layer); `ingest` writes live hits to DB (requires `live`) |
| `wkt.show` | `wkt` | `layer_id`, `db` | WKT string (POINT/LINESTRING/POLYGON + MULTI, 2D only) as a layer; persists to DB |
| `processing.grid` | `south`, `west`, `north`, `east` | `cell_size` (meters, def 500), `hex`, `output_layer`, `db` | Rect or hex grid over a bbox (cap 10k cells); persists to DB |
| `processing.nearest` | `source_layer`, `target_layer` | `output_layer`, `db` | Hub lines from each source feature to its closest target feature; persists to DB |
| `processing.geodesic` | `shape`, `lng`, `lat` | `radius_m` (circle), `major_m`/`minor_m`/`bearing_deg` (ellipse), `lng2`/`lat2` (line), `segments`, `output_layer`, `db` | True-distance circle/ellipse/line at a center point; persists to DB |
| `layer.color` | `id` | `color` (#rrggbb, empty clears to palette), `db` | Set a layer's display color; persists to DB |
| `doppler.locate` | `path` | `south`/`west`/`north`/`east` (required with path), `step_deg`, `top_n`, `terrain_m`, `output_layer`, `db` | Rank grid candidates by matching Doppler curves to ADS-B tracks; persists top hits to DB |
| `export.png` | - | `path` (.png, def temp dir), `width`/`height` (64..4096, def 1280x860), `tiles` (def true), `layer`, `db` | Render the visible layers (points, lines, polygons in layer colours) over the basemap to a PNG, fitted to the data; reports features/tiles drawn and failed tiles |
| `places.categories` | - | - | The 26 everyday place categories (group, label, OSM tag) used by Find places |
| `places.find` | `category` | `lat`+`lng` (+`radius_m` 50..5000, def 800) or `south/west/north/east`, `ingest` (def true), `db` | Live Overpass search for one category, nearest first (top 20 listed, cap 100); `ingest` writes layer `places-<value>` named in plain words |
| `layer.visible` | `id` (or `all`), `visible` | `db` | Show or hide a layer (or every layer); unknown id is an error |
| `layer.style` | `id` | `point_radius` (1..20 px), `line_width` (0.5..12 px), `opacity` (0.05..1), `classify_mode` (single, categorized, graduated), `classify_field`, `classes` (2..9, def 5), `method` (equal_interval, quantile), `reset`, `db` | Point size, line width, opacity and colour by attribute; only what is given changes; out-of-range is an error, never clamped. Returns the style before and after, the classification and its legend (label, colour, count; features without the field are counted as "(no value)"). `reset` also clears the classification |
| `setup.show` | - | - | The saved first-run setup (`setup.json`), its path and the effective env plan |
| `setup.check` | - | - | Live probes: Photon, tile server and each Overpass candidate (pinned URL or the mirror chain), with `overpass_usable` |
| `setup.set` | - | `project_db`, `home` (`lat, lng`), `home_zoom` | Change the saved setup; empty string clears a field; used from the next launch. The search servers can only be changed by the user, in the app or with `setup-set` |
| `task.list` | - | `column`, `db` | Project board cards (columns ideas, todo, doing, review, done) in board order |
| `task.add` | `title` | `column` (def todo), `note`, `layer`, `db` | Add a card; `layer` links it to an existing layer id |
| `task.move` | `id`, `column` | `db` | Move a card to the end of another column |
| `task.remove` | `id` | `db` | Remove a card; an unknown id is an error |
| `project.context` | - | `crs`, `south`, `west`, `north`, `east`, `clear`, `db` | Read, set, or clear the project's saved spatial context (default CRS and active bbox inherited by overpass.query when bbox is omitted) |
| `photos.import` | `path` | `layer_id`, `db` | Scan a JPEG file or folder for EXIF GPS coordinates (plus altitude, compass heading, timestamp, camera) and persist geotagged photos as a point layer |
| `mbtiles.add` | `path` | `layer_id`, `db` | Inspect an offline MBTiles (.mbtiles) raster archive and add it as a visible basemap layer (source xyz:mbtiles://...) |
| `processing.hillshade` | `dem` | `output`, `azimuth`, `altitude`, `z_factor`, `haze` | Render an Esri ASCII Grid (.asc) DEM to a 2D Horn hillshade + exponential valley-haze RGBA PNG |
| `processing.profile` | `dem` | `output`, `x0`, `y0`, `x1`, `y1`, `samples`, `title` | Sample an elevation profile across an Esri ASCII (.asc) DEM transect (gain/loss/min/max) and optionally render a dark-slate alpine PNG chart |
| `export.gpx` | `id`, `path` | `db` | Export a stored layer to GPX 1.1 XML (.gpx waypoints and tracks, WGS84) |
| `giscraft_skill_read` | `name` | - | Read a bundled GisCraft domain skill (SKILL.md) by name |

The board lives in the `tasks` table of the project DB; the app's Project Board (F9) changes the same rows. CLI: `task-list [--column]`, `task-add --title [--column --note --layer]`, `task-move --id --column`, `task-remove --id`.

CLI equivalents: `status`, `project-status`, `layer-add`, `layer-list`, `layer-import`,
`layer-remove`, `geocode-search [--live]`, `overpass-query [--live] [--ingest] [--db]`,
`features-list`, `processing-buffer`, `processing-clip --layer-id --clip-layer [--invert]`, `processing-dissolve --layer-id [--by-field]`, `layer-export --id --path [--crs]`, `crs-transform --from --to --points "x,y;x,y"`, `position-get`, `route-transit --to [--from] [--gtfs] [--depart HH:MM] [--date]`, `route-reach [--from] [--minutes 10,20,30] [--mode walk|bike|car|transit] [--pbf] [--gtfs] [--depart HH:MM]`, `transit-departures [--near] [--gtfs] [--at HH:MM] [--radius-m] [--limit] [--no-live]`, `transit-timetables [--id vienna]`, `route-walk --to [--from] [--here "lat, lng"] [--pbf] [--mode walk|bike|car]` (alias `route-plan`), `osm-pbf-import --path --filter [--south --west --north --east] [--nodes-only]`, `processing-grid --south --west --north --east [--cell-size] [--hex]`, `processing-nearest --source-layer --target-layer`, `processing-geodesic --shape circle --lng --lat --radius_m`, `layer-color --id --color`, `doppler-locate --path --south --west --north --east`, `forge-from-spec --path SPEC [--live] [--ingest] [--db]`, `wkt-show --wkt GEOM [--layer-id] [--db]`, `export-png [--path] [--width] [--height] [--no-tiles] [--layer]`, `places-categories`, `places-find --category pharmacy (--near "48.22, 16.35" [--radius-m] | --south --west --north --east) [--no-ingest]`, `layer-visible --id ID|all [--hide]`, `layer-style --id ID [--point-radius] [--line-width] [--opacity] [--classify categorized|graduated|single --field F [--classes N] [--method quantile]] [--reset]`, `setup-show`, `setup-check`, `setup-set [--project-db --overpass-url --photon-url --home --home-zoom]`, plus `mcp` (serve, `--connect` for the live app). Per-command `--db` overrides
`$GISCRAFT_DB`, else the standard project of the app. Forge depot `depot/maps/*/spec.json` checked by `cargo run -p xtask -- forge`.

Hostile input (empty ids, injection in tag keys, out-of-range limits/bbox)
returns typed `invalid input` errors - never a panic, never silent.

## The folders an agent may use

`giscraft-mcp mcp` does not start without `--automation-read-root DIR` and
`--automation-write-root DIR`. Both may be repeated, and every folder must exist.
The command line (`giscraft-mcp layer-list` and so on) is run by you and has no such limit.

- Files are read only inside a read or a write folder, and written only inside a write
  folder. `..` and links are resolved first. Network paths, device names, hidden streams,
  drive-relative paths (`C:map.csv`) and files with a second name (hard links) are refused.
- A relative path is resolved in the first write folder. Pictures without a `path` or
  `output` go there too, under a new name.
- A project file (`db`, `GISCRAFT_DB`, or the one chosen in the setup) must lie in a write
  folder; an extract or timetable named by `GISCRAFT_ROUTING_PBF` or `GISCRAFT_TRANSIT_GTFS`
  in a read folder.
- GISCraft's own data folder needs no permission: the standard project, the saved setup,
  map tile and routing caches, and timetables the tool downloaded.
- With `--connect`, the project open in the app must be the standard one or lie in a write
  folder. The app is asked before each call.
- Not covered: hard links among the files of a folder that is read as a whole
  (`photos.import`, an unpacked timetable), and a folder swapped between check and opening.
