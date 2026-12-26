# Build Log - giscraft

## 2026-12-26 - v0.7.0 (Windows x64, built locally, not published)

- **Commit**: `1328a1b`
- **Pipeline**: `scripts/release.ps1` with all gates (377 passed, 0 failed, 1 ignored)
- **Audit**: `TAURI_PRODUCTION_PITFALLS.md` read; its phase 1 is about a web view with a separate backend and ports, which this app does not have. The installer is per user, stops on a missing exe and keeps the user's data.
- **Smoke tests**: app, command line, MCP `initialize`. The files from the zip: `--version` 0.7.0, CSV import and PNG export from `C:\Windows\System32`, app started from another folder with an empty profile and looked at. The setup file was not installed.
- **Artifacts** (`dist/`): `giscraft.exe` (39.2 MB), `giscraft-mcp.exe` (19.8 MB), `giscraft-0.7.0-setup.exe` (14.1 MB), `giscraft-0.7.0-windows-x64-portable.zip` (20.6 MB), `giscraft-v0.7.0.mcpb` (6.1 MB), `SHA256SUMS.txt`
- **Issues / Regressions**: a new test overflowed its thread's stack because the command line parser needs more than a test thread has; it now runs on a larger one, as `main` does. The empty profile showed that the chat settings ignored `GISCRAFT_HOME`; fixed, then built again.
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
