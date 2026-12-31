---
name: verify-osm-walker
description: Drive the real OSM Walker desktop app (Rust/macroquad, 800x600 logical window) and capture proof - smoke screenshots, bench PNGs and stats, clicks on the bar or debug UI with the settings files they write. Use to prove a change to drawing, the window, input, the bar, the debug UI, the walker, smoke or bench mode works in the real app, not only in cargo test.
---

# Verify OSM Walker

Run everything from the repo root in PowerShell. Put each run's evidence in its own `target\verify\<run>\`, and leave it there. The header of each script in `scripts/` has its usage.

```powershell
$s = ".claude\skills\verify-osm-walker\scripts"
& $s\doctor.ps1                                              # first: can the app be driven now?
& $s\check.ps1 -Window "esc_menu closing_"                   # fmt, clippy, tests, and these window tests (or all)
& $s\shots.ps1 -Out target\verify\<run> -Shots "p:panel,g:graph,e:panel:earn"
& $s\session.ps1 -Out target\verify\<run> -Steps "click:path;files"
& $s\hidden.ps1 -Log target\verify\<run>\bench.log -Cmd "set OSM_WALKER_BENCH=target\verify\<run>\bench.txt&& target\debug\osm_walker.exe"
```

On Linux there are `scripts/check.sh` (`check.sh all`, or `check.sh "esc_menu closing_"`) and `scripts/shots.sh`, both under Xvfb:

```bash
s=.claude/skills/verify-osm-walker/scripts
$s/check.sh warm                                             # a fresh container, first and in the background
$s/shots.sh target/verify/<run> "p:panel,e:panel:earn"       # add 480x360 for a small window
```

Pick the proof by what changed:

- **What the window shows:** `shots.ps1`, then open every PNG with Read and say what it shows. A shot with no page is the bare map.
- **What a click or key does:** the window tests in `tests/live.rs`, which press real keys and buttons; add one there for new behaviour. `session.ps1` is for a quick try.
- **The map at other zooms, or the frame time:** bench mode writes PNGs at z13, z14.5, z16 and z18; `OSM_WALKER_BENCH_OVERLAY=1` adds the street graph. For the pictures alone add `OSM_WALKER_BENCH_FRAMES=1`; its frame times mean nothing.
- **A small window:** `OSM_WALKER_SMOKE_SIZE=480x360`, for the game and the editor.
- **The editor:** `OSM_WALKER_EDITOR_SHOT`, whose options are at `SHOT_ENV` in `src/editor.rs`. Always set `OSM_WALKER_CONDITIONS=<file>`, `OSM_WALKER_SHOPS=<file>`, `OSM_WALKER_RESTAURANTS=<file>`, `OSM_WALKER_ITEMS=<file>`, `OSM_WALKER_GAMEPLAY=<file>` and `OSM_WALKER_POIS=<file>` as well, or its clicks change the game's own data.

## What surprises

- A normal-mode window can't be captured: the picture comes back black. The proof there is the files it writes (`settings.json`, `debug_config.json`, `save.json`), which are written only on change, so a file that appears without a change is a bug too.
- Pixels are logical: multiply by the display scale before you read one from a PNG.
- Without a `save.json` in the working directory the spawn is random, so compare features (a blue dot in the centre, a blue route, labels), never whole pictures.
- In `cmd`, write `set VAR=value&&` with no space before `&&`, or the space ends up in the value.
- Parking icons are nearly the overlay's bridge blue: count magenta to tell whether the overlay is on.
- A cold tile cache can use up the 60 s smoke timeout. Run it again before you call it a bug.
- Stop only a process you started, by its id: another `osm_walker` is the user's own window.
- Windows may open on the user's screen (allowed on 2026-12-24). `hidden.ps1` keeps them off it, and the real mouse out of the run.
