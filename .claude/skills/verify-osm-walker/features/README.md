# OSM Walker verification map

This directory is the maintained source for verifying what a user sees and does in OSM Walker. Read this index before driving the app, then use the matching feature file as the recipe. Every command is in [`../SKILL.md`](../SKILL.md).

## Baseline preconditions

- Doctor passes: no `osm_walker` process you did not start, a fresh `target\debug\osm_walker.exe`, and tiles reachable or cached.
- The app window may open on the user's screen. `scripts\hidden.ps1` is optional.
- Each run gets its own `target\verify\<run>\`. Session runs use it as the working directory, so `settings.json`, `debug_config.json` and `save.json` start absent (defaults: Show path on, debug window closed, Graph page, overlay off, no money, a random spawn).

## Driving conventions

- Pixel coordinates are logical pixels in the 800x600 window, origin top left; `session.ps1` clicks land right at any display scale. PNGs are larger by the scale (1000x750 at 125%), so multiply before you read a pixel.
- Wait about 20 s after launch before the first click. The app takes no input until the loading screen fades (it prints `map opened`).
- One click toggles. Count your clicks: two clicks on the same box leave it where it started.
- Treat commands as literal. In cmd, `set VAR=value&&` has no space before `&&`.

## Proof and skip reporting

- Smoke and bench proofs: the exit code (0), the log, and the PNGs. Open the PNGs with Read and say what they show.
- Session proofs: the session log (each `clicked x,y` line and `app still running after all steps`) plus the `files` output after each click.
- A normal-mode window can't be screenshotted on the hidden desktop: the capture comes back all black. Don't report a visual check of the bar or debug window as done. Prove it through the files, or leave it to the user and say so.
- Plain smoke spawns the player at random, so runs differ. Check features (player marker at the centre, purple route, labels), not exact pixels.

## Feature entry contract

Each feature file starts with an H1 title and one paragraph on the user-visible behavior, then four H2 sections in order: `Sub-features`, `How to get to it (user POV)`, `Driving it with hidden.ps1`, `Gotchas`.

## Features

- [Player spawn and camera](./player-spawn.md): the player appears on a street near the start, or where the last run left him, and the view follows him.
- [Walk and route path](./walk-route.md): he walks to random goals, and the remaining route draws in purple.
- [Show path toggle](./show-path.md): the bar's Path icon hides or shows the route, and is saved.
- [Esc menu](./esc-menu.md): Esc dims and pauses the game and offers Save and Quit.
- [Map across zooms](./map-zoom.md): Carto-style map rendering from z2 to z19 with labels and icons.
- [Debug window](./debug-window.md): the Debug button, its pages and saved switches (debug builds only).
