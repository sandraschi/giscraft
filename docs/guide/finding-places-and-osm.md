# Finding places and querying OpenStreetMap

## Plain-language place search (`F3`)

Press `F3` to pick from 26 everyday categories (pharmacies, cafes, playgrounds, public toilets and more). GISCraft queries the visible map area, plots the hits as a reusable project layer, and lists them nearest first.

## Geocoding (`Ctrl+G`)

- **Offline table**: 15 major world cities resolve instantaneously with zero network traffic.
- **Live Photon**: searches full addresses, neighborhoods and landmarks worldwide (`geocode.search --live`).

## Fenced Overpass queries (`Processing -> Download OSM features...`)

For custom OpenStreetMap tag queries (such as `amenity=pharmacy` or `shop=bicycle`):
- GISCraft validates tag keys and values against Overpass QL injection, defaults to **dry-run QL preview** so you can inspect the query first, and caps live queries at **100 elements** with automatic retry on `429`/`502`/`503`.
- Results ingest directly into `giscraft.db` as points, lines or polygons.

## Project Board (`F9`) and AI Spatial Advisor (`Ctrl+J`)

- **Project Board (`F9`)**: manage map tasks as Kanban cards stored inside `giscraft.db` and linked directly to layers (shared with `task.*` MCP tools).
- **AI Spatial Advisor (`Ctrl+J`)**: local Ollama chat dock (unless you configure another service) with confirmation gates before any mutating spatial tool runs.
