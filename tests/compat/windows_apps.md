# Win32 desktop tests with external programs

Use the [shared UEFI baseline](../../docs/compat-vms.md) and its FATtools
dependency. Run from the source directory with one or more local, trusted
x86-64 PE32+ GUI executables. The runner needs Python 3, Pillow, QEMU,
OVMF and the normal anyOS first-login desktop with the German keymap.
KVM is the default. Use `--memory-mib` to change the 1536 MiB guest RAM
allocation, `--tcg` for software emulation, `--ovmf` for a
different firmware path or `--build` for a separate output directory.
By default the runner resolves `common-base/current` under that directory.
Use `--base` to pin a published version and repeat `--put HOST GUEST` to
stage changed runtime files such as `/System/bin/wxe` and `/System/bin/wxeui`.

```sh
python3 tests/compat/windows_apps.py --file-dialogs --documents \
    --notepad /path/to/notepad.exe \
    --calculator /path/to/calc.exe \
    --wordpad /path/to/wordpad.exe
```

For a standalone Win64 COM test with no external executable, run
`python3 tests/compat/windows_apps.py --open-dialog`. This builds a PE with
Clang, llvm-dlltool and lld-link. Use the standard 1024 × 768 desktop
at 100% scale. The runner cancels the first Open dialog, chooses the
Text filter and opens `zzx.txt` on the Desktop. In the third dialog it
selects `zza.txt` and Ctrl-clicks `zzx.txt`. The PE checks the filter
index and enumerates both files. After releasing the dialog it reads
the original single selection, checks its parent path, verifies that
binding with an explicit context returns `E_NOTIMPL`, and compares the
bytes read through a stream and `CreateFileW`. Folder selection and
event sinks are outside this test.

`--file-dialogs` and `--documents` run independently or together.
Add `--wide-documents` to test a longer UTF-16LE document and
`--guard-documents` to test rejected content. These optional cases
build a standalone console PE from `windows_document.c` using
`clang`, `llvm-dlltool` and `lld-link`. No Windows SDK is required.

The runner validates PE type and architecture, prints the SHA-256 hashes
and baseline commit, then stages the supplied files in a private QCOW2
overlay. Each program gets a new offline snapshot, an offline `wxe setup`
and a launch via `wxe run`. Screenshots and serial logs remain in the
printed `windows-*` directory. The overlay is deleted on exit.

* Both editors must draw visible text across two lines, erase it with
  Backspace and return to the initial contents within a caret-width tolerance.
* With `--file-dialogs` each editor starts without a document. The test
  types `probe`, presses Ctrl+S and enters the name of an existing
  `/Desktop/zzx.txt`. Enter must accept the default **No** in the overwrite prompt
  and preserve the unsaved edit. A second Ctrl+S saves to `/Desktop/picked.txt`.
  The test accepts WordPad's plain-text warning. It cancels Ctrl+O with
  Escape and verifies that the editor is unchanged. Another Ctrl+O moves
  down the Desktop listing to the last file, `zzx.txt`, and opens it. The
  test appends `3` and saves with Ctrl+S. After exit, native `hexdump`
  must read exactly `probe` from `/Desktop/picked.txt`, `original text3` from
  `/Desktop/zzx.txt` and the untouched `original text` from `/wxe.txt`. An early
  exFAT write to the protected file fails the test. The expected picker
  order assumes the standard desktop and these disposable fixtures.
* With `--documents` each editor must open `/wxe.txt` from its command line.
  The runner stages `original text` on the disposable disk and sends End,
  `123`, Ctrl+S and Alt+F4. A separate native `hexdump` checks the saved
  bytes and exact length. A new editor process must render the same text.
  The runner selects all, writes `short`, saves and checks all five bytes
  again. This catches accidental appends and failure to truncate the file.
  A third launch changes the text to `short4` and sends Alt+F4. The
  application must show a save prompt. A digit typed during the prompt
  must not change the document. Escape must restore the edited contents
  without writing. Alt+F4 and Enter must save all six bytes and exit.
