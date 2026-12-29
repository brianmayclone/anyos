# Portable Windows applications on WXE

These x64 tests run inside offline anyOS guests. The project tracks the
[application workflows](https://github.com/brianmayclone/anyos/issues/736)
separately from individual Windows API fixes.

| Application | Verified behavior | Remaining work |
| --- | --- | --- |
| [7-Zip Extra 26.06](https://www.7-zip.org/download.html) | The console program lists codecs and completes an LZMA2 archive round trip with [default threading](https://github.com/brianmayclone/anyos/issues/747) and `-mmt1`. A separate program verifies the Unicode filename and every byte. | The graphical file manager requires a separate test. |
| [SumatraPDF 3.6.1](https://www.sumatrapdfreader.org/download-free-pdf-viewer) | The viewer [renders a two-page file](https://github.com/brianmayclone/anyos/issues/767). [Page Down, Home and End](https://github.com/brianmayclone/anyos/issues/777) switch between pages with distinct text and graphics. The [toolbar zoom test](#repeat-the-sumatrapdf-test) passed in the anyOS 0.6.7900 VM. | Ctrl+Minus had no visible effect. Toolbar rendering is incomplete. [File watching](https://github.com/brianmayclone/anyos/issues/768) still needs verification. |
| [Notepad++ 8.9.9.1](https://github.com/notepad-plus-plus/notepad-plus-plus/releases) | The portable build creates `langs.xml`, initializes tabs, opens [modeless dialogs](https://github.com/brianmayclone/anyos/issues/48) and installs [thread-local hooks](https://github.com/brianmayclone/anyos/issues/785). The [bundled Converter](#notepad-converter) converted selected text to hex and back on anyOS 0.6.7900. | Earlier builds stopped at [NppConverter](https://github.com/brianmayclone/anyos/issues/786). The earlier [toolbar](https://github.com/brianmayclone/anyos/issues/793) and [main window](https://github.com/brianmayclone/anyos/issues/797) tests omitted optional plugins. [Editor layout and input](https://github.com/brianmayclone/anyos/issues/800) still need work. |
| [WinMerge 2.16.60.2](https://winmerge.org/downloads/) | Compares two text files, copies a difference and saves. | [Folder comparison](#winmerge-folder-comparison) failed twice in the anyOS 0.6.7900 VM. Picture comparison is untested. |

## Shared guest setup

Both tests use the published `build/common-base/clean` UEFI image and a
disposable qcow2 overlay. The [coordinator](../../tests/compat/common_base.py)
publishes the base once. Each test adds its own inputs and pins the resolved
image for the lifetime of the guest. The raw disk stays read-only.

Run from the repository root with KVM, QEMU, OVMF, Python 3.11 or newer,
`qemu-img`, `qemu-io` and FATtools available. Install the overlay dependency
locally if needed.

```sh
uv pip install --target build/common-base/python FATtools==1.1.23
```

Use `--base current` to follow the latest published flavor. To test a local
WXE binary, supply `--wxe /path/to/wxe`. Only the test overlay receives it.

## Repeat the 7-Zip test

This test also requires LLVM tools and a native `7zz` command. Extract the official 7-Zip Extra package outside the source
tree. Supply its x64 console executable to the [runner](../../tests/compat/windows_archive.py).

```sh
python3 tests/compat/windows_archive.py /path/to/x64/7za.exe --default-threads
```

The host packs a small input fixture. Inside the guest, 7-Zip extracts
the fixture, creates a new archive, tests it and extracts it again. A
[Win64 reader](../../tests/compat/windows_archive.c) opens the exact name
`Grüße Welt.txt` and checks all seven UTF-8 bytes plus the file length.
The runner retains diagnostic logs under the build directory and removes
the temporary disk after the run. Omit `--default-threads` to restrict
compression to a single thread.

## Notepad++ Converter

The [test](../../tests/compat/windows_nppconverter.py) uses the complete
[Notepad++ 8.9.9.1 portable x64 ZIP](https://notepad-plus-plus.org/downloads/v8.9.9.1/)
on the 1024 × 768 compatibility desktop at 100% scale. On the host, it
checks the archive SHA-256 and compares all 221 extracted files with
their ZIP entries before creating the private overlay.

```sh
python3 tests/compat/windows_nppconverter.py /path/to/npp.8.9.9.1.portable.x64.zip
```

In the anyOS 0.6.7900 VM (`22acbee0c433`), the menu and toolbar appeared
with the bundled plugins present. Selecting `ABC` and choosing **Plugins →
Converter → ASCII -> HEX** produced `414243`. After Ctrl+S and Alt+F4,
the native guest reader verified all six bytes and the file length.
The test reopened the same file in a second Notepad++ process, selected
all six characters and chose **HEX -> ASCII**. The saved file contained
exactly three bytes, `ABC`. Both processes loaded `NppConverter.dll`
and exited with status 0. Both used `-nosession` in the same running VM.
The test covers the two menu commands, leaving the conversion panel
and session restoration untested.

## WinMerge folder comparison

The [folder launch test](../../tests/compat/windows_winmerge.py) tracks
[#2560](https://github.com/brianmayclone/anyos/issues/2560). Supply the
original ZIP from the [WinMerge downloads page](https://winmerge.org/downloads/).

```sh
python3 tests/compat/windows_winmerge.py /path/to/winmerge-2.16.60.2-x64-exe.zip
```

The test matches each exit to the WinMerge process that started, checks
both file opens and records the two folder exit codes. On failure it also
prints the first access report for that thread in `winmergeu.exe`, if present.
A nonzero exit fails the test. Inspect the screenshots to verify the
displayed differences. Copying changes remains a separate manual step.

A private anyOS 0.6.7900 VM (`22acbee0c433`) used the complete portable x64
WinMerge 2.16.60.2 ZIP extracted under `C:/wm`. Each folder contained
only `sample.txt`. The left file contained `fresh` and the right file
contained `old version`, both in ASCII without a trailing newline.

After `wxe setup`, run these commands in the guest terminal. Close the
first two windows with Alt+F4 before continuing.

```sh
wxe run /system/var/wxe/drive_c/wm/WinMergeU.exe
wxe run /system/var/wxe/drive_c/wm/WinMergeU.exe c:/left/sample.txt c:/right/sample.txt
wxe run /system/var/wxe/drive_c/wm/WinMergeU.exe c:/left c:/right
```

The first two runs exited with status 0. The file comparison displayed
both strings and reported one difference. The folder command and its
repeat both exited with status 139 before a change could be transferred.
The earlier successful copy and save used the file comparison view.

A clean anyOS 0.6.8685 VM (`5ba6077909d8`, `--base clean`) repeated
the four launches offline with the same ZIP. Empty startup and the file
comparison exited 0. The comparison showed `fresh`, `old version` and
one difference. Both folder launches ended with status 139 in that VM.
Each reported `0xc0000005` at `winmergeu.exe+0x1cf34d` while reading
address `0x40`, matching both earlier folder failures.

The folder view requests the list header before inserting its first
column. In WXE, `LVM_GETHEADER` returned a null handle for that empty
report view. The program then tried to read the header window handle
before sending `HDM_GETITEMCOUNT`. WXE now creates the header on request
and keeps it when columns are inserted.

We repeated the test with `--base clean --wxe /path/to/wxe` on the same
0.6.8685 base. Both folder comparisons showed `sample.txt` as different.
The direct comparison still displayed one difference. All four launches
closed with Alt+F4 and exited 0. No files were copied from the folder view.
The [list view probes](../../tests/compat/windows_list_view.c) for both
PE32 and PE32+ also checked the empty header, its identity after column
insertion and switching from icon to report view. The test used the
original property system.

## Repeat the SumatraPDF test

Supply the extracted portable x64 executable.

```sh
python3 tests/compat/windows_pdf.py /path/to/SumatraPDF.exe
```

The [runner](../../tests/compat/windows_pdf.py) generates a two-page PDF,
starts WXE in a disposable guest and checks the desktop framebuffer for
a red marker. It sends Page Down, Home and End and checks that the markers
change from red to blue, back to red and finally blue again. The build
directory retains screenshots and the serial log.

For [#736](https://github.com/brianmayclone/anyos/issues/736), use the
portable x64 3.6.1 executable at 1024 × 768 and 100% desktop scale.
The toolbar clicks depend on this window layout.

```sh
python3 tests/compat/windows_pdf.py /path/to/SumatraPDF.exe --base current --zoom
```

The optional check returns to page one and clicks Zoom Out and Zoom In.
It samples every nineteenth pixel. The red sample count must fall by
more than 10% and then return to within 3% of its initial value.
In the anyOS 0.6.7900 VM (`22acbee0c433`), the count went from 2,218
to 1,881 and back to 2,218. The viewer showed 100% and then Fit Page.
A separate Ctrl+Minus attempt left the marker unchanged.

## Repeat the WXE API probes

The [probe runner](../../tests/compat/windows_wxe_probes.py) builds twelve
small programs with LLVM and runs them in a single clean guest. The
programs exercise dialogs, thread hooks, toolbar commands, window placement,
tab geometry and text conversion. The SIP tests register provider metadata,
then check and remove it from a second process in each registry view. They
do not load or verify a provider DLL.

```sh
python3 tests/compat/windows_wxe_probes.py
python3 tests/compat/windows_wxe_probes.py --sip-only
```

The runner uses the kernel, WXE and WXEUI bundled in the shared clean image.
It checks each Windows process exit code and keeps the guest log under
`build/wxe-probes-*`.
