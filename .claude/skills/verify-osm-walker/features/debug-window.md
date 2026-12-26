# Debug window

Debug builds show a "Debug" pill at the top right. It opens a 300 wide card under the bar (x 488-788 from y 92, as tall as its content, scrolling when taller than the space), with a close button, Graph / Pathfind / Tiles / Areas tabs and each page's controls. The page, the show switches, the filters, whether Filters is open and the pathfind settings are saved to `debug_config.json` only when they change.

## Sub-features

- `toggle` opens the window with the Debug pill and closes it with its X.
- `graph-show` turns the street-graph overlay on with "Show roads and nodes" on the Graph page.
- `persist` writes `debug_config.json` only on a change.
- `pages` covers the Pathfind and Tiles pages (picking points, Start pathfind, Show tiles, Load visible z14).

## How to get to it (user POV)

- Click "Debug" at the top right. Release builds have no pill.

## Driving it with hidden.ps1

Preconditions:

- Doctor passes. The debug build is fresh. The run folder has no `debug_config.json`, so the window opens on the Graph page with the overlay off.

- **Open.** Step `click:766,16;wait:1;files`. `debug_config.json (absent)`: opening the window is not a saved setting.
- **Overlay on.** Step `click:638,198;files`. `debug_config.json` holds `"page": "Graph"` and `"show_graph": true`.
- **Overlay off.** Step `click:638,198;files`. It holds `"show_graph": false`.
- **Whole journey:** session `-Steps "wait:20;click:766,16;wait:1;files;click:638,198;files;click:638,198;files"`. The log shows absent, true, false, then `app still running after all steps`.

## Gotchas

- (638,198) is the first body row (y 184-212) on the Graph, Tiles and Areas pages; the whole switch row toggles. Tabs sit at y 140-172 (Graph 537, Pathfind 604, Tiles 672, Areas 739), the close X at (762,118). Other controls: work out their place from `src/debug_ui.rs` or a smoke UI shot (`OSM_WALKER_SMOKE_UI=graph|pathfind|tiles|areas`), then probe with `click` plus `files`.
- The Filters row is closed by default (`filters_open`); opening it makes the body taller than 800x600 leaves room for, and the wheel over the window scrolls it.
- The overlay draws only from z14 and up. The app starts at z15, so it shows right away, but you can't see it on the hidden desktop. To check the overlay's pixels, use the bench overlay run in [map-zoom](./map-zoom.md).
- Bench mode ignores `debug_config.json`.
