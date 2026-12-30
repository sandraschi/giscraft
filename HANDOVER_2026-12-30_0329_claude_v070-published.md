# Handover - GISCraft 0.7.0 is published

- **Written:** 2026-12-30 03:29, by Claude
- **Release:** https://github.com/sandraschi/giscraft/releases/tag/v0.7.0, tag on `c2a6014`, published 2026-12-27.
- Replaces the "Next step" of `HANDOVER_2026-12-26_1917_claude_v070-final-build.md`; the rest of that file still holds.

## State

- The Linux package was replaced once on 2026-12-27, after a test, with one built on Ubuntu 22.04; `SHA256SUMS.txt` with it.
- `ac7a58a` (the workflow builds the Linux package on Ubuntu 22.04) is on GitHub. `7b0336d` (hooks) is local only.
- In the working tree are changes that this session did not make: `CHANGELOG.md`, `crates/giscraft-core/src/llm.rs`,
  `crates/giscraft/src/main.rs`, `.cargo/`. They were left alone.

## Next step

1. Sandra: email and Submit; the text is in `docs/STORYTOLD_BETA_TODO.md`.
2. For the next release: `cargo update -p zbus -p zvariant` (RUSTSEC-2026-0740 and 0741, Linux only; `Cargo.lock` has
   zbus 5.19.0 and zvariant 5.15.1).

## Not checked

Setup file installed, bundle in Claude Desktop, windows on Linux and macOS, a real Mac.
