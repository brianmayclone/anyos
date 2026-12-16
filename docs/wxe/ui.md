# WXE Win32 UI

The x86-64 loader accepts GUI subsystem PE files. Run `wxe init` on a
disposable guest to generate the PE DLLs. The [compatibility harness](../../tests/compat/run.py)
builds a PE dialog and [Mosaic](../../examples/compat/mosaic/README.md) with
LLVM and runs both programs from the guest terminal.

## Implemented paths

* `MessageBoxA` and `MessageBoxW` start a native `wxeui` dialog and wait
  for its Win32 button ID. The guest test checks Yes and Cancel with Enter
  and Escape. The helper accepts button groups 0 through 6.
* A registered window procedure and a single top-level window belong to
  one WXE process. The Windows UI thread calls the generated USER32 exports.
  The kernel stores the procedure address. The dispatch thunk invokes the
  procedure in user mode with the Windows x64 calling convention.
* The native host opens a compositor window and publishes paint, keyboard,
  pointer and close events in a bounded queue. The guest consumes them via
  `GetMessage`. The two sides share the layout in `libs/libwxeui`.
* The window DC accepts a full 32-bit BI_RGB image via `SetDIBitsToDevice`.
  Both top-down and bottom-up rows are handled. The producer waits for the
  host to acknowledge the previous frame before writing the next one.
  Each dimension is bounded to 4096 pixels. Window and dialog launch
  arguments must fit in the 255-byte native argument string.

