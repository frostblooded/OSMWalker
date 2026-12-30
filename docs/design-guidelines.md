# Design guidelines

How UI is placed and styled in OSM Walker today. The maintainer asked for a redesign from the ground up on 2026-12-28, so these rules do not bind a new design; the look they pick replaces them (`docs/game-ui.md`, "Course"). These rules decide where things go and how much weight they get. `docs/design-system.md` decides what they look like (colours, type, shapes, components) once a look is picked. `docs/game-ui.md` and `docs/game-visuals.md` hold the research and the designer's checklists. Adapted on 2026-12-20 from the rules settled on the maintainer's other project, Guessdle.

## The maintainer's taste (settled)

- Less space on chrome. The map and the walker are the game, and they are the focus.
- No row or box that holds a single control when it can join a neighbour.
- Icons over text for familiar actions. Fewer buttons, and fewer button roles.
- Always show before and after screenshots of a UI change.
- When a UI change can be done more than one clear way, show 1 to 3 proposals first, as many as make sense (see "Proposals").

## Surfaces in this app

The app is one 800x600 (logical pixels) macroquad window (resizable). Everything that is not the map is chrome:

- **The bar**: top left. The money, what he does or where he goes with the distance, time and progress, the game's only view controls (Follow and Path), and the button that opens the Esc menu.
- **Corner chrome**: one line bottom left with the attribution, FPS and zoom. Quiet, never competing with the bar.
- **Side panel**: docked right, with two pages, the shop and the orders, each opened by an always-white tab on the right edge. The orders page is the one thing that comes by itself, as he has 10 seconds to pick; it goes back to what was there once an order is taken. After it changed by itself it takes no press until the mouse moves, so a press meant for something else never takes an order. The map's centre moves into what it leaves free, and the game goes on beside it.
- **Map marks**: the player marker, the walk route, the client or the edge marker, the shops and restaurants in open areas, the gray over closed ones with its line, the marks in them and the open sign. They sit on the map and must read on every Carto colour (roads, parks, water, buildings) at every zoom.
- **Debug window**: debug builds only, top right, behind the "Debug" button. A tool for the maintainer; dense is fine, but it follows the same system.
- **Esc menu**: window centre, only while open. The one surface that may dim the map, because the game is paused. Only it, the loading screen, the open sign of an area and, in a small window, the side panel may cover the player.
- **Loading screen**: the whole window at startup, until the player has spawned and the map around him is ready. No other chrome shows with it. It is opaque except in its 200 ms fade.
- **Editor** (`cargo run editor`): the map left, the property panel right. The Debug button sits at the map's right edge, not the window's, and the bottom line at its left. Its parts are in `docs/editor-design-system.md`.

Map labels slide under the chrome, like roads and buildings; never hide a label because chrome covers it, or it flickers while panning. An area's mark never moves against the map, so it may; a sign comes and goes, so it covers labels and hides none. While areas are shown, the map's own labels are hidden. So every chrome surface is opaque. A new chrome element adds its rect to `blocked` in `src/main.rs`, which keeps the edge goal marker clear of it, except the Esc menu and the loading screen, which lie over everything.

## Focus

- The map is the main task. Chrome takes the least room that still reads at a glance.
- Three type sizes across all chrome, plus two larger ones for the shop's figures. Rank with colour and weight, not more sizes.
- At most one prominent (filled) control in view. Everything else is quiet. In the game it is the shop's "Go to shop after this order" or Take on the best order, beside the prices, in the shop and on the open sign of an area for sale, which are all filled because buying is what they are for; the tabs stay white. The Esc menu dims it.
- Status (goal, distance, searching) is a compact line or chip next to what it describes, never a full-width block.

## Grouping and placement

- Put a control next to the thing it acts on. Walk status (money, goal, distance) and the controls that change the map view (Follow, Path) share the bar: the status first, the view controls right, and the menu button last; debug controls go in the debug window (never loose on the map).
- Group with space first. Use a surface (card) only when space cannot separate a group from the map, which over a busy map is usually needed for text: a solid surface keeps text legible.
- Places have fixed jobs: top left the bar, top right Debug, the right edge the side panel and its tabs, bottom left attribution, FPS and zoom. The rest belongs to the map. Keep each element in the same place whatever state the game is in, so the eye learns it. One exception: the goal's left edge shifts when the money gains a digit or the save warning shows.
- Within a row, the primary group starts at the left, utilities end at the right.

## Icons and labels

- Familiar actions (show/hide, close, settings, pause, recenter) are icon buttons. Text only for the primary action or when no clear icon exists (if it takes more than a few seconds to think of one, it has none).
- macroquad has no icon font. Icons are drawn by hand from simple shapes, one icon per action across the whole app.
- An icon-only control shows its name in a tooltip on hover.
- Labels are a last resort: "913 m" with a route icon, not "Route: 913 m".
- All player-visible text goes through `LabelFont`, so Cyrillic street names render. macroquad's `root_ui` has no Cyrillic: never use it for player-facing text.

## Density

- Chrome fits on one row per place. Only the bar may take a second row: for a moment on arrival, and always while it is under 500 wide.
- Never give a single control its own row or box when it can join a neighbour.
- Show a control only when it applies. The bar's Follow, Path and menu button and the panel's tabs are the exception: they stay, so they never move under the mouse. So is the shop's trip button, which is disabled while the cart is empty.
- Shorten text: drop words the context gives.

## Spacing and size

- Spacing scale: 4 px steps, using only 4, 8, 12, 16, 24. Gaps inside a group are smaller than gaps between groups.
- Controls never touch: at least 4 px apart, 8 px between controls in a group.
- Hit targets: at least 24x24 px with the mouse; 28 px or more for the main controls.
- Every chrome rect comes from a layout function that returns rects, so tests can check them (no overlap, no controls under 4 px apart, nothing off screen at 800x600 or at a small window).

## Over the map

- Text on chrome sits on a solid surface with at least 4.5:1 contrast. Map marks (player, route, goal) need 3:1 against the Carto colours they cross; use a contrasting casing or halo.
- Chrome casts a soft shadow or has a hairline edge so it separates from a light map; it never hides more of the map than it needs.
- The player's marks must not be confused with Carto colours (route vs roads, goal vs POIs).

## Proposals

When a UI change can be done in more than one clear way, show them before building, 1 to 3 proposals and never one added only to fill the number: throwaway HTML mockups over a real screenshot (`OSM_WALKER_SMOKE_UI`, see `.claude/skills/verify-osm-walker/SKILL.md`), behind one switcher, each labelled, with a recommendation. Build only the one the maintainer picks. When the change follows directly from these rules or the design system, one mockup is enough; the maintainer still sees and approves it before any code (`CLAUDE.md`, UI work).

## Proof

Every UI change ships with before and after screenshots of the real app (smoke mode with `OSM_WALKER_SMOKE_UI`) and a `game-visuals-designer` review that approves them.

## Sources

The research behind these rules, with links, is in `docs/game-ui.md`.
