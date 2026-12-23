# Build Log - giscraft

## 2026-12-23 - v0.6.2 (Windows x64 NSIS + Plain Exes + MCPB)

- **Commit**: `ad10371` (`release: bump version to 0.6.2`, following `5bf63f2` 3D Vienna Alsergrund Start Page hero + Kanban filter)
- **Pipeline**: `scripts/release.ps1 -SkipGates` (after full green gate run: `cargo fmt --check`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`, `cargo test --workspace` 320 passed / 0 failed / 1 ignored, `xtask layers/assets/parity/forge`, `cargo deny --offline check`)
- **Smoke tests**: `giscraft.exe`, `giscraft-mcp.exe` CLI, and MCP `initialize` all passed.
- **Artifacts** (`dist/`):
  - `giscraft.exe` (40.2 MB)
  - `giscraft-mcp.exe` (23.2 MB)
  - `giscraft-0.6.2-setup.exe` (14.8 MB, NSIS per-user installer)
  - `giscraft-0.6.2-windows-x64-portable.zip` (launcher zip extra)
  - `giscraft-v0.6.2.mcpb` (7.3 MB, manifest schema validated)
  - `SHA256SUMS.txt`
- **Issues / Regressions**: None.