* With `--wide-documents` each editor opens `/big.txt`, saves with Ctrl+S
  and exits. A separate PE checks all 14,402 bytes before and after the
  save, including the byte order mark, 600 lines of `Grüße Welt` and CRLF
  endings. The test requires the verbose exFAT commit log to confirm a
  durable write. It attempts to replace the existing file with CREATE_NEW
  and truncate it through two read-only opens. All three must fail.
  Separate [NtCreateFile](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/ntifs/nf-ntifs-ntcreatefile)
  calls check `FILE_CREATE` on an existing path and `FILE_OVERWRITE` with
  read-only access. The Win32 and NT disposition values differ.
  It also checks the narrow and wide CRT arguments independently
  of the writable command line and verifies a UTF-8 conversion round trip.
* With `--guard-documents` each editor opens `/long.txt`, containing
  65,537 ASCII bytes. WordPad also opens `/rich.rtf`. The runner tries to
  type, presses Ctrl+S and expects a warning dialog. After dismissal and
  close the probe reads the complete file in 4 KiB blocks and verifies
  every byte. A write in the verbose exFAT commit log also fails the test.
* The calculator must clear its display with Escape and show a result for
  `2 + 2` and Enter that matches a separately entered `4` on the same row.
  The comparison excludes the expression history above that row.
* Every process must remain alive while handling input and exit with code
  zero after Alt+F4. Guest exceptions, kernel panics and selected lock or
  AHCI timeouts fail the run. The runner attempts all requested programs
  and exits nonzero if any case fails.

