# anyOS icons

All full-colour icons come from one catalogue of SVG drawings in
`assets/icons`. `tools/icons.py` renders them into the `.ico` files that the
system ships. Apps never carry their own copy of a device or file drawing.

Single-colour glyphs for toolbars and menus are a separate family. They come
from `ico.pak` and are described in [libimage-api.md](libimage-api.md).

## Character

An icon shows a real object from the front, reduced to a few flat shapes. The
silhouette has to identify the object without colour or label. There are no
faces, no emoji and no letters as decoration. Only applications and guest
systems sit on a tile, see below. Trademarks and logos of other vendors are not drawn. That includes
connector and radio logos, so Bluetooth shows an adapter with radio waves.

The only exception are the mail services in `providers`. People look for the
sign of their own mailbox when they add an account, so these four files show
Microsoft, Exchange and Gmail as themselves. They are used for nothing else.
The signs are trademarks of Microsoft and Google and are not covered by the
licence of anyOS. anyOS is not affiliated with either company.

Guest systems of virtual machines are the second kind on a tile. `guests`
has one drawing for each family: `windows`, `windows-server`, `linux`, `bsd`,
`dos`, `anyos` and `other`. Each shows something that people know from the
system: a window with four panes, the same window with a server, a penguin, a
trident, a monitor with a prompt, the sign of anyOS, a monitor with a question
mark. All are own drawings, none is the logo of a vendor or project. A family
stands for many systems, so the name always stands beside the icon.

The game Forger is the one application with a drawing in depth. Its icon is the
first letter of the logo in the game: stone blocks that glow towards the foot,
with grass on their edges, in front of a forge. `tools/forger_icon.py` draws it
and writes the files for other systems to `assets/platform-icons/forger`:

| File | Use |
|---|---|
| `macos-ios-1024.png` | macOS and iOS, without margin and transparency |
| `windows.ico` | Windows, 16 to 256 px |
| `linux.svg`, `linux-512.png` | Linux |
| `android-foreground.png`, `android-background.png` | the two layers of an adaptive icon, 432 px, letter inside the safe zone |

Change the script, not these files. Run `tools/icons.py build` afterwards.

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

## Shape and light

- Every shape has a fill and no outline. Neighbouring parts differ clearly in
  brightness instead.
- Large surfaces run slightly from light at the top to dark at the bottom.
  There are no highlights, bevels, reflections or contact shadows.
- Lines inside a drawing are at least 3.4 units wide with round ends.
- Corner radii are 6 to 10 units for housings and 2 to 5 for parts.
- Perspective is frontal.

## Colours

Gradients come from `assets/icons/palette.svg`. Sources refer to them by name.

| Name | Use |
|---|---|
| `case` | dark housings, light enough for the dark theme |
| `shell` | light housings, dark enough for the light theme |
| `accent` | displays and the one accent of an object |
| `board` | circuit boards |
| `sheet` | documents |
| `front`, `box` | folders and packages |
| `ink` | badges and symbols on application tiles |
| `tile...`, `rim` | application tiles |
| `scene...` | banner backdrops |

Amber marks contacts and warnings, red marks errors and heat, green marks a
ready state. The same file is used for both themes, so check it on both.

## Applications

Application icons differ from everything else in the catalogue. They share one
shape, a square with continuous corners, and hold a flat symbol instead of an
object. Folders, file types, drives and devices stay free-standing objects.

- The tile covers 53 of 64 units and has one of five backgrounds: `tilewhite`,
  `tilegraphite`, `tileblue`, `tilegrey` or `tilesky`. `tileindigo` is reserved
  for the app launcher of the Dock, which is no program. Other colours appear only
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
PNG at twice its size. A target that is shown larger names its width in the
catalogue: `"welcome.png 1540"`.

Applications keep `Icon.ico` in their bundle directory. It is a generated file
too and must not be edited by hand.

Programs load an icon with `Icon::load_scaled(path, size)`, where `size` is in
physical pixels. It picks the matching frame and scales only for sizes without
one. Device classes are in `/System/media/icons/devices`.
