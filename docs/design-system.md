# Design system

What OSM Walker's UI looks like: colours, type, shapes and components. `docs/design-guidelines.md` decides where things go; this file decides how they look. Picked on 2026-12-20 from three mockups: direction A, "Clean cards" (white rounded cards with a soft shadow, one blue accent, light map marks). The mockups are on the design canvas "OSM Walker UI redesign: 3 directions".

All values are in logical pixels at the 800x600 window; Windows' display scale multiplies them. All colours live in `src/style.rs` under these names (UPPER_SNAKE in code); nothing else in the code writes a raw colour for chrome.

## Colour

| Token | Value | Use |
|---|---|---|
| `SURFACE` | `#ffffff` | Cards, debug window, hover card, buttons, corner pills, score pill, goal card, attribution strip |
| `TEXT` | `#1f2933` | Main text, values |
| `TEXT_MUTED` | `#44505c` | Secondary values, FPS, unselected tabs |
| `TEXT_SUBTLE` | `#5f6b77` | Section headings, units, time left, "near" and "in" before a goal name (4.5:1 on white) |
| `HAIRLINE` | `#e4e7eb` | Dividers, progress track |
| `CONTROL_BORDER` | `#cfd5dc` | Button and field borders |
| `SWITCH_OFF` | `#8a96a3` | Switch track when off (3:1 on white) |
| `TRACK` | `#eef1f4` | Segmented control track |
| `ACCENT` | `#1a73e8` | Walk route, edge goal marker wedge, player, switch on, primary button, progress fill, earn chip edge |
| `ACCENT_STRONG` | `#0b57d0` | Text on `ACCENT_TINT` (armed state, arrival tint, earn chip) |
| `ACCENT_TINT` | `#e8f0fe` | Armed button fill (waiting for a map click), arrival tint, earn chip fill |
| `SHADOW` | `#000000` | Faked shadow layers (see Elevation) |
| `SCRIM` | `#000000` | Dim behind the Esc menu, at 35% |
| `PATH_START` | `#2e7d32` | Pathfind start marker and its status dot |
| `PATH_END` | `#c62828` | Pathfind end marker and its status dot |
| `PATH_ROUTE` | `#00796b` | Pathfind route, complete |
| `PATH_PARTIAL` | `#ef6c00` | Pathfind route, partial |

Debug overlay colours (`GRAPH_*`, `TILE_*`) and Carto colours are not chrome and stay as they are. Chrome never uses a Carto colour.

## Type

Noto Sans, bundled in `assets/fonts/` in three weights: Regular, SemiBold and Bold (OFL). All chrome text is drawn with `LabelFont` (Cyrillic works everywhere, the debug window included). Exactly three sizes:

| Style | Size | Weight | Use |
|---|---|---|---|
| Title | 17 | SemiBold (goal name), Bold (money) | Goal name, money |
| Body | 13 | Regular; SemiBold for the window title, the selected tab and the route distance | Controls, "near" and "in", route distance and time, debug values, menu rows |
| Caption | 11 | Regular; SemiBold uppercase with 0.06 em tracking for section headings | Section headings, FPS and zoom, attribution, the Esc menu's save line (SemiBold when a save failed) |

Numbers that change (distances, FPS, counts, coordinates) use the same advance for every digit where the font allows; at least their right edge stays put (except the score pill's centred text and the Esc menu's centred save line, see Components).

## Shape and spacing

- Spacing: 4, 8, 12, 16, 24 only. Card padding 12. Gap between groups 12, inside a group 6 or 8. Neighbouring surfaces of one group (money and goal) sit 8 apart.
- Radius: card 12, corner pill 8, button and field 6, segmented track 8 and its thumb 6, switch fully round.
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

- Card (controls card, debug window, hover card): 4 layers, offset y +1..+4, grown 1..4, alpha 0.05 each.
- Corner pill (score pill, goal card, Debug button): 2 layers, offset y +1..+2, grown 1..2, alpha 0.06 each.

One helper draws a rounded rect and one draws a shadowed card; every surface uses them.

## Components

**Card.** `SURFACE`, radius 12, padding 12, card shadow. Controls card 248 wide, debug window 300 wide, hover card fits its text.

