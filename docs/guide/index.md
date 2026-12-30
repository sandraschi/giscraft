# GISCraft User Guide

Welcome to GISCraft, a pure-Rust desktop map workbench for everyday spatial questions. Find nearby places, plan offline walking/cycling/driving/transit routes, compute 20-minute reach areas, style and analyze map layers, and export GeoJSON, GPX, GeoPackage or PNG maps - with no account and no API key.

![GISCraft night map with cafe layer, layers dock and styling toolbox](../screenshots/02_vienna_map_preview.png)

## Start here

1. [Getting started](getting-started.md): install GISCraft, open the Start Page (`F2`), find your first places (`F3`), style a layer and export a map.
2. [Finding places and querying OpenStreetMap](finding-places-and-osm.md): 26 plain-language place categories, Photon geocoding, fenced Overpass queries, attribute tables and the Project Board (`F9`).

## Routing, layers and analysis

3. [Offline directions, reach areas and transit departures](routes-reach-and-transit.md): Geofabrik `.osm.pbf` regions, walking/cycling/driving routes (`Ctrl+D`), isochrone reach areas (`Ctrl+R`), GTFS transit timetables (`Ctrl+Shift+D`) and Locate/Follow Me.
4. [Layers, spatial analysis and file formats](layers-analysis-and-formats.md): geodesic buffers, hex/square grids, nearest-neighbor hubs, hillshade/elevation profiles, Doppler localization, supported formats and PNG map exports.

## Automation and help

5. [Working headless (CLI, MCP and live GUI bridge)](working-headless.md): `giscraft-mcp` JSON subcommands, folder-locked 51-tool MCP server and `--control` / `--connect` live canvas syncing.
6. [Troubleshooting, CRS safety and shortcuts](troubleshooting-and-faq.md): `EPSG:4326` vs. projected CRS, `lat, lng` vs. `[lng, lat]`, hard safety caps, ODbL attribution and keyboard shortcuts.

## About this guide

- Every chapter here focuses on practical user tasks. Technical architecture, glossaries and full tool schemas stay in `docs/` (including [docs/TOOLS.md](../TOOLS.md) and [docs/GLOSSARY.md](../GLOSSARY.md)).
- The same chapters also build the offline PDF and EPUB 3 Owner's Manual in `docs/booklet/`.
