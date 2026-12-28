# ARM64 WXE user-mode probes

From the repository root, use the matching Clang, LLD and LLVM tools
and a host Rust compiler.

```sh
python3 -B scripts/arm64/build-wxe-user.py
python3 -B tests/compat/wxe-arm64/check.py .work/wxe-user
python3 -B tests/compat/wxe-arm64/unwind.py
```

The first command builds 35 DLLs (including five fixtures) and 64 freestanding PE32+ tests.
The second validates their imports, service stubs and exports using LLVM
and the production PE reader. It also runs host tests for valid and
malformed FH3 and FH4 metadata. The third executes the unwind decoder on
the host. None of these commands boots the guest.

Use a private guest disk with the ARM64 WXE loader and services enabled.
Place wxe-factory.dll and wxe-events.dll alongside the EXEs and the other DLLs in `C:\Windows\System32` and the EXEs in writable
`C:\test`. Keep at least one ordinary nonempty ASCII environment variable.
The ARM64 builder also compiles twenty-nine unchanged Windows C probes from
the parent directory. Select one or more with `image.py --shared`.
Each requires exit code zero. This group passed on the ARM64 desktop.

```sh
python3 -B tests/compat/wxe-arm64/image.py --shared filetime fileidentity createfile2 pipehandle pipewait windowsize windowtext staticwindow registryspeed menu accel editlines combo tabs loopwakes timerthread messagelimit focus messagerect gdipquality gdipshapes gdiptext gdipwindow measuretext hiddenpaint sysbrush fixedtext dibcolors clipregion
```

The hiddenpaint probe checks that UpdateWindow and rectangular RedrawWindow
retain invalid areas while a window or an ancestor is hidden. Region handles,
recursive redraw and non-client flags are unsupported on ARM64.

The sysbrush probe verifies system brush lifetime and SHLWAPI HLS color
conversion. The fixedtext, dibcolors and clipregion probes cover fixed-pitch
fonts, ANSI list box messages, DIB palettes, blits and clipping.

The measuretext probe exercises DrawText on memory and hidden list box
DCs. The window probe checks list box registration by name and atom,
ANSI and Unicode item text, sorting, item data and multiple selection.
The subclass callback re-enters the list with a Unicode LB_GETTEXT while
forwarding an ANSI LB_GETTEXT through DefSubclassProc. Both buffers are checked.

The four shared GDI+ probes cover quality settings, paths and gradients,
text layout and window graphics. The separate windows_gdip_codecs.c
probe assumes exact pixel round trips for every advertised encoder. On
ARM64 its check 12 fails for JPEG. The native gdiplus probe checks JPEG
with a per-channel tolerance and requires exact BMP and PNG pixels.

The focus probe checks the order of WM_KILLFOCUS and WM_SETFOCUS,
repeated requests, redirection and destruction during a callback. ARM64
does not run CBT hooks. The messagerect probe queries message-only windows
from two threads and checks system cursor IDs.

The timerthread probe starts and cancels a window timer from another thread.
The messagelimit probe fills one thread's queue with 10,000 posts, checks
FIFO order and verifies that a second thread can still receive messages.

The tabs probe checks tab items, tooltip registration, deferred window
placement and timer messages. The loopwakes probe exercises cross-thread
timers, repaint requests, posted messages, event handles and timeouts.
The window probe checks object priority, queue masks and MWMO_INPUTAVAILABLE.
Wait-all checks two auto-reset events and a posted message. Timeouts must
leave both the handles and the queued input available for a later wait.

The combo probe checks item data, ANSI and Unicode strings, wrapping
searches, selection changes on insertion and deletion, and CBS_SORT.

The editlines probe checks line counts, indices, lengths and bounded ANSI
and Unicode reads before and after showing a multiline EDIT control.

The accelerator probe creates and copies a table, dispatches virtual keys
and characters as WM_COMMAND, then verifies rejection of a destroyed
handle. The dialog probe loads an RT_ACCELERATOR table, rejects a
resource of the wrong type and routes F2 and a character to WM_COMMAND
in both ANSI and Unicode modeless dialogs. It matches both command IDs
against an RT_MENU submenu and checks that destroying the parent frees it.

The menu probe checks item data, append and modify operations, submenus
and recursive ownership. It does not exercise interactive popup tracking.

