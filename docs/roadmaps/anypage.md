# anyPage: plan

anyPage is one program for documents with pages: it writes letters, reports and books, and
it opens and edits PDF files. It looks calm: pages in the middle, one bar on top, an
inspector on the right that follows the selection, thumbnails or the table of contents
on the left. It replaces Texts and PDF Editor once it does everything that they do.

This plan says what is built and in which order. What works is listed in
`docs/anypage.md` as soon as there is something to list. Nothing here is a promise.

## The core is new

The `RichTextEditor` of libanyui stays what it is, a control for mail and simple texts.
It does not carry a word processor:

| Needed | `RichTextEditor` today |
| --- | --- |
| Line breaks that are the same on every display and on paper | Breaks lines in pixels of the display, a second layout makes pages for the printer |
| Styles that change every place that uses them | Each letter and paragraph has its own values |
| Sections, columns, headers, notes, text around pictures | One column without an end |
| Documents of several hundred pages | 28 bytes per letter, the place of a paragraph is counted from the start, each change lays out everything |
| Tests without a window | Tied to the drawing of libanyui |

So the document gets a library of its own. Knowledge about lists, tables and code pages
stays in `librtf`, which is already free of the user interface.

## Libraries

Each one is `no_std` with `alloc`, has no unsafe code and is tested on the host.

| Library | Task | Knows |
| --- | --- | --- |
| `libdocument` | Document, styles, changes with undo, layout into pages | no format, no window, no font file |
| `libpages` | Pages in a window: places, zoom, cache, thumbnails, contract below | no kind of document |
| `libopc` | ZIP packages and XML for DOCX and ODT, with limits | `libzip` |
| `libdocx` | DOCX, read and write | `libdocument`, `libopc` |
| `libodt` | ODT, read and write | `libdocument`, `libopc` |
| `libole` | Containers of old Office files | nothing |
| `libmsdoc` | DOC, read only | `libdocument`, `libole` |
| `libiwork` | Pages files, read only | `libdocument`, `libzip` |
| `librtf` | RTF, exists | gets a bridge to `libdocument` |
| `libpdf`, `libpdfedit`, `libpdfraster` | PDF, exist | unchanged |

`apps/anypage` connects them: menus, inspector, files. Controls that others need too, such
as the inspector and the ruler, go to libanyui.

### Decisions in `libdocument`

- **Lengths** are whole numbers of 1/914400 inch (EMU). Twips, points, millimetres and
  the lengths in DOCX and ODT all fit without rounding.
- **Text** is one string per paragraph with spans of formatting. Pictures, fields, notes and
  breaks stand in it as one placeholder letter each.
- **Formatting** has three layers: defaults, style with its parents, own values. Own
  values are optional, so a style can still change what the user has not touched.
- **Layout** asks a `Measure` for widths and never sees a font file. It gives each page a
  list of letters, lines and pictures at fixed places. The window, the printer and the
  PDF file all draw this list, so they cannot differ.
- **After a change** only the changed paragraphs are broken into lines again. Putting lines
  on pages is quick enough to do for the whole document.
- **What we do not know** stays in the document as a `Kept` part with the name of its
  format. The format that made it writes it back, any other names it as a loss.

## Contract between document, pages and inspector

Text documents and PDF files fulfil the same contract, so there is one window for both.

```rust
/// In libpages. Lengths are points, y grows downwards, pages count from 0.
pub trait Paged {
    fn pages(&self) -> usize;
    /// Stays with the page when pages are moved. Kept pictures belong to it.
    fn page_id(&self, page: usize) -> u64;
    /// As it is shown, after turning.
    fn size(&self, page: usize) -> (f64, f64);
    /// Another number means that the picture of the page is out of date.
    fn version(&self, page: usize) -> u64;
    /// Draws a part of the page in real pixels. `view` leads from the page to them.
    fn paint(&self, page: usize, view: [f64; 6], area: Area, on: &mut Surface);
    /// Selection, caret and handles, drawn over the picture on every change.
    fn marks(&self, page: usize) -> Vec<Mark>;
    /// What the page does not show as it should.
    fn hint(&self, page: usize) -> Option<&'static str>;
    /// A place keeps its page while the pointer is dragged beyond it.
    fn pointer(&mut self, event: Pointer) -> Reaction;
    fn key(&mut self, event: Key) -> Reaction;
    /// The text of the field that `Reaction::edit` asked for.
    fn edited(&mut self, text: &str) -> Reaction;
    /// Ends an open input. Every command calls it first and stops at `Ask`.
    fn finish(&mut self) -> Finish;
    fn find(&mut self, what: &Search);
    /// Searches on for a moment, so that the window stays alive.
    fn find_step(&mut self) -> Progress;
    /// Headings with their pages, for the list on the left.
    fn outline(&self) -> Vec<Heading>;
    fn subject(&self) -> Subject;
    /// Text documents say no, their pages come from the text.
    fn can_arrange(&self) -> bool;
    fn arrange(&mut self, change: Arrange) -> Reaction;
}

pub enum Arrange { Move { pages: Vec<usize>, to: usize }, Rotate { pages: Vec<usize>, quarter: i32 }, Delete(Vec<usize>), Insert(usize) }

/// What is selected. The inspector shows the panels for it.
pub enum Subject { Nothing, Text, Table, Picture, Shape, Note, Field, Pages }
```

- `libpages` owns the scrolled pane, the zoom, the cache of pictures and the thumbnails.
  They come from PDF Editor (`layout.rs`, `pane.rs`, `paint.rs`, `thumbs.rs`), by moving
  them, not by writing them again.
- The inspector asks for the `Subject` after each `Reaction`. A panel reads and changes
  the document through commands of the document, never through the pages.
- Undo, saving and losses belong to the document. Each kind says before saving what
  the chosen format cannot hold, and offers a copy.
- A PDF file stays a PDF file. Turning one into a text document is a later function.

## Stages

Each is finished, reviewed and on `main` before the next one begins.

1. **Pages.** Paper, margins, page breaks, headers, footers, page numbers, styles for
   paragraphs and letters, lists, tables, pictures with text around them. DOCX and RTF,
   read and write. Printing and PDF from the same layout. PDF files open in the
   same window.
2. **Long documents.** ODT. Table of contents, footnotes and endnotes, sections,
   columns, references, bookmarks.
3. **Working together.** DOC. Comments, tracked changes, find and replace with formats,
   spelling, hyphenation.
4. **Design.** Pages files. Shapes, text boxes, formulas, charts, templates, mail merge.

### Order within stage 1

1. `libdocument`: model, styles, layout of text into pages, then tables, pictures, headers
2. `libopc` and `libdocx`: read, then write, then compare with LibreOffice
3. Changes with undo, caret and selection in `libdocument`
4. `libpages` out of PDF Editor, after its release
5. `apps/anypage` with bar and inspector, RTF bridge, PDF files
6. Texts and PDF Editor go: the update moves file types, Dock and recent files, and
   keeps a choice of the user

## Files of others

- Every reader has limits for size, depth and count, and an own test with damaged files.
- Macros are never run, they are kept and named. Nothing is loaded from the network.
- The code follows ECMA-376, OASIS OpenDocument and MS-DOC. No code of GPL or LGPL
  programs. For Pages files there is no official description: only what public
  descriptions and own examples show, and the program says what it left out.
- Examples for tests are made by us. No foreign documents in the repository.
