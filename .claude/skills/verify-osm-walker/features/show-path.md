# Show path toggle

The "Show path" checkbox at the top of the game panel (bottom left, above the attribution) turns the purple route line on or off. The choice is saved to `settings.json` in the working directory, only when it changes, and it is read again at the next start.

## Sub-features

- `toggle` flips Show path with a left click on the checkbox row.
- `persist` writes `settings.json` only on a change, as `{"show_path": <bool>}`.
- `no-leak` keeps clicks on the panel text or the map from changing the setting.

## How to get to it (user POV)

- Click the checkbox row at the top of the game panel, once the player has spawned.

## Driving it with hidden.ps1

Preconditions:

- Doctor passes. The run folder has no `settings.json` (a fresh `<run>`), so Show path starts on.

- **Map click is ignored.** Step `click:400,300;files`. `settings.json (absent)`.
- **Text click is ignored.** Step `click:12,562;files`. Still absent.
- **Turn it off.** Step `click:12,529;wait:1;files`. `settings.json` holds `"show_path": false`.
- **Turn it on.** Step `click:12,529;wait:1;files`. It holds `"show_path": true`.
- **Whole journey:** session `-Steps "wait:20;click:400,300;files;click:12,562;files;click:12,529;wait:1;files;click:12,529;wait:1;files"`. The log shows absent, absent, false, true, then `app still running after all steps`.

## Gotchas

- Clicking before the player spawns hits the map, because the panel isn't shown yet. Keep the 20 s wait.
- Smoke and bench mode never read or write `settings.json`, and smoke always draws the path. You can't prove the line disappears from a picture. The file is the proof, and `tests/live.rs::clicking_show_path_toggles_and_saves_it` covers the same journey.
- y 529 is on the checkbox row whether the panel shows 2 or 3 rows.
