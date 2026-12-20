# Design system

What OSM Walker's UI looks like: colours, type, shapes and components. `docs/design-guidelines.md` decides where things go; this file decides how they look. Picked on 2026-12-20 from three mockups: direction A, "Clean cards" (white rounded cards with a soft shadow, one blue accent, light map marks). The mockups are on the design canvas "OSM Walker UI redesign: 3 directions".

All values are in pixels at the 800x600 window. All colours live in `src/style.rs` under these names (UPPER_SNAKE in code); nothing else in the code writes a raw colour for chrome.

## Colour

| Token | Value | Use |
|---|---|---|
| `SURFACE` | `#ffffff` | Cards, debug window, hover card, buttons |
| `SURFACE_PILL` | `#ffffff` at 94% | Corner pills (FPS, Debug button) |
| `SURFACE_ATTRIBUTION` | `#ffffff` at 85% | Attribution box |
| `TEXT` | `#1f2933` | Main text, values |
| `TEXT_MUTED` | `#44505c` | Secondary values, FPS, unselected tabs |
| `TEXT_SUBTLE` | `#5f6b77` | Captions, section headings, units (4.5:1 on white) |
| `HAIRLINE` | `#e4e7eb` | Dividers, progress track |
| `CONTROL_BORDER` | `#cfd5dc` | Button and field borders |
| `SWITCH_OFF` | `#8a96a3` | Switch track when off (3:1 on white) |
| `TRACK` | `#eef1f4` | Segmented control track |
| `ACCENT` | `#1a73e8` | Walk route, player, switch on, primary button, progress fill |
| `ACCENT_STRONG` | `#0b57d0` | Text on `ACCENT_TINT` (armed state) |
| `ACCENT_TINT` | `#e8f0fe` | Armed button fill (waiting for a map click) |
| `SHADOW` | `#000000` | Faked shadow layers (see Elevation) |
| `PATH_START` | `#2e7d32` | Pathfind start marker and its status dot |
| `PATH_END` | `#c62828` | Pathfind end marker and its status dot |
| `PATH_ROUTE` | `#00796b` | Pathfind route, complete |
| `PATH_PARTIAL` | `#ef6c00` | Pathfind route, partial |

Debug overlay colours (`GRAPH_*`, `TILE_*`) and Carto colours are not chrome and stay as they are. Chrome never uses a Carto colour.

## Type

Noto Sans, bundled in `assets/fonts/` in three weights: Regular, SemiBold and Bold (OFL). All chrome text is drawn with `LabelFont` (Cyrillic works everywhere, the debug window included). Exactly three sizes:

| Style | Size | Weight | Use |
|---|---|---|---|
| Title | 17 | SemiBold (street name), Bold (distances) | Goal street name, route and straight distances |
| Body | 13 | Regular; SemiBold for the window title and the selected tab | Controls, debug values, FPS, menu rows |
| Caption | 11 | Regular; SemiBold uppercase with 0.06 em tracking for section headings | Captions under values, section headings, attribution |

Numbers that change (distances, FPS, counts, coordinates) use the same advance for every digit where the font allows; at least their right edge stays put.

## Shape and spacing

- Spacing: 4, 8, 12, 16, 24 only. Card padding 12. Gap between groups 12, inside a group 6 or 8.
- Radius: card 12, corner pill 8, button and field 6, segmented track 8 and its thumb 6, switch fully round.
- Screen margin: 12 from every window edge for cards and pills. The attribution sits flush in the bottom-right corner.
- Hit targets: 24 high at least; buttons and fields 28.

## Elevation

macroquad has no blur, so shadows are faked with stacked rounded rects drawn under the card, each `SHADOW` at low alpha, offset down and grown outwards:

- Card (game panel, debug window, hover card): 4 layers, offset y +1..+4, grown 1..4, alpha 0.05 each.
- Corner pill: 2 layers, offset y +1..+2, grown 1..2, alpha 0.06 each.

One helper draws a rounded rect and one draws a shadowed card; every surface uses them.

## Components

**Card.** `SURFACE`, radius 12, padding 12, card shadow. Game panel 248 wide, debug window 300 wide, hover card fits its text.

**Corner pill.** `SURFACE_PILL`, radius 8, pill shadow, height 24 (FPS) or 32 (Debug button), padding 10 to 12 sideways. FPS reads "60 fps", Body, `TEXT_MUTED`. Debug button: a sliders icon (three lines with knobs, `TEXT_MUTED`) and "Debug", Body, `TEXT`.

