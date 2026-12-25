# Game data files

Facts about the world that the game loads, one file per subject. New data files go here.

## `neighbourhoods.topojson`

312 areas that cover all of Sofia municipality with no gaps and no overlaps: neighbourhoods, housing
estates, industrial zones, parks, villa zones, towns and villages with their land. Each has a `name`
(Bulgarian) and a `kind`. Neighbours share their border lines, so they always meet exactly. Opens in
QGIS or mapshaper.org. `src/neighbourhoods.rs` reads it.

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
