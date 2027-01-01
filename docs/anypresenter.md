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
- Transitions between slides, with direction and time. A slide can go on by itself
- Shapes appear and leave in the show, on a click, with the one before or after it
- Undo and redo for every change, print

## Show

F5 starts with the first slide, Shift+F5 with the one that is open.

With a second display the slides are shown there. The first one then has the view for the
speaker: this slide, the next one, notes, clock and the time since the start. Alt+F5 shows
this view on a single display, to practise.

| Key or mouse | Does |
| --- | --- |
| Click, Space, Enter, Right, Down, Page Down, N | Next animation or slide |
| Right click, Backspace, Left, Up, Page Up, P | Slide before |
| Number and Enter | That slide |
| Home, End | First and last slide |
| B, W | Black or white display, and back |
| Escape | End |

## Limits

- The processor draws all movement, not the graphics card
- A shape lies in front of all others while it moves. The order of animations cannot be
  changed, and paragraphs of a text do not move one by one
- A second display that is more than twice as wide or high as the first one, and over 2048
  pixels, is not used. Displays are always next to each other, not the same picture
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
