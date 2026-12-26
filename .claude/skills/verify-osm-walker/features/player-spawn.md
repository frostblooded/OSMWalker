# Player spawn and camera

The first time the app starts, it loads the streets within 1 km of central Sofia and spawns the player, a blue dot, on a random walkable node. Later starts put him back where he was when the game was closed, with the same goal. From then on, the camera keeps him in the centre of the window.

## Sub-features

- `spawn-node` puts the player on a street node within 1 km of the start (42.6977, 23.3219).
- `spawn-random` puts him at a different node on each launch without a saved position (plain smoke and bench never read the save).
- `spawn-resume` puts him back at the position in `save.json`, walking to the goal in it, with the share of the way already walked. The app writes the file at the spawn, on every arrival, every 60 s, on Save in the [Esc menu](./esc-menu.md) and when it is closed.
- `camera-follow` keeps the view centred on him.
- `loading-screen` covers the window in normal mode until he has spawned and every map tile around him is ready, with his walk along a short route as the progress. Then it fades and the app prints `map opened`.
- `loading-failed` shows "Could not load the map" and Retry when he can't spawn. The save is kept.
- `spawn-fail` makes smoke and bench mode exit 1 when no street node is in reach.

## How to get to it (user POV)

- Start the app. The loading screen shows until the nearby tiles have loaded, then the map with the player.

## Driving it with hidden.ps1

Preconditions:

- Doctor passes. The debug build is fresh.

- **Launch smoke.** Start the app in smoke mode: `hidden.ps1 -Log target\verify\<run>\smoke.log -Cmd "set OSM_WALKER_SMOKE_SCREENSHOT=target\verify\<run>\smoke.png&& target\debug\osm_walker.exe"`. It exits 0 and `smoke.png` exists.
- **See the player.** Read `smoke.png`. A blue dot (`style::PLAYER`) sits at the centre (400,300), on a street, with the map drawn around it.
- **Randomness.** Run smoke a second time into `smoke2.png`. The map around the dot is different.
- **Resume.** `cargo test --test live closing` with `OSM_WALKER_WINDOW_TESTS=1` closes the window, reads `save.json` and starts again from it. `session.ps1` can't show it: it kills the app, which saves nothing at that moment.
- **Loading screen.** Smoke UI pages `loading` and `load_failed` (offline, at once) show its two states. `cargo test --test live retry_loads` drives a failed start and Retry.
- **Full check.** `tests/live.rs` has `app_renders_streets_in_a_window` and `smoke_spawns_the_player_at_a_random_node`. Run the live suite through `hidden.ps1` (see SKILL.md Helpers).

## Gotchas

- The smoke screenshot has no FPS counter, bar or debug button: smoke mode hides them.
- A cold tile cache can take most of the 60 s smoke timeout. A timeout exits 1 with `smoke: tiles did not load within 60s` in the log. Rerun with the cache warm before you call it a bug.
- The player may start walking before the screenshot is taken. He is still at the centre, because the camera follows him.
