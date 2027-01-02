# WXE Win32 UI

The x86-64 loader accepts GUI subsystem PE files. Run `wxe init` on a
disposable guest to generate the PE DLLs. The [compatibility harness](../../tests/compat/run.py)
builds a PE dialog and [Mosaic](../../examples/compat/mosaic/README.md) with
LLVM and runs both programs from the guest terminal.

## Implemented paths

* `MessageBoxA` and `MessageBoxW` start a native `wxeui` dialog and wait
  for its Win32 button ID. The guest test checks Yes and Cancel with Enter
  and Escape. The helper accepts button groups 0 through 6.
* With a menu attached, PE32 and PE32+ programs can let the default window
  procedure handle F10, Alt alone and Alt plus a menu access key. It sends
  `WM_SYSCOMMAND` with `SC_KEYMENU` to the top-level window. The application
  may handle the key or the command itself. Otherwise the desktop opens the
  program menu or the menu marked by `&`. Shift+F10 keeps its context menu.
  Build both probes with `tests/compat/build-pe-menu-keys.sh build/menu`
  and run `python3 tests/compat/windows_system_keys.py build/menu-run build/menu/menu{32,64}.exe`
  on a base with both WXE and the compositor updated.
* The menu of a PE32+ window appears in the menu bar of the desktop, not
  inside the window. `CreateWindowEx`, the window class and `SetMenu` set
  it. In the idle time after an input the program receives `WM_INITMENU` and
  `WM_INITMENUPOPUP`; the menu is sent again when something changed. A choice
  arrives as `WM_COMMAND`. Windows without a menu keep the menu of the desktop.
  Owner-drawn items and bitmaps are not supported there yet.
* `GetMenuItemRect` measures visible titles on an attached menu bar by
  position. It reports the logical single row above the client area in
  screen coordinates. It uses the system menu height and measures the
  text without access key markers. These coordinates describe the Windows
  layout. The desktop draws the actual menu at the top of the screen.
  Popup menus and owner-drawn sizes are outside this check.
* `TrackPopupMenu` and `TrackPopupMenuEx` of a PE32+ program open real menus with
  submenus, check and radio marks, keys, access keys and owner-drawn items.
  Several menus can show the same submenu.
  Bitmaps, the area to keep free and `MNS_NOTIFYBYPOS` are not supported.
  Test: `tests/compat/windows_popup_menu.c`.
* `UpdateLayeredWindow` and `UpdateLayeredWindowIndirect` show a top-level
  `WS_EX_LAYERED` window with an opacity for each pixel, as splash pictures use
  it. Color key, constant opacity, a new place and a new size work. Ordinary
  drawing no longer changes such a window. `SetLayeredWindowAttributes` works
  for child and for top-level windows. The host applies color and opacity to
  the finished picture of a whole window (`Surface::layer_mode`). Test: `tests/compat/build-pe-layered.sh`.
* `TaskDialog` and `TaskDialogIndirect` (PE32+) show icon, texts, custom and
  common buttons, command links, radio buttons, a check box and a progress
  bar. Links are shown as text.
* `UIRibbonFramework` (PE32+) reads compiled ribbon markup and shows tabs,
  groups, buttons and the file menu. Galleries, spinners, combo boxes and
  contextual tabs are not drawn.
* Each Windows UI thread can own up to 32 top-level windows. Each window
  has its own native host and shared surface. The Windows UI thread calls
  the generated USER32 exports.
  The kernel stores the procedure address. The dispatch thunk invokes the
  procedure in user mode with the Windows x64 calling convention.
* The native host opens a compositor window and publishes paint, keyboard,
  pointer and close events in a bounded queue. The guest consumes them via
  `GetMessage`. The two sides share the layout in `libs/libwxeui`.
* Creating a hidden window leaves keyboard focus with the active app.
  The Dock lists visible top-level windows, including minimized windows.
  Tool windows stay out of the list. Owned windows require
  `WS_EX_APPWINDOW` to appear. Calling `ShowWindow` or changing visibility
  with `SetWindowPos` updates the entry.
* `ITaskbarList3::SetProgressState` and `SetProgressValue` publish progress
  through the native host for the calling process's top-level window. The
  Dock draws the overlay independently of icon resources for both PE32 and
  PE32+. A value update preserves a paused or error state. Use
  `TBPF_NOPROGRESS` to remove the overlay. `ITaskbarList4` is there too. Its
  settings for tabs are accepted and have no effect.
* If a Windows UI thread exits unexpectedly, the kernel sets the close
  flag on its window and tray surfaces. The native hosts can leave their
  event loops even when the owner never calls `DestroyWindow`.
* `SetTimer` and `SetCoalescableTimer` schedule low-priority `WM_TIMER`
  messages on the owning thread. `DispatchMessage` invokes the callback
  when supplied. `KillTimer` stops further scheduling. A message already
  queued by a peek can still be dispatched.
* On x64, `LoadImageW` reads embedded uncompressed Windows bitmap resources
  with 1, 4, 8, 24 or 32 bits per pixel. Indexed resources use their palette.
* The window DC accepts a full 32-bit BI_RGB image via `SetDIBitsToDevice`.
  Both top-down and bottom-up rows are handled. The producer waits for the
  host to acknowledge the previous frame before writing the next one.
  Each dimension is bounded to 4096 pixels. Window and dialog launch
  arguments must fit in the 255-byte native argument string.

* 32-bit programs have the `ListBox` class with sorting, item data and search,
  and accelerator tables from resources. `SetWindowPos` sends
  `WM_WINDOWPOSCHANGING` and `WM_WINDOWPOSCHANGED` before it returns. The
  [probe for setup programs and games](../../tests/compat/windows_setup_game32.c)
  checks this.
* `SysTreeView32` (both widths) has groups that open and close, check boxes,
  image lists for items and states, keyboard control, scrolling and the
  notifications for clicks, selection and expansion. Sorting by a callback,
  editing labels, dragging, text callbacks and connecting lines are missing, and
  the mouse wheel does not reach a child window yet. Run the
  [setup tree probe](../../tests/compat/build-pe-setup-tree.sh) for the tree on
  a page inside a modal dialog.
* Combo boxes keep up to 128 entries with their program data, sort them with
  `CBS_SORT`, and find, select, delete and return them (`CB_SELECTSTRING`,
  `CB_GETITEMDATA`, `CB_GETLBTEXT` and related messages) in both text widths.
  An entry must not contain `|`.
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

## Keyboard focus on attached threads

The probe for #1110 uses a popup and a second thread with a message
queue but no windows. The second build puts the focus on an edit control
inside the popup. Build both with the MinGW headers in `MINGW_INCLUDE`.

```sh
bash tests/compat/build-pe-child-thread.sh focus32.exe focus64.exe focus
bash tests/compat/build-pe-child-thread.sh edit32.exe edit64.exe focus-edit
```

Run each program separately. Press and release K once after each debug
marker, `FOCUS_BEFORE`, `FOCUS_ATTACHED` and `FOCUS_AFTER`. The owner
checks the target HWND and the order of the key down and up messages.
The observer checks for an empty active window and focus before joining
and after leaving. While attached it must see the active popup. A null
focus before the middle key sets bit 0 and a null focus afterwards sets
bit 1. Bits 2–3, 4–5 and 6–7 record messages addressed to the popup
while the owner reports focus on its edit control. Each pair covers
key down and key up in that order. A different nonzero focus on the
observer, an unexpected message target or another failed check exits with
256 plus the source line number.

On 29 December 2026 a clean offline guest at `6fe6ecbe7f40` (0.6.8375,
four vCPUs, 4 GiB) received a 50 ms K press from the VM monitor after
each reached marker. All four programs failed their zero-exit target.
The line-based codes in this table refer to the original probe in
`6cf6fded81`.

| Program | Exit | Observation |
| --- | ---: | --- |
| focus64 | 3 | The observer saw the active popup and null focus both times while attached. The owner retained focus and received all three K pairs at the popup. |
| edit64 | 302 | The K message order check failed before attachment. |
| focus32 | 290 | The owner saw the active popup but did not read it back as focused before the first key. |
| edit32 | 302 | The K message order check failed before attachment. |

Only focus64 reached attachment and detachment. The edit failures do
not distinguish an initial key up from a second key down. They do not
establish which HWND would receive a complete pair. A 413 ms desktop
stall was logged during edit32. Earlier exploratory runs with different
checks and an incomplete launch are excluded. This test covers one
process, with only the owner polling for keys during delivery. It does
not establish Word behavior or cross-process support.

