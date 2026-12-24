# The form designer of anyOS Studio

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
| `ui/form_preview.rs` | a form made of real controls, also for trying it out |
| `ui/designer_surface.rs` | the form's window and the transparent sheet above it that takes the mouse |
| `ui/designer_toolbox.rs` | the list of controls |
| `ui/inspector_panel.rs` | properties, events, anchor picker, list of elements |

The controls in the designer are inside a disabled view, so they take neither
keys nor the Tab focus. Events of the sheet are queued and handled afterwards,
because a callback may not change the control it comes from.