**Corner pill.** `SURFACE`, radius 8, pill shadow, height 32, padding 10 to 12 sideways. Debug button: a sliders icon (three lines with knobs, `TEXT_MUTED`) and "Debug", Body, `TEXT`.

**Score pill.** A corner pill (`SURFACE`, radius 8, pill shadow), 32 high, at (12, 12), padding 12 sideways. It reads "{amount} €" in whole euros with no separator ("0 €", "12500 €"): the amount in Title Bold `TEXT`, a space, then "€" in Title Bold `TEXT_SUBTLE`, the group centred, baseline at y 34. Width `ceil(max(width("000 €"), width(text)) + 24)`: 68 from 0 € to 999 €, wider by a digit's advance per extra digit. It never moves; when it widens, the goal card beside it shifts right. Inside its minimum width the text moves by half a digit when the digit count changes, an exception to "right edge stays put", because a centred score reads better. No hover, press or tooltip. On arrival it is tinted: the fill blends toward `ACCENT_TINT` and both inks toward `ACCENT_STRONG`, fully for 1 s, then back linearly by 1.5 s.

**Earn chip.** "+10 €" in Body SemiBold `ACCENT_STRONG`, 24 high, padding 10 sideways (54 wide), radius 8: pill shadow, a 1 px `ACCENT` edge and an `ACCENT_TINT` fill. Centred over the goal reached (the player at arrival), its bottom 26 above that point (halo 18 + 8) and rising 16 more, ease-out cubic, over 1.5 s. Opacity: in over 0.15 s, full until 1.0 s, out by 1.5 s; every colour, the shadow included, takes it. A second arrival restarts it.

**Switch.** The only on/off control; there are no checkboxes. Track 36x20, fully round, `ACCENT` when on, `SWITCH_OFF` when off; white knob 16 with 2 inset, right when on. The label sits left in the row, the switch right-aligned; the whole row is the hit target.

**Button.** Height 28, radius 6, Body, padding 10 sideways.
- Secondary: `SURFACE` fill, 1 px `CONTROL_BORDER`, `TEXT`.
- Primary: `ACCENT` fill and border, white SemiBold text. At most one per view (Start pathfind; Save in the Esc menu, which dims everything else).
- Armed (waiting for a map click, e.g. Set end): `ACCENT_TINT` fill, `ACCENT` border, `ACCENT_STRONG` text, label "Cancel".
- Disabled: 40% opacity, no hover.
- Hover: secondary darkens its fill to `TRACK`; primary darkens to `ACCENT_STRONG`.

A button that would do nothing is hidden, not disabled, except Save in the Esc menu before the player has spawned, so Quit never moves under the mouse. In a row, the button that comes and goes sits last, so the others never move sideways.

**Icon button.** 28x28, no fill until hover (`TRACK`), radius 6. Close (X) and chevrons. Shows its name in a tooltip.

**Segmented control.** `TRACK` fill, radius 8, padding 3, equal cells 26 high. Selected cell: `SURFACE` with a 1-layer pill shadow, SemiBold `TEXT`; others `TEXT_MUTED`, or `TEXT` while hovered. Used for the debug pages and the controls card camera.

**Number field.** 52x28, 1 px `CONTROL_BORDER`, radius 6, right-aligned Body `TEXT`, unit after it in `TEXT_SUBTLE`. Focused: `ACCENT` border.

**Progress bar.** 6 high, radius 3, `HAIRLINE` track, `ACCENT` fill. Text under it: message left (`TEXT_MUTED`), "N / L tiles" right.

**Section heading.** Caption, SemiBold uppercase, `TEXT_SUBTLE`. Pathfind steps are "1 · Points", "2 · Settings", "3 · Run". Column headings are 16 high; a control right under one starts 4 lower, text rows start at once.

**Collapsible row.** Height 28: label left in Body `TEXT`, summary and a chevron right in Body `TEXT_SUBTLE` ("Levels · Classes · Paths ›"). Opens in place; the chevron turns down. Open or closed is saved in `debug_config.json`; closed by default.

**Divider.** 1 px `HAIRLINE`, full card width minus padding.

**Status dot.** 8x8 circle before a value (pathfind start and end status).

**Hover card.** A Card with Body text: title SemiBold `TEXT`, rows `TEXT_MUTED`, placed by the cursor as now.

