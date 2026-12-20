# Debug window

Debug builds show a "Debug" button at the top right. It opens a 300x560 window under the button, with a Page dropdown (Graph, Pathfind, Tiles) and each page's controls. The page, the show switches, the filters and the pathfind settings are saved to `debug_config.json` only when they change.

## Sub-features

- `toggle` opens and closes the window with the Debug button.
- `graph-show` turns the street-graph overlay on with "Show roads and nodes" on the Graph page.
- `persist` writes `debug_config.json` only on a change.
- `pages` covers the Pathfind and Tiles pages (picking points, Start pathfind, Show tiles, Load visible z14).

## How to get to it (user POV)

- Click "Debug" at the top right. Release builds have no button.

## Driving it with hidden.ps1

Preconditions:

- Doctor passes. The debug build is fresh. The run folder has no `debug_config.json`, so the window opens on the Graph page with the overlay off.

- **Open.** Step `click:766,16;wait:1;files`. `debug_config.json (absent)`: opening the window is not a saved setting.
- **Overlay on.** Step `click:618,90;files`. `debug_config.json` holds `"page": "Graph"` and `"show_graph": true`.
- **Overlay off.** Step `click:618,90;files`. It holds `"show_graph": false`.
- **Whole journey:** session `-Steps "wait:20;click:766,16;wait:1;files;click:618,90;files;click:618,90;files"`. The log shows absent, true, false, then `app still running after all steps`.

## Gotchas

- (618,90) is the checkbox box on the Graph page with the window at its default anchor. macroquad draws a labelled checkbox's box at the middle of the row, minus 34 px, not at the label. Other widgets: work out their place from `src/debug_ui.rs` and macroquad's `ui/widgets/*.rs`, then probe with `click` plus `files`.
- The Page dropdown is the first row. A click there opens a list that covers the rows below, and later clicks land on the list.
- The overlay draws only from z14 and up. The app starts at z15, so it shows right away, but you can't see it on the hidden desktop. To check the overlay's pixels, use the bench overlay run in [map-zoom](./map-zoom.md).
- Bench mode ignores `debug_config.json`.
