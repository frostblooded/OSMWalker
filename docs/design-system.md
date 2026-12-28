# Design system

What OSM Walker's UI looks like: colours, type, shapes and components. `docs/design-guidelines.md` decides where things go; this file decides how they look. Picked on 2026-12-20 from three mockups: direction A, "Clean cards" (white rounded cards with a soft shadow, one blue accent, light map marks). The mockups are on the design canvas "OSM Walker UI redesign: 3 directions".

All values are in logical pixels at the 800x600 window; Windows' display scale multiplies them. All colours live in `src/style.rs` under these names. `tests/repo_rules.rs` checks this table against it, the contrasts, and that chrome uses no raw colour or type size.

## Colour

| Token | Value | Use |
|---|---|---|
| `SURFACE` | `#ffffff` | Cards, the bar, debug window, hover card, buttons, Debug pill, attribution strip, loading screen |
| `TEXT` | `#1f2933` | Main text, values, the Shop button's badge, shops on the map |
| `TEXT_MUTED` | `#44505c` | Secondary values, FPS, unselected tabs |
| `TEXT_SUBTLE` | `#5f6b77` | Section headings, units, time left, "near" and "in" before a goal name, the loading screen's tile count (4.5:1 on white) |
| `HAIRLINE` | `#e4e7eb` | Dividers, progress track, the way left on the loading screen |
| `CONTROL_BORDER` | `#cfd5dc` | Button and field borders |
| `SWITCH_OFF` | `#8a96a3` | Switch track when off (3:1 on white) |
| `TRACK` | `#eef1f4` | Segmented control track, hovered buttons and rows, disabled buttons |
| `ACCENT` | `#1a73e8` | Walk route, edge goal marker wedge, player, switch on, primary button, the Shop button, progress fill, a shop being placed in the editor, arrival check, edge of a hovered icon toggle that is on, the way walked on the loading screen |
| `ACCENT_STRONG` | `#0b57d0` | Text and icons on `ACCENT_TINT` (armed state, icon toggles that are on, the Shop button while its card is open, arrival) |
| `ACCENT_TINT` | `#e8f0fe` | Armed button fill (waiting for a map click), icon toggles that are on, the Shop button while its card is open, the bar on arrival, selected text in a field |
| `SHADOW` | `#000000` | Faked shadow layers (see Elevation) |
| `SCRIM` | `#000000` | Dim behind the Esc menu, at 35% |
| `PATH_START` | `#2e7d32` | Pathfind start marker and its status dot |
| `PATH_END` | `#c62828` | Pathfind end marker and its status dot |
| `PATH_ROUTE` | `#00796b` | Pathfind route, complete |
| `PATH_PARTIAL` | `#ef6c00` | Pathfind route, partial |

Debug overlay colours (`GRAPH_*`, `TILE_*`, `AREA_COLORS`) and Carto colours are not chrome and stay as they are. Chrome never uses a Carto colour.

## Type

Noto Sans, bundled in `assets/fonts/` in three weights: Regular, SemiBold and Bold (OFL). All chrome text is drawn with `LabelFont` (Cyrillic works everywhere, the debug window included). Exactly three sizes:

| Style | Size | Weight | Use |
|---|---|---|---|
| Title | 17 | SemiBold (goal name), Bold (money, what a goal earned or pays, area names) | Goal name, money, reward, area names |
| Body | 13 | Regular; SemiBold for the window title, the selected tab, the route distance, "Arrived" and "2 items received", area names, and in the Esc menu its page title, the reset question and "Could not reset" | Controls, "near" and "in", route distance and time, debug values, menu rows, the loading screen's error |
| Caption | 11 | Regular; SemiBold, uppercase with 0.06 em tracking for section headings, plain for small area names and their numbers, the Shop button's badge and shop numbers | Section headings, an item's effect, FPS and zoom, attribution, the Esc menu's save line (SemiBold when the last save failed), the loading screen's tile count |

Numbers that change (distances, FPS, counts, coordinates) use the same advance for every digit where the font allows; at least their right edge stays put (except the money, which keeps its left edge, and the centred Esc menu save line and loading screen tile count).

## Shape and spacing

- Spacing: 4, 8, 12, 16, 24 only. Card padding 12 (the bar: 4 around the Shop button, 8 around its other icons). Gap between groups 12, inside a group 6 or 8.
- Radius: card 12, corner pill and Shop button 8, button and field 6, segmented track 8 and its thumb 6, switch fully round.
- Screen margin: 12 from every window edge for cards and pills. The attribution strip sits flush in the bottom-right corner.
- Hit targets: 24 high at least; buttons and fields 28.

## Display scale

The app draws at the screen's real resolution; Windows never stretches it. At 100% one logical pixel is one real pixel.