### Explicit focus on the main window

When a PE32 program calls `SetFocus` on its main window, the UI host focuses
the canvas and records the window handle for `GetFocus` (#2724).
`tests/compat/windows_focus.c` checks this before creating any children and
after moving focus back from a child in both PE32 and PE32+. The probe uses
explicit calls and leaves desktop activation and Alt+Tab untested.

With the matching kernel and UI host, PE32 can also release focus using
`SetFocus(NULL)` (#2726). The host returns the previous handle, and
`GetFocus` returns zero until focus is set again. The same probe covers
release from a child and the main window, a repeated release without a
duplicate notification, and reacquisition. It uses one top-level window
on one thread. Selection between multiple top-level windows remains untested.

### Key messages with a focused edit control

The single-thread control for #1110 isolates the first key from the
attachment test. Build with
`bash tests/compat/build-pe-child-thread.sh edit32.exe edit64.exe focus-keys`.
Send one K without Shift after `FOCUS_KEYS`. The owner dispatches messages
without calling `TranslateMessage` and continues polling for 750 ms after
the first K down or up. Bit 0 records a popup target, bit 1 a sequence
error and bit 2 a count other than two. The text readback is separate.

On the same clean build, a fresh guest received a 50 ms key press per
program. In PE32+ and PE32 the initially empty edit retained focus and
`GetWindowTextW` returned one lowercase k followed by NUL. Both queues
yielded only `WM_KEYUP` for K, addressed to the popup. Both programs
exited 7. The earlier order failure is reproducible without a second
thread. The trace covers messages removed by the program, leaving the
internal handling of key down open. A 508 ms desktop stall preceded both
launches.

### EDIT with and without TranslateMessage

For #2650, repeat the single-thread test in a fresh guest with both
modes. Only the second pair imports and calls `TranslateMessage` before
each dispatch. Both log any `WM_CHAR` removed by the message pump.

```sh
bash tests/compat/build-pe-child-thread.sh edit32.exe edit64.exe focus-keys
bash tests/compat/build-pe-child-thread.sh trans32.exe trans64.exe focus-translate
```

| WXE on clean 0.6.8375 | TranslateMessage | K messages removed | WM_CHAR observed | Edit text | Exit |
| --- | --- | --- | --- | --- | ---: |
| PE32+ | No | Popup key up only | None | k | 7 |
| PE32+ | Yes | Popup key up only | None | k | 7 |
| PE32 | No | Popup key up only | None | k | 7 |
| PE32 | Yes | Popup key up only | None | k | 7 |

The offline run on `6fe6ecbe7f40` used the same 50 ms key press and
750 ms observation window in all four cases. A 443 ms desktop stall
preceded the first launch. These results cover WXE only. The message
pump cannot identify where the edit processed the character internally.

### Moving focus without keyboard input

Build with
`bash tests/compat/build-pe-child-thread.sh edit32.exe edit64.exe focus-switch`.
Run each executable without sending any keys. The owner creates two
visible edit controls under one popup. Two events order the observer’s
reads around the owner's call to `SetFocus` on the second control.
The observer checks the active popup at both reads. Bits 0 and 1 mark
null focus on the first and second read respectively. Bit 2 marks a
stale first control on the second read. Other unexpected handles fail
a separate check. After detachment the observer must see neither an
active window nor focus and the owner must still see the second control.

Both builds exited 3 in a fresh offline guest on clean `6fe6ecbe7f40`
(0.6.8375, four vCPUs, 4 GiB). The owner saw the first control before
and during attachment, then the second during and after attachment.
Both observers saw the active popup but reported null focus twice.
The checks before attachment and after detachment passed. The guest
logged a 497 ms desktop stall before the first launch. This reproduces
the focus discrepancy in both executable formats independently of the
K message order in the single-thread test.

### Input queues across process boundaries

For #1110 build both programs with the names below, put them together
and run each without arguments in the guest.

```sh
bash tests/compat/build-pe-child-thread.sh link32.exe link64.exe attach
wxe run /System/bin/link64.exe
wxe run /System/bin/link32.exe
```

Every thread creates a queue and posts itself the same message with its
own thread ID. A local worker attaches, removes its own message once,
detaches with the IDs reversed and returns 38. The parent keeps its
message queued while running children of both widths. Each child tries
`AttachThreadInput` with both ID orders for attachment and detachment,
checks error 87 for all four calls and removes its own message once.
Its exit status echoes the parent's thread ID with bit 28 set. The parent
checks that status and consumes its own message exactly once at the end.

On 29 December 2026 both parents returned 0 on clean `6fe6ecbe7f40`
(0.6.8375, offline, four vCPUs, 4 GiB). Both local workers returned 38.
All four parent and child combinations rejected cross-process attachment
and detachment as expected for WXE. This test uses posted thread messages.
It leaves the keyboard focus issue above open.

## Independent windows after a thread returns

The [sibling probe](../../tests/compat/windows_ui_sibling.c) creates two
top-level popups in one process on different threads (#900). Build with
`bash tests/compat/build-pe-child-thread.sh sib32.exe sib64.exe sibling`.
Install both in `/System/bin`, run `wxe setup` and launch each with
`wxe run`. Capture the desktop at each marker. Each popup is 240 × 160.

| SIBLING marker | Left at (80, 96) | Right at (400, 96) |
| --- | --- | --- |
| BOTH | RGB (200, 30, 50) | RGB (30, 190, 60) |
| ALONE | Background | RGB (30, 190, 60) |
| REPAINT | Background | RGB (40, 90, 210) |
| DONE | Background | Background |

On 29 December 2026 both programs returned 0 on a clean offline anyOS
0.6.8375 overlay (`6fe6ecbe7f40`, four vCPUs, 4 GiB, VGA). All 38,400
pixels of each visible popup matched at the indicated stages. The worker
returned 37 without calling `DestroyWindow`. Its native host exited 0
between BOTH and ALONE. The main thread retained its visible window,
checked ownership, painted it blue and destroyed it. Its host exited 0
between REPAINT and DONE. This ordering held for both PE32 and PE32+.

The PE32+ run also logged a 947 ms desktop stall. The test makes no
timing claim. It covers normal thread return with a live sibling.
This case does not force thread termination.

### Unhandled application exception in a window owner

Build with `bash tests/compat/build-pe-child-thread.sh raise32.exe raise64.exe raise`.
Use the same setup. Both popups must be visible at SIBLING_BOTH.
The worker then logs SIBLING_RAISE and calls `RaiseException` with
application code `0xe0000042`. There is no handler. A return from the
call exits with 201. A surviving main thread that completes its wait
logs SIBLING_SURVIVED and returns 202.

In a fresh overlay of the same image on 29 December 2026 both processes
ended with the expected 3758096450 (`0xe0000042`). In each case the
compositor reported reaping the worker's native host. Its individual
exit code was absent from the log. The main thread's native host exited
with 0. Both 240 × 160 areas matched their initial colors before the
exception. Two seconds after the command completed, neither area
contained any pixels of its respective test color.

This case covers process-wide termination after an application exception.
Only the normal return case above tests repainting by a surviving thread.

### Processor fault in the first window thread

Build with `bash tests/compat/build-pe-child-thread.sh div32.exe div64.exe divide`.
Install both in `/System/bin` and run each with a trailing plus argument,
for example `wxe run /System/bin/div32.exe +`. The Windows parent starts
the same executable without the plus and checks its process exit code.
After SIBLING_BOTH the child worker logs SIBLING_DIVIDE and executes an
x86 integer division with a zero divisor. The program installs no handler.

On 29 December 2026 both parents returned 0 on a fresh offline overlay
of the same 0.6.8375 image. This requires `GetExitCodeProcess` to report
`0xc0000094` for the child. Both worker faults appeared in the guest log.
All four native hosts exited 0. Each popup had 38,400 pixels of its
expected color before the fault and zero of that color in the same area
two seconds after the command completed.

An earlier direct launch without the Windows parent failed our initial
exit check in both widths. The native launcher reported 136 while the
WXE exception log recorded `0xc0000094`. Both windows disappeared in each
run. The first direct run also logged a 174 ms PRIMARY_WIFI spin timeout
before SIBLING_DIVIDE and the guest reported desktop stalls of 1,121
and 720 ms (#2563). We did not measure cleanup latency.

### Tray icons on separate UI threads

The same probe can associate a 16 × 16 icon with each popup through
`Shell_NotifyIconW`. Both windows use ID 17. The worker leaves its icon
registered. Build the two cases with the following commands.

```sh
bash tests/compat/build-pe-child-thread.sh tray32.exe tray64.exe tray
bash tests/compat/build-pe-child-thread.sh trap32.exe trap64.exe tray-divide
```

Run the tray programs without arguments and the trap programs with the
trailing `+` as above. On 29 December 2026 both cases ran in separate
offline overlays of clean 0.6.8375 (`6fe6ecbe7f40`, four vCPUs, 4 GiB).
The first 32 screen rows showed these results in both executable formats.

| Marker | Worker icon | Main thread icon |
| --- | --- | --- |
| BOTH in either case | Red at (912, 4) | Green at (938, 4) |
| ALONE after worker return | Gone | Green |
| REPAINT after NIM_MODIFY | Gone | Blue |
| DONE after NIM_DELETE | Gone | Gone |
| Two seconds after the fault case completed | Gone | Gone |

Each visible square contained exactly 256 pixels of the corresponding
popup color. The two tray programs exited 0 after checking worker status
37. Both trap parents exited 0 after checking child status `0xc0000094`.
All four native hosts per process (two popups and two tray hosts) exited
0 in each run. Click callbacks and cleanup latency were not tested.

The normal return run logged a 214 ms PRIMARY_WIFI spin timeout during
the PE32+ case (#2563) and desktop stalls of 454 and 440 ms. The fault
run logged stalls of 412, 406 and 406 ms before the first popup.

A separate run on the same clean build checked version 4 callbacks after
the worker returned. Build both programs with

```sh
bash tests/compat/build-pe-child-thread.sh click32.exe click64.exe tray-click
```

Run each without arguments. Left-click the surviving icon once at
`SIBLING_ALONE` and again at `SIBLING_REPAINT` within 15 seconds of each
stage. The guest received pointer input at (946, 12) on green and then
blue. On PE32 and PE32+ the main window received `WM_LBUTTONDOWN`,
`WM_LBUTTONUP` and `NIN_SELECT` in order for ID 17 both times. The probe
checks a nonzero x coordinate and y below 32. Both programs and all
eight native hosts exited 0. This covers left clicks after normal thread
return, with no timing measurement.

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

GDI+, enhanced metafiles and embedded fonts are described in
[GDI+, metafiles and embedded fonts](graphics-files.md).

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
pixels for native chrome. Framed overlapped windows reserve space for
the frame, title and optional menu at the client DPI. The host uses
client dimensions for its canvas and synchronizes the window origin
with the compositor.

Import resolution alone does not demonstrate a working API. General
control coverage, full GDI raster operations and complex application frameworks remain outside this tested
subset. The tables below describe the intended extended API.

<a id="win64-opengl-and-wgl"></a>

## Windows OpenGL and WGL

The image contains OpenGL libraries for 32-bit and 64-bit programs: Mesa 25.0.7 under
the MIT license, built from source by
[stage-opengl.sh](../../scripts/wxe-mesa/stage-opengl.sh). Both widths use one WGL provider
with Zink, VirGL and softpipe. `/System/share/wxe` holds `opengl32.dll` and
`wxe_gallium_wgl.dll`. `C:\Windows\System32` has links to them that every start
of a program checks. A library in the folder of a program comes first, and a
file that someone else put into `System32` stays.

For PE32, the files have a `_32` suffix in the system store and their
ordinary names under `C:\Windows\SysWOW64`. Each width has its own cache
and toolchain check. The first build needs the corresponding MinGW packages listed for
[Direct3D 11](directx.md). The result is kept in `~/.cache/anyos/wxe-opengl`.
Without the tools CMake prints a warning and leaves the library out, as
`-DANYOS_WXE_OPENGL=OFF` does.

GDI forwards pixel format selection and buffer swaps to the loaded
`opengl32.dll`. The WXE window host presents the resulting DIB surface on a
successful swap.

### Choosing an OpenGL renderer

When opening the first WGL screen, Mesa tries Zink on an integrated or
discrete Vulkan GPU. The graphics queue must support Windows presentation
and the device must offer a swapchain. A CPU device behind Venus is still
a CPU. Without a suitable device or when Zink initialization fails, WGL
tries VirGL and then softpipe. It keeps the chosen renderer for the process.
This does not migrate a running context after a device is lost.

To try a renderer for one program, put the option before its path.

```text
wxe run --env WXE_OPENGL=direct c:/t/gears.exe
wxe run --env WXE_OPENGL=zink c:/t/gears.exe
```

`direct` skips Vulkan. `zink` also allows a software Vulkan device for
testing. If it cannot start, the same direct fallback applies. Omit the
option to use automatic selection. The two processes can use different
renderers without changing the links in the Windows system directories.

### 32-bit OpenGL on the Windows desktop

Compile [windows_wgl32.c](../../tests/graphics/windows_wgl32.c) with i686
and x86_64 MinGW GCC and `-Os -static -lgdi32 -luser32`. Pass `direct` or
`zink` to the probe to require the corresponding GL renderer (exit 24 on
mismatch). Without an argument it reports the renderer and checks the
pixels for either path. For example, with the Khronos loader installed,
run `wxe run --env WXE_OPENGL=zink c:/t/route32.exe zink`. To test
fallback in an image without the loader, keep the same environment and
change only the last argument to `direct`.

On the 0.6.9171
base (`a71286e53c96`, QEMU VGA), PE32 failed loading OpenGL with error 126.
With the development WXE and the PE32 Mesa provider, both probes selected
a pixel format, read blue and red from GL and the window DC across swaps,
then released the context and exited with 0. The process DPI context call
uses the existing policy. Per-monitor scaling remains unsupported.

For the PE32 UCRT startup check (#2841), compile the same source with
`i686-w64-mingw32-clang -O2 tests/graphics/windows_wgl32.c -lgdi32 -luser32 -o wgl.exe`.
The program first stopped at `_set_invalid_parameter_handler`, then at
`_fpreset` (both exit 127). With both available, the same executable passed
both colour checks and exited with 0 using direct Mesa softpipe on a 0.6.9171
base with the 0.6.9436 kernel, desktop components and PE32 Mesa provider
plus the WXE and menu changes. Vulkan was unavailable in this test.
The [CRT probes](../../tests/compat/windows_crt_numbers.c) also check x87
precision, status and MXCSR after changing the rounding mode and resetting it.

For a separate application test, unpack [Mesa demos 9.0.0](https://archive.mesa3d.org/demos/mesa-demos-9.0.0.tar.xz)
and build in its `src` directory.

```sh
i686-w64-mingw32-gcc -Os -static -s -Iglad/include wgl/wglgears.c \
    glad/src/glad.c glad/src/glad_wgl.c -o gears.exe -lopengl32 -lgdi32 -lwinmm
```

After `wxe setup`, use the same executable without application-local DLLs.

```text
wxe run --env WXE_OPENGL=direct c:/t/gears.exe -geometry 320x320+120+100
wxe run --env WXE_OPENGL=zink c:/t/gears.exe -geometry 320x320+120+100
```

On the same QEMU VGA base with the combined Mesa build, development WXE
and the Khronos loader, the 32-bit demo reported the following frame rates.
Each mean uses five consecutive five-second intervals with vertical sync.

| Requested path | Mean FPS | Range |
| --- | ---: | ---: |
| Direct (softpipe) | 65.7 | 65.3–66.0 |
| Zink (Venus with llvmpipe) | 62.4 | 61.4–63.6 |

Three screenshots per run showed moving red, green and blue gears.
Escape closed each run with exit 0. The separate renderer and pixel probes
passed at both widths. Automatic selection used softpipe. Explicit Zink
used Venus with llvmpipe at 32 bits and llvmpipe at 64 bits.
Without the loader, both probes fell back to softpipe even when requesting
Zink, and again passed both color checks. These are synchronized software runs. GPU throughput and games remain
untested.

### WGL symbol lookup

Compile [windows_wgl_imports.c](../../tests/compat/windows_wgl_imports.c)
with both i686 and x86_64 MinGW GCC using `-Os -static`. After `wxe setup`,
run each executable with `wxe run` without app-local DLLs. The probe checks
`CreateCompatibleDC` first (exit 1 on failure), then collects failures in
a bit mask. On 29 December 2026 the offline clean guest 0.6.8375
(`6fe6ecbe7f40`) resolved the control in both programs (#1175).

| Lookup | Exit bit value | PE32 | PE32+ |
| --- | ---: | --- | --- |
| GDI ChoosePixelFormat | 2 | Error 127 | Found |
| GDI DescribePixelFormat | 4 | Error 127 | Found |
| GDI SetPixelFormat | 8 | Error 127 | Found |
| GDI GetPixelFormat | 16 | Error 127 | Found |
| GDI SwapBuffers | 32 | Error 127 | Found |
| Load opengl32.dll | 64 | Error 126 | Loaded |
| Four WGL exports and glGetString | 128 | Skipped | All found |

The PE32 exit of 126 sums the first six bits in the table. The loader
error has the same number by coincidence. PE32+ exited 0 after resolving
`wglCreateContext`, `wglMakeCurrent`, `wglGetProcAddress`,
`wglDeleteContext` and `glGetString`. The combined check failed.
The probe creates no context and makes no rendering or client claim.

### First WGL swap after entering fullscreen

Build the standard Win64 probe with `bash tests/compat/build-pe-wgl.sh plain.exe`.
For a second executable, run
`WXE_WGL_SCANOUT=1 bash tests/compat/build-pe-wgl.sh color.exe`.
After `wxe setup`, run both without application-local DLLs. Capture the guest
screen during the four-second hold after each `WGLScan` marker. Compare
the area covered by each clear color separately from the exit status.

On 29 December 2026 both programs printed `softpipe` and exited 0 on the
offline clean VGA guest 0.6.8375 (`6fe6ecbe7f40`). The color probe kept
the DC and context current. The client and window rectangles covered
1024×768 in fullscreen. Its checks at (8, 8) passed after each swap.

| Marker | Expected extent | Bounds of exact color in guest screen | Matching pixels |
| --- | --- | --- | ---: |
| blue | 320×200 | 320×200 at (50, 88) | 63,942 |
| red | 1024×768 | 320×200 at (0, 0) | 63,890 |
| magenta | 1024×768 | 1024×768 at (0, 0) | 786,322 |
| green | 320×200 | 320×200 at (50, 88) | 63,942 |

The strict full-area color comparison failed in all four captures. Blue
and green differed only in the bottom nine rows of the client. Magenta
differed only within 11×18 pixels at the top left. The first fullscreen
swap left (800, 600) white. The second reached it with magenta. A prior
run without the magenta swap produced the same red screen hash. These
samples do not distinguish a timing effect from a second-swap effect or
establish behavior on VirGL or in an SDL game (#1330).

To inspect the GL back buffer before each fullscreen swap, build two
variants of the same probe and run them in order on the same guest.

```sh
WXE_WGL_READBACK=1 bash tests/compat/build-pe-wgl.sh early.exe
WXE_WGL_READBACK=1 WXE_WGL_DELAY=1 bash tests/compat/build-pe-wgl.sh late.exe
```

On clean `6fe6ecbe7f40` with QEMU VGA (1234:1111) and softpipe the
requested sleep after checking the new rectangles was 500 ms for T6868
and 5000 ms for T6876. Both read the clear color at GL (8, 8). Before
the first fullscreen swap, `glReadPixels` at (768, 384) left the
destination word `0x12345678` untouched with no GL error. Before the
second swap it returned magenta there. Both processes exited 0 because
the far sample is diagnostic. The first frame still failed coverage.

GL uses a lower-left origin. Both captures at screen (768, 383) were
white after the red swap and magenta after the next. The two red PNGs
were byte-identical across delays, as were the two magenta PNGs.
Both runs reproduced the red and magenta pixel counts above. The
discrepancy was observable before the first swap. A longer sleep alone
did not correct it. The probe does not establish which resize notification
or subsequent operation changed the buffer.

A follow-up on the same clean VGA baseline changed one step between
the 500 ms sleep and the first fullscreen clear. Build each variant
with `WXE_WGL_RESIZE=viewport bash tests/compat/build-pe-wgl.sh viewport.exe`,
substituting each mode and filename below. Each mode enables the back-buffer
samples and screen markers. All three used the original DC and GL context.

| Mode | Operation | GL (768, 384) before first swap | Red pixels after first swap |
| --- | --- | --- | ---: |
| `viewport` | Set glViewport to the full client | Untouched | 63,890 |
| `current` | Call wglMakeCurrent with the current pair | Untouched | 63,890 |
| `rebind` | Unbind with wglMakeCurrent(0, 0), then bind the pair | Red | 786,322 |

Only the third capture reached (768, 383) with red. Its 110 differing
pixels were confined to the top-left 11×18 rectangle. All three second
swaps reached that pixel with magenta. In Mesa 25.0.7,
`stw_make_current` can return early for an unchanged context and
framebuffers. Binding after detachment passes through
`stw_framebuffer_update`. The probe does not trace these internal calls
or identify a missing window notification.

T8228, T8236 and T8244 exited 0. The guest run failed separately on two
`PRIMARY_WIFI` spin timeouts of 176 and 180 ms following the first two
green markers (#2563). The desktop also reported pauses of 768 and
458 ms. No causal link to the resize was established.

### Native VirGL

To work on the library itself, build the [Mesa WGL provider](../../scripts/wxe-mesa/build.sh) on
a Linux host with Meson, Ninja, MinGW-w64 x86-64 POSIX GCC and G++, Python
Mako, Bison, Flex, m4, curl, tar, xz and patch. The script downloads the
pinned Mesa 25.0.7 source archive, verifies its SHA-256 digest and builds
the two DLLs in a private directory. Use a new directory when changing the
patch.

```sh
bash scripts/wxe-mesa/build.sh build/wxe-mesa
bash tests/compat/build-pe-wgl.sh build/wxe-mesa/provider/wgl.exe
```

Place `opengl32.dll`, `wxe_gallium_wgl.dll` and `wgl.exe` together in
an application directory on a private overlay. The provider-specific name
keeps the WGL dispatcher linked to VirGL when another Gallium implementation
is already loaded. Leave any application-supplied `libgallium_wgl.dll` intact. Run `wxe setup` with the matching kernel,
wxe and wxeui binaries. With an accelerated VirtIO GPU, WGL uses Mesa's
virgl Gallium driver. Each PE can open one screen through
`user32!WxeVirglOpen`. Two 1 MiB queues carry vtest v0 requests and replies.
The native windowless host owns an isolated context and passes the stream
through [the common VirGL decoder](../../libs/libvirpipe/src/lib.rs).
It validates framing, relocates resource handles and submits through the
native anyOS 3D API. Shared file descriptors and persistent mappings are
disabled on this transport. Window formats are limited to BGRA/BGRX8.
Presentation reads pixels into a reusable native buffer. The vtest fence
reply precedes the pixels even on partial writes. The producer and consumer
publish progress in chunks of up to 64 KiB so they can work concurrently.
Packed rows go directly to the Mesa display target. GDI copies unscaled
32-bit rows to the clipped destination and retains their coverage bytes.
Padded transfers and format conversion still use the corresponding row or
pixel paths. A lost connection after context creation is fatal to the provider.

Check the renderer printed by the WGL probe. Expect `virgl` and the physical
GPU name on a hardware-backed host. Without an isolated context the provider
can choose `softpipe`. A successful pixel test alone cannot identify the
renderer. For separate Direct3D 11 and DXGI coverage see [DirectX](directx.md).

For applications such as Blender 4.5, request a real OpenGL 4.3 core
context before running the pixel and window tests.

```sh
WXE_WGL_CORE43=1 bash tests/compat/build-pe-wgl.sh build/wxe-mesa/provider/wgl.exe
```

This variant checks the reported version and profile, clears a single
cubemap face at mip level one and verifies the returned pixel. It also
round-trips 32-bit floating-point depth values and compiles shaders on
the main thread and a worker with a shared context on a hidden window.
Exit 34 means the driver could not switch to a core context. Exit 35
means the active context did not meet the version or profile requirement.
Exit 47 indicates a worker failure and exit 50 a depth mismatch.

#### Blender 4.5.18 LTS for Windows

Use the portable x64 archive and verify it against the upstream SHA-256
list. The tested ZIP had digest
`a30713554b8fe83e92114d7792a75cbc5204333b6edd886852c82195572a6c34`.
Run the [background test](../../tests/compat/windows_blender.py) on the
host to check the version, Cycles CPU render, PNG reload and project
save/reopen independently of the editor.

```sh
python3 tests/compat/windows_blender.py --app /path/to/blender-4.5.18-windows-x64 \
  --output build/blender-check --render
```

For the interactive test, stage the extracted folder at
`/System/var/wxe/drive_c/Blender` in a private guest. Place the same
`opengl32.dll` and `wxe_gallium_wgl.dll` used for the WGL probe next
to `blender.exe`. Run these commands inside anyOS.

```sh
wxe setup
wxe run /System/var/wxe/drive_c/Blender/blender.exe --factory-startup
```

The WGL probe reported OpenGL 4.3 Core with Mesa 25.0.7 on VirGL
using the integrated AMD Radeon GPU (Ryzen 9 9950X, radeonsi).
Clicking Continue in Quick Setup revealed the default cube, grid,
Outliner and properties. Tab and F3 did not produce visible changes
in this run. Recheck keyboard input before relying on interactive
editing. Confirm the renderer and version on each adapter. The editor
check does not establish Cycles GPU support or installer compatibility.

### Zink on Vulkan

The standalone Zink diagnostic build uses the Win64 Venus provider described below. Use
a separate directory for each backend. Zink needs a working Vulkan driver
and has no software OpenGL fallback in this build.

```sh
WXE_WGL_DRIVER=zink bash scripts/wxe-mesa/build.sh build/wxe-zink
WXE_WGL_DRIVER=zink bash tests/compat/build-pe-wgl.sh build/wxe-zink/provider/wgl.exe
```

In a private overlay, put `opengl32.dll`, `wxe_zink_wgl.dll`, and `wgl.exe`
in `C:\game` alongside the Vulkan loader, `venus.json`, and the matching
ICD. Run `wxe run c:/game/wgl.exe`. The test selects that manifest for its
own process and checks the GL memory-object and semaphore extensions,
including their Win32 variants. Confirm the reported renderer names Zink
and the hardware-backed Venus adapter.

The Win32 presentation call runs on the window thread so the Vulkan WSI
can access its GDI destination. Mesa drains queued submissions before the
blit. Without this ordering, GL readback can succeed while the window
still shows its initial color.

### Software provider

This configuration uses software rendering.

The software comparison used the MSVC x64 build of
[Mesa-dist-win 26.3.2](https://github.com/pal1000/mesa-dist-win/releases/tag/26.3.2)
and the [Microsoft VC x64 runtime](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist?view=msvc-170).
In a private test overlay, place `opengl32.dll`, `libgallium_wgl.dll` and
`vcruntime140_1.dll` beside the executable. Keep third-party binaries out
of the source tree and system directories.

### Verification

Build the standalone probe with `bash tests/compat/build-pe-wgl.sh build/wgl.exe`.
Run it in the guest with `wxe run /path/to/wgl.exe`. The probe clears a
window to blue and verifies both GL readback and the displayed GDI pixel.
It also checks decorated creation, resizing, screen coordinates and the
transition between an overlapped window and a monitor-sized popup.
Success returns 0. Without a graphics card the variant with OpenGL 4.3 exits
with 34, since the software renderer ends at 3.3.

The Windows release of 0 A.D. 0.28.0 ran in desktop fullscreen on a
1600×1200 display. Use the complete installed game and substitute its
actual executable path in the guest.

```sh
wxe run /zero/binaries/system/pyrogenesis.exe
```

Choose **Single-player → Matches → Start Game**. Select the civic centre,
queue a worker and check the population and resource counters. Press
**Alt+F** to toggle the frame counter. **Alt+Enter** switches between
fullscreen and a window. The host scales the desktop-mode image to the
available area and translates pointer coordinates back to game pixels.

For a repeatable scene use the following arguments on both providers.
The Windows client also needs the separate VC runtime dependency described
above. Keep the desktop resolution, VM configuration and WXE build fixed.

```text
-autostart=skirmishes/acropolis_bay_2p -autostart-seed=42 -autostart-aiseed=42 -autostart-civ=1:athen -autostart-civ=2:spart -autostart-ai=2:petra -conf=overlay.fps:true
```

Select the Athenian civic centre at the same simulation time in each run.
Read the in-game counter every two seconds for 11 samples. Record the mean
and range alongside the renderer, build and host load. These readings
measure the game loop. Measure compositor presentation separately.

To test a decorated 1280×800 client area instead, append
`-conf=windowed:true -conf=xres:1280 -conf=yres:800` to the launch command.
With AC97, OpenAL Soft plays stereo audio via WinMM in the menu and
during gameplay. See [the audio test](../../tests/audio/README.md)
for WAV capture checks.

### Querying the Venus protocol

The private Win64 extension `unsigned WxeVenusCaps(unsigned *dst, unsigned bytes)`
in user32 reads the same cached capset as native GPU query 6. Pass a writable
256-byte buffer. The result is the number of bytes written, or zero if the
request is invalid or the device has no usable protocol description. The
first words describe the wire format and Vulkan XML version. These values
do not establish device availability, Vulkan API support or an installed ICD.
Without a card the graphics service answers. With the highest bit of `bytes` set, only a
card does, and the service is not started.

`unsigned WxeVenusOpen(void)` requests a protocol context through GPU syscall
523. It returns one only if the device accepts creation for the caller or
the caller already owns one. Contexts are separate from VirGL and automatically
released at process teardown. No raw submissions or host pointers are exposed.

`unsigned WxeVenusInstanceVersion(void)` reads GPU operation 1. This is the
cached result of a fixed `vkEnumerateInstanceVersion` request over a temporary
4 KiB HOST3D blob. The probe checks the response and releases the mapping and
context. A missing render server can still yield a valid protocol capset and a
context acknowledgement. In that case the version and context open both return
zero. A Vulkan instance version does not identify a physical device.

`unsigned WxeVenusDevices(unsigned *dst, unsigned bytes)` reads GPU query 7
with a 256-byte buffer. The return value counts bytes initialized. Each
16-byte record holds the API version, vendor ID, device ID and device type
from `vkGetPhysicalDeviceProperties`, as four little-endian 32-bit integers.
The fixed probe enumerates at most 16 devices. A missing or incomplete result
returns zero bytes. Software devices keep type 4 (CPU). To verify the
distinction, start QEMU once with `VK_DRIVER_FILES` pointing to the host GPU
ICD manifest and once with the lavapipe manifest. Compare returned IDs and
types. The probe does not register a Windows ICD or enable presentation.

`unsigned WxeVenusTestQueue(unsigned index)` and native `gpuinfo --venus`
use GPU operation 2. Once per adapter per boot, the kernel creates a temporary
device and graphics queue. It submits a command buffer with two timestamp
writes, verifies the fence changes from not ready to signaled and checks both
query results for availability. Later calls return the cached boolean. This
requires a graphics queue with timestamp support. The test can also pass on
a CPU renderer. Check the adapter type and ID separately. The timestamps
are diagnostic values in device ticks, unrelated to displayed frame rates.

After `WxeVenusOpen`, a Win64 ICD can request HOST3D command and reply
storage with `void *WxeVenusMap(unsigned bytes, unsigned *resource)`.
The call returns a process-local non-executable pointer and a resource ID.
Failure returns null. A mapping requires 1 byte to 4 MiB. Sizes round up to
4 KiB. Each process can own at most 256 resources. The driver tracks up
to 128 complete slots in the host-visible window. Slot size is 16 MiB
by default, 32 MiB for windows of at least 4 GiB and 64 MiB from 8 GiB
upwards. A process can reserve up to sixteen slots on windows up to
512 MiB and up to half the tracked slots, rounded down, on larger windows.
The driver packs smaller allocations into unused tails and
requires a contiguous run for larger ones. The first slot is reserved
for kernel diagnostics. A fragmented or smaller aperture can reject a
request before the process limit. The
kernel retains these mappings until process teardown to prevent a live
pointer from referring to a different process's allocation.

`unsigned WxeVenusControl(const unsigned *words, unsigned bytes)` accepts
the Venus ring create, destroy, notify and submit-sequence-number packet
layouts. The kernel checks the caller's context, exact packet size, ring
layout and resource ownership before submitting to the renderer. The
return value is one for an accepted submission and zero on failure.
Vulkan commands in shared ring storage run in the context's separate
renderer process. This transport requires the Venus render server and
does not install a guest ICD or provide a swapchain by itself.

For a control in an image without the graphics service, build
`bash tests/compat/build-pe-venus.sh negative.exe` and run that PE after `wxe setup` with a standard virtio-vga-gl device. For the
positive case append `,blob=on,hostmem=512M,venus=on` to the device on a
Venus-capable host with a matching virglrenderer render server. Set
`RENDER_SERVER_EXEC_PATH` for QEMU if that server is in a private location.
Build `bash tests/compat/build-pe-venus.sh positive.exe
-DEXPECT_VENUS=1`. Both tests check bounds, repeated reads and the expected
presence of protocol data and four repeated context requests. Success is exit
code zero. Run the positive test twice and check for two distinct context IDs,
each followed by a successful destroy in the verbose serial log. For a third
control without the render server but with Venus enabled, or for an image with
the graphics service on a computer without such a card, use
`-DEXPECT_VENUS=1 -DEXPECT_RENDERER=0`.

### Optional Win64 Vulkan provider

`void *WxeVenusMemory(unsigned bytes, unsigned *resource, uint64_t memory)`
requests a HOST3D mapping for a nonzero Venus device-memory object ID in
the caller's renderer context. The non-exported mapping limit is one
eighth of the host-visible window, with a minimum of 64 MiB and a maximum
of 256 MiB. Exported objects keep the 64 MiB limit. The optional provider's
`large.exe` and `large256.exe` check 128 MiB and 256 MiB mappings by
verifying every word after a GPU fill. Run them with `hostmem=2G` and
the matching rebuilt provider. With `hostmem=8G`, run `high.exe` to hold
eight 256 MiB allocations while checking a ninth buffer above the 2 GiB
boundary. It verifies both ends of each earlier allocation after the fill.
The separate 4 MiB limit still applies to command storage. A
device-memory mapping cannot serve as command ring storage. The Mesa
backend maps only host-coherent allocations and disables asynchronous
allocation so the renderer has created the object before the mapping.

Build the experimental provider separately with
`bash scripts/wxe-mesa/build-venus.sh`. Use a MinGW-w64 POSIX cross-compiler,
Meson, Ninja, Python Mako and PyYAML, patch, curl and DirectX-Headers
(tested with 1.619.1, set `DIRECTX_INCLUDE` to the directory containing
`directx` and `dxguids`). The script checks the Mesa 25.0.7 archive and
builds the driver and probe in `build/wxe-venus/provider/`. Use a separate
build directory for each patch revision. This does not install a system
driver. Use the Venus QEMU configuration above and a private overlay.

Place the official x64 Vulkan runtime loader `vulkan-1.dll` and accompanying
license alongside the output files in a private guest directory,
for example `C:\game`. The loader was tested with LunarG 1.4.370.0.
Run `wxe run c:/game/present.exe` after WXE setup. The probe selects the
sibling manifest via process-local `VK_DRIVER_FILES`. Check the adapter ID
and device type separately, then look for `PROBE verified 00800000` and
eight successful queue presentations followed by exit zero. The test
compares 8,388,608 mapped words after a GPU buffer fill and alternates orange
and blue window clears at two-second intervals. Capture two successive
desktop frames to verify the colors actually change.

When both the renderer and Venus transport support `VK_EXT_memory_budget`,
the probe enables it and verifies each dynamic heap budget is nonzero and
no larger than the corresponding heap. The driver queries the renderer for
current usage and budget. These values describe Vulkan heaps on the host
adapter. The separate guest mapping limit still applies.

Run `wxe run c:/game/sharing.exe` to test `VK_KHR_external_memory_win32`
on a renderer with DMA-BUF import and export. Two logical devices in one
instance exchange an unnamed `OPAQUE_WIN32` allocation. The Windows handle
is duplicated, the original is closed, and the receiving device imports
the duplicate. The test closes that handle before submitting a GPU fill
through the receiving device and checking all 8,388,608 words through the
exporter's mapping. It also checks size, handle type and closed handles.

Run `wxe run c:/game/instances.exe` to repeat the exchange across two
simultaneously live Vulkan instances. The second renderer imports the
exported allocation through a process-local handle. The first queue must
remain usable after destroying the second instance. The probe also checks
that each instance reports the same locally unique adapter identifier (LUID)
and that exactly one DXGI adapter matches that LUID and Vulkan device IDs.

After completing physical-device initialization the ICD calls
`WxeVenusAdapter(index, vendor, device, name, local_bytes)` for integrated
and discrete GPUs. A successful registration supplies the guest LUID and
a single node mask. The process keeps one immutable snapshot per ordinal
(up to eight). A DXGI factory created afterwards enumerates those snapshots
alongside its compute and software adapters. These additional entries only
support discovery. Direct3D creation on them returns an unsupported result
until a compatible rendering backend is available.

The optional provider uses `WxeVenusInstance(a, b, c, renderer, operation)`.
Operation 0 creates a renderer with its own host Venus context and returns
a nonzero token. Operation 1 destroys that renderer. Operations 2 through 6
accept the first three arguments of Map, Control, Memory, Export and Import,
respectively. Pass zero for unused arguments. The kernel checks the renderer
against the calling address space. A process can own four simultaneous
renderer tokens. They share the process aperture and resource limits.
Command buffers remain private to their renderer. Only exported memory can
be attached to another renderer via a valid local handle. Process exit
retires the remaining mappings and any live contexts.

`WxeVenusExport(memory, bytes, mapped)` creates a process-local,
non-inheritable memory handle. `WxeVenusImport(handle, bytes, address)`
returns its resource ID and writes the original user address, or a null
address for device-local storage. The driver imports the resource into a
distinct Vulkan allocation through the Venus protocol. A device-local
export needs no CPU mapping. The only supported handle duplication uses
the same access rights in the same process. Named handles, custom access
and security attributes are unsupported.

With Windows binary semaphore support, `sharing.exe` also sends a signal
from the exporting queue to the importing queue and then in reverse after
the GPU fill. The test verifies both waits, checks the original count and
rejects handles with the wrong type or insufficient rights.

`WxeVenusSemaphore(handle)` takes an independent reference to a binary
semaphore with wait and signal access. The ICD supports unnamed process-local
`OPAQUE_WIN32` binary payloads. Queue submissions with shared signals
synchronously drain the corresponding GPU semaphore and wait for completion
before releasing the Windows semaphore. This can stall the submitting
thread. Ordinary submissions retain the asynchronous renderer path.
Timeline semaphores cannot be exported or imported.

Vulkan renders on the host adapter. Mesa copies each completed image
through a host-visible staging buffer to a Win32 DIB and flushes GDI.
Long runs, large
swapchains and repeated allocations can exhaust the process mapping
budget. No cross-process memory or synchronization handle import is
provided. This probe does not establish Vulkan profile conformance.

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

Advanced GDI, DWM composition, hardware OpenGL, printer DCs and device-dependent
bitmap formats are later milestones.

## Windows of other processes

A process can address the windows of every process of the same user and session
(`kernel/src/syscall/windows/ui/peers.rs`, `win32/peers.h`).

- **Queries** (`IsWindow`, `GetWindowRect`, `GetClassName`, `GetParent`,
  `GetAncestor`, styles, thread and process) are answered by the kernel from the
  window state and the shared header. No code of the owner runs.
- **Messages** travel through a kernel mailbox. The owner's message loop takes
  them, also while it waits inside a call of its own, so calls can nest in both
  directions. `WM_COPYDATA`, `WM_SETTEXT` and `WM_GETTEXT` copy their buffers.
  Other messages with pointers fail with 50 when sent and 1159 when posted. If
  the owner ends, the sender's call returns 0. Programs of 32 and 64 bits reach
  each other. A 32-bit message loop learns together with its input that a call
  waits, so it asks the kernel nothing more.
- **Containment**: `CreateWindowEx` with `WS_CHILD` and a foreign parent, and
  `SetParent` from either side, put a window with its own native surface inside a
  window of another process. The kernel stores the relation. The host process
  announces it with `CMD_SET_EMBEDDED`, and the compositor asks the kernel for the
  place (`SYS_DESKTOP_SESSION` operation 7, compositor only), follows the
  containing window, clips to its area and keeps both together in the stack.

- **Lent children**: `SetParent` also accepts a child window while its own
  top-level window is hidden, one per host process. In 64-bit programs this
  includes the controls that the desktop draws, such as a drop-down list in a
  message-only window (`tests/compat/windows_parked_controls.c`). Mouse input over
  it goes to that child, not to the hidden window. `SetWindowPos`, `MoveWindow`
  and `ShowWindow` from another thread or process reach the owner as requests.
- Both widths can take part (`win32/foreign32.h` for 32 bits), checked by
  `windows_peer_windows.c` in all four combinations. Mouse input over a child that
  a 32-bit program lends still goes to its hidden window.

## Calls from other threads of the same program

Any thread may read and change a window of the program.

- **Read**: the window host keeps place, visibility and the enabled state of
  every child in the shared memory. The kernel answers `GetWindowRect`,
  `GetClientRect`, `ClientToScreen`, `ScreenToClient`, `IsWindowVisible` and
  `IsWindowEnabled` from there and does not ask the host.
- **Texts**: `SetWindowText` and `GetWindowText` send `WM_SETTEXT`,
  `WM_GETTEXT` and `WM_GETTEXTLENGTH` to the owner (`win32/window_text.c`).
- **Change**: `SetWindowPos`, `MoveWindow`, `ShowWindow`, `EnableWindow` and
  `RedrawWindow` with `RDW_UPDATENOW` run on the thread of the window
  (`win32/owner_requests.h`). `InvalidateRect` only marks the area and wakes it.

- **Paint now**: `UpdateWindow` sends `WM_PAINT` before it returns, for
  top-level windows and children alike.

The owner has to look for messages, as on Windows. Check:
`tests/compat/windows_other_thread.c`.

A 32-bit top-level window receives its first `WM_SIZE` and `WM_MOVE` before
`ShowWindow` or a visible `CreateWindowEx` returns (`win32/first_size32.h`). The
same size from the desktop is not reported again. Check:
`tests/compat/windows_layered.c`.

Not implemented: helper and message-only windows of other processes, handing the active title bar to the containing window
while an embedded one has the focus, and destroying embedded windows together
with their container (they are hidden).

## Number pad

Its digits and the decimal key arrive as `VK_NUMPAD0` to `VK_NUMPAD9` and
`VK_DECIMAL`, with their scan codes and the character of the keyboard layout.
Num Lock is `VK_NUMLOCK`. On PE32 and PE32+, `GetKeyState` and `GetKeyboardState`
report its toggle state. While it is off, the keys are cursor keys. On a US layout
the slash of the number pad is reported as the slash of the main block.
`windows_numpad.c` checks the codes with key presses in a guest.

### Caps Lock and Num Lock snapshots

Set `MINGW_INCLUDE` to the MinGW header directory and run
`bash tests/compat/build-pe-numpad.sh lock32.exe lock64.exe locks`.
Start each program with Caps Lock off and Num Lock on. Send two separate
key presses at each marker, releasing the first before the second.

| Marker | Keys | Expected input |
| --- | --- | --- |
| LOCK_CAPS_ON | Caps Lock, K | Uppercase K |
| LOCK_CAPS_OFF | Caps Lock, K | Lowercase k |
| LOCK_NUM_OFF | Num Lock, keypad 7 | VK_HOME |
| LOCK_NUM_ON | Num Lock, keypad 7 | VK_NUMPAD7 and character 7 |

The probe compares the low bit from `GetKeyState` and the corresponding
byte from `GetKeyboardState` before input and after each step. Bits 0 and
1 flag a mismatch in these calls for Caps Lock, bits 2 and 3 for Num Lock.
Each bit accumulates across the five snapshots. The 256-byte array has
a guard on each side. Other failures exit with 256 plus the source line.

On 29 December 2026 both programs received the expected input on clean
`6fe6ecbe7f40` (0.6.8375, offline, four vCPUs, 4 GiB). PE32+ exited 0.
PE32 exited 15, with at least one mismatch in every group. The PE32
implementation in `win32/messages.c` returned the down bit but discarded
the toggle bit. `win32/window_misc32.h` also built each array byte from
the down state alone. Scroll Lock and Word were outside this test (#1090, #2658).

### Scroll Lock delivery and toggle bits

Build with `bash tests/compat/build-pe-numpad.sh scroll32.exe scroll64.exe scroll`.
Run each executable with Caps Lock off. Send Num Lock at both
`LOCK_NUM_FIRST` and `LOCK_NUM_SECOND`, then Scroll Lock at
`LOCK_SCROLL_FIRST` and `LOCK_SCROLL_SECOND`. After each lock key,
release it and type a lowercase k. The probe checks the K down and up
messages and the translated character, and requires both Num Lock
messages in each control interval.

For each Scroll Lock press the probe records missing `VK_SCROLL` down
and up messages in bits 0 and 1. Bits 2 and 3 record a wrong toggle
bit in `GetKeyState` and `GetKeyboardState` respectively. The second
press uses bits 4 through 7 in the same order. Both APIs should invert
their initial low bit on the first press and restore it on the second.

On 29 December 2026 both programs exited 63 (0x3f) on clean
`6fe6ecbe7f40` (0.6.8375, offline, four vCPUs, 4 GiB). QEMU accepted
all 16 key requests with a 50 ms hold. Both Num Lock controls and all
four K checks passed in each program. Neither program saw a Scroll Lock
down or up message in either interval. Both toggle bits remained at
their initial values. The test stops each interval at the K check and
does not by itself locate the loss (#2659).

For a native control, build with
`bash tests/compat/build-native-lock-keys.sh lockkeys` using the anyOS
toolchain and host anyelf. Start `lockkeys` in the same guest configuration.
Once its window appears, press and release Num Lock twice, Scroll Lock
twice and K once. The test passes each native key event through
`virtual_key` from `bin/wxeui/src/keys.rs`. Exit 0 requires two presses
and two releases for each lock key and all eight correct translations.

On the same clean build, T20247 exited 81. Both Num Lock presses and
releases mapped to 0x90, and the K release ended the test. The native
window received two presses and two releases with code 0x46. None
mapped to `VK_SCROLL` (0x91). The translator then had an explicit entry for
0x45 and none for 0x46. This reproduces a translation gap in isolation.
The native probe does not exercise the Windows message queue or show
whether adding the mapping would also correct the toggle bits.

### Lock-key retest on 1 January 2027

All four Windows probes exited 0 on the same offline QEMU guest
(`5647ae911d`, kernel 0.6.10572, PS/2 translated set 1). In PE32 and
PE32+, the Caps Lock and Num Lock probes passed all five snapshots,
including uppercase and lowercase K and the keypad 7/Home transition.
The Scroll Lock probes received both down/up pairs and both Num Lock
controls. `GetKeyState` and `GetKeyboardState` agreed on all three
toggle bits. Scroll Lock returned to its initial state after the second
press (#2658, #2659).

Each marker received two separate key presses with a 50 ms hold.
This run did not exercise held-key repeat, Break, physical keyboards,
LEDs or Word.

### Down and toggle bits on the same key

Build with `bash tests/compat/build-pe-numpad.sh held32.exe held64.exe held`
and the same MinGW headers. Start with Caps Lock off and Num Lock on.
At `LOCK_CAPS_ON` and `LOCK_CAPS_OFF`, press Caps Lock. At `LOCK_NUM_OFF`
and `LOCK_NUM_ON`, press Num Lock. For each press, wait for
`LOCK_RELEASE` before releasing that key. Do not send K or keypad 7.
With QMP, use separate `input-send-event` calls for the two edges.

After each key message the probe checks the sign and low bit of
`GetKeyState`, the corresponding byte of `GetKeyboardState` and guards
around its 256-byte array. For each lock, bits 0 and 1 of the result
record discrepancies in the two calls on press, bits 2 and 3 on release.
Num Lock uses the upper nibble. A guard or protocol failure exits with
256 plus the source line.

On 1 January 2027 both probes exited 0 on a fresh offline overlay of
`5647ae911d` with emulated PS/2 input. Each issued four release requests.
This checks individual transitions, including a key held down while its
toggle bit is clear. It does not test auto-repeat (#2658).

## Pointer of games

A game with a free camera hides the pointer, clips it to its window and puts
it back to the middle after every motion. WXE cannot move the pointer of the
desktop. `SetCursorPos` instead asks the compositor for relative motion once
all three conditions hold. The program then sees a pointer of its own: raw
input carries the motion, `WM_MOUSEMOVE` and `GetCursorPos` the position
inside the clip. Turning does not end at the edge of the screen. The pointer
returns to the desktop when the program shows it, ends the clip or loses the
focus. `windows_pointer_lock.c` needs relative mouse motion from outside,
such as `input-send-event` of QEMU.

On Win64 a foreground window with keyboard focus can also reposition a
hidden pointer inside its client area without clipping or capture. WXE
keeps an offset for the owning thread. Each new position is relative to
the latest native point. Legacy mouse messages and `GetCursorPos` include
the offset while raw input keeps the original motion. Showing the pointer
or losing focus ends this translation. The desktop pointer still moves
and can reach the edge of the window.

Build `tests/compat/build-pe-pointer-lock.sh hide.exe hidden` for the
stationary check. For `motion.exe motion`, move the pointer inside the
window at the base prompt, then ten pixels right at each step prompt.
The test compares both input paths across two successive recenters.

When a game changes the clip during relative input, `GetCursorPos` immediately
returns a point inside the new bounds. The right and bottom edges are exclusive.
Expanding the clip keeps the adjusted position. The Win64 focus probe checks
both changes before the first movement (#2719).

Run `bash tests/compat/build-pe-focus.sh clip32.exe clip64.exe --clip`
to check clipping with a focused child in both widths. Run each executable
with a stationary mouse. It checks the child handle before and after the
clip, rejects a rectangle outside the desktop and compares all four edges
with their original values after release. A nonzero exit identifies the
failed line in `windows_focus.c`.

Win64 also supports raw mouse input without a clip. A focused foreground
window that receives raw mouse input can repeatedly set the hidden pointer
to the center of its client area. When two such calls leave the same offset
from the physical pointer, WXE asks the compositor for relative motion.
Individual warps still use a local offset. After a focus change the window
must establish the request again. Showing the cursor, changing the raw
mouse target or taking Win32 capture ends this mode.

Build the `edge` variant of `build-pe-pointer-lock.sh` and pass its executable
to `windows_pointer_focus.py --edge --probe`. On a 1024-pixel desktop the
probe requests 3000 units in each direction before and after Alt+Tab.
Each sweep starts with an isolated 100-unit move. Both `WM_MOUSEMOVE`
converted to screen coordinates and `GetCursorPos` must report the client
center plus that move. This checks the transition from the initial desktop
fallback to the first native pointer sample. The probe then shows the cursor and checks free movement using both the window
message and the position returned by `GetCursorPos`.

The `edge-remove` build uses the same `--edge` sequence. A worker removes
the raw mouse registration with `RIDEV_REMOVE` while the cursor stays
hidden. After the worker exits, the owner pumps messages for 200 ms.
The probe checks that the two moves produce no more raw input and that
the virtual positions differ by 40 pixels before showing the cursor.
This tests release after native event processing. It does not measure
release latency or the physical pointer position.

Cursor and modifier calls name no window. They apply to the window with the
keyboard, not to the newest one, which is often a hidden helper.

`RIDEV_DEVNOTIFY` is accepted. The mouse and the keyboard arrive once after
the registration and never leave.

`RIDEV_NOLEGACY` works for the mouse and the keyboard on both architectures.
Such a program gets `WM_INPUT` and no `WM_KEY*`, `WM_SYSKEY*`, `WM_CHAR` or
mouse messages. `GetAsyncKeyState` still reports the keys. Raw input also
carries Alt and F10. `RIDEV_CAPTUREMOUSE`, `RIDEV_APPKEYS` and
`RIDEV_NOHOTKEYS` are accepted without an effect of their own, because the
desktop decides about activation and shortcuts. `RIDEV_PAGEONLY` and
`RIDEV_EXCLUDE` are refused with `ERROR_NOT_SUPPORTED`. Test:
`tests/compat/windows_raw_only.py`.

## Sizes set after the creation

A resizable window with a title bar that a program enlarges beyond the work
area is fitted between the menu bar and the dock.


Every window with a caption can grow up to the size of the screen, also
without a resize frame. If a program asks for more, WXE cuts the size as
Windows does, unless the window is a popup or child without such a frame.
WXE does not send `WM_GETMINMAXINFO` for this. `windows_window_size.c`
checks it.

## Popups with a title bar

A window with `WS_POPUP` and the whole `WS_CAPTION` has the same frame as a
normal window: the client area is smaller than the window by what
`AdjustWindowRectEx` adds. Qt creates its windows like this. A 64-bit program
can take the frame away in `WM_NCCALCSIZE`. Popups without a title bar, such as
menus and tooltips, have no frame. `windows_window_size.c` and
`windows_caption.c` check it.

## WM_MOVE of top-level windows

`DefWindowProc` answers `WM_WINDOWPOSCHANGED` with `WM_MOVE` when the position
changed, also while the window is hidden. The message carries the origin of the
client area. Qt keeps the position of a window from it and uses it again for
the next size. `WM_SIZE` of a top-level window comes from the desktop.
`windows_window_size.c` checks the position.

## Group boxes and labels on the program's background

Labels and group boxes lie on what the program painted. If the text color of
the theme would not be readable there, labels turn dark or light, and the
group box takes the color of the background with a faint edge instead of the
card color of the theme.

All other controls, also disabled ones, take the light or dark appearance
that belongs to the background (`Control::set_appearance` of anyUI).

## Classes derived from the native controls

A program can register a class of its own with the procedure and the size of a native one, for example of `BUTTON` or `EDIT`. Delphi and Inno Setup do this for all controls. The window is then a native control, and messages that the program passes on with `CallWindowProc` reach it. For 64-bit programs see `win32/derived64.h`, the test is `windows_derived_controls.c`.

- A list box without strings and without owner drawing is a plain list box.
- The identifier of a child window can be changed with `GWL_ID`. In a 64-bit program, `GetDlgItem` does not find a native control by its new identifier yet.
- 32-bit programs get no `WM_SETFOCUS` and `WM_KILLFOCUS` yet ([#2402](https://github.com/brianmayclone/anyos/issues/2402)).

## Background of 32-bit windows

`BeginPaint` sends `WM_ERASEBKGND`, and `DefWindowProc` fills the window with the brush of its class. A class without a brush keeps its pixels, and `fErase` then tells the program to do it. A picture from Direct3D 9 or a `StretchDIBits` over the whole window counts as drawn, so the background never covers it. See `win32/erase32.h`, the test for both widths is `windows_erase.c`.

## Size of a window at once

`SetWindowPos` returns after the window procedure got `WM_SIZE`, also while the window is hidden. Programs place their controls in this message and read the positions right after the call. The later report of the desktop with the same size is left out. See `win32/size_report.h`, the test is `windows_size_at_once.c`.

A window with a caption and no client area, such as the hidden main window of a Delphi program, is not shown on the desktop.

## Bitmap sections

`CreateDIBSection` takes 1, 4, 8, 24 and 32 bits per pixel, with the first or the last row first. Sections of up to 8 bits have a color table. The fourth byte of 32-bit sections is kept: a copy from one section to another takes it along, a copy from any other surface writes 0, as in Windows. Tests: `windows_dib_layouts.c`, `windows_dib_colors.c`.

## Resources of program files

`BeginUpdateResource`, `UpdateResource` and `EndUpdateResource` write a new resource section into a program file. Data behind the last section stays. See `win32/resource_update.c`, the test is `windows_resource_update.c`.

## Icons and types of files

`SHGetFileInfoW` (PE32 and PE32+, `win32/file_info.c`) looks for an icon in this
order:

1. the file itself, for programs, screen savers and `.ico` files,
2. the `DefaultIcon` that a program registered for the extension,
3. the icon of anyOS for this kind of file.

WXE copies the icons of anyOS to `C:\Windows\WXEIcons` when it prepares drive C.
With `SHGFI_SYSICONINDEX` the function returns the system image list. The large
and the small list use the same index for the same icon. Each process has its own
lists with at most 256 icons.

The type is the description that a program registered, otherwise the extension,
for example `TXT File`. `SHGFI_ADDOVERLAYS`,
`SHGFI_OPENICON` and `SHGFI_SELECTED` are accepted but do not change the icon.
`SHGFI_LINKOVERLAY` and other options fail with `ERROR_NOT_SUPPORTED`.

`tests/compat/windows_long_menu.c` opens a context menu with 120 entries. It has
to stay in the work area and return the last entry. After the wheel, Enter takes the
entry under the mouse, or none.
