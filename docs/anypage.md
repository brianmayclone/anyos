# anyPage

anyPage writes documents with real pages. It belongs to anyOffice, together with
the spreadsheet anyCal. The plan is in [roadmaps/anypage.md](roadmaps/anypage.md).

## Files

| Format | Open | Save | Notes |
| --- | --- | --- | --- |
| DOCX, DOCM, DOTX, DOTM | yes | DOCX; DOCM if the file has macros | Macros stay in the file and never run |
| DOC | yes | – | Word 97 to 2003. Saved as DOCX or another format |
| Pages | yes | – | Files of Pages since 2013. Saved as DOCX or another format. Charts, shapes and films are left out and named |
| ODT | yes | yes | Macros stay in the file and never run |
| RTF | yes | yes | |
| Plain text | yes | yes | Asks before formatting is lost |
| PDF | yes | yes | Own bar and menus from `libpdfdesk` |
| PDF from a document | – | **File > Export as PDF** | The text can be searched and copied |

Unknown parts of a DOCX, ODT or RTF file stay in it when it is saved in the same
format. Parts that would be lost are named before the file is overwritten, and
anyPage offers to save a copy. Files over 256 MB are refused. Nothing is loaded
from the network.

## Features

- Pages with margins, paper size, orientation, columns, page header and footer,
  page numbers, a different first page
- Paragraph styles, fonts, colours, alignment, spacing, bulleted and numbered lists
- Tables with rows and columns to insert and delete, lines, cell colours and a
  first row that is repeated on each page. Tab goes to the next cell
- Pictures in the text or beside it, sized with the mouse or by numbers
- Links, footnotes, page breaks
- Find and replace, undo and redo, print, thumbnails of the pages, zoom

### PDF files

- Page overview, zoom, search, select and copy text, print
- Text, highlights, underlines, freehand drawing, shapes, pictures, notes and a signature. They are saved as standard PDF annotations and stay editable
- Move, rotate, insert and delete pages, add another PDF, save pages as a new file
- Fill in text fields, tick boxes, radio buttons and choices
- Correct a line of the page: choose a word, then **Edit text** or Enter
- Undo and redo for every change

Saving appends the changes to the file. Deleted content therefore stays in the file until
the pages are saved as a new file. Libraries: [libpdf-api.md](libpdf-api.md).

## Limits

- Arabic, Hebrew and Indic scripts are not shaped, and there is no text from right to left
- No hyphenation and no spelling check
- Formulas, charts, drawings and text boxes of DOCX files are shown as a frame
  with their name. They stay in the file but cannot be changed
- Tracked changes are not shown as such
- Footnotes inside of table cells do not appear at the bottom of the page
- Columns are not balanced before a section that goes on on the same page
- Fonts that are not installed are replaced, so lines can break in other places
- Copied text goes to other programs with its formatting. Of texts over 64 KB, programs that
  only take plain text get the beginning, and anyPage says so
- Pasted text keeps its formatting, lists, tables and pictures. Pictures that are only named
  by an address are left out and named. **Paste without Formatting** takes the letters alone
- PDF files with a password cannot be opened. Their text changes line by line and does not
  flow into the next line. Scripts in forms do not run. A line above the page says when
  something cannot be shown correctly

## Structure

| Part | Task |
| --- | --- |
| `libs/libdocument` | Model of the document, editing with undo, layout into pages. No window, no files |
| `libs/libtypeset` | Measures letters, draws the pages for the screen and as PDF |
| `libs/libpages` | Scrolled view with pages and thumbnails, for documents and PDF files |
| `libs/libpdfpages`, `libs/libpdfdesk` | PDF files in that view, their bar and menus |
| `libs/libdocx`, `libs/libmsdoc`, `libs/libiwork`, `libs/libodt`, `libs/librtfdoc` | Files from and to the model |
| `libs/libhtmldoc` | HTML of the clipboard from and to blocks of the model |
| `apps/anypage` | Window, menus, inspector, dialogs |

`libhtmldoc::read(html, &mut document)` gives the blocks for `Editor::paste_from` and what is
missing, `write(blocks, &document)` the HTML for `clipboard_set_html`. It knows headings,
letters, lists (also those of Word), tables, links and pictures inside of the HTML. It
never loads anything, links lead only to the web, mail and telephone numbers, and size,
depth and number of parts are limited. Notes, comments and hidden text are not written.
`HTML_ROUNDS=1000000 cargo test -p libhtmldoc --release` tries more random input.

A new format is one entry in `apps/anypage/src/formats.rs`.

`tools/typeset-sample` writes sample pages as PDF and as a picture on the host.
