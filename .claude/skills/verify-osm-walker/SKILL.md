---
name: verify-osm-walker
description: Drive the real OSM Walker desktop app (Rust/macroquad, 800x600 logical window) and capture proof - smoke screenshots, bench PNGs and stats, clicks on the bar or debug UI with the settings files they write. Use to prove a change to drawing, the window, input, the bar, the debug UI, the walker, smoke or bench mode works in the real app, not only in cargo test.
---

# Verify OSM Walker

The app is a single desktop window. There is no web UI, API or CLI surface. Three ways in:

- **Smoke mode** (`OSM_WALKER_SMOKE_SCREENSHOT=<png>`): the app waits until the player has spawned and every tile in or within 256 px of the window is ready, saves one screenshot from the GPU (800x600 times the display scale: 1000x750 at 125%), and exits (0 ok; 1 on a failed tile, no street node near the start, or the 60 s timeout). This is the only way to get a picture of the normal view.
- **Smoke UI** (add `OSM_WALKER_SMOKE_UI=panel` to smoke mode): also draws the bar (money, goal, Follow and Path), the FPS text in the attribution strip and the Debug pill, and waits until the player has a route before the shot. A debug page name (`graph`, `pathfind`, `tiles`, `areas`) also opens the debug window on that page; it is hand-drawn, so it is in the shot. `menu` shows the Esc menu over the dimmed window, its line frozen at "Saved 23 seconds ago". `loading` and `load_failed` show only the loading screen, frozen at 17 of 41 tiles; they save at once, with no tiles or network. Use this for every design screenshot. It starts where the `save.json` in its working directory left the player (it never writes it); with none, at random.
- **Editor** (`osm_walker.exe editor`, 1280x720): add `OSM_WALKER_SMOKE_SCREENSHOT` for a picture, with `OSM_WALKER_EDITOR_SHOT` for what it shows, for example `neighbourhoods;z=13;mouse=500,560` or `ж.к. Лозенец;debug=areas` (all options are in the doc comment of `SHOT_ENV` in `src/editor.rs`). Without them it is the normal editor: it prints `editor opened` when it takes input, and its proof is the conditions file. **Always set `OSM_WALKER_CONDITIONS=<file>`**, or its clicks change the game's own data. The window test `the_editor_saves` drives it.
- **Bench mode** (`OSM_WALKER_BENCH=<txt>`): flies zoom 2 to 19 around the spawn, writes frame stats to the file and `<stem>_z13.png`, `_z14.5.png`, `_z16.png`, `_z18.png` next to it, exits 0. Add `OSM_WALKER_BENCH_OVERLAY=1` (debug build) to force the street-graph overlay on.
- **Session** (`scripts/session.ps1`): normal mode, with posted mouse clicks at window pixels. Its proof is files and the exit state, not pixels. Screenshots of a normal-mode window come out all black (PrintWindow can't read the OpenGL surface on a hidden desktop). Plain smoke and bench mode hide the bar and the debug UI, so clicks on them can only be proven by the files they write: `settings.json` (Follow and Path), `debug_config.json` (debug UI) and `save.json` (the player).

App and console windows may open on the user's screen, from any tool (the user allowed it on 2026-12-24). `scripts/hidden.ps1` is optional: it runs a command on a separate invisible desktop, where the real mouse and keyboard can't disturb a run. The commands below use it for that and for its log; every one also works without it.

All commands below run from the repo root in PowerShell. Every run writes its evidence to `target\verify\<run>\` (gitignored). Pick a new `<run>` name each time, such as `20261220-show-path`.

## Launch

Build first. A running `osm_walker.exe` locks `target\debug\osm_walker.exe`, so run Doctor before you build.

```powershell
cargo build
```

Use `cargo build --release` and `target\release\osm_walker.exe` only for release-only behavior. Debug is the default, and only debug has the debug UI and the bench overlay.

Smoke (ready = the process exits 0 and the PNG exists; takes ~5-30 s with a warm tile cache):

```powershell
& .claude\skills\verify-osm-walker\scripts\hidden.ps1 -Log target\verify\<run>\smoke.log -Cmd "set OSM_WALKER_SMOKE_SCREENSHOT=target\verify\<run>\smoke.png&& target\debug\osm_walker.exe"
```

Bench (debug takes a few minutes; ready = exit 0 plus the txt and four PNGs):

```powershell
& .claude\skills\verify-osm-walker\scripts\hidden.ps1 -Log target\verify\<run>\bench.log -Cmd "set OSM_WALKER_BENCH=target\verify\<run>\bench.txt&& target\debug\osm_walker.exe"
```

Write `set VAR=value&&` with no space before `&&`, or cmd puts a trailing space into the value.

Session (normal mode, clicks; the script waits for the window titled `OSM Walker`, runs the steps, then kills only the process it started):

```powershell
& .claude\skills\verify-osm-walker\scripts\hidden.ps1 -Log target\verify\<run>\session.log -Cmd "powershell -NoProfile -ExecutionPolicy Bypass -File .claude\skills\verify-osm-walker\scripts\session.ps1 -Out target\verify\<run> -Steps `"wait:20;click:656,36;wait:1;files`""
```

Steps are separated by `;`: `wait:<s>`, `click:<x>,<y>` (logical pixels at any display scale; the window is 800x600, origin top left), `files` (prints `settings.json` and `debug_config.json` from the run folder). The app runs with `target\verify\<run>` as its working directory, so in a new `<run>` it starts from defaults (no `settings.json`, `debug_config.json` or `save.json`) and never touches the repo's own copies. It is stopped by a kill, not closed, so `save.json` there holds only the save made at the spawn, the last arrival or the 60 s autosave. The repo's `cache\` is linked in for the session and unlinked afterwards. Wait about 20 s before the first click: the app takes no input until the loading screen fades. The script exits 1 and prints `FAILED: ...` if the window never appears or the app dies before the steps finish.

The first launch on a cold `cache\tiles` downloads from `https://tiles.openfreemap.org`; later ones read the cache.

## Doctor

Read-only. Run it first, and again whenever a run fails strangely.

```powershell
Get-Process osm_walker -ErrorAction SilentlyContinue | Select-Object Id, Path, StartTime
(Get-Item target\debug\osm_walker.exe).LastWriteTime; (Get-ChildItem src -Recurse -File | Measure-Object LastWriteTime -Maximum).Maximum
(Invoke-WebRequest https://tiles.openfreemap.org/planet -UseBasicParsing -TimeoutSec 10).StatusCode
```

Worth driving when: no `osm_walker` process is listed (if one is, it is either the user's own window, which you leave alone and ask about, or one you started, which you stop by its Id); the exe is newer than the newest file in `src`, or you rebuild; the TileJSON answers 200 (or every tile you need is already in `cache\tiles`).

## Drive

Window landmarks (800x600 logical pixels, from `src/game_panel.rs`, `src/debug_ui.rs`, `tests/live.rs`):

| Target | Pixel | Effect |
|---|---|---|
| Bar "Path" icon (32x32, x 640-672, y 20-52) | `656,36` | toggles the route; writes `settings.json` |
| Bar "Follow" icon (x 600-632, y 20-52) | `616,36` | toggles the camera between Follow and Free; writes `settings.json` (turning it on brings the view back to the player) |
| Bar, the goal (the bar is x 120-680, y 12-60) | `300,28` | nothing (no file written) |
| Map centre | `400,300` | nothing after spawn while following (a drag there pans in Free) |
| "Debug" pill (debug build) | `766,16` | opens the debug window under the bar (x 488-788 from y 92); the pill hides while it is open |
| Debug window close (X) | `762,118` | closes the window |
| Debug page tabs Graph / Pathfind / Tiles / Areas | `537,156` / `604,156` / `672,156` / `739,156` | switch the page; writes `debug_config.json` |
| Graph "Show roads and nodes" / Tiles "Show tiles" / Areas "Show neighbourhoods" switch | `638,198` | toggles it; writes `debug_config.json` |
| Esc menu, once Esc has opened it: Save / Quit | `367,290` / `432,290` | Save writes `save.json` and keeps the menu open; Quit saves and exits 0. A click outside the card (x 327-473, y 264-336) only closes the menu |

`session.ps1` posts no keys, so it can't open the Esc menu: drive it with the window tests (see [`features/esc-menu.md`](features/esc-menu.md)).

The debug window is hand-drawn (`src/ui.rs` `Column`) with no accessible handles. Its body starts at y 184 and lays out top-down from `src/debug_ui.rs`; read other controls' places there (or from a smoke UI shot) before you click them, and check the result through `debug_config.json`.

Per-feature journeys are in [`features/README.md`](features/README.md). A proof that drives one entry point is incomplete when the map lists others.

## Evidence

Everything goes in `target\verify\<run>\`: the PNGs, `bench.txt`, the `*.log` from `hidden.ps1` (it holds the app's stderr and the session's step trace), and the run's `settings.json` / `debug_config.json`. Read PNGs with the Read tool. For pixel checks, reuse the colours in `src/style.rs` (`ACCENT`, `GRAPH_*`) and the counting helpers in `tests/live.rs` (`player_pixels`, `graph_pixels`).

Proof standards:

- Drive the real path: the real exe, posted clicks, the env-var modes the app ships. Never call internal setters or add a test-only hook to make a journey pass.
- Capture the action and the result: the session log (clicks done) plus the file the click wrote, or the smoke PNG plus its exit code.
- Check side effects next to what's visible: `settings.json` and `debug_config.json` are written only on change, so a file that appears without a change is a bug too.
- Plain smoke and bench spawn the player at a random node, so two runs never give the same picture. Compare features (player at the centre, purple route, labels), not whole images.

## Cleanup

`session.ps1` stops the process it started and drops its `cache` link itself. Smoke and bench exit on their own. If a run hung, stop only the Id you started:

```powershell
Stop-Process -Id <pid you started> -Force
```

Never kill by process name: the user may have their own window open. Leave `target\verify\<run>\` in place. It is the evidence. Delete old run folders only when the user asks.

## Helpers

- `scripts/hidden.ps1 -Cmd "<cmd.exe command>" -Log <file> [-Cwd <dir>]`: runs the command on the hidden desktop `osm-walker-verify`, writes its stdout and stderr to the log, prints the log, and exits with the command's code.
- `scripts/session.ps1 -Out <dir> -Steps "<steps>" [-Exe target\release\osm_walker.exe]`: the normal-mode click driver above. It opens the app on the desktop it runs on: the visible one, or the hidden one inside `hidden.ps1`.
- `scripts/check.ps1 [-Window all | "<live test names>"] [-Out <dir>]`: fmt, clippy with warnings as errors, and `cargo test`, each with its time and result; full logs in `-Out` (`target\verify\check`). Names run only those window tests, `all` runs every one.
- `scripts/shots.ps1 -Out <dir> -Shots "<name>[:<ui page>[:earn]],..." [-Jobs 4]`: takes several smoke shots at once. Use it for more than one shot, for example `-Shots "p1:panel,g:graph,t:tiles,e:panel:earn"`.
- In every mode the app prints `player spawned` to stderr when he spawns, and in normal mode `map opened` when the loading screen starts to fade: wait for that one before the first click or key instead of a fixed time. `OSM_WALKER_NEAR_GOAL=1` picks goals within 50 m, so an arrival takes seconds.
- The full window test suite:

```powershell
& .claude\skills\verify-osm-walker\scripts\hidden.ps1 -Log target\verify\<run>\live.log -Cmd "set OSM_WALKER_WINDOW_TESTS=1&& cargo test --test live"
```
