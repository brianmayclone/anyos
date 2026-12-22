# anyOS icons

All full-colour icons come from one catalogue of SVG drawings in
`assets/icons`. `tools/icons.py` renders them into the `.ico` files that the
system ships. Apps never carry their own copy of a device or file drawing.

Single-colour glyphs for toolbars and menus are a separate family. They come
from `ico.pak` and are described in [libimage-api.md](libimage-api.md).

## Character

An icon shows a real object from the front, slightly lit from above, made of a
few recurring materials. The silhouette has to identify the object without
colour or label. There are no faces, no emoji, no letters as decoration and no
coloured tile behind a glyph just to make icons look alike. Application icons
are the exception, see below. Trademarks and
logos of other vendors are not drawn. That includes connector and radio logos,
so Bluetooth shows an adapter with radio waves.

## Grid

| Drawing | Grid | Used for |
|---|---|---|
| `NAME.svg` | 64 x 64 | 32, 40, 48, 56, 64, 96, 128, 256 px |
| `NAME.small.svg` | 16 x 16 | 16, 20, 24 px |

- Full drawing: the body stays within 3 to 61 units and is centred. Squarish
  bodies are about 50 units wide, wide ones 58, tall ones 56 high.
- Edges of 1 unit lie on half units, so that they are sharp at 64 px.
- Small drawing: every edge lies on a full unit. Only curves and diagonals may
  fall between pixels. Two or three features are enough. No shadow, no
  highlight, no detail thinner than one unit.
- Desktop volumes in `drives` and their badges have no small drawing, because
  the desktop never shows them below 48 px.
- A small drawing is drawn anew. It is never a scaled copy of the full one.

## Light and shadow

- Light falls from above. Surfaces run from light at the top to dark at the
  bottom. Recesses run the other way.
- A highlight of about 1 unit sits just inside the upper edge.
- Objects that stand on something have a flat elliptical contact shadow,
  2 to 3.5 units high. There is no blur and no drop shadow to the side.
- Perspective is frontal. Tilted or isometric views are not used. Hand tools
  such as a pencil, brush, wrench or loupe may be turned within the plane.

## Materials

Colours come from `assets/icons/palette.svg`. Sources refer to them by name.

| Name | Use |
|---|---|
| `alu`, `aluedge` | light housings and their outline |
| `steel` | darker metal, stands, connectors |
| `graphite`, `graphiteedge` | dark housings and their outline |
| `slate` | dark housings in small drawings, light enough for the dark theme |
| `well` | openings and recesses |
| `screen`, `lens`, `cone` | displays, glass, loudspeaker cones |
| `pcb`, `gold` | circuit boards and contacts |
| `paper` | sheets and documents |
| `blue` | the accent. At most one element per device |
| `green`, `amber`, `red` | state and signal, not decoration |

Every body has an outline from its material. It keeps light bodies visible on
the light theme and dark bodies visible on the dark theme. The same file is
used for both themes.

Corner radii: 4 to 8 units for housings, 1 to 3 for parts, half the height for
buttons and lamps. Lines inside a drawing are 1 to 2.4 units wide with round
ends.

## Applications

Application icons differ from everything else in the catalogue. They share one
shape, a square with continuous corners, and hold a flat symbol instead of an
object. Folders, file types, drives and devices stay free-standing objects.

- The tile covers 53 of 64 units and has one of five backgrounds: `tilewhite`,
  `tilegraphite`, `tileblue`, `tilegrey` or `tilesky`. Other colours appear only
  as an accent with a meaning, such as green for activity or amber for notices.
- The symbol is built from a few filled shapes that may overlap and be
  translucent. It has no outline, bevel, reflection or shadow of its own.
- Strokes are at least 3 units wide with round ends.
- No text unless it is the subject, as in the font viewer. The anyOS mark is
  reserved for the system itself and for programs without an icon.
- No window frames, title bars or copies of hardware.
- Below 32 px the tile fills the whole image, so that the symbol gets larger.
  Detailed symbols are drawn anew for this size.
- The idea of the symbol has to be our own. Icons of other systems are not
  redrawn, even when the subject is the same.

All terminals show the same prompt in a different colour.

## State

Badges for missing or failed drivers are separate drawings
(`devices/badge-missing`, `devices/badge-failed`) in the lower right corner.
The program places them over the device icon with `Icon::overlay`. The
desktop marks volumes the same way with `drives/badge-*`. Motifs keep their silhouette
recognisable without that corner.

## Working with the catalogue

```sh
python3 tools/icons.py sync    # copy used palette entries into the sources
python3 tools/icons.py build   # render all targets
python3 tools/icons.py check   # verify that nothing is out of date
```

Rendering needs `rsvg-convert` and Pillow. The system build only copies the
generated files.

To add an icon, draw both SVG files, list the target paths in
`assets/icons/catalog.json` and run `build`. Several targets may share a
drawing. Each `.ico` holds eleven PNG frames from 16 to 256 px and has to stay
below 256 KiB, the limit of the icon loaders. Look at the result at every size
on both `#f6f6f8` and `#202024` before committing.

Files in `scenes` are banners, such as the guest pictures in AVM and the head
of the new-device dialog. A scene draws only the backdrop and places catalogue
drawings on it with `<!-- icon devices/disc X Y SIZE -->`. It is rendered as a
PNG at twice its size.

Applications keep `Icon.ico` in their bundle directory. It is a generated file
too and must not be edited by hand.

Programs load an icon with `Icon::load_scaled(path, size)`, where `size` is in
physical pixels. It picks the matching frame and scales only for sizes without
one. Device classes are in `/System/media/icons/devices`.
