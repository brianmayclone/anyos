# libdocx: DOCX files

`libs/libdocx` turns DOCX files (ECMA-376, Transitional and Strict) into documents of
`libs/libdocument` and back. DOCM, DOTX and DOTM files are read as well.

```rust
let (document, origin) = libdocx::read(&bytes)?;
let bytes = libdocx::write(&document, Some(&origin))?;   // the same file, changed
let bytes = libdocx::write(&document, None)?;            // a new file
```

`Origin` keeps the file that was read. Parts that nobody knows here, such as themes,
custom data and macros, go back unchanged. Styles, lists, pictures and settings go back
as they were written, unless the user changed them. Pieces of the text without a meaning
here are `Kept`: they are not shown, but stay at their place. A chart or a picture that
the user deleted does not stay in the file.

Macros are never run. A file with macros has to be saved as DOCM, `Origin::has_macros`
tells it.

## What works

| Part | Read | Written | Notes |
| --- | --- | --- | --- |
| Letters, paragraphs, tabs, borders | yes | yes | |
| Styles, with fonts of the theme | yes | yes | colours of the theme as fixed colours in the text |
| Lists and numbers | yes | yes | |
| Tables, joined cells, tables in tables | yes | yes | rules of a table style are put into the cells |
| Sections, columns, headers, footers | yes | yes | columns of different width become equal |
| Pictures in the line and with text around | yes | yes | turned pictures are shown straight and stay turned in the file |
| Footnotes, endnotes, comments | yes | yes | answers to comments become separate, notes in headers and comments are named as a loss |
| Links, bookmarks, page numbers, dates, references | yes | yes | tips at links are named as a loss |
| Table of contents and other fields | text | yes | the text stays as saved, it is not counted again |
| Embedded Excel tables | yes | yes | with their picture |
| Formulas, charts, shapes, text boxes | kept | yes | not shown yet |
| Tracked changes | accepted | no | named as a loss |
| Forms | text only | no | named as a loss |
| Files with a password | no | no | |

`Document::losses` names what the text lost when it was read. `libdocx::losses` names
what a document of another format would lose as DOCX. A style that is changed loses
settings that are not known here.

## Tests

`cargo test --target x86_64-unknown-linux-gnu -p libdocx` reads a file with a little of
everything, writes it, reads it again and compares, and does the same with thousands of
damaged ones. For real files there is an example, whose result can be opened in another
program: `cargo run --target x86_64-unknown-linux-gnu -p libdocx --example again -- FILE COPY`

Checked against LibreOffice. Not yet checked with Microsoft Word.
