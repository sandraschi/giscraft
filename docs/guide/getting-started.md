# Getting started

This chapter takes you from installing GISCraft to running your first map search, styling a layer and exporting a map picture in five minutes.

## Install GISCraft

- **Windows 10 / 11 (recommended)**: download and run `giscraft-0.7.1-setup.exe` from GitHub Releases (no administrator rights needed; if SmartScreen prompts for an unsigned installer, choose **More info -> Run anyway**).
- **Other downloads**: the release page also offers plain `.exe` files, a portable `.zip`, a Claude Desktop `.mcpb` bundle, `SHA256SUMS.txt`, and CI-built Linux (x64) / Apple Silicon macOS binaries.
- **No accounts or API keys**: Photon geocoding, Overpass queries and OSM XYZ basemap tiles work out of the box.

## Your first 5 minutes on the map

![GISCraft Start Page with place search and starter cards](../screenshots/01_giscraft_studio.png)

1. **Launch GISCraft**: the **Start Page (`F2`)** opens with place search, starter cards, readiness checks, recent projects, 7 languages and 11 light/dark skins (`Esc` or **Go to the map** closes it).
2. **Jump to a place**: type a city or address and press **Go**, or press `Ctrl+G` (`View -> Go to place...`) to search or enter coordinates as `lat, lng` (for example `48.2082, 16.3738`).
3. **Find places (`F3`)**: press `F3` and pick **Pharmacies**, **Playgrounds**, **Public toilets** or any of 26 plain-language categories. Results appear on the map and in a nearest-first list.
4. **Style and inspect**: click a layer in the left dock (`F7`) to change its color and size on the right (`F8`), or press `F6` to open the **Attribute Table** (clicking a row highlights that feature on the map).
5. **Export**: press `Ctrl+E` to save a PNG map picture (with title, legend, scale bar and `(c) OpenStreetMap contributors`), or use **Vector -> Export Layer as GeoJSON...** / **GPX...**.

Your project saves automatically to `%LOCALAPPDATA%\giscraft\projects\giscraft.db` on Windows.
