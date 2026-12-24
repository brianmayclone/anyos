# libpdf: read and write pages of PDF files

[Back to the documentation](README.md)

`libs/libpdf` reads a PDF file and gives each page as a list of drawing commands.
It is meant for icons, drawings and previews and draws nothing itself. MXE uses it
for the pictures of macOS programs. The crate works without the standard library,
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

## Limits

Text, tiled patterns, soft masks of the graphics state and files with a password
are left out. Nesting, sizes and the number of steps have limits, so a damaged file
gives fewer commands and does not stop the program.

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
cd libs/libpdf && cargo +stable test
```
