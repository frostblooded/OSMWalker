# Walk and route path

The player picks a random goal node, waits for a route, and walks it at 10 m/s. With Show path on, the rest of his route draws as a blue line with a ring on the goal, or an edge marker pointing at it while it is off screen or under the UI. The bar (top centre) shows the money, "near" or "in" when the goal has no street of its own, the street or place name (or lat/lon) and the distance and time left ("1.90 km · 3 min"), or "Finding route…" while he searches, with a line under them for the share of the way walked. On arrival the bar opens for about a second, tinted, with "Arrived" and "+10 €".

## Sub-features

- `walk-goal` picks a new goal on arrival or when a route fails.
- `walk-path` draws the remaining route, 5 px, in `style::ACCENT` blue with a white casing, with a ring or edge marker for the goal.
- `walk-goal-text` shows the goal, the route length, the time left and the progress in the bar.
- `walk-arrival` opens and tints the bar and adds 10 € to the money.

## How to get to it (user POV)

- Start the app and wait. The player starts walking on his own.

## Driving it with hidden.ps1

Preconditions:

- Doctor passes.

- **Route drawn.** Run smoke as in [player-spawn](./player-spawn.md). Smoke always draws the path. Read `smoke.png`: a blue line runs from the centre dot along streets, with a ring on the goal or an edge marker pointing at it. If the player was still searching when the frame was saved, there is no line. Rerun once before you call it missing.
- **Keeps walking.** Session `-Steps "wait:60"`. The log ends with `app still running after all steps`, so the app did not crash while he walked for a minute.

## Gotchas

- Normal-mode captures come back black on the hidden desktop, and plain smoke hides the bar. See `walk-goal-text` in a smoke UI shot (`OSM_WALKER_SMOKE_UI=panel`), and `walk-arrival` with `OSM_WALKER_SMOKE_EARN=1` as well; the texts are also covered by unit tests in `src/walker.rs` (`goal_text`, `distance_text`, `time_text`).
- A long search can leave him standing still for a while. That is the design ("stands still until a route arrives"), not a hang.
