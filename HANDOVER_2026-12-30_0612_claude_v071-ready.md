# Handover - GISCraft 0.7.1 is ready, Sandra decides about publishing

- **Written:** 2026-12-30 06:12, by Claude
- Replaces the "Next step" of `HANDOVER_2026-12-30_0329_claude_v070-published.md`.

## State

- 0.7.1 is built and tested, not pushed, not tagged, not published. The packages were built from `ecfcd97`;
  the tag `v0.7.1` belongs on that commit. They are in `D:\Dev\_relbuild\src\giscraft\dist`. Checks: `BUILD_LOG.md`.
- `989f48b` contains the edits another session had left uncommitted (static runtime, no console windows).

## Next step, only after Sandra's go

1. Push `main`, tag `v0.7.1`, create a hidden draft with the files from `dist`.
2. The release workflow adds the Linux and macOS packages. Download and compare all files, then make it public.
3. `docs/STORYTOLD_BETA_TODO.md` still names 0.7.0; change it after publishing.

## Not checked

The bundle in Claude Desktop, windows on Linux and macOS.
