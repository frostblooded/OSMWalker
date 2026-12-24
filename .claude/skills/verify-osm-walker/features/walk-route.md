# Walk and route path

The player picks a random goal node, waits for a route, and walks it at 10 m/s. With Show path on, the rest of his route draws as a blue line with a ring on the goal, or an edge marker pointing at it while it is off screen or under the UI. The game panel shows "GOAL", "GOAL NEAR" or "GOAL IN" with the street or place name (or lat/lon) and the distance and time left ("1.90 km · 3 min"), or "Finding route…" while he searches.

## Sub-features

- `walk-goal` picks a new goal on arrival or when a route fails.
- `walk-path` draws the remaining route, 5 px, in `style::ACCENT` blue with a white casing, with a ring or edge marker for the goal.
- `walk-panel` shows the goal, the route length and the time left in the game panel.

## How to get to it (user POV)

- Start the app and wait. The player starts walking on his own.

## Driving it with hidden.ps1

Preconditions:

- Doctor passes.

- **Route drawn.** Run smoke as in [player-spawn](./player-spawn.md). Smoke always draws the path. Read `smoke.png`: a blue line runs from the centre dot along streets, with a ring on the goal or an edge marker pointing at it. If the player was still searching when the frame was saved, there is no line. Rerun once before you call it missing.
- **Keeps walking.** Session `-Steps "wait:60"`. The log ends with `app still running after all steps`, so the app did not crash while he walked for a minute.

## Gotchas

- The game panel text can't be read from the hidden desktop (normal-mode captures come back black), and smoke hides the panel. Don't report `walk-panel` as verified by a screenshot. Leave it to the user's eye, or to unit tests in `src/walker.rs` (`goal_text`, `distance_text`, `time_text`).
- A long search can leave him standing still for a while. That is the design ("stands still until a route arrives"), not a hang.