The registry workload creates and reopens volatile subkeys below a
persistent user key and removes the mixed tree. It also checks 2,000
persistent values. ARM64 volatile keys use the existing RAM hive. The
registry probe checks replacement, binary and empty default values,
short buffers, metadata, enumeration and deletion on a volatile handle.

Run each EXE as a separate process. Use real.py for wxe-loopback.exe and image.py --file-dialogs for wxe-pickers.exe. Expect **42** unless the table
specifies another exit code. The shared Windows probes return zero on success
and a source line number on failure. For the window probe start
the compositor and install a matching ARM64 /System/bin/wxeui and
/Libraries/libanyui.so in the guest. The login screen suffices.

| Image | Checks |
| --- | --- |
| wxe-child.exe | Child command line, current directory, environment, standard handles, Win32 and CRT pipe I/O |
| wxe-spawn.exe | x86 and x64 rejection, anonymous and named pipe inheritance, explicit handle lists, thread handles, context, priority, suspension, job membership and limits, termination |
| wxe-port.exe | Completion packets, timeout, FIFO order and overlapped disk I/O with alertable completion routines |
| wxe-pool.exe | Work callback, mixed event and timer waits, access checks and timeout |
| wxe-pipe.exe | Named-pipe connect, pending read, event, cancellation and completion packets |
| wxe-watch.exe | Directory additions, removal and cancellation via IOCP |
| wxe-term.exe | Console handles, modes, titles, code page and screen state |
| wxe-listing.exe | Directory enumeration and volume metadata by handle. Ends with 0 |
| wxe-openopts.exe | File and directory type constraints for NtCreateFile and NtOpenFile. Ends with 0 |
| wxe-pipecall.exe | Both local named pipe prefixes, busy and partial replies, pending close, StrTrimW and in-memory SACL. Ends with 0 |
| wxe-duplicate.exe | DuplicateHandle without a target, pipe EOF and errors on closed handles. Ends with 0 |
| wxe-continue.exe | Vectored handler order, separate lists, removal and batched completion port reads. Ends with 0 |
| wxe-events.exe | Ctrl+C and Ctrl+Break: order of the handlers, process groups, restricted children, a handler set in DllMain, and one that hangs. Ends with 0 |
| wxe-heap.exe | Process and private heaps, enumeration, limits, locking and destruction |
| wxe-fiber.exe | Repeated stack switches, stack bounds and fiber-local callbacks |
| wxe-fiberseh.exe | Catch a software exception inside a fiber via the vcruntime140 SEH handler |
| wxe-fiberescape.exe | Unwind to the stack root and exit with 0xe0123456 |
| wxe-math.exe | Shared CRT math, floating-point status, private API-set imports and path components |
| wxe-keymap.exe | Shared key mapping and key name tests (exit 0) |
| wxe-crtthread.exe | Suspended CRT thread, return and explicit exit with FLS cleanup |
| wxe-classes.exe | COM class registration, lookup, suspension, revocation and apartment teardown |
| wxe-activate.exe | Register and instantiate a private in-process COM class |
| wxe-variant.exe | BSTR, VARIANT and SAFEARRAY ownership and copies |
| wxe-base.exe | API set import, calendar, locale, mapping, module, process and thread queries |
| wxe-streams.exe | Named pipes as standard streams of a child, found in its process parameters |
| wxe-fileinfo.exe | NtQueryInformationFile against the Win32 answers for the same file, with a cut name |
| wxe-files.exe | File operations, volume and device queries, machine name, version predicates and growable unwind tables |
| wxe-registry.exe | Registry enumeration, metadata, subtree deletion, restricted tokens |
| wxe-gitapi.exe | Service queries, in-memory ACL, NT file status codes and CRT process launch via wxe-child.exe |
| wxe-random.exe | CryptoAPI provider lifetime, RNG, hashes, HMAC, PBKDF2 and AES-CBC decryption |
| wxe-loopback.exe | Only with the optional curl installation on a disposable disk |
| wxe-net.exe | IP Helper adapter queries, TCP and UDP over IPv4 loopback and overlapped TCP completions |
| wxe-ole.exe | GUID creation and HGLOBAL stream |
| wxe-combase.exe | Windows Runtime string operations |
| wxe-shell.exe | Known folder path and ANSI and Unicode System32 paths through shfolder.dll |
| wxe-keyboard.exe | KbdLayerDescriptor and ToUnicodeEx for US, German, Swiss German, French and Polish layouts |
| wxe-paths.exe | SHLWAPI path helpers |
| wxe-version.exe | File version information |
| wxe-dialog.exe | Modal and modeless dialogs, resource IDs, ANSI and Unicode text, Enter and Escape |
| wxe-gdiplus.exe | GDI+ startup, ARGB bitmap, solid fill, pen stroke, text, BMP, PNG and JPEG round trips, metafiles and shutdown |
| wxe-gdi.exe | Memory DCs, top-down and bottom-up DIBs, BitBlt and pixel checks |
| wxe-window.exe | Class registration, class names, ancestry, control state, clipboard text transfer, subclass chain, paint, FillRect, TextOutW, timer, cross-thread send and post, destruction |
| wxe-libraries.exe | Process and thread callbacks, TLS and dynamic loading |
| wxe-refused.exe | Expect STATUS_DLL_INIT_FAILED before entry |
| wxe-translated.exe | The kernel call for x86-64 programs in the translator: stack arguments, invalid addresses and refused services |
| wxe-calls.exe | Stack arguments, invalid addresses and unknown service numbers |
| wxe-traps.exe | ARM64 assertion and division exception dispatch |
| wxe-clipwrite.exe, wxe-clipread.exe | Optional cross-process clipboard probe. Three local formats and cross-process text. |
| wxe-pickers.exe | Select an existing file and supply a new name in the desktop file dialogs |
| wxe-unaligned.exe | Optional STLR/LDAPR round trips at offsets 14 and 62. Exit 77 skips CPUs without RCpc. Exit 78 indicates alignment faults under this CPU and OS combination. Require 42 when unaligned RCpc is supported. |
| wxe-ntdll.exe | Native termination |
| wxe-threads.exe | Thread return, TEB and handle lifetime |
| wxe-context.exe | Registers of computing, waiting and unstarted threads |
| wxe-x18.exe | Per-thread ARM64 TEB pointer under scheduling pressure |
| wxe-cxx-simple.exe | Typed throw across a call without static TLS |
| wxe-cxx.exe | FH3 and FH4, inheritance, copies, cleanups, rethrow, replacement exception, thread and local static guards |
| wxe-cxx-terminate.exe | A throw across noexcept reaches the installed terminate handler |
| wxe-cxx-runtime.exe | Global initializer, new/delete, dynamic cast, std::exception, type info, atexit and purecall |
| wxe-seh.exe | Two deliberate access faults, software exceptions, recovery and finally |
| wxe-console.exe | MSVCRT arguments, environment, heap and file I/O, four TLS workers, condition barrier and 100000 serialized increments |
| wxe-memory-order.exe | Two-way payload publication via SRW, events and Interlocked |
| wxe-process.exe | KernelBase, module lookup, console, timers, virtual memory, FLS cleanup, file search and top-level filter without a continue callback |
| wxe-stdio.exe | UCRT FILE round trip, mixed variadic slots, initialization and exit callbacks |

