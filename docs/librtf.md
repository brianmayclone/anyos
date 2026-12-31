# librtf: RTF documents

`libs/librtf` reads and writes RTF files. It knows no user interface and needs
nothing but `alloc`. The `RichTextEditor` of libanyui uses it, and with it every
program that edits formatted text.

```rust
let mut document = librtf::read(&bytes)?;        // Error::NotRtf, Error::TooLarge
if document.losses.has(librtf::Losses::SECTIONS) { /* tell before saving */ }
let file = librtf::write(&document);
```

## What it understands

- Letters: `\'xx` in the code page of the font (437, 850, 852, 1250 to 1258, symbol fonts),
  `\u` with `\uc`, also for characters beyond 16 bits
- Characters: font, size, bold, italic, underline, strike-through, raised and lowered,
  colour and background, links
- Paragraphs: alignment, indents, spacing, line height, lists in the notation of Word 97
  and of WordPad
- Tables with borders, colours and joined cells, PNG and JPEG pictures

## What it only keeps

The rest is stored as it stands in the file and written back: styles, title and
author, headers and footers, paper and margins, tab stops, borders of paragraphs,
footnotes, comments, fields, shapes, embedded objects and pictures in other formats.
Things inside the text become an `Object` with a label. Nothing in them is opened or
run. The tables of fonts and colours keep their order, because these parts refer to
them by number.

## What gets lost

`Document::losses` names it before anything is written:

| Flag | Meaning |
| --- | --- |
| `NESTED_TABLES` | a table inside of a cell becomes text |
| `SECTIONS` | sections with their own columns, margins or headers |
| `BOOKMARKS` | targets of links inside the document |
| `ENCODING` | text in an East Asian code page without a Unicode version |
| `DAMAGED` | the file ends too early |
| `OTHER` | a group that is not known here |

The hint and the target window of a link are dropped without a flag.

## Documents with pages

`libs/librtfdoc` turns an RTF file into a `libdocument::Document` and back, for programs
with pages such as anyPage. It uses `librtf::read_whole`, which also takes apart what the
editor of libanyui only keeps: styles, sections and bookmarks.

```rust
let (document, origin) = librtfdoc::read(&bytes)?;
let lost = librtfdoc::losses(&document);          // tell before saving
let file = librtfdoc::write(&document, Some(&origin));   // None if it was no RTF file
let (text, how) = librtfdoc::plain::read(&bytes)?;       // text files
```

| Part | In the document |
| --- | --- |
| Styles of paragraphs and letters | styles; paragraphs only have what differs from them |
| Sections, paper, margins, columns, headers and footers | `Section`, headers as stories |
| Footnotes, endnotes, comments | stories |
| PAGE, NUMPAGES, DATE, PAGEREF, REF | fields; other fields keep their code and text |
| Pictures in the line, and shapes that are only a picture | `Picture`, with crop and place |
| Other shapes, embedded objects, WMF and EMF | `Kept`, written back unchanged |

These are named as a loss: tables inside of cells, tracked changes (deleted text is left
out), text frames, letters with outline or shadow, double and dotted lines (they become
simple ones), columns of different widths, lines around pages, descriptions of pictures.
A table of contents stays as text and no longer updates itself.

LibreOffice only writes how a paragraph differs from its style, Word repeats everything.
The reader tells them apart by the name of the program in the file.

## Limits

Files may have 64 MiB, 200,000 paragraphs, a million differently formatted pieces, and
2,000 groups inside each other. Larger ones are refused with `Error::TooLarge` and
never cut off. There is no recursion over the content of a file.

## Text files

`librtf::plain` reads UTF-8, UTF-16 with a mark and Windows-1252, and writes a file
back in its encoding and with its kind of line ends.

## Tests

```bash
cargo test --target x86_64-unknown-linux-gnu -p librtf -p librtfdoc --release
RTF_ROUNDS=10000000 cargo test --target x86_64-unknown-linux-gnu -p librtf --release --test damage
cargo run --target x86_64-unknown-linux-gnu -p librtf --example round -- IN.rtf OUT.rtf
```

The last command makes a file for a comparison in LibreOffice or Word.
