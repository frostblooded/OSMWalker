# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project state

OSM Walker is a Rust desktop app (edition 2024). It opens an 800x600 macroquad window on Sofia and draws OpenFreeMap vector tiles (z0-14, scaled up past 14) in the OSM Carto look: landcover/landuse/park, water and building fills, waterways, roads with casings, bridges and tunnels, railways, and labels (places, streets along roads, water/park names, POIs with Carto icons) in the local `name`. Drag pans, the mouse wheel zooms around the cursor. An FPS counter sits top left (not in smoke or bench mode); labels keep clear of it and of the attribution box.

- `src/lib.rs`: Web Mercator math, `View` (pan, zoom, visible tiles, `tile_range` at any zoom); re-exports `tile`.
- `src/tile.rs`: `decode_tile` reads the OpenMapTiles layers the map draws (via `mvt-reader`) into `Feature`s with points, lines or `earcutr`-triangulated polygons in tile fractions.
- Street graph (wired into the app: the fetcher builds a cell for every z14 tile on its worker, `main.rs` merges it into one `StreetGraph` in all builds): `src/cell.rs`: `build_cell` turns a decoded z14 tile into ways; every `transportation` line is walkable (no class or access filter). Node ids are global z18-pixel positions, so tiles agree; lines are clipped at the tile edge with cuts snapped along it. Junctions come from geometry, at the same level only (`layer`, else bridge 1, tunnel -1, else 0): crossings without a shared vertex are split at a new node, vertices on another segment and dead ends within 1.5 units join, bridge and tunnel ends may join the ground. Names come from `transportation_name` by geometry. Each way carries a `RoadClass` group (`RoadClass::of(class, subclass)`: Major, Minor, Service, Track, Rail, Other, and `path` split by subclass). `src/graph.rs`: `StreetGraph` merges cells and links same-level edge cuts that missed by up to 6 units; a node on a cell edge is complete only when every cell it touches is loaded. Each edge keeps its name, level and class (`links`); `cell_nodes` and `edge_count` feed the overlay, `has_cell` the tile overlay. `src/route.rs`: A* `plan_route`, stops with `arrives = false` at an incomplete node or after `MAX_SEARCH_NODES`. `snap` finds the nearest point on an allowed edge within N m; `find_path` runs A* between two snaps over a `GraphFilter` and returns a `Path` with a `Stop` (Arrived, NoRoute, Incomplete, Budget).
- `src/fetch.rs`: `TileFetcher`, 4 worker threads that read the TileJSON at `https://tiles.openfreemap.org/planet`, download tiles with `ureq`, cache them under `cache/tiles/{z}/{x}/{y}.pbf` (gitignored), decode them, and build the street-graph `Cell` for z14 tiles.
- `src/main.rs`: the window loop, input and frame order. Arriving tiles (`arrived`), cell merges (`pending_cells`) and overlay mesh builds share one per-frame budget (`src/budget.rs`: `Budget`, `drain`, `FRAME_BUDGET` 4 ms; the first piece always runs), so a burst makes tiles appear a frame or two later instead of one long frame. Smoke mode: with `OSM_WALKER_SMOKE_SCREENSHOT=<png>` set, the app saves a screenshot once every visible tile is drawn and exits (1 on failure or 60 s timeout).
- `src/debug_ui.rs` (debug builds only, hidden in smoke and bench mode): a "Debug" button top right (macroquad `root_ui`) toggles the debug window; clicks, drags and wheel over it don't reach the map, labels keep clear of the button. All debug controls go in this window. A dropdown at the top picks the page (`Page` enum; add a page as a variant plus its draw function). "Graph": a "Show roads and nodes" checkbox (off by default), `Nodes N  Edges M`, "zoom in to see graph" below z14, a colour legend, and filter checkboxes in Levels, Classes and Paths sections with All/None buttons (`mesh::GraphFilter`). "Pathfind": Set start/Set end then click the map (a drag still pans; Esc, right-click or the same button cancels), a snap distance in metres (default 25), its own Levels/Classes/Paths filter with "Copy from Graph", Start pathfind and Clear; `graph_overlay::draw_pathfind` draws the route (orange when partial), markers and snaps at every zoom until cleared. "Tiles": a "Show tiles" checkbox (off by default), a legend with a count per z14 cell state (In graph, Loading, Failed: totals over every requested z14 tile; Not requested: on screen only, `-` over `tile_overlay::MAX_ON_SCREEN` 4096), and "Load visible z14" (requests every never-requested z14 tile on screen; hidden with a "zoom in to load" label over the cap; failed tiles are not retried). `src/tile_overlay.rs` (debug only): with Show tiles on it tints every z14 tile on screen by state (`style::TILE_*`, translucent fill plus 1 px outline, no outline under 4 px) at every zoom and page, also with the window closed, right after the map and under the graph overlay; a ready tile whose cell is still in `pending_cells` counts as Loading. Page, show switches, filters and the pathfind snap distance and filter persist in `debug_config.json` in the working directory (gitignored; bad or missing keys fall back to defaults), written only on change; bench mode ignores it. `src/graph_overlay.rs` (debug only): draws the street graph above the labels from z14 with its own shader: edges ~1.5 px coloured by level (style `GRAPH_GROUND` magenta, `GRAPH_BRIDGE` blue, `GRAPH_TUNNEL` green), node dots 3 px at junctions (3+ links) else 1.5 px, `GRAPH_INCOMPLETE` red for incomplete nodes. Hidden edges are skipped; a node dot shows only if one of its edges is visible, but its size counts all edges. A filter change marks every mesh stale. One mesh per cell (`mesh::build_graph_overlay`, tile fractions plus pixel offsets), never rebuilt on zoom; a neighbour cell loading marks the 3x3 around it stale, and a stale mesh stays drawn until rebuilt. Hovering within 6 px of a shown node or edge (nearest wins; not while panning, over the debug UI, or in smoke/bench mode) highlights it in amber and draws a titled info card by the cursor (`graph_overlay::draw_hover`; hit test, card text and placement in `src/hover.rs`).
- `src/bench.rs`: bench mode. `OSM_WALKER_BENCH=<file> cargo run [--release]` flies zoom 2 to 19 in 0.25 wheel steps (20 frames each), panning ~8 px/frame around Sofia, with vsync off. In debug builds `OSM_WALKER_BENCH_OVERLAY=1` forces the graph overlay on. A warm pass waits for tiles (and the graph queue and overlay meshes; `WARM_TIMEOUT` 180 s) and saves `<file stem>_z13/_z14.5/_z16/_z18.png` next to the file on an extra untimed frame; then every step is timed once. Frames are timed whole, loop top to loop top, so `next_frame` (GPU flush and swap) counts. It writes and prints overall avg/p95/max frame ms and the most visible tiles, then one `z<zoom> avg/p95/max` line per step, then `loading max X at zZ` (worst warm/idle frame), then exits 0. The bar: each zoom's avg frame time in debug at most 16.7 ms (60 fps), overlay on and off; single spikes are fine.
- Library (no window needed, so benches can call it): `src/style.rs`: Carto colours, road widths per zoom, POI icon table. `src/mesh.rs`: area and line triangles on the CPU (lines built like macroquad's `draw_line`/`draw_poly`). `src/labels.rs`: label candidates (`collect`, text widths from a caller-supplied fn, cached per tile by `WidthCache`) and a per-zoom cached `Placement`: tiles are added as they become visible, earlier labels never move, and `visible` culls to the screen and skips blocked boxes, so panning never changes labels.
- App: `src/render.rs`: per-tile GPU meshes drawn by `Painter` with its own miniquad shader: areas uploaded once, lines and label candidates rebuilt when the zoom changes (`render::prepare`, CPU work on scoped threads per tile, only the GPU upload on the main thread; every visible tile is fully rebuilt in the same frame), drawn in Carto order. `src/label_draw.rs`: `LabelFont`, icons and drawing the placed labels. `LabelFont` loads the font twice: `common` has Latin and Cyrillic pre-rasterised with its atlas uploaded before the first frame, so it never re-uploads; text with any other character uses the small `rare` atlas.
- `src/bin/frames.rs` (`cargo frames`, alias in `.cargo/config.toml`): runs bench mode 3 times in debug and release, prints median avg/p95/max against `benches/frames-baseline.json` (specific to this PC), exits 1 when a median avg is over 10% worse. `benches/headless.rs`: criterion benches `decode_tile`, `road_mesh`, `label_prep`, `label_place`, `build_cell`, `graph_overlay` on the fixture tile. Profile with samply (`samply record target/debug/osm_walker.exe`; works without admin; `samply load` needs `--symbol-dir target/debug`).
- `assets/fonts/`: bundled Noto Sans (OFL). `assets/icons/`: Carto POI icons pre-rendered to PNG; `assets/icons/README.md` says how to regenerate them.
- The old TypeScript game lives on the `typescript-version` branch; look there for ideas (street graph, walker, orders).

## Commands

```powershell
cargo build
cargo run
cargo test
cargo test --test tiles
cargo test --test live                # network only; window tests skip
$env:OSM_WALKER_WINDOW_TESTS="1"; cargo test --test live   # also the tests that open the app window
$env:OSM_WALKER_BENCH="target/bench.txt"; cargo run --release   # frame time bench, output under target/
$env:OSM_WALKER_BENCH="target/bench.txt"; $env:OSM_WALKER_BENCH_OVERLAY="1"; cargo run   # same, debug, graph overlay on
cargo frames                          # bench mode 3x in debug and release, median table vs the baseline
cargo frames -- --save-baseline       # same, then saves benches/frames-baseline.json
cargo bench                           # criterion headless benches; one with `cargo bench -- road_mesh`
cargo clippy --all-targets
cargo fmt
```

`tests/tiles.rs` and `tests/graph.rs` run offline against `tests/fixtures/` (`tests/graph.rs` merges the neighbouring Sofia tiles 14/9253/6039 and 14/9254/6039). `tests/live.rs` needs the network: it downloads a real tile and builds a cell from it. Its window tests (the real app in smoke mode with a screenshot check, normal mode, bench mode, the bench overlay) need a display and return early unless `OSM_WALKER_WINDOW_TESTS=1`, so a plain `cargo test` opens no window. Run them when a change touches drawing, the window, input, the debug UI, smoke or bench mode.

## How to work here

The user wants hands-off work. They guide only through the clarifying questions at the start of each task.

1. **Grill first.** For every new request, ask clarifying questions with question cards until about 95% sure of what and how. This is the main place the user steers.
2. **Then run the role agents without asking**, for any change bigger than a one-line fix:
   - `planner` (read-only) writes the plan and acceptance criteria. Ask the user only if it raises a question that changes the design.
   - `implementer` writes the code and its tests.
   - `tester` checks the criteria independently, adds missing tests at every layer, runs the full suite and the real app.
   - `benchmarker`, only on performance tasks: measures baselines and results with bench mode, finds hot spots, and can plan or write the optimization itself. A regression is avg frame time more than 10% worse.
   Send real bugs from the tester back to the implementer, then re-test. Stop after two fix rounds and report what is left.
3. **No automatic code reviews.** Review only when the user asks.
4. **Test always.** New logic gets tests; run `cargo test` often, not only at the end. Keep all three layers working: offline unit/integration tests, live network tests, and the end-to-end app smoke test.
5. Do not commit or push unless asked.

## Code style

`cargo fmt` and zero `cargo clippy --all-targets` warnings. No other house style.
