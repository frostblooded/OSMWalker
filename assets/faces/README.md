# Faces

The player's face in each of its seven emotions, 144x144, and `zz.png` (72x90), the two letters over
the sleeping one.

- Source: drawn for OSM Walker, own work, no outside material. The SVG sources are in `svg/`.
- Drawn in full colour with mipmaps. The canvas sizes halve down to the sizes the game draws, which
  keeps small ones sharp: keep the size when you add one.

The same holds for `assets/items` and `assets/ui`.

## Regenerating

Render each SVG at its own width and height to a PNG beside `svg/`, with `render.js` from
`assets/icons/README.md` without its `fitTo` option. Then run this on the folder that holds `faces`,
`items` and `ui`. It gives fully clear pixels the colour of the nearest painted one, or mipmaps put
a dark rim around small pictures.

```python
# Gives fully clear pixels the colour of the nearest painted one, so linear filtering and mipmaps make no dark rim.
import sys,glob
import numpy as np
from PIL import Image
for f in glob.glob(sys.argv[1]+'/*/*.png'):
    a=np.asarray(Image.open(f).convert('RGBA')).copy();have=a[...,3]>0
    while not have.all():
        new=have.copy()
        for ax,s in((0,1),(0,-1),(1,1),(1,-1)):
            h=np.roll(have,s,ax);c=np.roll(a,s,ax)
            i=[slice(None)]*2;i[ax]=0 if s==1 else -1;h[tuple(i)]=False
            m=h&~new;a[m,:3]=c[m,:3];new|=m
        have=new
    Image.fromarray(a).save(f,optimize=True)
```
