# MXE: macOS programs on anyOS

**Beta testing**

MXE runs unmodified macOS programs. It is in an early stage: command-line
programs work, and so do VLC, GIMP, LibreOffice Writer, Transmission, MacVim,
KeePassXC and Audacity as the first larger programs with windows. Most others do not start yet. The design and the
rules for contributions are in [architecture.md](architecture.md). Progress is
tracked in issue #2224.

## State

| Area | State |
| --- | --- |
| Mach-O loading, C level of libSystem, threads, signals, kqueue | works for the programs below |
| jq, ripgrep, fd, bat (x86-64) | run in an anyOS guest |
| Programs in Go: rclone (ARM64), GitHub CLI (x86-64) | rclone downloads over HTTPS and compares folders in the guest; GitHub CLI shows its version there, requests are untested |
| C++ library, exceptions (libc++, libc++abi, libunwind) | the C++ test passes in the guest, no larger program uses them yet |
| Objective-C runtime, ARC, blocks | the Objective-C test passes in the guest, every function that six larger applications import is there |
| Signals while a program computes | registers, AVX state, FS, GS and the 128 bytes below the stack pointer survive in the guest |
| libdispatch, `os_log` | the libdispatch test passes in the guest; sources for files, memory pressure and the end of Mach ports never fire |
| CoreFoundation, basic classes of Foundation (texts, numbers, collections, data, dates, URLs, locales, time zones, calendars, timers, run loops, streams, notifications, preferences, threads, locks, key-value coding and observing, files, bundles, starting other programs, regular expressions, predicates, JSON, operation queues, property lists, keyed archives, formatters for numbers, dates, durations and sizes, attributed texts) | the Foundation test passes in the guest; predicates cannot be archived |
| CoreGraphics (paths, colours, gradients, patterns, images, shadows, layers, masks, glyphs of TrueType and OpenType fonts) in 8-bit bitmaps | the graphics test passes in the guest; pages of PDF files are drawn without their text; written PDF files have text as outlines and no shadows; no ICC conversion, no variable fonts |
| CoreText (installed fonts, stand-ins for the fonts of macOS, OpenType rules, both writing directions, line breaks, paragraphs and frames) | the text test passes in the guest; no vertical text, no variable fonts, no colour emoji |
| ImageIO (PNG, JPEG, GIF, BMP, WebP, TIFF, ICO, icns, read only) and asset catalogs (`Assets.car`, pictures and colours) | the image test passes in the guest; catalogs: no vector pictures, pictures have no dark variants |
| AppKit (application, windows, interface files, bindings, tables and trees, also with the views of a program as cells, tabs, steppers, segments, views, events, menus, clipboard, images (also in buttons, segments and table cells), text views, scroll views, toolbars, context menus, layout rules, file dialogs, buttons, text fields, sliders, pop-up buttons, progress, boxes, messages, colours, paths, text) | a test program is used by mouse and keyboard in the guest; text views show one font and one colour; file dialogs show no views that a program adds; no dragging out of tables, no promised files; of interface files only the compact format (`NIBArchive`) |
| Sound output (CoreAudio device and I/O procedures, output units, queues, conversion of PCM, AAC in both directions through `AudioConverter`) | the sound test passes in the guest, the sound card records the right tones; without a sound card programs have a silent output, "No Sound Device", and without the permission for sound they have none; AAC by FFmpeg in `libmxe_codec.dylib`, no other compressed formats, no HE-AAC when encoding, no effect units |
| Recording (CoreAudio device, unit of the device, queues, `AVCaptureSession` for sound; no cameras yet) | `tests/compat/mxe_record.py` passes in the guest with Intel and ARM64 code; anyOS asks at every recording, and until you allow it the program hears silence. If a program closes the microphone and opens it again within two seconds, that is the same recording. Audacity (ARM64) recorded a tone and played it without a gap; on a loaded development computer the whole virtual machine needed about 90 % of one processor meanwhile. Only programs that use AppKit can record. The test bench has a synthetic microphone, a real one was not tested |
| Keyboard layout (Carbon) | programs see the layout of anyOS in the documented format and get the right characters; no dead keys, no global hot keys |
| Memory of a program | [mimalloc](../../third_party/mimalloc); as on macOS, a freed block is filled with zeros |
| Fixed single-selection matrices (`NSMatrix`, #2918) | The nib test loads both archive formats and selects cells by position, tag and a synthetic mouse event. Multiple selection and resizing the grid are unsupported. |
| System fonts (#2933) | AppKit and Core Text share the regular and bold default system fonts for the lifetime of the process. Other sizes and named fonts retain their ordinary ownership rules. |
| Legacy WebKit views (#2924) | A `WebView` accepts a weak frame load delegate through an outlet or a direct setter. R 4.6.2 on ARM64 passes the four delegate assignments. Each load is reported to the delegate as failed; page rendering and navigation remain unsupported. |
| Controls that a program draws itself (`NSCell`, `cacheDisplayInRect:`) | buttons, lists, sliders, steppers, fields, progress bars and boxes as pictures from libanyui |
| OpenGL (`NSOpenGLView`, `NSOpenGLContext`, CGL) | also in layers (`CAOpenGLLayer`); OpenGL 4.x core and 2.1 by Mesa, with the graphics card through Vulkan or else with the processor; the test program passes both ways in the guest with the model of a card, and [moving pictures](#opengl) were right on an RTX 5090 |
| Drag and drop with the desktop | files and text into and out of the views of a program; the test passes in the guest |
| Printing (`NSPrintOperation`, PDF from views, print dialog; the `PM` functions, which programs with Qt use) | the test prints two copies on a test printer and saves a PDF file in the guest, DB Browser for SQLite prints a table; only what was confirmed in the dialog reaches the printer; views that a program adds to the dialog are not shown; not tried with a real printer |
| Metal | Vulkan through the graphics service or local CPU rendering. [RTX 5090 test](#metal) and [implementation limits](architecture.md#metal) |
| Films (VideoToolbox, CoreMedia, CoreVideo) | H.264, HEVC and ProRes are decoded, H.264 and ProRes encoded; the tests pass on the host, and DaVinci Resolve exports H.264 in the guest; no encoder for HEVC |
| Accelerate | arrays, Fourier transforms, filters, BLAS and LAPACK; the tests pass on the host; no sparse matrices |
| Foundation: XML | documents as a tree with XPath, and piece by piece; entities outside of the document are never loaded; no check against a DTD |
| Foundation: network | `NSURLSession` and `NSURLConnection`; no services of the local network (Bonjour) |
| AppKit documents | [NSDocument tests](../../tests/mxe/documents.m) cover subclasses, edit tracking, registration by file URL and closing a document with window controllers. Each controller stores its own autosave interval (#2908). The [text tests](../../tests/mxe/textedit.m) cover new, opened and saved documents and the question about unsaved changes. Autosave and versions are outside this implementation. |
| Text views with own drawing | A view that overrides `drawRect:` cannot be the text area of the desktop. [textedit.m](../../system/mxe/appkit/textedit.m) then handles keys, mouse, selection and undo, and only the visible part of a long text has a picture. [Tests](../../tests/mxe/textedit.m) cover it together with files of documents. |
| AppKit text editors | [Editor tests](../../tests/mxe/documents.m) cover glyph storage callbacks, custom glyph generation, scroll view ruler layout and redraw requests from text view subclasses. The text layout keeps one slot per UTF-16 code unit. Rulers support ticks and custom drawing. Marker editing and line number synchronization with native text controls are untested. |
| Text layout queries | The first text container uses one continuous CoreText frame even when an editor permits noncontiguous layout. Rectangle queries use the leading and trailing edges of the UTF-16 units. Queries without additional layout return an empty range until a matching frame is available (#2912). |
| Other frameworks | many are missing or have only a part, see the lists of each program |
| Disk images (`.dmg`) | library reads UDIF with zlib, bzip2, LZFSE, LZMA and ADC, HFS+ and APFS |
| Installation from `.dmg`, by double click or in a terminal | works, with a check of the signature |
| Archives (`.zip`, `.tar.gz`, `.tbz`) with an application | installed in a terminal with `mxe install` |
| [App Store](../app-store.md#macos-programs) and `mxe get` | 15 free programs, downloaded from their makers and checked |
| Programs for Apple processors (ARM64) | the test programs, VLC, MacVim, KeePassXC, DB Browser for SQLite, TextMate, HandBrake, darktable, MuseScore, pandoc, Audacity, GIMP, LibreOffice Writer, Transmission, Cyberduck and Firefox pass in the guest; the code is translated, see below |
| Services of an application in a process of their own (`NSXPCConnection` to `Contents/XPCServices`) | the test passes on the host; replies, progress, objects of the program and new starts after a crash work; no services of other programs or of the system, no C interface |
| Mach ports, memory entries, `CFMessagePort`, `IOSurface` between processes | the tests pass on the host and in the guest for the ports, on the host for the others; ports go by name between programs of the same user, not to services of macOS |
| `sandbox_init_with_parameters` | enforced for browsers built like Firefox: the kernel closes the network, other processes and all writing, and only the program, its extensions, libraries and fonts can be read. Programs built with Electron keep their own rules, and their network part reaches the internet, but no service on this computer except the name service that is set. The names and attributes of files stay visible, as on macOS. Rules of other programs are not understood and **not applied**; a line in the output of the program says so, and `sandbox_check` answers that there are none |
| Allocators of a program (`malloc_zone_register`) | the test passes on the host |
| Bluetooth, location, MIDI, screen recording, text recognition, `AVAssetReader`, voices, printers through CUPS | the interfaces exist and report that nothing is there |
| `SMAppService`, `FileProvider`, GSS | the interfaces exist and report that nothing is there |
| `Network` | the state of the network, connections over TCP can be opened and closed; no transfer of data, no TLS |
| `SystemConfiguration` | Dynamic store sessions accept options and retain the callback context. The store is empty and sends no change notifications. |
| Libraries of macOS: libcurl, zlib, ncurses, ICU, libxml2, libxslt, expat, SQLite, libffi | built from the free sources |
| `AVAudioPlayer` | uncompressed WAV files |
| Installer packages (`.pkg`, also inside a `.dmg`) | after a check of the signature their applications are installed, and the files that all users share go to `/Library/Application Support`; scripts, drivers, services and command line tools of a package are left out; no packages in Apple's newer archive format |

Windows and controls belong to the `mxe` command, which is an ordinary program
of anyOS. AppKit describes them over a local socket (`system/mxe/appkit/display.c`,
`bin/mxe/src/desktop.rs`), so a button of a macOS program is the button of
libanyui. A view that draws by itself becomes a canvas with shared memory. Do not
draw a control in AppKit that libanyui has. If it lacks something, extend libanyui.
Command is the Ctrl key. A combination that no menu of the program has arrives as
Control, which editors and terminals need.

`/bin/sh` is [dash](../../third_party/dash/LICENSE), built as a macOS program;
`bash`, `zsh` and `ksh` lead to it as well. The host looks for programs of the
system folders in its own library folder first (`system/mxe/runtime/src/sys/place.rs`)
and starts scripts by their `#!` line. Tools such as `tar`, `sed`, `grep`, `find`
and `ls` are one program, [toybox](../../third_party/toybox/LICENSE), which goes by the
name it is started with. Their options are those of toybox: where macOS differs, as in
`stat -f` or `date -r SECONDS`, a script may fail. xz is missing.

`/usr/bin/open` shows a page in Surf, a file in the program for its type and a
folder in the Finder. Command-line programs start it to sign in with the browser.
The Finder decides and asks as usual; `open` cannot start programs (`-a`) or wait
for their end (`-W`), and says so.

The image build includes MXE if Rust has the target
`x86_64-unknown-linux-musl` (see below), and says so if it is missing.
`-DANYOS_MXE_RUNTIME=OFF` leaves the runtime out. The libraries also
need `clang`, `ld64.lld` and `llvm-nm`. In a terminal,
`mxe run PROGRAM [ARGUMENT...]` starts a program.

### Programs for Apple processors

Their code, together with the frameworks of MXE compiled for ARM64
(`/System/mxe/root-arm64`), runs through liba64, the translator that AXE uses as
well. The C level below stays native. See
[architecture](architecture.md#arm64).

A program that has code for both processors runs its Intel code, which needs no
translation. `MXE_ARCH=arm64` in the environment chooses the other one.

Translated code takes more memory. Firefox showed a simple page with 2 GB as Intel
code, but needed more than 3 GB as ARM64 code. What was translated is kept in
`~/Library/Caches/org.anyos.mxe`, up to 512 MB for each program; the folder can
be deleted when the program is closed.

The image build includes this unless `-DANYOS_MXE_ARM64=OFF` is set. The first
build downloads the pinned sources of the translator to `~/.cache/anyos/axe`
(`scripts/build_a64.py --musl`).

Not supported: system calls of a program without libSystem, code for the
pointer authentication of `arm64e`, and pages of 16 KB (`getpagesize` answers
4096).

### Metal

MXE translates Metal commands to Vulkan. On 1 January 2027, a VM running
anyOS 0.7.11604 used a physical GeForce RTX 5090 through the NVIDIA Windows
driver. A test build of the graphics service (`--trace-submits`) identified
`nvoglv64.dll` as the module handling the first successful nonempty Vulkan
submission from each program.

| Program | Result in run `mxe02` |
|---|---|
| x86_64 Metal probe | Four pixels and 32 compute values matched in 16.808 ms. |
| ARM64 Metal probe | Four pixels and 32 compute values matched in 31.759 ms. |
| Shotcut 26.11.15 (ARM64) | A local clip played. Two frames differed at 15,836 pixels inside the preview. |

The probe times cover command encoding through readback in one run and exclude
shader compilation. With the card driver absent, both probes used local
software rendering. The hardware check rejects the CPU renderer even when it
runs through the graphics service.

**Driver shutdown remains open.** The driver did not stop within 46.8 seconds.
The test harness cut off the run and returned status 1. See
[the hardware record](../hardware-tests.md) and [issue #3105](https://github.com/brianmayclone/anyos/issues/3105).

### Measuring Metal presentation

Set `MXE_METAL=trace` before starting a program. Each active `CAMetalLayer`
reports its cumulative frame rate and longest gap in milliseconds about once
per second. The first handoff starts the clock. Each subsequent handoff adds
one interval, including time spent waiting for the application and copying
the image back. The picture number identifies the end of the longest gap.
These are layer updates. Multiple updates may reach the same monitor refresh,
and a player may update its interface between video frames.

Run `mxe run /Users/Shared/metalshow --show` with the test executable copied
to that location. It draws for 18 seconds and checks a changing corner pixel
in every presented surface. Check the device trace and the service worker's
submission module separately. CPU rendering can also pass the pixel check.

### OpenGL

`mxe-host` contains Mesa. Its driver Zink turns OpenGL into Vulkan and uses the same
graphics card as [Metal](#metal). Without a card Mesa's llvmpipe draws on the
processor. `GL_RENDERER` names what draws. `MXE_GL_CARD=0` leaves the card out.
`MXE_GL_CARD=test` takes the way through Vulkan with the processor at its end, for
tests on a computer without a card.
`openglshow` of `tests/mxe` turns a wheel in a window, checks every 16th picture and prints the
pictures per second and the longest one.

On 1 January 2027 it ran for 8 seconds each in a VM with a physical GeForce RTX 5090 and
the NVIDIA Windows driver. `GL_RENDERER` named the card, and no picture was wrong:

| Program | Pictures | Per second | Longest |
|---|---|---|---|
| x86_64 | 994 | 124 | 68 ms |
| ARM64 | 1086 | 136 | 60 ms |

Each picture was read back twice for the check then, now only every 16th is. On 2 January
the ARM64 program drew 4097 pictures with the system of 0.7.12302, 512 per second and the
longest 68 ms, none of the checked ones wrong. Other programs on the host slow this down a lot:
with builds running there, a run the same night reached 202 per second. Compare only runs
with the same load on the host.

If the graphics service ends or the card is lost while a program draws, the program
goes on, but its OpenGL calls do nothing from then on and it gets no new context.
Save the work and start the program again. This was tried by ending the service in
the guest.

Programs get the old functions (GLSL 1.20) or a core context, through `CGL*` or
`NSOpenGLContext`, `NSOpenGLView` and `NSOpenGLPixelFormat`. Each finished picture is copied to the
canvas of the view. Formats with several samples for each pixel are accepted and drawn
with one. `CGLSetFullScreen`, drawables outside of windows and debug callbacks do
not exist.

The image build includes this unless `-DANYOS_MXE_OPENGL=OFF` is set. The first
build downloads the pinned sources of Mesa and LLVM to `~/.cache/anyos/axe` and
takes several minutes (`scripts/build_mxe_mesa.py`). Without it, programs are
told that there is no OpenGL.

## Installation

A double click on a `.dmg` or `.pkg` opens a window that checks the image, shows the
application and copies it after confirmation. In a terminal,
`mxe info FILE` shows the applications of an image or package, `mxe install` copies
them to `/Applications`. `mxe list`, `mxe open` and `mxe uninstall` work with
installed ones. That an application can be installed does not mean that it
runs: many programs with windows do not start yet. The window also says
whether an application is made for Intel, for Apple Silicon or for both.

The bundle keeps its macOS layout. MXE adds `Info.conf`, `Icon.ico` and
`Launch` beside `Contents`. All checksums of the image are compared first. The
bundle is then written to a hidden folder and renamed when it is complete, so
an interrupted installation leaves no half application under its name.

An app can start with a script if its first line names a Mach-O interpreter
inside the same bundle, for example
`#!/Applications/Reader.app/Contents/MacOS/Helper -f`. MXE checks the
architecture of that file. It passes the optional argument, the script path
and each document path separately. The interpreter must be a regular file.

A PKG can also supply the interpreter or a library in a separate framework.
MXE checks the script and the direct, required Mach-O dependencies for paths
under `/Library/Frameworks`. It copies each required framework from the same
package to the app's own `Contents/Frameworks`. Version links must stay inside
that framework. A missing required version stops installation.

The loader and file lookups use this private copy for the original absolute
paths. Updating or removing the app leaves other apps' copies alone. MXE does
not install frameworks system-wide or discover additional frameworks loaded
only by a library or plug-in.

MXE takes applications and shared files under `/Library/Application Support`.
On macOS a
package may bring drivers, services and scripts that run with the rights of the
system. MXE never unpacks or runs those scripts, and the window says so
before and after the installation. `mxe info` lists what is left out. A package without an application is refused.

An application that lies unpacked in a folder, for example from a ZIP file, goes
the same way: a double click on the bundle offers to install it.

### Checking downloads

A standard account opened the downloads and cancelled installation in two
VMs. The first ran anyOS 0.5.7397 (`8843abd6e97d`) with `mxe` from
`e47b3164c5`. The second ran anyOS 0.6.7900 (`22acbee0c433`) with the
installer fix from `280dc7786a`. In the second run, pressing Escape at the
administrator prompt left a single period at the end of the message.
Neither run tested launching the downloaded app.

A separate anyOS 0.6.8685 VM (`5ba6077909d8`) used the MXE version in the
image. After creating a standard account with `adduser` and rebooting,
the test verified UID 1000 and write access to the home folder. Finder
opened the installer for `Äpfel Test.app`. Both Surf's download list and
Finder opened the installer for `Mac Übung.dmg` and `Mac Übung.pkg`.
The DMG showed Alacritty 0.17.0 for Intel and Apple Silicon. The complete
test package showed Opener 1.0 for Apple Silicon and identified it as
unsigned. All five dialogs were dismissed before installation.

To repeat the complete package case, use [mac_package.package](../../tests/compat/mac_package.py)
with the name `Opener`, the ARM64 opener executable as bytes and an empty
list of shared files. In the following steps substitute this package for
the damaged one and cancel at the first installer dialog for both files.

1. Put the test bundle `Äpfel Test.app` in Downloads. Use the ARM64 build of
   [opener](../../tests/mxe/opener.m) as its executable. Double-click it in
   Finder. Check that the installer shows the full name and Apple Silicon,
   then cancel.
2. From a local HTTP server, offer the Alacritty 0.17.0 disk image and a
   deliberately incomplete package (the four bytes `xar!` followed by 124
   zero bytes). Use attachment names `Mac Übung.dmg` and `Mac Übung.pkg`,
   encoded as UTF-8 in the `filename*` parameter of `Content-Disposition`.
3. Use Surf to save both to the suggested Downloads folder. Open each from
   the download list. The disk image should offer Alacritty 0.17.0 for Intel
   and Apple Silicon. Cancel. The damaged package should show an error.
4. Choose **Show in Finder** and double-click each file. Check for the same
   results. On the disk image, choose **Install** and cancel the administrator
   prompt. Check that the installer reports that nothing changed. The reason
   should end with a single period, including in German at 100%, 150% and
   200% display scale in both light and dark mode.

### Manufacturer downloads

Use a disposable guest. Open Surf from the Dock. Keep the files in the
account's Downloads folder throughout. Test the following two links by
clicking the filename on the publisher's page.

1. Save [Blender 3.6.0 for Apple Silicon](https://download.blender.org/release/Blender3.6/)
   (`blender-3.6.0-macos-arm64.dmg`) as `Blender übung (1).dmg`.
2. Save [Python 3.13.5](https://www.python.org/ftp/python/3.13.5/)
   (`python-3.13.5-macos11.pkg`) under its original name.
3. For each completed item, open it with one click and with a double-click
   in Surf's download list. Check which window is in front. Close the
   installer between attempts. Use the folder icon to reveal the file in
   Finder and double-click the same file there.
4. Check the program name, version and architecture. Install Blender from
   Finder, check its entry in the app launcher, then restart anyOS and
   check the entry again. Record the access prompt separately from startup.

On anyOS 0.6.9436 with LXE, root installed Blender and reached its access
prompt from the launcher before and after restart. Access was declined.
The installer rejected Python's IDLE.app as non-Mach-O from both locations.
Both downloads matched the sizes and SHA-256 digests published by
[Blender](https://download.blender.org/release/Blender3.6/blender-3.6.0.sha256)
and [Python](https://www.python.org/ftp/python/3.13.5/python-3.13.5-macos11.pkg.sigstore).

On a separate installation from the 0.6.9436 ISO, the first administrator
account (UID 1000) downloaded both packages in Surf. Double-clicking
`Blender übung (1).dmg` in Finder installed Blender. Open reached the
access prompt. No permissions were granted. Opening the Python package
from either Surf or Finder reproduced the rejection. The first line of
`IDLE.app/Contents/MacOS/IDLE` names an interpreter under
`/Library/Frameworks/Python.framework`. The adjacent `Python` is a link
to that external file in a separate component of the package.

Double-clicking either item in Surf left the installer behind the browser.
Selecting the installer in the Dock brought it forward. A single click on
a second Python download named `Python übung (1).pkg` brought the installer
to the front. A double-click at the same position reproduced
[the focus problem](https://github.com/brianmayclone/anyos/issues/2861).

### Documents

At the installation MXE reads from `Info.plist` which documents an application
opens (`CFBundleDocumentTypes` and the types it declares itself) and writes them
to the line `opens=` of `Info.conf`. From then on it is offered for such files in
the whole system, see [file types](../file-types.md). It never becomes the
default by itself. Applications that were installed before this existed get the
line when they are installed again.

A document goes to the application as on macOS: to its own handler for the event
`odoc`, or to `application:openURLs:`, `application:openFiles:` or
`application:openFile:`. If the application already runs, it gets the document
there and comes to the front. For this the second start puts the path into a file
under `Library/Caches/org.anyos.mxe` in the folder of the user, where no other user can
write. A named pipe only says that there is something to look at. If the
running application does not take it within three seconds, the second one starts
normally.

### Checking removal of file associations

Use a disposable VM and two copies of the test bundle from the download
check. Give them different names and bundle identifiers and declare
`drp` in `CFBundleTypeExtensions` with role `Editor` in each bundle's
`CFBundleDocumentTypes`. Use a standard account and the normal administrator
prompt. Read the [program records](../file-types.md#records-in-confd) in
`confd` directly. The chooser hides missing apps even if their records remain.

1. Install both bundles with `mxe install`. Each should have its own
   `app`, `name` and `opens` values, including `.drp`.
2. Cancel the first removal at the administrator prompt. Check that both
   bundles and all six values remain.
3. Repeat the removal and approve it. Only the second bundle and its three
   values should remain.
4. In a test build, simulate a failed registry update by returning `false`
   in place of the refresh call in `uninstall`. Remove the second bundle.
   Its record should remain, the files should be gone, and the command
   should report the failed update and exit with an error.
5. In a host test, also simulate a cleanup failure, with and without a
   failed refresh. The cleanup error must take precedence in both cases.

In an anyOS 0.6.7900 VM (`22acbee0c433`) with updated MXE, cancelling
kept both records. Removing the first bundle cleared only its record.
With a simulated refresh failure, the second bundle disappeared but its
record remained. The command reported the failure and exited with status 1
([#2541](https://github.com/brianmayclone/anyos/issues/2541)).

### Signatures

The window and `mxe info` name the developer from the certificate. MXE compares
the hashes of all architectures, of the sealed files and of nested code, and
follows the certificates to Apple's root. An application that was changed after
signing is not installed. Unsigned applications, those without a developer
certificate and those that MXE cannot judge can be installed, and the window
says which it is.

Expired and revoked certificates and the notarization are not checked. The
signature is checked once, during installation, not when a program starts.

### Limits

MXE refuses images with links that leave the bundle, names that differ only in
case or contain characters that anyOS does not allow, too long paths, and
applications without code for Intel or Apple processors. An existing application is replaced only if it
has the same identifier.

## Process type

macOS programs are processes of their own type (`MacX86_64`). The kernel
starts only the installed host for them, and only the host can be executed
again. They differ from Linux programs in three points:

- They see the native file tree, not the Linux root. `/Users/...` is the same
  file for every program.
- They can issue only the calls that the host needs. Each call requires the
  capability of its native counterpart. The list is in
  `kernel/src/syscall/macos.rs`. Programs can issue calls without the
  host, so the kernel must not rely on it.
- The VFS checks owner and mode of native files for every path operation
  (`kernel/src/fs/vfs/foreign.rs`). Devices other than `null`, `zero`, `full`,
  `random`, `urandom` and the console stay closed.

`tests/mxe/access.c` tries to get around these rules as an ordinary user.

## Parts

- `libs/libmacho`: bounds-checked reader for Mach-O files, without unsafe code.
- `libs/libdmg`: read-only disk images, installer packages, archives and property lists, without unsafe code.
- `libs/libmxecore`: checks a bundle in an image and its signature, lists what
  to create, converts the icon.
- `system/mxe/runtime`: `mxe-host`, a static Linux ABI program that loads the
  macOS program into its own process.
- `system/mxe/include`: C headers of the macOS interface, written for MXE.
- `system/mxe/libraries.py`: builds libunwind, libc++abi, libc++, ICU and
  CoreFoundation from `third_party` as Mach-O files for `/System/mxe/root`. The host
  loads libraries that programs name under `/usr/lib` and `/System` from there.
- `system/mxe/objc`: Objective-C runtime and blocks, written for MXE after the
  structures that Clang generates. `arc.mm` counts references in the first word
  of an object, `messenger-x86_64.S` sends messages.
- `system/mxe/dispatch`: libdispatch with queues, groups, sources, data and
  input/output, written for MXE. `log.mm` holds `os_log`; messages appear on the
  error output if `MXE_DEBUG` is set.
- `system/mxe/foundation`: the Objective-C classes on top of CoreFoundation and
  the parts that the open CoreFoundation leaves out, written for MXE.
  `MXEBridge.h` lets CoreFoundation call objects of a program. CoreFoundation
  itself is in `third_party/corefoundation`, ICU in `third_party/icu`.
- `system/mxe/opengl`: `OpenGL.framework`. The `gl` functions are those of Mesa in
  the host (`runtime/src/gl.rs`).
- `bin/mxe`: command that starts, installs and removes programs.
- `tests/mxe`: interface and access tests, built without an Apple SDK.

## Build and test

```sh
rustup target add x86_64-unknown-linux-musl
(cd libs/libmacho && cargo +stable test)
(cd libs/libdmg && cargo +stable test --features host)
(cd libs/libmxecore && cargo +stable test --features host)
(cd system/mxe/runtime && cargo +stable build --release)
sh tests/mxe/build.sh OUTPUT
python3 system/mxe/libraries.py third_party/llvm-runtimes WORK ROOT --test tests/mxe OUTPUT
MXE_ROOT=ROOT mxe-host OUTPUT/cxx
MXE_ROOT=ROOT mxe-host OUTPUT/objc
MXE_ROOT=ROOT mxe-host OUTPUT/dispatch
MXE_ROOT=ROOT mxe-host OUTPUT/foundation
```

The host also runs on Linux: `mxe-host PROGRAM [ARGUMENT...]`. `MXE_DEBUG=1`
reports loaded images and missing functions, and with it `SIGPWR` makes every
thread tell what it is doing; `MXE_DEBUG=1:60` asks for that after 60 seconds.
`MXE_DEBUG=2` also names files that are asked for, the rules of a confined process and
each message between ports. A program that ends by a fault always reports the
place, the registers and the calls on the error output, with `MXE_DEBUG=1` also
the calls that changed the memory there. `MXE_PROFILE=FILE` writes to
`FILE.PID` where the program spends its processor time (the runtime, translated
code, code of the program) and how much sound came late, and to `FILE.PID.steps` what the
busiest threads did in every two seconds; `MXE_SOUND=FILE`
receives the sound at its real speed. `rustc --test -O
system/mxe/runtime/src/sys/pixels.rs` builds the test of the loops over pixels.

In a guest, on a published LXE
baseline (see [compat-vms.md](../compat-vms.md)):

```sh
python3 tests/compat/mxe_guest.py --host MXE_HOST --tests OUTPUT \
  --output NEW_DIRECTORY --program jq=JQ_FOR_MACOS --command MXE
```

`MXE` is the flat binary of `bin/mxe`. Without `--command` the test uses only
the Linux environment. `--root ROOT` adds the C++,
Objective-C, libdispatch, Foundation and signal tests.

`DMG_SAMPLES=FOLDER` makes the disk image test read local images as well: it
checks their checksums and damages their metadata for 20 seconds each.

`tests/compat/mxe_appkit.py`, `tests/compat/mxe_table.py` and `tests/compat/mxe_controls.py` open windows of
macOS programs and use them by mouse and keyboard. `tests/compat/mxe_transmission.py`
downloads a file with Transmission from a server of its own. Its guest has no
other network, and no IPv6: Transmission would bind its web client to such an
address and could not reach a server that only has IPv4.
`tests/compat/mxe_drag.py` drags files between Finder and a program,
`tests/compat/mxe_print.py` prints on a test printer of the host.
`tests/compat/mxe_documents.py` installs programs from a folder and opens documents
with them, before and while they run, with spaces and umlauts in all paths.
`tests/compat/mxe_macvim.py` edits and saves a file with MacVim.

`tests/compat/mxe_dmg.py` installs local images in a guest, compares the
result with the bundle unpacked on the host, and removes it again.
`tests/compat/mxe_window.py` does the same with the mouse, with a Finder built
from the same source.

`PKG_SAMPLES=FOLDER` makes the test of `libmxecore` read local packages.

`DMG_SIGNED=FILE`, a small image with a signed application, makes the test of
`libmxecore` change single bytes and files and expect that each is noticed.

Programs under test are not part of the repository.
