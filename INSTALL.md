# Installing giscraft

## Windows: the installer (easiest)

Download [giscraft-0.6.3-setup.exe](https://github.com/sandraschi/giscraft/releases/download/v0.6.3/giscraft-0.6.3-setup.exe)
and run it. It installs for your user only, needs no admin rights, and adds a
Start menu entry and an uninstaller. The file is not signed: if Windows warns
you, choose "More info", then "Run anyway".

Everything else is on the [release page](https://github.com/sandraschi/giscraft/releases/tag/v0.6.3):

| File | For |
|------|-----|
| `giscraft.exe`, `giscraft-mcp.exe` | The app and the command line / MCP server as plain files |
| `giscraft-0.6.3-windows-x64-portable.zip` | Both without installing |
| `giscraft-v0.6.3.mcpb` | Extension bundle for Claude Desktop on Windows |
| `giscraft-linux-x64`, `giscraft-mcp-linux-x64` | Linux, 64-bit. Built automatically, not tried by hand |
| `giscraft-macos-universal`, `giscraft-mcp-macos-universal` | Macs with Apple silicon only, despite the name. Built automatically, not tried by hand |
| `SHA256SUMS.txt` | Checksums |

The rest of this page is about building from source.

## Prerequisites

Install these if you don't have them already:

| Tool | Purpose | Install |
|------|---------|---------|
| Rust (stable) | Build everything | `winget install Rustlang.Rustup` then `rustup-init` |
| MSVC linker | Required: Rust on Windows links with it | Visual Studio Build Tools, "Desktop development with C++" workload |
| Git | Clone the repo | `winget install Git.Git` |
| Claude Desktop | MCP host (tool use only) | [download](https://claude.ai/download) |
| QGIS LTR (optional) | Side-by-side oracle + cross-checks | `winget install -e --id OSGeo.QGIS_LTR` |

> Windows: all installs via [winget](https://learn.microsoft.com/en-us/windows/package-manager/winget/).
> Without the MSVC linker, `cargo build` fails with `link.exe not found` -
> see [Troubleshooting](docs/TROUBLESHOOTING.md).

## Option A - Native app + CLI from source

```powershell
git clone https://github.com/sandraschi/giscraft
cd giscraft
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"
cargo build -p giscraft -p giscraft-mcp
.\target\debug\giscraft.exe
```

The app opens (or creates) its project, `%LOCALAPPDATA%\giscraft\projects\giscraft.db`; the command line uses the same one.
First map in 30 seconds: use the CLI to ingest live pharmacies, then Fit data
in the app (or press F5 after ingesting while it runs):

```powershell
cargo run -q -p giscraft-mcp -- overpass-query --key amenity --value pharmacy --south 48.20 --west 16.36 --north 48.22 --east 16.39 --live --ingest --json
```

(Note: the public Overpass API rate-limits; on HTTP 502 wait a minute and retry.)

## Option B - Claude Desktop (MCP tools only)

Install the `.mcpb` from the release page, or build once (Option A) and register the server in
`%APPDATA%\Claude\claude_desktop_config.json`:

```json
{
  "mcpServers": {
    "giscraft": {
      "command": "C:\\path\\to\\giscraft\\target\\release\\giscraft-mcp.exe",
      "args": ["mcp", "--automation-read-root", "C:\\maps", "--automation-write-root", "C:\\maps"]
    }
  }
}
```

Replace the paths with your own: where you built or installed `giscraft-mcp.exe`, and the folders Claude may read from and write to. Without both folders the server does not start (see [The folders an agent may use](docs/TOOLS.md#the-folders-an-agent-may-use)). It works on the same project as the app. Restart Claude Desktop.

## Verify Installation

App: you see Browser/Layers docks, a tile map after Fit data, `z15.x` in the status bar.
Claude Desktop: type

> "List the project layers with feature counts"

You should see a JSON layer list (possibly just `osm-basemap` on a fresh DB).

## Troubleshooting

See [docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md) for common issues
(Overpass 502s, tile fetch stalls, `link.exe not found`, DB locked).
