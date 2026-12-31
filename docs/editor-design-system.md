# Editor design system

The look and parts of the editor (`cargo run editor`, `src/editor.rs`; the panel is `src/editor_panel.rs`). Colours, type, shape, buttons, icons and tooltips come from [`design-system.md`](design-system.md); this file has what only the editor adds. Everything is drawn with `src/ui.rs`.

## Principles

- The editor is the game without the player: the same map, pan, wheel zoom, Debug button and bottom line, plus one panel.
- A mode takes care of one thing: shops, restaurants, items and the pay of orders (Gameplay) each have their own.
- Properties are edited where they are shown. No OK button: every change is saved at once. Only picking an object from a list of them opens a popup, and one press there is enough.
- The panel is generic. It shows the values the data has, in the data's order, and a new thing starts with the data's own defaults (`Condition::default()`), never with ones the editor makes up.
- Borrow ideas from Godot's inspector (property rows, folded arrays), not its look.

## Window

1280x720, resizable. The map is left, the panel right, full height, `SURFACE`, no shadow. The Debug button and the debug window keep to the map's right edge, the bottom line (the credits and "60 fps · z12.00") to its left one.

- **Panel width:** 300 at the start, at least 260, at most half the window. The map keeps 324. Under 584 px of window the panel stays at 260 and the map and its credits get cut.
- **Splitter:** the panel's left edge, grabbed within 4 px. A 1 px `HAIRLINE` line and a 3x24 grip in `SWITCH_OFF`. Under the mouse or dragged: a 2 px `ACCENT` line, `ACCENT` grip and the resize cursor.
- **Click or drag:** a press on the map that moves less than 4 px selects the area under it, and with Ctrl or Shift adds or removes it. More pans, and with Shift draws a selection box that adds the areas fully inside. Ctrl+A selects all.

## Panel

12 padding. From the top: the Mode row, a divider at y 52, the Name row or the title, then the properties from y 100. The modes other than Areas have no title, and what they show starts at y 64. Properties that don't fit scroll together, with a 4 px `SWITCH_OFF` thumb. The save line is fixed at the bottom, 12 from the edge.

| State | Shows |
|---|---|
| Mode None | Only the Mode row |
| Nothing selected | "Click an area", Body `TEXT_SUBTLE` |
| One selected | Its Name row in the title's place, 8 under it its properties: Unlock price, Multiplier, Conditions, Children |
| Several selected | "3 areas" (Title SemiBold) and a close icon button "Clear selection", then the properties of all of them |
| Mode Shops | The shops, one row each, and only their marks on the map |
| Mode Restaurants | The restaurants, the same way |
| Mode Items | The items, one row each; no marks on the map |
| Mode Gameplay | What every order pays: Base pay, Pay per km and Min. pay, 8 apart, whole euros, 0 allowed; no marks on the map |
| Mode OSM | The switches "POI Icons", "POI Names" and "POI Dots", 4 apart. Icons show from z16, dots from z17, names from z17 (z18 without an icon); hospitals, museums, places of worship and stations one zoom earlier for icons and names. Park names, which include some ruins and playgrounds, always show |
| After a save | "Saved", Caption `TEXT_SUBTLE` |
| Save failed | "Could not save", Body SemiBold, and a Secondary Retry button on the right |

## Parts

**Property row** (`property_row`). 28 high. The name on the left, Body `TEXT_MUTED`, in 30% of the width but at least 84; the value takes the rest. Every property uses it, so the values line up. A name must be narrower than 84: "Minimum pay" is not, so it says "Min. pay". A value that differs from its built-in one ends in a reset icon button, "Reset to" and that value.

**Value button** (`value_button`). A value that opens something. 28 high, `SURFACE`, 1 px `CONTROL_BORDER`, the control radius. The value on the left, 10 in, Body `TEXT`; a `TEXT_MUTED` icon on the right. Hovered: `TRACK`. Open dropdown: `ACCENT` border.

