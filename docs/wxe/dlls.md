# WXE DLL Surface

Windows console programs normally call Win32 APIs exported from DLLs, not raw
kernel syscalls. WXE therefore needs real PE DLLs in the WXE root and a clear
routing rule from those DLLs down to the anyOS kernel.

## PE32 invalid parameter handlers

The built-in CRT provides process-wide and thread-local invalid parameter
handlers. A thread with no handler of its own uses the process handler.
`_invalid_parameter` forwards all five arguments. Its no-info variant passes
zeros. A returning handler allows execution to continue unless the caller
used `_invalid_parameter_noinfo_noreturn`. That entry point terminates the
process with `0xc0000417` after the handler returns. Calling `_invoke_watson`
directly skips the handler.

Build the [PE32 probes](../../tests/compat/windows_invalid_parameter32.c)
with `bash tests/compat/build-pe-invalid-parameter32.sh build/invalid`.
Run each executable separately with `wxe run --status` after `wxe setup`.

| Executable | Expected exit | Checks |
| --- | --- | --- |
| invalid32.exe | 0 | API-set lookup, imports, handler exchange, worker isolation and restoration |
| invalidend32.exe | 3221226519 | Prints `INVALID handler` once before termination |
| watson32.exe | 3221226519 | Direct termination without the installed handler |
| unset32.exe | 3221226519 | No handler installed |

Dynamic lookup recognizes `api-ms-win-crt-runtime-l1-1-0.dll`. The test
also checks rejection of the invented version ending in `1-1-99.dll`.
These probes call the validation entry points directly. They do not cover
validation inside other CRT functions.

## Win64 calendar storage across threads

