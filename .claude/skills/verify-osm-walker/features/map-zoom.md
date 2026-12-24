# Map across zooms

The map draws OpenFreeMap vector tiles in the OSM Carto look at every zoom: landcover, water, buildings, roads with casings, bridges and tunnels, railways, and labels in the local (Cyrillic) names, with POI icons. Above z14 it scales the z14 tiles.

## Sub-features

- `render-low` draws the country and region view (z13).
- `render-mid` draws streets with names and casings (z14.5, z16).
- `render-high` draws buildings, POI icons and scaled tiles (z18).
- `overlay` draws the debug street graph (magenta ground, blue bridge, green tunnel, red incomplete) over the map (debug build).
- `frame-time` keeps the average frame time at or under 16.7 ms (60 fps).

## How to get to it (user POV)

- Zoom with the mouse wheel. After spawn, it zooms around the player. Ctrl + plus and Ctrl + minus zoom one 0.25 step around the window centre.

## Driving it with hidden.ps1

Preconditions:

- Doctor passes. Leave a few minutes for a debug bench.

- **Fly the zooms.** `hidden.ps1 -Log target\verify\<run>\bench.log -Cmd "set OSM_WALKER_BENCH=target\verify\<run>\bench.txt&& target\debug\osm_walker.exe"`. It exits 0. `bench.txt`, `bench_z13.png`, `bench_z14.5.png`, `bench_z16.png` and `bench_z18.png` exist.
- **Look.** Read each PNG: Carto colours, street names along roads, icons at z16 and z18, and no magenta graph lines.
- **Overlay.** Same command with `set OSM_WALKER_BENCH_OVERLAY=1&& ` added before the bench variable. The z14.5 and z16 PNGs show magenta graph edges and node dots.
- **Frame time.** `bench.txt` has one `z<zoom> avg/p95/max` line per step. The overall `avg` (second line) should be at or under 16.7; the zoom lines only show where the time goes. `cargo frames` compares against `benches/frames-baseline.json`; run it through `hidden.ps1` as well.

## Gotchas

- The bench flies around a random spawn, so tile counts and timings vary between runs. Compare medians (`cargo frames`), not one run.
- The bench turns vsync off. Its frame times are not what a user sees at 60 Hz.
- Parking icons are close to the overlay's bridge blue. Count magenta pixels when you check that the overlay is off.
