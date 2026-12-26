# Handover - GISCraft 0.7.0, ready to publish

Agent: Claude (claude-opus-5-6), Claude Code, stig name `claude-giscraft`.
Repo: `D:\Dev\repos\giscraft`, branch `main`. Nothing was pushed, tagged or
published.

## What was worked on

Sandra asked to get GISCraft ready for the Storytold beta request. 0.6.3 was
already published, so this is 0.7.0. `CHANGELOG.md` has the details.

- Files: multi-part shapes, empty shapes, real CSV files, own exports open
  again. A layer id is never overwritten in silence.
- One project in the app data folder for the app, the command line and
  assistants. An older `giscraft.db` in the start folder is offered, not moved.
- The MCP server needs `--automation-read-root` and `--automation-write-root`
  and stays inside them.
- OpenStreetMap credit in every picture; region download in Directions and "How
  far can I get"; own Overpass server only through `GISCRAFT_OVERPASS_LOCAL`.
- Icon, window title, welcome screen, manual, README, metadata, package names.

## Last concrete action

`scripts/release.ps1` on `1328a1b`: all gates green (377 tests passed, 1 ignored
picture test, 0 failed), files in `dist/`. The packaged app was started from
another folder with an empty profile and looked at; the command line was run from
`C:\Windows\System32`. See `BUILD_LOG.md`.

## Next step (Sandra)

1. `git push`, then `scripts/release.ps1 -Publish` (or tag `v0.7.0`; the tag also
   starts `release.yml` for Linux and macOS).
2. Look at the names of the Linux and macOS packages: the changed workflow has
   not run yet. `INSTALL.md` has the list.
3. Beta form: texts are in `docs/STORYTOLD_BETA_TODO.md`. Email and Submit are
   Sandra's.

## Not checked

- The setup file was built, not installed. The bundle was not installed in Claude
  Desktop.
- No region was really downloaded. The addresses of all 74 regions answered; the
  download itself is tested with a server on this computer.
- Linux and macOS windows. Translations by native speakers. A screen reader.

## Known and left alone

- `skin.json` is written by craft-biz-ui: on Linux and macOS into the start
  folder, and it ignores `GISCRAFT_HOME`. To fix there.
- `giscraft-web` (not in the releases) takes a project path in `?db=` and allows
  every origin.
- An assistant can change the saved Overpass and Photon addresses with `setup.set`.
- The PDF and EPUB manual is still the one of 0.6.2.
- `release.yml` still checks out sibling repos it may not need.
- An empty `giscraft.db` appeared at 17:29 on 2026-12-26 in
  `%LOCALAPPDATA%\giscraft\projects` during this work, probably from one of my
  runs. It has no layers. Left in place; the app opens it as its project.

## Deliberately not done

- Poster map (SVG with named layers): follow-up in the beta file.
- No edits in mcp-central-docs from this session.