For [#1290](https://github.com/brianmayclone/anyos/issues/1290), build the
[same probe](../../tests/compat/windows_calendar_threads.c) with two import
routes using `bash tests/compat/build-pe-calendar-threads.sh timeapi.exe timeucrt.exe`.
After `wxe setup`, run each executable with `wxe run`. The first imports
`_localtime64` and `_gmtime64` from `api-ms-win-crt-time-l1-1-0.dll`,
the second from `ucrtbase.dll`.

The main thread keeps its epoch result while a worker converts the leap
day of 2000. Two events let the main thread replace its own result with
the last second of 3000 before the worker checks its leap day again.
Each thread must reuse its own buffer across both functions. The test
checks all nine calendar fields using WXE's UTC local time.

On 29 December 2026 both workers returned 37 and both programs exited 0
on clean offline anyOS 0.6.8685 (`5ba6077909d8`). This test covers the
calendar functions used for replay directories. It does not start a
0 A.D. match or write a replay.

## Narrow UCRT duration formatting

For [#1294](https://github.com/brianmayclone/anyos/issues/1294), run
`bash tests/compat/build-pe-crt-checked.sh general64.exe general32.exe`.
After `wxe setup`, run both executables with `wxe run`. The
[checked CRT probe](../../tests/compat/windows_crt_checked.c) calls
`__stdio_common_vsprintf_s` through `ucrtbase.dll` with a native
`va_list` on each architecture.

Checks 60–66 expect `2.5 0.0001 1e-05 1E+03 2.50 1e+01` in exactly
34 bytes including the terminator. Rounding 999.5 to three significant
digits switches to scientific notation. With only five bytes for
`1e-05` and its terminator, the function must return −1, clear the
first byte and set errno to 34. Both calls check the byte immediately
beyond the supplied capacity.

On 29 December 2026 both programs exited 0 on clean offline anyOS
0.6.8685 (`5ba6077909d8`). The probe covers the formatter used by
0 A.D. during map loading. It does not exercise the game itself.

## Counted UCRT floating-point input

The same [checked CRT probe](../../tests/compat/windows_crt_checked.c)
covers the numeric conversion behind [#1302](https://github.com/brianmayclone/anyos/issues/1302).
Checks 70–79 pass `16.0 -2.5e2` to `__stdio_common_vsscanf`. With a
nine-byte input limit, `%f %lf%n` reads 16 and −2.5. At eleven bytes,
`%*f %lf%n` reads −250. Limiting the second field to four characters
excludes the exponent again. The three consumed lengths are 9, 11 and 9.
For `8.5 icon` only the first assignment succeeds. The previous double
and the guards after both destinations must remain unchanged.

On 29 December 2026 both PE32 and PE32+ returned 0 on clean offline
anyOS 0.6.8685 (`5ba6077909d8`). This checks numeric input independently
of the XML library, schema validation and map loading in 0 A.D.

## Media Foundation imports

Build `cn32.exe` and `cn64.exe` with
[`build-pe-crt-numbers.sh`](../../tests/compat/build-pe-crt-numbers.sh)
and an existing output directory. After `wxe setup`, run both with `wxe run`.
The [probe](../../tests/compat/windows_crt_numbers.c) imports functions from
`mfplat.dll`, `mfreadwrite.dll` and `mfplay.dll` at load time (#7).

Checks 12–14 and 22–27 cover WXE's current fallback behavior.
`MFStartup` and the four creation calls return `E_NOTIMPL`. The latter
clear a supplied output pointer. Missing required output pointers give
`E_POINTER`, while the optional player output may be omitted.
`MFShutdown` returns zero. The test checks these calls individually
even after startup fails.

On 29 December 2026 both programs exited 0 on the offline clean guest
0.6.8375 (`6fe6ecbe7f40`). This confirms the import and error paths.
Media playback and application behavior remain untested by this probe.

## GDI+ window text

Build [windows_gdip_rows.c](../../tests/compat/windows_gdip_rows.c) with
both MinGW targets using `-Os -static -lgdiplus -lgdi32 -luser32`. Run each
after `wxe setup` at 100% scale. At `GdipRows ready`, capture the screen and
compare three 320×60 rows starting at (100, 100). Each draws the same red
24-pixel sans-serif text on black, including letters with descenders.

1. Draw on a memory DC backed by a top-down DIB and copy it with `BitBlt`.
2. Draw on a window DC obtained by the caller.
3. Draw using `GdipCreateFromHWND`, which obtains a window DC internally.

On 29 December 2026 both programs exited 0 on clean anyOS 0.6.8375
(`6fe6ecbe7f40`, offline VGA). All six RGB rows were identical. Each
contained 933 pixels with red above 128 and green and blue below 64.
The existing `build-pe-gdip-text.sh` tests also returned 0 in both widths.

The program calls `GdiFlush` explicitly. The screen check is separate from
the exit status. All routes share text drawing code, so agreement alone
cannot establish correct font metrics or explain the launcher in #2392.

### GDI+ image text

Run the same two programs with the argument `image` (#2632). They use
`GdipCreateBitmapFromScan0` and `GdipGetImageGraphicsContext` to draw
directly into a 320×60 ARGB bitmap. The caller supplies no device context.
Each process tries strides of +1296 and −1296 bytes, starting at opposite
ends of the buffer. After releasing the graphics object and bitmap, the
test checks the original storage, including 16 padding bytes per row.
It compares the second image with the first in logical row order.

On clean 0.6.8375 (`6fe6ecbe7f40`) both strides gave the following results
per image on 29 December 2026.

| Program | GdipDrawString status | Changed pixels | Opaque red pixels above 128 | Process exit |
| --- | ---: | ---: | ---: | ---: |
| PE32 | 6 | 0 | 0 | 3 |
| PE32+ | 0 | 1,416 | 919 | 0 |

Neither process changed any padding or pixels outside the layout rectangle.
The two Win64 images matched exactly. Exit bits 1 and 2 flag failures for
positive and negative stride respectively. The original PE32 implementation
returned `UNSUPPORTED` for image targets. Both images stayed black.

PE32 now uses the Win64 temporary top-down DIB for bitmap text. It copies
the image into the DIB, draws, validates the selected bitmap and copies
changed pixels back in logical row order. The caller retains ownership of
the image. Each draw traverses the full bitmap twice.

Run each row program with `stress` for 40 pairs of opposite strides. This
exceeds the 32 PE32 DC slots even if only one direction leaks a DC per pair.
The test checks every image and prints the first and last pairs and any
failures. A zero exit does not rule out other resource leaks.

Two fresh offline overlays on the same clean base used identical test
binaries. With only the Win64 helper extraction, PE32 exited 3 in both
`image` and `stress`. With the fix, all eight processes exited 0. Both
widths reported 1,416 changed pixels and 919 red pixels per image in
`image`, with no guard or row comparison failures. Both stress runs
completed 40 pairs without a failure.

The window and memory DC controls passed again in both widths. Their RGB
screen measurements use a different color threshold. This test does not
establish which drawing route the launcher uses.

## Truncated executable paths

On 29 December 2026 the offline anyOS 0.6.8213 guest at `74d217130575`
ran both programs built by `tests/compat/build-pe-module-path.sh DIRECTORY`.
They query the main executable by both a null handle and its image base,
using an ASCII path. For each capacity from one through the full length
plus one, both APIs returned the expected length, copied the expected
prefix, terminated it and preserved the guard beyond the buffer.

| Program | GetModuleFileNameA on truncation | GetModuleFileNameW on truncation | Exit |
| --- | --- | --- | --- |
| PE32 | 122 | retained 702 | 170 |
| PE32+ | retained 701 | retained 702 | 255 |

Each four-bit group records retained errors for A and W at capacity one
(bits 0 and 1) and at one or more larger short capacities (bits 2 and 3). The upper
group covers the explicit image base. The expected exit is zero (#2605).
At capacity one the wide call returned one with only a NUL in the buffer.
A caller retrying only on error 122 can therefore accept an empty path.

The kernel's `module_filename_of` truncated and returned the smaller of
length and capacity without setting the error. Since then it sets 122. PE32 `ansi_kernel32.c`
sets 122 in its own conversion path. The probe did not trace The Powder
Toy (#2584), test arbitrary DLL handles or exercise shell activation.

### Growing the executable path buffer

On 29 December 2026 a fresh offline guest on clean anyOS 0.6.8375
(`6fe6ecbe7f40`, four vCPUs, 4 GiB, VGA) repeated the original test with
the installed WXE. PE32 returned 170 and PE32+ returned 255 again.

Run `tests/compat/build-pe-module-path.sh DIRECTORY retry` for two
additional programs. They start with one byte for A or one UTF-16 unit
for W, set last error to zero before each call and double the capacity
on each retry. Both use a null module handle and compare against a
separate full-size read. The first loop retries when the return value
equals the capacity. The second retries only on error 122.

| Program | Retry on length, A / W | Retry on error 122, A / W | Exit |
| --- | --- | --- | --- |
| retry32.exe | complete / complete | complete / empty | 2 |
| retry64.exe | complete / complete | empty / empty | 3 |

Bits 0 and 1 identify an empty first result in the error-based A and W
loops respectively. Each empty result required a return of one, a NUL
at index zero, an unchanged guard and last error zero. Other unexpected
results have separate exit codes above 300. All four programs failed
their zero-exit expectation. Two desktop stalls of 407 and 433 ms were
logged before the first result. This tests the retry policies in isolation.

### Executable and kernel32 handles

On 29 December 2026 a fresh offline overlay of the same clean 0.6.8375
image repeated the four checks above (170, 255, 2, 3). Build the
additional pair with `bash tests/compat/build-pe-module-path.sh DIRECTORY dll`.
Run `dllpath32.exe` and `dllpath64.exe` from `/System/bin` after WXE setup.

| Program | EXE A | EXE W | kernel32 A | kernel32 W | Exit |
| --- | --- | --- | --- | --- | --- |
| dllpath32.exe | 122 | retained 702 | 122 | 122 | 10 |
| dllpath64.exe | retained 701 | retained 702 | retained 701 | retained 702 | 255 |

The low four bits cover the explicit image base and the high four cover
a distinct handle whose full path ends in `kernel32.dll`. The table
applies to **every** short capacity, including the path length without
space for a terminator. A change in error behavior between capacity one
and any other short capacity would exit with 316 or 317. The full fit
also passed the length, content, terminator and guard checks.

PE32 handles the kernel32 path locally in `provider_filename` in
`win32/runtime.c`, which sets error 122 on truncation. All six programs
still failed the zero-exit check. The guest logged a separate 948 ms
desktop stall. Other DLLs remain untested here.

### Windows-1252 executable names

Build with `bash tests/compat/build-pe-module-path.sh DIRECTORY ansi`.
Install `ansi32.exe` and `ansi64.exe` in `/System/bin` and place copies at
`C:\grün€32.exe` and `C:\grün€64.exe` respectively. Run each ASCII-named
parent with WXE. It starts the matching copy via `CreateProcessW` with
the command line `probe.exe #` and returns the child's exit code.

On 29 December 2026 both children started on a fresh offline 0.6.8375
overlay of `6fe6ecbe7f40`. Each checked code page 1252 and the full
UTF-16 image path. Both the null handle and the explicit image base
returned the correct prefixes, lengths and NULs without touching the
guard at every capacity from 1 through 15. A returned bytes 0xFC and 0x80
for ü and € respectively. W returned U+00FC and U+20AC.

PE32 returned 170 and PE32+ returned 255. Every short capacity retained
the old error for W in both widths and A in PE32+. PE32 A set 122.
The six ASCII controls repeated 170/255, 2/3 and 10/255. All eight
programs failed the zero-exit check. A separate 434 ms desktop stall
was logged. This covers single-byte encodable characters only.

## Retained window DC and BitBlt

On 29 December 2026 an offline anyOS 0.6.8213 guest at `74d217130575`
used the eleven WXE graphics files from `3c4ba1bc25` in a private overlay.
We checked the source hashes before injection. The guest used four vCPUs,
4 GiB RAM and a 1024 × 768 VGA display.

Run `tests/compat/build-pe-dib-layouts.sh DIRECTORY pump` and repeat with
`window` in a separate directory for the explicit `GdiFlush` control.
Each program holds a display DC on a visible 640 × 400 popup with
`CS_OWNDC`. It selects a top-down 32-bit DIB into a memory DC only during
each `BitBlt` with `SRCCOPY` and restores the previous bitmap immediately.
After each copy and after `ReleaseDC`, it pumps messages with `PeekMessageW`
and `DispatchMessageW` for 1.5 seconds before the capture marker.

The first pattern has 128,000 pixels each of RGB #D84028 above and #2068C0
below. The second copy uses a solid #F0C030 source but replaces only the
128 × 80 rectangle starting at (96, 48). We compared all 256,000 pixels at
screen origin (80, 90) against the expected pattern at each marker.

| Mode, both PE32 and PE32+ | DIB_FULL | DIB_PARTIAL | DIB_RELEASED |
| --- | --- | --- | --- |
| pump | solid RGB 30/30/30 | solid RGB 30/30/30 | exact second pattern |
| window | exact first pattern | exact second pattern | exact second pattern |

All four processes exited zero. The exit checks API results only.
The four dark captures failed the visual comparison. Releasing the DC
made the final pattern visible in both widths. The synthetic window does
not establish which calls the ClassiCube launcher made (#1406).

### Display DC readback before release (#2609)

A separate run on the same guest configuration used the `readback` mode
of the same build script. It omits `GdiFlush` and reads the destination
window DC with `GetPixel` after restoring the source bitmap. It checks
two inside corners of the partial copy, four points immediately outside
its edges and two points across the horizontal colour boundary. Each
check runs before and after the 1.5-second message loop for each copy.

Both PE32 and PE32+ passed all 32 reads per process and exited zero.
At both pre-release markers all 256,000 screen pixels were still RGB
30/30/30 in each width. After `ReleaseDC` both captures matched the full
second pattern. The destination already held the expected colours at
the sampled points while the display still showed the background.
This test uses the window's own thread and does not exercise a second
thread, a paint callback or a game.

The `blocking` variant replaces the pre-capture polling loop after each
copy with `GetMessageW` until the window receives its own `WM_TIMER`
(requested interval 1,500 ms). It dispatches intervening messages and
kills the timer before checking the same eight destination pixels again.
The two-second hold after each capture marker still uses `PeekMessageW`.
Both widths passed all 32 reads and exited zero. All four captures before
release were solid RGB 30/30/30 and both captures after release matched
the second pattern. The timer verifies message delivery, not the duration
of a particular wait.

### Pending frames at message retrieval (#2609)

The private WXE 0.6.8378 build (`8e1c02294826`) presents changed display
surfaces before looking for a message, including a peek that returns zero.
`GetMessageW` uses that same path. PE32 checks only the calling thread's
canvases. PE32+ marks surface indices in thread-local storage, then checks
the current slot, the last drawing thread and the dirty flag. Explicit
flush and release still work. These checks cover sequential use, not
simultaneous drawing by multiple threads on a shared DC.

On the same 0.6.8213 base and graphics set, both widths ran the `pump`,
`window`, `readback`, `blocking` and `isolation` modes. All ten programs
exited zero. A serial kernel warning interrupted the first PE32 timer
marker (PRIMARY_WIFI, 177 ms, #2563). That run failed the capture check.
A separate run of the same PE32 timer executable supplied its three
captures. All 39 client areas across the two runs matched pixel for pixel.

In `isolation`, the worker first polls an unused message number. The
display still shows the background on the first pass and the previous
pattern on the second. One empty peek by the drawing thread shows the new
image each time. The probe repeats the empty peek 32 times per pass.
The first four traced uploads (service `0x0115`) fell between the worker
and drawing-thread markers, twice per width. The trace limits these
messages to four. The separate PE32 timer run counted two uploads.

On PE32+ the window thread also changes one pixel to yellow and flushes.
A worker changes that pixel back to red and exits. The window thread
checks red in the DC, then polls. The display must keep yellow until
the next explicit flush. An earlier build without the writer check showed
red too soon. The final build kept yellow and subsequently showed red.

We repeated the comparison on the shared clean 0.6.8375 image at
`6fe6ecbe7f40` (SHA-256 prefix `8060068fb8e2`). The eleven WXE graphics
files in its sysroot matched the previous set. The overlay replaced WXE
and added the test executables. Both default bitmap layout tests and all
ten window tests exited zero. All 39 captures matched in a single run.
The cumulative BLIT count reached 22 before the last process exited, consistent
with two copies per window test plus two explicit one-pixel updates in
the PE32+ isolation test. A separate PRIMARY_WIFI warning (177 ms)
occurred during that run (#2563). These results cover the synthetic
window, not an application launch or simultaneous drawing to one DC.

After moving the Win64 helper into `gdi_pending.h`, we rebuilt WXE with
the same version number. Its SHA-256 prefix changed to `beb35fdc839c`.
We ran all twelve programs again on the shared clean image. All twelve
exited zero, all 39 screen areas matched and the BLIT counter again
reached 22. The desktop reported four stalls of 481–814 ms. This run
checks content and ordering only. It does not measure frame latency.

### A window that grows under a kept DC (#2804)

The kernel only takes a frame that has the present size of its window. A
program that keeps the DC of a window and never calls `BeginPaint` used to
keep the old size too, so every later frame was refused. A copy that reaches
beyond the stored pixels, and a refused frame, now fit them to the client
area first. A thread that presents under the lock of the window, as DXGI does,
still loses that one frame and fits the next. A minimized window keeps its pixels. SDL draws like this, and so
does the loading window of Steam.

[windows_kept_dc.c](../../tests/compat/windows_kept_dc.c) removes the frame of
a window, whose client area then grows to 700×440, and copies two pictures.
[windows_kept_dc.py](../../tests/compat/windows_kept_dc.py) checks the screen.
Without the change both pictures were missing at all four points. The probe
covers PE32+ only.

## Layering

```text
Windows PE application
  -> Win32 / CRT DLL exports
     -> kernelbase.dll / kernel32.dll user-mode compatibility code
        -> ntdll.dll NT wrappers
           -> WXE NT syscall dispatcher in the anyOS kernel
```

Only `ntdll.dll` should contain syscall stubs. Higher-level DLLs should stay in
user space unless a specific operation truly belongs in the kernel.

## DLL Location

The default Windows system directory is:

```text
C:\Windows\System32
```

Backed by:

```text
/System/var/wxe/drive_c/Windows/System32
```

`wxe init` creates the directory and installs the WXE-owned DLL set there as
generated PE32+ DLL images.
It also writes route manifests under:

```text
/System/var/wxe/db/nt-services
/System/var/wxe/db/dll-routes
/System/var/wxe/db/ui-routes
/System/var/wxe/db/anyui-bindings
```

Those manifests are the build and loader contract for generated WXE DLLs. They
do not claim that every route is executable yet; they keep the surface explicit
so unsupported imports fail by name instead of through vague loader crashes.
`ui-routes` names the Win32 exports, while `anyui-bindings` pins the concrete
libanyui exports used by the WXE UI backend.

## Loading large libraries (PE32+)

All processes share one copy of a DLL at one address (`loader/windows/shared.rs`). Up to three large
sections (256 KiB or more, never written) stay in the file until a process touches them, for example the
code (`gaps.rs`). The loader reads the rest at once: headers, imports, exports, TLS and relocations. If
one of these lies in such a section, or the file cannot be read later, the whole DLL is loaded as before.

The header of the .NET runtime (directory 14) is different: compiled .NET libraries (`*.ni.dll`) have it on
the first page of a very large code section. Only its pages are loaded, the larger part next to them stays in
the file (`largest_without` in `gaps.rs`).

- Pages come through `fs/vfs/mapped.rs`, which moves the addresses in them (`Layout::library`) and keeps
  them for the next process. A fault reads and maps up to 64 KiB.
- `VirtualQuery` knows the protection of pages that are not loaded. `VirtualProtect` loads its range first.
- Before somebody opens the file for writing or cuts it off, the rest is loaded (`mapped/library.rs`), so
  a running program keeps the content it has started with.

Test: `tests/compat/windows_late_library.c`, part of `run.py`.

## First DLL Set

Tier 0 console programs need a small but coherent DLL surface:

| DLL | Role |
| --- | --- |
| `ntdll.dll` | NT syscall stubs, loader helpers, PEB/TEB helpers, RTL string/heap primitives |
| `kernelbase.dll` | Main Win32 implementation layer for file, console, process, memory and time APIs |
| `kernel32.dll` | Compatibility exports and forwarders into `kernelbase.dll` |
| `msvcrt.dll` | Legacy C runtime surface for simple MinGW/MSVC-style programs |
| `ucrtbase.dll` | Modern Universal CRT subset |
| `vcruntime140.dll` | Minimal MSVC runtime support, mostly forwarding/stubbing at first |
| `api-ms-win-core-*.dll` | Api-set forwarder DLLs resolving to `kernelbase.dll`/`ntdll.dll` |
| `advapi32.dll` | Minimal stubs for identity/registry probes used by CRTs |
| `shell32.dll` | Minimal stubs for command-line parsing helpers if imported. `ShellExecute(Ex)` starts `.exe` files and opens [web pages](#web-pages) |
| `user32.dll` / `gdi32.dll` | Explicit GUI stubs that return unsupported for Tier 0 |
| `win32u.dll` | User/GDI kernel-call boundary for the later anyOS compositor bridge |
| `comctl32.dll` / `comdlg32.dll` | Common-control/dialog imports, explicit stubs until GUI tier |

Do not silently pretend GUI APIs work. For console acceptance, GUI DLL imports
may be satisfied only when the called exports fail predictably.

## Export Routing Rules

The import resolver must support:

- named imports
- ordinal imports where WXE DLLs intentionally export stable ordinals
- export forwarders, for example:
  - `kernel32.dll!CreateFileW -> kernelbase.dll!CreateFileW`
  - `api-ms-win-core-file-l1-1-0.dll!CreateFileW -> kernelbase.dll!CreateFileW`
- delay-load imports later, after the first static import path is stable

Missing DLLs and missing exports must stop process launch with a diagnostic:

```text
wxe import: missing export kernel32.dll!GetConsoleMode for C:\Tools\app.exe
```

## Building WXE DLLs

WXE DLLs must be PE/COFF images because Windows applications import PE export
tables. There are two acceptable implementation paths:

1. Generate minimal PE DLLs with a host tool such as `buildsystem/wxedll`.
   This keeps the build self-hostable and avoids depending on a MinGW toolchain.
2. Build from C/assembly with a cross PE toolchain only if that dependency is
   made optional and the generated DLLs can still be reproduced by anyOS tools.

The active first path is the PE DLL generator in `libs/libwxecore/src/wxedll.rs`:

- reads a manifest of exports and forwarders
- emits `.text` and `.edata`
- emits syscall stubs for `ntdll.dll`
- emits indirect thunks for kernelbase/kernel32 APIs
- produces deterministic DLLs for `/System/var/wxe/drive_c/Windows/System32`

The current generator emits `.text` and `.edata`, WXE-owned `ntdll` syscall
stubs, PE export forwarders, Win32 wrappers for the first console calls
(`ReadFile`, `WriteFile`, `CloseHandle`, `Sleep`, virtual memory and simple
heap routes), and explicit fallback stubs for routes whose user-mode
implementation is not wired yet. It is intentionally deterministic and runs
from `wxe init` so a repaired WXE root can recreate the DLL set without shipping
Microsoft DLLs.

The kernel WXE loader maps these generated DLLs from the WXE `System32`
directory, resolves named and ordinal imports, follows PE forwarder exports such
as `kernel32.WriteFile -> kernelbase.WriteFile`, patches the process IAT, then
protects sections according to their PE flags. For other DLLs the loader
also searches the executable directory. It rejects preferred-base collisions.
Each PE image gets independent static TLS storage on the initial thread.
The startup sequence runs dependency callbacks and DLL process attach
functions in user mode before the executable entry point.

`LoadLibraryA/W` can attach plugins whose dependencies are already resident.
These calls use the process module table and a user-mode initialization
function. In a PE32 process, the last
`FreeLibrary` unloads a DLL. Win64 DLLs stay mapped until process exit. Relocation of
conflicting images remains open.

`CreateThread` and `_beginthreadex` use the anyOS scheduler. Each worker
gets a TEB in GS, a guarded stack, its own static TLS templates and a
separate value for every allocated Win32 TLS index. Workers can start
suspended. The user-mode entry code invokes TLS and DLL callbacks before
the thread function. On Win64, returning from that function, calling
`ExitThread` and calling `_endthreadex` all run fiber cleanup and invoke
the startup callbacks in reverse order for thread detach. This gives
destructors access to static TLS until the kernel releases worker storage.
The [TLS fixture](../../tests/compat/windows_dll.c) checks both explicit
exits and normal return. This check does not cover forced termination,
`FreeLibraryAndExitThread` or callbacks registered by a later plugin load.

`CreateFileMappingA/W` supports unnamed read-only and read/write file
sections up to 128 MiB. Views of the same section share frames and use
64 KiB aligned offsets. A view remains usable after both handles close.
A direct child of the same architecture can inherit an unnamed section
when both the handle and the process launch opt into inheritance.
The child receives the same handle value and maps its own view.
WXE captures absolute and self-relative section descriptors with the
default owner and group. The [creator handle](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-createfilemappinga)
retains its access when mapping a view. File permissions and mapping
protection still limit writes. The DACL belongs to the section for
subsequent opens. Named opens, custom owners, groups and audit ACLs
remain unsupported.

Writable mappings require a readable and writable file. On exFAT,
`FlushViewOfFile` and `UnmapViewOfFile` write dirty pages back
without changing the caller's file position. Explicitly flush or unmap
before exiting. Independent sections take separate snapshots and cannot
track external writes. Named sections, file growth, executable views and
copy-on-write views remain unsupported.

The CRT descriptor bridge includes `_open_osfhandle`,
`_get_osfhandle`, `_fstat64` and `_close` for the regular files GLib opens.

For PE32 programs, `_setmode` switches between text and binary transfers
and preserves append mode. `_dup2` accepts a valid descriptor as its own
target or redirects one of the three standard descriptors. Other descriptor
numbers are native handles and cannot be assigned arbitrarily. Streams write
through even when given a buffer with `setbuf`. The
[descriptor and signal probe](../../tests/compat/windows_crt_io_signal.c)
checks physical bytes after redirection and explicit `raise` calls. Win64
standard handle redirection remains open under #2848.

The [path probe](../../tests/compat/windows_crt_paths32.c) covers directory
creation, renaming, the read-only attribute and the 32-bit file size with
64-bit timestamps. WXE uses UTC for the CRT timezone accessors. The
[calendar](../../tests/compat/windows_crt_calendar32.c) and
[validation](../../tests/compat/windows_crt_validation32.c) probes exercise
these imports and the allocation and invalid-argument handlers separately.

## Win64 text and native controls

The [visual probe](../../tests/compat/windows_visual.c) draws UTF-16 samples
through both `DrawTextW` and `TextOutW` and reports control state, DPI and text
extents. Build a standalone `visual.exe` with
`tests/compat/build-pe-visual.sh visual.exe`. To test a built anyOS image
with Pillow installed, use a fresh output directory.

```sh
python3 tests/compat/windows_visual.py --output build/visual-check
```

The test captures the stock 96-DPI desktop and checks client pixels,
clipping, relative glyph widths, default and pressed buttons, and the
contrast of labels beside native checkboxes and radio buttons. These are
consistency checks. A pixel match with a specific Windows theme or font
has not been verified. The native Win64 text mask handles up to 4096
UTF-16 units. A thread without a window, such as the render thread of a game,
draws its text from the outlines of the installed font, in programs of both widths
(`gdi_large_text.h`).

### Large GDI fonts

64-bit programs may create fonts up to 65535 pixels high. Office measures with
fonts of 2048 units and more. The window system draws text up to 256 pixels.
Larger text, and the text of threads without a window, is measured and drawn in the process from the outlines of the
installed font (`gdi_large_text.h`). `DrawTextW` applies mapping modes and
world transforms to the drawn size, and measured sizes stay logical.

### DirectWrite font files

Programs may hand DirectWrite their own font through a registered file loader.
`CreateFontFace` and `CreateFontFaceReference` read TrueType files and
collections from the loader's stream: character maps (formats 4 and 12),
metrics, names and outlines including composite glyphs. The installed font uses
the same methods, up to `IDWriteFontFace3`. File contents are not trusted, a
damaged table yields empty glyphs or `DWRITE_E_FILEFORMAT`. Chromium draws its
text this way, from the outlines.

The installed font stays mapped from the first factory on. A page process that
may no longer open files can still draw text.

Not implemented: CFF outlines, font variations, simulated bold, vertical
metrics, `CreateGlyphRunAnalysis`, `CreateFontFileReference` for a path, and
custom collections with a font other than the installed one.

`CreateTextFormat` accepts any font collection, also one that the program
implements itself, and the format and its layouts return it. Text layouts always
draw with the installed face, whatever the collection holds.

`IDWriteGdiInterop` and `IDWriteGdiInterop1` convert between `LOGFONTW`, fonts and faces
([`dwrite_logfont.h`](../../libs/libwxecore/dwrite_logfont.h)). A family that is
not installed gives `DWRITE_E_NOFONT`. The weighted GDI names of Segoe UI, such
as "Segoe UI Semibold", lead to the installed face. Office asks for
`IDWriteGdiInterop1` and uses only its online fonts if it is missing. Fonts and
font files of the program cannot be converted to a `LOGFONTW` yet.

`IDWriteTypography` holds OpenType features, and a text layout remembers which
text range uses them. The font service has no OpenType layout yet, so text is
measured and drawn without these features, for example without `kern`.

### DirectWrite text analysis

`IDWriteTextAnalyzer` and `IDWriteTextAnalyzer1` split text into scripts,
resolve the writing direction (UAX #9), find line breaks (UAX #14) and return
glyphs, advances, spacing and justification
([`dwrite_analysis.h`](../../libs/libwxecore/dwrite_analysis.h)). The
algorithms in [`unicode_text.h`](../../libs/libwxecore/unicode_text.h) need no
system functions and pass the Unicode 15.0 conformance files on the host, see
[`unicode_text_test.c`](../../tests/compat/unicode_text_test.c).
`tools/gen_dwrite_text.pl` generates their table. Applications can build their
own font fallback with `IDWriteFontFallbackBuilder`.

Limits: every code point gives one glyph. Ligatures, kerning, OpenType features
and the joining of complex scripts are missing, as is
`AnalyzeVerticalGlyphOrientation`. `build-pe-dwrite-text.sh` builds the guest
test.

## Web pages

`ShellExecute` and `ShellExecuteEx` show `http://` and `https://` addresses in
the browser of the desktop, for PE32 and PE32+ programs. A small native helper
asks the session host to start it, so the program needs no right of its own and
may end at once. Addresses with spaces, quotes or characters outside ASCII and
those longer than 2083 characters are refused with `ERROR_NO_ASSOCIATION`, like
all other schemes and documents. The
[page test](../../tests/compat/windows_open_page.c) covers both.

## Shell launch errors

For a direct executable, `ShellExecuteExA/W` checks the Windows token
when the caller requests `runas`. An elevated caller can launch directly.
For a standard desktop caller, the kernel checks the candidate before
asking for approval. A missing executable fails with error 2 in both
paths. A sandbox that cannot request elevation can instead receive 5.

Build the [shell probe](../../tests/compat/windows_shell_elevation.c) with
`bash tests/compat/build-pe-setup-calls.sh shell32.exe shell64.exe --shell-elevation`.
Run both programs under each account on disposable WXE drives without
`C:\missing-shell-elevation-test.exe`. Check the token reported by each
program and exit code 0. For both `open` and `runas`, the ANSI and Unicode
calls must return false, clear `hProcess` and set both `hInstApp` and the
last error to 2.

On clean d2da02ab92c6 with WXE built from 35f9927438, both binaries returned
0 under root and under a standard account. They reported elevated and
standard tokens respectively.

The [CutePDF Writer report](https://github.com/brianmayclone/anyos/issues/2882)
records error 5 after the temporary installer started on 0.6.9436. That
run did not establish the verb or token state. The missing-file probe
does not exercise installer approval or printer driver installation.

## Processes and handles

Kernel handles are multiples of four, as in Windows. Programs keep flags in
the two low bits, for example in `OVERLAPPED.hEvent` to bypass a completion
port. The kernel ignores these bits when it looks up a handle.

In PE32+ processes, `CreateProcess` returns a handle that remains complete
after the end of the child, even if the child ends at once. `DuplicateHandle`,
`GetProcessTimes`, `IsWow64Process`, `QueryFullProcessImageName`,
`NtQueryInformationProcess` and `NtQueryObject` accept such handles and those
from `OpenProcess`. `TerminateProcess` needs `PROCESS_TERMINATE`. The
[process test](../../tests/compat/windows_suspend.c) covers running, ended and
immediately ending children.

`NtQueryObject` reports the granted rights and the number of handles in all
processes for kernel objects, pipes and files. Chromium only accepts a pipe
from another process if no second handle to it exists, and only passes on a
file as read-only if its handle has no right to write.

`DuplicateHandle` also gives the ends of pipes to another PE32+ process
([test](../../tests/compat/windows_pipe_handle.c)). Without a target process,
`DUPLICATE_CLOSE_SOURCE` only closes the handle. Go gives back the ends of a
pipe this way after it has started a child
([test](../../tests/compat/windows_duplicate_close.c)).

`CreateWindowStation` and `CreateDesktop` make named objects with rights and
an integrity label, which a browser sets for the desktop of its page processes.
Windows of all desktops still appear on the one screen
([test](../../tests/compat/windows_window_station.c)).

`GetExtendedTcpTable` lists the TCP connections with the process of each,
classes 0 to 5. The classes with module names report
`ERROR_NOT_SUPPORTED` ([test](../../tests/compat/windows_tcp_table.c)).

`ConnectEx` works on sockets that do not block and reports through the event or
the completion port. `recv` knows `MSG_PEEK`
([test](../../tests/compat/windows_socket_overlap.c)). 32-bit programs still
need a blocking socket for `ConnectEx`.

SetupDi and CfgMgr show the graphics cards of the computer and no other device.
WXE writes them to `Enum\PCI` at every start. The functions for driver lists
read the INF files of a folder and offer the drivers that fit the card
([test](../../tests/compat/windows_driver_setup.c)). A card whose Windows
driver runs has the interfaces `GUID_DISPLAY_DEVICE_ARRIVAL` and
`GUID_DEVINTERFACE_DISPLAY_ADAPTER`. The unified properties of a card are those
that WXE writes to its keys
([test](../../tests/compat/device_interfaces_host.c)). Programs that
read the registry themselves find the same card in `Control\DeviceClasses` and
`Control\Video`. `D3DKMTOpenAdapterFromDeviceName` opens it by the name of an
interface ([test](../../tests/compat/display_names.c)). The event log functions of
`wevtapi.dll` report no channels.

## Direct3D 11

WXE provides a subset of the Win64 Direct3D 11 API.
`D3D11CreateDevice` supports explicit hardware and WARP requests.
The hardware path requires a successful compute submission and checked
readback through the active anyOS GPU driver. The software renderer
fills textures on the CPU. The WARP selector uses anyOS code.

The immediate context supports BGRA8 and RGBA8 UNORM textures, render target views,
clears, copies, staging readback and BGRA8 Direct2D surface access. The current
device selects the 9_1 API profile only. **Feature-level coverage is
incomplete.** D3D10CreateDevice1 shares the texture path. General draws and
shaders are missing. See the [DirectX coverage matrix](directx.md).

A device exposes its DXGI adapter and parent factory. Windowed discard
swap chains support back buffer access, resizing and immediate presentation
to an anyOS window through GDI. Presentation uses a CPU copy and does
not synchronize to vertical blank. The guest test checks the window
pixels and frame count before and after a test-only present and a resize.

`IDXGIFactory2` creates `IDXGISwapChain1` objects for windows and for
DirectComposition. The flip models rotate 2 to 16 buffers. Buffer 0 is the
one to draw, the last buffer holds the frame just shown. `Present1` accepts
dirty rectangles and fills the rest from the previous frame. Scroll
rectangles, stereo, occlusion messages and shared resources are missing.
Synchronized flip presents keep a 60 Hz distance by the clock, since there is
no retrace signal. The older models still reject a sync interval.

`dcomp.dll` implements the first DirectComposition generation: targets,
visual trees, offsets, 2D matrices, rectangular clips, composition swap
chains and one atomic `Commit`. Surfaces, effects, animations and
`IDCompositionDevice2` are missing. The composition is drawn on the CPU, and
GDI output over a composed window stays visible until its next frame. The
[composition test](../../tests/compat/windows_dcomp.c) checks window pixels,
buffer rotation and dirty rectangles.

The [guest test](../../tests/compat/windows_gpu.py) checks every output
pixel. Standard VGA exercises the software path. Separate AMD and NVIDIA
host GPU runs via VirGL verified 2048 × 2048 hardware clears in four
submissions each. Physical boot remains unverified.

## Win64 private security descriptors

WXE can construct an absolute descriptor from SIDs and an ACL, pack it
into the self-relative format and validate its layout. Offline registry
keys can inherit their parent’s owner, group and ordinary allow or deny
entries. The private object API requires parent defaults and caller-managed
privilege and owner checks. It rejects explicit creator descriptors,
token-based defaults, object-specific inheritance and auditing ACLs.
These operations manipulate application data in memory. They do not
grant access to anyOS kernel objects.

## Win64 CryptoAPI hashing

`advapi32.dll` supports verification-only RSA_AES provider contexts with
`CryptAcquireContextW` and `CryptReleaseContext`. The provider accepts
`CALG_SHA_256` for incremental hashing. `CryptGetHashParam` reports the
algorithm, digest length and final digest. The guest probe checks SHA-256
of `abc` across two updates, buffer resizing and stale handles. Persistent
key containers, signing and keyed hashes are outside this subset.

## Firmware tables

`HKLM\HARDWARE\DESCRIPTION\System` describes the computer in both registry
views. WXE computes its values when they are read and stores nothing:
`CentralProcessor\N` has `~MHz`, `Identifier`, `ProcessorNameString` and
`VendorIdentifier` for each processor, `BIOS` has the names of the firmware,
the computer and the mainboard. A name that the firmware does not give is
missing. The branch can be listed and is read-only. `DEVICEMAP` and other
parts of `HARDWARE` do not exist.

`CallNtPowerInformation` reports the clock of the processors to PE32 and
PE32+ programs. If a virtual processor does not name its clock, the rate of
the time stamp counter takes its place. WMI has `MSSmBios_RawSMBiosTables` in
`ROOT\WMI`. `windows_hardware.c` and `windows_desktop64.c` check these.

`GetSystemFirmwareTable('RSMB')` returns the unchanged SMBIOS table of the
machine. The UEFI loader passes its location to the kernel, a disk with an older
loader therefore reports no table until the loader is updated. ACPI tables are
not exposed. `build-pe-firmware.sh` builds the PE32 and PE32+ test.

## `ntdll.dll`

`ntdll.dll` exposes the NT services. Some generated Win32 and CRT exports
also call private WXE helpers directly. Their stubs use the Windows x64
convention.

```asm
mov r10, rcx
mov eax, SERVICE_ID
syscall
ret
```

It also owns user-mode helpers that many CRTs expect:

- `RtlGetCurrentPeb`
- `RtlAllocateHeap`, `RtlFreeHeap`, `RtlReAllocateHeap`
- `RtlInitUnicodeString`
- `RtlUnicodeStringToAnsiString`
- `RtlAnsiStringToUnicodeString`
- `RtlDosPathNameToNtPathName_U`
- `RtlGetVersion`
- loader-list helpers used by `GetModuleHandleW` and `GetProcAddress`

Win64 CRT, RTL and Win32 heap functions share a process-local allocator.
Each arena reserves 64 MiB per size class (ten classes from 32 bytes to
16 KiB). The allocator reserves another arena only when a class fills,
up to four arenas per process. Initially it commits only the bin headers.
Slot records grow in 4 KiB pages and data in 1 MiB increments. The heap
retains these pages for reuse until the process exits. Each reused block
is cleared for the requested length. Heap size queries report that length.
Resizing a pooled allocation within its slot preserves the address. Growing
a previously shortened block clears the newly visible bytes.

The kernel services requests larger than 16 KiB and requests that would
round three pages up to four. It also handles allocations during pool
initialization, when a class fills all four arenas or when a reservation or commit fails.
PE32 keeps its existing allocator.

Current WXE NT service IDs are fixed by the `win10_19041` WXE profile:

| ID | Export names | Current behavior |
| --- | --- | --- |
| `0x0001` | `NtTerminateProcess`, `ZwTerminateProcess` | Current process exit |
| `0x0002` | `NtTerminateThread`, `ZwTerminateThread` | Current thread exit |
| `0x0003` | `NtClose`, `ZwClose` | Standard handles and fd-backed handles |
| `0x0004` | `NtReadFile`, `ZwReadFile` | fd-backed reads plus stdin |
| `0x0005` | `NtWriteFile`, `ZwWriteFile` | fd-backed writes plus stdout/stderr |
| `0x0006` | `NtDelayExecution`, `ZwDelayExecution` | Relative 100 ns timeout sleeps |
| `0x0007` | `NtQuerySystemTime`, `ZwQuerySystemTime` | Windows FILETIME |
| `0x0008` | `NtQueryPerformanceCounter`, `ZwQueryPerformanceCounter` | uptime-ms counter, 1 kHz frequency |
| `0x0009` | `NtAllocateVirtualMemory`, `ZwAllocateVirtualMemory` | anonymous page allocation |
| `0x000a` | `NtFreeVirtualMemory`, `ZwFreeVirtualMemory` | anonymous unmap |
| `0x000b` | `NtProtectVirtualMemory`, `ZwProtectVirtualMemory` | validates ranges, protection no-op for now |
| `0x000c` | `NtQueryInformationProcess`, `ZwQueryInformationProcess` | class 0 basic info |
| `0x000d` | `NtQueryInformationThread`, `ZwQueryInformationThread` | class 0 basic info |
| `0x000e` | `NtCreateFile`, `ZwCreateFile` | OBJECT_ATTRIBUTES path open/create routed to anyOS fd handles |
| `0x000f` | `NtOpenFile`, `ZwOpenFile` | OBJECT_ATTRIBUTES path open routed to anyOS fd handles |
| `0x0010` | `WxeNtQueryInformationFile` behind `NtQueryInformationFile`, `ZwQueryInformationFile` | FileStandardInformation and FileModeInformation. `nt_file_query.h` answers the basic, internal, position, network open and all classes with Win32 calls |
| `0x0100`-`0x010a` | WXE private Win32 helpers | module lookup/export lookup and CreateFile/FileAttributes/GetFileSizeEx/SetFilePointerEx thunks |

The real Windows syscall numbers are intentionally not reused. WXE's generated
`ntdll.dll` must emit stubs for these WXE-owned IDs.

Every `Nt` and `Zw` export of the PE32+ library is a system call of the form
`mov r10, rcx; mov eax, number; syscall; ret` in 32 bytes, because sandboxes copy the
call and redirect the original. Numbers from 0x1000 belong to services that the runtime
implements in user mode. The kernel sends such a call to `WxeLibraryCall` in `ntdll.dll`,
which jumps to the function (`kernel/src/syscall/windows/library.rs`).
Test: `tests/compat/windows_nt_services.c`.

## `kernelbase.dll` / `kernel32.dll`

`kernelbase.dll` should implement most Win32 functions. `kernel32.dll` should
export the legacy names and forward or thunk into `kernelbase.dll`.

The current generated DLLs already return the fixed WXE command line and
environment blocks, expose `RtlGetCurrentPeb`, resolve loaded-module handles
and `GetProcAddress` through the kernel WXE process registry, and route the
first fd-backed file helpers to the kernel path translator.

Minimum console API set:

- Process and command line:
  - `ExitProcess`
  - `GetCommandLineA`, `GetCommandLineW`
  - `GetEnvironmentStringsA`, `GetEnvironmentStringsW`
  - `FreeEnvironmentStringsA`, `FreeEnvironmentStringsW`
  - `GetCurrentProcess`, `GetCurrentThread`
  - `GetCurrentProcessId`, `GetCurrentThreadId`
- Module/import helpers:
  - `GetModuleHandleA`, `GetModuleHandleW`
  - `GetProcAddress`
  - `LoadLibraryA`, `LoadLibraryW`, `LoadLibraryExW`
- File and console:
  - `GetStdHandle`, `SetStdHandle`
  - `CreateFileA`, `CreateFileW`
  - `ReadFile`, `WriteFile`
  - `CloseHandle`
  - `GetFileType`
  - `GetFileSizeEx`
  - `SetFilePointerEx`
  - `FlushFileBuffers`
  - `GetConsoleMode`, `SetConsoleMode`
  - `ReadConsoleA`, `ReadConsoleW`
  - `WriteConsoleA`, `WriteConsoleW`
- Paths and directories:
  - `GetCurrentDirectoryA`, `GetCurrentDirectoryW`
  - `SetCurrentDirectoryA`, `SetCurrentDirectoryW`
  - `GetFullPathNameA`, `GetFullPathNameW`
  - `GetFileAttributesA`, `GetFileAttributesW`
  - `FindFirstFileA/W`, `FindNextFileA/W`, `FindClose`
    (`.` and `..` come first, the other names follow in alphabetical order)
  - private profile functions for INI files in the ANSI code page and in
    UTF-16 with a byte order mark; an update keeps the encoding of the file
  - `NtWriteFile`, and `NtReadFile` for 64-bit programs, with a byte offset, an
    event (64-bit) and byte range locks; they finish before they return and
    queue no APC
- Memory and heap:
  - `VirtualAlloc`, `VirtualFree`, `VirtualProtect`, `VirtualQuery`
  - `HeapCreate`, `HeapDestroy`, `HeapAlloc`, `HeapFree`, `HeapReAlloc`
  - `GetProcessHeap`
  - `HeapWalk` lists the blocks in use, not the regions and free blocks. After
    `HeapEnableTerminationOnCorruption` a process ends with `0xC0000374` when it
    releases a block that is not in use. The probe is
    `tests/compat/build-pe-heap-walk.sh`.
- Time and synchronization:
  - `Sleep`
  - `QueryPerformanceCounter`, `QueryPerformanceFrequency`
  - `GetSystemTimeAsFileTime`
  - `CreateEventA/W`, `SetEvent`, `ResetEvent`
  - `WaitForSingleObject`, `WaitForMultipleObjects`
- Error and TLS:
  - `GetLastError`, `SetLastError`
  - `TlsAlloc`, `TlsFree`, `TlsGetValue`, `TlsSetValue`
  - `InitializeCriticalSection`, `EnterCriticalSection`, `LeaveCriticalSection`

## CRT DLLs

The first CRT goal is small console programs, not full MSVC compatibility.

`msvcrt.dll` should cover:

- startup dependencies imported by simple MinGW binaries
- stdio over `GetStdHandle`/`ReadFile`/`WriteFile`
- argv/env parsing from the PEB command line and environment
- basic allocation through the WXE heap
- process exit through `ExitProcess`

`ucrtbase.dll` and `vcruntime140.dll` should start as explicit subsets and
grow only when a real console program needs more exports.

### Win64 CRT startup checks

`__p__acmdln` returns the address of a writable pointer to the full narrow
command line, including the resolved executable name and the quoted arguments.
Assigning a different pointer or null persists across calls and leaves
`GetCommandLineA` unchanged.

Run `bash tests/compat/build-pe-ucrt-arguments.sh arguments.exe lead.exe`
and start each executable without arguments. The first launches a child
with the arguments `one "t o"`. It checks the raw text
and both argument arrays. The second checks that `_ismbblead` resolves
and returns zero for the tested bytes after switching to UTF-8 and then
CP1252. It checks each switch with `_getmbcp`. WXE does not support DBCS
code pages here.

On 28 December 2026 both probes returned zero in a 4 GiB x86-64 VM on
anyOS 0.6.7900 (`22acbee0c433`) with WXE from `b8ed8eb7e9` (#2538).
An earlier test returned 24 because it required quotes around a path
without spaces. The loader quotes paths containing spaces. The corrected
probe compared the full command line against the resolved path and the
argument text. It passed as both `arguments.exe` and `arguments test.exe`.
To repeat the latter, run `wxe run -- /System/bin/arguments test.exe`.
A separate Win64 probe completed 64 UUID round trips through RPCRT4.
This does not verify how applications write UUIDs to save files.

## Win64 search errors

On 28 December 2026 an offline 4 GiB VM ran anyOS 0.6.7900
(`22acbee0c433`) with WXE from `b8ed8eb7e944`. In a first probe,
`_wfindnext64` returned −1 after enumerating `C:\*`. The previous
`errno` value of 77 remained in place and the search handle closed
successfully.

The first controlled probe used a directory with only `item.txt`.
It checked `missing.*` and the end of the exact match for `item.txt`.
The guest returned 15 instead of 0. Both operations returned −1 with
`errno` unchanged for initial values 0 and 77. Both handles closed
successfully.

To repeat the expanded [CRT test](https://github.com/brianmayclone/anyos/issues/2562),
build the [Win64 probe](../../tests/compat/windows_ucrt_search.c) with
`bash tests/compat/build-pe-ucrt-search.sh iter3.exe`. Run `wxe setup`,
place only `item.txt` and `item2.txt` in a new `C:\iter2562` directory
and run the probe with WXE. It imports the CRT filesystem and runtime
API sets. Microsoft documents `ENOENT` for both
[no matching file](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/findfirst-functions?view=msvc-170)
and [no more matches](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/findnext-functions?view=msvc-170).

| Pattern | Expected matches before −1 | Bit for initial 0 | Bit for initial 77 |
|---|---:|---:|---:|
| `missing.*` | 0 | 0 | 2 |
| `item.txt` | 1 | 1 | 3 |
| `item*.txt` | 2 | 4 | 5 |

Each bit indicates that the previous value remained in place.
Exit 0 means all six calls set `ENOENT` (2). Codes 64 through 70
report other errors, including an unexpected number of matches.

The expanded probe returned 63. All six calls returned −1 with the
initial value unchanged. The two-match search advanced once before
reaching the end. All four successful searches closed cleanly.

In a separate run on the same VM configuration, two variants used
the same files and initial values. Replacing the two wide search
imports with `_wfindfirst64i32` and `_wfindnext64i32` gave exit 0.
Using `_findfirst64` and `_findnext64` with narrow strings also gave
exit 0. The original wide probe again returned 63. These tests cover
the error value and match count, without checking the returned names.

This isolated result does not establish the cause
of the [intermittent game error](https://github.com/brianmayclone/anyos/issues/2561).

### Private font files by architecture

On 29 December 2026 we ran the [file registration probe](../../tests/compat/windows_font_file.c)
in an offline anyOS 0.6.7900 VM (`22acbee0c433`, four CPUs, 4 GiB, VGA)
with the WXE graphics packages from `3c4ba1bc25` (#2588). Both executables
opened the same file, read its TrueType signature, rejected registration
of a missing file and rejected removal before registration.

| Operation with `FR_PRIVATE` | PE32 | PE32+ |
| --- | --- | --- |
| `AddFontResourceExW` on the valid file | 1 | 0 |
| First removal after registration | Succeeded | Skipped |
| Second removal | Rejected | Skipped |
| Process exit | 0 | 5 |

The combined test failed. In that version the two PE32+ ExW routes
returned zero without registering or removing the file.

In a separate test on the same guest base with WXE 0.6.8355, both original
executables returned 0. The expanded probe also passed on both architectures.
It selected the requested family, compared all file bytes through
`GetFontData`, checked the `head` signature, rejected an unknown table
and an invalid offset, and recovered the original data length after
removal. On Win64 it also rejected non-private registration and mismatched
removal flags and checked that a zero-length buffer stayed untouched.
The separate PE32 memory-font test passed.

Win64 now uses the same process-local file store as PE32 for private
single-face fonts. It requires `FR_PRIVATE` and accepts `FR_NOT_ENUM`
alongside it. Only font data lookup uses the private family. Drawing,
enumeration and Win64 memory-font registration are outside this change.

Build with `bash tests/compat/build-pe-font-file.sh font32.exe font64.exe`.
Place both programs in `/System/bin` on a fresh guest and a single-face
TrueType font at `C:\testfont.ttf`. Leave `C:\missing-font.ttf` absent.
Run `wxe setup`, then pass the font's family name after each executable,
for example `wxe run /System/bin/font32.exe OpenTTD Small` and
`wxe run /System/bin/font64.exe OpenTTD Small`. We used the 143,352-byte
`baseset/OpenTTD-Small.ttf` from the OpenTTD 16.0 Win64 ZIP. In a separate OpenTTD 16.0 Win64
startup check with OpenGFX 7.1 and this WXE build, we left the sprite
font preference unset. WXE opened the Sans, Small and Serif files.
At 45 seconds the 800×600 map was visible without a warning. This
does not identify the font used to draw text or isolate the cause of
the earlier warning. Sound was disabled and we stopped the VM after
the startup check.

### Date and time formatting by architecture

On 29 December 2026 the [formatting probe](../../tests/compat/windows_date_format.c)
ran in a clean, offline anyOS 0.6.8213 guest at `74d217130575` with four CPUs
and 4 GiB of RAM (#2579). It queried kernel32 by name and called each available
function with a fixed leap day and time. The Ex calls used `en-US` and the W
controls used locale ID `0x409`.

| Function | PE32 | PE32+ |
| --- | --- | --- |
| `GetDateFormatEx` | lookup error 127 | 2024-02-29 |
| `GetTimeFormatEx` | lookup error 127 | 17:06:09 |
| `GetDateFormatW` | 2024-02-29 | 2024-02-29 |
| `GetTimeFormatW` | 17:06:09 | 17:06:09 |

For `yyyy-MM-dd` and `HH:mm:ss` the probe checks both the size query and
the exact capacity call (11 and 9 UTF-16 units including the terminator).
It compares each unit and checks the sentinel immediately after the buffer.

Build with `bash tests/compat/build-pe-date-format.sh date32.exe date64.exe`.
Put the executables in `/System/bin`, run `wxe setup`, then run
`wxe run /System/bin/date32.exe` and `wxe run /System/bin/date64.exe`.
In table order, bits 0–3 indicate a null address with error 127.
Bits 4–7 flag other lookup errors or failed formatting checks.
PE32 returned 3 and PE32+ returned 0, so the combined check failed.
We repeated the comparison on fresh overlays of the same guest. We replaced
only WXE with build 0.6.8318 for the second run. Both the original probe and
a version with extra boundary checks returned 3 on PE32 and 0 on PE32+
before the change. All four executables returned 0 afterwards.

The current probe also checks that a null locale name works with the explicit
patterns and that a short buffer leaves the following UTF-16 units intact.
It passed on both widths with the updated WXE. Both Ex functions returned
error 122 for a buffer one unit short and 87 for an unknown locale.
`GetDateFormatEx` rejected a non-null calendar argument with error 87 and
formatted the German short date as `29.02.2024`.

The PE32 Ex functions use the existing locale lookup and W formatters.
Their 256-unit limit includes the terminator. This isolated test leaves
the cause of the Arma 2 fault (#2454) open.

### CRT search exports by architecture

On 29 December 2026 the [lookup probe](../../tests/compat/windows_crt_search_exports.c)
ran on a clean anyOS 0.6.8213 guest at `74d217130575` with four CPUs and
4 GiB of RAM (#2578). Both widths found all three kernel32 controls
`FindFirstFileW`, `FindNextFileW` and `FindClose`.

| Index | DLL | PE32 load | PE32 addresses | PE32+ load | PE32+ addresses |
| --- | --- | --- | --- | --- | --- |
| 0 | `ucrtbase.dll` | yes | 000000000 | yes | 111111111 |
| 1 | `msvcrt.dll` | yes | 000000000 | yes | 111111111 |
| 2 | `api-ms-win-crt-filesystem-l1-1-0.dll` | error 126 | skipped | yes | 111111111 |

Each `CRTLOOKUP` row records the index, load flag and nine address flags in order.
They cover `_wfindfirst64`, `_wfindnext64`, `_findclose`, `_findfirst64`,
`_findnext64`, `_wfindfirst64i32`, `_wfindnext64i32`, `_findfirst64i32` and
`_findnext64i32`. A one means `GetProcAddress` returned a nonzero address.
When loading fails the flags stay zero and the probe skips all nine calls.
The probe never calls a returned function.

Build with `bash tests/compat/build-pe-crt-search-exports.sh exports32.exe exports64.exe`.
Place both files in the guest's `/System/bin`, run `wxe setup`, then run each
with `wxe run /System/bin/exports32.exe` and `wxe run /System/bin/exports64.exe`.
The PE32 exit was 35 (1 and 2 for missing names, 32 for the failed load).
PE32+ exited 0. The combined check failed. The Win64 search fixes in #2562
and #2574 have separate functional tests.

On a fresh overlay of the same image with WXE 0.6.8342, both executables
loaded all three modules and resolved all nine names in each module.
Both returned 0. The PE32 implementation uses the existing Win32 search
cursor and the thread's CRT error cell. It shares the Win32 limit of 64
open searches per process. The Win64 cursor and kernel are unchanged.

Build the [PE32 functional test](../../tests/compat/windows_crt_search32.c)
with `bash tests/compat/build-pe-crt-search32.sh search32.exe`. Put only
`a.dat` (1 byte) and `b.dat` (513 bytes) in `C:\enum` and run
`wxe run /System/bin/search32.exe` after placing the executable in
`/System/bin`. The test returned 0 for all twelve
combinations of the three module names and the narrow and wide variants of
`64` and `64i32`. It checked both names, sizes, attribute bits and the guard
after the name field. The name begins at byte 40 for a 64-bit size and
byte 36 for a 32-bit size.

| PE32 operation | `errno` | `GetLastError()` |
| --- | --- | --- |
| First or next match, successful close | unchanged | not asserted |
| No matching file | 2 | 2 |
| Missing directory | 2 | 3 |
| End after a match | 2 | 18 |
| Next on a closed handle or −2, second close | 22 | 6 |
| Null pattern or output | 22 | 87 |
| All 64 PE32 search slots occupied | 24 | 4 |

A separate PE32 run on the same base with WXE 0.6.8342 passed two
rounds of the capacity check (exit 0). Each round opened 64 simultaneous
`_wfindfirst64` searches across the three modules in rotation. All three
rejected an additional search. Closing one handle allowed exactly one
replacement and preserved the preset `errno` on success. Each of the 64
live cursors then returned the other file with its expected size and
closed successfully. This checks reuse in one process. It leaves concurrent
allocation and the Win64 limit untested.

The two-worker diagnostic below also passed in both widths, including
the missing directory, invalid handle and 0, 1, 2, 80 and 900 matches.
That run used dynamic lookup.

A second offline overlay used the same kernel and WXE 0.6.8342 with
`C:\enum\item.dat` as a single exact match. We built the
[handle probe](../../tests/compat/windows_ucrt_search_handles.c) for both
architectures. The optional third argument defaults to 64.

```sh
for route in api ucrtbase msvcrt; do
    for bits in 32 64; do
        bash tests/compat/build-pe-ucrt-search-handles.sh "$route$bits.exe" "$route" "$bits"
    done
done
```

All six import tables contained the nine search functions and `_errno`.
The API builds used the filesystem and runtime API sets respectively.
The other builds imported all ten names from the selected CRT DLL.
None imported `GetProcAddress`. All six programs returned 0 under `wxe run`.
Each exercised the four first/next pairs and close. Each next call reported
`errno` 2 and Windows error 18 at normal end, then 22 and 6 for the closed
handle and for −2.

On 29 December 2026 both PE32 functional builds returned 0 on a clean
offline anyOS 0.6.8375 overlay (`6fe6ecbe7f40`, 4 GiB, four vCPUs).
Build the second with
`bash tests/compat/build-pe-crt-search32.sh time32.exe times` and use the
same two disposable files as above. This mode changes their write times
to 2000-01-01 00:00:00 UTC and 2024-02-29 23:59:58 UTC respectively.
It checks each timestamp with a Win32 wildcard search before running
the twelve CRT cases. Each first and next record matched the file name
and write time in Unix seconds (946684800 or 1709251198). Both Win32
creation and access fields were zero and both CRT fields were −1.
Nonzero creation and access times, files over 4 GiB and application
behavior remain unverified.

### CRT write times for exact names and wildcards

On 29 December 2026 a clean offline anyOS 0.6.8375 guest (`6fe6ecbe7f40`,
four vCPUs, 4 GiB, VGA) ran the [write time probe](../../tests/compat/windows_ucrt_search_times.h)
with the installed WXE (#2629). Build the six programs as follows.

```sh
for route in api ucrtbase msvcrt; do
    for bits in 32 64; do
        bash tests/compat/build-pe-ucrt-search-handles.sh "$route$bits.exe" "$route" "$bits" times
    done
done
```

Install them in `/System/bin`. Place two disposable files `a.dat` and
`b.dat` in `C:\enum` with no other matches for `*.dat`. Run `wxe setup`,
then use `wxe run` with each executable's full path. Each test sets the
write times to 946684800 and 1709251198 Unix seconds respectively.
The Win32 controls read back both FILETIME values by exact name and by
`a.*` and `b.*` in all six processes.

| Direct imports | PE32 exit | PE32+ exit |
| --- | ---: | ---: |
| CRT filesystem API set | 0 | 255 |
| ucrtbase.dll | 0 | 255 |
| msvcrt.dll | 0 | 255 |

Bits 0–3 indicate a missing write time (−1) on both exact names in
narrow 64, wide 64, narrow 64i32 and wide 64i32 order. Bits 4–7 cover
both matches of `*.dat` in the same order. The test checks the names
independently of directory order. Mixed results, other time values,
incorrect search termination and close failures have separate exits
above 256. All PE32+ records lacked the write time. The combined run failed.

Until then the Win64 CRT path in `files/crt_search.rs` filled bytes 8–31
with FF even when the directory entry had a write time. Now it reports the
times of the entry, and −1 only for an unknown one. The `times` mode scores only
the write field. The Win32 wildcard issue (#2628) concerns creation and
access times. No application behavior was measured.

### CRT creation and access times for exact names

Use `metadata` in place of `times` in the build commands above and give
the output files distinct names. Both modes now set the two access times
to 2208988800 and 2208988802 Unix seconds (1 January 2040 UTC, two seconds
apart). Both verify that Win32 exact searches return these values and
the write times. WXE also returns the write time in the creation field
because the filesystem interface supplies no independent creation time.

The `metadata` mode checks both exact names through the same four CRT
layouts. Bits 0–3 identify missing creation fields and bits 4–7 identify
missing access fields. A set bit requires −1 for both files. Distinct
values other than the expected times and −1 fail separately, as does a
difference in availability between the files.

A fresh offline overlay of the same 0.6.8375 image ran all twelve builds
on 29 December 2026 (#2629). Each of the three import routes returned
0 in PE32 and 255 in PE32+ for each mode. All Win32 controls passed.
The six PE32+ failures confirm that even an exact CRT lookup lost all
three timestamps. The metadata score excludes wildcard results, so the
Win32 wildcard limitation in #2628 cannot account for this result.

The updated Win64 CRT takes the write time from the directory entry
for wildcard searches, including subsequent matches. The other two
fields remain −1 for these searches (#2628). For an exact name WXE
queries the matched path before storing the cursor. As in the Win32
control, it uses the write time for creation and preserves the access
time as 64-bit Unix seconds. If the lookup fails, only the directory
entry's write time is available.

On 1 January 2027 the updated kernel (`6146f7ba3f8b`) and WXE
(`c2fddbde4ad6`) ran on a clean overlay of `5647ae911dbe`. All twelve
programs returned 0 across both widths, both modes and all three import
routes. This guest used root for the two test files.

### Two threads and directory search errors

On 28 December 2026 two workers on the same offline 4 GiB guest
(`22acbee0c433`, WXE `b8ed8eb7e944`) searched directories with 0, 1, 2,
80 and 900 matching files. The main thread set `errno` to 79. The
workers set it to 71 and 72 and set `LastError` to 701 and 702.
In Win64 all three `_errno()` calls returned the same address. Both
workers read 72 after synchronizing and the main thread also read 72.
`_o___p__commode` pointed at this shared error value.

The direct Win64 `_wfindfirst64` and `_wfindnext64` calls returned −1
with the old `LastError` for no match, a missing directory, search end
and an invalid handle. Win32 controls in both executable formats
reported 2, 3, 18 and 6 respectively. Closing valid searches, freeing
the buffer and calling `OutputDebugStringA` preserved the observed
`LastError`. The PE32 UCRT exposed thread-local `errno`. It did not
provide the three CRT search functions used by the Win64 test.

On anyOS 0.6.8213 (`74d217130575`, kernel and WXE together, offline
4 GiB VM without the Android runtime), both new Win64 workers started
with zero and used separate error slots. The main thread retained 79.
The private and standard CRT aliases agreed, with a separate shared
`commode`. Successful searches preserved each worker's `errno`.

| Direct Win64 CRT call returning −1 | errno | LastError |
| --- | ---: | ---: |
| First search without a match | 2 | 2 |
| First search in a missing directory | 2 | 3 |
| Next after 1, 2, 80 or 900 matches | 2 | 18 |
| Next or close with an invalid handle | 22 | 6 |

The [two-worker test](../../tests/compat/windows_ucrt_search_threads.c)
also checks invalid stream, argument and lock calls. Build it with
`bash tests/compat/build-pe-ucrt-search-threads.sh crtthread.exe`.
Create `C:\enum\d0`, `d1`, `d2`, `d80` and `d900` under the same
parent. Put the indicated number of files named `f000.dat`, `f001.dat`
and so on in each. Leave `C:\enum\missing` absent. After `wxe setup`,
run the executable with WXE. It returned 0, as did the earlier wide
probe (previously 63), both search controls and the command-line and
lead-byte probes. The narrow and wide 64i32 wrappers can still replace
other errors with `ENOENT`.

**Overall runner result on 0.6.8213: failed (exit 1).** All eight
guest programs and their launchers returned 0. The runner also checked
for unresolved functions. The PE32 diagnostic queried the UCRT exports
`_wfindfirst64`, `_wfindnext64` and `_findclose` with `GetProcAddress`.
All three were unavailable, so only the Win32 search controls ran in PE32.

The same PE32 executable (SHA-256
`182ef3e508c47d5351f097fd9039bed586da9433b88be1a422d592a69ae33891`)
ran on 0.6.7900 (`22acbee0c433` with WXE `b8ed8eb7e944`) and
0.6.8213 (`74d217130575`). Both logs contain the same three missing
names and 32 identical PE32 result rows. The earlier runner recorded
the lookups without failing the run. A separate offline check verified
all 66 rows across both executable formats on 0.6.8213. No game
restart was part of these tests.

### Math errors during a Win64 file search

This [two-thread probe](../../tests/compat/windows_ucrt_search_domain.c)
uses an exact match for one file. Put a small file at
`C:\enum\item.dat` in a disposable guest. Build with
`bash tests/compat/build-pe-ucrt-search-domain.sh domain.exe`
and run `wxe run /System/bin/domain.exe` after copying it there.

The main thread finds the file and sets `errno` to 71 and
the Windows last error to 701. A second thread calls the imported
UCRT `sqrt(-1.0)` before and after the main thread reaches the end
of the search. Each call must produce NaN and `EDOM` (33) in the
worker. Two events order the calls and the observations. The main
thread checks its own error values after each event and immediately
after `_wfindnext64` returns −1.

On 29 December 2026 the same PE32+ executable ran three times per
offline 4 GiB guest with four virtual CPUs.

| Guest and WXE | Error pointers | Main errno before / at end / after | LastError before / at end / after | Exit |
| --- | --- | --- | --- | --- |
| 0.6.7900 `22acbee0c433` with WXE `b8ed8eb7e944` | Shared | 33 / 33 / 33 | 701 / 701 / 701 | 33 three times |
| 0.6.8213 `74d217130575` | Separate | 71 / 2 / 2 | 701 / 18 / 18 | 0 three times |

Exit 33 requires the entire old sequence. Exit 0 requires the worker's
math error to stay local and the exhausted search to set `ENOENT` and
`ERROR_NO_MORE_FILES`. Both runs used the executable with SHA-256
`85dc58ec08bd58a2a64889b4fa28f643772129b3c51aa7897650d09461deefcf`.

The old sequence reproduces a way for a math error to survive a file
search in another thread (#2562). The game dialog in #2561 is consistent
with this sequence. The probe did not trace the game's threads or identify
which library calls the game made.

### Win64 search handles after close

Build the [search handle probe](../../tests/compat/windows_ucrt_search_handles.c)
with `bash tests/compat/build-pe-ucrt-search-handles.sh handles.exe`.
Place a file at `C:\enum\item.dat` and run the executable with WXE.
Each variant first searches for the exact name and advances once.
The probe requires −1, `errno` 2 and Windows error 18 at normal end.
It closes the handle, retries with the closed handle and then uses −2.
Each invalid call must return −1 with Windows error 6.

The low bit in each pair reports `errno` 2 on the closed handle and
the high bit reports it on −2. A clear bit means 22. Other results,
including failed controls, stop the test with 256 plus the source line.

On 29 December 2026 the PE32+ probe returned **252** (`0xfc`) on
anyOS 0.6.8213 (`74d217130575`, offline, 4 GiB). The runner required
zero and failed. All four normal-end controls passed. All eight invalid
calls reported Windows error 6, but the CRT results differed.

| Function | Bits | errno after close | errno for −2 |
| --- | --- | ---: | ---: |
| `_wfindnext64` | 0–1 | 22 | 22 |
| `_findnext64` | 2–3 | 2 | 2 |
| `_wfindnext64i32` | 4–5 | 2 | 2 |
| `_findnext64i32` | 6–7 | 2 | 2 |

On that build the narrow wrappers in
[crt_files64.c](../../libs/libwxecore/win32/crt_files64.c) and the wide
legacy wrapper in [find.c](../../libs/libwxecore/win32/find.c) set
`errno` to 2 on every failure of the underlying wide search.

For #2574 a fresh offline overlay kept the same kernel and replaced
only WXE with build 0.6.8224. The three wrappers now return −1 without
overwriting the error from `_wfindnext64`. The identical probe
(SHA-256 `3e1676c99afbf68f71e95e08cb2efab20b5c5a24c434ecd34b9346c38a9463eb`)
returned **0**. All four functions reported `errno` 22 and Windows
error 6 for both invalid handles. All four still reported 2 and 18
at the normal end of a search.

All nine Win64 programs returned 0 in that guest. The other eight
covered two-thread searches, CRT aliases, math errors, three search
variants, command lines and lead bytes. The change relies on the
kernel and WXE search error handling from #2562. It leaves the
find-first wrappers and PE32 unchanged. The test does not establish
that a game used an invalid handle.

A separate offline guest on the same kernel and WXE 0.6.8224
ran three builds of the same Win64 probe on 29 December 2026.
The optional second argument selects the CRT import library.

```sh
bash tests/compat/build-pe-ucrt-search-handles.sh api.exe api
bash tests/compat/build-pe-ucrt-search-handles.sh ucrtbase.exe ucrtbase
bash tests/compat/build-pe-ucrt-search-handles.sh msvcrt.exe msvcrt
```

The default `api` build imports the search functions through the
filesystem API set and `_errno` through the runtime API set. The other
two builds import both directly from `ucrtbase.dll` or `msvcrt.dll`.
The PE import tables confirmed those routes. All three processes
returned 0 with the same end-of-search and invalid-handle checks.

### WXE regression checks for the thread-local error change

On 28 December 2026 the same 0.6.8213 image ran 28 PE32 and PE32+
checks from `ed34e08671` with standard VGA. 25 returned the expected
status. Both `full64` (63) and `swr64` (52) failed at
`D3D11CreateDeviceAndSwapChain` after a library load reported error 126.
The build omitted the optional Direct3D 11 and 12 providers because
build tools were missing. Neither probe reached its display checks.

`lock64` reached its final timing check and returned 50. It reported
one late wait and a maximum of 90,788 µs. The log does not identify
which wait was late. `lock32` reported zero late waits and a maximum
of 19,588 µs. These failures have no established link to `errno`.

For a separate comparison, the private overlay adds the eight missing
DLLs and their three ID files from the AXE build. All eleven SHA-256
digests match the files from the earlier `8631fdf9954d` guest.
The eight other files in the WXE graphics directory match those already
in `74d217130575`. The table distinguishes the supplied binaries from
the source IDs computed by the staging scripts at that revision.

| Provider | AXE overlay ID | Requested source ID |
| --- | --- | --- |
| D3D11 PE32+ | `dfbd0de12435b0675f401e77daf4f269` | `b1da8bf08fc17717ebf11f890a8a8d35` |
| D3D11 PE32 | `fee2e92f347d1bea80e671a0813db756` | `73099a07d142716d3ee5d9101d0806fb` |
| D3D12 PE32+ | `e87d535a19f2e614ef5b548ee5c01f40` | `b9f2ba207dbf353a39ffd8d78f06e38c` |

This comparison cannot verify the newer graphics providers or a hardware renderer.

On 29 December 2026 the repeat matched 27 of 28 expected results.
Both `full64` and `swr64` loaded `wxe-d3d11.dll` and returned 0.
The five reported fullscreen buffer sizes matched the client sizes.
`lock64` reported a maximum wait of 38,043 µs and no late waits.
`lock32` returned 50 with one late wait and a maximum of 216,475 µs.
Neither run passed all 28 checks. The timing results alone do not
identify a cause.

A second run with the same AXE files matched all 28 expected results
on 29 December. The input hashes, test order and expected codes were
identical to the 27/28 run. Only the exit code of `lock32` changed,
from 50 to 0. Neither lock test reported a late wait. The longest waits
were 20,995 µs for PE32 and 21,006 µs for PE32+.

We also checked the published graphics packages from `3c4ba1bc25` on
29 December (#2446, #2437). Two fresh VGA overlays used the same
`74d217130575` kernel and WXE (0.6.8213, four CPUs, 4 GiB). Only the
graphics packages came from the newer revision. All three IDs matched
the requested column above. We checked the following SHA-256 digests
before installation and read the files back through the guest filesystem
during overlay preparation.

| File in `/System/share/wxe` | SHA-256 |
| --- | --- |
| `d3d11.dll` | `4917e059bfb7db7cc086384833640352bfdb714713301ecfaee116d762b015a1` |
| `d3d11.id` | `7d094cac82ad5919c9e9002d9f44adbd9e763d3512b6b02a3afcbd9a0d12c75e` |
| `d3d11_32.dll` | `6ed721c9a04952ae40d1c6411634c7f2e4799bdd50ec6ca900a604663dec34c3` |
| `d3d11_32.id` | `06506483a67d802f59aa84e1cfdef6759be0c4246b94b575d83b3752c068f2bd` |
| `d3d12.dll` | `89d42642687c80158287949dd6fe064718df157eaff8d07b704f0d0cda07e178` |
| `d3d12.id` | `3de91e2f667ad5285134546fa13d06ff8dc4f0a192a46b0a33fb65cada467062` |
| `d3d12core.dll` | `7969e86cc9a7a9ac9d0ed919f7c2c1f419246d241f7055196a3dfaf3d037acbe` |
| `dxgi_32.dll` | `ab4e1ca10a9697b5ac8d1f4604dedb416cf30fd7ac867ac08e7708fad0948829` |
| `vulkan.dll` | `2ffea82423da80f0bf7d72f82d9227afa560a16b11f4b8ff14c67b39267e320b` |
| `vulkan_32.dll` | `c56c941a8dcf911a81e169be6442d518ecdc1ca70ce8b3eda1287929b896e0db` |
| `vulkan_card.dll` | `9cb1927486fb1c63beb0c1b464075e14a032b6f383e1acd2cf2338c1f7d2dbbf` |

Both runs kept the original 28 executables, order and expected exit codes.
We then ran the [updated fullscreen probe](directx.md#fullscreen-mode-changes)
with `DXGI_SWAP_CHAIN_FLAG_ALLOW_MODE_SWITCH` separately in each guest.
The following times are the maximum waits in microseconds. The number in
parentheses counts late waits.

| Run | Matched | `lock32` | `lock64` | `full64` / `swr64` exits | Extra fullscreen exit |
| --- | --- | --- | --- | --- | --- |
| First | 26/28 | 311,120 (1) | 218,903 (1) | 0 / 0 | 0 |
| Repeat | 27/28 | 20,042 (0) | 103,495 (1) | 0 / 0 | 0 |

Both lock probes returned 50 in the first run. Only `lock64` returned 50
on the repeat. Both complete runs therefore failed. An intervening attempt
stopped before any probe launched because the guest received `/sysstem`
in the first command.
The timing results do not identify which wait exceeded its limit.

In both runs the three graphics processes each loaded `wxe-d3d11.dll`,
`wxe-vulkan-card.dll` and `wxe-vulkan.dll`. Each fullscreen test reported
five matching buffer and client sizes, starting at 1024×768 and alternating
between 800×600 and 640×480 twice. These checks do not identify the active
renderer or establish Direct3D 12 operation.

#### Lock timing at normal host priority

On 29 December 2026 we ran only the two lock tests in one fresh
offline VM on `74d217130575` with the published files from `3c4ba1bc25`.
All 40 overlay inputs matched the first run on readback. The SHA-256
digests of `lock32.exe` and `lock64.exe` were
`caa26fb4d8a4ee6678be5f9167817cfeeeb74c477706cf259d5ef27b0789e9c6`
and `a327df7f528db298f537ea4ae8f01631172ff02d382007c95d530818c607030b`.
Each pair ran PE32 first. The limits stayed at 60 and 80 ms depending
on the operation. Values below are maximum waits in microseconds.

| Pair | PE32 | PE32+ |
| --- | ---: | ---: |
| 1 | 21,033 | 281,789 |
| 2 | 20,010 | 20,014 |
| 3 | 20,014 | 23,863 |
| 4 | 19,995 | 20,032 |
| 5 | 20,039 | 20,835 |

The first PE32+ process reported two late waits and exited with 50.
The other nine reported zero late waits and exited with 0. The run
failed. Before each launch all observed QEMU threads, including the
four vCPUs, had a nice value of 0. Host samples taken roughly once
per second showed 8–12 occupied job slots and a one-minute load average
of 22.22–25.03. Normal priority did not prevent late waits. These
samples cannot establish whether preemption caused either delay.

#### Earlier regression checks

On 28 December 2026 a separate run on the original 0.6.8213 image
matched 125 of 127 expected exit codes. The suite includes expected
nonzero codes. Both mismatches used executables built from `ed34e08671`.

* `childt32.exe` returned 37 instead of 0. Creating a child window
  owned by another thread failed with error 1400. The identical
  executable also returned 37 on `22acbee0c433` and `f70c638795eb`.
  The PE32+ counterpart returned 0.
* `hello.exe` returned 732 instead of 37. The runtime test adds 500
  to the Direct2D test result. Code 232 identifies the DirectWrite
  group. The result does not identify a particular font or assertion.
  The identical binary returned 37 on `f70c638795eb` in a shorter run.

On 29 December 2026 a fresh overlay on the same image repeated only
the three checks below. The executables were rebuilt from the
`74d217130575` test sources. The other input files and the expected
codes stayed the same.

| Executable | Expected | Observed | Guest diagnostic |
| --- | ---: | ---: | --- |
| `childt32.exe` | 0 | 37 | Line 37, error 1400 |
| `childt64.exe` | 0 | 0 | Child window created |
| `hello.exe` | 37 | 37 | `WXE_OK` |

The three-test run failed on PE32. The fresh runtime test passed
the DirectWrite checks in this run. The original 127 results above
remain unchanged.

Both PE32 failures on 0.6.8213 show service `0x0112` returning error
1400 immediately before the line 37 diagnostic. The worker calls
`CreateWindowExW` with `WS_CHILD` and a parent on the main thread.
The kernel's [window creation path](../../kernel/src/syscall/windows/ui.rs)
excludes `WindowsI386` from allocating a separate host for a child on
another thread. Without a host the worker gets error 1400. This branch
is identical on `22acbee0c433`, `f70c638795eb` and `74d217130575`.
The [probe build script](../../tests/compat/build-pe-child-thread.sh)
also records this PE32 limitation (#2452). The failure occurs before
the test can check destruction order.

A separate five-launch comparison on the same guest isolated the
old runtime test's failure to the first unfiltered
`EnumFontFamiliesExW` call in `test_font_families`. The test at
`ed34e08671` expected one callback. The call returned the expected
value of 7 and invoked the callback nine times. The diagnostic exits
with 3800 for a missing function, 3801 for a different return value
and 4000 plus the callback count for an unexpected count.

| Executable | Change | Exit | WXE_OK |
| --- | --- | ---: | --- |
| `hello.exe` | Original regression input | 732 | No |
| `old.exe` | Same bytes under a second name | 732 | No |
| `count.exe` | Old source with the diagnostic above | 4009 | No |
| `family.exe` | Old source with only `test_font_families` from `74d217130575` | 37 | Yes |
| `current.exe` | Full runtime test rebuilt from `74d217130575` | 37 | Yes |

The updated test selects Inter by name and expects seven callbacks
on the first call (#2516). The comparison runner failed on both copies
of the original input. The diagnostic had no pass target. The two
successful launches used the same guest binaries as the failed ones.

On 29 December 2026 the full 127-test repeat on `74d217130575`
matched **126 of 127** expected exit codes. The order and all expected
codes stayed the same. Of 207 input files, only `childt32.exe`,
`childt64.exe` and `hello.exe` changed. All input hashes matched the
three-test repeat. Only the result of `hello.exe` changed from the
original full run, from 732 to 37 with `WXE_OK`. The runner exited
with status 1 because `childt32.exe` again returned 37 instead of 0.
Service `0x0112` reported error 1400 before the line 37 diagnostic.

## Child windows across threads

The [creation probe](../../tests/compat/windows_child_thread_create.c)
isolates the first failing call in the destruction test (#2452).
Build with `bash tests/compat/build-pe-child-thread.sh create32.exe create64.exe creation`.
Omit `creation` to build the original destruction test.
Run each executable with `wxe run` in a separate process.

On anyOS 0.6.8213 (clean `74d217130575`, offline, four vCPUs, 4 GiB),
both executables used one registered class for every window. The main
thread pumped messages while the worker ran. Each successful case
checked the creating thread and requested parent before the creator
destroyed the child.

| Bit | Creator | Parent belongs to | PE32 | PE32+ |
| --- | --- | --- | --- | --- |
| 0 | Main | Main | Pass | Pass |
| 1 | Worker without a top-level window | Main | Error 1400 | Pass |
| 2 | Worker | Worker | Pass | Pass |
| 3 | Worker with its own top-level window | Main | Error 1407 | Pass |

PE32 exited with 10 (bits 1 and 3). The guest recorded both errors
at service `0x0112`. With a host, the worker can reach the
[control creation path](../../kernel/src/syscall/windows/ui.rs),
which reports 1407 for any missing or zero control handle. That code
alone does not establish a class registration failure. PE32+ exited
with 0. This separate run leaves the 126/127 result unchanged and
does not exercise destruction of a child by another thread.

## Api-Set DLLs

Modern Windows binaries import api-set DLL names rather than concrete DLLs.
WXE must resolve common api-set names without creating independent
implementations for each one.

Initial api-set handling can be static:

```text
api-ms-win-core-file-l1-1-0.dll      -> kernelbase.dll
api-ms-win-core-processthreads-l1-*  -> kernelbase.dll
api-ms-win-core-memory-l1-*          -> kernelbase.dll
api-ms-win-core-synch-l1-*           -> kernelbase.dll
api-ms-win-core-console-l1-*         -> kernelbase.dll
api-ms-win-core-errorhandling-l1-*   -> kernelbase.dll
api-ms-win-core-libraryloader-l1-*   -> kernelbase.dll
api-ms-win-core-heap-l1-*            -> kernelbase.dll
api-ms-win-core-timezone-l1-*        -> kernelbase.dll
```

Later, WXE can add an api-set schema blob in the PEB if binaries inspect it.

PE32+ programs may use any contract of a known family. The loader first looks
for a file in System32. Without one, `api-ms-win-<family>-lN-N-N` resolves to
the library of its family, for example `core` to `kernel32.dll`
([`api_set.rs`](../../kernel/src/task/loader/windows/api_set.rs)). The same
library supplies names that an existing contract file does not forward. Unknown
families still fail with `ERROR_MOD_NOT_FOUND`. `build-pe-api-set.sh` builds the
guest test.

## `user32.dll`, `gdi32.dll` and `win32u.dll`

GUI applications remain outside the first acceptance step, but GUI imports need
an explicit shape now. The WXE route manifests define the first UI surface:

- `user32.dll` owns HWND-facing APIs: `MessageBoxA/W`, class registration,
  `CreateWindowExA/W`, `ShowWindow`, `UpdateWindow`, message retrieval,
  dispatch, timers and standard window procedure entry points.
- `gdi32.dll` owns HDC/HGDIOBJ APIs: compatible DC creation, object selection,
  stock objects, pens, brushes, text measurement/output, rectangle fill and
  basic blits.
- `win32u.dll` owns the lower UI-call boundary used by modern Windows user and
  GDI paths. In WXE it routes to the WXE UI backend, which maps onto
  `libanyui.so` exports such as `anyui_create_window`, `anyui_create_control`,
  `anyui_canvas_draw_text`, `anyui_measure_text` and `anyui_run_once`.

Tier 0 console programs may import these DLLs only if the called exports either
have a harmless console fallback, such as `MessageBoxW` printing a diagnostic
and returning `IDOK`, or fail predictably with a Win32 unsupported-function
error. GUI subsystem images are still rejected by the PE loader until the WXE
UI backend exists.

See [Win32 UI Surface](ui.md) for the implementation plan.

## Version Profile

WXE should expose one named Windows compatibility profile first, for example:

```text
WXE_NT_PROFILE=win10_19041
```

This profile controls:

- `RtlGetVersion`
- PEB version fields
- file version resources on WXE DLLs
- supported api-set aliases
- WXE `ntdll.dll` syscall service IDs

The profile is a compatibility contract for WXE's own DLLs, not a promise that
every Windows 10 syscall number used by arbitrary raw-syscall binaries works.

## Thread pool timers, waits and views at an address (PE32+)

`CreateThreadpoolTimer` and `CreateThreadpoolWait` create work objects of the
same pools and cleanup groups as `CreateThreadpoolWork`
(`libs/libwxecore/threadpool_timer.h`). One scheduler thread per process waits
for the nearest deadline or a signalled object and then submits the callback.
A periodic timer keeps its phase and skips periods that elapsed while its
callback was still queued. One `SetThreadpoolWait` serves one callback.

`MapViewOfFileEx` maps at the requested address or fails: an address off the
64 KiB granularity gives `ERROR_MAPPED_ALIGNMENT`, an occupied one
`ERROR_INVALID_ADDRESS`. `RtlAddFunctionTable` registers a fixed unwind table
for generated code. Loaded modules take precedence in the lookup.

`tests/compat/build-pe-kernel64.sh OUT.exe` builds the test, exit code 0.

## Direct2D geometries (PE32+)

Paths, rectangles, rounded rectangles, ellipses, groups and transformed
geometries share one representation: flattened edges with a fill mode
(`libs/libwxecore/d2d_path.h`, `d2d_geometry.h`). `AddArc` accepts rotated
ellipses and scales radii that are too small. Bounds, widened bounds, hit
tests, length, point at length, `Simplify` and `Stream` work on these edges.
`Simplify` reports lines only. `CompareWithGeometry`, `CombineWithGeometry`,
`Outline`, `Tessellate` and `ComputeArea` still return an error. The runtime
test (`build-pe.sh`) covers the geometries.

Stroke styles have caps, joins, dashes and fixed or hairline widths, also in
`Widen` (`d2d_stroke.h`). Layers clip to a geometry, a brush and an opacity
(`d2d_layer.h`). The blend modes of the target are in `d2d_blend.h`. Blur and
shadow (`d2d_blur.h`), scale and the 2D transform are available as effects.
`tests/compat/build-pe-d2d-paint.sh OUT.exe` builds the test for these parts,
exit code 0.

## Network List Manager and interface names (PE32 and PE32+)

`CLSID_NetworkListManager` provides `INetworkListManager`,
`INetworkCostManager` and their connection points (`win32/netlist.c`). The
adapter counts as connected to the Internet when it has a link, an address, a
gateway and a name server. WXE contacts no external host to find out, so a
router without an uplink still counts as connected. Subscriptions are
accepted, but `ConnectivityChanged` is not raised yet, and network objects are
not available. `InternetGetConnectedState` uses the same state.

The adapter has a GUID that is derived from its index. IP Helper converts
between GUID, LUID and index, and `GetIfEntry2`, `GetIfEntry` and `GetIfTable`
describe the adapter without traffic counters. `GetBestRoute2` names the
interface, the router and the own address for a destination; Node.js does not
start its name resolution without it. There is no IPv6 route, and none to
127.0.0.0/8 while a network adapter is present. `tests/compat/build-pe-netlist.sh OUT32 OUT64` builds the
test, exit code 0. It needs a guest with a gateway and a name server; QEMU user
networking with `restrict=on` hands out neither.

`CreateSortedAddressPairs` gives the local address for each destination, in the
order of RFC 6724. WXE has IPv4 only: IPv6 destinations are left out, unless
they are IPv4-mapped. Windows does not document what it does with destinations
that it cannot reach. `tests/compat/build-pe-address-pairs.sh OUT32 OUT64`
builds the test, exit code 0.

## Suspending threads and processes

`SuspendThread`, `ResumeThread`, `NtSuspendProcess` and `NtResumeProcess` (PE32+)
use a count per thread in the scheduler (`kernel/src/task/scheduler/frost.rs`). A
suspended thread stops at its next return to user mode. A system call in progress
finishes first, because it may hold a kernel lock. Exiting threads run on, so a
suspended process can be terminated. `CREATE_SUSPENDED` counts once. In PE32,
`SuspendThread` accepts the first thread of a child process only. Test: `tests/compat/windows_suspend.c`.

`CreateProcessW` accepts `CREATE_SUSPENDED`. The process is
complete, but its first thread waits for `ResumeThread`.

`CreateProcess` accepts one of the classes IDLE, BELOW_NORMAL, NORMAL and
ABOVE_NORMAL, and refuses two at once with error 87. Without a class the child
is NORMAL, or gets the class of its creator if that is lower. The HIGH and
REALTIME classes are refused. Test: `tests/compat/windows_start_priority.c`.

## Memory of another process

`ReadProcessMemory`, `WriteProcessMemory`, `VirtualAllocEx`, `VirtualFreeEx`,
`VirtualProtectEx` and `VirtualQueryEx` (PE32+) work on every process whose handle
carries the right (`PROCESS_VM_READ`, `PROCESS_VM_WRITE`, `PROCESS_VM_OPERATION`,
`PROCESS_QUERY_LIMITED_INFORMATION`). They fail once the process has ended.

- Private memory behaves as if its owner had touched it: committed pages read as
  zeros, reserved ones end the copy with `ERROR_PARTIAL_COPY`.
- `WriteProcessMemory` writes program code, but no read-only data. A page that
  processes share until the first write gets a copy of its own.
- Not implemented: pages that are swapped out, and `NtAllocateVirtualMemory`,
  `NtProtectVirtualMemory` and `NtFreeVirtualMemory` for another process.

The kernel part is `kernel/src/memory/virtual_mem/foreign.rs`.
Test: `tests/compat/windows_remote_memory.c`.

## Restricted tokens (PE32+)

`CreateRestrictedToken` limits a new process (`CreateProcessAsUserW`) or a thread.
The kernel holds the limits (`kernel/src/task/restriction.rs`) and only ever
subtracts from the rights of the caller. A token record in user mode grants nothing.

| Request | Effect |
| --- | --- |
| Disabled SIDs | User, group, administrators, authenticated users and everyone no longer grant access. This also ends the exemption of uid 0 |
| Restricting SIDs | Every access needs a second grant to one of them |
| `SetTokenInformation(TokenIntegrityLevel)` | Below medium nothing without a lower label can be changed. A level cannot be raised |
| `SetThreadToken` on the suspended first thread | It starts with these rights until `RevertToSelf`. Other threads and child processes get those of the process |

The limits cover files, folders, processes, named objects, pipes, RPC ports and
services. A process that keeps no access for everyone also loses network, sound,
screen, printing and starting programs. Inherited handles keep working.

A token of a desktop session names that session (`TokenLogonSid`, S-1-5-5-0-session)
and lists it as a group. `DuplicateHandle` gives a second handle to the same token with
the same or fewer rights, within its process.

`SetTokenInformation(TokenDefaultDacl)` keeps the list and returns it. New objects still
get the standard access of user and administrators. A program can therefore not rely on a
stricter default list.

Every token holds `SeChangeNotifyPrivilege` and no other privilege. `AdjustTokenPrivileges`
and `CreateRestrictedToken` can remove it from a token. A new process has it again.

Services of the machine and the programs that they start have no desktop, as in session 0 of Windows. `CreateWindow` succeeds and messages work, but the window is neither on the screen nor in the dock and never gets the keyboard. `MessageBox` fails with error 1459. The system log has its text as one line. `MB_SERVICE_NOTIFICATION` makes no difference yet. File dialogs and tray symbols fail, too. An approved installation has the same account as a service and still shows its windows. Test: `tests/compat/windows_accounts.c`. `ProcessIdToSessionId` and `TokenSessionId` report 0 for them. Every other program of the signed-in user or of root has the session of the desktop, which `WTSGetActiveConsoleSessionId` names.

**A service that fails is started again if it asks for that.** `ChangeServiceConfig2W`
stores the recovery settings in the key of the service, as Windows does:

1. The kernel notes when the process of a running service ends without the
   status `SERVICE_STOPPED`, or stops with an error (`syscall/windows/services.rs`).
2. `services.exe` fetches these notes with function 10 of service `0x02c2`. It
   counts the failures and picks the action. The last one in the list stands for
   all further failures, and the count starts again after the reset period.
3. It starts the service after the delay, or runs the failure command. It never
   restarts the computer.

A service that reports its own end is only restarted with
`SERVICE_CONFIG_FAILURE_ACTIONS_FLAG`. `services.exe` starts with the system and
only if a service starts automatically. Without one, or before the next start
of the system after the first such service was installed, nobody restarts anything.

Not implemented: `WRITE_RESTRICTED`, and limits for messages and the clipboard without a job. `SetSecurityInfo` changes the access list of services
only, for PE32 and PE32+. For other objects it reports `ERROR_NOT_SUPPORTED`, as does
`AddConditionalAce`. `MiniDumpWriteDump` writes no dump. PE32
programs are limited too, but cannot create such tokens.
Test: `tests/compat/windows_restricted_token.c`.

## Named pipes

`\\.\pipe\` is a directory: `GetFileAttributesW`, `FindFirstFileW` and, for
PE32+, `NtQueryDirectoryFile` show the pipes of the user. A query leaves a
waiting instance to its client. `LoadLibraryW` maps a program without its
imports, TLS and entry point. `ReportEventW` writes to the Application log
(`C:\Windows\System32\config\AppEvent.Evt`), which `ReadEventLogW` reads.

PE32 and PE32+ programs share one implementation, and both can talk to each other.
`PIPE_NOWAIT` is supported: `ConnectNamedPipe` then reports `ERROR_PIPE_LISTENING`
until a client comes, which is how WiX setup programs wait for their elevated half.
Overlapped reads and `ConnectNamedPipe` stay pending with an event, a completion port or
neither; `GetOverlappedResult` waits for each of them and `CancelIo(Ex)` or closing the handle ends them.
`CallNamedPipeA/W` connects, exchanges one message and closes. In PE32
programs completion ports accept named pipes, but no files yet. The
[pipe test](../../tests/compat/windows_pipe_wait.c) and the
[call test](../../tests/compat/windows_pipe_call.c) cover this for both.

### Reads

A read of no bytes waits until there is data and takes none of it, so an event loop such
as libuv can wait at its completion port. `PeekNamedPipe` works on both ends of a named
pipe and reports what is left of the first message.
Test: `tests/compat/windows_secure_pipe.c`.

## Jobs and creation attributes (PE32+)

The kernel knows each job, its members and the job around it (`kernel/src/task/jobs.rs`).
Processes that a member starts belong to the job too.

| Limit | Effect |
| --- | --- |
| `JOB_OBJECT_LIMIT_ACTIVE_PROCESS` | Counts all processes of the job. One too many ends with `ERROR_NOT_ENOUGH_QUOTA`. A limit below the current number keeps the members and stops new ones |
| `JOB_OBJECT_LIMIT_PROCESS_MEMORY` | Limits the committed private memory of each process |
| `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, `TerminateJobObject` | End all processes, including those started by members |
| `JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK` | Processes that members start stay outside the job, but inside the jobs around it |
| `JOB_OBJECT_UILIMIT_HANDLES`, `_GLOBALATOMS` | No access to windows of other processes, also not of other members, and none to global atoms |
| Other `JOB_OBJECT_UILIMIT_*` | Accepted. A WXE program cannot do these things to others anyway |

The completion port reports `ACTIVE_PROCESS_ZERO` when the last process has gone, but
`NEW_PROCESS` and `EXIT_PROCESS` only for processes that the creator assigned itself.
Limits set later reach these processes only. A name leads to the same job again
(`CreateJobObjectW`, `OpenJobObjectW`), but only in the process that created it. Other
limits, named jobs of other processes and `CREATE_BREAKAWAY_FROM_JOB` report
`ERROR_NOT_SUPPORTED`.

`UpdateProcThreadAttribute` accepts the job list, the child process policy (enforced by the
kernel, `ERROR_CHILD_PROCESS_BLOCKED`), mitigation options that
`GetProcessMitigationPolicy` offers, and two attributes that only concern packages.
`DETACHED_PROCESS` gives the NUL device for standard streams that would be a console.
`SetPriorityClass` and the power throttling of `SetProcessInformation` work for other
processes too. The two highest classes report `ERROR_NOT_SUPPORTED`.
Test: `tests/compat/windows_job_limits.c`.

## COM objects in other processes (PE32 and PE32+)

`CoGetClassObject` and `CoCreateInstance` with `CLSCTX_LOCAL_SERVER` look for a class in
this order: a running server, the service of its `AppID`, the command line in
`LocalServer32`, which WXE starts with `-Embedding`. Client and server may differ in width.

- Each process has an endpoint in the kernel's local RPC, and one more for each class that
  it serves (`kernel/src/syscall/windows/rpc.rs`, `libs/libwxecore/remote.h`). A message
  names an object by number, never by address.
- Method calls go through the proxies and stubs that MIDL generates
  (`Interface\{iid}\ProxyStubClsid32` or `CoRegisterPSClsid`). WXE interprets their format
  strings (`win32/ndr_com.h`), including `BSTR` and `VARIANT`. Lengths in a message are
  checked before the server sees it. `IClassFactory` needs no proxy DLL.
- An object runs in its own apartment. Objects of a single-threaded apartment wait for its
  message loop, and a waiting client in such an apartment still serves calls itself.
  A call counts as the posted message `WM_USER`: it runs when the program takes a message that
  its filter admits. `PeekMessage` with `PM_NOREMOVE` only reports that one is waiting.
- References and `LockServer` belong to the client. If it ends without releasing them, the
  server drops them within a few seconds.
- A server that registers with `REGCLS_SINGLEUSE` gives up the name of the class with its
  first client. The next client starts another server, also while the first one runs on.
- Interface pointers travel in both directions, as parameters, as results and inside a
  `VARIANT`. So does an interface that derives from `IDispatch`: its proxy forwards the four
  Automation methods and interprets the rest.
- `CoSetProxyBlanket`, `CoQueryProxyBlanket` and `CoCopyProxy` keep the settings per proxy.
  `CoImpersonateClient` gives the server thread the token of the caller, at the level that
  the caller allowed.

Not supported yet: `SAFEARRAY` as a parameter, `VT_BYREF` in a `VARIANT` of a MIDL proxy,
`[call_as]` methods, and calling a proxy from another apartment. A 32-bit client of a 32-bit server with a message loop also uses the older
way for Automation objects; the two do not share the identity of an object.

Tests: `tests/compat/windows_com_remote.c` (two processes, both widths and apartments),
`tests/compat/windows_com_single_use.c` (several servers of one class),
`tests/compat/windows_com_stubs.c` (proxy and stub, forged messages).

## Thread pool of both widths

`CreateThreadpoolWork`, timers, waits and cleanup groups come from one source
for PE32 and PE32+ (`libs/libwxecore/threadpool.c`, `threadpool_timer.h`). Timer queues
(`win32/timer_queue.c`) use it as well. Test: `tests/compat/build-pe-pool.sh`.

## Files as data, resources and large views

`LoadLibraryEx` with `LOAD_LIBRARY_AS_DATAFILE`, `_EXCLUSIVE` or `AS_IMAGE_RESOURCE` opens a
file on any path, also when a module of the same name is loaded. `EnumResourceTypes`,
`EnumResourceNames` and `EnumResourceLanguages` read such a file and loaded modules alike.
A view of an image larger than the limit of a shared memory object works from a snapshot.
Tests: `build-pe-resource-names.sh`, `build-pe-large-view.sh`.

Views that only read, private views and images without code load their pages on first access
if the file has 256 KB or more (`kernel/src/fs/vfs/mapped/`, `kernel/src/memory/vma/lazy_files.rs`).
Processes share these pages. While the file is open for writing somewhere, the section loads
all of it at once, as smaller files do.

- A view that only reads shows what is written to the file. Pages whose protection was changed
  with `VirtualProtect`, and private views, keep what they have loaded. Windows shows changes there, too.
- A file cannot become shorter while a section or view of it exists: error 1224. This ends with
  the last handle and view, also when the process is terminated.
- A page that cannot be read raises `EXCEPTION_IN_PAGE_ERROR`.

Test: `build-pe-view-on-demand.sh` makes `viewdemand` (rules above), `viewrace` (reading, protecting and
writing at the same time, 40 seconds) and `viewimages` (compares the images of all DLLs in directories
with their files).

## Application hives

`RegLoadAppKey` opens a registry file as a private hive (`libs/libwxecore/registry_app.h`).
All processes that open the same file share its contents. They go back to the file with
`RegFlushKey`, with the last handle of a process and when a process ends, but not at
regular times in between. Test: `build-pe-app-hive.sh`.

## Type libraries

64-bit programs read libraries in MSFT format from a file, a resource or the registry
(`win32/typelib_format.c`), list their types, call through `ITypeInfo::Invoke` and
`DispCallFunc`, and register them with `RegisterTypeLib`. `IRecordInfo` describes records in
a `VARIANT` or a `SAFEARRAY`. WXE writes its own `stdole2.tlb` from the public Automation
definitions (`libs/libwxecore/stdole.rs`). 32-bit programs keep their own reader, see the
[overview](README.md). `LoadRegTypeLib` and
`QueryPathOfRegTypeLib` take the highest minor version from the wanted one on. Registering a
library that is already there writes nothing, so programs that do it at every start also work
for accounts that may not change the machine. Interfaces that cannot be entered do not make it
fail. `RegisterTypeLibForUser` writes below `HKCU\Software\Classes`. Writing libraries (`CreateTypeLib2`) and SLTG libraries in 64-bit
programs are missing. Tests: `build-pe-typelib-walk.sh`, `build-pe-records.sh`.

## XML events (SAX)

`msxml6.dll` offers `SAXXMLReader`, `MXXMLWriter` and `SAXAttributes` in both widths
(`win32/sax*.c`). The reader checks the whole document before the first event. DTDs are
refused. The interfaces for scripts are missing. Test: `build-pe-sax.sh`.

## The WebBrowser control

The class `Shell.Explorer.2` (`IWebBrowser2`) exists for 32-bit and 64-bit programs
(`win32/webbrowser.c`). Without a browser runtime it shows blank pages and the text of pages
that the program writes itself. It shows web pages through the WebView2 runtime, if that is
installed for the width of the program. In a 32-bit program every COM method removes its own
arguments from the stack. Methods without a function therefore come from `win32/com_stubs.h`,
where the number of arguments is part of the name. Test: `build-pe-webbrowser.sh OUTPUT [32]`.

When the control shows “This page cannot be displayed”, check the
`wxe browser:` debug messages. They distinguish an unsupported address type,
a missing runtime registration, a DLL load or entry point failure, a data
folder problem, environment or controller creation failure and a rejected
navigation request. These messages omit the address and local paths.
A missing runtime and an unsupported protocol can both produce
`NavigateError` with `0x800c000d`.

Run the windowless probe in both widths with `wxe run` after `wxe setup`.
The probe writes a document into `about:blank`, cancels an unsupported
navigation in `NavigateError`, then starts a replacement from the same
event. It checks the original document, location, title, busy state,
completion events and history. It also checks the uncancelled error path.
On the clean 0.6.9171 guest both probes exited with 30 using WXE from
0.6.9436 and with 0 after the correction. This exercises the local
control. It does not test a sign-in or restore an already accepted
WebView2 navigation.

### Local WebView2 test

The [Win64 probe](../../tests/compat/windows_webview2.c) opens a fixed
version of the Microsoft runtime through its loader. It checks the source
of both script messages, exchanges `ready`, `ping` and `pong`, and verifies
the final addresses, titles and HTTP status codes. The guest can reach
only the local test server through the forwarded port. Supply a private
copy of the x64 runtime and loader. Keep both out of the system image.

```sh
python3 tests/compat/windows_webview2.py --nvme --output "$NEW_DIRECTORY" \
  --runtime "$RUNTIME" --loader "$LOADER"
```

The runner uses the clean shared base. To test a different build, supply
its matching `--kernel` (ELF), `--wxe` and `--wxeui`. A mixed run with
the old kernel and newer WXE ended at controller creation with
`0x80070002` before the browser process started. The newer WXE sends
a command-line flag that the old kernel rejects.

On 30 December 2026 the probe passed on clean 0.6.9171 (`a71286e53c96`)
and again on that base with the 0.6.9436 kernel, wxeui and WXE with the
local error handling changes. Runtime 159.0.4402.72 loaded the first
page, exchanged messages, followed a 302 to a second page and showed
the title of the 404 response. Both processes exited with 0.

Add `--control` to test [WebBrowser runtime discovery](../../tests/compat/windows_webpage.c)
before the direct WebView2 test. Use a disposable clean guest without an
existing WebView2 policy. The [helper](../../tests/compat/windows_webview2_policy.c)
only writes a newly created policy key in that guest. It exits with 183
if the key already exists. The runner deletes the overlay at the end.

In separate tests on both guest configurations,
copying the fixed runtime alone left the control without a registered
folder. It reported `0x800c000d` before any HTTP request. Setting the
`*` string under `HKCU\Software\Policies\Microsoft\Edge\WebView2\BrowserExecutableFolder`
to the fixed version directory in the temporary guest let the same probe
load the page, handle the custom scheme redirect, report 404 and submit
the form. The probe used the isolated server address `10.0.2.100:8795`.
Neither probe establishes why Word's Account → Sign in dialog failed
in [#2215](https://github.com/brianmayclone/anyos/issues/2215).

### WebBrowser clipping

The embedded window covers the intersection of the object and clip rectangles.
WXE keeps the page size and offsets the content when the host clips its left
or top edge. An empty intersection hides the child. Expanding it respects
an explicit OLE hide request.

Build [the windowed probe](../../tests/compat/windows_webbrowser_clip.c) with
both MinGW targets. Run each executable after `wxe setup` at 100% scale.
The test uses a blank page in a black 340×260 host at screen position
(100, 100). The object occupies (20, 20)–(300, 220) in host coordinates.
Capture the host at each `WebClip` line and check the white rectangle separately
from the three `WindowFromPoint` results. A browser or descendant counts as 1,
the host as 0.

| Stage | Expected white area in host coordinates | Hits |
| --- | --- | --- |
| 0, 2, 5 | (20, 20)–(300, 220) | 1,1,0 |
| 1 | (20, 20)–(300, 100) | 1,0,0 |
| 3 | (100, 100)–(300, 220) | 0,0,1 |
| 4 | None | 0,0,0 |
| 6 | (40, 100)–(300, 220) | 0,1,0 |

The points are (80, 60), (80, 160) and (80, 240). Stage 3 uses (80, 160),
(180, 60) and (180, 160). Stage 6 tests (80, 230) last, inside the clip but
below the object. Stages 0–5 use `SetObjectRects`. Stage 6 starts again with
the clip supplied by `GetWindowContext` alone. Exit bits 16, 32 and 64 flag
hit mismatches in the first three stages and 128 covers later stages.
The test also checks deactivation, child destruction and site references.

On 29 December 2026 the stock clean 0.6.8375 guest (`6fe6ecbe7f40`) returned
160 in both widths. The white area stayed at 280×200 through all stages.
With WXE 0.6.8447 built from `729de85544` plus the clipping change in the
same guest configuration, both probes returned 0 and all 14 host captures
matched pixel for pixel. The existing windowless WebBrowser tests passed
in both widths on both runs. The default probe explicitly redraws the host. Live
WebView2 content and the launcher in #2437 remain untested here.

#### Clipping a local notice

Pass `text` to the same executable to navigate to `wxe-unknown:page`.
The control displays its own error notice without a server. Capture the
first host image and confirm that the page contains text before using it
as a reference. For each later capture, compare the whole host with a black
background plus the corresponding crop of the first image, at the same
coordinates. Exit 0 alone does not check the pixels.

In stage 7 the test clips the object out, issues `OLEIVERB_HIDE` and restores
the full clip. The host should stay black and all three hits should select
the host. Stage 8 activates the object again and should match stage 0.

On the same WXE 0.6.8447 build, both widths returned 0 and matched the
reference crops. Of the 1,366 nonwhite pixels on the page in stage 0,
none remained in stage 1 and 1,030 remained in stage 3. Stage 7 was
entirely black. Stage 8 restored the complete notice in both widths.

Pass `auto` to repeat the nine text stages without the host calling
`RedrawWindow`. The control still invalidates its own window and the host
pumps messages. With the same WXE build, both widths returned 0. All 18
captures of the 340×260 host matched the corresponding `text` captures
pixel for pixel, including the areas uncovered by moving or hiding the
child. The comparison covers the sampled frames only.

## Text services (`msctf.dll`, PE32 and PE32+)

No text service such as an input method is installed in WXE. Typed characters
reach every program as `WM_CHAR`. Programs still set up the Text Services
Framework at their start, and WebView2 cannot do without it. The parts:

| Source | Contents |
| --- | --- |
| `win32/text_services.c` | Thread manager, documents, focus, class objects |
| `win32/text_context.c` | Contexts: up to two per document, `ITfSource`, the status of the program's store |
| `win32/text_compartment.c` | Compartments of threads, documents and contexts, and those the whole program shares, with `ITfCompartmentEventSink` |
| `win32/text_profiles.c` | `CLSID_TF_InputProcessorProfiles`: the languages of the keyboard layouts |

What is missing answers with an error instead of an empty success:

- `RequestEditSession` returns `E_NOTIMPL`. Without an edit session there is no
  lock, so selection and ranges answer `TF_E_NOLOCK`.
- The text store of a program gets no sink, because nobody waits for its
  changes. `ITfTextEditSink` can be registered and hears nothing, as there are
  no edit sessions.
- Properties, views, key and message interfaces and the registration of text
  services do not exist. The shared compartments end with the process; Windows
  keeps them for the desktop.

`tests/compat/windows_text_services.c` covers both widths.

## End of a thread

When a thread ends, every library that is loaded at that moment is called once with
`DLL_THREAD_DETACH`, the last one first. This also applies to libraries that were loaded after
the thread began, and to every way to end: a return, `ExitThread` and
`FreeLibraryAndExitThread`. For 64-bit programs the kernel names the libraries
(`threads::next_detach`), `finish_worker` in `msvcrt.asm` calls them. Test:
`build-pe-thread-end.sh DIRECTORY`.

## Security information of files

`GetFileSecurity` and `GetNamedSecurityInfo` build the owner, the group and the access list
of a file from its anyOS owner, group and mode (`win32/file_security.c`). The auditing list
needs a privilege and fails with `ERROR_PRIVILEGE_NOT_HELD`. Tests: `build-pe-filesecurity32.sh`.

`SetNamedSecurityInfoW` changes the list of a file or directory that belongs to root, so
setup programs can copy the rights of one directory to another (`win32/file_rights.c`).
Three lists have an exact counterpart: only administrators, all others read, and everybody
changes everything. Every account belongs to the group Users, so rights for Users are
rights for everybody, and `Modify` counts as changing everything. Administrators need no
entry of their own where Users may do everything. In a directory the grants must also apply
to its children. What is in it already gets the new rights too, unless its owner or its
rights differ. Nobody opens a folder that all programs share, such as Windows, Program
Files itself or Common Files. Every other
list fails with `ERROR_NOT_SUPPORTED` and changes nothing. `SetFileSecurity` always fails
that way. Test: `build-pe-file-lists.sh`.

## Error reports, cabinets and HTTP settings

`wer.dll` accepts reports and discards them; nothing leaves the computer. `cabinet.dll`
unpacks cabinets through FDI in both widths. WinHTTP answers the calls for proxy settings
and time formats.

## WinMM output error messages

On 29 December 2026 the [error text probe](../../tests/compat/windows_waveout_errors.c)
failed on both PE32 and PE32+ in an offline anyOS 0.6.8213 guest
(clean `74d217130575`, four vCPUs, 4 GiB). Both loaded `winmm.dll` and
resolved `waveOutGetNumDevs`, `waveOutGetDevCapsA` and `waveOutGetDevCapsW`.
Both returned exit code 3. The low two bits mean that
`GetProcAddress` returned null with error 127 for
`waveOutGetErrorTextA` and `waveOutGetErrorTextW`, respectively.
The guest log named both missing exports for each process (#2594).

Run `bash tests/compat/build-pe-waveout.sh errors64.exe errors32.exe errors`.
Place both executables in `/System/bin` and run each with `wxe run`
after `wxe setup`. The optional mode imports only kernel32. The default
build still produces the playback test. If the error text functions
resolve, the extended probe checks multimedia codes 0–21 and waveform
codes 32–35 for nonempty terminated text. It expects error 9 for 22–31,
36 and UINT32_MAX. For error 2 it checks the returned prefix, termination
and guard bytes at capacities 0–4 against the [WinMM buffer rules](https://learn.microsoft.com/en-us/windows/win32/api/mmeapi/nf-mmeapi-waveoutgeterrortext).
Both extended builds again exited with 3 on this image, before any text
checks ran. The test does not open a sound device.

On a fresh overlay of the same base with WXE 0.6.8354, the same two
extended executables returned 0. Both ANSI and Unicode calls passed the
range, length and guard checks in both architectures. The implementation
uses fixed English descriptions. The test checks the prefix against the
full response from the same function and does not compare the wording
to a particular Windows language pack.

For direct imports, build with
`bash tests/compat/build-pe-waveout.sh direct64.exe direct32.exe direct`.
Both PE import tables listed the two names under `winmm.dll` and contained
neither `LoadLibraryW` nor `GetProcAddress`. The direct mode runs the same
text and buffer checks as the dynamic mode. The three adjacent export
lookups apply only to the dynamic mode. On a fresh overlay with the same
WXE 0.6.8354, both direct builds and both rebuilt dynamic probes exited
with 0. These synthetic clients do not test a game's startup.

### Playback after adding error descriptions

We also built the unchanged [playback test](../../tests/compat/windows_waveout.c)
with `bash tests/compat/build-pe-waveout.sh playback64.exe playback32.exe`.
In another offline guest with the same base and WXE 0.6.8354, we enabled
AC97 with the QEMU WAV backend and ran PE32 followed by PE32+.
Both returned 0, including the callback, event, volume, position, pause,
restart, reset and close checks. Each process opened two mono outputs
at 22,050 Hz. The 16-bit signal changes sign every 25 frames (441 Hz).
The 8-bit signal changes level every 40 frames (275.625 Hz).

The combined recording contained 160,768 stereo frames at 48 kHz with
16 bits per sample. We measured the left channel in consecutive 100 ms
blocks from the start of the file. The table shows rounded magnitudes at
each frequency, computed as twice the absolute Fourier sum divided by
4,800. Block numbers start at zero.

| Block | 275.625 Hz | 441 Hz |
| ---: | ---: | ---: |
| 1 | 4,860 | 1,452 |
| 7 | 4,848 | 57 |
| 12 | 21 | 1,424 |
| 16 | 4,832 | 1,349 |
| 22 | 4,846 | 57 |
| 29 | 31 | 1,422 |

Both sequences are consistent with the first output pausing while the
second continues, then resuming after the second finishes. The WAV file
has no process markers. This checks virtual output only.

ClassiCube imports the ANSI name (#1406). This does not establish that
the game called it or that a missing export affected its startup.

## 32-bit programs: fibers, sound and older names

`win32/fibers.c`, `win32/core_audio.c` and `win32/wave_out.c` serve both widths. `waveOut` mixes up
to 16 outputs. In PE32 programs it hands its mix to DirectSound's mixer, which owns the sound
queue of the process, so both can play at once. Tests: `build-pe-wasapi.sh` and
`build-pe-waveout.sh`, exit code 0, or 20 without a sound device.

`win32/core_audio_capture.h` records from the microphone through `IAudioCaptureClient`.
anyOS asks the user as for any other program. Until the answer, and after a refusal, the
program gets silence at the usual pace, and it is not asked again before it starts anew.
With `AUDCLNT_STREAMFLAGS_LOOPBACK` it records what all programs play, behind a question
of its own. Test: `build-pe-wasapi-capture.sh`, with `LOOPBACK=1` for the sound of the
system, exit code 0 with sound, 30 with silence, 20 without a microphone or output.

`msvcrt.dll` offers the older names that libraries packed with UPX ask for. `ws2_32.dll` and
`wsock32.dll` also answer to numbers, and `WSAAsyncSelect` sends its window messages. Tests:
`build-pe-msvcrt-names32.sh`, `build-pe-socket-messages.sh`.

Handles that one program copies into another also work between 32-bit and 64-bit programs.
Test: `build-pe-mixed-handles.sh`.

## Multimedia tasks, cameras and regions

`avrt.dll` (`win32/multimedia_tasks.c`) raises the priority of threads for sound and
video, at most to `THREAD_PRIORITY_HIGHEST`. `avicap32.dll` (`win32/video_capture.c`)
says that there is no camera. Both serve both widths. Test: `build-pe-multimedia.sh`,
exit code 0.

`setlocale`, `_create_locale` and with them `std::locale` know the regions en-US, de-DE
and en-GB, as `en-US`, `German_Germany.1252` or `de-DE.UTF-8`. Without a code page a
region uses 1252. Other names fail. `localeconv`, `printf` and `strtod`
follow the region. PE32 programs have only the C locale. Test:
`tests/compat/windows_crt.c`.

## Checking the files on drive C

WXE compares its own files on drive C with the content in the program when
anyOS starts and for `wxe status`. If all are right, `runtime-files` in the
database folder remembers the build of WXE and the size and time of each file.
The start of a Windows program only compares those. If one differs, or a file
was written less than four seconds before the check, the content is compared
again and repaired if needed. Only files in `System32` and `SysWOW64` of the
shared drive are trusted this way, because changing them or their times needs
the permission to maintain Windows programs. For all others the content counts
at every start. The code is in
`libs/libwxecore/src/runtime_files.rs`.

## AMD Vulkan PE64 startup imports

The AMD model first loaded amdvlk64.dll and called an unresolved
VirtualAlloc2FromApp while setting up its thread-local allocator. The
import inventory covered 298 eager entries and two delay imports. The
loader also looked up FlsGetValue2 dynamically. The model run describes
the failure before the changes below.

* VirtualAlloc2FromApp supports the current process, non-executable
  private pages and one address requirement. The upper bound is
  inclusive. Explicit reservations go through VirtualAlloc and never
  overwrite a live mapping. Placeholder replacement requires an exact
  vacant range. A constrained search stops after 4096
  queries. Constrained top-down allocation and NUMA remain
  unsupported. With verbose serial output, the first eight failures
  report size, allocation type, protection, parameter count, whether a
  base was specified, and the error in hexadecimal.
* OpenFileById can reopen the exFAT reference file with a matching
  FileId or ExtendedFileId. It compares both the volume and the file
  identity after opening. Looking up other files by ID needs a volume
  index. GetFinalPathNameByHandleA measures the converted byte count.
* UuidCreateSequential uses a process-local random multicast node and
  monotonically increasing UUIDv1 timestamps. It reports local scope.
* The library-loader contract forwards LoadStringA to USER32.
  FlsGetValue2 preserves the caller's last error.

Build the standalone probe with
`tests/compat/build-pe-amd-icd-imports.sh OUT.exe`. Run the resulting
PE64 file in a fresh guest with write access to C:\Users\Public.
Exit zero covers the API calls, with file identity conditional on
FileIdInfo support. The probe does not load a vendor driver.

## PE64 extended memory reservations

VirtualAlloc2, VirtualAlloc2FromApp and NtAllocateVirtualMemoryEx share
the same search for a suitable free region. Only the current process is
supported. The native call rounds the size up to whole pages. For a
nonzero address requirement the upper bound is inclusive and the alignment
must be a power of two of at least 64 KiB. FromApp rejects executable
protection. The other paths retain the process policy on dynamic code.

A placeholder is a PAGE_NOACCESS reservation. VirtualFree can split a
proper subrange with MEM_RELEASE | MEM_PRESERVE_PLACEHOLDER and merge
adjacent vacant placeholders with MEM_RELEASE | MEM_COALESCE_PLACEHOLDERS.
Replacement requires the exact interval. The VMA remains occupied during
replacement and restoration. VirtualFree restores private replacements,
UnmapViewOfFile2 restores pagefile views. Both reject preservation on
ordinary allocations or views.

MapViewOfFile3 supports read or read/write pagefile replacements, with
page-aligned offsets and addresses. Copy-on-write replacement returns
ERROR_NOT_SUPPORTED. VirtualProtect accepts unchanged shared permissions
only if the entire requested range is committed within one reservation.
It reports the current protection. File and image replacement, changing
protection of a shared reservation, large pages, NUMA requests and
constrained top-down placement are unsupported. Ordinary views use the
existing mapping checks. Extended allocation does not establish support
for a specific GPU or ray tracing.

Run `tests/compat/build-pe-placeholders.sh OUT.exe` and start the PE64
probe with WXE. Exit zero checks address selection, private replacement,
two aliases of one section after handle closure, preservation and release.
The test also checks that invalid output pointers and failed protection
changes leave the reservation intact.
