# Testing the Steam bootstrapper on WXE

Use the [shared anyOS baseline](../compat-vms.md) and a private online
overlay. Keep installers, packages, screenshots, logs and credentials out
of version control. The goal of [#1175](https://github.com/brianmayclone/anyos/issues/1175)
is an interactive sign-in window. Stop there without submitting credentials.

## Reproduction

1. Download the Windows installer from [Steam](https://store.steampowered.com/about/).
   Record its SHA-256 and the baseline commit. The installer used for this
   run had SHA-256 `7d3654531c32d941b8cae81c4137fc542172bfa9635f169cb392f245a0a12bcb`.
2. Inject that file into the overlay at `/System/bin/steamsetup.exe`.
   Boot with network access. Run `wxe setup` followed by
   `wxe run /system/bin/steamsetup.exe`.
3. Check the welcome text, Steam bitmap, controls and keyboard focus.
   Choose a language, verify only that radio button is checked and check
   the folder page. Use the default destination, install and keep
   **Run Steam** checked. Click **Finish**.
4. Save screenshots of each page, progress dialog and any error. Record
   the last updater phase from the guest log before dismissing an error.
   Check the button states, progress bar fill, clipping and focus after
   switching windows. A successful setup exit alone covers the installer.
5. For a retry, boot a new private overlay over the stopped test snapshot.
   Run `wxe run -- /system/var/wxe/drive_c/program files/steam/steam.exe`.
   Record whether a pending update was reused. Client versions and sizes
   change over time.

## Interpreting the offline dialog

In the tested build, two independent errors produced the same message.

| Last successful stage | What to check | Regression |
|---|---|---|
| DNS, TCP and TLS peer chain delivery | Requested certificate policies and revocation status before HTTP begins | `windows_tls_chain.h`, `windows_tls_crl.py` |
| All bytes downloaded | Destination creation, cursor and last error on a seek before byte zero | `windows_i386.c` |
| Package extraction started | Availability of contiguous low address ranges in the PE32 process | `windows_heap32.c` |
| Installing the Win64 update | PE32 updater calling file replacement services | `windows_i386.c` |

For the online certificate probe, supply public DER certificates from
a verified connection, leaf first and then issuers. Set `WXE_CHECK_CRL=1`
when invoking `tests/compat/build-pe-root-store.sh` with the two output
paths, DNS name and DER files. Run both generated probes in the guest.
The expected exit code is zero. The separate host test
`python3 tests/compat/windows_tls_crl.py` generates temporary test credentials
and exercises valid, expired, future, damaged, scoped and revoked lists.
Unsupported or unavailable revocation data must fail verification.

## Sign-in window

On 25 December 2026 the 64-bit client 1797911173 showed its complete sign-in
window without a graphics card. Its pages run in a sandbox. `steamwebhelper.exe`
does not start without `opengl32.dll`, which is part of the image as described
in [OpenGL](ui.md#win64-opengl-and-wgl).

On 26 December 2026 the window of a freshly installed client stayed empty in a
virtual machine without 3D graphics, see
[#1175](https://github.com/brianmayclone/anyos/issues/1175). Another virtual
machine with VirGL showed the library with an account. Whether the missing 3D is
the reason is open.

When the window is missing or empty, look at the logs in `Program Files/Steam/logs`:

| Log | What it shows |
|---|---|
| `connection_log.txt` | Whether the connection test reached the internet |
| `transport_steamui.txt` | Whether the page reached the client over 127.0.0.1 |
| `webhelper_js.txt` | Messages of the page, for example fonts it refuses |
| `steamui_html.txt` | A window that is created every few seconds belongs to a page process that crashes |

## Win64 handoff

The reference run on baseline `06f15fd3c489` downloaded 241,937 KiB for
the first update and 256,681 KiB for the next. The updater replaced files
and launched a Win64 process. Verify the process type, completion of
installation verification and the first visible client window separately.
A message that a DLL failed to load also warrants checking the loader's
dependency diagnostics.

For local TCP and UDP coverage build both widths with
`bash tests/compat/build-pe-winsock32.sh net32.exe` and
`bash tests/compat/build-pe-winsock32.sh net64.exe x64`. Each should exit
with zero in the guest. The standard Win64 compatibility probe built by
`tests/compat/build-pe.sh` exercises provider lifetime and random output.
Its expected success exit is 37.

## Key storage boundary

Win64 WXE has no registered key storage provider. Provider enumeration
returns an empty list. Opening a provider fails and no key creation,
import, export or persistence is available. The [NCrypt APIs](https://learn.microsoft.com/en-us/windows/win32/api/ncrypt/nf-ncrypt-ncryptenumstorageproviders)
use a zero success status. The PE loader therefore rejects missing NCrypt
imports instead of binding a generic zero-returning fallback.

Run `bash tests/compat/build-pe-ncrypt.sh <output-directory>` and install
both generated files in the same guest directory. Running `keycheck.exe`
must return zero. The test verifies that the fixture DLL is present before
checking its rejection. The regular Win64 test also checks the provider
list, invalid parameters and untouched output buffers on invalid handles.

## Web helper handoff

For the isolated Win64 client run, the three [guest WGL dependencies](ui.md)
were staged in the disposable overlay's Windows System32 directory so that
the client and its helpers could resolve them without changing Steam's
installation. Record this choice separately from tests of the default
runtime. This configuration uses guest software rendering.

1. Check for the client window, switch to another application and back,
   and save a screenshot. A blank window with a Steam title is an
   intermediate state.
2. Check for a separate PE32+ launch of `steamwebhelper.exe`. Repeated
   launches after a fault indicate a retry loop. Record the last failed
   DLL load or unsupported API before the fault.
3. Build the child environment probes with
   `bash tests/compat/build-pe-child-env.sh <output-directory>`.
   Run `env32.exe` and `env64.exe` in the guest. Both should exit zero.
   The probes check the Unicode block and variable lookup in a child,
   parent isolation and rejection of malformed and oversized input.
   Explicit environments are limited to 63 entries and 4096 bytes per
   encoding, including terminators.
4. Verify the sign-in form, focus traversal, text rendering and images
   before declaring the client ready. Leave all account fields empty.

## WebUI transport checks

Use a fresh guest for each runtime. Stop the run on the first repeated
helper launch, known fatal error or unchanged empty window after a few
seconds. Capture the window and record which startup stage was reached.
Opening a local TCP listener alone does not establish a working WebUI.

- Build the CNG probes with `bash tests/compat/build-pe-bcrypt.sh` and an
  output directory. Both widths must exit zero for the standard RNG handle.
- Run `bash tests/compat/build-pe-named-sections.sh` with an output directory.
  Both named-section probes must exit zero. The tests cover shared data,
  event and section integrity labels, denied operations and malformed ACLs.
- Run the two Winsock probes above. Win64 checks a real loopback peer,
  immediate and pending AcceptEx operations, completion key and byte count,
  explicit events, suppression of inline success packets and cancellation
  by closing either socket. Both widths check limited send capacity and
  rejection of overlapping live TCP listeners.
- Pending acceptance currently requires a Win64 listener associated with
  a completion port, an IPv4 destination socket and zero initial receive
  bytes. One provider worker services the bounded queue and exits when
  there are no outstanding requests.

## Arma 2 offline

On 28 December 2026 the [Arma 2 test](https://github.com/brianmayclone/anyos/issues/2454)
used anyOS 0.6.7941 with kernel and WXE from `6bd942b9b97b`. The VM had 4 GiB
of RAM, four virtual CPUs, a 1920×1080 display and no network adapter. Venus
was configured on an RTX 5090. The game renderer remains unconfirmed.

We ran the preinstalled `arma2.exe` directly from its directory with Steam
app and game IDs set to 33910. Its manifest listed build 10796005. App 33900
listed build 10795132 in the same directory, so the exact executable build
is uncertain. We did not run the Steam setup script or test BattlEye.

By 35 seconds WXE reported exit code `0xc0000005` (access violation).
We could not confirm a menu, audio signal or Direct3D 9 frame rate.
A second launch on a fresh overlay returned the same status. This time
WXE traced a read from address zero to `arma2.exe` at offset `0x2090d4`.
On 29 December we repeated the direct launch on two fresh overlays of the
same guest. Both runs read address zero at `arma2.exe+0x2090d4` and exited
with `0xc0000005`.

| Direct3D 9 setting | Free RAM before launch | Evidence from the game process |
| --- | ---: | --- |
| Default | 3,494,352 KiB | Two of 4,394 samples fell in `wxe-d3d9.dll`. The fault followed the DLL load message by 17 ms. |
| `WXE_D3D9_PROVIDER=builtin` | 3,500,704 KiB | No load message for that DLL. The 4,787-sample summary did not list it. |

The samples show that the default run executed code in the DLL. They do
not establish that the game created a graphics device or displayed a frame.
The cause of the read and any link to the earlier memory error remain unknown.

We repeated both settings with the WXE Direct3D 11, Direct3D 12 and Vulkan
packages from `3c4ba1bc25`. The kernel and WXE stayed at `6bd942b9b97b`.
Before each boot, we read back the eight replacement DLLs, three package
IDs and unchanged `d3d9.dll` from the guest filesystem and checked their
SHA-256 hashes. Both runs again read address zero at `arma2.exe+0x2090d4`
and exited with `0xc0000005`. The default run recorded two samples in
`wxe-d3d9.dll` out of 5,148. The built-in run's 4,150-sample summary
did not list that DLL. Neither run tested the later date and time changes
in [#2579](https://github.com/brianmayclone/anyos/issues/2579).

### The null read at startup

On 29 December 2026 the fault reproduced on 0.6.8685 without a graphics
card. The last Direct3D 9 call was `GetAdapterMonitor`. The game then
listed the DirectDraw adapters, looked for the one with that monitor and
copied its GUID. `DirectDrawEnumerateEx` had reported the primary display
with a monitor but without a GUID, so the copy read address zero.

The primary display now comes without either. With
`DDENUM_ATTACHEDSECONDARYDEVICES` the adapter follows with both, and
`DirectDrawCreate` accepts its GUID. The [DirectDraw probe](../../tests/compat/windows_ddraw32.c)
returned 1 before the change and 0 after it. In the same setup the game
no longer faulted within 90 seconds. It opened a full-screen window and
then showed "Cannot initialize DirectInput. (DirectX 8 required.)".

### File information lookups

The original PE32 launch log included two unsuccessful dynamic lookups,
`GetFileInformationByHandleExW` and `SetFileInformationByHandleW`.
Microsoft documents the names without the trailing W,
[GetFileInformationByHandleEx](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-getfileinformationbyhandleex)
and [SetFileInformationByHandle](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-setfileinformationbyhandle).

On 29 December 2026 a [separate probe](../../tests/compat/windows_handle_info_names.c)
ran in an offline 0.6.8213 guest (clean `74d217130575`, four vCPUs,
4 GiB). Both PE32 and PE32+ returned 0. Both resolved the documented
names in kernel32 and received error 127 for each extra-W spelling.
Each process created a new file, set its end to 513 bytes and then
7 bytes with `FileEndOfFileInfo`, checked both sizes with
`FileStandardInfo`, closed the handle and deleted the file.

Build with `bash tests/compat/build-pe-createfile2.sh info32.exe info64.exe names`.
Place both executables in `/System/bin` on a fresh guest, run `wxe setup`,
then run each separately with `wxe run`. The test requires the name
`C:\Users\Public\handle-info-test.tmp` to be unused. It does not show
which fallback the game used or explain the null read on the earlier
image (#2454).

### Scatter reads into a large section

On 29 December 2026 we ran the [scatter and gather probe](../../tests/compat/windows_scattered_files.c)
on PE32 and PE32+ in a clean offline anyOS 0.6.8375 VM
(`6fe6ecbe7f40`, four virtual CPUs, 4 GiB). Both programs returned 0
with no arguments and again with `1663` as the section size in MiB.

The optional test creates an anonymous section and maps two views of
its final 64 KiB. Before touching the destination, the program asks
`ReadFileScatter` to fill five alternating 4 KiB pages in reverse order,
starting at the last page. It checks completion and the byte count,
unmaps the writable view and closes the section handle. The read-only
view must still contain every expected byte and zeros in all gaps.

Build with `bash tests/compat/build-pe-scattered-files.sh scat32.exe scat64.exe`.
Place both files in `/System/bin` on a fresh guest with no `C:\scattered.tmp`.
Run `wxe setup`, then `wxe run /System/bin/scat32.exe 1663` and
`wxe run /System/bin/scat64.exe 1663`. Each should print
`Scatter into section passed` in the debug log and exit with status 0.
The test touches only the final view. It does not show how Arma 2 used
its memory or explain the earlier access violation (#2454).

We extended the probe on clean 0.6.8685 (`5ba6077909d8`) and repeated
both modes on both architectures. All four processes returned 0. In the
1,663 MiB runs we checked the full 64 KiB writable view after the initial
20,480-byte transfer. A second request for five pages started two pages
before EOF. It completed with 8,192 bytes and signaled the event. In
scatter order, pages 15, 13, 11, 9 and 7 changed from `abcde` to `decde`.
The first read through the other view came after unmapping the writable
view and closing the section handle. It verified every byte, including
the three untouched destinations and all zero-filled gaps.

### Reading WXE service diagnostics

All eight successful scatter runs above recorded `wxe refused` for service
`0x02b9` (overlapped read) with error 38 (`ERROR_HANDLE_EOF`). The probe
deliberately reads at the end of the six-page file and checks for this
error. The same diagnostic appeared with and without the large section.

The [dispatcher](../../kernel/src/syscall/windows/mod.rs) reports a
changed, nonzero last error. The [trace filter](../../kernel/src/syscall/windows/trace.rs)
suppresses repeated combinations of process ID, service and error.
A diagnostic alone cannot establish that the program failed. Match the
process ID to the launch and check the program's own outcome. The separate
verbose `wxe svc` stream omits some calls and carries no process ID.

The retained Arma 2 excerpts lack both kinds of service records. They
cannot identify the last call before the fault. For a repeat, preserve
the guest timestamps, service numbers and any reported process IDs and
error codes alongside the exception. Omit call arguments and file paths.

Run `python3 tests/compat/windows_services.py verify.log` on a local
serial log or use `-` for standard input. The output preserves line
numbers and guest ticks where present (`-` otherwise). It keeps process
IDs for refusals and exits, thread IDs for exceptions and no ID for
`svc`. It drops arguments, addresses and paths. Only markers at the
start of a newline-terminated line, optionally after a guest timestamp,
are considered. Exit 1 means no matching records.

We checked the filter against both scatter logs. It found all eight
error 38 records and their corresponding successful process exits.
Across seven separate Battlefield 2 demo setup logs it also found all
14 access violation records. An exception record alone does not show
whether the application handled the exception.

## Library and games

Tested on 25 December 2026 with VirtIO graphics rendered by the processor and
a personal account. Sign-in by QR code, store, library, download and
installation of a game work.

- A game with the protection of Steam starts through `x86launcher.exe`. The
  program has to stay at its preferred address when its header does not allow
  another one. `bash tests/compat/build-pe-fixed-base.sh OUT.exe` builds the
  probe for that rule.
- The protection reads the modules and the memory of its own process.
  `bash tests/compat/build-pe-nt-process32.sh OUT.exe` checks these functions.
- `Back to the Future: Episode 1` plays with speech and music since 32-bit
  programs have `waveOut`.
- `Age of Empires III (2007)` asks for the product key at the first start.
  Steam shows the key and copies it with a click. The dialog has five fields,
  so the key has to be entered in groups. The dialog has no owner, and the
  other windows of the game must stay when it ends (`windows_owned_dialog.c`).
- The user interface of Steam keeps more than thirty top-level windows in one
  thread. `bash tests/compat/build-pe-many-roots.sh OUT64.exe OUT32.exe` builds
  the probe for that.
- Steam shows the start dialog of a game a second time only after it learned
  that the first one is gone. During `WM_DESTROY` a window must still name its
  thread, and child windows must get the message too.
  A window that calls `DestroyWindow` for itself in `WM_DESTROY` hears
  `WM_DESTROY` once more and `WM_NCDESTROY`, and is gone when that call returns.
  Word depends on this.
  `bash tests/compat/build-pe-destroy-tree.sh` builds the probe for that.
- A game that ends while it draws must not stop the desktop. The kernel waits
  until nobody holds the graphics card before it ends threads.

### Offline startup checks on 30 December 2026

These observations come from existing guest logs and screenshots, before
the follow-up changes to WXE. The tests used separate development builds.

- [Age of Empires III](https://github.com/brianmayclone/anyos/issues/2830).
  In three logs the line immediately before the null read at
  `age3.exe+0x2b16a0` reports an unregistered COM class
  `{94297043-bd82-4dfd-b0de-8177739c6d20}`. That line lacks a thread ID.
  Compare the requesting thread and interface with the exception before
  attributing the crash to activation. The error reporter starts afterwards.
- [Steam](https://github.com/brianmayclone/anyos/issues/2831).
  In all three failing starts an assertion reports error 232 from
  `GetAdaptersAddresses`. The later read in `crashhandler64.dll+0x6310`
  is at offset `0x218` within a page each time. The owner and lifetime
  of that page remain unknown. Check the assertion and exit 100 separately.
- [Empire at War](https://github.com/brianmayclone/anyos/issues/2832).
  Three calls from `msvcp140.dll+0x1bc1` hit an unresolved import before
  the logger fails. Slot 2 in that library maps to `_calloc_base`. The
  executable also has a slot 2 for `_strupr_s`, but the return address
  belongs to the library. Recheck the calls with the CRT exports present.
  The loader also reports a missing `VCRUNTIME140_1.dll`. The game opens
  `PGCrashCollector.logger.properties`. Opening the relative path
  `log/CrashLog.txt` fails with error 3 (path not found) just before
  a log4cxx `IOException`. In a follow-up guest run the 2022 x64 runtime
  installer returned 1638 with the 2015 runtime installed. Placing the
  Microsoft `VCRUNTIME140_1.dll` beside the executable let the game open
  a window even with the log directory missing. It then reported
  “Could not find any compatible Direct3D devices”. Verify the complete
  runtime upgrade and Direct3D 9 device selection separately.
- [iBomber Defense](https://github.com/brianmayclone/anyos/issues/2833).
  The OpenAL installer exited with zero before the loader rejected an
  import of the PE32 program. The earlier message does not identify the DLL.
- [Trackmania](https://github.com/brianmayclone/anyos/issues/2834).
  Four calls from `gameoverlayrenderer64.dll+0x810aa` hit the unresolved
  `PSAPI!GetModuleBaseNameA` import. This identifies the caller.
  The cause of initialization error 3 remains open.
- [BattleBit Remastered](https://github.com/brianmayclone/anyos/issues/2457).
  On a VM with kernel 0.6.9172, Steam started `BattleBitEAC.exe`, followed by
  `EasyAntiCheat.exe` and `BattleBit.exe`. The first two processes exited
  with zero. Two identical 1920 × 1080 screenshots show the game asking
  for Easy Anti-Cheat to be installed and used. This does not establish
  that the service was available or that online play works.

## Age of Empires II HD offline

[Issue #2392](https://github.com/brianmayclone/anyos/issues/2392) covers the
earlier successful launch through the Steam library. On 28 December 2026 we
tested the preinstalled Steam build 3062235 (app 221380) without a network
adapter. Each test used a fresh overlay on anyOS 0.6.7941 with kernel and WXE
from `6bd942b9b97b`. The VM used a 1920×1080 display and Venus on an RTX 5090.

- Starting `AoK HD.exe` alone showed a dialog asking for Steam.
- With `-silent -offline -applaunch 221380`, Steam and its web helper ran.
  The game executable did not appear in the trace within 150 seconds.
- Starting the executable separately about a minute after requesting offline Steam
  produced a game trace by 90 seconds. Steam reported no connection.

Neither client test confirmed a game menu by 150 seconds or captured an
audio signal. We repeated the separate launch on 29 December with the same
result. In the repeat, 15,081 of 43,815 cumulative samples for `AoK HD.exe`
fell in `wxe-d3d9.dll`, confirming that the game executed code in that DLL.

The live counter missed Direct3D 9 reports because it searched for `KB`
after converting the text to lowercase. Recounting the complete lines gave
49 intervals at 5.4–41.9 fps on 28 December and 48 at 6.2–38.4 fps on
29 December. The reports carry no process ID, so we cannot assign these
rates to the game.
The earlier match, save and load results apply to the library launch.

### File times in directory searches

To investigate the 1601 save dates reported in #2392, build
[windows_find_time.c](../../tests/compat/windows_find_time.c) with both
MinGW targets using `-Os -static`. The probe writes one byte to a temporary
file, sets access and modification times, closes it and opens it again.
It checks the name and size in both searches before deleting the file.

On 29 December 2026 both PE32 and PE32+ returned 96 on clean anyOS
0.6.8375 (`6fe6ecbe7f40`). All nonzero times below are at 12:34:56 UTC
in February 2024. The rows follow the four `FindTime` records in order.

| Query | Creation | Last access | Last write |
| --- | --- | --- | --- |
| Reopened handle | 29 Feb | 28 Feb | 29 Feb |
| `GetFileAttributesExW` | 29 Feb | 28 Feb | 29 Feb |
| `FindFirstFileW` with the exact path | 29 Feb | 28 Feb | 29 Feb |
| Directory search with `*` | Zero | Zero | 29 Feb |

Exit bit 16 flags a write time mismatch, 32 an access time mismatch and
64 a creation time different from the reopened handle. WXE uses the last
write time as a substitute for creation time in direct queries. The directory
entry supplies only the last write time, and `write_find_entry` leaves the
other two fields at zero. Zero represents 1 January 1601 in FILETIME.
The probe does not establish which field or query the game uses.

Since then directory entries carry the access time as well, and the write
time stands in for creation in all four queries (#2628). The `times` mode of
`windows_crt_search32.c` (#2578) expects this for Win32 and the CRT. File
systems that do not list an access time report the write time in its place.

## Back to the Future offline

On 28 and 29 December 2026 we started five preinstalled episodes directly in
separate offline VMs. Each used anyOS 0.6.7941 with kernel and WXE from
`6bd942b9b97b`, 4 GiB of RAM and a 1920×1080 display. Venus was configured
on an RTX 5090. We could not verify the game renderer or frame rate.

- [Episode 1](https://github.com/brianmayclone/anyos/issues/1175) used Steam
  app 31290, build 19274. [Episode 2](https://github.com/brianmayclone/anyos/issues/2358)
  used app 94500, build 25495. Both launched Steam. The first WXE process
  exited with 0 and an 800×450 window appeared in each session. In 150 seconds
  of observation per episode we could not confirm a game menu. The two VM
  recordings contained 22 and 18 one-second blocks with an audio signal,
  respectively. The signal could have come from another process.
  In a separate episode 1 run, images taken at 45 and 210 seconds showed
  **New Game**, **Help & Settings** and **Quit**. We made no selection.
  The VM recorded 14 one-second blocks with an audio signal.
  In a later episode 2 run, the menu showed **New Game**, **Help & Settings**
  and **Quit** at 75 seconds. The next 210-second run produced no audio
  signal or recorded 800×450 window. A 432×126 window appeared, but its
  contents are unknown.
- [Episode 3](https://github.com/brianmayclone/anyos/issues/2370) used Steam
  app 94510, build 25497. We clicked **New Game** and enabled goal alerts.
  After the opening sequence the character and interaction icons appeared
  at the Hill Valley south gate. We observed the scene through 185 seconds
  after selecting the alerts. The VM recorded 172 one-second blocks with
  an audio signal. On another run, pointing at the car on the billboard
  showed “Wrecked DeLorean”. Clicking it opened the vehicle view. Escape
  brought up the pause menu. This run recorded 184 one-second blocks with
  an audio signal. In a separate menu test, Alt+F4 returned status 1.
- [Episode 4](https://github.com/brianmayclone/anyos/issues/1175) used Steam
  app 94520, build 25498. We selected **New Game**, enabled goal alerts and
  reached the waiting room. On a second visit, clicking the “Squawk Box”
  opened a close-up. Escape opened the pause menu. The two VM runs recorded
  212 and 157 one-second blocks with an audio signal. Steam also ran, so
  the audio source and the game's own exit status remain unconfirmed.
- [Episode 5](https://github.com/brianmayclone/anyos/issues/2397) used Steam
  app 94530, build 25499. We reached three dialogue choices. On a repeat,
  moving the pointer highlighted the first reply and clicking it continued
  the conversation. The loading symbol was visible before and after pressing
  Escape, so we could not confirm a pause. This run recorded 162 one-second
  blocks with an audio signal. Steam also ran. The audio source and the
  game's exit status remain unknown.

### Episode 1 and 2 process checks

On 29 December a further episode 1 launch started Steam and the first game
process exited with status 0. A second game process owned the helper that
displayed an 800×450 window. Of 55,277 samples for the game, 22,597 were
in `wxe-d3d9.dll`. At the 75-second check, pointing at **New Game**
highlighted it. We clicked it but could not confirm the next scene. The
VM recorded 23 one-second blocks with an audio signal of unknown origin.

We then repeated each episode on a fresh overlay with the WXE Direct3D 11,
Direct3D 12 and Vulkan packages from `3c4ba1bc25`. The kernel and WXE
remained at `6bd942b9b97b`. We verified the same twelve files as in the
[Arma 2 comparison](#arma-2-offline). In both runs the initial 32-bit game
process exited with status 0 after 64-bit Steam started. The window helper
for a 694×411 window belonged to Steam in each case. Neither 210-second
observation confirmed a second game process, a game menu or an audio signal.
These results do not establish that the package update caused the difference.

The earlier Steam tests remain the source for installation, saving, loading
and frame rates in the compatibility list.

## Second start after setup (#3088)

This offline probe tests one possible difference between the two start
paths. It uses a test application that checks for a named local mutex.
It does not run Steam or establish which mechanism its client uses.

Build with `bash tests/compat/build-pe-second-launch.sh build/second32.exe`
and add the file to a private clean overlay at `/System/bin/second32.exe`.
From the ordinary test desktop run the commands below, allowing the system
prompt for the second command on the disposable guest.

```text
wxe run /system/bin/second32.exe
wxe run /system/bin/second32.exe runas
```

The same PE32 binary plays the desktop caller, setup and first application.
Setup starts the application with CreateProcessW. Two pipe handshakes
keep the first application alive with its mutex handle open while the original
caller tests the same name. The three elevation flags below come from
TokenElevation in those three roles. They do not identify a user.

| Setup launch | Elevation | OpenMutexW from desktop | CreateMutexW from desktop |
| --- | --- | --- | --- |
| Ordinary | 0/0/0 | Found | Already exists (183) |
| Approved via runas | 0/1/1 | Missing (2) | New (0) |

Both checks returned zero on clean 5647ae911d, desktop UID 1000. These
are observed WXE results. To attribute the loading window to this
difference, trace both real launches up to the sign-in screen and identify
the client’s actual instance check and process identities. Keep the
separation between accounts intact.
