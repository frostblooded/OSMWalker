# POI icons

PNG renderings of OpenStreetMap Carto's SVG symbols, used as POI icons. The app recolours every
pixel to white (keeping alpha) and tints it per Carto category at draw time.

- Source: https://github.com/openstreetmap-carto/openstreetmap-carto (formerly gravitystorm/openstreetmap-carto),
  commit `104dc51f8a98517010e3954109675559904db179`, folder `symbols/`.
- Licence: the Carto symbols are CC0 (public domain dedication).
- Files: `symbols/amenity/{cafe,restaurant,fast_food,bar,pub,ice_cream,bank,atm,pharmacy,hospital,doctors,dentist,veterinary,parking,fuel,bicycle_parking,taxi,theatre,cinema,library,post_office,post_box,police,toilets,fountain,town_hall,place_of_worship,charging_station}.svg`,
  `symbols/shop/{supermarket,convenience,bakery,clothes,hairdresser}.svg`, `symbols/highway/bus_stop.svg`,
  `symbols/tourism/{museum,hotel,hostel,artwork,viewpoint}.svg`, `symbols/leisure/{playground,fitness}.svg`,
  `symbols/historic/{monument,memorial}.svg`, `symbols/religion/christian.svg`.
  Each PNG keeps the SVG's base name.

Each 14x14 SVG is rendered at 2x (28x28) and drawn at 14x14 with linear filtering.

## Regenerating

Download the SVGs above into one empty folder (flat, base names only), then in another folder:

```sh
npm init -y
npm install @resvg/resvg-js
node render.js <svg-folder> <repo>/assets/icons
```

`render.js`:

```js
// Renders every Carto SVG in argv[2] to a 28x28 (2x) PNG in argv[3].
const fs = require('fs');
const path = require('path');
const { Resvg } = require('@resvg/resvg-js');
const [src, out] = process.argv.slice(2);
for (const file of fs.readdirSync(src).filter((f) => f.endsWith('.svg'))) {
  const svg = fs.readFileSync(path.join(src, file));
  const png = new Resvg(svg, { fitTo: { mode: 'width', value: 28 } }).render().asPng();
  fs.writeFileSync(path.join(out, file.replace('.svg', '.png')), png);
}
```