- Text origins, surface edges, horizontal map labels and POI icon boxes sit on whole real pixels. The shared helpers in `src/ui.rs` and `src/label_draw.rs` do this with `src/pixel.rs`; call sites don't. Map labels and icons round their place on the map and the map's offset separately, so they never shift against the map while it pans.
- "1 px" borders and dividers are the scale rounded to whole real pixels, at least 1: 1 at 125%, 2 at 150% to 200%.
- Curves, diagonals, rotated labels and map marks are not snapped; antialiasing smooths them.
- POI icons use the 28 px PNGs, sharp up to 200%; above that they are scaled up and softer.
- The scale is read once at startup. On a second monitor with another scale the app stays sharp but keeps its UI size until restarted with that monitor as the main one.

## Elevation

macroquad has no blur, so shadows are faked with stacked rounded rects drawn under the card, each `SHADOW` at low alpha, offset down and grown outwards:

- Card (the bar, shop card, debug window, hover card): 4 layers, offset y +1..+4, grown 1..4, alpha 0.05 each.
- Corner pill (Debug button): 2 layers, offset y +1..+2, grown 1..2, alpha 0.06 each.

One helper draws a rounded rect and one draws a shadowed card; every surface uses them.

## Motion

Keyboard actions and values that change all the time (distance, FPS) never animate. Other motion needs a purpose: show what changed, answer a press, or mark an arrival. At most one standout animation at a time.

- State changes on the press itself; motion only follows it. A new press continues from the current position.
- Ease-out (0.23, 1, 0.32, 1), in code `1 - (1 - t)^5`, for things that appear or slide; ease-in-out (0.77, 0, 0.175, 1), in code `8t^4` mirrored, for the camera.
- Knobs and tabs 150 ms, tooltips fade in over 125 to 200 (150 in code) and go at once, camera 300, arrival up to 1.5 s. Icon toggles change at once. Exits are faster than entries.
- Loading screen, no fixed delays: its marks show from the first frame and it opens as soon as everything has loaded. The player slides to each new place in 150 and never goes back, and the screen fades out in 200. Its tile count changes at once.
- Nothing grows from 0: start at 0.95 with opacity.

## Components

**Card.** `SURFACE`, radius 12, padding 12, card shadow. Debug window 300 wide, shop card 252, hover card fits its text.

**Corner pill.** `SURFACE`, radius 8, pill shadow, height 32, padding 10 to 12 sideways. Debug button: a sliders icon (three lines with knobs, `TEXT_MUTED`) and "Debug", Body, `TEXT`.

**Switch.** The on/off control in the debug window; there are no checkboxes. In the bar, icon toggles do this. Track 36x20, fully round, `ACCENT` when on, `SWITCH_OFF` when off; white knob 16 with 2 inset, right when on. The label sits left in the row, the switch right-aligned; the whole row is the hit target.

**Button.** Height 28, radius 6, Body, padding 10 sideways.
- Secondary: `SURFACE` fill, 1 px `CONTROL_BORDER`, `TEXT`.
- Primary: `ACCENT` fill and border, white SemiBold text. At most one per view (Go to shop after this goal; Start pathfind; Save in the Esc menu, which dims everything else, and Cancel in its reset question; Retry on the loading screen).
- Armed (waiting for a map click, e.g. Set end): `ACCENT_TINT` fill, `ACCENT` border, `ACCENT_STRONG` text, label "Cancel".
- Disabled: `TRACK` fill, no border, SemiBold `TEXT_SUBTLE` label, no hover. A tooltip says what is missing.
- Hover: secondary darkens its fill to `TRACK`; primary darkens to `ACCENT_STRONG`.

A button that would do nothing is hidden, not disabled. Two exceptions keep their place: "Go to shop after this goal" with an empty cart, and the price button of an item the player can't afford yet. In a row, the button that comes and goes sits last, so the others never move sideways.

**Icon button.** 28x28, no fill until hover (`TRACK`), radius 6. Close (X), chevrons (left is Back), settings (a gear), split (one line that parts in two), reset (a turning arrow) and set position (a map pin). Shows its name in a tooltip.

**Icon toggle.** 32x32, radius 6, an icon in the middle. Off: no fill, `TEXT_MUTED`; hover fills it with `TRACK`. On: `ACCENT_TINT` fill, `ACCENT_STRONG` icon; hover adds a 1 px `ACCENT` edge. Its name shows in a tooltip. Used in the bar.

**Shop button.** 40x40, radius 8, a 24 wide shop front. `ACCENT` with a `SURFACE` icon; hover `ACCENT_STRONG`. While its card is open: `ACCENT_TINT`, a 1 px `ACCENT` edge and an `ACCENT_STRONG` icon. On its top right corner a badge says how many items the player can afford: 16 high, round ends, `TEXT` with a 1.5 `SURFACE` ring, Caption SemiBold `SURFACE`, "99+" above 99, none at 0. Its tooltip says "Shop: 3 items you can afford".