* Multiple class registrations, `WM_CREATE`, UTF-16 resource strings,
  keyboard translation and a subset of child control messages support
  the [external Win32 desktop tests](../../tests/compat/windows_apps.md).
  They exercise two-line plain-text editing and basic calculator input.
  With `--documents`, each editor opens a staged text file, saves through
  its own Ctrl+S accelerator and reloads the file in another process.
  Native `hexdump` verifies the saved bytes, including truncation after
  replacing the contents with a shorter string. With `--wide-documents`,
  a separate Win64 probe verifies all bytes of a 600-line UTF-16LE text
  before and after each editor's Ctrl+S command.
  The WXE host registers `Window::on_close_request`. This keeps the owner
  and its controls alive during [WM_CLOSE](https://learn.microsoft.com/en-us/windows/win32/winmsg/wm-close).
  An owned message box runs inside this host as a modal child. A standalone
  message box still gets a separate native process. The application decides
  when to call DestroyWindow or PostQuitMessage. Both Wine editors can
  cancel the close or save through the prompt. RichEdit lacks formatted
  text. When EDIT or RichEdit cannot accept the complete replacement,
  the host keeps the previous text, marks that control read-only and
  warns in the window title. Ctrl+S then displays a warning before the
  application receives the key. A successful replacement or destruction
  clears the warning for that control. This protects the shortcut only.
  Direct writes and autosave remain possible, so use test files.

## Display scaling

Run `wxe init` after upgrading to regenerate USER32, GDI32 and wxegdi.
By default WXE exposes a logical 96 DPI desktop. System-aware programs
render directly in physical pixels, with coordinate conversion for the
native window, child controls and pointer events. A system-aware program
keeps its initial scale until restart.

WXE recognizes `SetProcessDPIAware` and the unaware and system-aware
contexts of `SetProcessDpiAwarenessContext` before window creation.
Embedded executable manifests (RT_MANIFEST 1, up to 32 KiB) can select
these modes with `dpiAware` or `dpiAwareness`. The modern ordered list
takes priority when it contains a supported mode. Per-monitor contexts
and WM_DPICHANGED remain unsupported.

`GetDpiForSystem`, `GetDpiForWindow`, `IsProcessDPIAware`, `GetSystemMetrics`,
`GetSystemMetricsForDpi` and `GetDeviceCaps` share this policy. For example,
at 3840×2160 with 200% scaling an unaware process sees 1920×1080 at
96 DPI, while a system-aware process sees 3840×2160 at 192 DPI.
The [guest tests](../../tests/compat/README.md#dpi) check both paths.

## User-mode software GDI

The WXE build uses Clang and lld-link to produce a freestanding x64
`wxegdi.dll` with its own exports and import libraries. The generated
USER32, GDI32 and MSIMG32 exports forward into this DLL. Run `wxe init`
after a WXE upgrade to refresh the copies on the guest disk.

The UI thread owns 128 memory DC slots, 1,024 object slots including
stock objects, and a shared limit of 64 million pixels across selected
and unselected bitmaps. Generation-tagged handles reject stale references.
Selecting a bitmap into two DCs and deleting selected objects fail.
BI_RGB GetDIBits and SetDIBits support 24/32-bit rows of matching size.
CreateDIBSection exposes 32-bit memory directly to the PE process.
BitBlt supports SRCCOPY including overlapping regions. StretchBlt
uses nearest-neighbor sampling. AlphaBlend supports constant and
premultiplied source alpha. The bitmap font currently covers ASCII.

InvalidateRect coalesces into one low-priority WM_PAINT for the full
client area. BeginPaint, EndPaint and ReleaseDC share one window
buffer. GdiFlush submits dirty window pixels through SetDIBitsToDevice.
For oversized resizable windows using default placement, WXE caps
the initial canvas to the screen width and reserves 144 logical
pixels for native chrome. The host still uses a fixed-size canvas.
Screen coordinates currently use a virtual window origin of (0,0).

Import resolution alone does not demonstrate a working API. Multiple
top-level windows, general controls, full GDI raster operations,
OpenGL and complex application frameworks remain outside this tested
subset. The tables below describe the intended extended API.

## Planned handle model

The UI backend needs a WXE handle table separate from POSIX fds and LXE state.
That table owns the conversion between Win32 handles and libanyui control IDs:

| Handle kind | Backing object |
| --- | --- |
| `HWND` | WXE window/control object wrapping a libanyui window or control ID |
| `HDC` | paint/session context wrapping a libanyui Canvas or memory surface |
| `HBRUSH`, `HPEN`, `HFONT` | small WXE-owned GDI objects |
| `HMENU`, `HICON`, `HCURSOR` | explicit stubs first, real resources later |

Pseudo handles such as the desktop window must be stable inside a process and
must never collide with fd-backed NT handles.

## Planned libanyui mapping

The mapping must stay centralized in the WXE UI backend. `user32.dll` and
`gdi32.dll` call Win32-shaped routines; those routines translate arguments,
own last-error behavior and then invoke libanyui primitives.

| Win32 family | WXE backend route | libanyui primitive |
| --- | --- | --- |
| `MessageBoxA/W` | `anyui:dialog:message-box-*` | `anyui_message_box` |
| top-level `CreateWindowExA/W` | `anyui:window:create-*` | `anyui_create_window` |
| child controls | `anyui:control:create` | `anyui_create_control`, `anyui_add_child` |
| show/update/destroy | `anyui:window:*` | `anyui_set_visible`, `anyui_flush_display`, `anyui_destroy_window` |
| event pumping | `anyui:message:*` | `anyui_run_once`, `anyui_on_event` |
| window DC drawing | `anyui:gdi:*` | Canvas-backed HDC over `anyui_canvas_*` |
| text output | `anyui:gdi:text:*` | `anyui_canvas_draw_text` |
| text metrics | `anyui:gdi:text:extent-*` | `anyui_measure_text` |
| fills/rectangles | `anyui:gdi:shape:*`, `anyui:gdi:blit:pat` | `anyui_canvas_fill_rect`, `anyui_canvas_draw_rect` |
| buffer blits | `anyui:gdi:blit:bit` | WXE memory DC copy plus `anyui_canvas_copy_from` |

Window-class registration, stock GDI objects, default window procedures,
timers, `PostMessage` and `SendMessage` remain WXE-owned state machines. They
must not be pushed into libanyui, because their observable behavior is Win32
compatibility policy.

## Message Pump

The first GUI-capable milestone needs a per-thread message queue:

- `PostMessageA/W`, `SendMessageA/W`
- `GetMessageA/W`, `PeekMessageA/W`
- `TranslateMessage`
- `DispatchMessageA/W`
- `PostQuitMessage`
- timer messages from `SetTimer` / `KillTimer`

The queue should live in the WXE backend, because it combines Windows message
semantics with libanyui event delivery. It must not be bolted onto LXE signals
or native anyOS process state. `GetMessage` and `PeekMessage` drain the WXE
queue; when it is empty, the backend calls `anyui_run_once` to collect pending
libanyui/compositor events and translate them into WM_* messages.

## Additional GDI work

GDI starts with a software-backed subset:

- selected pen/brush/font state per HDC
- window HDCs backed by libanyui Canvas controls
- memory HDCs backed by WXE-owned software surfaces until selected into a window
- `TextOutA/W` through `anyui_canvas_draw_text`
- `GetTextExtentPoint32A/W` through `anyui_measure_text`
- `Rectangle`, `PatBlt` and initial `BitBlt` through libanyui Canvas operations
- invalidation from GDI writes via `anyui_flush_display`

Advanced GDI, DWM composition, OpenGL/WGL, printer DCs and device-dependent
bitmap formats are later milestones.
