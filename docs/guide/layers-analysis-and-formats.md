# Layers, spatial analysis and file formats

GISCraft runs pure-Rust vector processing and geodesy with zero GDAL, PROJ or GEOS dependencies.

![GISCraft map in Daylight skin with German interface](../screenshots/03_map_light_german.png)

## Built-in spatial processing tools

- **Buffers (`processing.buffer`)**: geodesic buffers around points, lines or polygons (distance in meters; negative values shrink polygons; `8..=256` segments).
- **Spatial grids (`processing.grid`)**: rectangular or pointy-top hexagonal (`hex: true`) grids over a bounding box (up to `10,000` cells).
- **Nearest neighbor (`processing.nearest`)**: connects each source feature to its closest target feature with hub linestrings (up to `200,000` features per layer).
- **Geodesic geometry (`processing.geodesic`)**: true-distance circles, ellipses (major/minor axes + bearing) and great-circle lines (up to `20,000 km`).
- **Terrain & WKT**: hillshade and elevation profiles from Esri ASCII grids, plus 2D WKT (`POINT`, `LINESTRING`, `POLYGON`, `MULTI*`) parsing via `wkt.show`.
- **Doppler emitter localization (`doppler.locate`)**: matches measured Doppler shift curves against ADS-B aircraft or satellite tracks to rank candidate emitter locations.

## Supported file formats

Drop files directly onto the GISCraft window or open them from the Start Page:

| Format | Open | Save |
| :--- | :--- | :--- |
| GeoJSON | Yes | Yes |
| GPX | Yes | Yes |
| GeoPackage (`.gpkg`) | Yes | Yes |
| CSV, KML, Excel (`.xlsx`) | Yes | No |
| Geotagged photos (JPEG) | Yes | No |
| Offline MBTiles, `.osm.pbf` extracts | Yes | No |
| Map picture (PNG with title, legend, scale bar) | No | Yes (`Ctrl+E`) |
| Shapefile (`.shp`), GeoTIFF | No | No (convert to GeoJSON / `.gpkg` first) |

## Privacy and network boundaries

Map tiles, Photon place searches and Overpass queries contact public servers. Region extracts and GTFS timetables only download when you press **Download**. Your layers, projects and Project Board cards stay in `giscraft.db` on your computer.
