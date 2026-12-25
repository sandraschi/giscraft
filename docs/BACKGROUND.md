# Background notes

Moved here from the README on 2026-12-25, unchanged, so that the README can stay short. The numbers are from the day they were written; [CHANGELOG.md](../CHANGELOG.md) has the current state.

## Earlier one-line description

Pure-Rust desktop GIS workbench: clean-room spatial core with CLI + MCP first, SQLite project storage, and zero legacy runtime dependencies.

SQLite project file *is* the project (our `.qgz`).

## Status - does today / next week / non-goals

**Does today:** 5 crates + xtask; 25 docs files; 133 test fns; justfile;
clone-shell GUI (QGIS muscle memory) + headless MCP/CLI (51 tools);
`--smoke` BMP map preview; keyless Photon/Overpass, offline city table.

**Next week:** 3 democraft recipes (geocode-layer, overpass-fenced,
render-preview); travelcraft boundary paragraph; live-service
version/rate pinning.

**Non-goals:** not full QGIS parity (shell only, on purpose); web track
reserved, not built.

## Corrected claims

- The README listed Shapefile and `.qgz` metadata among the supported formats. The app reads neither.
- It said there was no installer and no `.mcpb`. Both have shipped since 0.3.0.