`image.py --low-level --cpu max` runs those that need most from the kernel
and the loader.

Check the output for both `wxe-console OK threads=4 rounds=100000` and
`wxe-stdio OK atexit=3`. The latter proves the callbacks ran in reverse
order before process termination.

These probes supply their own mainCRTStartup. They exercise selected
MSVC and MinGW runtime interfaces without linking the vendor startup
objects. Wildcards remain unexpanded. ReadFileEx and WriteFileEx support local
disk files. The disk transfer finishes inline and the initiating thread
runs its completion routines in FIFO order on entering an alertable
SleepEx, WaitForSingleObjectEx, WaitForMultipleObjectsEx or
GetQueuedCompletionStatusEx. These transfers leave the application event
untouched. Pipe transfers with completion routines and general user APCs
are unsupported.

The original fiber may convert back to a thread. Conversion
on a stack allocated by CreateFiber returns ERROR_NOT_SUPPORTED. UCRT uses accessors for process data. Direct
MSVCRT data imports require the loader's CRT variable mapping.

Clang 21 emits FH3 on this target. The same C++ executable calls a
handwritten ARM64 function in `cxx-fh4.s` with compressed FH4 tables.
Its result depends on a cleanup funclet, a typed catch copy and indexed
continuation. The fixture tests this encoding independently of MSVC.
The local static uses the compiler's TLS epoch check. WXE keeps the
thread epoch conservative so the guard always takes the acquire path.


