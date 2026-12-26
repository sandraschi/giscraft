# Configuration

Environment variables, plus the answers of the setup wizard in `setup.json` in the app
data folder. A variable that is set wins over the saved answer. No registry.

| Variable | Default | Description |
|----------|---------|-------------|
| `GISCRAFT_DB` | `%LOCALAPPDATA%\giscraft\projects\giscraft.db` (Linux, macOS: `~/.giscraft/projects/giscraft.db`) | Project database (layers + features). The file IS the project. App, command line, MCP server and web server use the same one, whatever folder they start in. |
| `GISCRAFT_HOME` | `%LOCALAPPDATA%\giscraft` (Linux, macOS: `~/.giscraft`) | App data folder: saved setup, recent projects, downloads, the default project. |
| `GISCRAFT_TILES_URL` | `https://tile.openstreetmap.org/{z}/{x}/{y}.png` | XYZ tile template (`{z}/{x}/{y}` substituted). Point at a mirror or local tileserver to go offline. |
| `GISCRAFT_PHOTON_URL` | `https://photon.komoot.io/api/` | Photon geocoder base (Komoot public instance, keyless). |
| `GISCRAFT_OVERPASS_URL` | unset: mirror chain overpass.openstreetmap.fr, overpass.private.coffee, overpass-api.de | Overpass interpreter. Unset tries the public mirrors in that order (one try each); set it to pin one server (3 tries). Public instances are keyless and rate-limited; run your own for heavy use. |
| `GISCRAFT_OVERPASS_LOCAL` | (none) | Address of your own Overpass server, for example `http://127.0.0.1:11264/api/interpreter` with `deploy/overpass/compose.yaml`. Only when set, it is asked before the mirrors when the query's bbox lies inside its coverage; refused at once when not running. An empty local answer is checked against a mirror. |
| `GISCRAFT_OVERPASS_LOCAL_BBOX` | `46.37,9.53,49.02,17.16` (Austria) | Coverage of the local instance as `south,west,north,east`. Set it when you load another extract. |

## Setting variables

For the native app, set them before launch:

```powershell
$env:GISCRAFT_DB = "D:\maps\wien.db"
.\target\debug\giscraft.exe
```

For Claude Desktop, put them in the `env` block of the server entry
(see [INSTALL.md](../INSTALL.md)). Edit > Preferences (Ctrl+,) shows the effective
values for the running app (read-only; restart to apply changes).
