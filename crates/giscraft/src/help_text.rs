//! The words of the help center and the shortcut list. English here is the
//! key into the catalogs (giscraft-core/i18n); a test there keeps every
//! `n_` text translated.
use crate::n_;

/// A heading and its points.
pub(crate) type Section = (&'static str, &'static [&'static str]);

pub(crate) const ABOUT: Section = (
    n_("What GISCraft Is & Does"),
    &[
        n_("GISCraft is a map workbench that runs on your own computer: find places, plan routes, load and analyse map data. Written in pure Rust."),
        n_("One project, one file: layers, shapes, styles and coordinate systems live in one SQLite file (giscraft.db)."),
        n_("Open data without keys: place search (Photon), OpenStreetMap data (Overpass) and map tiles."),
        n_("The same commands everywhere: this window, the command line (--json) and AI agents (MCP) use the same core."),
    ],
);

/// Shown with numbers.
pub(crate) const TOUR: Section = (
    n_("5-Step First-Run Tour"),
    &[
        n_("Start: the start page (F2) has a place search, your recent projects, language and look. An empty project opens with the OpenStreetMap base map."),
        n_("Go somewhere: Ctrl+G jumps to an address, a city or coordinates (lat, lng)."),
        n_("Get data: F3 finds cafes, pharmacies and more in the visible map, the toolbox downloads any OpenStreetMap tag, and the Layer menu reads GeoJSON, CSV, GPX and KML files."),
        n_("Look closer: buffers, grids and nearest neighbours are in the toolbox (F8). F6 opens the attribute table; a click on a row highlights it on the map. Ctrl+J opens the AI advisor."),
        n_("Share: export the selected layer as GeoJSON, or the map view as a picture with Ctrl+E."),
    ],
);

pub(crate) const WAY: Section = (
    n_("Finding Your Way"),
    &[
        n_("Locate me (Ctrl+L) shows your position; Follow me (Ctrl+Shift+L) keeps it in view and shows what is left of the route."),
        n_("Directions (Ctrl+D) plan a walk, bike or car route offline from an OpenStreetMap extract (.osm.pbf), or a trip by train and bus from a timetable (GTFS zip)."),
        n_("How far can I get (Ctrl+R) colours the area you can reach in 10, 20 or 30 minutes: on foot, by bike, by car or by train and bus."),
        n_("Departures nearby (Ctrl+Shift+D) lists the next trains and buses you can still reach on foot. Under Timetable you can download the current timetable; in Vienna the board also shows live delays."),
        n_("The Directions window can download the map data for your region from download.geofabrik.de; it shows the size first. The first route in a new area prepares the streets, about a minute; after that it is instant."),
    ],
);

pub(crate) const FUNCTIONS: &[Section] = &[
    (
        n_("5-Crate Workspace Architecture"),
        &[
            n_("giscraft-core: the engine (coordinate systems, shapes, GeoJSON, CSV, WKT, OpenStreetMap queries, place search, buffers, grids, routing, timetables, Doppler location, translations)."),
            n_("giscraft-store: the SQLite project file (layers, drawing order, colours, features)."),
            n_("giscraft-mcp: command line (--json) and MCP server (stdio, version 2026-07-28); --connect PORT drives the running app."),
            n_("giscraft: this desktop app (egui 0.37) with a background tile loader and the AI chat dock (Ctrl+J)."),
            n_("giscraft-web: an early web server (axum) on the same core and store."),
        ],
    ),
    (
        n_("Core Spatial Capabilities"),
        &[
            n_("Place search (geocode.search): 15 cities offline, everything else through Photon."),
            n_("OpenStreetMap (overpass.query, map.forge): safe tag queries, shown first and run only on request, at most 100 results."),
            n_("Distances on the globe: buffers (processing.buffer), square and hex grids (processing.grid), nearest neighbours (processing.nearest), true circles, ellipses and lines (processing.geodesic)."),
            n_("WKT shapes (wkt.show), and locating a transmitter from its Doppler curve with ADS-B tracks (doppler.locate)."),
            n_("Routes (route.plan, route.transit), reachable areas (route.reach) and departures (transit.departures), all offline."),
        ],
    ),
];

pub(crate) const USAGE_APP: Section = (
    n_("Desktop GUI Workflow"),
    &[
        n_("Drag to move the map, turn the wheel to zoom at the cursor. Ctrl+wheel makes the whole window larger or smaller, Ctrl+0 fits everything, F5 reloads the project."),
        n_("F6 opens the attribute table; a click on a row highlights the feature on the map."),
        n_("Ctrl+J opens the AI advisor; it asks before it changes anything."),
    ],
);

pub(crate) const USAGE_CLI: &[&str] = &[
    "giscraft-mcp project-status --json",
    "giscraft-mcp geocode-search --query \"Stephansplatz\" --live --json",
    "giscraft-mcp overpass-query --key amenity --value pharmacy --south 48.20 --west 16.36 --north 48.22 --east 16.39 --live --ingest --json",
    "giscraft-mcp processing-buffer --layer-id osm-amenity-pharmacy --distance 250 --output-layer pharmacy-250m --json",
    "giscraft-mcp route-reach --from \"48.2186, 16.3503\" --minutes 10,20 --mode bike --pbf austria-latest.osm.pbf --json",
];

pub(crate) const USAGE_MCP: Section = (
    n_("MCP stdio & Live GUI Bridge"),
    &[
        n_("Without the app: giscraft-mcp mcp works on the same project file as the app, unless GISCRAFT_DB names another one."),
        n_("With the app: start giscraft --control 19250, then add --connect 19250 to the server. Every change shows on the map at once, and only one program writes the file."),
        n_("There are 51 tools; the full list is in docs/TOOLS.md. Among them:"),
    ],
);

pub(crate) const TOOL_NAMES: &str = "status, project.status, project.context, layer.add, layer.list, layer.import, layer.remove, layer.color, layer.style, layer.export, features.list, geocode.search, overpass.query, osm.pbf_import, processing.buffer, processing.grid, processing.nearest, processing.geodesic, processing.clip, processing.dissolve, processing.hillshade, processing.profile, map.forge, wkt.show, doppler.locate, export.png, export.gpx, crs.transform, photos.import, mbtiles.add, position.get, route.walk, route.plan, route.transit, route.reach, transit.departures, transit.timetables";

pub(crate) const TIPS: Section = (
    n_("Practical Workflow Tips"),
    &[
        n_("See the query first: overpass.query and map.forge only show it; nothing goes over the network until live is set."),
        n_("Watch an agent work: with --control and --connect its edits appear in this window."),
        n_("No network? Ctrl+G still knows 15 major cities."),
        n_("Readable overlays: pick a strong layer colour, and hex grids instead of square ones over a street map."),
        n_("Other servers: set GISCRAFT_DB, GISCRAFT_TILES_URL, GISCRAFT_PHOTON_URL or GISCRAFT_OVERPASS_URL before the start. GISCRAFT_ROUTING_PBF and GISCRAFT_TRANSIT_GTFS fill in the files for routes."),
    ],
);

pub(crate) const PITFALLS: &[Section] = &[
    (
        n_("1. Coordinate systems (EPSG)"),
        &[
            n_("GISCraft stores WGS84 degrees (EPSG:4326) and draws in Web Mercator (EPSG:3857), up to 85.05 degrees north and south."),
            n_("Files in metres (UTM, EPSG:3857) need their EPSG code: the CRS field in the import dialog, or --crs. Without it the import stops with a hint."),
        ],
    ),
    (
        n_("2. Latitude or longitude first?"),
        &[
            n_("People, GPS devices and Ctrl+G write latitude first: 48.2082, 16.3738."),
            n_("GeoJSON and WKT write longitude first: POINT(16.3738 48.2082)."),
            n_("Swapped, a place in Europe lands in the Indian Ocean or is refused."),
        ],
    ),
    (
        n_("3. Limits"),
        &[
            n_("Esri shapefiles (.shp) are not read; convert them to GeoJSON first."),
            n_("Data files: 50,000 features each."),
            n_("Grid: 10,000 cells. Nearest neighbours: 200,000 features per layer. Geodesic line: 20,000 km."),
            n_("Live OpenStreetMap query: 100 results. Feature list: 500."),
            n_("The --control bridge listens on this computer only (127.0.0.1): 4 MiB per line, 16 connections."),
            n_("Live delays are known for Vienna only, and only on the departures board; everything else uses timetable times."),
        ],
    ),
];

pub(crate) const PLANNED: Section = (
    n_("Planned Extensions & Roadmap"),
    &[
        n_("Done: map pictures with title, north arrow, scale bar, legend and credit (export.png)."),
        n_("Done: hillshade with haze and elevation profiles from Esri ASCII grids (processing.hillshade, processing.profile)."),
        n_("Done: GPX and KML tracks, GPX export, photos with a GPS position, offline MBTiles maps."),
        n_("Done: OpenStreetMap extracts (.osm.pbf) in pure Rust, without GDAL."),
        n_("Done: GeoPackage (.gpkg), open and export; Excel sheets of points."),
        n_("Planned: a bridge to TravelCraft's historic maps, and a web console (giscraft-web, ports 11253 and 11254)."),
    ],
);

pub(crate) const OTHER_CRAFTS: Section = (
    n_("Storytold Craft Ecosystem"),
    &[
        n_("travelcraft takes places, routes and historic map layers from GISCraft."),
        n_("cadcraft draws exact plans in millimetres, where GISCraft works in degrees on the globe."),
        n_("vectorcraft turns exported map outlines into SVG maps for print."),
        n_("celcraft and anicraft share the same menu bar and help center."),
        n_("democraft runs giscraft-mcp for repeatable demos."),
    ],
);

pub(crate) const LICENSE: Section = (
    n_("GISCraft Licensing & Safety Guarantees"),
    &[
        n_("Licence: MIT or Apache-2.0, your choice."),
        n_("No crashes by design: all crates forbid unwrap, expect, panic, unimplemented and todo."),
        n_("Clean-room: no GPL, LGPL or AGPL code is included or needed."),
    ],
);

pub(crate) const DATA_LICENSE: Section = (
    n_("Map Data & External Services"),
    &[
        n_("OpenStreetMap tiles and data: (c) OpenStreetMap contributors, Open Database License (ODbL)."),
        n_("Place search: Photon by Komoot on OpenStreetMap data, no key needed."),
    ],
);

/// Names and licences of crates: notices, the same in every language.
pub(crate) const CRATES: &[&str] = &[
    "egui & eframe (MIT OR Apache-2.0) - Immediate-mode native GUI.",
    "rusqlite (MIT) - Bundled SQLite project store.",
    "serde / serde_json (MIT OR Apache-2.0) - Serialization.",
    "tokio (MIT) - Async runtime for MCP/HTTP/network tasks.",
    "reqwest (MIT OR Apache-2.0) - HTTP client for Photon, Overpass, and XYZ tiles.",
    "clap (MIT OR Apache-2.0) - CLI argument parsing.",
    "image (MIT OR Apache-2.0) - Tile PNG decoding.",
    "rfd (MIT) - Native file open/save dialogs.",
    "geo, rstar, contour (MIT OR Apache-2.0) - Shapes, spatial index, reachable areas.",
    "craft-biz-ui (MIT OR Apache-2.0) - Kanban board and skin engine shared with devcraft.",
    "DejaVu fonts via the dejavu crate (Bitstream Vera licence) - Symbol glyphs for the board.",
    "axum / tower-http (MIT) - Track B HTTP sidecar (giscraft-web).",
];

/// Shortcut groups: heading, then keys and what they do.
pub(crate) const SHORTCUTS: &[(&str, &[(&str, &str)])] = &[
    (
        n_("Project Files"),
        &[
            (
                "Ctrl + N",
                n_("New project file (with the default basemap)"),
            ),
            (
                "Ctrl + O",
                n_("Open a project file (File > Open Recent lists the last 8)"),
            ),
            (
                "Ctrl + Shift + S",
                n_("Save the project as a copy and work on the copy"),
            ),
            ("Ctrl + E", n_("Export the current map view as PNG")),
            ("Ctrl + ,", n_("Preferences")),
            ("Ctrl + Q", n_("Quit")),
        ],
    ),
    (
        n_("Editing"),
        &[
            (
                "Ctrl + Z",
                n_("Undo the last layer edit (show/hide, color, style, remove, add)"),
            ),
            ("Ctrl + Y / Ctrl + Shift + Z", n_("Redo")),
            (
                n_("Drop files"),
                n_("GeoJSON / CSV become layers, a .db project opens"),
            ),
        ],
    ),
    (
        n_("Finding Your Way"),
        &[
            ("Ctrl + G", n_("Go to place (geocoder / lat, lng)")),
            ("Ctrl + L", n_("Show my position")),
            ("Ctrl + Shift + L", n_("Follow my position (on/off)")),
            ("Ctrl + D", n_("Directions")),
            ("Ctrl + R", n_("How far can I get?")),
            ("Ctrl + Shift + D", n_("Departures nearby")),
            ("F3", n_("Find places in the visible map area")),
        ],
    ),
    (
        n_("Canvas & Navigation"),
        &[
            (n_("Left-drag"), n_("Pan map canvas")),
            (n_("Mouse wheel"), n_("Zoom centered at cursor")),
            ("Ctrl + =", n_("Zoom in")),
            ("Ctrl + -", n_("Zoom out")),
            ("Ctrl + 0", n_("Fit all visible data to window")),
            ("F5", n_("Refresh layers & features from DB")),
        ],
    ),
    (
        n_("Layers & Attribute Table"),
        &[
            ("F2", n_("Start page")),
            ("F6", n_("Toggle Attribute Table dock")),
            ("F7", n_("Toggle Layers panel (left sidebar)")),
            ("F8", n_("Toggle Styling & Toolbox (right sidebar)")),
            (
                "F9",
                n_("Toggle Project Board (kanban in the project file)"),
            ),
            ("Delete", n_("Remove selected layer")),
        ],
    ),
    (
        n_("AI Chat & Help"),
        &[
            ("Ctrl + J", n_("Toggle AI Spatial Advisor dock")),
            ("Ctrl + Shift + P / Ctrl + K", n_("Open Command Palette")),
            ("F1 / Ctrl + /", n_("Open Keyboard Shortcuts")),
        ],
    ),
];
