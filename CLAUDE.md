# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project state

OSM Walker is a Rust desktop app (edition 2024). It opens an 800x600 macroquad window on Sofia and draws OpenFreeMap vector tiles (z0-14, scaled up past 14) in the OSM Carto look: landcover/landuse/park, water and building fills, waterways, roads with casings, bridges and tunnels, railways, and labels (places, streets along roads, water/park names, POIs with Carto icons) in the local `name`. Drag pans, the mouse wheel zooms around the cursor. An FPS counter sits top left (not in smoke or bench mode); labels keep clear of it and of the attribution box.

- `src/lib.rs`: Web Mercator math, `View` (pan, zoom, visible tiles); re-exports `tile`.
- `src/tile.rs`: `decode_tile` reads the OpenMapTiles layers the map draws (via `mvt-reader`) into `Feature`s with points, lines or `earcutr`-triangulated polygons in tile fractions.
- Street graph (library, not wired into the app yet): `src/cell.rs`: `build_cell` turns a decoded z14 tile into ways; every `transportation` line is walkable (no class or access filter). Node ids are global z18-pixel positions, so tiles agree; lines are clipped at the tile edge with cuts snapped along it. Junctions come from geometry, at the same level only (`layer`, else bridge 1, tunnel -1, else 0): crossings without a shared vertex are split at a new node, vertices on another segment and dead ends within 1.5 units join, bridge and tunnel ends may join the ground. Names come from `transportation_name` by geometry. `src/graph.rs`: `StreetGraph` merges cells and links same-level edge cuts that missed by up to 6 units; a node on a cell edge is complete only when every cell it touches is loaded. `src/route.rs`: A* `plan_route`, stops with `arrives = false` at an incomplete node or after `MAX_SEARCH_NODES`.
- `src/fetch.rs`: `TileFetcher`, 4 worker threads that read the TileJSON at `https://tiles.openfreemap.org/planet`, download tiles with `ureq`, cache them under `cache/tiles/{z}/{x}/{y}.pbf` (gitignored) and decode them.
- `src/main.rs`: the window loop, input and frame order. Smoke mode: with `OSM_WALKER_SMOKE_SCREENSHOT=<png>` set, the app saves a screenshot once every visible tile is drawn and exits (1 on failure or 60 s timeout).
- `src/debug_ui.rs` (debug builds only, hidden in smoke and bench mode): a "Debug" button top right (macroquad `root_ui`) toggles an empty debug window; clicks, drags and wheel over it don't reach the map, labels keep clear of the button.
- `src/bench.rs`: bench mode. `OSM_WALKER_BENCH=<file> cargo run [--release]` flies zoom 13 to 18 in wheel steps, panning ~8 px/frame around Sofia, with vsync off. A warm pass waits for tiles and saves `<file stem>_z13/_z14.5/_z16/_z18.png` next to the file; then every step is timed once. It writes and prints avg/p95/max frame ms and the most visible tiles, then exits 0.
- Library (no window needed, so benches can call it): `src/style.rs`: Carto colours, road widths per zoom, POI icon table. `src/mesh.rs`: area and line triangles on the CPU (lines built like macroquad's `draw_line`/`draw_poly`). `src/labels.rs`: label candidates (`collect`, text widths from a caller-supplied fn) and a per-zoom cached `Placement`: tiles are added as they become visible, earlier labels never move, and `visible` culls to the screen and skips blocked boxes, so panning never changes labels.
- App: `src/render.rs`: per-tile GPU meshes drawn by `Painter` with its own miniquad shader: areas uploaded once, lines and label candidates rebuilt when the zoom changes, drawn in Carto order. `src/label_draw.rs`: font, icons and drawing the placed labels.
- `src/bin/frames.rs` (`cargo frames`, alias in `.cargo/config.toml`): runs bench mode 3 times in debug and release, prints median avg/p95/max against `benches/frames-baseline.json` (specific to this PC), exits 1 when a median avg is over 10% worse. `benches/headless.rs`: criterion benches `decode_tile`, `road_mesh`, `label_prep`, `label_place`, `build_cell` on the fixture tile.
- `assets/fonts/`: bundled Noto Sans (OFL). `assets/icons/`: Carto POI icons pre-rendered to PNG; `assets/icons/README.md` says how to regenerate them.
- The old TypeScript game lives on the `typescript-version` branch; look there for ideas (street graph, walker, orders).

## Commands

```powershell
cargo build
cargo run
cargo test
cargo test --test tiles
cargo test --test live
$env:OSM_WALKER_BENCH="target/bench.txt"; cargo run --release   # frame time bench, output under target/
cargo frames                          # bench mode 3x in debug and release, median table vs the baseline
cargo frames -- --save-baseline       # same, then saves benches/frames-baseline.json
cargo bench                           # criterion headless benches; one with `cargo bench -- road_mesh`
cargo clippy --all-targets
cargo fmt
```

`tests/tiles.rs` and `tests/graph.rs` run offline against `tests/fixtures/` (`tests/graph.rs` merges the neighbouring Sofia tiles 14/9253/6039 and 14/9254/6039). `tests/live.rs` needs the network and a display: it downloads a real tile and runs the real app in smoke mode, then checks its screenshot, and runs bench mode.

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
