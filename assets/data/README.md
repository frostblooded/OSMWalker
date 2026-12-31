# Game data files

Everything the game is made of that is not code: places, rules, numbers, texts. It is the same for
every player and committed to git. What belongs to one player (money, position, orders delivered,
areas bought) never goes here: it all goes in the one save file, `save.json`.

## Structure

```
assets/data/
  <class>/              one folder per kind of thing, plural snake_case, named like its Rust type
    properties.json     what we decide about each thing; written by the editor or by hand
    <source>.<ext>      imported data, one file per source, never edited by hand
```

Rules for every data file, old and new:

1. **One folder per class.** A new kind of thing (shops, orders, characters) gets its own folder. A
   new property of an existing thing goes in that thing's `properties.json`, not in a new file.
2. **`properties.json` maps a thing's id to its properties**, each under its own name:
   `{"Център": {"conditions": [{"type": "goals_completed", "goals": 5}]}}`. A thing with nothing set
   is left out.
3. **A value lives inside the thing that owns it.** An area's conditions are in the
   area. A value that several things share is a class of its own: it gets a folder, and the
   others name it by id.
4. **A value that can be of several types is an object with a `type`**, which is a variant of a Rust
   enum. Lists are JSON arrays, also with one element.
5. **Files must merge well in git:** JSON, pretty-printed, one value per line, keys sorted, a
   newline at the end. Saving without a change must give the same bytes.
6. **Ids never change** once other data or a save names them.
   In the game each thing is an entity (`src/entity.rs`), and no two may have the same id, whatever
   they are. A new one is the time in milliseconds, so later things have higher ids. Only areas have
   a name for an id, which the entity's number is made from.
7. **Imported data stays apart from decisions**, so importing it again never loses our work. Say in
   this README where it came from and how it was made.
8. **One Rust module reads and writes a file.** A missing file means nothing is set. A broken or
   unknown value is an error, never skipped, so that the editor can't save over it.
9. **When single things grow large** (a character with dialogue, a quest), that class uses one file
   per thing, `<class>/<id>.json`, with the thing's properties at the top level, instead of
   `properties.json`.

## `areas/properties.json`

By area: its name, with " (2)" on the second area of the same name.

- `conditions`: the area is closed to the player until all of them are met. `goals_completed`: he
  has delivered at least `goals` orders.
- `price`: in whole euros. The area is closed until he buys it too, which he can once all conditions
  are met. Left out when it is not for sale.
- `multiplier`: the euros for each order to a client in the area times this, a number above 0, after what
  his items change. Left out when it is 1.
- `name`: shown in place of the built-in name. The id stays. Left out when it is not renamed.
- `children`: the ids of the areas merged into this one. Together they are one area, with this one's
  name, conditions, price and multiplier. A child has no children and only one parent; its own stay
  in the file, unused until it is split off. Left out when there are none.

`src/conditions.rs` reads and writes it; `cargo run editor` edits it.

## `items/properties.json`

What shops can sell, by item: `{"1798387200000": {"modifiers": [{"by": 1.5,
"type": "earn_times"}], "name": "Bicycle", "price": 200}}`. All three are always there.

- The id is a number that is never used again, also after the item is deleted, because saves name
  the items a player has. An item that is deleted stops working; to only stop selling it, take it out
  of the shops.
- `name`: as the player sees it.
- `price`: in whole euros.
- `modifiers`: what each one that he has does for him. `earn_more`: `euros` more for each order.
  `earn_times`: the euros for each order times `by`, a number above 0. All additions count before the
  multipliers. `walk_times`: his walking speed times `by`, a number above 0.

`src/items.rs` reads and writes it.

## `shops/properties.json` and `restaurants/properties.json`

By shop or restaurant, with ids like those of the items: `{"1798387200000": {"position": [42.6977, 23.3219]}}`.

- `position`: latitude and longitude. Left out until it is placed on the map; it is kept, as
  `{}`, but not in the game yet.
- `sells`, of a shop: the ids of the items it sells, each once. Left out when it sells none. An id
  that no item has is kept, and means nothing in the game.

An item in a cart that no shop on the map sells any more is refunded when the game starts.

Orders come from the restaurants in open areas; without one there are none.

`src/places.rs` reads and writes it.

## `gameplay/properties.json`

The numbers of the game's rules: `{"pay": {"base": 8, "min": 2, "per_km": 12}}`. A value is left out
when it is the default.

- `pay`: what an order pays, in whole euros. `base`: for any order, 5 by default. `per_km`: for each
  kilometre from the restaurant to the client, 10 by default. What his items add comes on top, then
  the multipliers of his items and of the client's area change the sum. `min`: the least an order
  pays after all that, 1 by default.

`src/gameplay.rs` reads and writes it; `cargo run editor` edits it.

## `pois/properties.json`

What the map shows of OpenStreetMap's points of interest, by part: `{"dots": {"shown": true},
"icons": {"shown": true}, "names": {"shown": true}}`. A part that is not shown is left out, so with
no file none is.

- `icons`: the icons of those that have one. `dots`: the dots of the others. `names`: the names of
  both, also when the icon or dot is not shown.

`src/pois.rs` reads and writes it; `cargo run editor` edits it.

## `areas/areas.topojson`

312 areas that cover all of Sofia municipality with no gaps and no overlaps: neighbourhoods, housing
estates, industrial zones, parks, villa zones, towns and villages with their land. Each has a `name`
(Bulgarian) and a `kind`. Neighbours share their border lines, so they always meet exactly. Opens in
QGIS or mapshaper.org. `src/areas.rs` reads it.

Some names occur twice, for areas in different districts.

### Sources (downloaded December 2026)

- Neighbourhoods: Sofiaplan, <https://api.sofiaplan.bg/datasets/297> (data of 2019). It states no
  licence.
- Village lands: GIS-Sofia, <https://urbandata.sofia.bg/dataset/dc4dea5e-2b41-46a5-bc17-ca1fe218b359>,
  CC Attribution.
- Planning units, to divide the rest: Sofiaplan, <https://api.sofiaplan.bg/datasets/266>.
- The letter case of names: OpenStreetMap contributors.

### How it was made

The three layers were cut into one another with mapshaper. A piece inside an official neighbourhood
belongs to it. A piece outside belongs to the village whose land it is on, and a leftover sliver to
the neighbour with the longest shared border. The result was dissolved per area, simplified to 3 m,
and quantised to about half a metre. Village land with no matching settlement stays an area of its
own.
