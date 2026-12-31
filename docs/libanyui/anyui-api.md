# anyui Controls Framework API Reference

The **anyui** framework is a Windows Forms-inspired UI toolkit providing 44 control types for anyOS GUI applications. It consists of a server-side library (**libanyui**, `.so` at `0x04400000`) compiled into the compositor, and a client-side wrapper (**libanyui_client**) that user programs link against.

**Exports:** 191 (C ABI, `#[no_mangle]`)
**Client crate:** `libanyui_client`
**Controls:** 44 types (ControlKind 0-43)
**Symbol resolution:** `dl_open`/`dl_sym` (ELF `.dynsym`/`.hash`)

---

## Table of Contents

- [Getting Started](#getting-started)
- [Architecture](#architecture)
- [Constants Reference](#constants-reference)
- [Control Base Class](#control-base-class)
- [Container Base Class](#container-base-class)
- [Controls Reference](#controls-reference)
  - [Window](#window)
  - [View](#view)
  - [Label](#label)
  - [Button](#button)
  - [TextField](#textfield)
  - [TextArea](#textarea)
  - [Toggle](#toggle)
  - [Checkbox](#checkbox)
  - [RadioButton](#radiobutton)
  - [Slider](#slider)
  - [ProgressBar](#progressbar)
  - [Stepper](#stepper)
  - [SegmentedControl](#segmentedcontrol)
  - [Divider](#divider)
  - [ImageView](#imageview)
  - [StatusIndicator](#statusindicator)
  - [ColorWell](#colorwell)
  - [SearchField](#searchfield)
  - [IconButton](#iconbutton)
  - [Badge](#badge)
  - [Tag](#tag)
  - [Canvas](#canvas)
  - [DataGrid](#datagrid)
  - [TextEditor](#texteditor)
  - [FindBar](#findbar)
  - [Inspector](#inspector)
  - [RichTextEditor](#richtexteditor)
  - [QuestionBox](#questionbox)
  - [TreeView](#treeview)
  - [ImageButton](#imagebutton)
  - [DropDown](#dropdown)
  - [AutoCompleteTextField](#autocompletetextfield)
- [Container Controls](#container-controls)
  - [Card](#card)
  - [GroupBox](#groupbox)
  - [SplitView](#splitview)
  - [ScrollView](#scrollview)
  - [Sidebar](#sidebar)
  - [NavigationBar](#navigationbar)
  - [TileGrid](#tilegrid)
  - [SuggestionList](#suggestionlist)
  - [TabBar](#tabbar)
  - [Toolbar](#toolbar)
  - [Alert](#alert)
  - [ContextMenu](#contextmenu)
  - [TableView](#tableview)
  - [Expander](#expander)
  - [Tooltip](#tooltip)
  - [StackPanel](#stackpanel)
  - [FlowPanel](#flowpanel)
  - [TableLayout](#tablelayout)
  - [RadioGroup](#radiogroup)
- [System Components](#system-components)
  - [TrayIcon](#trayicon)
  - [MenuBar](#menubar)
- [Dialogs](#dialogs)
- [Icon System](#icon-system)
- [Events Reference](#events-reference)
- [Layout System](#layout-system)
- [Timer API](#timer-api)
- [Marshal API (Cross-Thread)](#marshal-api)
- [Clipboard API](#clipboard-api)
- [Theme API](#theme-api)
- [Key Constants](#key-constants)
- [Window Management](#window-management)
- [Fullscreen API](#fullscreen-api)
- [Modal Dialogs](#modal-dialogs)
- [Display & Scaling](#display--scaling)
- [Text Measurement](#text-measurement)
- [Window Lifecycle](#window-lifecycle)
- [Utilities](#utilities)
- [Syntax Highlighting](#syntax-highlighting)
- [Frame Pacing & VSync](#frame-pacing--vsync)

---

## Getting Started

### Dependencies

Add to your program's `Cargo.toml`:

```toml
[dependencies]
anyos_std = { path = "../../libs/stdlib" }
dynlink = { path = "../../libs/dynlink" }
libanyui_client = { path = "../../libs/libanyui_client" }
```

### Minimal Program

```rust
#![no_std]
#![no_main]

use libanyui_client as anyui;
anyos_std::entry!(main);

fn main() {
    if !anyui::init() { return; }
    let win = anyui::Window::new("My App", -1, -1, 400, 300);
    let label = anyui::Label::new("Hello, anyui!");
    label.set_position(20, 20);
    win.add(&label);
    win.on_close(|_| { anyui::quit(); });
    anyui::run();
}
```

### Lifecycle Functions

On an anyOS text boot, the client returns `false` from `init()` before
loading the library. Direct callers of the C export `anyui_init` receive
zero. In either case, return to the console before creating controls or
calling `shutdown()`.

Rebuild applications that linked an older client and check the result of
`init()`. The client linked into Notepad in 0.6.8685 ignores a zero result
from the library and continues to create controls. Replacing only the
library left that executable with an `anyui not initialized` panic in the
[text boot test](../../tests/compat/README.md#textkonsole).

```rust
fn init() -> bool           // Load libanyui.so, resolve symbols. Returns false on failure.
fn run()                    // Blocking event loop. Returns when quit() is called.
fn run_once() -> bool       // Process one event cycle. Returns false when quitting.
fn quit()                   // Signal event loop to stop.
fn shutdown()               // Clean up resources.
```

---

## Architecture

### Server-Side (libanyui)

Each control implements the `Control` trait:

```rust
trait Control {
    fn base(&self) -> &ControlBase;
    fn base_mut(&mut self) -> &mut ControlBase;
    fn kind(&self) -> ControlKind;
    fn render(&self, surface: &Surface, ax: i32, ay: i32);
    fn handle_click(&mut self, lx: i32, ly: i32, button: u32) -> EventResponse;
    fn handle_key_down(&mut self, keycode: u32, char_code: u32) -> EventResponse;
    fn handle_scroll(&mut self, delta: i32) -> EventResponse;
    fn is_interactive(&self) -> bool;
    fn accepts_focus(&self) -> bool;
    fn layout_children(&self, controls: &[Box<dyn Control>]) -> Option<Vec<ChildLayout>>;
}
```

### Client-Side (libanyui_client)

Uses two macros for boilerplate:

- `leaf_control!(Name, KIND_CONSTANT)` -- for leaf controls (no children)
- `container_control!(Name, KIND_CONSTANT)` -- for containers with `add()` support

### EventResponse

| Variant | Description |
|---------|-------------|
| `IGNORED` | Event not handled, propagate to parent |
| `CONSUMED` | Event handled, no state change |
| `CLICK` | Event triggers a click callback |
| `CHANGED` | Event causes a value/state change callback |
| `CLICK_AND_CHANGED` | Both click and change callbacks |

---

## Constants Reference

### Dock Layout (DOCK_*)

```rust
DOCK_NONE               = 0    // Absolute positioning via set_position()
DOCK_TOP                = 1    // Top edge, stretches full width
DOCK_BOTTOM             = 2    // Bottom edge, stretches full width
DOCK_LEFT               = 3    // Left edge, stretches full height
DOCK_RIGHT              = 4    // Right edge, stretches full height
DOCK_FILL               = 5    // Fills remaining space (add last)
```

### Anchor Sides (ANCHOR_*)

```rust
ANCHOR_LEFT             = 1
ANCHOR_TOP              = 2
ANCHOR_RIGHT            = 4
ANCHOR_BOTTOM           = 8
```

For controls without a dock style. `set_anchor()` takes the sides added up; the
control keeps its distance to them when the parent changes its size.

| Sides of one direction | Effect |
|---|---|
| near one (default) | stays where it is |
| both | grows with the parent |
| far one | moves along with the far edge |
| none | stays in the middle of the room |

The distances are those at the moment the program last placed the control or
added it to its parent. Give the parent its size **before** adding children:

```rust
let root = ui::View::new();
root.set_size(480, 320);
let ok = ui::Button::new("OK");
ok.set_position(380, 280);
ok.set_size(84, 28);
ok.set_anchor(ui::ANCHOR_RIGHT | ui::ANCHOR_BOTTOM);
root.add(&ok);
root.set_dock(ui::DOCK_FILL);
```

### Orientation (ORIENTATION_*)

```rust
ORIENTATION_VERTICAL    = 0
ORIENTATION_HORIZONTAL  = 1
```

### Text Alignment (TEXT_ALIGN_*)

```rust
TEXT_ALIGN_LEFT          = 0
TEXT_ALIGN_CENTER        = 1
TEXT_ALIGN_RIGHT         = 2
```

### Column Alignment (ALIGN_*)

Used with DataGrid ColumnDef:

```rust
ALIGN_LEFT              = 0 (u8)
ALIGN_CENTER            = 1 (u8)
ALIGN_RIGHT             = 2 (u8)
```

### Window Flags (WIN_FLAG_*)

OR-able flags for `Window::new_with_flags()`:

```rust
WIN_FLAG_BORDERLESS     = 0x01    // No title bar/border
WIN_FLAG_NOT_RESIZABLE  = 0x02    // Fixed size
WIN_FLAG_ALWAYS_ON_TOP  = 0x04    // Stays above other windows
WIN_FLAG_NO_CLOSE       = 0x08    // Hide close button
WIN_FLAG_NO_MINIMIZE    = 0x10    // Hide minimize button
WIN_FLAG_NO_MAXIMIZE    = 0x20    // Hide maximize button
WIN_FLAG_SHADOW         = 0x40    // Draw drop shadow
```

### Windows larger than the screen

Programs ask for the size they need; the library keeps the window between the
menu bar and the Dock. This matters on small screens and at a high scale.

- A window with a fixed size, or a dialog without a frame but with
  `WIN_FLAG_SHADOW`, gets smaller and its contents scroll. Controls keep their
  positions, and `get_size()` still returns the requested size.
  If its middle is a `ScrollView` with `DOCK_FILL` and everything else is docked at
  the top or bottom, as with `form::page` and `form::footer`, only that view
  scrolls and the buttons stay in sight.
- A resizable window shrinks and lays out its docked controls again. It scrolls
  only below its `set_min_size()`, or below the requested size if its controls
  have fixed positions and the program does not handle `EVENT_RESIZE`.
- Moving on with Tab scrolls the focused control into view. A `Forward` or
  `Back` page transition starts the new page at the top and moves the whole view.

Other windows without a frame, such as the Dock, keep exactly the size they ask
for. Set `set_min_size()` for windows with docked controls that need more room.

### DataGrid Constants

```rust
SELECTION_SINGLE        = 0
SELECTION_MULTI         = 1
SORT_NONE               = 0
SORT_ASCENDING          = 1
SORT_DESCENDING         = 2
SORT_STRING             = 0 (u8)    // Lexicographic
SORT_NUMERIC            = 1 (u8)    // Numeric
```

### Icon Constants (ICON_*)

```rust
ICON_NEW_FILE           = 1
ICON_FOLDER_OPEN        = 2
ICON_SAVE               = 3
ICON_SAVE_ALL           = 4
ICON_BUILD              = 5
ICON_PLAY               = 6
ICON_STOP               = 7
ICON_SETTINGS           = 8
ICON_FILES              = 9
ICON_GIT_BRANCH         = 10
ICON_SEARCH             = 11
ICON_REFRESH            = 12
```

### ImageView Scale Mode (SCALE_*)

```rust
SCALE_NONE              = 0    // No scaling
SCALE_FIT               = 1    // Fit within bounds (maintain aspect)
SCALE_FILL              = 2    // Fill bounds (may crop)
SCALE_STRETCH           = 3    // Stretch to fill (distorts)
```

### TreeView Node Style (STYLE_*)

```rust
STYLE_NORMAL            = 0
STYLE_BOLD              = 1
```

### Control Kind (KIND_*)

```rust
KIND_WINDOW = 0, KIND_VIEW = 1, KIND_LABEL = 2, KIND_BUTTON = 3,
KIND_TEXTFIELD = 4, KIND_TOGGLE = 5, KIND_CHECKBOX = 6, KIND_SLIDER = 7,
KIND_RADIO_BUTTON = 8, KIND_PROGRESS_BAR = 9, KIND_STEPPER = 10,
KIND_SEGMENTED = 11, KIND_TABLE_VIEW = 12, KIND_SCROLL_VIEW = 13,
KIND_SIDEBAR = 14, KIND_NAVIGATION_BAR = 15, KIND_TAB_BAR = 16,
KIND_TOOLBAR = 17, KIND_CARD = 18, KIND_GROUP_BOX = 19, KIND_SPLIT_VIEW = 20,
KIND_DIVIDER = 21, KIND_ALERT = 22, KIND_CONTEXT_MENU = 23, KIND_TOOLTIP = 24,
KIND_IMAGE_VIEW = 25, KIND_STATUS_INDICATOR = 26, KIND_COLOR_WELL = 27,
KIND_SEARCH_FIELD = 28, KIND_TEXT_AREA = 29, KIND_ICON_BUTTON = 30,
KIND_BADGE = 31, KIND_TAG = 32, KIND_STACK_PANEL = 33, KIND_FLOW_PANEL = 34,
KIND_TABLE_LAYOUT = 35, KIND_CANVAS = 36, KIND_EXPANDER = 37,
KIND_DATA_GRID = 38, KIND_TEXT_EDITOR = 39, KIND_TREE_VIEW = 40,
KIND_RADIO_GROUP = 41, KIND_DROP_DOWN = 42, KIND_AUTO_COMPLETE_TEXT_FIELD = 43
```

---

## Control Base Class

All controls inherit from `Control`. Methods available on every control via `Deref`:

### Position & Size

```rust
fn set_position(&self, x: i32, y: i32)
fn set_size(&self, w: u32, h: u32)
fn set_auto_size(&self, enabled: bool)
fn set_min_size(&self, min_w: u32, min_h: u32)
fn set_max_size(&self, max_w: u32, max_h: u32)
```

`set_auto_size(true)` lets a container follow the height of its children. A
`Label` docked to the top or bottom becomes as high as its text needs at the
current width (up to 12 lines), so sentences are not cut in a narrow window:

```rust
let hint = Label::new(t("The Windows key always opens the launcher."));
hint.set_dock(DOCK_TOP);
hint.set_size(500, 20);
hint.set_auto_size(true);
```

### Visibility & State

```rust
fn set_visible(&self, visible: bool)     // Hidden controls receive no events
fn set_enabled(&self, enabled: bool)     // Disabled = non-interactive + dimmed
fn set_state(&self, value: u32)          // Numeric state (slider pos, toggle, icon ID)
fn get_state(&self) -> u32
```

### Color & Text

```rust
fn set_color(&self, color: u32)          // ARGB background color
fn set_text_color(&self, color: u32)     // ARGB text color
fn set_appearance(&self, scheme: u32)     // 0 = like the surroundings, 1 = dark, 2 = light; with everything on it
fn set_text(&self, text: &str)
fn get_text(&self, buf: &mut [u8]) -> u32  // Returns bytes written
```

### Font

```rust
fn set_font_size(&self, size: u32)
fn get_font_size(&self) -> u32
fn set_font(&self, font_id: u32)
```

### Layout

```rust
fn set_dock(&self, dock_style: u32)      // DOCK_NONE..DOCK_FILL
fn set_anchor(&self, sides: u32)         // ANCHOR_* added up
fn set_padding(&self, left: i32, top: i32, right: i32, bottom: i32)
fn set_margin(&self, left: i32, top: i32, right: i32, bottom: i32)
```

### Queries

```rust
fn get_size(&self) -> (u32, u32)         // Returns (width, height)
fn get_position(&self) -> (i32, i32)     // Returns (x, y)
```

### Tooltip

```rust
fn set_tooltip(&self, text: &str)        // Shown on hover
```

### Focus & Misc

```rust
fn focus(&self)                          // Set keyboard focus
fn has_focus(&self) -> bool              // Whether it gets the keys of its window
fn set_tab_index(&self, index: u32)
fn set_context_menu(&self, menu: &impl Widget)
fn bring_to_front(&self)                 // Move to end of parent's child list (render on top)
fn remove(&self)                         // Remove from parent
fn from_id(id: u32) -> Self             // Wrap existing control ID
fn id(&self) -> u32                      // Get control ID
```

Tab goes through all controls that react to keys. A `View` or `Card` with a click
handler counts as one too, as long as it has children and none of them can be
reached by Tab: it then shows a ring, and Enter or Space clicks it. Rows made of
labels and pictures need nothing else for the keyboard.

Rows with the same parent are one stop. The arrow keys move between them, also in
a grid. A program that moves a selection with the keys itself takes its rows out
with `set_tab_index(u32::MAX)`.

---

## Container Base Class

### Page transitions

Call `container.begin_transition(kind)` right before replacing the contents
(`clear`, `set_visible`, new children). The library keeps the old picture of the
area and moves to the new one in 320 ms. The new page is usable at once.

| Kind | Movement |
|------|----------|
| `Transition::Fade` | Cross-fade in place, also for a whole window |
| `Transition::Forward` | The next page comes in from the right |
| `Transition::Back` | The previous page comes back from the left |

It returns `false` and changes at once when animations are off in Settings.


Extends Control with:

```rust
fn add(&self, child: &impl Widget)               // Add child control
fn remove_child(&self, child: &impl Widget)      // Remove and destroy a specific child (including descendants)
fn clear(&self)                                  // Remove and destroy ALL children (container preserved)
```

---

## Controls Reference

### Window

Top-level window container.

```rust
Window::new(title: &str, x: i32, y: i32, w: u32, h: u32) -> Self
Window::new_with_flags(title: &str, x: i32, y: i32, w: u32, h: u32, flags: u32) -> Self
// x, y = -1 for auto-placement

fn set_title(&self, title: &str)         // Change window title after creation
fn set_title_actions(&self, actions: &[TitleAction]) -> bool
fn on_title_action(&self, f: impl FnMut(u32) + 'static)
fn destroy(&self)
fn resize(&self, w: u32, h: u32)        // Programmatically resize (SHM buffer + control)
fn move_to(&self, x: i32, y: i32)       // Move window to new screen position
fn minimize(&self)                       // Minimize (hide off-screen, restore via dock)
fn set_modal(&self, owner: &Window)      // Make this a modal child of owner (blocks owner input)
fn set_cursor_visible(&self, visible: bool)  // Hide/show mouse cursor for this window
fn set_fullscreen_capable(&self, auto_enter: bool)  // Mark window as fullscreen-capable
fn on_close(&self, f: impl FnMut(&EventArgs) + 'static)
fn on_resize(&self, f: impl FnMut(&EventArgs) + 'static)
fn on_theme_changed(&self, f: impl FnMut(&EventArgs) + 'static)
fn on_click(&self, f: impl FnMut(&ClickEvent) + 'static)   // Window background click
fn on_key_down(&self, f: impl FnMut(&KeyEvent) + 'static)  // Unhandled key events that bubble up
fn on_key_up(&self, f: impl FnMut(&KeyEvent) + 'static)
fn on_fullscreen_enter(&self, f: impl FnMut(&EventArgs) + 'static)
fn on_fullscreen_exit(&self, f: impl FnMut(&EventArgs) + 'static)
```

Changing the theme is asynchronous. Once the compositor publishes the palette,
anyUI invalidates the control tree and sends `EVENT_THEME_CHANGED` (28) to each
open window, including inactive ones. Use `on_theme_changed` for colors the app
has assigned explicitly and for images rasterized from the previous palette.
Palette colours that were passed to controls (background, text, tree, grid and
single-colour symbols) move to the new palette before the callback runs. Only
canvases and colours an app mixes itself need work here.

Read `ui::theme::colors()` inside the callback. Default control colors refresh
automatically. Keep current input, focus and progress when recoloring.

#### Title bar actions

A decorated window can publish up to eight commands in its native title
bar. The compositor draws the system icons at the current display scale.
It handles focus, hover, press, theme changes and dragging outside the
buttons. No client toolbar or reserved content height is needed.

```rust
use libanyui_client::TitleAction;

win.on_title_action(|id| match id {
    1 => open_settings(),
    2 => new_document(),
    _ => {}
});
let ok = win.set_title_actions(&[
    TitleAction::new(1, "settings", "Settings").enabled(can_edit),
    TitleAction::new(2, "plus", "New document"),
]);
```

* Use unique nonzero IDs. The callback receives the ID on primary button
  release over the same enabled command. Replacing the list cancels a
  pending click. Pass an empty slice to clear all actions.
* Use outline icon names up to 40 ASCII letters, digits or hyphens.
  Localize hints in the application. Each hint has room for 80 UTF-8 bytes
  and replaces the caption during hover. Missing icons use a help glyph.
* Commands appear in array order, immediately left of the monitor buttons.
  Each takes 32 logical pixels. Put essential commands last. A narrow
  window hides leading commands to preserve a draggable area. Provide
  keyboard or menu access to important actions.
* A false return indicates invalid input, an unavailable DLL export or
  local allocation failure. A true return indicates submission. The
  compositor applies the update asynchronously. Borderless windows have
  no title bar. See [AVM](../../apps/avmmanager/src/header.rs) for a
  desktop menu fallback.

### View

Generic container for layout purposes.

```rust
View::new() -> Self
```

No specific methods. Use `set_color()`, `set_size()`, `set_dock()`, `set_visible()`, and `add()`.

### Label

Text display.

```rust
Label::new(text: &str) -> Self
fn set_text_align(&self, align: u32)  // TEXT_ALIGN_LEFT/CENTER/RIGHT
```

Text that does not fit continues on the next line, broken between words, if the
label is high enough for two lines or more. In a low label, and for paths and
other text without spaces, it ends with an ellipsis. Translations are often
longer than the English text: give hints the height for a second line.

### Button

Clickable button.

```rust
Button::new(text: &str) -> Self
fn auto_size(&self)    // Automatically size button to fit text
fn on_click(&self, f: impl FnMut(&ClickEvent) + 'static)
```

**Auto-sizing:** Call `auto_size()` to automatically resize the button's width to fit its text content with 12px padding on each side.

```rust
let btn = Button::new("Click Me");
btn.auto_size();  // Button width = text_width + 24px
win.add(&btn);
```

Without `auto_size()`, you must manually set the button size with `set_size(w, h)`.

### TextField

Single-line text input.

```rust
TextField::new() -> Self
fn set_placeholder(&self, text: &str)
fn set_prefix_icon(&self, icon_code: u32)
fn set_postfix_icon(&self, icon_code: u32)
fn set_password_mode(&self, enabled: bool)
fn select_all(&self)                              // Select all text in the field
fn on_text_changed(&self, f: impl FnMut(&TextChangedEvent) + 'static)
fn on_submit(&self, f: impl FnMut(&SubmitEvent) + 'static)   // Enter key
fn set_progress(&self, value: Option<u32>)        // 0 to 1000 behind the text
fn switch_progress(&self, value: Option<u32>)     // the same at once, for other content
```

The progress glides forward to its value and never moves back. At 1000 it
fills the field and fades out, `None` lets it fade out where it is, as after a
failure. Nothing runs while it rests.

Use `set_text()` / `get_text()` from Control base to read/write content.

The text cursor of every control with text input blinks by itself, also in
an empty field. It is visible at once after a key or a click and hidden while
another window has the keys. Controls inside libanyui draw it with
`caret::draw` and answer `has_caret()`; only its place is painted again.

### TextArea

Multi-line text input.

```rust
TextArea::new() -> Self
fn on_text_changed(&self, f: impl FnMut(&TextChangedEvent) + 'static)
```

`set_state(TEXT_SINGLE | …)` turns it into a field with one line, as Windows
programs need it: the text is centred vertically and scrolls sideways, Enter
adds no line. `TEXT_CENTER` and `TEXT_RIGHT` align it, `TEXT_PASSWORD` shows
dots and does not copy, `TEXT_UPPER` and `TEXT_LOWER` change typed letters, and
`TEXT_DIGITS` accepts digits only. A length limit then counts characters.
Native programs use `TextField` instead.

### Toggle

On/off switch. State: 0=off, non-zero=on.

```rust
Toggle::new(on: bool) -> Self
fn on_checked_changed(&self, f: impl FnMut(&CheckedChangedEvent) + 'static)
```

### Checkbox

Checkbox with label. State: 0=unchecked, non-zero=checked.

```rust
Checkbox::new(label: &str) -> Self
fn set_pass_enter(&self, enabled: bool) -> bool
fn on_checked_changed(&self, f: impl FnMut(&CheckedChangedEvent) + 'static)
```

Enter and Space both change the mark. After `set_pass_enter(true)` only
Space does, and the window gets Enter, as described for the radio button.

### RadioButton

Radio button with label. Mutual exclusion not enforced by widget.

```rust
RadioButton::new(label: &str) -> Self
fn set_pass_enter(&self, enabled: bool) -> bool
fn on_checked_changed(&self, f: impl FnMut(&CheckedChangedEvent) + 'static)
```

By default, Enter and Space both select the focused radio button.
Call `set_pass_enter(true)` to let the window handle Enter, for example
to activate a dialog's default command. Space still selects the radio
button. Pass `false` to restore the default. The method returns `false`
if the library lacks the optional export or the control is invalid.

### Slider

Value slider (0-100).

```rust
Slider::new(value: u32) -> Self
fn on_value_changed(&self, f: impl FnMut(&ValueChangedEvent) + 'static)
```

Use `get_state()` / `set_state()` for current value.

### ProgressBar

Progress display (0-100). Non-interactive.

```rust
ProgressBar::new(value: u32) -> Self
```

Use `set_state(value)` to update.

### Stepper

Increment/decrement spin box.

```rust
Stepper::new() -> Self
fn on_value_changed(&self, f: impl FnMut(&ValueChangedEvent) + 'static)
```

### SegmentedControl

Multi-segment selector.

```rust
SegmentedControl::new(labels: &str) -> Self   // Pipe-separated: "Tab 1|Tab 2|Tab 3"
fn connect_panels(&self, panels: &[&impl Widget])  // Auto-switch panel visibility
fn on_active_changed(&self, f: impl FnMut(&SelectionChangedEvent) + 'static)
```

### Timeline

Rows of bars along a common time axis: what threads, processors or devices did
and when. The wheel with Ctrl zooms, with Shift it moves. Dragging a part shows
it alone, dragging the axis moves, a double click shows everything again. The
arrow keys move, `+` and `-` zoom. Equal bars that share a pixel are drawn once,
so 100 000 items are no problem.

```rust
Timeline::new() -> Self
fn set_data(&self, items: &[TimelineItem], rows: &[&str], names: &[&str], length: u64)
fn set_head_width(&self, width: u32)        // Names of the rows
fn show(&self, from: u64, to: u64)          // Microseconds, as everywhere here
fn shown(&self) -> (u64, u64)
fn hovered(&self) -> Option<usize>          // Index into `items`
fn selected(&self) -> Option<usize>         // Clicked last
fn on_pointed(&self, f: impl FnMut() + 'static)
fn on_selected(&self, f: impl FnMut() + 'static)
fn on_shown_changed(&self, f: impl FnMut((u64, u64)) + 'static)

struct TimelineItem {
    start: u64, end: u64, row: u32,
    color: u32,   // ARGB, 0 for the accent colour
    height: u32,  // Per cent of the row
    name: u32,    // Index into `names`, or Timeline::NONE
}
```

### Divider

Visual separator line.

```rust
Divider::new() -> Self
```

### ImageView

Image display. Supports BMP, PNG, JPEG, GIF, ICO.

```rust
ImageView::new(w: u32, h: u32) -> Self
ImageView::from_file(path: &str, w: u32, h: u32) -> Self
ImageView::from_bytes(data: &[u8], w: u32, h: u32) -> Self

fn load_from_bytes(&self, data: &[u8])
fn load_from_file(&self, path: &str)
fn load_ico(&self, path: &str, preferred_size: u32)   // Logical pixels
fn set_system_icon(&self, name: &str, icon_type: IconType, color: u32, size: u32) -> bool
fn set_pixels(&self, pixels: &[u32], w: u32, h: u32)  // Raw ARGB
fn set_scale_mode(&self, mode: u32)   // SCALE_NONE/FIT/FILL/STRETCH
fn image_size(&self) -> (u32, u32)
fn clear(&self)
```

Pictures are scaled smoothly when their size differs from the control. Icons
stay sharper when they are drawn in the right size: `set_system_icon` and
`load_ico` take logical pixels and choose the size for the scale of the display.

### StatusIndicator

Symbol with a text for a state that stays visible.

```rust
StatusIndicator::new(label: &str) -> Self
fn set(&self, mark: Mark, text: &str)       // Mark::None shows a grey dot
```

#### Marks: success, warning, failure

Do not colour texts green, orange or red. The text keeps its normal colour and
a symbol in front of it says what it reports. Only the symbol has a colour, and
its shape says the same without one.

| `Mark` | Symbol | Use |
|--------|--------|-----|
| `Success` | check in a circle | something worked |
| `Warning` | triangle with an exclamation mark | needs attention |
| `Error` | cross in a circle | something failed |
| `Info` | i in a circle | a hint |
| `Delete` | bin | buttons that remove something |

```rust
let note = ui::Label::new("");
note.set_mark(ui::Mark::Error);             // any label or button
note.set_text(t("No connection"));          // an empty text shows no symbol

remove.set_mark(ui::Mark::Delete);          // instead of red letters

// One mark per cell of a DataGrid, Mark::None for ordinary rows.
grid.set_cell_marks(&marks);                // flat: row * columns + column
```

In tables, mark only what needs attention. The marks follow the design and the
scale of the screen, and programs that read the interface get their names (`mark`
in the output of the interface service, `[error] …` in `uictl tree`).

Colours stay where they are the content: syntax, terminal output, comparisons,
charts, calendars and colours chosen by the user.

### ColorWell

Color picker control.

```rust
ColorWell::new() -> Self
fn set_selected_color(&self, color: u32)    // ARGB
fn get_selected_color(&self) -> u32
fn on_color_chosen(&self, title: &str, palette: Palette, f: impl Fn(u32) + 'static)
fn on_color_selected(&self, f: impl FnMut(&ColorSelectedEvent) + 'static)
```

With `on_color_chosen` a click opens a window with colors and one for any other value.
`f` runs only when a color was chosen. `Palette::Strong` is for text and lines,
`Palette::Light` for what is behind a text, `Palette::All` for both.
`on_color_selected` is only the click, the program asks for the color itself.

### SearchField

Search input with icon.

```rust
SearchField::new() -> Self
fn set_placeholder(&self, text: &str)
fn on_text_changed(&self, f: impl FnMut(&TextChangedEvent) + 'static)
fn on_submit(&self, f: impl FnMut(&SubmitEvent) + 'static)
```

### IconButton

Button with built-in icon. Supports legacy pixel-art icons (ICON_* constants) and system SVG icons from ico.pak.

```rust
IconButton::new(icon_text: &str) -> Self
fn auto_size(&self)                         // Automatically size button to fit icon + text
fn set_icon(&self, icon_id: u32)            // Legacy ICON_* constants
fn set_system_icon(&self, name: &str, icon_type: IconType, color: u32, size: u32)
                                            // Render SVG from ico.pak (6000+ Tabler Icons)
fn set_pixels(&self, pixels: &[u32], w: u32, h: u32)  // Raw ARGB pixel data
fn on_click(&self, f: impl FnMut(&ClickEvent) + 'static)
```

Example with system icons:

```rust
let btn = toolbar.add_icon_button("");
btn.set_size(34, 34);
btn.set_system_icon("device-floppy", IconType::Outline, 0xFFCCCCCC, 24);
btn.set_tooltip("Save");
```

The size is in logical pixels. The button draws the symbol again when the scale of the display changes. Pictures set with
`set_pixels` keep their pixels.

### Badge

Notification badge (non-interactive).

```rust
Badge::new(text: &str) -> Self
```

### Tag

Clickable tag/chip.

```rust
Tag::new(text: &str) -> Self
fn on_click(&self, f: impl FnMut(&ClickEvent) + 'static)
```

### Canvas

Pixel drawing surface with full drawing primitives.

By default the pixel buffer follows the widget's logical size. Use
`set_pixel_size` to supply a device-resolution buffer while keeping layout
and pointer events in logical units. At 150% a 320×160 widget can display
a 480×240 buffer with a direct pixel copy. Recalculate the backing size
after a scale change with `libanyui_client::dpi::scale_size` or `dpi::span`
for adjoining tiles. Always reacquire raw pointers after resizing.
Passing (0, 0) restores automatic sizing. Invalid sizes, allocation
failure or an older runtime return false and leave the old buffer intact.

```rust
Canvas::new(w: u32, h: u32) -> Self
fn set_pixel_size(&self, w: u32, h: u32) -> bool

// Drawing primitives
fn set_pixel(&self, x: i32, y: i32, color: u32)
fn get_pixel(&self, x: i32, y: i32) -> u32
fn clear(&self, color: u32)
fn fill_rect(&self, x: i32, y: i32, w: u32, h: u32, color: u32)
fn draw_rect(&self, x: i32, y: i32, w: u32, h: u32, color: u32, thickness: u32)
fn draw_line(&self, x0: i32, y0: i32, x1: i32, y1: i32, color: u32)
fn draw_thick_line(&self, x0: i32, y0: i32, x1: i32, y1: i32, color: u32, thickness: u32)
fn draw_circle(&self, cx: i32, cy: i32, radius: i32, color: u32)
fn fill_circle(&self, cx: i32, cy: i32, radius: i32, color: u32)
fn draw_ellipse(&self, cx: i32, cy: i32, rx: i32, ry: i32, color: u32)
fn fill_ellipse(&self, cx: i32, cy: i32, rx: i32, ry: i32, color: u32)
fn flood_fill(&self, x: i32, y: i32, color: u32)
fn draw_text(&self, x: i32, y: i32, color: u32, font_id: u32, size: u16, text: &str)
             // font_id: 0=system, 1=bold, 2=thin, 3=italic, 4=mono (JetBrains Mono)

// Buffer access
fn get_buffer(&self) -> *mut u32       // Raw ARGB pixel buffer
fn get_stride(&self) -> u32            // Pixels per row
fn get_height(&self) -> u32
fn copy_pixels_from(&self, src: &[u32])
fn update_rect(&self, src: &[u32], area: [u32; 4]) // left, top, width, height; draws only this part again
fn copy_pixels_to(&self, dst: &mut [u32]) -> usize

// Interactive mode (for drag-drawing)
fn set_interactive(&self, enabled: bool)
// For VM displays and remote consoles. Keep Tab and Shift+Tab in the
// focused canvas and track mouse motion. set_interactive restores traversal.
fn set_console_input(&self)
fn get_mouse(&self) -> (i32, i32, u32)   // (x, y, button_state)

// Events
fn on_click(&self, f: impl FnMut(&ClickEvent) + 'static)
fn on_mouse_down(&self, f: impl FnMut(i32, i32, u32) + 'static)
fn on_mouse_up(&self, f: impl FnMut(i32, i32, u32) + 'static)
fn on_wheel(&self, f: impl FnMut(i32) + 'static)
fn wheel_delta(id: u32) -> i32
fn on_mouse_move(&self, f: impl FnMut(i32, i32) + 'static)  // Cursor movement
fn on_draw(&self, f: impl FnMut(i32, i32, u32) + 'static)   // Drag events (requires set_interactive(true))
```

With the pointer unlocked, `get_mouse()` reports the local coordinates
and button state of each mouse press, release, move or wheel event during
its callback, even when several events arrive together. With pointer lock,
motion reports relative deltas and button events use the canvas center.

A positive wheel delta means up and a negative delta means down.
Registering `on_wheel` or a raw `EVENT_SCROLL` handler prevents an extra
mouse press. For an unlocked pointer without a wheel handler, an
unconsumed wheel event still produces a legacy mouse-down with button 2
for down or 3 for up.

### DataGrid

Spreadsheet-style data grid with sortable columns and per-cell styling.

```rust
DataGrid::new(w: u32, h: u32) -> Self

// Column definition
fn set_columns(&self, cols: &[ColumnDef])
fn column_count(&self) -> u32
fn set_column_width(&self, col_index: u32, width: u32)
fn set_column_sort_type(&self, col_index: u32, sort_type: u32)  // SORT_STRING or SORT_NUMERIC

// Data
fn set_data(&self, rows: &[Vec<&str>])
fn set_data_raw(&self, data: &[u8])      // 0x1E=row sep, 0x1F=col sep
fn set_cell(&self, row: u32, col: u32, text: &str)
fn get_cell(&self, row: u32, col: u32, buf: &mut [u8]) -> u32
fn set_row_count(&self, count: u32)
fn set_empty_text(&self, text: &str)     // shown in the middle while there are no rows
fn row_count(&self) -> u32

// Cell styling (flat arrays: index = row * col_count + col)
fn set_cell_colors(&self, colors: &[u32])      // ARGB text colors (0=default)
fn set_cell_bg_colors(&self, colors: &[u32])   // ARGB background colors (0=transparent)
fn set_char_colors(&self, char_colors: &[u32], offsets: &[u32])  // Per-character text colors
fn set_cell_icon(&self, row: u32, col: u32, pixels: &[u32], w: u32, h: u32)   // Pixels of the screen, see dpi::scale_size

// Display
fn set_row_height(&self, height: u32)           // Min 16
fn set_header_height(&self, height: u32)        // Min 16

// Scroll
fn scroll_offset(&self) -> u32                  // Vertical position in pixels
fn set_scroll_offset(&self, offset: u32)

// Selection
fn set_selection_mode(&self, mode: u32)          // SELECTION_SINGLE or SELECTION_MULTI
fn selected_row(&self) -> u32                    // u32::MAX if none
fn set_selected_row(&self, row: u32)             // Also scrolls to row
fn is_row_selected(&self, row: u32) -> bool
fn set_row_selected(&self, row: u32, on: bool)   // Leaves the other rows as they are
fn remap_selection(&self, positions: &[u32]) -> bool

// Sorting
fn sort(&self, column: u32, direction: u32)      // SORT_NONE/ASCENDING/DESCENDING
fn set_manual_sort(&self, on: bool)              // The program sorts; a header click moves the arrow and reports a change
fn sort_order(&self) -> Option<(u32, u32)>       // Logical column and direction

// Tree (with set_row_indents)
fn set_disclosure(&self, rows: &[u8])            // Per row: 0 no triangle, 1 closed, 2 open
fn take_toggled(&self) -> Option<u32>            // Row whose triangle was used; read it in on_selection_changed

// Minimap & Connectors
fn set_minimap_colors(&self, colors: &[u32])     // Per-row colors in scrollbar track (0=no marker)
fn click_column(&self) -> i32                    // Display column of last click (-1 if none)
fn set_connector_lines(&self, lines: &[(u32, u32, u32, u8)])  // (start_row, end_row, color, filled)
fn set_connector_column(&self, col: u32)         // Which column to draw connectors in (default: 2)

// Events
fn on_selection_changed(&self, f: impl FnMut(&SelectionChangedEvent) + 'static)
fn on_submit(&self, f: impl FnMut(&SelectionChangedEvent) + 'static)  // Enter or double-click
```

When the application reorders its data, pass the new data index of each
old row to `remap_selection`. For example, after inserting a new first row
above three rows, grow the grid to four rows and pass `&[1, 2, 3]`. Marks,
focus and the Shift anchor follow their original rows independently.

Grow the grid before remapping and shrink it afterwards. Use `u32::MAX` for
a removed row. Old rows omitted at the end of the mapping lose their state.
New rows start unmarked. Repeated destinations, out-of-range indices and
mappings longer than the current grid are rejected. On failure or with an
older library the call returns `false` and leaves the selection unchanged.

#### ColumnDef (Builder)

```rust
ColumnDef::new(header: &str) -> Self
// The column takes the room that the others leave, at least its width
fn fill(self) -> Self
fn width(self, w: u32) -> Self           // Default: 100
fn align(self, a: u8) -> Self            // ALIGN_LEFT/CENTER/RIGHT
fn numeric(self) -> Self                 // Enable numeric sort

// Example
grid.set_columns(&[
    ColumnDef::new("Name").width(200),
    ColumnDef::new("Size").width(80).align(ALIGN_RIGHT).numeric(),
]);
```

### TextEditor

Full-featured code editor with syntax highlighting.

```rust
TextEditor::new(w: u32, h: u32) -> Self
TextEditor::from_file(path: &str, w: u32, h: u32) -> Self

// Text
fn set_text(&self, text: &str)
fn set_text_bytes(&self, data: &[u8])
fn get_text(&self, buf: &mut [u8]) -> u32
fn insert_text(&self, text: &str)         // At cursor
fn line_count(&self) -> u32

// Syntax
fn load_syntax(&self, path: &str)
fn load_syntax_from_bytes(&self, data: &[u8])

// Cursor
fn set_cursor(&self, row: u32, col: u32)
fn cursor(&self) -> (u32, u32)

// Display
fn set_line_height(&self, h: u32)         // Min 12
fn set_tab_width(&self, w: u32)           // Spaces per Tab
fn set_show_line_numbers(&self, show: bool)
fn set_editor_font(&self, font_id: u32, size: u32)

// Code assistance
fn set_suggesting(&self, on: bool)       // Up, down, enter, tab, escape only reach on_key_down
fn set_submits(&self, on: bool)          // The same for Shift+Enter, Ctrl+Enter and escape
fn caret_position(&self) -> (i32, i32)   // Lower left corner of the caret in the editor
fn hovered(&self) -> Option<(u32, u32)>  // Row and column under the pointer
fn replace_range(&self, start: (u32, u32), end: (u32, u32), text: &str) // One undo step
fn edit_lines(&self, what: LineCommand)  // Up, Down, Duplicate, Delete, Comment: the selected lines, one undo step
fn undo(&self) -> bool  // takes the last change back, redo() makes it again
fn follow_text(&self, text: &[u8]) -> bool // The text of another view of the same document, one undo step. Caret and visible lines stay
fn add_carets(&self, what: CaretCommand) -> u32 // Above, Below, Next, All (places with the selected text); returns their number
                                          // Keys: Alt+Shift+Up, Down, period, comma. Alt+click adds one, Alt+drag selects a box

// Finding text. All matches are marked. FindBar offers this to the user
fn set_find(&self, text: &str, flags: u32) -> bool // FIND_CASE, FIND_WORD, FIND_PATTERN. Empty text ends it, false: invalid pattern
fn find(&self, step: FindStep) -> (u32, u32)     // Selects a match: its number from 1, and how many
fn replace_found(&self, text: &str, all: bool) -> u32  // The selected match or all, one undo step. $1, $& with FIND_PATTERN
fn selected_text(&self) -> String

// Clipboard
fn copy(&self) -> bool                   // Copy selection to system clipboard
fn cut(&self) -> bool                    // Cut selection to system clipboard
fn paste(&self) -> u32                   // Paste from clipboard; returns bytes pasted
fn select_all(&self)                     // Select all text

// Line Highlights
fn highlight_line(&self, line: u32, color: u32)  // Highlight a line with ARGB background color
fn clear_highlights(&self)               // Remove all line highlights

// Colours from outside
fn set_line_colors(&self, first: u32, gone: u32, data: &[u32]) // Text colours of lines in place of the syntax definition
fn set_notes(&self, notes: &[(u32, String)]) // Quiet text behind lines, such as values. Goes once the line changes
fn set_app_keys(&self, keys: &[[u32; 3]])        // Code, sign, modifiers: keys the text leaves to the window
fn set_notes_clickable(&self, clickable: bool)   // A click on a note calls on_line_clicked
fn on_line_clicked(&self, f)                     // Line, and whether it was its note instead of its mark
fn next_stop(&self) -> bool                      // Goes there as Tab does, false if there is none
fn insert_with_stops(&self, start: (u32, u32), end: (u32, u32), text: &str, stops: &[Vec<(usize, usize)>]) // Text with places to fill in; Tab leads from one to the next
fn set_hints(&self, hints: &[(u32, u32, String)]) // Small hints between the characters: row, byte behind it, text. They move along while typing
fn set_palette(&self, colors: [u32; 5])  // Background, text, selection, current line, line numbers; 0 = system

// Marks beside the line numbers, such as breakpoints. MARK_* can be combined
fn set_names(&self, data: &[u32])                // What names stand for: per line a count, then (start, end, kind) in bytes
fn set_wraps(&self, wraps: bool)                 // Long lines go on in the next row
fn set_overview(&self, on: bool)                 // Marks, mistakes, matches and changes at the right edge
fn set_wheel_zooms(&self, on: bool)              // Ctrl and the wheel arrive at the window as Ctrl and + or -
fn set_changes(&self, changes: &[(u32, u32)])    // Changed lines in order: 1 new, 2 changed, 3 lines are gone above
fn fold_all(&self, fold: bool)                   // Fold every block, or open all
fn selection(&self) -> [(u32, u32); 2]           // Row and column in bytes of start and end, both the caret if empty
fn select(&self, from: (u32, u32), to: (u32, u32)) // The caret stands at the second place
fn set_show_blanks(&self, show: bool)            // Dots for spaces, arrows for tabs
fn set_indents_with_tabs(&self, tabs: Option<bool>) // None follows the text
fn set_marks(&self, marks: &[(u32, u32)])        // (line, MARK_*), replaces all marks
fn on_mark_clicked(&self, f: impl FnMut(u32) + 'static)  // Line. Needs set_marks, an empty list is enough

// Read-Only & Navigation
fn set_read_only(&self, read_only: bool) // Disable editing (navigation/selection/copy still work)
fn ensure_line_visible(&self, line: u32) // Scroll so the given line is visible (centered if possible)

// Events
fn on_text_changed(&self, f: impl FnMut(&TextChangedEvent) + 'static)
fn on_key_down(&self, f: impl FnMut(&KeyEvent) + 'static)   // Key events on this editor
```

**Keyboard:** Arrow keys, Home/End, Page Up/Down, Backspace, Delete, Tab (inserts spaces), Enter (auto-indent), Ctrl+C/X/V (copy/cut/paste), Ctrl+A (select all). Whole lines: Alt+Up/Down (move), Ctrl+D (duplicate), Ctrl+Shift+L (delete), Ctrl+/ (comment out and in, needs a syntax definition).

With a syntax definition, every place of the name under the text cursor is marked while the editor has the focus. Alt+Left/Right are left to the program.

### FindBar

A bar to find and replace text in a `TextEditor`. It counts the matches, goes
through them and replaces one or all. It is closed at first.

```rust
FindBar::new() -> Self
fn attach(&self, editor: Option<&TextEditor>) // Another editor is in front now
fn attach_rich(&self, editor: &RichTextEditor) // The same for formatted text
fn handle_key(&self, e: &KeyEvent) -> bool    // Ctrl+F, Ctrl+H, F3, Shift+F3, Escape
fn open(&self, replacing: bool)               // Takes over the selected text
fn close(&self)
fn is_open(&self) -> bool
fn refresh(&self)                             // Count again after the text has changed
fn on_replaced(&self, f: impl FnMut() + 'static)
```

Add it with `DOCK_TOP` before the editor and pass the keys of the window to
`handle_key`.

### RichTextEditor

Formatted text with fonts, colours, lists, links, pictures and tables. anyMail
uses it with HTML, Texts with RTF. What RTF files can hold is in
[librtf.md](../librtf.md).

```rust
// Files
fn set_rtf(&self, data: &[u8]) -> Result<u32, RtfError> // Flags of librtf::Losses: what rtf() would not contain
fn rtf(&self) -> Vec<u8>
fn set_html(&self, html: &str)
fn html(&self) -> String
fn set_lines(&self, text: &str) -> bool      // Exactly this text, false if it is too long
fn lines(&self) -> String                    // Without additions such as the numbers of lists

// Formatting of the selection, or of what is typed next
fn prop(&self, prop: RichProp) -> i32
fn set_prop(&self, prop: RichProp, value: u32)
fn toggle(&self, prop: RichProp)             // Bold, Italic, Underline ...
fn set_font_name(&self, name: &str)
fn font_name(&self) -> String

// Tables and pages
fn insert_table(&self, rows: u32, columns: u32) -> bool // False in a table, which cannot hold another one
fn add_row(&self) -> bool
fn delete_row(&self) -> bool
fn delete_table(&self) -> bool
fn insert_page_break(&self) -> bool
fn pages(&self, width: u32, height: u32) -> RichPages   // For printing, see libprint::formatted
```

Links are never opened by the control. Show the losses that `set_rtf` returns
before you overwrite the file.

### QuestionBox

A question with two or more named answers, such as "Save", "Don't Save" and
"Cancel".

```rust
QuestionBox::show(owner: &Window, title: &str, question: &str, detail: &str, answers: &[&str], on_answer: impl FnOnce(usize) + 'static)
```

It returns at once. The first answer is the suggested one and is given by
Return. The last one changes nothing and is given by Escape and by closing the
window. `on_answer` runs exactly once.

### TreeView

Hierarchical tree with expandable nodes.

```rust
TreeView::new(w: u32, h: u32) -> Self

// Node management
fn add_root(&self, text: &str) -> u32              // Returns node index
fn add_child(&self, parent: u32, text: &str) -> u32
fn remove_node(&self, index: u32)                   // Removes descendants too
fn set_node_text(&self, index: u32, text: &str)
fn set_node_icon(&self, index: u32, pixels: &[u32], w: u32, h: u32)
/// A symbol of the system, drawn for the scale of the display
fn set_node_symbol(&self, index: u32, name: &str, color: u32)
fn set_node_icon_from_file(&self, index: u32, path: &str, size: u32)
fn set_node_style(&self, index: u32, style: u32)    // STYLE_NORMAL or STYLE_BOLD
fn set_node_text_color(&self, index: u32, color: u32)  // 0=default
fn set_node_menu(&self, node: u32, menu: &impl Widget)  // Context menu of this row, before that of the tree
fn scroll(&self) -> i32                             // To restore the place after filling the tree anew
fn set_scroll(&self, scroll: i32)
fn clear(&self)
fn node_count(&self) -> u32

// Expand/collapse
fn set_expanded(&self, index: u32, expanded: bool)
fn is_expanded(&self, index: u32) -> bool

// Selection
fn selected(&self) -> u32                           // u32::MAX if none
fn set_selected(&self, index: u32)

// Display
fn set_indent_width(&self, width: u32)
fn set_row_height(&self, height: u32)

// Events
fn on_selection_changed(&self, f: impl FnMut(&SelectionChangedEvent) + 'static)
fn on_node_clicked(&self, f: impl FnMut(&ClickEvent) + 'static)
fn on_enter(&self, f: impl FnMut(&SelectionChangedEvent) + 'static)
```

**Keyboard:** Up/Down = navigate, Left = collapse/parent, Right = expand/child, Enter = fire click.

### ImageButton

Clickable button that displays an image (PNG, ICO, BMP, JPEG, GIF) instead of text.

```rust
ImageButton::new(w: u32, h: u32) -> Self

fn load_file(&self, path: &str)
fn load_bytes(&self, data: &[u8])
fn load_ico(&self, path: &str, preferred_size: u32)
fn set_pixels(&self, pixels: &[u32], w: u32, h: u32)  // Raw ARGB
fn on_click(&self, f: impl FnMut(&ClickEvent) + 'static)
```

### DropDown

Drop-down selection list.

```rust
DropDown::new(items: &str) -> Self               // Pipe-separated: "640x480|800x600|1024x768"
fn set_items(&self, items: &str)                 // Replace item list (pipe-separated)
fn selected_index(&self) -> u32                  // Get selected index (0-based)
fn set_selected_index(&self, idx: u32)           // Set selected index
fn set_flat(&self, flat: bool)                   // No frame until the pointer is over it
fn on_selection_changed(&self, f: impl FnMut(&SelectionChangedEvent) + 'static)
```

Use `set_text()` / `get_text()` from Control base to set/get the item list.

Typing while the list is open selects the entry that starts with the text; the same letter again goes to the next
one. Menus work the same way.

### AutoCompleteTextField

Text input with autocomplete suggestions popup.

```rust
AutoCompleteTextField::new() -> Self
fn set_placeholder(&self, text: &str)
fn set_suggestions(&self, items: &str)           // Pipe-separated suggestions
fn on_text_changed(&self, f: impl FnMut(&TextChangedEvent) + 'static)
fn on_submit(&self, f: impl FnMut(&SubmitEvent) + 'static)   // Enter key
```

The server filters the suggestions as the user types, displaying matching entries in a popup.

```rust
let field = AutoCompleteTextField::new();
field.set_placeholder("Search contacts...");
field.set_suggestions("Alice <alice@example.com>|Bob <bob@example.com>|Carol <carol@example.com>");
field.on_submit(|e| { /* user pressed Enter */ });
```

---

### Inspector

`libanyui_client::inspector`: the panel at the right of a document that shows and
changes what is selected. It has one page per kind of selection, groups that the
user can fold, and scrolls in a small window.

```rust
let inspector = Inspector::new(&window);          // before the document with DOCK_FILL
let size = Rc::new(RefCell::new(None));
let own = size.clone();
inspector.page("text", t("Text"), move |page| {   // runs when the page is shown first
    let font = page.group(t("Font"));             // folded_group() for rare things
    let number = font.number(t("Size"), "pt", 100, 40000, 100);
    number.on_changed(|hundredths| { /* change the selection */ });
    *own.borrow_mut() = Some(number);
});
inspector.show(&["text", "layout"]);              // after each other selection
inspector.on_page(|key| { /* fill the fields of this page */ });
```

- `show(keys)` keeps the page that the user has chosen if it is among them. It does
  nothing if the pages stay the same. One page alone has no tabs.
- `Group`: `number`, `choice`, `toggle`, `colour`, `note`, `row(title, control)` for
  another control behind a name, `wide(control, height)` for one without a name.
  `set_visible` hides a group, `set_open` folds it.
- `Number` counts in hundredths: 1250 is 12.5. `set(None)` leaves the field empty,
  for a selection with several values. `set` does not call `on_changed`. The user
  may type comma or point, with or without the unit.
- `set_visible` shows and hides the panel.

The page "Inspector" of anyUI Demo shows it.

## Container Controls

### Card

Styled container with card/panel appearance.

```rust
Card::new() -> Self
```

Cards and groups are flat: one quiet fill and a faint edge, without a shadow,
a second border or a hover effect. Separate rows inside with a `Divider`.

### GroupBox

Titled container with the same flat surface as a `Card`.

```rust
GroupBox::new(title: &str) -> Self
```

### SplitView

Resizable split pane.

```rust
SplitView::new() -> Self
fn set_orientation(&self, orientation: u32)     // VERTICAL or HORIZONTAL
fn set_split_ratio(&self, ratio: u32)           // 0-100
fn set_first_size(&self, size: u32)             // Fixed size of the first pane, for sidebars
fn set_min_split(&self, min_ratio: u32)
fn set_max_split(&self, max_ratio: u32)
fn set_resizable(&self, resizable: bool)        // Whether the user can move the divider. A fixed one is invisible
fn on_split_changed(&self, f: impl FnMut(&ValueChangedEvent) + 'static)
```

### ScrollView

Scrollable container.

```rust
ScrollView::new() -> Self
fn on_scroll(&self, f: impl FnMut(&ScrollChangedEvent) + 'static)
```

The scrollbar has no track. It fades in while the pointer is over the view and
out when it leaves; its gutter always shows the content colour. Lists, trees,
grids and text areas follow the same rule. Keep titles and search fields
outside the `ScrollView`, so they stay in place while the content moves.

### Sidebar

Navigation sidebar with selectable items.

```rust
Sidebar::new() -> Self
fn on_selection_changed(&self, f: impl FnMut(&SelectionChangedEvent) + 'static)
```

### NavigationBar

Top navigation bar container.

```rust
NavigationBar::new(title: &str) -> Self
```

### TileGrid

Large tiles with a picture and a name, for places that are opened often. Tiles
can be dragged, or moved with Ctrl and an arrow key.

```rust
TileGrid::new() -> Self
fn set_tiles(&self, tiles: impl Iterator<Item = (&str, bool)>, pinned_menu: &ContextMenu, adding: bool)
fn set_picture(&self, tile: usize, pixels: &[u32], w: u32, h: u32, kind: TilePicture)
fn full_height(&self, width: u32) -> u32
fn pressed(&self) -> Option<usize>    // The tile a context menu belongs to
fn on_open(&self, f)                  // Click or Enter, the plus has the number behind the last tile
fn on_remove(&self, f)                // Delete key
fn on_move(&self, f: impl FnMut(from, to))
```

`true` in `set_tiles` shows a pin and gives the tile `pinned_menu`. The other
tiles use the menu of `set_context_menu`. Set the tiles anew after a move.

### SuggestionList

A card with suggestions below a field, inside the window. The field keeps the
keyboard, and the app calls `step` for the arrow keys.

```rust
SuggestionList::new() -> Self
fn show(&self, typed: &str, rows: impl Iterator<Item = Suggestion>)  // Hidden without rows
fn step(&self, down: bool, rows: usize) -> Option<usize>
fn chosen(&self) -> Option<usize>
fn on_open(&self, f)                  // A row was clicked
struct Suggestion { icon: &str, text: &str, remark: &str }
```

Add it to the window last and without docking. It is `MARGIN` wider than its
card on both sides, for the shadow. Typed words are bold.

### TabBar

Multi-tab interface with closable tabs.

```rust
TabBar::new(labels: &str) -> Self           // Pipe-separated: "File 1|File 2"
fn connect_panels(&self, panels: &[&impl Widget])  // Auto-switch visibility
fn show_plus(&self, show: bool)                // Show/hide "+" (new-tab) button
fn on_active_changed(&self, f: impl FnMut(&SelectionChangedEvent) + 'static)
fn on_tab_close(&self, f: impl FnMut(&SelectionChangedEvent) + 'static)
fn set_pinned(&self, count: u32, menu: &ContextMenu)   // the first tabs stay in view and show a pin
fn pressed_tab(&self) -> Option<usize>                 // the tab that a context menu belongs to
fn on_double_click(&self, f: impl FnMut(&SelectionChangedEvent) + 'static)  // Double-click on a tab
fn set_tab_busy(&self, index: u32, busy: bool)         // a turning ring in place of the icon
```

### Toolbar

Horizontal toolbar with convenience methods.

```rust
Toolbar::new() -> Self
fn add_button(&self, text: &str) -> Button
fn add_label(&self, text: &str) -> Label
fn add_separator(&self) -> Divider              // 1x16 vertical divider
fn add_icon_button(&self, icon_text: &str) -> IconButton
```

**Use `bars` for the bars of a window.** They have the measures of the Finder,
so all programs look alike:

```rust
use anyui::bars;
let toolbar = bars::toolbar(&win);                    // docked at the top, 46 high
let refresh = toolbar.add_tool("refresh", t("Refresh")); // symbol with a tip
toolbar.add_separator();

let status = bars::status_bar(&win);                  // docked at the bottom, 28 high
let count = bars::status_text(&status, DOCK_RIGHT, 160, TEXT_ALIGN_RIGHT);
let text = bars::status_text(&status, DOCK_FILL, 600, TEXT_ALIGN_LEFT); // DOCK_FILL last
```

Both add themselves to the window. Search fields and segments inside the
toolbar are `bars::FIELD_H` (30) high.

**Only for bars built by hand:** Toolbar defaults to size (0,0). Always call `set_size()`, `set_padding()`, and `set_color()` explicitly:

```rust
toolbar.set_dock(DOCK_TOP);
toolbar.set_size(800, 36);
toolbar.set_color(0xFF252526);
toolbar.set_padding(4, 4, 4, 4);
```

### Alert

Inline alert/banner.

```rust
Alert::new(message: &str) -> Self
```

### ContextMenu

Right-click popup menu.

```rust
ContextMenu::new(items: &str) -> Self       // Pipe-separated: "Cut|Copy|Paste"
fn on_item_click(&self, f: impl FnMut(&SelectionChangedEvent) + 'static)
fn on_close(&self, f: impl FnMut() + 'static)   // The menu is gone, with or without a choice
```

Attach to a control with `control.set_context_menu(&menu)`. A standalone
`-` creates a separator. Prefix a disabled item with `\x1D`. The Up and
Down keys skip disabled entries and separators. Home and End select the
first and last available commands. Enter or Space activates the highlighted
command, and Escape closes the popup.

A menu and the list of a drop-down, combo box or text field stay between the
menu bar and the Dock. What does not fit scrolls by wheel and keyboard. Lists
open at the current choice.

The popup is measured before queued callbacks run. To change the items for the
place that was clicked, call `set_text` when the button goes down, for example in
`Canvas::on_mouse_down`. `on_context_menu` is too late for this.

Text input controls, including `TextEditor`, provide Cut, Copy, Paste and
Select All when the application supplies neither a menu nor a context-menu
callback. Read-only editors disable Cut and Paste.

### TableView

Simple table container.

```rust
TableView::new() -> Self
fn on_selection_changed(&self, f: impl FnMut(&SelectionChangedEvent) + 'static)
```

### Expander

Collapsible section.

```rust
Expander::new(title: &str) -> Self
fn is_expanded(&self) -> bool
fn set_expanded(&self, expanded: bool)
fn on_toggled(&self, f: impl FnMut(&CheckedChangedEvent) + 'static)
```

### Tooltip

Tooltip container (shows tooltip on hover of children).

```rust
Tooltip::new(text: &str) -> Self
```

### StackPanel

Stacks children vertically or horizontally.

```rust
StackPanel::new(orientation: u32) -> Self
StackPanel::vertical() -> Self
StackPanel::horizontal() -> Self
fn set_orientation(&self, orientation: u32)
```

### FlowPanel

Arranges children left-to-right with wrapping.

```rust
FlowPanel::new() -> Self
```

### TableLayout

Grid layout with configurable columns.

```rust
TableLayout::new(columns: u32) -> Self
fn set_columns(&self, columns: u32)
fn set_row_height(&self, row_height: u32)
fn set_column_widths(&self, widths: &[u32])  // Per-column pixel widths (last column gets remaining space)
```

### RadioGroup

Container for grouping RadioButton controls. Provides mutual exclusion so only one RadioButton within the group can be selected at a time.

```rust
RadioGroup::new() -> Self
```

Add RadioButton children with `add()`. When one is checked, the others are automatically unchecked.

---

## System Components

### TrayIcon

System tray icon (16x16 ARGB, displayed in the menu bar). Unlike normal controls, TrayIcon does not have a control ID or parent window -- it communicates directly with the compositor via IPC.

```rust
TrayIcon::new(icon_id: u32, pixels: &[u32; 256]) -> Self   // Create and register a 16x16 ARGB tray icon
fn set_pixels(&self, pixels: &[u32; 256])        // Update the icon pixel data
fn on_click(&self, f: impl FnMut() + 'static)   // Register click callback
fn on_menu(&self, f: impl FnMut() + 'static)    // Secondary button; without it, it counts as a click
fn remove(&self)                                 // Remove from menu bar
```

`ContextMenu::open_at_tray()` opens a menu where an icon was clicked last. The program needs no window for it.

TrayIcon implements `Drop`, so it is automatically removed when the struct is dropped.

```rust
let mut pixels = [0xFF007AFFu32; 256]; // solid blue 16x16
let tray = TrayIcon::new(1, &pixels);
tray.on_click(|| {
    // user clicked the tray icon
});
```

### MenuBar

Window menu bar with nested menus and item flags. Built using `MenuBarBuilder`, then applied to a window via `MenuBar::set()`.

**Constants:**

```rust
MENU_FLAG_DISABLED  = 0x01    // Greyed out, not clickable
MENU_FLAG_SEPARATOR = 0x02    // Horizontal separator line
MENU_FLAG_CHECKED   = 0x04    // Checkmark next to item
```

**Types:**

```rust
MenuBar::set(win_id: u32, data: &[u8]) -> Self          // Attach menu bar to window
fn on_item(&self, f: impl FnMut(&MenuItemEvent) + 'static)  // Menu item click callback
fn update_item(&self, item_id: u32, new_flags: u32)      // Update item flags at runtime
```

`item_with_keys(id, label, keys, flags)` shows the keys of a command at the right
of its item. The program handles the keys itself. The desktop opens the menu bar
with F10; if a menu names F10 or the host of a Windows program asked for it, that key goes to
the program and Alt+F10 opens the menu bar. Ctrl+F1 to F12 choose a window, with Shift they go to the program.

**Builder:**

```rust
let mut builder = MenuBarBuilder::new();
let data = builder
    .menu("File")
        .item(1, "New", 0)
        .item(2, "Open...", 0)
        .separator()
        .item(5, "Quit", 0)
    .end_menu()
    .menu("Edit")
        .item(10, "Cut", 0)
        .item(11, "Copy", 0)
        .item(12, "Paste", 0)
    .end_menu()
    .build();
let menu = MenuBar::set(win.id(), data);
menu.on_item(|e| {
    match e.item_id {
        1 => new_file(),
        2 => open_file(),
        5 => anyui::quit(),
        10 => cut(), 11 => copy(), 12 => paste(),
        _ => {}
    }
});
```

The `MenuItemEvent` struct contains a single field `item_id: u32`.

---

## Dialogs

### FileDialog

Modal file/folder selection dialogs. All methods are static and block until user responds.

```rust
FileDialog::open_file() -> Option<String>              // Select a file
FileDialog::open_folder() -> Option<String>            // Select a folder
FileDialog::save_file(default_name: &str) -> Option<String>  // Save file dialog
FileDialog::create_folder() -> Option<String>          // Create new folder
```

The picker starts in the process working directory. Its sidebar shows system
locations and recent folders when the window is wide enough. The toolbar has
back, forward and parent folder, a clickable path, icon and list view and a
button for a new folder. A new folder is opened right away. The chosen view is
kept per user. Both views show the same pictures as Finder.
Double-click or Enter opens a folder or chooses a file. Home, End, Page Up and
Page Down move the selection, Backspace opens the parent folder. The arrow keys
work in both views.
`open_folder` accepts the current directory when no entry is selected.
Escape and the window close button return `None`. Confirmation returns
`Some(path)`.

`save_file` selects a path. The caller handles overwrite policy and writes
the data. `create_folder` creates the directory before returning. Paths
longer than 256 bytes produce an inline error and leave the dialog open.

### MessageBox

The modal message dialog wraps UTF-8 text, preserves explicit newlines
and scrolls long messages. Its primary button starts focused. Enter,
Space, Escape or closing the window dismisses the dialog.

A program may show a message before its first window. The message then stands
alone in the middle of the screen.

The WXE host uses these file pickers too. Its Win32 message boxes keep
the requested button order, accent the default action and scroll long
messages above the action row. Escape only closes a box when the requested
Win32 button set allows cancellation.

```rust
pub enum MessageBoxType {
    Alert = 0,      // Red exclamation -- errors
    Info = 1,       // Blue "i" -- informational
    Warning = 2,    // Yellow exclamation -- warnings
}

MessageBox::show(msg_type: MessageBoxType, text: &str, button_text: Option<&str>)
// button_text = None uses "OK"

MessageBox::confirm(question: &str, detail: &str, action: &str, on_accept: impl FnOnce() + 'static)
MessageBox::ask(question: &str, detail: &str, action: &str, refuse: &str, on_answer: impl FnMut(bool) + 'static)
```

`show` only informs. Use `confirm` before something is deleted: it returns
at once and runs `on_accept` only after a click on the button `action`.
Cancel, Escape and closing the window change nothing. Use `ask` for a
permission: `on_answer` runs exactly once, with false for the button `refuse`,
Escape and closing the window.

### Print dialog

`PrintDialog::show(owner, title, options, done)` asks for pages, copies and paper.
`done` gets `None` after Cancel, otherwise the options and whether the document goes
to the printer or into a PDF file. Most programs call `libprint::print` instead, which
shows this dialog and also delivers the document. `PrintDialog::page_setup(owner, options,
done)` asks for the paper alone. See [printing](../printing.md).

Run the host checks with `rustc --edition 2021 --test tests/anyui_modal.rs -o build/anyui-modal && build/anyui-modal`.
For a full guest check, build the UEFI image and run `python3 tests/graphics/dialogs.py`
on a KVM host with Pillow and QEMU. The test uses an offline snapshot and
records the Notepad open, save and popup interactions in
`build/diagnose/dialogs`.

---

## Icon System

Load and display icons from files, system icon packs, or raw data.

### IconType

```rust
pub enum IconType {
    Filled,
    Outline,
}
```

### Icon

```rust
pub struct Icon {
    pub pixels: Vec<u32>,   // ARGB pixel buffer
    pub width: u32,
    pub height: u32,
}

// System SVG icons from ico.pak (6000+ Tabler Icons, cached)
Icon::system(name: &str, icon_type: IconType, color: u32, size: u32) -> Option<Self>

// Control icons (from /System/media/icons/controls/, .png then .ico fallback)
Icon::control(name: &str, size: u32) -> Option<Self>

// From file types (loads from /System/media/icons/ via mimetypes.conf)
Icon::for_filetype(ext: &str) -> Option<Self>
Icon::for_filetype_sized(ext: &str, size: u32) -> Option<Self>

// From applications (loads from /System/media/icons/apps/)
Icon::for_application(name: &str) -> Option<Self>
Icon::for_application_sized(name: &str, size: u32) -> Option<Self>

// From files
Icon::load(path: &str, preferred_size: u32) -> Option<Self>
Icon::load_scaled(path: &str, size: u32) -> Option<Self>  // exactly size x size
Icon::overlay(&mut self, above: &Icon)  // e.g. a status badge
Icon::from_ico_bytes(data: &[u8], preferred_size: u32) -> Option<Self>
Icon::from_bytes(data: &[u8]) -> Option<Self>

// Manipulation
fn recolor(&mut self, color: u32)        // Recolor all non-transparent pixels (preserves alpha)

// Convert to ImageView
fn into_image_view(self, display_w: u32, display_h: u32) -> ImageView
fn apply_to(&self, image_view: &ImageView)
```

`Icon::system()` uses a built-in render cache (128 entries) so repeated calls with the same name/color/size are instant.

---

## Events Reference

### Event Structs

| Struct | Fields | Used by |
|--------|--------|---------|
| `ClickEvent` | `id: u32` | Button, IconButton, Tag, Canvas, TreeView |
| `TextChangedEvent` | `id: u32` + `.text() -> String` | TextField, SearchField, TextArea, TextEditor, AutoCompleteTextField |
| `SubmitEvent` | `id: u32` | TextField, SearchField, AutoCompleteTextField (Enter key) |
| `SelectionChangedEvent` | `id: u32, index: u32` | DataGrid, TreeView, TabBar, SegmentedControl, Sidebar, ContextMenu, DropDown |
| `CheckedChangedEvent` | `id: u32, checked: bool` | Toggle, Checkbox, RadioButton, Expander |
| `ValueChangedEvent` | `id: u32, value: u32` | Slider, Stepper, SplitView |
| `ScrollChangedEvent` | `id: u32, offset: u32` | ScrollView |
| `EventArgs` | `id: u32` | Window (close, resize) |
| `ColorSelectedEvent` | `id: u32, color: u32` | ColorWell |
| `KeyEvent` | `keycode: u32, char_code: u32, modifiers: u32` | Window (on_key_down, on_key_up), TextEditor (on_key_down) |
| `MenuItemEvent` | `item_id: u32` | MenuBar (on_item) |

### KeyEvent

```rust
pub struct KeyEvent {
    pub keycode: u32,        // KEY_* constants or ASCII
    pub char_code: u32,      // Unicode codepoint, 0 for non-printable
    pub modifiers: u32,      // MOD_SHIFT | MOD_CTRL | MOD_ALT
}

impl KeyEvent {
    fn shift(&self) -> bool
    fn ctrl(&self) -> bool
    fn alt(&self) -> bool
}
```

### Standalone Key Functions

```rust
fn get_key_info() -> KeyEvent       // Get key info for current event
fn get_modifiers() -> u32           // Get current modifier state
```

### Event Registration Pattern

```rust
button.on_click(|e: &ClickEvent| {
    // e.id = the button's control ID
});

slider.on_value_changed(|e: &ValueChangedEvent| {
    // e.value = new value (0-100)
});

text_field.on_text_changed(|e: &TextChangedEvent| {
    let text = e.text();  // Queries current content (up to 512 bytes)
});
```

---

## Layout System

### Docking

Controls are laid out in the order added. Each docked control claims its edge; remaining space goes to the next.

```
Window (800x600)
  1. Toolbar   DOCK_TOP    -> claims top 36px strip
  2. Sidebar   DOCK_LEFT   -> claims left 200px of remainder
  3. Status    DOCK_BOTTOM -> claims bottom 24px of remainder
  4. Content   DOCK_FILL   -> fills everything left
```

**Key rule:** Add DOCK_FILL controls last. For multiple DOCK_BOTTOM controls, the first added is at the very bottom.

### Example Layout

```rust
// Toolbar at top
toolbar.set_dock(DOCK_TOP);
toolbar.set_size(800, 36);
win.add(&toolbar);

// Status bar at bottom
status_bar.set_dock(DOCK_BOTTOM);
status_bar.set_size(800, 24);
win.add(&status_bar);

// Content fills remaining space
content.set_dock(DOCK_FILL);
win.add(&content);
```

### Absolute Positioning

Controls with `DOCK_NONE` (default) use manual positioning:

```rust
label.set_position(20, 50);
label.set_size(100, 24);
```

---

## Timer API

Periodic callbacks on the UI thread.

```rust
fn set_timer(interval_ms: u32, f: impl FnMut() + 'static) -> u32
fn kill_timer(timer_id: u32)
```

Example:

```rust
let id = anyui::set_timer(1000, || {
    // runs every second on the UI thread
});
anyui::kill_timer(id);
```

---

## Marshal API

Thread-safe UI access from worker threads. All operations execute asynchronously on the UI thread.

```rust
fn marshal_set_text(id: u32, text: &str)
fn marshal_set_color(id: u32, color: u32)
fn marshal_set_state(id: u32, value: u32)
fn marshal_set_visible(id: u32, visible: bool)
fn marshal_set_position(id: u32, x: i32, y: i32)
fn marshal_set_size(id: u32, w: u32, h: u32)
fn marshal_dispatch(cb: extern "C" fn(u64), userdata: u64)
```

---

## Clipboard API

System clipboard access for copy/paste between applications.

```rust
fn clipboard_set(text: &str)                // Copy text to clipboard
fn clipboard_set_bytes(data: &[u8])         // Copy raw bytes to clipboard
fn clipboard_get(buf: &mut [u8]) -> u32     // Read clipboard; returns bytes read (0 if empty)
fn clipboard_set_secret(text: &[u8])        // Copy a password: clipboard histories leave it out
fn clipboard_get_marked(buf: &mut [u8]) -> (u32, bool) // Like clipboard_get, and whether the text must not be kept
fn clipboard_sequence() -> Option<u32>
fn clipboard_set_uri_list(data: &[u8]) -> bool
fn clipboard_uri_list() -> Option<Vec<u8>>
```

File lists use format 1. Use `libdesktop::uri_list` to encode absolute local
paths with percent escapes and CRLF line endings. The entire list must fit
in 65,536 bytes. The setter reports submission only. The getter returns
`None` for text, confidential text, an empty clipboard or an unavailable API.
The sequence changes even when the new content is identical. A missing
sequence cannot establish ownership of an earlier local operation.

Example:

```rust
anyui::clipboard_set("Hello");
let mut buf = [0u8; 4096];
let len = anyui::clipboard_get(&mut buf);
let text = core::str::from_utf8(&buf[..len as usize]).unwrap_or("");
```

---

## Theme API

Color theming support with dark/light mode.

```rust
// Global theme switching
fn set_theme(light: bool)                   // Switch to light (true) or dark (false) theme
fn get_theme() -> u32                       // Get current theme ID

// Theme module
pub mod theme {
    fn colors() -> &'static ThemeColors     // Get current theme colors (zero-cost pointer read)
    fn set_theme(light: bool)               // Switch theme
    fn is_light() -> bool                   // Check if light mode is active
    fn apply_accent_style(dark_accent: u32, dark_hover: u32, light_accent: u32, light_hover: u32)
                                            // Override accent colors in both palettes

    // Color utilities
    fn darken(color: u32, amount: u32) -> u32    // Darken ARGB color (amount: 0-255)
    fn lighten(color: u32, amount: u32) -> u32   // Lighten ARGB color (amount: 0-255)
    fn with_alpha(color: u32, alpha: u32) -> u32 // Set alpha on ARGB color
}
```

### ThemeColors

```rust
pub struct ThemeColors {
    pub window_bg: u32,           // Main window background
    pub text: u32,                // Default text
    pub text_secondary: u32,      // Secondary/muted text
    pub text_disabled: u32,       // Disabled control text
    pub accent: u32,              // Accent / primary action color
    pub accent_hover: u32,        // Accent hover state
    pub destructive: u32,         // Destructive action color (red)
    pub success: u32,             // Success indicator (green)
    pub warning: u32,             // Warning indicator (yellow)
    pub control_bg: u32,          // Button/control background
    pub control_hover: u32,       // Control hover state
    pub control_pressed: u32,     // Control pressed state
    pub input_bg: u32,            // Text input background
    pub input_border: u32,        // Text input border
    pub input_focus: u32,         // Focused input border
    pub separator: u32,           // Divider/separator color
    pub selection: u32,           // Text selection background
    pub sidebar_bg: u32,          // Sidebar background
    pub card_bg: u32,             // Card background
    pub card_border: u32,         // Card border
    pub badge_red: u32,           // Badge color
    pub toggle_on: u32,           // Toggle on-state
    pub toggle_off: u32,          // Toggle off-state
    pub toggle_thumb: u32,        // Toggle thumb color
    pub scrollbar: u32,           // Scrollbar thumb
    pub scrollbar_track: u32,     // Scrollbar track
    pub check_mark: u32,          // Checkbox/radio checkmark
    pub toolbar_bg: u32,          // Toolbar background
    pub tab_inactive_bg: u32,     // Inactive tab background
    pub tab_hover_bg: u32,        // Tab hover state
    pub tab_border_active: u32,   // Active tab bottom border
    pub editor_bg: u32,           // Text editor background
    pub editor_line_hl: u32,      // Editor current line highlight
    pub editor_selection: u32,    // Editor text selection
    pub alt_row_bg: u32,          // Alternating row background
    pub placeholder_bg: u32,      // Placeholder/loading background
}
```

---

## Window Management

Functions for programmatic window control beyond what the Window struct provides:

```rust
fn minimize_window(win_id: u32)                  // Minimize a window (hide off-screen)
fn move_window(win_id: u32, x: i32, y: i32)     // Move a window to screen position
fn resize_window(win_id: u32, w: u32, h: u32)   // Resize window (SHM + control tree)
fn destroy_window(win_id: u32)                   // Destroy a window and all children
```

These are also available as methods on `Window` (see [Window](#window)).

---

### Dock progress

Publish from the thread that owns the visible window. The Dock keeps the icon
unchanged and draws the most recently updated active task. A task ID belongs
to its owner. Use ID zero for a single application-wide job.

```rust
use libanyui_client::dock::{set_progress, Progress};

let task = 0;
set_progress(task, Progress::Busy);
set_progress(task, Progress::Normal(660));
set_progress(task, Progress::Paused(660));
set_progress(task, Progress::Hidden);
```

Measured states accept thousandths from 0 to 1000, including
`Progress::Error(value)`. Clear a job on completion or cancellation to reveal
the previous job. The Dock drops the owner's jobs when its last window closes.
The boolean return value reports acceptance by the event bus. It does not
confirm delivery or display. Native hosts can use `anyos_std::dock` directly.

---

## Fullscreen API

Direct framebuffer access for fullscreen applications (games, video players).

```rust
// On Window:
fn set_fullscreen_capable(&self, auto_enter: bool)   // Mark window as fullscreen-capable
fn on_fullscreen_enter(&self, f: impl FnMut(&EventArgs) + 'static)
fn on_fullscreen_exit(&self, f: impl FnMut(&EventArgs) + 'static)

// Standalone:
fn get_fullscreen_info() -> Option<FullscreenInfo>   // Get FB pointer and dimensions
fn flush_display(x: u32, y: u32, w: u32, h: u32)    // Flush dirty region after direct FB writes
```

### FullscreenInfo

```rust
pub struct FullscreenInfo {
    pub width: u32,     // Screen width in pixels
    pub height: u32,    // Screen height in pixels
    pub stride: u32,    // Pixels per row (may differ from width)
    pub fb_ptr: u32,    // Direct framebuffer pointer (0 if SHM compositing mode)
}
```

When `fb_ptr != 0`, the app can write ARGB pixels directly to GPU VRAM at that address. After writing, call `flush_display()` to tell the GPU to update the screen region. Without `flush_display()`, changes may not be visible on virtualized displays (e.g. SVGA).

---

## Modal Dialogs

```rust
// On Window:
fn set_modal(&self, owner: &Window)      // Make this a modal child of owner
// The modal relationship is automatically cleared when the modal window is destroyed.

// Standalone (advanced):
fn set_modal(modal_id: u32, owner_id: u32)    // Set modal relationship by control IDs
fn clear_modal(modal_id: u32)                  // Clear modal relationship
```

The modal window blocks input to the owner and stays on top until destroyed.

---

## Display & Scaling

System-wide display settings accessible via the `theme` module:

```rust
pub mod theme {
    fn set_font_smoothing(mode: u32)     // 0=none, 1=greyscale AA, 2=subpixel LCD
    fn get_font_smoothing() -> u32

    fn set_scale_factor(percent: u32)    // 100-300 in 25% steps (100=1x, 200=2x)
    fn get_scale_factor() -> u32
}
```

Changes are sent to the compositor via IPC, persisted to `compositor.conf`, and picked up by all running apps immediately.

```rust
// On Window:
fn set_cursor_visible(&self, visible: bool)   // Hide/show mouse cursor for this window
```

---

## Text Measurement

Measure text dimensions using the font engine (useful for layout calculations):

```rust
fn measure_text(text: &str, font_id: u16, font_size: u16) -> (u32, u32)
// Returns (width, height) in pixels
// font_id: 0 = normal, 1 = bold
```

---

## Window Lifecycle

Callbacks for monitoring window open/close events across all applications (used by the compositor/dock):

```rust
fn on_window_opened(f: impl FnMut(u32) + 'static)   // Callback receives app task ID
fn on_window_closed(f: impl FnMut(u32) + 'static)   // Callback receives app task ID
fn focus_by_tid(tid: u32)                             // Bring a window to front by task ID
fn get_compositor_channel() -> u32                    // Get raw compositor IPC channel ID
```

---

## Key Constants

### Keyboard Keys (KEY_*)

```rust
KEY_ENTER = 0x0D, KEY_ESCAPE = 0x1B, KEY_TAB = 0x09, KEY_BACKSPACE = 0x08,
KEY_DELETE = 0x7F, KEY_SPACE = 0x20,

KEY_UP = 0x80, KEY_DOWN = 0x81, KEY_LEFT = 0x82, KEY_RIGHT = 0x83,
KEY_HOME = 0x84, KEY_END = 0x85, KEY_PAGE_UP = 0x86, KEY_PAGE_DOWN = 0x87,

KEY_F1 = 0x90, KEY_F2 = 0x91, KEY_F3 = 0x92, KEY_F4 = 0x93,
KEY_F5 = 0x94, KEY_F6 = 0x95, KEY_F7 = 0x96, KEY_F8 = 0x97,
KEY_F9 = 0x98, KEY_F10 = 0x99, KEY_F11 = 0x9A, KEY_F12 = 0x9B,

KEY_INSERT = 0x9C
```

### Modifier Keys (MOD_*)

```rust
MOD_SHIFT = 0x01
MOD_CTRL  = 0x02
MOD_ALT   = 0x04
```

Use with `KeyEvent.modifiers` or `get_modifiers()`:

```rust
win.on_key_down(|e| {
    if e.ctrl() && e.keycode == b'S' as u32 {
        save_file();
    }
});
```

---

## Utilities

```rust
fn set_blur_behind(window: &impl Widget, radius: u32)     // Frosted glass (0=disable)
fn screen_size() -> (u32, u32)                             // Display dimensions (logical pixels)
fn work_area() -> (u32, u32, u32, u32)                   // x, y, width, height in logical pixels
// work_area() excludes the menu bar and dock on the primary display when
// visible. Older compositors return the full logical display rectangle.
fn show_notification(title: &str, message: &str, icon: Option<&[u32; 256]>, timeout_ms: u32)
                                                           // title max 64 bytes, message max 128 bytes, 0=default 5s
```

To act on a click, keep a `Notifications` value in the UI thread. Only a click on
the banner counts, not closing it or letting it run out.

```rust
let mut notes = anyui::Notifications::new();
let number = notes.show("Backup", "Finished", None, 0);
// In a timer or the main loop:
if notes.clicked() == Some(number) { /* open the window */ }
```

---

## Syntax Highlighting

TextEditor uses `.syn` files:

```
keywords=if,else,while,for,fn,let,mut,return,...
types=u8,u16,u32,u64,bool,String,Vec,...
builtins=println,print,format,panic,...
line_comment=//
block_comment_start=/*
block_comment_end=*/
string_delimiters="
char_delimiter='
keyword_color=0xFFFF6B6B
type_color=0xFF4ECDC4
builtin_color=0xFFDCDCAA
string_color=0xFFE2B93D
comment_color=0xFF6A737D
number_color=0xFF9B59B6
operator_color=0xFF56B6C2
```

Place syntax files in `/System/syntax/` for system-wide access.

---

## Frame Pacing & VSync

The anyui event loop implements automatic VSync-driven frame pacing:

1. **Present + track**: Rendering sets `frame_presented` flag
2. **Back-pressure**: Pending frames skip re-rendering
3. **ACK receipt**: `EVT_FRAME_ACK` (0x300B) clears flag, allowing next frame
4. **Safety timeout**: 64ms fallback if ACK is lost

| State | Sleep | Description |
|-------|-------|-------------|
| Frame pending | 2ms | Fast polling for ACK |
| Idle | 16ms | Low CPU when nothing happens |

End-to-end latency: **4-9ms** (vs 18-53ms with fixed timer).

---

## Quick Reference: Controls Overview

| Kind | Control | Type | Description |
|------|---------|------|-------------|
| 0 | Window | Container | Top-level window |
| 1 | View | Container | Generic container |
| 2 | Label | Leaf | Text label |
| 3 | Button | Leaf | Clickable button |
| 4 | TextField | Leaf | Single-line text input |
| 5 | Toggle | Leaf | On/off switch |
| 6 | Checkbox | Leaf | Checkbox with label |
| 7 | Slider | Leaf | Value slider (0-100) |
| 8 | RadioButton | Leaf | Radio button |
| 9 | ProgressBar | Leaf | Progress indicator |
| 10 | Stepper | Leaf | Increment/decrement |
| 11 | SegmentedControl | Leaf | Segment selection |
| 12 | TableView | Container | Simple table |
| 13 | ScrollView | Container | Scrollable container |
| 14 | Sidebar | Container | Navigation sidebar |
| 15 | NavigationBar | Container | Top navigation bar |
| 16 | TabBar | Container | Tab selection |
| 17 | Toolbar | Container | Horizontal toolbar |
| 18 | Card | Container | Rounded card |
| 19 | GroupBox | Container | Titled group |
| 20 | SplitView | Container | Split pane |
| 21 | Divider | Leaf | Separator line |
| 22 | Alert | Container | Alert banner |
| 23 | ContextMenu | Container | Popup menu |
| 24 | Tooltip | Container | Tooltip popup |
| 25 | ImageView | Leaf | Image display |
| 26 | StatusIndicator | Leaf | Status symbol with text |
| 27 | ColorWell | Leaf | Color picker |
| 28 | SearchField | Leaf | Search input |
| 29 | TextArea | Leaf | Multi-line text |
| 30 | IconButton | Leaf | Icon button |
| 31 | Badge | Leaf | Notification badge |
| 32 | Tag | Leaf | Tag/chip |
| 33 | StackPanel | Container | Stack layout |
| 34 | FlowPanel | Container | Flow layout |
| 35 | TableLayout | Container | Grid layout |
| 36 | Canvas | Leaf | Pixel drawing surface |
| 37 | Expander | Container | Collapsible section |
| 38 | DataGrid | Leaf | Data grid/spreadsheet |
| 39 | TextEditor | Leaf | Code editor |
| 40 | TreeView | Leaf | Hierarchical tree |
| 41 | RadioGroup | Container | Radio button group |
| 42 | DropDown | Leaf | Drop-down selection list |
| 43 | AutoCompleteTextField | Leaf | Text input with autocomplete |
| 52 | Timeline | Leaf | Bars in rows along a time axis |

---

## Quick Reference: Event Mapping

| Control | Events |
|---------|--------|
| Button | `on_click` |
| TextField | `on_text_changed`, `on_submit` |
| TextArea | `on_text_changed` |
| Toggle | `on_checked_changed` |
| Checkbox | `on_checked_changed` |
| RadioButton | `on_checked_changed` |
| Slider | `on_value_changed` |
| Stepper | `on_value_changed` |
| SegmentedControl | `on_active_changed` |
| Timeline | `on_shown_changed`, `on_pointed`, `on_selected` |
| IconButton | `on_click` |
| Tag | `on_click` |
| Canvas | `on_click`, `on_mouse_down`, `on_mouse_up`, `on_mouse_move`, `on_wheel`, `on_draw` |
| DataGrid | `on_selection_changed`, `on_submit` |
| TextEditor | `on_text_changed`, `on_key_down` |
| TreeView | `on_selection_changed`, `on_node_clicked`, `on_enter` |
| SearchField | `on_text_changed`, `on_submit` |
| ColorWell | `on_color_selected` |
| ImageButton | `on_click` |
| DropDown | `on_selection_changed` |
| AutoCompleteTextField | `on_text_changed`, `on_submit` |
| Window | `on_close`, `on_resize`, `on_click`, `on_key_down`, `on_key_up`, `on_fullscreen_enter`, `on_fullscreen_exit` |
| SplitView | `on_split_changed` |
| ScrollView | `on_scroll` |
| Sidebar | `on_selection_changed` |
| TabBar | `on_active_changed`, `on_tab_close`, `on_double_click` |
| ContextMenu | `on_item_click` |
| TableView | `on_selection_changed` |
| Expander | `on_toggled` |
| TrayIcon | `on_click` |
| MenuBar | `on_item` |

## Drag & Drop

anyui ships a built-in drag-and-drop framework that works **within a window**
(reorderable lists, tab-reorder, etc.) and **across windows / processes**
(drag a file from a files manager into an editor, drag mail into a folder,
etc.). Both flows use the same controls and callbacks — the framework
transparently routes through the compositor when the cursor crosses window
boundaries.

### Roles

| Role | Setup | Receives |
|------|-------|----------|
| **Source** | `set_draggable(true)` | `EVENT_DRAG_START`, `EVENT_DRAG_END` |
| **Target** | `set_drop_target(true)` + (optional) `set_drop_formats(mask)` | `EVENT_DRAG_ENTER`, `EVENT_DRAG`, `EVENT_DRAG_LEAVE`, `EVENT_DROP` |

A control can be both source and target (used by reorder lists).

### Payload formats

```rust
DND_FORMAT_TEXT      // UTF-8 plain text
DND_FORMAT_URI_LIST  // Newline-separated file:// URIs
DND_FORMAT_FILES     // NUL-separated absolute paths
DND_FORMAT_CUSTOM    // App-defined start (use offsets for subtypes)
DND_FORMAT_ACCEPT_ANY // Sentinel mask: target accepts any non-zero format
```

Build a per-target acceptance mask with `dnd_format_mask(fmt)` (OR several
together for multiple formats), or pass `DND_FORMAT_ACCEPT_ANY`.

### Effects

```rust
DND_EFFECT_COPY  // 1
DND_EFFECT_MOVE  // 2
DND_EFFECT_LINK  // 4
DND_EFFECT_ALL   // COPY | MOVE | LINK
```

The framework intersects source-allowed effects, target-requested effects,
and current modifiers (Ctrl=Copy, Shift=Move, Ctrl+Shift=Link) to pick a
single negotiated effect. Targets read the negotiated effect via
`drag_effect()`.

### Source flow (DRAG_START)

```rust
let card = ui::Card::new();
card.set_draggable(true);
card.on_drag_start(move |_| {
    // Install the payload — also announces the drag to the compositor
    // so the cursor can cross window boundaries.
    ui::drag_set_payload(
        ui::DND_FORMAT_CUSTOM,
        b"my opaque blob",
        ui::DND_EFFECT_MOVE,
    );
});
card.on_drag_end(|_| {
    // Drag finished — completed or cancelled. Optional cleanup.
});
```

Convenience helpers for common formats:

```rust
ui::drag_set_text("hello world");
ui::drag_set_files(&["/home/strati/a.txt", "/home/strati/b.png"],
                   ui::DND_EFFECT_COPY);
```

A control that decides itself when a movement becomes a drag calls
`ui::drag_begin(&control)` while the button is down and installs the payload right
afterwards. It gets `EVENT_DRAG_END` but no mouse-up.

### Target flow (DRAG_ENTER → DRAG → DROP)

```rust
let sink = ui::Label::new("Drop here");
sink.set_drop_target(true);
sink.set_drop_formats(ui::dnd_format_mask(ui::DND_FORMAT_FILES));

sink.on_drag_enter(|_| {
    ui::drag_accept(ui::DND_EFFECT_COPY);
});
sink.on_drop(|_| {
    let paths = ui::drag_get_files();
    for p in &paths { /* open / import / etc. */ }
});
```

Acceptance is **persistent across pointer moves** as long as the modifiers
don't change. Modifier-aware targets (e.g. Copy vs. Move based on Ctrl)
should also handle `EVENT_DRAG` to re-call `drag_accept` with the new
effect:

```rust
sink.on_event_raw(ui::EVENT_DRAG, |_id, _ev, _ud| {
    ui::drag_accept(ui::DND_EFFECT_ALL); // framework picks based on mods
}, 0);
```

### Cross-window behaviour

When the cursor leaves the source's window, the compositor routes
`EVENT_DRAG_ENTER` / `EVENT_DRAG` / `EVENT_DRAG_LEAVE` / `EVENT_DROP` to
whichever window is under the cursor — including windows of other
processes. Apps don't need any extra code: source registers a payload,
target registers a drop handler, the rest is automatic.

The payload is passed via a small SHM region allocated by the source
(64 KiB cap), mapped read-only by the target during DRAG_ENTER, and
released after DRAG_END. Target apps can read it via the standard
`drag_get_payload`, `drag_get_text`, `drag_get_files` helpers.

### Cancel paths

- **ESC** during a drag cancels it (no DROP fires; `EVENT_DRAG_END` fires
  with `completed=0`).
- **Source window closes** → drag is cancelled, target sees `EVENT_DRAG_LEAVE`.
- **Source process exits** → same.
- **No matching target under cursor on release** → source sees DRAG_END,
  target sees nothing.

### Auto-scroll during drag

Containers can opt in to dragging-near-edge auto-scroll by overriding
`is_drag_autoscroll_target()` and `drag_autoscroll(dx, dy)`. The framework
walks up the ancestor chain from the current target to find the nearest
opt-in container and applies the scroll delta automatically.

### API surface

| Function | Side | Use |
|---|---|---|
| `set_draggable(bool)` | Source | Mark a control as a drag source |
| `set_drop_target(bool)` | Target | Mark a control as a drop target |
| `set_drop_formats(mask)` | Target | Restrict accepted formats |
| `drag_set_payload(fmt, bytes, effects)` | Source | Install payload (in DRAG_START) |
| `drag_set_text(s)`, `drag_set_files(&[...])` | Source | Convenience helpers |
| `drag_set_image(pixels, w, h, hot_x, hot_y) -> bool` | Source | Attach a ghost image that follows the cursor (after `drag_set_payload`) |
| `drag_get_payload() -> (bytes, fmt)` | Target | Read payload (in DRAG_ENTER/DROP) |
| `drag_get_text()`, `drag_get_files()` | Target | Convenience helpers |
| `drag_accept(effects) -> negotiated` | Target | Accept (in DRAG_ENTER / DRAG) |
| `drag_reject()` | Target | Reject explicitly |
| `drag_effect() -> u32` | Either | Currently negotiated effect |
| `drag_format() -> u32` | Either | Current payload format |
| `drag_is_active() -> bool` | Either | Drag in progress? |

### Cursor feedback

While a cross-window drag is active, the compositor renders different
cursor shapes based on the current target acceptance:

| Cursor | When |
|---|---|
| `Move` (open four-arrow) | Hovering over a target that accepted with `MOVE` |
| `DragCopy` (arrow + small `+`) | Negotiated `COPY` (e.g. Ctrl held) |
| `DragLink` (arrow + small chain) | Negotiated `LINK` (Ctrl+Shift held) |
| `DragNoDrop` (arrow + slash circle) | Cursor over no target, or target rejected |

Apps don't have to do anything — `EVT_DRAG_FEEDBACK` from the compositor
drives the cursor. Targets just need to call `drag_accept` with the right
effect bits and the user sees the appropriate cursor.

### Drag images (ghosts)

A drag-image is an optional semi-transparent picture that follows the
cursor while the drag is active. Useful to show "what is being dragged"
across window boundaries, especially when the source was a small clickable
target (e.g. a list row, a tab, a thumbnail).

```rust
on_drag_start(|_| {
    drag_set_payload(DND_FORMAT_FILES, &payload, DND_EFFECT_COPY);
    // 200×30 ARGB8888 ghost, anchored at the centre.
    let pixels: Vec<u32> = build_thumbnail();
    drag_set_image(&pixels, 200, 30, 100, 15);
});
```

Constraints: maximum size is 1024 × 1024. Pixels are ARGB8888, top-left
origin. The compositor maps the SHM read-only and blends it under the
cursor each compose pass; the framework releases the SHM on `EVT_DRAG_END`.

### Pitfalls

- `drag_set_payload` MUST be called in `on_drag_start`, not earlier — the
  drag session doesn't exist before then.
- Drop targets must call `drag_accept` from `on_drag_enter` (and re-call
  from `EVENT_DRAG` if modifier-aware), otherwise DROP is silently dropped.
- A target's `set_drop_formats` mask defaults to `DND_FORMAT_ACCEPT_ANY`
  if not set after `set_drop_target(true)`.
- Cards/Labels are non-interactive by default, so `set_draggable(true)` /
  `set_drop_target(true)` is what makes them participate in hit-testing
  for drag purposes.