**Dropdown.** A value button with a down chevron. Its list opens 4 under it, as wide, `SURFACE`, radius 8, a soft shadow, 4 padding, rows 28 high. The hovered row is `TRACK`; the chosen one is SemiBold with an `ACCENT` check. It shows at most 8 rows, then scrolls. A cut name shows in full in a tooltip, on the button and in the list. It lies over the panel, which ignores the mouse until the list closes. A press off the list or Esc only closes it. The debug window's page dropdown is the same one.

**Array.** Holds any kind of element. A property row whose value button says "Size N", with a right chevron (folded) or a down chevron (open). Open, 4 under it: a frame (1 px `HAIRLINE`, radius 8, 8 padding) with one row per element, 4 apart, and an "Add element" Secondary button over the whole width, `Disabled` with a tooltip that says why when there is nothing to add. A list filled elsewhere (Children) has no button, and its rows end in a split icon button.

- Element row: the index from 0 (Caption `TEXT_SUBTLE`, 24 wide), the element's own content, a close icon button at the right with the tooltip "Remove element", or with several selected "Remove from all 3" or "Remove from 1 object".
- The list of mode Shops, Restaurants or Items is the elements and the button alone, over the panel's whole width: the mode names it, so it has no property row, no fold and no frame.
- An empty array shows only the button. A new element goes last, is scrolled into view and is ready to type in.
- An element with properties of its own (an item, a shop) folds: a chevron after the index, its name and a short value. Open, its property rows stand under it, 4 apart, and 12 before the next element.

**Several values.** With several areas selected, a property shows what all of them have, and an edit sets it for all of them.

- A field whose values differ says "Mixed" (`TEXT_SUBTLE`), a condition's as well as the unlock price's and the multiplier's. Under the row, a line per value, the most frequent first: `2 objects have value "5"`. From 6 values on, the first 4 and "2 more values", which unfolds the rest.
- A row that only some have ends in a missing line: `2 objects don't have it`. Its value line shows even when there is only one value, so the lines add up to the selection.
- The lines say "objects" and never name what is listed. They are 20 high, 4 apart; hovering one outlines those it counts on the map, and a press selects them.
- "Add element" first fills the row that some lack; the number typed then is set for all.

**Children.** The areas merged into this one: a property row "Children" with "Size N" and a frame with a row each. Always one level: merging a merged area brings its children along beside it. The split button of a row makes that child an area of its own again, with the name and properties it had. The one at the end of the Children row, folded or open, does it for all of them: "Split into 298 areas".

**Merge.** Under the properties of several areas: a "Merge into" dropdown, a line or two on what stays, and "Merge 3 areas" (Secondary). With merged areas among them also "Split 1 merged".

**Condition** (an array element). The type's name (Body `TEXT`, cut with "…") and its values as number fields, 52 wide, right-aligned.

**Shop** and **restaurant** (array elements). The name of the area it stands in, "Outside the areas" or "No position", a pin icon button "Set position" and the close icon button. Pressed, the pin button is armed and the row says "Click on the map"; the next click there sets the position. Panning keeps it armed; Esc or the pin cancels. A new one starts armed. A shop folds, and a new one starts open: under it the array "Items", the names of what it sells, which only the popup adds to. Folded, its row says "1 missing" or "Empty" when that is so. An item that no longer exists is a warning icon and "Missing item", with its ID in a tooltip.

**Item** (a folding array element). Its price on its row; open, its Name, Price and Modifiers.

**Popup** (`src/picker.rs`). Picks one object of any kind: a title, a search field and rows of a name and an optional note, such as "Add an item" with prices. A Card over a `SCRIM` in the window's middle, at most 400 wide, with a close icon button.

- The search is always being typed in and leaves the names that have it, whatever the case. The popup keeps its size and place while it filters. With nothing left: "No matches", Body `TEXT_SUBTLE`.
- Rows are 28 high, `TRACK` under the mouse, at most 12, then the wheel scrolls them one by one. A cut name shows in full in a tooltip.
- A press on a row picks it and closes the popup, as Enter does when one row is left. The close button, Esc and a press outside only close it. Ctrl+Z empties the search. Nothing else takes input meanwhile.

