# Esc menu

Esc opens a small card in the middle of the window with Save, Quit and a line that says how many seconds ago the last save was. Everything behind it is dimmed, the player stands still, and nothing else takes input until it closes. Save keeps it open. Quit saves and always exits, even when saving fails.

## Sub-features

- `menu-open-close`: Esc toggles it; a click outside the card only closes it. While a pathfind pick is waiting or a number field has focus, Esc cancels that instead.
- `menu-save`: the Save button or Enter writes the whole `save.json`. If the write fails the line reads "Could not save". Before the player has spawned Save is disabled and the line reads "Nothing new to save".
- `menu-quit`: the Quit button exits 0, like the window's X.
- `menu-pause`: no walking, earning or autosave while it is open; tiles go on loading.

## How to get to it (user POV)

- Press Esc at any time, also while the map is still loading.

## Driving it with hidden.ps1

Preconditions:

- Doctor passes. The debug build is fresh.

- **See it.** `shots.ps1 -Out target\verify\<run> -Shots "m:menu"`. Read `m.png`: a white card in the centre with a blue Save, a white Quit and "Saved 23 seconds ago" under them, over a dimmed map and dimmed chrome.
- **Use it.** `check.ps1 -Window "esc_menu closing_ clicking_panel debug_window_tabs"`. The tests in `tests/live.rs` press the real keys and buttons and read `save.json`, `settings.json`, `debug_config.json` and the exit code.

## Gotchas

- `session.ps1` posts clicks only, so it can't open the menu.
- Smoke UI shots ignore keys and clicks, and with `menu` the player still walks: the shot waits for his route.
- The line's age is frozen in the shot. The texts for every age are unit tested in `src/menu.rs`.
