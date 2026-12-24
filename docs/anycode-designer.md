# The designers of anyOS Studio

Forms of anyOS apps come first, windows of Linux programs with GTK 4 below.

A form is a file `NAME.Designer` below `ui/` of a Rust or Node.js project. The
designer shows it as a window made of real anyUI controls. Saving writes the
file and the code made from it; functions of the user are only ever added to,
never changed.

## Working on a form

| Action | How |
|---|---|
| Add a control | choose it in the list, then click on the form; or drag it there; or double-click it |
| Select several | drag a frame, or Shift/Ctrl and click |
| Move by one pixel, by eight | arrow keys, with Shift |
| Resize by one pixel | Ctrl and arrow keys |
| Select the container | Esc |
| Line up, same size, equal gaps | buttons above the form; the control selected last is the model |
| Open the function of an event | double-click the control, or press Enter on the Events page |
| Try the form | the play button; the window can be resized, Esc closes it |

While dragging, lines show where edges and centres meet those of other
controls. Dragging into a container puts the controls inside it.

## Anchors

A control keeps its distance to the sides it is anchored to. Held at two
opposite sides, it grows with the window. New controls are held at the left
and the top. The picker below the properties sets the sides; the designer
moves the controls the same way when the form is resized. In code this is
`set_anchor`, see `docs/libanyui/anyui-api.md`.

Docked controls and the content of stack, flow, table and split panels are
placed by their container and cannot be moved by hand.

## Structure

| File in `apps/anycode/src` | Task |
|---|---|
| `logic/designer/` | the document (`mod.rs`), kinds of controls, values, events, files, generated Rust and JavaScript |
| `logic/designer_arrange.rs` | geometry: anchors, docking, guides, lining up, copying. No UI, has tests |
| `logic/form_editor.rs` | selection, dragging, keys, properties, undo |
| `logic/design.rs` | sends the commands of the menus to the designer that is open |
| `ui/design_sheet.rs` | the bar, the frame and the sheet that takes the mouse, shared by both designers |
| `ui/form_preview.rs` | a form made of real controls, also for trying it out |
| `ui/designer_surface.rs` | the form's window and the transparent sheet above it that takes the mouse |
| `ui/designer_toolbox.rs` | the list of controls |
| `ui/inspector_panel.rs` | properties, events, anchor picker, list of elements |

The controls in the designer are inside a disabled view, so they take neither
keys nor the Tab focus. Events of the sheet are queued and handled afterwards,
because a callback may not change the control it comes from.

# Windows with GTK 4

`C Desktop Program`, `C++ Desktop Program` and `Rust Desktop Program` in the
New Project dialog start with a window. `src/main_window.ui` is a GtkBuilder
file as GTK reads it, there is no format of our own. The build puts it into the
program.

| Action | How |
|---|---|
| Add a widget | as on forms; a line or a cell shows where it will go |
| Move a widget | drag it, or the arrow keys |
| Resize the window | the handles at its edges |
| Open the function of an event | double-click the widget, or the Events page |
| Open the window with GTK | the play button |
| See the file as text, and go back | the button at the left above the window, the button beside the path |

GTK places the widgets itself, so there are no coordinates: a widget goes into a
box, a cell of a grid, a frame or a scroll area. Properties the designer does
not know, comments and the order of the file stay as they are.

Functions are added at the end of the source file beside the window, with the
arguments of the signal. In Rust they are methods of the block below
`#[gtk::template_callbacks]`; such signals are `swapped`, so that the window
comes first. An existing function is only opened. If a widget is renamed, its
functions keep their names.

The preview is drawn with anyUI controls and can differ a little from GTK.

| File in `apps/anycode/src` | Task |
|---|---|
| `logic/gtk/xml.rs`, `document.rs` | the file; what was not changed is written as it was read |
| `logic/gtk/catalog.rs`, `names.rs` | widgets, their properties and signals, and their names on screen |
| `logic/gtk/layout.rs` | sizes and places, tested without a display |
| `logic/gtk/edit.rs` | where something is dropped, moving, copying |
| `logic/gtk/code.rs` | functions in C, C++ and Rust |
| `logic/window_editor.rs` | selection, dragging, keys, properties, undo |
| `logic/window_project.rs` | the templates, from `templates/gtk/` |
| `ui/window_surface.rs`, `window_preview.rs`, `window_details.rs` | the window, its drawing, its properties |
