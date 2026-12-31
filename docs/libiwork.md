# libiwork: Pages files

`libs/libiwork` reads files of Pages since 2013 as documents of `libs/libdocument`, and holds
what Pages and Numbers files have in common. It does not write them: a changed document is
saved as DOCX or ODT.

```rust
let document = libiwork::read(bytes)?;            // Pages

let store = libiwork::Store::open(bytes)?;        // Pages or Numbers, see `store.app()`
let sheet = store.object(id)?.message.text(1);    // any object, any field
let grid = libiwork::grid::Grid::read(&store, id)?; // any table
```

Errors tell apart files with a password (`Encrypted`), files of iWork '09 and older
(`TooOld`), files of other programs (`NotADocument`) and files that ask for far more than they
hold (`TooLarge`).

## The format

Apple has not published it. What is known comes from free descriptions of its fields, so
everything that is not understood is named in `Document::losses`. A file is a ZIP package.
Its parts `Index/*.iwa` (or those in `Index.zip`) are Snappy blocks without checksums. In them
lie objects one after the other, each with a number, a kind and a Protobuf message. Objects
refer to each other by number.

| Module | Task |
| --- | --- |
| `snappy`, `proto`, `store` | blocks, fields, objects |
| `grid`, `value` | tables, cells, numbers and how they are shown |
| `text`, `page`, `objects`, `table` | text, pages, pictures and boxes, tables of a document |
| `styles`, `letters`, `lists` | formatting |

## What is read

| Part | Read | Notes |
| --- | --- | --- |
| Letters, paragraphs, tabs, styles | yes | without outlines and shadows |
| Lists | yes | a new list counts from 1 unless the file states a number |
| Pages, sections, columns, headers, footers | yes | columns of one width |
| Tables, joined cells, lines, numbers, menus | yes | formulas show their last result |
| Joined cells of files from about 2017 to 2019 | in part | some of these files keep them in a place that is not read, the cells then stand alone |
| Pictures, also cut ones | yes | not turned; TIFF, PDF and HEIC are not shown yet |
| Footnotes, endnotes, comments | yes | answers stand in the comment |
| Links, bookmarks, page numbers, dates | yes | |
| Text boxes, groups | text, pictures | stand between the paragraphs, named as a loss |
| Objects that belong to a page | yes | stand at the end, named as a loss |
| Charts, shapes, films, drawings by hand | no | named as a loss |
| Tracked changes | accepted | named as a loss |

## Tests

`cargo test --target x86_64-unknown-linux-gnu -p libiwork` makes its files itself, also
thousands of broken ones. `--example pages_to_docx -- FILE COPY` converts a real file,
`--example tables -- FILE` shows its tables. Checked against the previews in files of Pages
from 2015 and 2026; the tables also with files of Numbers.