The ARM64 GUI probes target Unicode windows and same-process messaging.
Native controls receive ANSI or Unicode text through the corresponding
SendMessage path. The queue does not translate arbitrary string messages
for custom window procedures.
Window filters match the specified HWND directly. Common controls cover
initialization and subclassing. The shared GDI text path uses the UI host
for masks and lacks the DirectWrite outline fallback above 256 px/em.

## Installed runtime

The regular ARM64 image builder includes wxe, wxelaunch, wxeui, libanyui
and 29 native runtime DLLs in /System/Library/WXE/arm64. The service
manager starts setup at boot. The launcher checks the installed files
in drive C before spawning a program. Intel programs require translation.
Neither an Intel runtime nor the probe executables are part of the image.

Build the probes above and use a fresh ARM64 data disk with its matching
graphical kernel, the registry writer and the stock account picker.

```sh
python3 -B tests/compat/wxe-arm64/image.py
```

The test stages 44 ARM64 programs on a temporary disk copy. It also
builds two minimal Intel programs (x86.exe and x64.exe) with Clang and
LLD. Keep these alongside wxe-spawn.exe for manual tests. CreateProcess
must reject both with error 216. The test signs in as UID 1000.
Terminal runs each program with wxe from the drive C test directory.
The test checks all 45 exit codes and the console marker. It runs
wxe-sharedpage.exe first and last to check that the read-only mapping at
0x7ffe0000 survives process exits. Both runs check its permissions, a
write fault under SEH, both clocks and all 64 processor feature bytes.
The test also checks MEM_RESERVE on the remaining 15 pages through
0x7ffeffff. ReadProcessMemory must return all 64 feature bytes from a
suspended wxe-child.exe and match the local copy.

The console event test runs the shared restricted-token cases. A child
started by CreateProcessAsUserW with a LUA token must be denied access
to an unrestricted console group and can signal its own restricted child.
The runtime accepts only primary tokens for the current process identity.

The dialog test loads a DIALOGEX resource and checks WM_INITDIALOG
parameters and EndDialog results with nonzero upper bits, text truncation,
cross-encoding reads, signed and unsigned limits, invalid numbers,
checkbox state and keyboard routing. The shared dialog manager
uses the ARM64 window table and message loop. It has no message filter
hook chain. A second template loads SS_BITMAP and SS_ICON resources.
The test checks dimensions, STM_GETIMAGE and STM_GETICON, rejects the
wrong image type and verifies bitmap release when the dialog closes.
The COMDLG32 cases check null open and save requests and their error
code for both encodings. Hooks accept the color and font dialogs at
initialization. Use the following separate run to drive the native file pickers.

```sh
python3 -B tests/compat/wxe-arm64/image.py --file-dialogs
```

The guest opens input.txt from a private test folder. Save As receives
the name output without an extension. The probe checks the returned
paths, titles, offsets and default extension. It never writes the chosen
file. Interactive font editing remains untested.

The GDI+ probe compares every pixel of a filled rectangle and a line,
including the untouched row padding. Text rendering must put ink near
the origin and leave the right side unchanged. The DLL shares GDI32
handles and uses the in-memory renderer. The probe enumerates all three encoders,
saves to temporary files, loads each image by signature and checks every
ARGB pixel against the original, allowing a channel error of 24 for JPEG. It records a rectangle in EMF, EMF+ Only
and EMF+ Dual, verifies all three headers and replays the GDI records of
EMF and Dual into a DIB. It checks pixels inside and outside the rectangle.
For EMF+ Only it uses GdipDrawImageRectI and verifies the red fill and an
untouched white pixel. The ARM64 player supports clear and solid fills
with uncompressed floating-point paths in the format emitted here. It
renders into a temporary bitmap limited to 16,777,216 pixels.
Unsupported records abort before the destination is changed. DirectWrite
glyph-index mapping is unavailable.

The Graphics recording probe writes EMF+ Dual to a memory IStream. It
checks exclusive recording access and rejects early handle extraction.
After closing Graphics and disposing the original image, it reloads the
stream and plays the GDI records into a DIB. Two separated fills verify
the translation and the untouched gap.

