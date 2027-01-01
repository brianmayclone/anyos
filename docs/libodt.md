# libodt: ODT files

`libs/libodt` turns ODT and OTT files (OpenDocument 1.2 to 1.4) into documents of
`libs/libdocument` and back. The interface is the one of [libdocx](libdocx.md):

```rust
let (document, origin) = libodt::read(&bytes)?;
let bytes = libodt::write(&document, Some(&origin))?;   // the same file, changed
let bytes = libodt::write(&document, None)?;            // a new file
```

`Origin` keeps the file that was read. Settings, macros, page styles that the text does
not use and other parts go back unchanged. Styles, lists, page layouts and pictures go
back as they were written, unless the user changed them. Formulas, charts, text boxes and
shapes are `Kept`: they are not shown, but stay at their place. What the user deleted
does not stay in the file. Macros are never run, and a file with them needs no other name.

## What works

| Part | Read | Written | Notes |
| --- | --- | --- | --- |
| Letters, paragraphs, tabs, borders | yes | yes | double lines become single ones, named as a loss |
| Styles for paragraphs and letters | yes | yes | |
| Lists, numbers, numbers of headings | yes | yes | nine levels |
| Tables, joined cells, tables in tables | yes | yes | calculations are named as a loss |
| Page styles, headers, footers, columns | yes | yes | page styles that follow each other become a different first page |
| Pictures in the line and with text around | yes | yes | |
| Footnotes, endnotes, comments | yes | yes | |
| Links, bookmarks, page numbers, dates, references | yes | yes | |
| Table of contents, other fields | text | yes | the text stays as saved |
| Formulas, charts, text boxes, shapes, embedded tables | kept | yes | not shown yet |
| Tracked changes | accepted | no | named as a loss |
| Embedded tables of DOCX files | | picture | named as a loss |
| Files with a password, flat files (FODT) | no | no | |

`Document::losses` names what the text lost when it was read, `libodt::losses` what a
document of another format would lose as ODT. A style that is changed loses settings that
are not known here. Room between text and a missing line around a paragraph is not kept.
Tips and windows of links, fields of metadata and numbers of single paragraphs are named
as losses. Elements that are not known here stay in the file, but are not shown. Text that
a joined cell hides stays in the file too.

## Tests

`cargo test --target x86_64-unknown-linux-gnu -p libodt` works like the one of libdocx.
For real files: `cargo run --target x86_64-unknown-linux-gnu -p libodt --example odt_again -- FILE COPY`

Checked against LibreOffice. Not yet checked with other programs.
