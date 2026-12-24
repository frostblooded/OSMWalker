# Show path toggle

The "Path" switch at the right of the game panel's last row (bottom left) turns the blue route line on or off. The Follow | Free camera control shares the row on its left. Both are saved to `settings.json` in the working directory, only when one changes, and read again at the next start.

## Sub-features

- `toggle` flips the path with a left click anywhere on the "Path" label or switch (x 160-248, y 544-576).
- `persist` writes `settings.json` only on a change, as `{"camera": "follow"|"free", "show_path": <bool>}`.
- `no-leak` keeps clicks on the panel text or the map from changing the settings.

## How to get to it (user POV)

- Click "Path" at the bottom right of the game panel, once the player has spawned.

## Driving it with hidden.ps1

Preconditions:

- Doctor passes. The run folder has no `settings.json` (a fresh `<run>`), so the path starts on and the camera on Follow.

- **Map click is ignored.** Step `click:400,300;files`. `settings.json (absent)`.
- **Text click is ignored.** Step `click:40,524;files`. Still absent.
- **Turn it off.** Step `click:220,560;wait:1;files`. `settings.json` holds `"camera": "follow"` and `"show_path": false`.
- **Turn it on.** Step `click:220,560;wait:1;files`. It holds `"show_path": true`.
- **Whole journey:** session `-Steps "wait:20;click:400,300;files;click:40,524;files;click:220,560;wait:1;files;click:220,560;wait:1;files"`. The log shows absent, absent, false, true, then `app still running after all steps`.
- **Camera:** `click:118,560` (Free) and `click:57,560` (Follow) write `"camera": "free"` and `"follow"`.

## Gotchas

- Clicking before the player spawns hits the map, because the panel isn't shown yet. Keep the 20 s wait.
- Smoke and bench mode never read or write `settings.json`, and smoke always draws the path and follows the player. You can't prove the line disappears from a picture. The file is the proof, and `tests/live.rs::clicking_panel_controls_toggles_and_saves_them` covers Free, Path and Follow.
- The panel is bottom-anchored, so y 560 is on the last row whether it shows a goal or "No goal".