The matrix probe scales and translates linear and path-gradient brushes,
then verifies their colors after deleting the source matrix. It compares
translated DrawString pixels with the original for both bitmap and private
fonts. On ARM64 a nonidentity world matrix sends bitmap glyphs through
the outline renderer so the world transform is applied once.

The path-gradient probe moves the center off axis, interpolates distinct
surround colors on a rectangle, checks equal focus scales and samples a
three-stop preset at the center and both horizontal half distances.

The stroke probe checks the dash phase of four built-in styles and an
offset custom array. A right-angle turn distinguishes flat, square and
round ends as well as miter, bevel and round joins by their pixels.

The path-region probe builds two nested ellipses with alternate fill.
It deletes the path, translates a cloned region and checks points and
rectangles inside the ring, in its hole and across its edge. After freeing
the region, it compares clip visibility with the filled bitmap on a grid.

The ARM64 virtual printer accepts `CreateDCW(L"WINSPOOL", L"anyOS EMF", 0, 0)`.
StartDocW requires an explicit new output filename in DOCINFOW and no
datatype or flags. StartPage records one A4 page at 96 dpi. Select drawing
objects after StartPage. EndPage seals each EMF in memory. EndDoc reserves
up to 64 new files with CREATE_NEW before writing. Page one uses the given
name and subsequent pages append .2.emf, .3.emf and so on. The probe checks
invalid transitions, abort, collision on page two, rollback of the first
file and playback of both pages into a DIB. Physical devices, DEVMODE
options and spooling are unsupported.

The ARM64-only GdipAddPathString and GdipAddPathStringI exports trace
closed polygon contours around the existing GDI bitmap glyphs at the
requested size. They preserve holes but lack the original font splines
and antialiased edge coverage. The probe compares both filled paths
against thresholded DrawString output for “BO8” and checks a semicircle
added with AddArc. A second comparison applies scale, quarter turn and
translation to a pixel-width line, a rectangular path and a padded bitmap,
then checks the reset transform and all row padding.

For two overlapping rectangles the probe computes union, intersection
and exclusion independently at each pixel. It deletes the source region
before painting through its clip. A separate image-attributes check
swaps channels and inverts green while enlarging six pixels, then
disables the color matrix and verifies the original colors and padding.

The GraphicsPath probe fills a closed cubic Bézier and checks its
analytic boundary with one pixel of tolerance. It matches pixel-center
sampling and flattening tolerance before comparing every pixel of a
path/rectangle clip intersection against the corresponding fill mask.
It deletes the path before painting, resets the clip and checks padding.

Two nested rectangles with the same orientation distinguish alternate
and winding fills. A rectangular path gradient and horizontal and vertical
linear gradients are checked at every pixel with a two-level tolerance
for interpolated channels. The first row or column catches a wrap to
the opposite color from floating-point drift at a tile boundary.

BMP, JPEG and PNG also round-trip through an OLE stream created with
CreateStreamOnHGlobal. The probe checks signatures, raw format and exact
pixel agreement with the file decoder. It verifies cursor restoration on
success and truncated input, then checks the final COM release count.
JPEG stream headers including the quantization table must match file output
at quality 0, 50, 75 and 100. A padded PNG fixture checks straight alpha
and RGB preservation even for fully transparent pixels.

Private font collections accept single-face SFNT files and memory
buffers with Unicode family names and head/hhea metrics. The guest probe
uses the repository's JetBrains Mono NL face, checks deduplication,
rejects a truncated directory and keeps family handles alive after the
source and collection are released. The private face retains owned font bytes through libfont. The test
compares DrawString with a filled glyph path after releasing the collection
and original handles, checks eight closed contours and cubic segments for
“BO8” and verifies its advance and line height. Private layout supports
word wrapping, explicit line breaks, height limits and character or word
trimming with optional ellipses. The probe compares wrapped and trimmed
bitmaps with explicit CRLF and three-dot strings. Shaping, path-specific
ellipses and clipping ink at layout edges remain unsupported.
TTC files and per-style metrics are outside this implementation.

The text probe measures a two-line wrap and a one-line height limit.
It checks both rows of ink, near/center/far placement on both axes and
the entire character-trimmed bitmap against an explicit “WW...” rendering.

