# Working headless (CLI, MCP and live GUI bridge)

`giscraft` (GUI), `giscraft-mcp` (CLI) and `giscraft-mcp mcp` (MCP server) all share one command bus and the same SQLite project database (`giscraft.db`).

## Command-line workflows (`giscraft-mcp --json`)

```powershell
# Inspect project status and layers
giscraft-mcp project-status --json
giscraft-mcp layer-list --json

# Geocode offline (15 cities) or live via Photon
giscraft-mcp geocode-search --query "Vienna" --json
giscraft-mcp geocode-search --query "Praterstern Vienna" --live --json

# Dry-run Overpass QL first, then ingest live
giscraft-mcp overpass-query --key amenity --value pharmacy --south 48.20 --west 16.36 --north 48.22 --east 16.39 --json
giscraft-mcp overpass-query --key amenity --value pharmacy --south 48.20 --west 16.36 --north 48.22 --east 16.39 --live --ingest --json

# Buffer, hex grid, style and export GeoPackage
giscraft-mcp processing-buffer --layer-id osm-amenity-pharmacy --distance 250 --segments 32 --output-layer pharmacy-250m --json
giscraft-mcp layer-color --id pharmacy-250m --color "#e11d48" --json
giscraft-mcp gpkg-export --output export.gpkg
```

Pass `--db PATH` or set `$GISCRAFT_DB` to target a different project file.

## Folder-locked MCP server (51 tools) & Live GUI Bridge

Launch the MCP `stdio` server with explicit read and write roots (it refuses to start without both):

```powershell
giscraft-mcp mcp --automation-read-root D:\MapIn --automation-write-root D:\MapOut
```

**Single-writer live sync:** never write to `giscraft.db` from a headless CLI/MCP process while the desktop GUI has the same file open. Instead, launch the desktop app with `giscraft --control 19250` and add `--connect 19250` to `giscraft-mcp` so every tool call updates the live map canvas safely over `127.0.0.1`. Full tool list: [docs/TOOLS.md](../TOOLS.md).
