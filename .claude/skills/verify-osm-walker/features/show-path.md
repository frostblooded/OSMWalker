# Show path toggle

The Path icon at the right end of the bar (top centre) turns the blue route line on or off. The Follow icon left of it does the same for the camera: on follows the player, off (Free) leaves the view still. Both are saved to `settings.json` in the working directory, only when one changes, and read again at the next start.

## Sub-features

- `toggle` flips the path with a left click on the Path icon (x 640-672, y 20-52).
- `persist` writes `settings.json` only on a change, as `{"camera": "follow"|"free", "show_path": <bool>}`.
- `no-leak` keeps clicks on the rest of the bar or the map from changing the settings.

## How to get to it (user POV)

- Click the Path icon at the right end of the bar, once the player has spawned.

## Driving it with hidden.ps1

Preconditions:

- Doctor passes. The run folder has no `settings.json` (a fresh `<run>`), so the path starts on and the camera on Follow.

- **Map click is ignored.** Step `click:400,300;files`. `settings.json (absent)`.
- **A click on the goal is ignored.** Step `click:300,28;files`. Still absent.
- **Turn it off.** Step `click:656,36;wait:1;files`. `settings.json` holds `"camera": "follow"` and `"show_path": false`.
- **Turn it on.** Step `click:656,36;wait:1;files`. It holds `"show_path": true`.
- **Whole journey:** session `-Steps "wait:20;click:400,300;files;click:300,28;files;click:656,36;wait:1;files;click:656,36;wait:1;files"`. The log shows absent, absent, false, true, then `app still running after all steps`.
- **Camera:** two clicks at `616,36` write `"camera": "free"`, then `"follow"`.

## Gotchas

- Clicking before the player spawns hits the map, because the bar isn't shown yet. Keep the 20 s wait.
- Smoke and bench mode never read or write `settings.json`, and smoke always draws the path and follows the player. You can't prove the line disappears from a picture. The file is the proof, and `tests/live.rs::clicking_the_bar_icons_toggles_and_saves_them` covers Follow and Path.
- The bar never moves with the goal, the money or the debug window, so the icons stay at these places in an 800x600 window.