A padded 3×2 bitmap checks nearest-neighbor enlargement, scaled cropping,
a quarter turn via three destination points and all eight RotateFlip modes.
The probe compares pixel positions, dimensions and row padding.

The ARM64 build links the repository's libimage JPEG decoder into GDI+
with the same offline Rust toolchain as the math library. The probe loads
a baseline YCbCr image and a progressive grayscale image by signature,
checks the JPEG format GUID prefix and all 64 pixels of each, and rejects
a truncated header. The adapter limits output to 16,777,216 pixels and
scratch space to 128 MiB. The JPEG writer produces baseline JFIF with
4:4:4 sampling and discards alpha. EncoderQuality accepts one ULONG in
the range 0–100. The uniform quantizer defaults to step 6 (quality 75).
The test checks the quantization table and reloads files at 0, 50, 75
and 100. It expects InvalidParameter for 101.

The same libimage adapter decodes the first GIF frame and first TIFF
page by signature. Single-pixel fixtures check the format GUID prefix
and color. Short headers must fail. No animation, page selection or
GIF/TIFF writing is included.

The math probe runs the numeric checks in windows_ucrt_numbers.h and
the path checks in windows_ucrt_strings.h. It imports functions directly
from the math and private API sets and checks FPSR flags after real ARM64
divisions. The build uses the libm sources shipped with the nightly
rust-src toolchain for the x87 elementary operations. Cargo runs offline.
The private API set still lacks six exception and nonlocal jump imports.

The class probe runs the classes() checks from windows_class_objects.c
and adds revocation inside QueryInterface and nested STA teardown.
The class table is private to the process. A factory is available only
in its registering apartment. CLSCTX_LOCAL_SERVER participates in local
lookup and suspension without publishing the factory to other processes.

The registry probe creates a fresh HKCU key and checks ANSI and Unicode
enumeration, buffer lengths, access checks and recursive deletion. It
also reuses the tree setup and checks from windows_registry_hive.c with
1,100 children and a 40,000-byte binary value. All deletion tests stay
inside the newly created probe key. Enumeration uses the persistent
HKCU and HKLM backend. Volatile and application hives remain unsupported.

The registry test checks a separate token with a restricting SID and
verifies that the original token remains unchanged.

The keyboard test loads all five DLLs by name. It compares character
rows and modifier levels with explicit layout handles and expected Unicode
values. It leaves the active layout unchanged. MapVirtualKeyW and
GetKeyNameTextW follow the active layout, MapVirtualKeyExW the given one.

The Git API test checks local service manager handles, missing services,
invalid status queries and a SID-based ACL in memory. It checks errno on
failed _execl and _execlp calls and waits for a child via _spawnvp.
NtSetEaFile returns STATUS_EAS_NOT_SUPPORTED and NtCreateNamedPipeFile
returns STATUS_NOT_SUPPORTED, as on x64. CreateRemoteThread remains
unresolved.

The window test moves a hidden top-level window and repeats the child
placement sequence from windows_child_paint.c. It checks editable
WM_WINDOWPOSCHANGING data, suppression of WM_MOVE and WM_SIZE by the
window procedure, and the resulting client and screen rectangles.
SetWindowPos and MoveWindow currently require the owning thread.

Run `python3 -B tests/compat/wxe-arm64/image.py --clipboard` on a
disposable guest to test transfer after the owner exits. The writer sets
CF_UNICODETEXT, CF_DIB and CF_HDROP, reopens the clipboard and verifies all
three blocks before exiting. The reader runs as a second PE and checks
availability, sizes and bytes. It requires Unicode text and validates any
advertised binary formats. Both programs must exit with 42. Building the
reader with `-DSTRICT_CLIPBOARD` also requires the DIB and file list. Its
observed exit code is 101 (100 plus bits 1 for text, 2 for DIB and 4 for
the file list). This probe is separate from the desktop suite.

The window test replaces the guest clipboard with a short UTF-16 string.
It checks both Unicode and ANSI availability and reads the native text
through the compositor to verify CRLF conversion. Run only on a disposable
desktop. Use --image,
--kernel and --fixtures to select different local build outputs. QEMU virt
uses cortex-a72, virtio GPU and input devices. The kernel requires a
firmware random seed here since the CPU lacks RNDR.
The guest uses the stock German keyboard layout without a password.

