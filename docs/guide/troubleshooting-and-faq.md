# Troubleshooting, CRS safety and shortcuts

## Common pitfalls and hard safety limits

### Imported points fail validation or appear at Null Island `(0, 0)`
GISCraft stores all coordinates in **WGS84 (`EPSG:4326`)** degrees and rejects `NaN`, `|lat| > 90` or `|lng| > 180`. If your GeoJSON or CSV uses a projected CRS (such as Web Mercator `EPSG:3857` or UTM meters), reproject it to `EPSG:4326` first (for example with `ogr2ogr -f GeoJSON -t_srs EPSG:4326 out.geojson in.shp`).

### `lat, lng` vs. `[lng, lat]` coordinate order
- `Ctrl+G` and GPS readouts use **`lat, lng`** (Vienna: `48.2082, 16.3738`).
- GeoJSON and WKT (`POINT(16.3738 48.2082)`) use **`[lng, lat]`**.
- CSV import reads column header names (`lat`/`y` and `lng`/`lon`/`x`), and `Ctrl+G` accepts explicit hemisphere suffixes (`48.2082N, 16.3738E`).

### Hard memory and query caps
- Imported data files: max **50,000** features/rows per file
- Spatial grids: max **10,000** cells
- Nearest-neighbor layers: max **200,000** features per layer
- Geodesic lines: max **20,000 km**
- Live Overpass queries: max **100** elements per query

### ODbL attribution and single-writer SQLite
- OpenStreetMap tiles and data are licensed under **ODbL** (`(c) OpenStreetMap contributors`).
- Use `--control PORT` + `--connect PORT` whenever an AI agent or CLI modifies the same `giscraft.db` open in the GUI.

---

## Keyboard and mouse shortcuts

| Shortcut | Action |
| :--- | :--- |
| `F2` | Open Start Page / Welcome Screen |
| `F3` | Find places (26 categories, nearest first) |
| `Ctrl + G` | Go to place or `lat, lng` coordinates |
| `Ctrl + D` | Offline Directions (foot, bike, car, transit) |
| `Ctrl + R` | Reachable area (isochrone, 1-120 min) |
| `Ctrl + Shift + D` | Departures nearby (GTFS timetable) |
| `Ctrl + L` / `Ctrl + Shift + L` | Locate Me / Follow Me |
| `Ctrl + E` | Export map picture (PNG) |
| `Ctrl + 0` / `Ctrl + =` / `Ctrl + -` | Fit data / Zoom in / Zoom out |
| `F5` / `F6` / `F7` / `F8` / `F9` | Refresh / Attribute Table / Layers / Styling / Project Board |
| `Ctrl + K` / `Ctrl + J` / `F1` | Command Palette / AI Chat Dock / Keyboard Shortcuts |
| `Ctrl + Mouse Wheel` | Scale the whole window |
