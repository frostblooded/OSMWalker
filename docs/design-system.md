# Design system

What OSM Walker's UI looks like: colours, type, shapes and components. `docs/design-guidelines.md` decides where things go; this file decides how they look. Picked on 2026-12-20 from three mockups: direction A, "Clean cards" (white rounded cards with a soft shadow, one blue accent, light map marks). The mockups are on the design canvas "OSM Walker UI redesign: 3 directions".

All values are in logical pixels at the 800x600 window; Windows' display scale multiplies them. All colours live in `src/style.rs` under these names. `tests/repo_rules.rs` checks this table against it, the contrasts, and that chrome uses no raw colour or type size.

## Colour

| Token | Value | Use |
|---|---|---|
| `SURFACE` | `#ffffff` | The line around closed areas, cards, the bar, debug window, hover card, buttons, Debug pill, attribution strip, loading screen |
| `TEXT` | `#1f2933` | Main text, values, tab badges, the outline of padlocks, coins and shops, the edge of the line around closed areas, the legs of a sign |
| `TEXT_MUTED` | `#44505c` | Secondary values, FPS, unselected tabs |
| `TEXT_SUBTLE` | `#5f6b77` | Section headings, units, time left, labels of disabled buttons, edge of a closed tab, "near" and "in" before a goal name, the loading screen's tile count, the filled part of a sign's bar (4.5:1 on white) |
| `HAIRLINE` | `#e4e7eb` | Dividers, the debug window's progress track, the way left on the loading screen |
| `CONTROL_BORDER` | `#cfd5dc` | Field borders |
| `CONTROL_EDGE` | `#7f8b98` | Border and lower edge of Secondary buttons (3:1 on white) |
| `EDGE` | `#b6c2cf` | Lower edge of cards, the bar, the Debug pill, the open tab, the selected segment; the side panel's left edge |
| `ACCENT_EDGE` | `#0b47a8` | Lower edge of what is filled with `ACCENT` |
| `TINT_EDGE` | `#9dbdf0` | Border and lower edge of icon toggles that are on; the bar's lower edge on arrival |
| `DISABLED` | `#e6ebf0` | Disabled buttons |
| `BAR_TRACK` | `#dde3ea` | The way left in the bar and of a sign's condition |
| `BAR_TRACK_TINT` | `#c4d8f7` | The same on arrival |
| `WALL` | `#dfeafb` | Behind item pictures and in the showcase |
| `WALL_GRAY` | `#e1e6ec` | Behind the picture of an item he can't pay for |
| `WALL_SHADE` | `#a8bfdf` | Shadow of the showcase's stand |
| `ROW` | `#f3f6fa` | Shop and cart rows |
| `ROW_EDGE` | `#d5dde6` | Their lower edge |
| `SAVINGS_TRACK` | `#cdd5de` | The part of a price he still lacks, the board of a far sign |
| `SWITCH_OFF` | `#8a96a3` | Switch track when off (3:1 on white), the scrollbar of a shop list, the lower edge of a far sign |
| `TRACK` | `#eef1f4` | Segmented control track, hovered buttons, tabs and rows |
| `ACCENT` | `#1a73e8` | Walk route, edge goal marker wedge, the player's halo, switch on, primary button, the awning, progress fill, a shop being placed in the editor, the way walked on the loading screen |
| `ACCENT_STRONG` | `#0b57d0` | Text and icons on `ACCENT_TINT` (armed state, icon toggles that are on, arrival), item effects, what a goal will pay, what goals pay in an area, "+18 €" over the player |
| `ACCENT_TINT` | `#e8f0fe` | Armed button fill (waiting for a map click), icon toggles that are on, the bar on arrival, selected text in a field |
| `SHADOW` | `#000000` | Faked shadow layers (see Elevation) |
| `SCRIM` | `#000000` | Dim behind the Esc menu, at 35% |
| `PATH_START` | `#2e7d32` | Pathfind start marker and its status dot |
| `PATH_END` | `#c62828` | Pathfind end marker and its status dot |
| `PATH_ROUTE` | `#00796b` | Pathfind route, complete |
| `PATH_PARTIAL` | `#ef6c00` | Pathfind route, partial |