## Export coverage

Run `python3 -B tests/compat/wxe-arm64/exports.py .work/wxe-user` after
a full build into a fresh output directory. It counts missing DLL/name
pairs from the Intel manifest for DLLs present in both builds, excluding
API contracts, kernelbase, wxegdi and private Wxe-prefixed names. The
baseline at ca9559713 was 2145. Add `--list` to rank by the number of
windows_*.c test files mentioning each function, including declarations.
This measures test references, not call frequency.

[Per-DLL counts](coverage.tsv) compare missing.txt from 5d7adb4dc and
the current ARM64 build, grouped by the DLL before each exclamation mark. The 144 rows
include API contracts resolved through host libraries. Multiple contracts
can refer to the same implementation. The counts measure import coverage
and do not establish full behavioral compatibility. The newer manifest
also includes additional imports, so some missing counts have increased.

| Library | Missing before | Missing after |
| --- | ---: | ---: |
| kernel32 | 769 | 323 |
| kernelbase | 328 | 106 |
| ntdll | 140 | 128 |
| gdi32 | 156 | 140 |
| gdiplus | 574 | 0 |
| comdlg32 | 16 | 10 |
| user32 | 539 | 464 |
| msvcrt | 388 | 228 |
| ucrtbase | 260 | 190 |
| vcruntime140 | 15 | 12 |
| api-ms-win-* | 764 | 154 |
| advapi32 | 269 | 186 |
| ole32 | 123 | 88 |
| shlwapi | 115 | 87 |
| shell32 | 78 | 70 |
| bcrypt | 22 | 8 |
| version | 11 | 0 |
| combase | 35 | 21 |
| iphlpapi | 15 | 13 |
| All manifest entries including unchanged DLLs | 5657 | 3297 |

Winsock uses a separate definition file outside the manifest. Comparing
named exports with llvm-readobj --coff-exports gives 82 missing before
and 15 after for ws2_32. ARM64 exports 67 matching names plus InetPtonW.

The link_scripts column counts local tests/compat/build-pe*.sh scripts
mentioning the DLL or its import library, once per script. Across 510
scripts the priority order by references was kernel32 (340), advapi32
(50), ole32 (24), shlwapi (10), ws2_32 (7), shell32 (7), bcrypt (3),
version and combase (2 each). This sample approximates application use.
KernelBase and API contracts follow the corresponding host implementations.

CreateProcessW accepts STARTUPINFOEX with PROC_THREAD_ATTRIBUTE_HANDLE_LIST.
The caller owns the list and the handle array until CreateProcessW returns.
The spawn probe checks a missing standard pipe, reuses the list with the pipe
included and verifies duplex I/O. Other attribute keys return ERROR_NOT_SUPPORTED.

First-thread duplicates require same-process, same-access duplication
without inheritance. Completion ports support manual posts, disk files,
Winsock sockets, directory watches and named pipes. They do not throttle
concurrency. Directory watches compare snapshots during dequeue at
100 ms intervals. Changes reversed within an interval can go undetected.
The shared watch implementation supports up to 32 requests, 4096 entries
and 24 directory levels. Event-only directory watches are unsupported.
Console control handlers can be registered and removed. Signal delivery,
transactional registry operations and out-of-process COM
class activation remain unsupported.

## Local ARM64 applications

Run `python3 -B tests/compat/wxe-arm64/real.py /path/to/samples` with a
local directory containing the ARM64 executables and their adjacent DLLs.
Pass one or more of `bzip2 xmlwf xz brotli` after the directory to select
individual cases. The image and kernel options match image.py.

The test uses QEMU's max CPU because some ARM64 builds require ARMv8.1-A LSE
atomics. It boots a disposable disk with networking disabled. Each
compressor must write an archive and extract a separate output file that
matches the original binary data byte for byte. The XML test checks that
a well-formed file parses successfully. Executables, private DLLs and logs
stay outside the source tree. No samples are installed in the base image.

The optional cases `gh` and `dotnet` run version and runtime diagnostics.
The gh case runs only `gh --version` without network access or login.
The dotnet test stages only the launcher and expects the missing hostfxr
diagnostic with exit code 0x80008083. It does not run managed code.
Both cases require a kernel with the shared Windows user data page at
`0x7ffe0000`. The default four cases work on earlier WXE kernels.

