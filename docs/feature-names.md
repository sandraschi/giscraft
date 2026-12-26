# Feature Names & Trademark Audit (RFC-0029)

All user-facing feature names, menus, tooltips, and primary product descriptions in GISCraft use generic descriptive GIS terminology rather than third-party product trademarks.

## Audit Summary (2026-11-21)

- Removed third-party GIS brand names from:
  - `README.md` pitch and clean-room summary
  - `crates/giscraft/src/main.rs` About dialog
  - `crates/giscraft/src/help_view.rs` Help / Get Started / Licensing views
  - `crates/giscraft-mcp/src/main.rs` CLI `about` string
  - `crates/giscraft/Cargo.toml` package description

## Factual Interoperability Statements (Permitted)

- File formats and open standards: GeoJSON, GeoPackage (`.gpkg`), GPX, KML, MBTiles, OpenStreetMap Overpass QL, Komoot Photon geocoding, XYZ slippy tiles.

## Second pass (2026-12-26, for 0.7.0)

The first pass had missed several places. The name of another desktop GIS is now
also gone from `HELP.md`, the repository part of `AGENTS.md`, `glama.json`,
`llms.txt`, `llms-full.txt`, `INSTALL.md`, the pitch and status in `README.md`,
the Claude Desktop bundle (`mcpb/manifest.json`) and code comments. No menu,
tooltip, help page or tool description of the app names it.

It is still named where the page is about it: `docs/WRAPPEE.md`,
`docs/target-app-parity.md`, `docs/ui-parity.md`, `docs/plugins.md`,
`docs/GLOSSARY.md`, planning and assessment pages, older changelog entries, and
in the README the links to those pages and the licence note.
