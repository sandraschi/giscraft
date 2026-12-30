# Handover - GISCraft 0.7.1 is published

- **Written:** 2026-12-30 11:25, by Claude, after Sandra's go in chat
- **Release:** https://github.com/sandraschi/giscraft/releases/tag/v0.7.1, tag on `4024828`
- Replaces the "Next step" of `HANDOVER_2026-12-30_0612_claude_v071-ready.md`.

## State

- Built from `ecfcd97` (Windows) and `8c32853` (Linux, macOS, `*-windows-x64.exe`; workflow run 52724939539). Up to the
  tag only documents and one reference picture of a test changed.
- All nine files were compared with the tested ones by checksum. Tested: Windows incl. a clean sandbox; Linux on
  Ubuntu 24.04 (command line, agent server, window opens). macOS: only file type and version; GitHub's Mac passed the tests.
- The tag's own `release.yml` run (52730164906) was cancelled on purpose: it would have replaced the tested files.

## For the next release

- A tag push makes the release public before anyone can check the files (`draft: false`). Used here instead: start
  `release.yml` by hand on `main`, test, fill a draft, publish it, cancel the run of the tag.
- The start page shows the version. Update `crates/giscraft/tests/snapshots/start_page.png` with every version change
  and run the full gate after it, not before.

## Next step

Sandra: email and Submit; the text is in `docs/STORYTOLD_BETA_TODO.md`.
