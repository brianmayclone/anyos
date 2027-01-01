# libmsdoc: DOC files

`libs/libmsdoc` reads DOC and DOT files of Word 97 to 2003 (MS-DOC, MS-ODRAW) as documents
of `libs/libdocument`. It does not write them: a changed document is saved as DOCX or ODT.

```rust
let document = libmsdoc::read(&bytes)?;
```

Errors tell apart files with a password (`Encrypted`), files of Word 95 and older
(`TooOld`) and other containers (`NotADocument`). Macros are never run.

## What is read

| Part | Read | Notes |
| --- | --- | --- |
| Letters, paragraphs, tabs, lines, styles | yes | all kinds of lines become plain ones |
| Lists and numbers | yes | |
| Tables, joined cells, tables in tables | yes | without styles of tables |
| Pages, columns, headers, footers | yes | |
| Pictures in the line and with text around | yes | also EMF and WMF, which are not shown yet |
| Footnotes, endnotes, comments | yes | without the date of comments |
| Links, bookmarks, page numbers, dates, references | yes | |
| Table of contents, other fields | text | stay fields when saved as DOCX |
| Embedded tables and formulas | picture | named as a loss |
| Text boxes | text | stands between the paragraphs, named as a loss |
| Other shapes, forms | no | named as a loss, the text of forms stays |
| Tracked changes | accepted | named as a loss |
| Files with a password, Word 95 and older | no | |

`Document::losses` names what is missing.

## Tests

`cargo test --target x86_64-unknown-linux-gnu -p libmsdoc`, also with thousands of broken
files. `cargo run --target x86_64-unknown-linux-gnu -p libmsdoc --example doc_to_docx -- FILE COPY`
converts a real file. Checked with files of LibreOffice, not yet with files of Word.