**Switch.** The only on/off control; there are no checkboxes. Track 36x20, fully round, `ACCENT` when on, `SWITCH_OFF` when off; white knob 16 with 2 inset, right when on. The label sits left in the row, the switch right-aligned; the whole row is the hit target.

**Button.** Height 28, radius 6, Body, padding 10 sideways.
- Secondary: `SURFACE` fill, 1 px `CONTROL_BORDER`, `TEXT`.
- Primary: `ACCENT` fill and border, white SemiBold text. At most one per view (Start pathfind).
- Armed (waiting for a map click, e.g. Set end): `ACCENT_TINT` fill, `ACCENT` border, `ACCENT_STRONG` text, label "Cancel".
- Disabled: 40% opacity, no hover.
- Hover: secondary darkens its fill to `TRACK`; primary darkens to `ACCENT_STRONG`.

**Icon button.** 28x28, no fill until hover (`TRACK`), radius 6. Close (X) and chevrons. Shows its name in a tooltip.

**Segmented control.** `TRACK` fill, radius 8, padding 3, equal cells 26 high. Selected cell: `SURFACE` with a 1-layer pill shadow, SemiBold `TEXT`; others `TEXT_MUTED`, or `TEXT` while hovered. Used for the debug pages and the game panel camera.

**Number field.** 52x28, 1 px `CONTROL_BORDER`, radius 6, right-aligned Body `TEXT`, unit after it in `TEXT_SUBTLE`. Focused: `ACCENT` border.

**Progress bar.** 6 high, radius 3, `HAIRLINE` track, `ACCENT` fill. Text under it: message left (`TEXT_MUTED`), "N / L tiles" right.

**Section heading.** Caption, SemiBold uppercase, `TEXT_SUBTLE`. Pathfind steps are "1 · Points", "2 · Settings", "3 · Run".

**Collapsible row.** Height 28: label left in Body `TEXT`, summary and a chevron right in Body `TEXT_SUBTLE` ("Levels · Classes · Paths ›"). Opens in place; the chevron turns down. Open or closed is saved in `debug_config.json`; closed by default.

**Divider.** 1 px `HAIRLINE`, full card width minus padding.

**Status dot.** 8x8 circle before a value (pathfind start and end status).

**Hover card.** A Card with Body text: title SemiBold `TEXT`, rows `TEXT_MUTED`, placed by the cursor as now.

**Attribution.** `SURFACE_ATTRIBUTION`, top-left radius 6, padding 2x8, Caption `TEXT_MUTED`: "© OpenFreeMap © OpenMapTiles · Data © OpenStreetMap", flush bottom right.

## Surfaces

**Game panel** (bottom left, 12 in): a Card, 248 wide.
1. "WALKING TO" section heading, then the goal street name (Title SemiBold) or its lat/lon.
2. Two values side by side, 20 apart: route distance (Title Bold, `TEXT`) over caption "route", and straight distance (Title Bold, `TEXT_MUTED`) over "straight line". While searching, the route value is "Finding route…" in Body SemiBold `TEXT_MUTED`.
3. Divider.
4. One row: a Follow | Free segmented control (tooltip "Camera") left, the "Path" switch right.

**Debug window** (top right, 12 in, 300 wide, height fits its content): a Card. Header row: "Debug" Body SemiBold and a close icon button. Then the page segmented control (Graph, Pathfind, Tiles). Then the page, sections 12 apart. Every checkbox of the old window is a switch row. Filter sections (Levels, Classes, Paths with All/None buttons) sit in a collapsible "Filters" row on the Graph and Pathfind pages. The Debug corner pill is hidden while the window is open.

## Map marks

All marks keep their pixel size at every zoom.

- **Player:** halo circle r 18 `ACCENT` at 28%, white circle r 10, `ACCENT` circle r 7.
- **Walk route:** white casing 9 wide under an `ACCENT` line 5 wide, round joins and caps.
- **Goal:** white circle r 9, `TEXT` circle r 6, white centre r 2.5.
- **Pathfind route:** white casing 7 under a 4 wide line, `PATH_ROUTE`, or `PATH_PARTIAL` while partial.
- **Pathfind start and end:** white circle r 7 with a 3 wide ring in `PATH_START` or `PATH_END`; snap points are 3 r dots in the same colour with a white 1 px edge.
