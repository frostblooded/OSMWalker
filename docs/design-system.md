# Design system

What OSM Walker's UI looks like: colours, type, shapes and components. `docs/design-guidelines.md` decides where things go; this file decides how they look. Picked on 2026-12-20 from three mockups: direction A, "Clean cards" (white rounded cards with a soft shadow, one blue accent, light map marks). The mockups are on the design canvas "OSM Walker UI redesign: 3 directions".

All values are in logical pixels at the 800x600 window; Windows' display scale multiplies them. All colours live in `src/style.rs` under these names. `tests/repo_rules.rs` checks this table against it, the contrasts, and that chrome uses no raw colour or type size.

## Colour

| Token | Value | Use |
|---|---|---|
| `SURFACE` | `#ffffff` | The line around closed areas, cards, the bar, debug window, hover card, buttons, Debug pill, attribution strip, loading screen |
| `TEXT` | `#1f2933` | Main text, values, tab badges, the price tags of orders on the map, the outline of padlocks, coins and shops, the edge of the line around closed areas, the legs of a sign |
| `TEXT_MUTED` | `#44505c` | Secondary values, FPS, unselected tabs |
| `TEXT_SUBTLE` | `#5f6b77` | Section headings, units, time left, labels of disabled buttons, edge of a closed tab, "near" and "in" before a goal name, the loading screen's tile count, the filled part of a sign's bar (4.5:1 on white) |
| `HAIRLINE` | `#e4e7eb` | Dividers, the debug window's progress track, the way left on the loading screen |
| `CONTROL_BORDER` | `#cfd5dc` | Field borders |
| `CONTROL_EDGE` | `#7f8b98` | Border and lower edge of Secondary buttons (3:1 on white) |
| `EDGE` | `#b6c2cf` | Lower edge of cards, the bar, the Debug pill, the open tab, the selected segment; the side panel's left edge |
| `ACCENT_EDGE` | `#0b47a8` | Lower edge of what is filled with `ACCENT` |
| `FOOD` | `#e2503c` | The awning of the orders page |
| `FOOD_EDGE` | `#b93625` | Its lower edge |
| `TINT_EDGE` | `#9dbdf0` | Border and lower edge of icon toggles that are on; the bar's lower edge on arrival |
| `DISABLED` | `#e6ebf0` | Disabled buttons |
| `BAR_TRACK` | `#dde3ea` | The way left in the bar, the time to pick an order and what is left of a sign's condition |
| `BAR_TRACK_TINT` | `#c4d8f7` | The same on arrival; the ring around the player while an order is made |
| `WALL` | `#dfeafb` | Behind item pictures and in the showcase |
| `WALL_GRAY` | `#e1e6ec` | Behind the picture of an item he can't pay for |
| `WALL_SHADE` | `#a8bfdf` | Shadow of the showcase's stand |
| `ROW` | `#f3f6fa` | Shop and cart rows, the cards of orders |
| `ROW_EDGE` | `#d5dde6` | Their lower edge |
| `SAVINGS_TRACK` | `#cdd5de` | The part of a price he still lacks, the board of a far area's mark and of its sign |
| `SWITCH_OFF` | `#8a96a3` | Switch track when off (3:1 on white), the scrollbar of a shop list, the lower edge of a far area's mark and of its sign |
| `TRACK` | `#eef1f4` | Segmented control track, hovered buttons, tabs and rows |
| `ACCENT` | `#1a73e8` | Walk route, the way of the order he points at with its tag and ring, edge goal marker wedge, the player's halo, switch on, primary button, the awning, progress fill, a shop or restaurant being placed in the editor, the way walked on the loading screen |
| `ACCENT_STRONG` | `#0b57d0` | Text and icons on `ACCENT_TINT` (armed state, icon toggles that are on, arrival), item effects, what an order will pay, what orders pay in an area, "+18 €" over the player |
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
| Figure | 20 | Bold | The showcase's effect, what an order will pay, an order's pay and the seconds left |
| Lead | 15 | Bold | The showcase's item name and what an order would pay with it, the seconds left in a small window, the area name on a sign |
| Title | 17 | SemiBold (goal name), Bold (money, what an order earned or pays, area names, the side panel's title, "Paused") | Goal name, money, reward, area names, panel title |
| Body | 13 | Regular; Bold for what an order pays now and an item's effect; SemiBold for button labels, item names and prices, the window title, the selected tab, the route distance, an order's time, "Delivered!" and "2 items received", area names and what orders pay there on a sign, "×1.5" on arrival, and in the Esc menu the title of its settings, the reset question and "Could not reset" | Controls, "near" and "in", route distance and time, debug values, menu rows, the loading screen's error |
| Caption | 11 | Regular; SemiBold, uppercase with 0.06 em tracking for section headings, plain for small area names and their numbers, an area name too long for its sign, tab badges, "Best", the tags of orders, and shop and restaurant numbers | Section headings, "an order" after an item's effect, FPS and zoom, attribution, the Esc menu's save line (SemiBold when the last save failed), the loading screen's tile count |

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
- A purchase is done on the press. Then its picture flies to the Cart tab in 260, and the money and an order's pay grow to 125% and back in 220. Buying an area opens it on the release and the money grows the same way.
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
- Primary: `ACCENT` fill, lower edge `ACCENT_EDGE`, white text. At most one per view besides the shop's prices and the areas for sale (Go to shop after this order; Take on the best order; Start pathfind; Save in the Esc menu, which dims everything else, and Cancel in its reset question; Retry on the loading screen).
- Armed (waiting for a map click, e.g. Set end): `ACCENT_TINT` fill, `ACCENT` border and lower edge, `ACCENT_STRONG` text, label "Cancel".
- Disabled: `DISABLED` fill, no border and no lower edge, `TEXT_SUBTLE` label, no hover. A tooltip says what is missing.
- Hover: secondary darkens its fill to `TRACK`; primary darkens to `ACCENT_STRONG`.

A button that would do nothing is hidden, not disabled. One exception keeps its place: the shop's trip button with an empty cart. In a row, the button that comes and goes sits last, so the others never move sideways.

**Icon button.** 28x28, no fill until hover (`TRACK`), radius 6. Close (X), chevrons (left is Back), settings (a gear), split (one line that parts in two), reset (a turning arrow) and set position (a map pin). Shows its name in a tooltip.

**Icon toggle.** 32x31, radius 8, an icon in the middle, raised like a button. Off: a Secondary button with a `TEXT_MUTED` icon. On: `ACCENT_TINT` fill, border and lower edge `TINT_EDGE`, `ACCENT_STRONG` icon. Its name shows in a tooltip. Used in the bar.

**Tab.** Opens a page of the side panel, and closes it. 44x44 at the right edge, the shop's from y 104 and the orders' from y 160, rounded 10 on the left, 1 px border and a lower edge of 3 in `TEXT_SUBTLE` while closed, `EDGE` once open. Always `SURFACE`, or `TRACK` while the mouse is on it, never blue. The page's picture is in the middle. With the panel out it joins the panel's left edge without a line between them. A tooltip left of it names it and says what its badge counts: "Shop · 2 in the cart", "Orders · 3 to pick from".

**Badge.** 18 high, round ends, `TEXT` with a `SURFACE` ring, Caption SemiBold `SURFACE`, on a tab's top left corner. "99+" above 99, none at 0. The shop's counts what is in the cart, the orders' those he can pick from.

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

**The bar** (top left, 12 in and 12 from the top): a Card 540 wide (500 in the 800 wide window, beside the side panel's place) and 48 high with everything the player needs. From the left: a coin 18 wide, the money at x 36 ("120 €", Title Bold, "€" in `TEXT_SUBTLE`), a divider, the goal or what he does over the way, the Follow and Path icon toggles, whose tooltips name the state ("Follow: on"), and the menu button, which opens the Esc menu. The menu button is a Secondary button of the toggles' size with a pause icon (two bars 3x12, 4 apart, `TEXT`) and the tooltip "Menu · Esc"; it is always white, also on arrival. While the last save has failed, a warning sign (16 wide, `TEXT`) stands after the money's slot and moves the goal 24 right; its tooltip says "Could not save". The goal is "near" or "in" (Body, `TEXT_SUBTLE`) when it has no street of its own, its name (Title SemiBold), and right-aligned the distance (Body SemiBold) and time left (Body, `TEXT_SUBTLE`), "1.90 km · 5 min"; "Finding route…" while its route is searched. With no order it is "Waiting for orders…", or "No restaurants here yet" when no open area has one (Body, `TEXT_MUTED`, in the name's place; "Waiting…" and "No restaurants" where that doesn't fit), over an empty way. While he picks: "Pick an order" and "Auto-pick in 8 s" (the time SemiBold), over a bar that empties; once he has pointed at an order only "Pick an order", on the money's line. At the restaurant: "Making the order" and "Ready in 12 s". The way of an order is a progress bar with the restaurant's picture in the middle and the client's house at the end, 16 each on a white circle r 10, and the player's face, 18 on the same circle, where he is; the way to a shop has a goal ring at its end. The bar keeps 8 from the Debug button and 12 from the place of the open side panel; under 500 wide it is 72 high with the distance and time on a second row. A long name is cut with "…" and hovering it shows the full one; money, distance and time are never cut. The bar never moves with the goal, the money, the side panel or the debug window.

When he delivers an order or reaches a shop it opens to 72 high in 0.2 s, tinted `ACCENT_TINT`, with the player's face (26, happy, or proud at a shop; the one on the way goes), "Delivered!" and what the order earned ("+18 €", with "×1.5" before it when the client's area has a multiplier; in a narrow bar that goes first) on the second row, while the money's digits roll for 0.7 s. At a shop it says "2 items received" and what an order pays now ("1 km pays 36 €"), and the money does not roll. In a narrow bar "1 km pays" goes first, then " received". Money spent or refunded changes at once. After 1.2 s it closes in 0.15 s on what he does next. An arrival while it closes opens it again from its current height. The space it opens into stays reserved.

**Side panel** (docked right, 276 wide, full height): slides out from the right edge under its tabs, with an awning of white and coloured scallops (`ACCENT` for the shop, `FOOD` for the orders) along its top, a title with its picture, and a close icon button. The map's centre moves to the middle of what it leaves free. In a window under 768 wide it is a Card 248 wide from y 92 to 24 above the bottom, without awning and title. The tab of the page it shows, the close button and Esc close it, the other tab changes the page; the game goes on beside it. While it is out it may cover the Debug button.

**Shop** (a page of the side panel): the tabs Items and Cart ("Cart · 2"), a showcase, a scrolling list, a divider, what an order pays and a footer, the last two the same on both tabs.
- **Showcase**, on Items in a high enough window: `WALL`, radius 9, up to 132 high, with a larger picture on a lit stand of the item he last pointed at, its name, its effect, and what 1 km would pay with it, or what he still has to save.
- **Item row**, 40 high and 46 apart, `ROW` with a lower edge of 2: the picture (28 on a `WALL` tile of 34) with a badge "×2" for how many he owns, the name, under it the effect ("+5 € an order"), and a price button. The picture of one he can't pay for is gray. A long name goes on beside the effect.
- **Cart row**, 48 high and 54 apart: one unit with a picture of 36, the price paid and a close icon button that refunds it.
- **What an order pays**: the player's face (26), "1 km order pays" and the amount. When the cart changes it: today's amount, an arrow and the new one.
- The footer is "Go to shop after this order", or "Go to shop now" when he has none (Primary, disabled with an empty cart); "Shop is next" and Cancel once the trip is queued; "On the way to the shop"; or "No shop in the open areas yet".

**Orders** (the other page). It comes by itself when there are orders to pick from, and what was there before comes back when one is taken. In a small window with the debug window open only the tab's badge shows them.
- **Picking:** "Auto-pick in" and the seconds left (Figure) over a bar 6 high that empties. Once he points at a card the time is gone for these orders: "Take your time" (Body, `TEXT_MUTED`) stands alone there. Then a card for each of the three orders, `ROW`, radius 9, a lower edge of 2, 80 high and 90 apart (58 and 64 in a small window). It has the restaurant's street and the client's, each after its picture (16), what the order pays (Figure, right), "649 m · 3 min" and Take. The distance is the one he is paid for; the time is all of it, which its tooltip says. The one taken by itself has the Primary button, the others Secondary ones; on its top edge, over the pay, is a gold banner 64x20 (56x14 in a small window) with "Best" (Caption SemiBold, `TEXT`). The card he last pointed at, at first the best, has a ring 2 wide in `ACCENT` 1 inside its edge, and its way is on the map. A press anywhere on a card takes the order.
- **Taken:** "Picking up", "After the shop", "Making the order" with the seconds left, or "Delivering" (Body SemiBold), over its card without a button.
- **None:** "No orders yet" or "No restaurant in the open areas yet" (Body, `TEXT_SUBTLE`, centred).

**Debug window** (top right, 8 left of the side panel's tabs and moving with them, 300 wide, height fits its content; it starts 8 under the opened bar, y 92, when they share columns): a Card. Header row: "Debug" Body SemiBold, the page dropdown (Graph, Pathfind, Tiles, Areas, Shops) and a close icon button. Then the page, sections 12 apart. Every checkbox of the old window is a switch row. Filter sections (Levels, Classes, Paths with All/None buttons) sit in a collapsible "Filters" row on the Graph and Pathfind pages. The Debug corner pill is hidden while the window is open. In a window under 768 wide it and the side panel don't fit side by side, so the one opened last closes the other.

## Pictures and the player's face

Item pictures, the coins, the padlocks, the shops, restaurants, clients and the faces are colour PNGs in `assets/items`, `assets/ui` and `assets/faces`, with their SVGs. `src/art.rs` picks an item's picture by a word in its name; anything else gets the parcel.

The player's face shows what happens to him, on the map and beside what an order pays. The highest rank wins; one of the same rank replaces the one shown, a lower one is dropped.

| Face | When | For | Rank |
|---|---|---|---|
| calm | Nothing else | | 0 |
| wink | He put an item in the cart | 0.9 s | 1 |
| worried | He pressed a price he can't pay, in the shop or on a sign | 0.9 s | 1 |
| happy | He delivered an order | 1.5 s | 2 |
| proud | He got his items at a shop | 1.5 s | 2 |
| wow | A new area opened or was bought | 1.5 s | 3 |
| sleep | The Esc menu is open; beside the map he stays calm | While open | 4 |

## Map marks

All marks but area names keep their pixel size at every zoom. The loading screen draws the player, route and goal on `SURFACE` in the same sizes, without the casing; there `ACCENT` is the way walked and `HAIRLINE` the way left.

- **Closed areas:** the map inside them, street names included, goes 85% of the way to its own gray and is then tinted so that white becomes `#8f98a4`, with a `SURFACE` line 3 wide on a `TEXT` line 5 wide around them, none between two of them. Point labels that stand in one are muted as a whole, halo and icon too. The route, marks and chrome keep their colours, and so does the ground outside all areas. When an area opens or is bought its colours return at once. The debug window's area tones and the editor show closed areas their own way instead. The closed area whose sign is open is lit with `SURFACE` at 18% and gets a `SURFACE` line 5 wide on a `TEXT` line 9 wide around it, at every zoom.
- **Sign** (`src/sign.rs`): at every zoom, pointing at a closed area opens its sign at once, one at a time. An area is far when it is for sale but borders no open one. The sign is a Card 152 wide on two legs (5 wide, 12 showing, `TEXT`), with the area's name (Lead, centred, up to two lines), "Orders pay ×1.5" when its multiplier is not 1 (Body SemiBold, `ACCENT_STRONG`), a padlock and "12 / 25 orders" over a progress bar (6 high, `BAR_TRACK`, filled with `TEXT_SUBTLE`) until the conditions are met, and its price. The price is a Disabled button until then, a savings bar while he can't pay, and a Primary button that buys the area on release. The padlock is a picture 10x12, brass. The sign of a far area is `SAVINGS_TRACK` with a `SWITCH_OFF` edge. It has a gray padlock with "No open neighbour", then "12 / 40 orders" without a bar while orders are missing, and its multiplier and price in `TEXT_MUTED`. Nothing on it can be pressed. The sign stands on its mark's foot, or at the mouse where that would put it outside the window, over chrome or over the player. Where no spot is free it lies over the chrome or the player, never outside the window, and then what it covers doesn't see the mouse if the sign has a price button. It stays while the mouse is on its area, while a button is down, and, if it has a price button, while the mouse is on the sign. It moves when it would cover chrome or the player, unless the mouse is on it. A gliding map or a purchase never opens one with its price under the mouse. It covers labels and hides none.
- **Area mark** (`src/sign/mark.rs`): every closed area has one, at every zoom, where a sign first fits inside it when he zooms in. It is hidden while its sign is open. It is a small board on one post, with a 1 px `TEXT` rim and a lower edge of 2.
  - Sizes (whole mark): Large 24x28, Small 18x22, Mini 12x15, and a dot 7 wide. Large next to an open area, else Small, and Mini under z12.5. One that would touch another mark gets smaller, down to a dot; none is left out.
  - Colours: far is `SAVINGS_TRACK` with a `SWITCH_OFF` edge and a gray padlock. Orders missing is `SURFACE` with an `EDGE` edge and a brass padlock. Money short is the same board with a gold coin. To buy is `ACCENT` with an `ACCENT_EDGE` edge and the same coin.
  - Pictures: the padlock is 14x16 on Large and 10x12 on Small, the coin 16 and 12. Mini has a `TEXT` keyhole, or a coin 6 wide without its "€". A dot has none.
  - From z12.5 the area's short name stands 2 under it (Caption SemiBold, `TEXT` on a `LOCKED_WHITE` halo), unless it is over 2.2 times wider than the area or touches another mark or name. The map leaves out its own name of that area, and every label a mark or its name would touch, also while the sign is open.
- **Player:** halo circle r 21 `ACCENT` at 28%, white circle r 15, his face 26 wide. All of it 1.35 times larger while he is happy, proud or amazed. On a delivery "+18 €" (Title Bold, `ACCENT_STRONG`, white outline) stands over his head. The halo means "you". While no orders are there he wanders the streets at half speed, with no route. On the way to the client he has an orange bag, 20 wide, at his lower right. While the restaurant makes the order a ring r 19 fills clockwise around him: `ACCENT` 5 wide on `BAR_TRACK_TINT`, with a white rim.
- **Walk route:** white casing 9 wide under an `ACCENT` line 5 wide, round joins and caps.
- **Restaurant:** a picture 28x28 of a round red board with a fork and a knife, on a post. The game shows those in open areas, the debug window's "Show restaurants" and the editor all, with numbers. While he waits there and would hide it, it stands 38 higher. The one of the order he points at is lit like a place being placed in the editor.
- **Client:** a picture 28x28 of a house, at the end of the way he delivers to or points at.
- **Way of an order to pick from:** dashed. Him to the restaurant: `TEXT_SUBTLE` 3 wide, dashes 6 and 7 apart, on white 7 wide. From there to the client, over it: `ACCENT` 4 wide, dashes 9 and 8 apart, on white 8 wide.
- **Tags** over the restaurants while he picks: a Badge with what the order pays, or "2 orders". The one he points at is `ACCENT`, 4 higher and has its own pay. One that would touch another tag or chrome is left out.
- **Shop:** a picture 28x28 of a small board on a post, with a blue and white awning, an orange bag and a white outline. The tab and the panel's title show it without post and outline. The game shows the shops in open areas. The debug window's "Show shops" and the editor show all, with their number beside them. One being placed stands on an `ACCENT` circle r 16.5 with a `SURFACE` rim r 18.
- **Edge goal marker:** shows while any part of the mark he goes to is off screen or under chrome. White circle r 12 with the shop, restaurant or client 18 wide, and an `ACCENT` wedge (tip 21 from the centre, base 20 wide at 6) with a 1.5 white casing, pointing at the goal. It sits on the line from the middle of the map's free part to the goal, as far out as its 56x56 box stays in the window, clear of all chrome and no farther than the goal. Hidden when that is under 48 from the centre, or when Path is off. Not clickable.
- **Pathfind route:** white casing 7 under a 4 wide line, `PATH_ROUTE`, or `PATH_PARTIAL` while partial.
- **Pathfind start and end:** white circle r 7 with a 3 wide ring in `PATH_START` or `PATH_END`; snap points are 3 r dots in the same colour with a white 1 px edge.
- **Area name** (the debug window's Areas page and the editor, instead of the map's labels): see [`editor-design-system.md`](editor-design-system.md#areas-on-the-map).

**Order, bottom to top:** map, area tones, line labels (street names), closed areas and their line, the light and line of the one at the mouse, walk route, the way of an order to pick from, point labels (places, water, parks, POIs), debug tile and graph overlays, area names, area marks, shops, restaurants, client, tags, edge marker, debug pathfind, hover card, the ring while he waits, player, bag, chrome, the open sign, tooltips, loading screen, scrim, Esc menu, its tooltip.