**Price button.** A Secondary button with a cart icon left and the price right, all equally wide in a list. It adds the item to the cart. When the player can't afford it, its edge and icon are at 40%, the price is `TEXT_SUBTLE`, and its tooltip says "125 € more needed".

**Segmented control.** `TRACK` fill, radius 8, padding 3, equal cells 26 high. Selected cell: `SURFACE` with a 1-layer pill shadow, SemiBold `TEXT`; others `TEXT_MUTED`, or `TEXT` while hovered. Used for the shop card's tabs.

**Number field.** 52x28, 1 px `CONTROL_BORDER`, radius 6, right-aligned Body `TEXT`, unit after it in `TEXT_SUBTLE`. Focused: `ACCENT` border.

**Dropdown.** For picking one of many, or one of a few without room for a segmented control: the debug window's pages and the editor's lists. Described in [`editor-design-system.md`](editor-design-system.md#parts).

**Progress bar.** 6 high, radius 3 (4 high, radius 2 in the bar), `HAIRLINE` track, `ACCENT` fill. Text under it: message left (`TEXT_MUTED`), "N / L tiles" right.

**Section heading.** Caption, SemiBold uppercase, `TEXT_SUBTLE`. Pathfind steps are "1 · Points", "2 · Settings", "3 · Run". Column headings are 16 high; a control right under one starts 4 lower, text rows start at once.

**Collapsible row.** Height 28: label left in Body `TEXT`, summary and a chevron right in Body `TEXT_SUBTLE` ("Levels · Classes · Paths ›"). Opens in place; the chevron turns down. Open or closed is saved in `debug_config.json`; closed by default.

**Divider.** 1 px `HAIRLINE`, full card width minus padding.

**Status dot.** 8x8 circle before a value (pathfind start and end status).

**Hover card.** A Card with Body text: title SemiBold `TEXT`, rows `TEXT_MUTED`, placed by the cursor as now. An area's card has a section heading and rows with the number right-aligned; it takes at most half the map's height and ends with "and N more".

**Tooltip.** `TEXT` box, radius 6, 24 high, padding 8 sideways, Body `SURFACE` text, no shadow. 4 from the bar or the icon button it names, centred on it, kept 4 inside the window. One at a time.

**Attribution strip.** `SURFACE`, top-left radius 6, padding 2x8, 18 high, Caption `TEXT_MUTED`, flush bottom right, one line: "60 fps · z15.00" (the zoom always with two decimals), 12, then "© OpenFreeMap © OpenMapTiles · Data © OpenStreetMap". The credits never move; the FPS text is right-aligned beside them, and the strip grows left for a third FPS digit. Credits only when the window is narrower than the strip, and in plain smoke and bench mode.

**Esc menu.** The only modal. A Card over a `SCRIM` that dims everything, chrome included. It has three pages, all 182 wide with the same top edge; the first is centred in the window and the others grow down from there. While it is open the player stands still and nothing else takes input. A press outside closes it, and Esc goes one page back, from the first page to the game. It always opens on the first page.
- **Menu**, 72 high: Save (Primary) and Quit (Secondary), equally wide, and a gear icon button (Settings), 8 apart. 8 under them the save line: Caption `TEXT_SUBTLE`, centred, "Saved 23 seconds ago"; "Could not save" in SemiBold `TEXT` when the last save failed, whoever started it, until one works. No title and no close button. Enter saves. Save keeps it open; Quit saves and always exits.
- **Settings**, 88 high: a Back icon button and "Settings" (Body SemiBold), 8 under them "Reset all progress" (Secondary, full width). Enter does nothing.
- **Reset question**, 116 high: "Reset and restart?" (Body SemiBold), "Money, place and opened areas are lost for good." on two lines (Body `TEXT_MUTED`), then Cancel (Primary) and Reset (Secondary), equally wide. Enter cancels: no key ever resets, and Reset never lies where the button before it was, so a double click can't either. If the reset fails, "Could not reset. Nothing was lost." (SemiBold `TEXT`) replaces the two lines and the game goes on as it was.

## Surfaces

**Loading screen** (the whole window, at startup): `SURFACE`, with a short route in the centre, 240x40 with two bends. The player walks it to the goal ring, and how far he is shows how much has loaded. 24 under it the count, "17 / 41 tiles" (Caption, `TEXT_SUBTLE`, centred). If he cannot spawn he stops, and the count becomes "Could not load the map" (Body, `TEXT`) with Retry (Primary) 12 to its right. Map tiles that fail do not keep it up. It takes no input but Retry; the game takes input as soon as the fade starts.

**The bar** (top centre, 12 from the top): a Card 560 wide and 48 high with everything the player needs. From the left: the Shop button, the money ("120 €", Title Bold, "€" in `TEXT_SUBTLE`), a divider, the goal over a progress line, and the Follow and Path icon toggles. While the last save has failed, a warning sign (16 wide, `TEXT`) stands 8 after the money's slot and moves the goal 24 right; its tooltip says "Could not save". The goal is "near" or "in" (Body, `TEXT_SUBTLE`) when it has no street of its own, its name (Title SemiBold), and right-aligned the distance (Body SemiBold) and time left (Body, `TEXT_SUBTLE`), "1.90 km · 3 min"; "Finding route…" while searching, "No goal" without one. The line shows the share of the way walked. The bar keeps 8 from the Debug button: in a narrow window it slides left, then narrows, and under 480 wide it is 72 high with the distance and time on a second row. A long name is cut with "…" and hovering it shows the full one; money, distance and time are never cut. The bar never moves with the goal, the money or the debug window.

On arrival it opens to 72 high in 0.2 s, tinted `ACCENT_TINT`, with a check, "Arrived" and what the goal earned ("+18 €") on the second row, while the money's digits roll for 0.7 s. At a shop it says "2 items received" and what a goal pays now ("36 € per goal"), and the money does not roll. In a narrow bar " per goal" goes first, then the money. Money spent or refunded changes at once. After 1.2 s it closes in 0.15 s on the next goal. An arrival while it closes opens it again from its current height. The space it opens into stays reserved.

**Shop card** (under the bar's left end, y 92, 252 wide, 300 high, less in a small window): a Card with the tabs Items and Cart ("Cart · 2") and a close icon button, a scrolling list, a divider and a footer that is the same on both tabs. An item row is 40 high, 4 apart: the name (Body), under it the effect and how many he owns ("+5 € per goal · 1 owned", Caption `TEXT_SUBTLE`), and a price button. A cart row is one unit, with the price paid and a close icon button that refunds it. The footer is "Go to shop after this goal" (Primary, disabled with an empty cart); "Shop is next" and Cancel once the trip is queued; "On the way to the shop"; or "No shop in the open areas yet". The Shop button, the close button and Esc close the card; the game goes on behind it.

**Debug window** (top right, 12 in, 300 wide, height fits its content; it starts 8 under the opened bar, y 92, when they share columns): a Card. Header row: "Debug" Body SemiBold, the page dropdown (Graph, Pathfind, Tiles, Areas, Shops) and a close icon button. Then the page, sections 12 apart. Every checkbox of the old window is a switch row. Filter sections (Levels, Classes, Paths with All/None buttons) sit in a collapsible "Filters" row on the Graph and Pathfind pages. The Debug corner pill is hidden while the window is open.

## Map marks

All marks but area names keep their pixel size at every zoom. The loading screen draws the player, route and goal on `SURFACE` in the same sizes, without the casing; there `ACCENT` is the way walked and `HAIRLINE` the way left.

- **Player:** halo circle r 18 `ACCENT` at 28%, white circle r 10, `ACCENT` circle r 7.
- **Walk route:** white casing 9 wide under an `ACCENT` line 5 wide, round joins and caps.
- **Goal:** white circle r 9, `TEXT` circle r 6, white centre r 2.5.
- **Shop:** white circle r 14, `TEXT` circle r 12, a white shop front 14 wide. The game shows those in open areas. As the player's goal it replaces the goal ring. The debug window's "Show shops" and the editor show all, with their number beside them; one being placed is `ACCENT`, 1 to 2 px larger.
- **Edge goal marker:** replaces the goal ring while any part of the goal ring is off screen or under chrome. White circle r 11, `TEXT` circle r 7, white centre r 3, and an `ACCENT` wedge (tip 21 from the centre, base 20 wide at 6) with a 1.5 white casing, pointing at the goal. It sits on the line from the window centre to the goal, as far out as its 56x56 box stays in the window, clear of all chrome and no farther than the goal. Hidden when that is under 48 from the centre, or when Path is off. Not clickable.
- **Pathfind route:** white casing 7 under a 4 wide line, `PATH_ROUTE`, or `PATH_PARTIAL` while partial.
- **Pathfind start and end:** white circle r 7 with a 3 wide ring in `PATH_START` or `PATH_END`; snap points are 3 r dots in the same colour with a white 1 px edge.
- **Area name** (the debug window's Areas page and the editor, instead of the map's labels): see [`editor-design-system.md`](editor-design-system.md#areas-on-the-map).

**Order, bottom to top:** map, area tones, line labels (street names), walk route, point labels (places, water, parks, POIs), debug tile and graph overlays, area names, shops, goal ring or edge marker, debug pathfind, hover card, player, chrome, tooltips, loading screen, scrim, Esc menu, its tooltip.