Up to 64 waitable timers are available per process. Mixed waits need a
spare event handle. Timer deadlines use the performance counter, with
millisecond wait granularity. Named and inheritable timers, APC callbacks
and wake requests are unsupported. Priority boost settings are stored for
the current process and have no effect on the anyOS scheduler.

Use the optional cases `openssl curl` with `--fixtures .work/wxe-user`.
OpenSSL reports its version, hashes the generated binary input and runs
a short SHA-256 speed test. The host checks the full digest with hashlib.
The loopback fixture runs curl without a proxy or configuration file and
checks the HTTP response byte for byte on the guest's 127.0.0.1 interface.
No external network is attached. These cases exercise a subset of the
applications. Some unused imports of their private libraries remain unresolved.

The ARM64 SSPI entry points enumerate an empty package list and reject
authentication operations. There is no Schannel or HTTPS test here.
BCrypt uses the repository's portable BearSSL implementation for hashes,
HMAC, PBKDF2 and unpadded AES-CBC decryption. AES-GCM is unsupported.
The CBC test checks a NIST SP 800-38A vector and rejection of GCM selection.


The optional case `git` needs the same fixtures directory. The guest probe
initializes a repository on the temporary disk, adds and commits a binary
file, checks the log message and restores the file from HEAD. It verifies
the restored bytes including NUL and Ctrl-Z without disabling ownership
checks. The host repository and Git configuration are untouched.


The optional `node` case runs `node --version` and
`node -e "console.log(1234*5678)"` and checks the output and exit codes.
It uses the Windows version reported by WXE. CryptoAPI random draws use
the existing SystemFunction036 path to the kernel. The supported provider
contexts are temporary and do not open persistent key containers.

The NT device control entry point handles synchronous requests through
the same service as DeviceIoControl. It rejects asynchronous requests
and AFD polling. The file probe checks a regular file, a volume device
query and the status for a missing reparse point. It also checks
registration, growth and deletion of ARM64 function tables on a private
executable page without executing that page.

Two more private mappings exercise generated ARM64 code. The cache test
writes a fixed return function and replaces it at the same address.
Four worker threads check each version after FlushInstructionCache.
The exception test registers a non-leaf frame in a growable table and
raises an exception through it. The caller must handle the original code.
Both tests switch writable pages to read-execute before calling them.
FlushInstructionCache validates the local range and uses the processor's
cache line sizes. A null address is a no-op. For other processes the
function validates the handle and relies on kernel synchronization at write time.

The file probe also checks stack capture across three separate calls.
It resolves each return address through RtlLookupFunctionEntry and checks
the skip count, output limit and address sum. The ETW checks exercise the
shared process-local provider registry, including malformed traits and a
handle retained after deregistration.

For the extended Node.js cases, run any subset of the following command
with the same sample directory and build options as above.

```sh
python3 -B tests/compat/wxe-arm64/real.py /path/to/samples \
    node-fs node-crypto node-timer node-worker node-child node-exec node-execfile node-inherit node-interfaces node-http
```

The runner stages nodecheck.js only on the disposable guest disk. The
file test checks realpathSync and realpathSync.native, reads, reverses
and writes binary data. The host checks the bytes after shutdown.
The crypto test checks SHA-256 of abc and two random draws.
The timer measures elapsed time. The worker sends a computed answer back
to its parent. The HTTP client and server share a process and use only
127.0.0.1. Every case requires a guest success marker and exit code zero
from the parent.

The two spawn cases check the close event and exit code 42. With pipes
the child reads stdin to EOF and writes distinct replies to stdout and
stderr. With inherited streams the runner checks the console output.
The execFile case launches the same script directly. The exec case runs
echo in a test-only ARM64 build of win32/cmd.c staged as C:\test\cmd.exe.
This shell reports a missing START target directly because ARM64 lacks
the ShellExecuteW fallback. It is absent from the normal system image.

The node-interfaces case calls os.networkInterfaces() and checks each
reported address and mask. IP Helper uses the guest network service and
the shared IPv4 adapter code. With no network hardware the two native
adapter queries return ERROR_NO_DATA and Node returns an empty object.
The wxe-net probe also checks buffer sizing and the adapter MAC against
the live guest configuration when an interface is present.
