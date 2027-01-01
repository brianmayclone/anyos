# WXE Documentation

**Beta testing**

`wxe` is the Windows Experience Extension for anyOS. It is the direct
Windows PE/COFF compatibility path and runs selected Windows x86_64
applications on the anyOS kernel without starting a Windows VM.

See [console utilities](console-utilities.md) for batch commands and supported switches.

## Running a program

On x86-64, anyOS prepares the standard WXE drive and bundled libraries
in the background during startup. This step works offline and does not
run any user programs. If preparation fails, WXE retries on first launch
with the usual permission checks.

Double-click an **EXE** in Finder to start it under your own account.
The full file name is preserved, including spaces. An explicit choice
in **Open With** takes precedence.

Double-click a supported **MSI** in Finder, review the target folder
and file count, then choose **Install** or **Cancel**. The stock image
uses the [native file installer](#windows-installer-packages). Packages that
need actions or files next to them go to [`msiexec.exe`](#msiexec).

To check the runtime and start the [Mosaic example](../../examples/compat/mosaic/)
from the [guest suite](../../tests/compat/README.md), use a terminal.

```text
wxe status
wxe run /system/bin/mosaic.exe
```

The [Finder regression test](../../tests/compat/windows_finder.py) uses a
fresh offline guest, a locally supplied MSI and the Windows Mosaic build.

A normal image can also run `wxe shell` and use the default drive directory
`/System/var/wxe/drive_c`. Supply your own compatible PE application.
The [desktop runner](../../tests/compat/windows_apps.md) describes the
separate test inputs for Wine Notepad, Wine WordPad and a calculator.
The [portable application tests](portable-apps.md) cover 7-Zip Extra,
SumatraPDF, Notepad++ and WinMerge.

The [Microsoft Office installer diagnostic](office.md) covers the PE32
bootstrapper and separate x64 Click-to-Run components. The German x64 deployment
completed staging, package configuration and installation of the three
integration packages. After the [registry fix](https://github.com/brianmayclone/anyos/issues/986)
the client reported **100%** progress. A worker still exited unexpectedly. Word and Excel reached initialization in
separate runs. Neither has opened an editor.

## Visual Studio Community 2026

On 29 December 2026 we repeated the [installation and C# project test](https://github.com/brianmayclone/anyos/issues/570)
without signing in. The original [Framework setup](managed.md) ran first.
The two installer files below were identical across all three runs.

| File | SHA-256 |
| --- | --- |
| `vs_community.exe` | `7c8f3de867c57aa86d7f0b159420173b2ed8fece62848e90ffcf093759dd0890` |
| `ndp48.exe` | `0a3a390c47e639d0f7fc65b21195fee6b7f65b066f80f70c60fab191d14b7e40` |

We ran the original Community bootstrapper on a fresh copy of
the clean system with networking enabled for setup. Each guest had four
virtual CPUs, 8 GiB of RAM, a 26 GiB private NVMe overlay and a 1600 × 900
desktop. The .NET Framework 4.8 installer ran with `/q /norestart`. Both
installers used WXE's compatibility build 17763.

| Base | WXE SHA-256 prefix | .NET exit | Bootstrapper |
| --- | --- | --- | --- |
| 6fe6ecbe7f40 | 62b9fecb2123 | 0 | 0xc0000028 before workload selection |
| 22acbee0c433 | 2b7682686022 | 0 | 0, workload selection shown |
| 6fe6ecbe7f40 | b7f8f7e7080c | 0 | 0, workload selection shown |

The first and third WXE builds used commit 78d2cda691. The first used the base window host
and the third used wxeui b8fe1620bae3. The second used the earlier
system whose kernel and WXE sources match v0.6.7867. We stopped that
control at workload selection. The first failure included a stack
overflow in a PE32 worker. Its exact cause remains open.

The third run selected .NET desktop development with Development tools
for .NET and .NET Framework 4.8 development tools. We continued past
the unsupported OS warning and allowed the installer to fetch PowerShell 7.
The setup log recorded completion after an ngen warning. The installer
still displayed Cleaning up when we started the IDE separately.

The installer later listed Community 18.13.2 under Installed and reported
all installations up to date. The setup worker T22672 exited with 0.
The interactive IDE launches ran as administrator in the same guest.

| IDE process | Result | End status |
| --- | --- | --- |
| T101264 | Skipped sign-in and chose Start Visual Studio after personalization. The process ended before the project chooser appeared. | `0x88980003` |
| T113188 | Created the C# console project Probe2912 for .NET 10, changed Program.cs and saved it. Ctrl+Shift+B reported one successful build and no failures. Ctrl+F5 ran T126548 with exit 0. | Alt+F4 ended the IDE with `0x88980003` |
| T129020 | Reopened Probe2912.slnx from the recent list in a new IDE process. The editor showed the saved text. Ctrl+F5 ran T137320 with exit 0. | File → Exit ended the IDE with `0x88980003` |

Both consoles displayed `Hello, World 2912!`. We read back the solution,
project and source after saving, after reopening and with the VM off.
All three reads matched. The [IDE exit error](https://github.com/brianmayclone/anyos/issues/2671)
remains open. We did not test breakpoints, the designer or a standard account.

The serial log contained 51 lines with `SPIN TIMEOUT`. Of the 48 intact
reports, 34 concerned PRIMARY_WIFI, 13 VMA_REGISTRY and one NET. The
test does not establish a link to the IDE exits.

### Visual Studio on the 0.6.8685 candidate

On 29 December 2026 we installed Community 18.13.2 on a fresh 26 GiB
NVMe overlay of the clean image at `5ba6077909d8`. The guest used the
image's kernel, WXE (`6237f08f4f3b`) and wxeui (`d3be37985326`).
We used the same .NET Framework 4.8 and Community installers listed above.

The installer logged `'ngen.exe eqi 1' failed with exit code 0` and then
`Completed install`. While the installer still held its lock, the IDE
showed “Cannot run when setup is in progress” and exited with 0 (T49160).
After the lock was released we could start the IDE, even though the
installer still showed “Cleaning up”. It later listed Community as up
to date. Both setup processes (T11740 and T11416) exited with 0.
Neither `0xc0000028` nor `0xc00000fd` appeared in this run's serial log.

After skipping sign-in, we created the .NET 10 console project
`Probe8685` as administrator, edited Program.cs and saved it. The build
succeeded with no failures. Ctrl+F5 printed `Hello, World 8685!` and
exited with 0 (T61744). We reopened the solution from the recent list in
a new IDE process and repeated the run with the same output and exit
code (T62804). The solution, project and source matched byte for byte
after saving, after reopening and with the VM off.

The IDE still ended with `0x88980003` after personalization (T56556),
on Alt+F4 (T60136) and on File → Exit (T62108). The guest logged ten
`VMA_REGISTRY` timeouts of 187–312 ms. Their connection to the IDE
exits is unknown. We did not test the debugger.

### Community startup on 30 December 2026

We started the installed IDE twice offline in one disposable NVMe overlay
with precompiled .NET assemblies, four KVM CPUs and 6 GiB of RAM. We used
the kernel from `9f9a86548be4` and the WXE runtime from `a71286e53c96`
with `--compat-build 17763`. Both runs showed the project chooser at
1600 × 900. Alt+F4 returned to the desktop after each run. The observer
stopped before closing the IDE, so these checks do not establish its exit
code or resolve [#2671](https://github.com/brianmayclone/anyos/issues/2671).

The observer sampled the process list every 100 ms. It measured from the
first sighting of `devenv.exe` to that of its child `BackgroundDownload.exe`.
The first and second starts took 9.39 and 5.44 seconds by this measure.
The whole guest read 502 and 67 MiB in the first 40 seconds of each run.

At `d76e4f2ac` the respective medians were 8.3 seconds across 24 guests
and 4.6 seconds across eight second starts. Both new observations fell
within the earlier ranges of 6.6–11.0 and 3.8–6.6 seconds. A single guest
with elevated host I/O pressure at first launch cannot establish a trend.

### Repeated workload selection checks

Ten additional guests on 6fe6ecbe7f40 used the same two installer files
listed above. These checks stopped at workload selection. They did not
repeat the full installation.

| WXE SHA-256 prefix | wxeui SHA-256 prefix | Workload selection and exit 0 |
| --- | --- | --- |
| 2b7682686022 | 6fbcbcaadc59 | 4 of 4 |
| b7f8f7e7080c | b8fe1620bae3 | 3 of 4 |
| 62b9fecb2123 | 18f6f2d6bfa2 | 2 of 2 |

The fourth attempt with the pair used for the successful installation
ended with 0xc0000028 before selection. Its log contained neither a stack
overflow nor a SPIN TIMEOUT. Six other guests logged SPIN TIMEOUT.
The cause of the intermittent failure remains open.

### Resuming a 32-bit thread after RaiseException

The [PE32 regression test](../../tests/compat/windows_raise_resume32.c)
suspends its own worker, saves its context and redirects it to a function
that calls `RaiseException`. The handler restores the interrupted computation.
Build it with `bash tests/compat/build-pe-raise-resume32.sh resume.exe`
and run it with WXE in a fresh guest.

On clean base `6fe6ecbe7f40`, both runs used the same test executable
(`1e363d03f26b`) and wxeui (`b8fe1620bae3`). WXE `b7f8f7e7080c` exited
with `0xc0000028` on the first change of stack pointer. With the fix in
`972f3aae50`, WXE `c8b42b7dbd2e` completed 300 such changes. The worker
checked the carry flag and x87 value and accumulated 2,100 using XMM5.
Two single runs covered an unchanged stack pointer and restoration from
the legacy x87 image alone. Each returned 7. The test printed
`RAISE32 PASS` and exited with 0.

### Workload selection after the PE32 change

In ten fresh guests on the same clean base, WXE `c8b42b7dbd2e` and
wxeui `b8fe1620bae3` reached workload selection ten times. Both the .NET
installer and `vs_community.exe` exited with 0 in every run. Three regions
of each selection screen matched the reference image exactly. Neither
`0xc0000028` nor `0xc00000fd` appeared in the ten serial logs.

Guests 3 and 9 separately reported `SPIN TIMEOUT` (188 and 175 ms).
The series stopped at selection. It did not repeat the full installation
or establish the cause of the earlier intermittent failure.

## Windows Installer packages

[![Finder opens the two-file anyOS MSI Demo package in the native Windows Installer dialog](../../assets/screenshots/anyos-wxe-msi.png)](../../assets/screenshots/anyos-wxe-msi.png)

The [sample package](../../tests/compat/windows_msi_payload.wxs) installs two
files. The desktop test runs under a standard account and verifies that the
package can be cancelled, installed and removed.

Use the original MSI for installation and removal. The CLI accepts
native anyOS paths, including spaces, and runs without a dialog.

```text
wxe msi /inspect /check/Package Demo.MsI
wxe msi /verify /check/Package Demo.MsI
wxe msi /inspect /check/Package Demo.MsI -- ADDLOCAL=ALL
wxe msi /i /check/Package Demo.MsI
wxe msi /x /check/Package Demo.MsI
```

### explorer

`C:\Windows\explorer.exe` opens the program, shortcut or web address of its command line.
Setup programs start the installed program this way. Folders and documents are
not opened yet, WXE says so in a message.

### msiexec

WXE has its own `msiexec.exe` for setup programs and the command line. Paths of
a program in quotes may contain spaces.

When opening an MSI in Finder requires the Windows Installer, WXE reads
the platform from the package's [Template Summary property](https://learn.microsoft.com/en-us/windows/win32/msi/template-summary).
An `x64` platform selects the 64-bit engine in `System32`, which can load
64-bit action DLLs. Other platforms and missing or unreadable hints keep
the 32-bit default in `SysWOW64`. This choice does not grant permission
to install. Explicit engine paths on the command line are unchanged.

```text
wxe run C:/Windows/SysWOW64/msiexec.exe /i C:/Setup/Game.msi /qb
wxe run C:/Windows/SysWOW64/msiexec.exe /x {PRODUCT-CODE} /qn
```

| Option | Effect |
|---|---|
| `/i`, `/package` | Install |
| `/x`, `/uninstall` | Remove a package file or product code |
| `/q`, `/qn`, `/quiet` | Show nothing |
| `/qb`, `/passive` | Show progress only |
| `/l*v FILE` | Write a short log |
| `NAME=VALUE` | Set a public property |

Packages can bring external cabinets, several media rows and loose files next
to the MSI, up to 16 MiB for the database itself. Files are written straight to
their place and checked against a list of SHA-256 values on removal. An error
restores the previous state.

A file can already be there from another program. As on Windows, a newer
version replaces an older one, and an equal or newer version stays. Such a
file also stays when the package is removed. Two different files without a
version stop the installation, because anyOS cannot tell which one is right.

A 32-bit program that starts something from `System32` gets the file from
`SysWOW64` when it exists there, as on Windows. That matters here because
32-bit actions need the 32-bit `msiexec.exe`.

A package can also consist of registry rows and folders alone. If it names the
certificate of an external cabinet, the signature of that file has to be valid
and from exactly this certificate. Otherwise nothing is installed. Services get
their service SID type and required privileges, and a removal stops them first.
Fonts go to `C:\Windows\Fonts` and are registered under the title in the file.
Scheduled actions can run a program that belongs to the package. The
[parts test](../../tests/compat/build-pe-msi-parts.sh) covers these cases except
for the signatures in 32-bit and 64-bit programs.

Libraries for all programs go to `C:\Windows\WinSxS`, where the program loader
looks for them. The Visual C++ 2005 runtime package (`vcredist_x86.exe /q`)
installs, verifies and is removed this way in a virtual machine. An assembly
that another product has already put there stops the installation. A package
that would replace another installed version ends with error 1638.

The packages of the .NET SDK, its runtimes and the .NET Framework targeting
packs use further tables:

- Rows of the `Environment` table set, append to or prepend variables for all
  users or one user. Programs started afterwards see them. A removal takes out
  only the part that the package added.
- Large packages may spread their files over several cabinets, also with LZX.
  The files are unpacked in constant memory.
- Permissions from the `LockPermissions` table are not set, because drive C has
  no access control lists. The console output says so.
- Native images of .NET Framework assemblies are not generated by the package.
  The assemblies run without them. The console output says that as well.
- Actions of the package can ask for accounts, groups and shares. anyOS manages
  its accounts itself, so there are none to find and none can be created.

Setup programs create shortcuts with `IShellLinkW` or `IShellLinkA` and
`IPersistFile`. WXE writes and reads `.lnk` files with target, arguments,
folder, description, icon and further properties, such as the application ID.

Shortcuts directly in `Start Menu` and below `Start Menu\Programs` appear in the anyOS
launcher, with the icon of the program. WXE makes a small bundle in
`/Applications` for each when a Windows program ends, and removes it together
with the shortcut. `wxe apps` does the same on request. Shortcuts to documents
and web pages, and those in `Startup`, are left out. A `.lnk` file also opens
from the Finder.

Settings reads the product version from the launcher. WXE takes it from the
target executable when it creates a launcher. New entries without a usable
product version show no version. Run `wxe apps` to refresh your existing launchers
after an upgrade. A readable replacement without a version clears the old
number. A missing or unreadable target leaves the launcher alone.
Settings hides the old 1.0 placeholder. A genuine 1.0 carries
`version_source=ProductVersion` and remains visible.

Shortcuts on the Windows desktop appear the same way on the desktop of the
signed-in user. One that the user deletes there stays away until `wxe apps`.

Settings > Apps > Uninstall runs `wxe uninstall` for such an application. WXE looks
for the uninstaller of the program behind the shortcut, in this order:

1. The entry below `CurrentVersion\Uninstall` whose `DisplayIcon` is the program,
   whose `InstallLocation` contains it, or whose uninstaller lies in its folder.
2. The Windows Installer package that brought the program.
3. `uninstall.exe`, `uninst.exe` or `unins000.exe` beside the program.

A folder that programs share, such as `Program Files` itself, is no proof, and two
different answers count as none. WXE deletes no files itself: the uninstaller does,
after the usual question for an administrator. Without an uninstaller Settings offers
only to remove the entry from the menu. `wxe uninstall --name` prints what would be
removed and starts nothing.

The setup program of the [Crysis demo](https://github.com/brianmayclone/anyos/issues/2222)
installs this way in a virtual machine and can be removed again. With the
full interface, `msiexec.exe` also runs the actions that a package puts between
its dialogs. The Crysis setup uses them to start the packages of the Visual C++
2005 runtime and DirectX. Not supported:

- the dialogs of a package. Every choice keeps its default
- Windows Firewall entries. The Crysis setup says so and asks whether to go on
- actions of the package while it is removed
- cancelling, repair, patches and administrative installation
- split cabinets
- making an installed font available to GDI. The file and its registration are there

### Removing 7-Zip from Settings

On 0.7.10701 a personal account installed 7-Zip 26.07 x64 from the EXE
in Downloads and used File Manager to extract the portable gVim ZIP.
On a copy of that desktop, cancelling the first Settings confirmation
kept the entry in Apps. Confirming on the second attempt and authorizing
the change opened the 7-Zip uninstaller for `C:\Program Files\7-Zip`.
Both the launcher and its temporary worker exited with status 0.

After shutdown, the 7-Zip program folder and the File Manager app bundle
were absent. The temporary `Uninst.exe` was still present (17,408 bytes).
After a cold start, app search still found no 7-Zip entry. A second offline
check confirmed that the temporary executable was gone. The downloaded
installer and a 35-byte text document matched their original SHA-256
hashes at both checks. This covers the x64 EXE installation only
([#3065](https://github.com/brianmayclone/anyos/issues/3065)).

### Removing SumatraPDF from Settings

On a fresh 0.7.10701 personal desktop, the downloaded SumatraPDF 3.6.1
x64 installer placed the program under the current user's local AppData.
The reader opened from the application menu and displayed a one-page PDF.
On a copy of that installation, Settings opened SumatraPDF's own removal
dialog. Both uninstaller processes exited with status 0.

After shutdown and again after a cold start, the app bundle, executable,
three DLLs and settings file were absent. App search found no entry.
The downloaded installer and PDF still matched their original SHA-256
hashes ([#3065](https://github.com/brianmayclone/anyos/issues/3065)).

The program folder was empty after the cold start. The temporary
uninstaller executable was gone, but its 123-byte batch file remained.
The command processor reported an unknown `timeout` command and exited
with status 1 ([#3152](https://github.com/brianmayclone/anyos/issues/3152)).

A second test installed and removed the reader in one session. With
batch cleanup fixed, the script deleted itself, but the launcher was
still present after 35 seconds. WXE was waiting for the uninstaller to
delete a copy of the desktop shortcut that WXE itself manages.

With both changes on a fresh copy of the same personal desktop, the
reader displayed the PDF again. Three seconds after closing the removal
dialog, Settings no longer listed the reader. A search for `sumatra`
returned no apps. The cleanup command exited with status 0 after 2,003 ms.
After shutdown, no launchers, Windows shortcuts or temporary cleanup files
remained. The program directory still existed. The downloaded installer
and PDF matched their original hashes
([#3164](https://github.com/brianmayclone/anyos/issues/3164)).

### DirectX and other INF packages

`setupapi.dll` reads INF files and installs their `CopyFiles`, `AddReg` and
`DelReg` lines for 32-bit and 64-bit programs. A section with any other
directive fails before a file changes. That is enough for the DirectX
redistributable of August 2007. In a virtual machine `DXSETUP.exe /silent`
installs D3DX 9, D3DX 10 and XInput for both widths and can be repeated. Device drivers
are not installed this way.

The setup checks the signature of each cabinet. Files signed with SHA-1 below
the Microsoft root certificates of 1997 and 2001 pass if every certificate was
valid at the signed time. There is no revocation check for them, so programs
that ask for one get an error. Only programs that ask for cached lists alone
pass, as with the default settings of Windows. Files signed with MD5, such as `dxnt.cab`, are refused.

### Native installer

[WXE's native installer](https://github.com/brianmayclone/anyos/issues/577)
accepts file-only packages with up to 512 top-level local features and 512
[components with supported conditions](https://github.com/brianmayclone/anyos/issues/816).
The [nested sample](../../tests/compat/windows_msi_nested.wxs) places
the second component under `Assets/Local`. All files must share a new
application directory under `C:\Program Files (x86)`.
The installation database must fit within 16 MiB. Its embedded cabinet
can contain up to 512 folders, 512 files and 64 MiB of total expanded
file data. Supported methods include stored data, MSZIP and LZX.
Use short ASCII names of at most 54 characters. External media,
registry writes, shortcuts, custom actions and upgrades need `msiexec.exe`.

The read-only `/verify` command checks an embedded cabinet against the
MSI File table and available MsiFileHash entries. For databases over
16 MiB it streams a single stored or MSZIP cabinet with contiguous,
non-overlapping file ranges. LZX verification still requires a database
of at most 16 MiB. Verification neither validates a publisher signature
nor executes actions.
The three Office integration packages passed this check for all 381 files.

The read-only `/inspect` command reads CFB v3 and v4 tables by file offset.
It follows extended FAT directories and skips embedded cabinets. The 16 MiB
budget for retained streams allows inspection of much larger packages.
For example, the [Age of Empires III trial](https://github.com/brianmayclone/anyos/issues/1989)
preview found 306 files, 25 custom actions and 88 execution steps in a
439,024,128-byte MSI. In an anyOS VM, `/verify` checked 653,125,467 expanded
bytes and all 294 available file hashes. The host transaction test stages
all 306 files in a private scratch file. The default feature and component
conditions select 305 destinations. The test writes these paths under an
isolated directory, verifies the contents and removes them. For large
packages, `/verify` reports the default destination count when available.
It runs no MSI actions. The [installer worker](https://github.com/brianmayclone/anyos/issues/1994)
still needs to connect the large input, action plan and package cache to
the staged transaction.

The PE32 Windows Installer API can install the trial’s original
`ISScript11.Msi`. The test confirmed product registration after a cold
boot. The worker plans duplicate files, conditional directory assignments,
registry entries and demand-start service registration in the WXE prefix.
It does not start the service. When equal-version Itanium and AMD64 PE
images share the same target, the x86-64 build selects AMD64 after
validating both payloads. The original setup now activates
[`IDriver.exe`](https://github.com/brianmayclone/anyos/issues/1997),
runs the UI sequence and communicates with the PE64 helper. The
[trial installation](https://github.com/brianmayclone/anyos/issues/1989)
is still incomplete.

Running object lookups support early-bound Automation calls using
independently checked method metadata in each process. The wire format
does not transfer raw COM pointers. Within a single PE32 process,
[stream transfers](https://github.com/brianmayclone/anyos/issues/2033)
between single-threaded apartments use a separate metadata format.
The receiving thread gets a proxy. The original thread must keep pumping
messages to handle calls and release the object. This path supports
one-shot transfers of interfaces described by the executable's embedded
type library or that of a DLL it has loaded, in SLTG or MSFT format. It does not
implement a general COM marshaler.

Script engines often call objects by name. `LoadTypeLib` reads the library
inside a program or a DLL it has loaded, and its type information resolves
names and calls the methods of such an object. Between processes,
`GetIDsOfNames` and `Invoke` transfer numbers, strings and references to them.
Interface pointers and arrays are refused.
`tests/compat/build-pe-late.sh` builds a probe for both widths.

Build the two-thread regression with
`tests/compat/build-pe-sta_proxy.sh build/sta.exe` and run the resulting
PE32 file under WXE. It verifies the thread that receives each call,
the identity of queried interfaces and the final reference count.
For the optional host regression, build
`rustc --edition 2021 --test tests/compat/windows_automation_abi.rs -o build/automation-test`
and run `WXE_IDRIVER_EXE=/path/to/IDriver.exe build/automation-test --include-ignored`
with the InstallShield 11 driver from the trial.

PE32 [structured storage](https://github.com/brianmayclone/anyos/issues/2040)
supports creating a named, direct-mode compound document with exclusive
read/write access. The writer limits streams and nested storages to 8192
entries in total and stream data to 4 MiB. It writes CFB version 3 and uses the mini stream for
entries smaller than 4096 bytes. Call `IStorage::Commit` to check for
write errors before releasing the document. Reopening documents from disk and
transactions are still unsupported.

Each stream cursor retains its parent storage. Releasing the root alone
leaves the exclusive handle open while a cursor or its clone survives.
An explicit delete then fails with sharing violation 32. After the last
release an ordinary document can be deleted. A named document created
with `STGM_DELETEONRELEASE` is removed on final handle close.

Run `python3 tests/compat/test_cfb_writer.py -v` with the Python
`olefile` package installed for independent readback. Build the guest
test with `tests/compat/build-pe-storage32.sh build/storage32.exe`.
Run it in a disposable overlay. It replaces `C:\test.stg` and uses
`C:\scratch.stg` and `C:\exclusive.stg` for deletion checks. Only
`C:\test.stg` should remain for independent readback.

PE32 supports single-use local COM factories on a pumping STA for an
explicit `CLSCTX_LOCAL_SERVER` request from a second process under the
same UID and GID. The client can request one `IUnknown` instance. Only
identity and reference lifetime are proxied. The server must keep the
registration and apartment alive until the client releases the instance.
Automatic server launch, weak running object registration, custom
interfaces and Automation calls are still unsupported on this path.

Build both regression fixtures with
`tests/compat/build_windows_local_server.sh build/local-server-test`.
Copy both executables to the WXE C drive root in a fresh test overlay.
Run `wxe run c:/localtest.exe`. The server starts the client and checks
the calling thread, single activation, identity and final reference counts.
Exit code zero indicates success. The broker tests run separately with
`rustc --edition 2021 --test kernel/src/syscall/windows/activation.rs -o build/activation-test && build/activation-test`.

The preview evaluates component conditions using the
[Windows 10 Installer version](https://learn.microsoft.com/en-us/troubleshoot/windows-client/application-management/versionnt-value-for-windows-10-server)
and supported type 51 property assignments before costing. The optional `--` separator
accepts public MSI properties for the preview. Feature counts reflect the
install level and explicit selection with `ADDLOCAL` or `REMOVE`. Unknown expressions
appear as `undetermined`. A true condition alone does not establish
installability. The preview never runs custom action code.

For installations through `MsiInstallProductW`, the worker can query raw
[RegLocator values](https://learn.microsoft.com/en-us/windows/win32/msi/reglocator-table)
during AppSearch. The calling Windows process reads the requested 32-bit
or 64-bit registry view with its existing permissions. Missing values
leave existing properties unchanged. One property may have several searches:
a value that is found replaces an earlier one. If a search finds the
directory of an earlier installation on drive C, the package goes there, and
the receipt keeps that place for repeats and the removal. AppSearch checks absolute local
directories at depth zero and can return the parent of a file found via
the registry. Recursive searches and file signatures remain unsupported.
The standalone preview does not read the live registry.

`HKLM\Software\Wow6432Node` and `HKLM\Software\Classes\Wow6432Node` name
the 32-bit registry view, for 32-bit and 64-bit programs alike. Older
builds kept such keys separately in the 64-bit view, where 32-bit programs
never saw them. Keys written that way stay on disk but are not taken over;
reinstall the program that wrote them.

The same API path supports [Registry table](https://learn.microsoft.com/en-us/windows/win32/msi/registry-table)
value publication and removal for selected file components. It accepts
strings, expandable strings, binary data, DWORDs and references to installed
files. An existing value is replaced and returns if the installation fails. If
a program changes a value after the installation, removal fails and the worker attempts to restore earlier changes. Empty
keys can remain. Registry trees, multi-string edits and arbitrary custom
action code are outside this subset. The standalone file installer rejects
packages requiring registry writes.

WXE verifies each file after writing it and records the package SHA-256
in a local `.wxe-msi` receipt. The receipt identifies the package for
removal. It does not authenticate its publisher or register a product
in the Windows Installer database. Only open packages you trust.
Removal stops if the receipt or files differ or the directory contains
extra items. The installer reverses completed steps on a write failure
or cancellation between files. Recovery after power loss is unsupported.

To reproduce the offline [desktop test](../../tests/compat/windows_finder.py),
copy [the WiX fixture](../../tests/compat/windows_msi_payload.wxs)
to an empty working directory and build it with `wixl`.

```sh
echo Hello >hello.txt
echo Again >second.txt
wixl -o 'Package Demo.MsI' windows_msi_payload.wxs
```

Put the result and the Windows Mosaic example named `Mosaic Demo.ExE`
in the test image's otherwise empty `/check` directory. The test signs in
as a standard user, cancels and reopens the installer, installs the
payload, launches Mosaic and removes the package from the terminal.
The [host tests](../../tests/compat/windows_msi_engine.rs) also exercise
mid-operation rollback and rejection of changed files.

## Current scope

The kernel loads PE32+ processes and resolves imports from generated WXE
DLLs. The user-space runtime in `libs/libwxecore/` provides a subset of
Win32, including GDI drawing. The window bridge in `bin/wxeui/` connects
selected GUI programs to the anyOS desktop. See the [editor example](../../examples/compat/mosaic/)
for a small reproducible workload. Exact support depends on the imports,
messages and drawing operations used by each program.

[PE32 support](pe32.md) covers a smaller set of APIs.
Windows kernel drivers and full COM desktop integration remain out of scope. Check the serial log for loader, import, NT and
handle errors when testing a new program. The design documents below also
cover planned components.

## Documents

- [WXE architecture](architecture.md)
  shows the parts, the way of a function and where new code belongs.
- [Kernel Extensions](kernel-extensions.md)
  describes the kernel-side ABI personality, Windows NT syscall dispatch,
  PE/COFF loader, handle model, memory layout and path translation.
- [CLI, Shell and WXE Root](cli.md)
  describes `/System/bin/wxe`, the WXE root layout, drive-letter mapping,
  shell behavior and initialization flow.
- [DLL Surface](dlls.md)
  describes the initial Windows DLL set, export routing rules and the split
  between user-mode Win32 wrappers and kernel NT services.
- [Win32 UI Surface](ui.md)
- [GDI+, metafiles and embedded fonts](graphics-files.md)
  describes the `user32.dll`, `gdi32.dll` and `win32u.dll` route plan and the
  staged bridge through `libanyui` to the anyOS compositor.
- [Waiting and locks](waiting.md)
- [Registry](registry.md)
  describes the files of the registry, their memory and their safety.
- [Debugging](debugging.md)
- [Where a program spends its time](profiling.md)
  describes tracing, loader diagnostics, missing DLL/export reporting and
  smoke-test expectations.
- [Microsoft Payload Policy](microsoft-payloads.md)
  describes the license boundary for optional Microsoft-provided tools.
- [anyOS roadmap](../roadmaps/anyos-roadmap.md) covers future priorities.
  See [tested applications](../app-compatibility.md) for current results.