The screen comparisons assume one centered, visible window fitting the
1024×768 desktop. They test visible editing and a single arithmetic operation.
The document tests cover plain-text files on exFAT using the programs'
own Ctrl+S commands. The generated USER32 reads both named and
numeric [accelerator resources](https://learn.microsoft.com/en-us/windows/win32/menurc/acceltableentry).
The generated DLL calls the application's window procedure and RichEdit
[stream callbacks](https://learn.microsoft.com/en-us/windows/win32/api/richedit/ns-richedit-editstream)
in user mode. Only the text bytes cross into the native widget host.

Run `bash tests/compat/test-windows-rtf.sh` for the host parser checks.
The script generates the same single-byte code page tables used by WXE.
It checks raw and hex-escaped bytes across nested RTF groups. Multibyte
code pages remain unsupported for this text projection.

Build `bash tests/compat/build-pe-rtf64.sh rtf64.exe` with LLVM-MinGW and
run the resulting program with WXE in a disposable guest. Expect exit 0.
A nonzero exit identifies the failed source line. The probe streams RTF
in three-byte chunks, checks UTF-16 readback and preservation of old text
on errors, then destroys the control during a callback. Run the existing
`build-pe-wizard32.sh` probe alongside it to cover the 32-bit path.

Build the Win64 button probe with
`bash tests/compat/build-pe-button-size64.sh size64.exe`. Run it under
WXE and check for process exit 0. A nonzero exit identifies a source line.
The probe requests the ideal size of a push button and a checkbox before
and after changing their captions. It checks mnemonic markers, literal
ampersands, a null output pointer and an unrelated static control.
It covers single-line text at the default font and scale.

Use disposable files only. A text control supports up to 65,535 UTF-8 bytes.
WXE blocks Ctrl+S when an edit control rejects a replacement or a RichEdit
input stream fails. A successful replacement or control destruction clears
that control's warning. The shortcut check runs before key delivery, which
also covers a pending key pressed while loading the document. Direct writes,
autosave and other application commands remain possible. A failure inside
the application before text reaches the control can go undetected.
The picker checks cover single-file plain text through the Unicode Open
and Save As dialogs. They leave multi-selection, RTF editing, OLE,
arbitrary code pages and full Unicode editing untested.
The [WM_CLOSE](https://learn.microsoft.com/en-us/windows/win32/winmsg/wm-close)
handler in each tested application decides whether to prompt. The host cannot
guarantee that an arbitrary application checks for unsaved changes. The test
does not simulate a full disk or a crash during a save.

## Office downloads through the desktop

Repeat this online check on disposable guests with the release build. Use
the first personal account on a copy of the ISO installation. Record its role.
Keep root diagnostics separate. Record the OS build,
browser and account type. Keep the installer and captures outside Git.

1. In Surf and Firefox ESR (LXE), open [Microsoft 365 Apps](https://m365.cloud.microsoft/apps).
   If Microsoft requires sign-in, record the page and stop that path.
2. On the [Office Deployment Tool page](https://www.microsoft.com/de-de/download/details.aspx?id=49117),
   click **Herunterladen**. Save the EXE to the suggested Downloads folder.
   Record the name, byte count and SHA-256. Compare with the publisher's
   digest if available, otherwise identify any separate reference download.
3. Double-click the file in Finder. Capture the first window and cancel.
   If folder selection appears without the license dialog, cancel without
   extracting and record the first directory error and license file path.
   Open the same file from the browser's download list. Check the original
   path and the child process in the guest log. A license window proves
   launch only. The deployment tool extracts setup files.
4. In a separate run use the [Microsoft 365 Access Runtime page](https://support.microsoft.com/de-de/access/download-and-install-microsoft-365-access-runtime).
   Choose German and record which architecture link you used. Save one
   installer as `OfficeSetup für Access (1).exe`. Check the actual PE type
   separately from the selected Office architecture. Repeat both launch
   paths on fresh overlays so that installations do not overlap.
5. Check that the installer runs from the user's Downloads folder and
   opens the corresponding `C:\Users\<name>\Downloads` path. Do not copy
   it into drive C, preload it or start it from a terminal. Record any
   permission prompt, failure or sign-in requirement separately.
6. For an authorized installation, capture the final result and check
   the installed program before and after a guest restart. For Access
   Runtime use a trusted, macro-free test database. Record the runtime
   result separately from installation of the full Office suite.

## External examples exercised

The tests use unmodified binaries supplied separately. No Microsoft
applications or system DLLs are bundled. These example programs are
independent Win32 implementations. Runs using different files, such as
licensed original executables, can require other imports and resources.

| Case | Source | SHA-256 |
| --- | --- | --- |
| Notepad | [Wine 10 Notepad](https://github.com/wine-mirror/wine/tree/wine-10.0/programs/notepad), Ubuntu libwine 10.0~repack-12ubuntu1 amd64 | `d81cfbe2a9c1e1e54a72ca69f2fc8000612a14e8da186fa347ededdc6a0b5f0f` |
| WordPad | [Wine 10 WordPad](https://github.com/wine-mirror/wine/tree/wine-10.0/programs/wordpad), same Ubuntu package | `1cad0e452d75fb2a2b5c709c02414b8014ad633fb022568fc2850e2bf4c215bc` |
| Calculator | [walidelhajouii/calculator](https://github.com/walidelhajouii/calculator), standalone Windows calculator | `530c0afc7407131b92952d6ad1da36a4608e599b36a7e460728c3a2c31d1953e` |

WXE supplies native controls for plain text and buttons. RichEdit20W
currently edits plain text only. WordPad's startup uses the primary
system font and a subset of rebar and combo-box messages. The emulated
registry, full RichEdit, OLE, owner-drawn widgets and general file
dialogs remain incomplete. The PE loader initializes static TLS and
runs the main executable's [process attach callbacks](https://learn.microsoft.com/en-us/windows/win32/debug/pe-format#tls-callback-functions)
in user mode on the initial thread. DLL TLS and detach callbacks remain
unsupported. C++ programs requiring MSVCP140 or additional VCRUNTIME
exports can still fail before creating a window.

## Drawing and BMP round trip

Supply the original [MiniPaint 2.2 x64 release](https://github.com/kamil-lll/MiniPaint/releases/tag/v2.2)
separately. The tested SHA-256 is
`bfbecb9ff18d19df25e201ffe629abd5d856ceceb98d46bce45a025245a4f9ec`.

```sh
python3 tests/compat/windows_apps.py --minipaint /path/to/minipaint.exe
```

The runner sends absolute pointer input over a private QMP socket. It
draws a continuous freehand stroke, checks the exact blank and restored
pixels after Undo and Redo, selects red from the palette, draws another
stroke and saves `/zzz.bmp` in the disposable snapshot. After checking
the 24-bit BMP length in the exFAT commit log it starts a fresh process,
opens the last file in the root picker and compares the interior canvas
pixel by pixel. The test assumes a standard 1024×768 desktop. It leaves
menus, advanced shape tools, clipboard, WIC image formats, multiple
windows and saving application preferences untested or unsupported.

The following unit test covers clipping, overlapping copies, selected
object lifetimes, alpha blending, padded 24-bit rows and DIB orientation.
It also compares the shared rectangle renderer pixel by pixel against
four line strokes at 45 positions, 12 pen widths and both row orders.
The x86-64 CI build runs this test with the generated WXE font header.

```sh
inc=$(dirname "$(find build -path '*/libwxecore-*/out/font.h' -print -quit)")
cc -fshort-wchar -fwrapv -O2 -Wall -Wextra -I"$inc" tests/compat/windows_gdi.c libs/libwxecore/win32/dib_mirror.c -o build/windows_gdi
build/windows_gdi
```

## Host regression test

The same assembly routines used to generate WXE DLLs can be tested on a
Linux x86-64 host with NASM and a compiler supporting the Win64 ABI.

```sh
nasm -f elf64 libs/libwxecore/msvcrt.asm -o build/windows_crt.o
cc -O2 -Wl,-z,noexecstack tests/compat/windows_crt.c build/windows_crt.o -o build/windows_crt
build/windows_crt
rustc --edition 2021 --test tests/compat/windows_codepage.rs -o build/windows_codepage
build/windows_codepage
```

The host assertions exercise string bounds, UTF-16 code units, ordinary
C-locale decimal conversions, file title lengths, Windows command line
quoting, ANSI 1252 and UTF-8 conversion, and the Win64 font callback.
The VM tests exercise Windows syscall bridges such as heap allocation and formatted
text output. The decimal parser covers ordinary input and does not
guarantee correct rounding for extreme exponents or long mantissas.

## Installing an MSI over an existing EXE installation (#2419)

Use a fresh guest for each architecture. In Surf, download the official
7-Zip 26.07 EXE and MSI of the same architecture into Downloads. Open the
EXE in Finder, install in the default folder and close the installer.
Shut down and keep this disk as the reference for a disposable overlay.
Record the hashes of both shortcuts in the 7-Zip Start Menu folder, the
File Manager, command-line tool, library and EXE uninstaller.

Double-click the MSI in Finder and confirm installation. Require an
installer success dialog and msiexec exit 0. Open File Manager from the
app menu, restart anyOS, and open it again. Compare the original files
and links on the stopped guest with the reference. Check the MSI receipt
separately so an early return cannot count as success.

Also run the host cases in `windows_msi_engine.rs` for pre-existing files,
generated shortcuts and rollback. Changed shortcut targets and arguments
must be tested separately from differences in link encoding. A different
program version or a switch from x64 to x86 is a separate scenario.

## Per-user COM registration in the two registry views (#2891)

Run the x64 case above in a personal account. Check that the installer
can plan both shell extensions without writing the machine registration.
Open the same MSI again and check the result of the second transaction.
The test for an installed product uses the original selection in its
receipt. Older receipts have no separate view marker.

Build the registry probes with
`bash tests/compat/build-pe-user-classes.sh c32.exe c64.exe`.
Run both in a disposable guest. Each must exit 0 after reading separate
InprocServer32 values through HKCU and HKCR, checking the shared sibling
and deleting its own test entries. Run the class receipt tests in
`windows_msi_engine.rs` and compile `msi_shared_value_host.c` with
`-fshort-wchar` to check ownership across both views.

### Windows shortcut process permission (Refs #2957)

On a disposable personal account, install a Windows program that creates a
new application shortcut. Existing bundles contain a copy of the old launcher.
Open the shortcut, keep Display enabled and turn off System in the permission
dialog. Check that WXE explains the missing System permission, the launcher
exits with 1 and no Windows process starts. There must be no second request.
Repeat from the Store's Open button on a fresh copy. A successful handoff to
the desktop alone does not count as a successful application start.

With System allowed, open the same program and check that its window appears
without a permission warning. Close it and check the child and launcher statuses.
