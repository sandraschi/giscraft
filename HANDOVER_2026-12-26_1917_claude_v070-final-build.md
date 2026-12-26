# Handover - GISCraft 0.7.0, final build

Agent: Claude (claude-opus-5-6), Claude Code. Continues
`HANDOVER_2026-12-26_1900_claude_v070-beta-ready.md`; what that file says still
holds, except for the points below. Nothing was pushed, tagged or published.

## What changed

`a22ed44`, found by testing the packaged programs with other files:

- The MCP server accepts a byte-order mark before the first message.
- `setup.set` over MCP refuses `overpass_url` and `photon_url`.
- CSV headings Breitengrad, Laengengrad, latitud and longitud are read; the
  error names the headings that were found.

## Last concrete action

`scripts/release.ps1` on `a22ed44`: 380 tests passed, 1 ignored (a picture test
that needs the network), 0 failed. New files and `SHA256SUMS.txt` in `dist/`.

Checked with the files from the zip, an empty profile and `C:\Windows\System32`
as the start folder: mixed shapes through import, export and import again with
the same result; quoted, multi-line and semicolon CSV; a taken layer id refused;
map credit in the picture; the window. Over MCP: outside file, hard link,
junction, write into the read folder and a foreign project file all refused.

## Next step

Sandra: push `main`, then `scripts/release.ps1 -Publish`, then the form text in
`docs/STORYTOLD_BETA_TODO.md`.

## Watch out

- The scheduled task Craft-Freshness deletes build files in `target\` after its
  own rebuild and can hit a release build that starts at that moment. The first
  attempt failed that way ("cannot find the path specified"). Start it again.
- An empty `giscraft.db` from a test run lies in
  `%LOCALAPPDATA%\giscraft\projects` (no layers). It was left there; the app
  opens it as its default project.
- Not checked: setup file, bundle in Claude Desktop, a real region download, the
  changed `release.yml` on GitHub, Linux and macOS windows.