**Attribution strip.** `SURFACE`, top-left radius 6, padding 2x8, 18 high, Caption `TEXT_MUTED`, flush bottom right, one line: "60 fps · z15.00" (the zoom always with two decimals), 12, then "© OpenFreeMap © OpenMapTiles · Data © OpenStreetMap". The credits never move; the FPS text is right-aligned beside them, and the strip grows left for a third FPS digit. Credits only when the window is narrower than the strip, and in plain smoke and bench mode.

**Esc menu.** The only modal. A Card centred in the window over a `SCRIM` that dims everything, chrome included. One row of two equal buttons, 8 apart: Save (Primary) and Quit (Secondary). 8 under them the save line: Caption `TEXT_SUBTLE`, centred, "Saved 23 seconds ago"; "Could not save" in SemiBold `TEXT`. About 148x72. No title and no close button: Esc or a press outside closes it, Enter saves. Save keeps it open; Quit saves and always exits. While it is open the player stands still and nothing else takes input.

## Surfaces

**Goal card** (top left, 8 right of the score pill): a corner pill, 32 high, one row on one baseline: the goal ring (`TEXT` r 6, `SURFACE` centre r 2.5), 8, "near" (the nearest street) or "in" (the nearest place) in Body `TEXT_SUBTLE` when the goal has no street of its own, 8, the goal name (Title SemiBold), 12, then right-aligned the route distance (Body SemiBold, `TEXT`) and the time left at 10 m/s (Body, `TEXT_SUBTLE`), "1.90 km · 3 min"; "<1 min" under a minute, else rounded to the nearest minute. While searching, "Finding route…" (Body, `TEXT_MUTED`) takes that place. The distance and time keep a slot as wide as "00.00 km · 00 min", so the card changes width only with the goal. With no goal it holds only "No goal" (Body, `TEXT_MUTED`). It ends 8 before the Debug button or window, else 12 from the window edge. When room is short, in order: the name is cut with "…"; under 272 beside the money, the card drops to (12, 52); with under 64 left for the name, the distance and time go; under 100, the card hides. No hover, press or tooltip.

**Controls card** (bottom left, 12 in, or 8 above the attribution strip when they share columns): a Card, 248x56, one 32 high row: a Follow | Free segmented control (tooltip "Camera", 4 above the card) left, the "Path" switch right.

**Score pill** (top left, 12 in): the player's money, shown with the goal and controls cards once he has spawned.

**Debug window** (top right, 12 in, 300 wide, height fits its content): a Card. Header row: "Debug" Body SemiBold and a close icon button. Then the page segmented control (Graph, Pathfind, Tiles). Then the page, sections 12 apart. Every checkbox of the old window is a switch row. Filter sections (Levels, Classes, Paths with All/None buttons) sit in a collapsible "Filters" row on the Graph and Pathfind pages. The Debug corner pill is hidden while the window is open.

## Map marks

All marks keep their pixel size at every zoom.

- **Player:** halo circle r 18 `ACCENT` at 28%, white circle r 10, `ACCENT` circle r 7.
- **Walk route:** white casing 9 wide under an `ACCENT` line 5 wide, round joins and caps.
- **Goal:** white circle r 9, `TEXT` circle r 6, white centre r 2.5.
- **Edge goal marker:** replaces the goal ring while any part of the goal ring is off screen or under chrome. White circle r 11, `TEXT` circle r 7, white centre r 3, and an `ACCENT` wedge (tip 21 from the centre, base 20 wide at 6) with a 1.5 white casing, pointing at the goal. It sits on the line from the window centre to the goal, as far out as its 56x56 box stays in the window, clear of all chrome and no farther than the goal. Hidden when that is under 48 from the centre, or when Path is off. Not clickable.
- **Earn chip:** the transient "+10 €" over the goal just reached (see Components). Drawn right after the player, under all chrome; clicks go through it.
- **Pathfind route:** white casing 7 under a 4 wide line, `PATH_ROUTE`, or `PATH_PARTIAL` while partial.
- **Pathfind start and end:** white circle r 7 with a 3 wide ring in `PATH_START` or `PATH_END`; snap points are 3 r dots in the same colour with a white 1 px edge.

**Order, bottom to top:** map, line labels (street names), walk route, point labels (places, water, parks, POIs), debug tile and graph overlays, goal ring or edge marker, debug pathfind, hover card, player, earn chip, chrome, scrim, Esc menu.
