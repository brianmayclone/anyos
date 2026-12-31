# libpdf: read and write pages of PDF files

[Back to the documentation](README.md)

`libs/libpdf` reads a PDF file and gives each page as a list of drawing commands
and as text. It draws nothing itself, [`libpdfraster`](#pixels) does. MXE uses it for
the pictures of macOS programs, [`libpdfedit`](#changes) changes files with it. The crate works without the standard library,
has no unsafe code and takes untrusted files.

```rust
let document = libpdf::Document::open(data)?;   // None: no PDF file
for (number, page) in document.pages().iter().enumerate() {
    let [left, bottom, right, top] = page.crop;  // points, y grows upwards
    for command in document.draw(number) {
        match command {
            libpdf::Command::Fill { path, even_odd } => { /* ... */ }
            _ => {}
        }
    }
}
```

`Page` has the boxes `media`, `crop`, `bleed`, `trim` and `art` and the clockwise
`rotation` of 0, 90, 180 or 270 degrees, which the caller applies. A file with a
password has no pages, `is_locked()` tells it from an empty one.

## Commands

| Command | Meaning |
| --- | --- |
| `Save`, `Restore` | state of the drawing |
| `Transform` | matrix as in PDF, before the current one |
| `LineWidth`, `LineCap`, `LineJoin`, `MiterLimit`, `Dash` | lines |
| `FillColour`, `StrokeColour`, `FillAlpha`, `StrokeAlpha`, `Blend` | sRGB from 0 to 1, opacity, one of 16 blend modes |
| `Fill`, `Stroke`, `FillStroke`, `Clip` | with a path of `Move`, `Line`, `Curve` and `Close` |
| `Linear`, `Radial` | gradients with colours at equal distances |
| `Picture` | pixels, one unit wide and high |
| `BeginGroup`, `EndGroup` | what lies between is drawn on its own and then as one |
| `Mask` | what follows is seen as much as another drawing is bright or covered, `None` ends it |

Letters arrive as `Fill` and `Stroke` with their outlines, tiled patterns as their parts.

## Text

`document.show(page)` gives a `Drawing`: the `commands`, the `letters`, the `runs` and
what is missing in `lacks`. A `Letter` has its characters, its place on the page and
its extent along and across the line. A `Run` is one text command of the file with its
font, size and colour.

TrueType, CFF and Type 1 fonts, drawn fonts (Type 3) and fonts of several bytes are
read. A font that is not in the file is replaced by one of `document.substitutes`,
which the program loads, with the widths of the file. `Lack::Font` names it.

JPEG pictures are read by the program: set `document.file_mut().jpeg` to a function, or they
are missing with a `Lack::Picture`.

`annotations(page)` and `show_annotation(object)` give the notes above a page.

## Limits

Files with a password, JPEG 2000, JBIG2 and fax pictures and gradients of free form
are left out. The page then has a `Lack`, so a program can say so. Nesting, sizes and
the number of steps have limits: a damaged file gives fewer commands and does not
stop the program. The library never runs scripts or opens links of a file.

## Pixels

`libs/libpdfraster` paints commands into memory, smoothed and with all blend modes.

```rust
let view = libpdfraster::view(page, page.rotation, width, height);
let mut surface = libpdfraster::Surface { pixels: &mut pixels, width: 800, height: 1100 };
libpdfraster::paint(&drawing.commands, view, &mut surface);
```

Pixels are `0xAARRGGBB` with colours multiplied by alpha. `paint_part` repeats a part.

## Changes

`libs/libpdfedit` changes files. The [PDF editor](applications.md) is built on it.

```rust
let mut editor = libpdfedit::Editor::new(document);
editor.add_note(0, Shape::Text { area: [72., 700., 300., 740.], text: "Hello" }, &Style::default());
editor.turn_pages(&[1], 90);
editor.undo();
let data = editor.save()?;   // then write it, and call mark_saved
```

- Text, marks, lines, shapes, pictures and notes become annotations with a look of
  their own, so other programs show them and can change them. New text brings along
  the letters it uses.
- `move_pages`, `turn_pages`, `remove_pages`, `insert_page`, `insert_file` and
  `extract` work on pages.
- `save` puts the changed objects behind the original bytes. What the library does not
  know stays in the file. A file with a damaged table is written anew. The result is
  read again before it is returned.
- Ask before you change a file with `document.is_signed()`: the signature then no
  longer holds for the new version.

## A window for PDF files

Three libraries show and edit a file in a program. The PDF editor is the example for all of them.

| Library | Task |
| --- | --- |
| `libs/libpages` | Pages of any kind of document in a window: zoom, scrolling, thumbnails, fields above the page. The document fulfils the trait `Paged` |
| `libs/libpdfpages` | `PdfPages`, a PDF file that fulfils `Paged`: tools, notes, forms, lines of text, search. It has no window and runs in tests |
| `libs/libpdfdesk` | Toolbar, menus, keys and the dialogs for pictures, signatures and pages of other files |

- The program owns the window, the `PageView`, the `PdfPages` and the `Bar`. A `Host` and a `Desk` tell the libraries where they are.
- Functions of `PdfPages` answer with a `Reaction`. Give it to `Host::react`.
- Call `Desk::finish(id)` before a command of the program, for example saving. After a question it runs the command by itself.
- Saving must be possible while `PageView::has_field()` is true, because something is still being written then.

## Writing

The commands and `Writer` are in `libs/libpdfwrite`, which `libpdf` passes on. A
program that only writes depends on that crate alone.

`Writer` takes the same commands and makes a file of them. Pictures and states
that repeat are stored once.

```rust
let mut file = libpdf::Writer::new();
file.begin_page([0.0, 0.0, 595.28, 841.89]);
file.draw(&libpdf::Command::Fill { path, even_odd: false });
let letter = file.shape(&outline, false);   // drawn many times, stored once
file.place(letter, [12.0, 0.0, 0.0, 12.0, 72.0, 700.0]);
file.end_page();
let data = file.finish("Title");
```

`layout::text_pages` wraps plain text into pages and `layout::picture_page` puts a
picture on one. Programs of anyOS use them through [`libprint`](printing.md#print-from-a-program).

Text is written as outlines, so it looks the same everywhere but cannot be
selected or searched.

```sh
cd libs/libpdf && cargo +stable test --features host
cd libs/libpdfedit && cargo +stable test --features host
```

`libs/libpdfraster/examples/show.rs` paints a page of a file and
`libs/libpdfedit/examples/change.rs` makes every kind of change, to compare the result
with other programs.
