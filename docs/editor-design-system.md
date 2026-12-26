# Editor design system

The look and parts of the editor (`cargo run editor`, `src/editor.rs`). Colours, type, shape, buttons, icons and tooltips come from [`design-system.md`](design-system.md); this file has what only the editor adds. Everything is drawn with `src/ui.rs`.

## Principles

- The editor is the game without the player: the same map, pan, wheel zoom, Debug button and bottom line, plus one panel.
- Properties are edited where they are shown. No OK button, no dialog: every change is saved at once.
- The panel is generic. It shows the values the data has, in the data's order, and a new thing starts with the data's own defaults (`Condition::default()`), never with ones the editor makes up.
- Borrow ideas from Godot's inspector (property rows, folded arrays), not its look.

## Window

1280x720, resizable. The map is left, the panel right, full height, `SURFACE`, no shadow. The Debug button, the debug window and the bottom line ("60 fps · z12.00" and the credits) keep to the map's right edge.

- **Panel width:** 300 at the start, at least 260, at most half the window. The map keeps 324. Under 584 px of window the panel stays at 260 and the map and its credits get cut.
- **Splitter:** the panel's left edge, grabbed within 4 px. A 1 px `HAIRLINE` line and a 3x24 grip in `SWITCH_OFF`. Under the mouse or dragged: a 2 px `ACCENT` line, `ACCENT` grip and the resize cursor.
- **Click or drag:** a press on the map that moves less than 4 px selects the area under it; more pans.

## Panel

12 padding. From the top: the Mode row, a divider at y 52, then the mode's own content. The save line is fixed at the bottom, 12 from the edge.

| State | Shows |
|---|---|
| Mode None | Only the Mode row |
| Nothing selected | "Click a neighbourhood", Body `TEXT_SUBTLE` |
| Selected | Its name (Title SemiBold, cut with "…" and a tooltip), 12 under it its properties |
| After a save | "Saved", Caption `TEXT_SUBTLE` |
| Save failed | "Could not save", Body SemiBold, and a Secondary Retry button on the right |

## Parts

**Property row** (`property_row`). 28 high. The name on the left, Body `TEXT_MUTED`, in 30% of the width but at least 84; the value takes the rest. Every property uses it, so the values line up.

**Value button** (`value_button`). A value that opens something. 28 high, `SURFACE`, 1 px `CONTROL_BORDER`, the control radius. The value on the left, 10 in, Body `TEXT`; a `TEXT_MUTED` icon on the right. Hovered: `TRACK`. Open dropdown: `ACCENT` border.

**Dropdown.** A value button with a down chevron. Its list opens 4 under it, as wide, `SURFACE`, radius 8, a soft shadow, 4 padding, rows 28 high. The hovered row is `TRACK`; the chosen one is SemiBold with an `ACCENT` check. It lies over the panel, which ignores the mouse until the list closes. A press off the list or Esc only closes it.

**Array** (`ArrayProperty`). Holds any kind of element. A property row whose value button says "Size N", with a right chevron (folded) or a down chevron (open). Open, 4 under it: a frame (1 px `HAIRLINE`, radius 8, 8 padding) with one row per element, 4 apart, and an "Add element" Secondary button over the whole width.

- Element row: the index from 0 (Caption `TEXT_SUBTLE`, 24 wide), the element's own content, a close icon button at the right with the tooltip "Remove element".
- An empty array shows only the button. A new element goes last and is scrolled into view.
- More rows than fit scroll with the wheel, one row a step, with a 4 px `SWITCH_OFF` thumb. The button never scrolls away.

**Condition** (an array element). The type's name (Body `TEXT`, cut with "…") and its values as number fields, 52 wide, right-aligned.

**Number field** (`Column::field`). The game's number field, with a text cursor:

- A click puts the cursor at the nearest place between digits. It is solid right after typing or moving, then blinks once a second.
- Digits go in at the cursor. In a new field with 0, 1 typed left of the 0 gives 10. Left, Right, Home, End, Backspace and Delete work as in any text field. At most 4 digits.
- Enter or a press anywhere else saves; Esc brings the old value back. Closing the window saves too. An empty field keeps the old value.

**Buttons.** The panel uses only Secondary buttons and icon buttons: nothing in it is the one main action, and edits need no confirming.

## Areas on the map

Drawn by `src/areas.rs`, in the editor and on the debug window's Areas page. They replace the map's own labels.

- **Tone:** each area has one of `AREA_COLORS`, never a neighbour's, over the map. An area that is locked at the start is dark, an open one light. Every area has a thin border.
- **Hovered and selected:** an `ACCENT` line on a white casing along the border; selected it is thicker, over an `ACCENT` tint.
- **Name:** the largest that fits inside the area, on one line or two: Title Bold, Body SemiBold, then Caption SemiBold without its prefix ("ж.к.", "кв."). Open: `TEXT` on a white halo. Locked: white on a `TEXT` halo.
- **Conditions under a locked area's name:** every one, never only the highest. With room: a heading "Unlock condition(s)" and a row each, "Goals completed 10". With less: a padlock and all numbers, "5 · 10 · 20", 6 to a line. With less still: the padlock alone. The hover card always has the list.
- **No room for the name:** a padlock alone, inside its area, 2 px from locked labels and 16 px from open ones, or nothing.
- Labels are placed once per zoom for the whole city, so panning never moves them.

## Adding to it

- **A property:** a `property_row` in `Editor::properties`, and its value in the class's `properties.json` (`assets/data/README.md`).
- **A list:** an `ArrayProperty` with a closure that draws one element.
- **A condition type:** a variant of `Condition` in `src/conditions.rs` with its default, name and value.
- **A mode:** a variant of `Mode`. The debug display it needs goes on the debug window, is turned on when the mode is picked, and mode None turns every debug display off.
