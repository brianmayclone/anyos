# anyPresenter

anyPresenter makes and shows presentations. It belongs to anyOffice, together with
[anyPage](anypage.md) and [anyCal](anycal.md). The plan is in
[roadmaps/anypresenter.md](roadmaps/anypresenter.md).

## Files

| Format | Open | Save | Notes |
| --- | --- | --- | --- |
| PPTX | yes | yes | |
| POTX, PPSX | yes | – | Saved as PPTX |
| PPTM, POTM, PPSM | yes | – | Macros never run. Saved as PPTX without them, after a question |
| PDF | – | **File > Export as PDF** | One slide on each page. Skipped slides are left out |

What a file would lose is named before it is written. A file that was not changed stays as
it was, byte for byte. Files over 256 MB are refused. Nothing is loaded from the network.

Ten seconds after a change anyPresenter keeps a copy in
`.config/anypresenter/unsaved` of the user. If the program or the computer stops, it
offers this copy at the next start.

## Features

- Six templates, each with seven layouts. Another template or layout keeps what was written
- Slides: new, duplicate, delete, move with the mouse, skip in the show
- Text boxes, 12 shapes, lines and arrows, pictures (PNG, JPEG, GIF, BMP)
- Move, size and turn with the mouse. Orange lines show where edges and middles meet, Alt
  turns this off. Shift keeps the proportions or the direction
- Align, distribute, group, order
- Font, size, colour, alignment, line spacing, bulleted and numbered lists. Tab and
  Shift+Tab change the level at the start of a line
- Notes for each slide
- Undo and redo for every change, print

## Show

F5 starts with the first slide, Shift+F5 with the one that is open.

| Key or mouse | Does |
| --- | --- |
| Click, Space, Enter, Right, Down, Page Down, N | Next slide |
| Right click, Backspace, Left, Up, Page Up, P | Slide before |
| Number and Enter | That slide |
| Home, End | First and last slide |
| B, W | Black or white display, and back |
| Escape | End |

## Limits

- No transitions and animations, no view for the speaker, one display
- Tables, charts, films and sounds of a file are not shown or are shown as a frame. They are
  named before the file is overwritten
- Masters and layouts are used but cannot be changed
- Arabic, Hebrew and Indic scripts are not shaped

## Structure

| Folder | Does |
| --- | --- |
| `apps/anypresenter` | Window, menus, inspector, files, show |
| `libs/libslides` | Model, templates, drawing and editing with undo. No window, no files |
| `libs/libpptx` | Reads and writes PPTX |
| `libs/libtypeset` (`slides`) | Letters for slides, PDF |
| `libs/libinspector` | Parts of the panels on the right, shared with anyPage |

One way draws everything: `libslides::draw` makes the commands of `libpdfwrite`. The
window, the list, the show and the PDF file get the same ones.

`cargo test -p libslides -p libpptx` tests editing and files. `tools/slides-sample` draws
all templates and shapes on the host and counts the points that differ after saving and opening.