Debug overlay colours (`GRAPH_*`, `TILE_*`, `AREA_COLORS`) and Carto colours are not chrome and stay as they are. Chrome never uses a Carto colour.

## Type

Noto Sans, bundled in `assets/fonts/` in three weights: Regular, SemiBold and Bold (OFL). All chrome text is drawn with `LabelFont` (Cyrillic works everywhere, the debug window included). Three sizes, and two larger ones for the shop's figures:

| Style | Size | Weight | Use |
|---|---|---|---|
| Figure | 20 | Bold | The showcase's effect, what a goal will pay |
| Lead | 15 | Bold | The showcase's item name and what goals would pay with it, the area name on a sign |
| Title | 17 | SemiBold (goal name), Bold (money, what a goal earned or pays, area names, the side panel's title, "Paused") | Goal name, money, reward, area names, panel title |
| Body | 13 | Regular; Bold for what a goal pays now and an item's effect; SemiBold for button labels, item names and prices, the window title, the selected tab, the route distance, "Arrived" and "2 items received", area names and what goals pay there on a sign, "×1.5" on arrival, and in the Esc menu the title of its settings, the reset question and "Could not reset" | Controls, "near" and "in", route distance and time, debug values, menu rows, the loading screen's error |
| Caption | 11 | Regular; SemiBold, uppercase with 0.06 em tracking for section headings, plain for small area names and their numbers, an area name too long for its sign, tab badges and shop numbers | Section headings, "a goal" after an item's effect, FPS and zoom, attribution, the Esc menu's save line (SemiBold when the last save failed), the loading screen's tile count |

Numbers that change (distances, FPS, counts, coordinates) use the same advance for every digit where the font allows; at least their right edge stays put (except the money, which keeps its left edge, and the centred Esc menu save line and loading screen tile count).

## Shape and spacing

- Spacing: 4, 8, 12, 16, 24 only. Card padding 12. Gap between groups 12, inside a group 6 or 8.
- Radius: card 12, tab 10, segmented track 9, corner pill, button and icon toggle 8, field, icon button and the selected segment 6, switch fully round.
- Screen margin: 12 from every window edge for cards and pills. The attribution strip sits flush in the bottom-left corner, the side panel and its tab at the right edge.
- Hit targets: 24 high at least; buttons and fields 28.

## Display scale

The app draws at the screen's real resolution; Windows never stretches it. At 100% one logical pixel is one real pixel.

- Text origins, surface edges, horizontal map labels and POI icon boxes sit on whole real pixels. The shared helpers in `src/ui.rs` and `src/label_draw.rs` do this with `src/pixel.rs`; call sites don't. Map labels and icons round their place on the map and the map's offset separately, so they never shift against the map while it pans.
- "1 px" borders and dividers are the scale rounded to whole real pixels, at least 1: 1 at 125%, 2 at 150% to 200%.
- Curves, diagonals, rotated labels and map marks are not snapped; antialiasing smooths them.
- POI icons, off unless the editor's OSM mode turns them on, use the 28 px PNGs, sharp up to 200%; above that they are scaled up and softer.
- The scale is read once at startup. On a second monitor with another scale the app stays sharp but keeps its UI size until restarted with that monitor as the main one.

## Elevation

Raised things have a lower edge: the same shape 3 lower in a darker colour, so they look thick. It is `EDGE` under a card, tab or pill, and a button's own under a button. A pressed button goes 2 down, so 1 of its edge is left. The lower edge takes no room in a layout: keep 3 free under it.

macroquad has no blur, so shadows are faked with stacked rounded rects drawn under a card, each `SHADOW` at low alpha, offset down and grown outwards. A card (the bar, the low side panel, the debug window, the hover card) has 3 layers under its lower edge, the Debug pill the same lower edge.

`ui::card` and `ui::filled_card` draw a surface, `ui::raised` a button.

## Motion

Keyboard actions and values that change all the time (distance, FPS) never animate. Other motion needs a purpose: show what changed, answer a press, or mark an arrival. At most one standout animation at a time.

- State changes on the press itself; motion only follows it. A new press continues from the current position.
- Ease-out (0.23, 1, 0.32, 1), in code `1 - (1 - t)^5`, for things that appear or slide; ease-in-out (0.77, 0, 0.175, 1), in code `8t^4` mirrored, for the camera.
- Knobs and tabs 150 ms, tooltips fade in over 125 to 200 (150 in code) and go at once, camera 300, the side panel 200 out and 150 back (a press on the way turns it from where it is), arrival up to 1.5 s. Icon toggles change at once. Exits are faster than entries.
- A purchase is done on the press. Then its picture flies to the Cart tab in 260, and the money and a goal's pay grow to 125% and back in 220. Buying an area opens it on the release and the money grows the same way.
- The player's face pops when it changes: 200, from 0.75 over 1.12 to 1. "+18 €" rises 8 over his head in 300 and fades in its last 200.
- Smoke shots show the end of all of it.
- Loading screen, no fixed delays: its marks show from the first frame and it opens as soon as everything has loaded. The player slides to each new place in 150 and never goes back, and the screen fades out in 200. Its tile count changes at once.
- Nothing grows from 0: start at 0.95 with opacity.

## Components

**Card.** `SURFACE`, radius 12, padding 12, card shadow. A lower edge in `EDGE`. Debug window 300 wide, hover card fits its text.

**Corner pill.** `SURFACE`, radius 8, lower edge `EDGE`, height 32, padding 10 to 12 sideways. Debug button: a sliders icon (three lines with knobs, `TEXT_MUTED`) and "Debug", Body, `TEXT`. In a window under 616 wide (in the editor, a map) it is 36 wide with only the icon, centred, and "Debug" is its tooltip.

**Switch.** The on/off control in the debug window and the editor; there are no checkboxes. In the bar, icon toggles do this. Track 36x20, fully round, `ACCENT` when on, `SWITCH_OFF` when off; white knob 16 with 2 inset, right when on. The label sits left in the row, the switch right-aligned; the whole row is the hit target.

**Button.** Height 28 (the shop's trip button 32), radius 8, Body SemiBold, padding 10 sideways, a lower edge of 3. While pressed it sits 2 lower.
- Secondary: `SURFACE` fill, 1 px border and lower edge `CONTROL_EDGE`, `TEXT`.
- Primary: `ACCENT` fill, lower edge `ACCENT_EDGE`, white text. At most one per view besides the shop's prices and the areas for sale (Go to shop after this goal; Start pathfind; Save in the Esc menu, which dims everything else, and Cancel in its reset question; Retry on the loading screen).
- Armed (waiting for a map click, e.g. Set end): `ACCENT_TINT` fill, `ACCENT` border and lower edge, `ACCENT_STRONG` text, label "Cancel".
- Disabled: `DISABLED` fill, no border and no lower edge, `TEXT_SUBTLE` label, no hover. A tooltip says what is missing.
- Hover: secondary darkens its fill to `TRACK`; primary darkens to `ACCENT_STRONG`.

A button that would do nothing is hidden, not disabled. One exception keeps its place: "Go to shop after this goal" with an empty cart. In a row, the button that comes and goes sits last, so the others never move sideways.

**Icon button.** 28x28, no fill until hover (`TRACK`), radius 6. Close (X), chevrons (left is Back), settings (a gear), split (one line that parts in two), reset (a turning arrow) and set position (a map pin). Shows its name in a tooltip.

**Icon toggle.** 32x31, radius 8, an icon in the middle, raised like a button. Off: a Secondary button with a `TEXT_MUTED` icon. On: `ACCENT_TINT` fill, border and lower edge `TINT_EDGE`, `ACCENT_STRONG` icon. Its name shows in a tooltip. Used in the bar.

**Tab.** Opens a page of the side panel, and closes it. 44x44 at the right edge from y 104, rounded 10 on the left, 1 px border and a lower edge of 3 in `TEXT_SUBTLE` while closed, `EDGE` once open. Always `SURFACE`, or `TRACK` while the mouse is on it, never blue. The page's picture is in the middle. With the panel out it joins the panel's left edge without a line between them. A tooltip left of it names it and says what its badge counts: "Shop · 2 in the cart".

**Badge.** 18 high, round ends, `TEXT` with a `SURFACE` ring, Caption SemiBold `SURFACE`, on a tab's top left corner. "99+" above 99, none at 0. The shop's counts what is in the cart.

**Price button.** A Primary button with the price in the middle, at least 58 wide and all equally wide in a list. It adds the item to the cart. When the player can't pay, there is no button: the price in `TEXT_SUBTLE` stands over a bar 7 high, `SAVINGS_TRACK` filled with `TEXT_SUBTLE` as far as his money goes, and the tooltip says "125 € more needed". The signs of areas for sale use the same button and bar, with the price in the middle of both.

**Segmented control.** `TRACK` fill, radius 9, padding 3, equal cells. Selected cell: `SURFACE` with a lower edge of 2 in `EDGE`, SemiBold `TEXT`; others `TEXT_MUTED`, or `TEXT` while hovered. Used for the shop's Items and Cart.

**Number field.** 52x28, 1 px `CONTROL_BORDER`, radius 6, right-aligned Body `TEXT`, unit after it in `TEXT_SUBTLE`. Focused: `ACCENT` border.

**Dropdown.** For picking one of many, or one of a few without room for a segmented control: the debug window's pages and the editor's lists. Described in [`editor-design-system.md`](editor-design-system.md#parts).

**Progress bar.** 6 high, radius 3, `HAIRLINE` track (`BAR_TRACK` in the bar), `ACCENT` fill. Text under it: message left (`TEXT_MUTED`), "N / L tiles" right.

**Section heading.** Caption, SemiBold uppercase, `TEXT_SUBTLE`. Pathfind steps are "1 · Points", "2 · Settings", "3 · Run". Column headings are 16 high; a control right under one starts 4 lower, text rows start at once.

**Collapsible row.** Height 28: label left in Body `TEXT`, summary and a chevron right in Body `TEXT_SUBTLE` ("Levels · Classes · Paths ›"). Opens in place; the chevron turns down. Open or closed is saved in `debug_config.json`; closed by default.

**Divider.** 1 px `HAIRLINE`, full card width minus padding.

**Status dot.** 8x8 circle before a value (pathfind start and end status).

**Hover card.** A Card with Body text: title SemiBold `TEXT`, rows `TEXT_MUTED`, placed by the cursor as now. An area's card has a section heading and rows with the number right-aligned; it takes at most half the map's height and ends with "and N more".

**Tooltip.** `TEXT` box, radius 6, 24 high, padding 8 sideways, Body `SURFACE` text, no shadow. 4 from the bar or the icon button it names, centred on it, kept 4 inside the window. A side panel tab has it on its left. One at a time.

**Attribution strip.** `SURFACE`, top-right radius 6, 18 high, Caption `TEXT_MUTED`, flush bottom left, one line: "© OpenFreeMap © OpenMapTiles · Data © OpenStreetMap" 8 from the edge, 12, then "60 fps · z15.00" (the zoom always with two decimals). The credits never move; the strip grows right for a third FPS digit. Credits only when the window is narrower than the strip, and in plain smoke and bench mode.

**Esc menu.** The only modal. A Card over a `SCRIM` that dims everything, chrome included. It has three pages, all 182 wide (wider for a long save line) with the same top edge, 62 above the window's middle. The player's face sleeps on that edge: 52 on a white circle r 30. While it is open the player stands still and nothing else takes input. A press outside closes it, and Esc goes one page back, from the first page to the game. Esc or the bar's menu button opens it, always on the first page.
- **Menu**, 112 high: "Paused" (Title Bold, centred), Save (Primary) and Quit (Secondary), equally wide, and a gear icon button (Settings), 8 apart. 8 under them the save line: Caption `TEXT_SUBTLE`, centred, "Saved 23 seconds ago"; "Could not save" in SemiBold `TEXT` when the last save failed, whoever started it, until one works. No close button. Enter saves. Save keeps it open; Quit saves and always exits.
- **Settings**, 100 high: a Back icon button and "Settings" (Body SemiBold), 8 under them "Reset all progress" (Secondary, full width). Enter does nothing.
- **Reset question**, 136 high: "Reset and restart?" (Body SemiBold), "Money, place and opened areas are lost for good." on two lines (Body `TEXT_MUTED`), then Cancel (Primary) and Reset (Secondary), equally wide. Enter cancels: no key ever resets, and Reset lies lower than the gear and "Reset all progress", so quick clicks on one spot can't either. If the reset fails, "Could not reset. Nothing was lost." (SemiBold `TEXT`) replaces the two lines and the game goes on as it was.

## Surfaces

**Loading screen** (the whole window, at startup): `SURFACE`, with a short route in the centre, 240x40 with two bends. The player walks it to the goal ring, and how far he is shows how much has loaded. 24 under it the count, "17 / 41 tiles" (Caption, `TEXT_SUBTLE`, centred). If he cannot spawn he stops, and the count becomes "Could not load the map" (Body, `TEXT`) with Retry (Primary) 12 to its right. Map tiles that fail do not keep it up. It takes no input but Retry; the game takes input as soon as the fade starts.

**The bar** (top left, 12 in and 12 from the top): a Card 540 wide (500 in the 800 wide window, beside the side panel's place) and 48 high with everything the player needs. From the left: a coin 18 wide, the money at x 36 ("120 €", Title Bold, "€" in `TEXT_SUBTLE`), a divider, the goal over the way, the Follow and Path icon toggles, whose tooltips name the state ("Follow: on"), and the menu button, which opens the Esc menu. The menu button is a Secondary button of the toggles' size with a pause icon (two bars 3x12, 4 apart, `TEXT`) and the tooltip "Menu · Esc"; it is always white, also on arrival. While the last save has failed, a warning sign (16 wide, `TEXT`) stands after the money's slot and moves the goal 24 right; its tooltip says "Could not save". The goal is "near" or "in" (Body, `TEXT_SUBTLE`) when it has no street of its own, its name (Title SemiBold), and right-aligned the distance (Body SemiBold) and time left (Body, `TEXT_SUBTLE`), "1.90 km · 5 min"; "Thinking about next goal…" (Body, `TEXT_MUTED`, in the name's place; "Thinking…" where that doesn't fit) while he chooses one, "Finding route…" while its route is searched, "No goal" when there is none he can reach, or while the streets near a shop load. The way is a progress bar with a goal ring at its end and the player's face, 18 on a white circle, where he is. The bar keeps 8 from the Debug button and 12 from the place of the open side panel; under 500 wide it is 72 high with the distance and time on a second row. A long name is cut with "…" and hovering it shows the full one; money, distance and time are never cut. The bar never moves with the goal, the money, the side panel or the debug window.

On arrival it opens to 72 high in 0.2 s, tinted `ACCENT_TINT`, with the player's face (26, happy, or proud at a shop; the one on the way goes), "Arrived" and what the goal earned ("+18 €", with "×1.5" before it when the goal's area has a multiplier; in a narrow bar that goes first) on the second row, while the money's digits roll for 0.7 s. At a shop it says "2 items received" and what a goal pays now ("36 € per goal"), and the money does not roll. In a narrow bar " per goal" goes first, then " received". Money spent or refunded changes at once. After 1.2 s it closes in 0.15 s on the next goal. An arrival while it closes opens it again from its current height. The space it opens into stays reserved.

**Side panel** (docked right, 276 wide, full height): slides out from the right edge under its tab, with an awning of `ACCENT` and white scallops along its top, a title with its picture, and a close icon button. The map's centre moves to the middle of what it leaves free. In a window under 768 wide it is a Card 248 wide from y 92 to 24 above the bottom, without awning and title. The tab, the close button and Esc close it; the game goes on beside it. While it is out it may cover the Debug button.

**Shop** (the side panel's page): the tabs Items and Cart ("Cart · 2"), a showcase, a scrolling list, a divider, what a goal pays and a footer, the last two the same on both tabs.
- **Showcase**, on Items in a high enough window: `WALL`, radius 9, up to 132 high, with a larger picture on a lit stand of the item he last pointed at, its name, its effect, and what goals would pay with it, or what he still has to save.
- **Item row**, 40 high and 46 apart, `ROW` with a lower edge of 2: the picture (28 on a `WALL` tile of 34) with a badge "×2" for how many he owns, the name, under it the effect ("+5 € a goal"), and a price button. The picture of one he can't pay for is gray. A long name goes on beside the effect.
- **Cart row**, 48 high and 54 apart: one unit with a picture of 36, the price paid and a close icon button that refunds it.
- **What a goal pays**: the player's face (26), "A goal pays" and the amount. When the cart changes it: "A goal will pay", today's amount, an arrow and the new one.
- The footer is "Go to shop after this goal" (Primary, disabled with an empty cart); "Shop is next" and Cancel once the trip is queued; "On the way to the shop"; or "No shop in the open areas yet".

**Debug window** (top right, 8 left of the side panel's tab and moving with it, 300 wide, height fits its content; it starts 8 under the opened bar, y 92, when they share columns): a Card. Header row: "Debug" Body SemiBold, the page dropdown (Graph, Pathfind, Tiles, Areas, Shops) and a close icon button. Then the page, sections 12 apart. Every checkbox of the old window is a switch row. Filter sections (Levels, Classes, Paths with All/None buttons) sit in a collapsible "Filters" row on the Graph and Pathfind pages. The Debug corner pill is hidden while the window is open. In a window under 768 wide it and the side panel don't fit side by side, so the one opened last closes the other.

## Pictures and the player's face

Item pictures, the coins, the padlocks, the shops and the faces are colour PNGs in `assets/items`, `assets/ui` and `assets/faces`, with their SVGs. `src/art.rs` picks an item's picture by a word in its name; anything else gets the parcel.

The player's face shows what happens to him, on the map and in "A goal pays". The highest rank wins; one of the same rank replaces the one shown, a lower one is dropped.

| Face | When | For | Rank |
|---|---|---|---|
| calm | Nothing else | | 0 |
| wink | He put an item in the cart | 0.9 s | 1 |
| worried | He pressed a price he can't pay, in the shop or on a sign | 0.9 s | 1 |
| happy | He reached a goal | 1.5 s | 2 |
| proud | He got his items at a shop | 1.5 s | 2 |
| wow | A new area opened or was bought | 1.5 s | 3 |
| sleep | The Esc menu is open; beside the map he stays calm | While open | 4 |

## Map marks

All marks but area names keep their pixel size at every zoom. The loading screen draws the player, route and goal on `SURFACE` in the same sizes, without the casing; there `ACCENT` is the way walked and `HAIRLINE` the way left.

- **Closed areas:** the map inside them, street names included, goes 85% of the way to its own gray and is then tinted so that white becomes `#8f98a4`, with a `SURFACE` line 3 wide on a `TEXT` line 5 wide around them, none between two of them. Point labels that stand in one are muted as a whole, halo and icon too. The route, marks and chrome keep their colours, and so does the ground outside all areas. When an area opens or is bought its colours return at once. The debug window's area tones and the editor show closed areas their own way instead. The closed area at the mouse is lit with `SURFACE` at 18% and gets a `SURFACE` line 5 wide on a `TEXT` line 9 wide around it, at once and at every zoom, but not over chrome, in a menu, while a button is down or while the mouse is off the window.
- **Sign** (`src/sign.rs`): one in each closed area where it fits: a Card 152 wide on two legs (5 wide, 12 showing, `TEXT`), with the area's name (Lead, centred, up to two lines), "Goals pay ×1.5" when its multiplier is not 1 (Body SemiBold, `ACCENT_STRONG`), a padlock and "12 / 25 goals" over a progress bar (6 high, `BAR_TRACK`, filled with `TEXT_SUBTLE`) until the conditions are met, and its price. The price is a Disabled button until then, a savings bar while he can't pay, and a Primary button that buys the area on release. A small one, 104 wide with the short name and no bar, goes where the full one doesn't fit; an area without one has a mark instead. **Far** signs show only up to z14, closer up a mark takes their place. An area is far when it is for sale but borders no open one. The board is then `SAVINGS_TRACK` with a `SWITCH_OFF` lower edge, the multiplier `TEXT_MUTED`, a padlock and "No open neighbour" ("Too far" on a small one) take the place of the goals and their bar, and the price is plain text (Body SemiBold, `TEXT_MUTED`). Its tooltip says "Open an area next to it first", or "Needs an open area next to it and 6 more goals". The padlock is a picture 10x12, brass while goals are missing and gray on a far sign. Signs are placed once per zoom, wholly inside their area. The map leaves out its own name of that area and every label a sign or a mark would touch.
- **Area mark** (`src/sign/mark.rs`): every closed area without a sign has one, at every zoom, where its first sign will stand: a small board on one post, with a 1 px `TEXT` rim and a lower edge of 2.
  - Sizes (whole mark): Large 24x28, Small 18x22, Mini 12x15, and a dot 7 wide. Large next to an open area, else Small, and Mini under z12.5. One that would touch another mark or a sign gets smaller, down to a dot; none is left out.
  - Colours: far is `SAVINGS_TRACK` with a `SWITCH_OFF` edge and a gray padlock. Goals missing is `SURFACE` with an `EDGE` edge and a brass padlock. Money short is the same board with a gold coin. To buy is `ACCENT` with an `ACCENT_EDGE` edge and the same coin.
  - Pictures: the padlock is 14x16 on Large and 10x12 on Small, the coin 16 and 12. Mini has a `TEXT` keyhole, or a coin 6 wide without its "€". A dot has none.
  - From z12.5 the area's short name stands 2 under it (Caption SemiBold, `TEXT` on a `LOCKED_WHITE` halo), unless it is over 2.2 times wider than the area or touches another mark, name or sign. The map leaves out its own name of that area.
  - While the mouse is on the area its mark is Large, over the others, and a tooltip under it says "ж.к. Борово · no open neighbour · 100 €", "… · 6 more goals · 100 €" or "… · 100 €". It is at the mouse instead when the mark is off the window or under chrome, and then under the bar instead of over it.
- **Player:** halo circle r 21 `ACCENT` at 28%, white circle r 15, his face 26 wide. All of it 1.35 times larger while he is happy, proud or amazed. On a goal "+18 €" (Title Bold, `ACCENT_STRONG`, white outline) stands over his head. The halo means "you".
- **Walk route:** white casing 9 wide under an `ACCENT` line 5 wide, round joins and caps.
- **Goal:** white circle r 9, `TEXT` circle r 6, white centre r 2.5.
- **Shop:** a picture 28x28 of a small board on a post, with a blue and white awning, an orange bag and a white outline. The tab and the panel's title show it without post and outline. The game shows the shops in open areas. As the player's goal it replaces the goal ring. The debug window's "Show shops" and the editor show all, with their number beside them. One being placed stands on an `ACCENT` circle r 16.5 with a `SURFACE` rim r 18.
- **Edge goal marker:** replaces the goal ring while any part of the goal ring is off screen or under chrome. White circle r 11, `TEXT` circle r 7, white centre r 3, and an `ACCENT` wedge (tip 21 from the centre, base 20 wide at 6) with a 1.5 white casing, pointing at the goal. It sits on the line from the middle of the map's free part to the goal, as far out as its 56x56 box stays in the window, clear of all chrome and no farther than the goal. Hidden when that is under 48 from the centre, or when Path is off. Not clickable.
- **Pathfind route:** white casing 7 under a 4 wide line, `PATH_ROUTE`, or `PATH_PARTIAL` while partial.
- **Pathfind start and end:** white circle r 7 with a 3 wide ring in `PATH_START` or `PATH_END`; snap points are 3 r dots in the same colour with a white 1 px edge.
- **Area name** (the debug window's Areas page and the editor, instead of the map's labels): see [`editor-design-system.md`](editor-design-system.md#areas-on-the-map).

**Order, bottom to top:** map, area tones, line labels (street names), closed areas and their line, the light and line of the one at the mouse, walk route, point labels (places, water, parks, POIs), debug tile and graph overlays, area names, area marks, signs, shops, goal ring or edge marker, debug pathfind, hover card, player, chrome, tooltips, loading screen, scrim, Esc menu, its tooltip.