**Modifier** (an array element). A dropdown with its type, "+ pay", "× pay" or "× speed", and its value as a number field.

**Number field** (`Column::field`). The game's number field, with a text cursor:

- A click puts the cursor at the nearest place between digits. It is solid right after typing or moving, then blinks once a second.
- Digits go in at the cursor. In a new field with 0, 1 typed left of the 0 gives 10. Left, Right, Home, End, Backspace and Delete work as in any text field: Ctrl takes a word at a time, Shift selects, and all but Home and End repeat while held. At most 4 digits; a price, an unlock price or a value of mode Gameplay takes 5, in a field 72 wide, and a multiplier, of an item or an area, takes a decimal point and 5 characters, in a field 72 wide for an area. Its unit is left out where the panel has no room for it.
- Enter or a press anywhere else saves; Esc or Ctrl+Z brings the old value back. Ctrl+A or a double click selects all the text; a drag, which can leave the field, or a Shift+click selects part of it. Typing replaces what is selected, and Ctrl+C, X and V copy, cut and paste. A paste leaves out what the field doesn't take. Closing the window saves too. An empty field keeps the old value.

**Text field.** The value of the Name row: 28 high, the text left-aligned 10 in, cut with "…" at rest. It has the keys of the number field, scrolls only as far as it must to keep the cursor inside, and shows selected text on `TINT_EDGE`, without the cursor. It takes at most 40 characters, only those the game's bar can draw. An area's empty name brings the built-in one back; an item keeps the old one.

**Undo.** Ctrl+Z takes back the last edit (a value, an element, a name, a position, a merge, a split, a switch), in one order for all modes, and brings back the selection from before it. When the edit belongs to another mode, that mode opens. Every step until the editor closes; no redo and no visible control.

**Buttons.** The panel uses only Secondary buttons and icon buttons: nothing in it is the one main action, and edits need no confirming.

## Areas on the map

Drawn by `src/area_map.rs`, in the editor and on the debug window's Areas page. They replace the map's own labels.

- **Tone:** each area has one of `AREA_COLORS`, never a neighbour's, over the map. A merged area is one area, in its parent's colour unless a neighbour has it; the others keep theirs. An area that is locked at the start is dark, an open one light. Every area has a thin border.
- **Hovered and selected:** an `ACCENT` line on a white casing along the border; selected it is thicker, over an `ACCENT` tint. Several selected share one outline, and the borders between them stay thin.
- **Name:** the largest that fits inside the area, on one line or two: Title Bold, Body SemiBold, then Caption SemiBold without its prefix ("ж.к.", "кв."). Open: `TEXT` on a white halo. Locked: white on a `TEXT` halo.
- **Conditions under a locked area's name:** every one, never only the highest. With room: a heading "Unlock condition(s)" and a row each, "Orders delivered 10". With less: a padlock and all numbers, "5 · 10 · 20", 6 to a line. With less still: the padlock alone. The padlock is the brass one of the signs, on the same halo as the text. The unlock price comes last, as a row "Unlock price 300 €" or as the last value, "5 · 10 · 180 €". The hover card always has the list; it also says "Orders pay ×1.5" when the area's multiplier is not 1; it is hidden while a shop or restaurant is being placed.
- **No room for the name:** a padlock alone, inside its area, 2 px from locked labels and 16 px from open ones, or nothing.
- Labels are placed once per zoom for the whole city, so panning never moves them.

## Adding to it

- **A property:** a `property_row` in `Panel::properties`, and its value in the class's `properties.json` (`assets/data/README.md`).
- **A pick among objects:** a `Picker` with the names; the one who opens it keeps what they stand for.
- **A list:** a `property_row` with a `folding_button`, then a `frame` with one row per element.
- **A condition type:** a variant of `Condition` in `src/conditions.rs` with its default, name and value.
- **A modifier type:** the same, for what an item changes; its short name must fit the dropdown.
- **A mode:** a variant of `Mode`. The debug display it needs, if any, goes on the debug window, is turned on when the mode is picked, the other modes' displays go off, and mode None turns every debug display off.
