# Portable Windows applications on WXE

These x64 tests run inside offline anyOS guests. The project tracks the
[application workflows](https://github.com/brianmayclone/anyos/issues/736)
separately from individual Windows API fixes.

| Application | Verified behavior | Remaining work |
| --- | --- | --- |
| [7-Zip Extra 26.06](https://www.7-zip.org/download.html) | The console program lists codecs and completes an LZMA2 archive round trip with [default threading](https://github.com/brianmayclone/anyos/issues/747) and `-mmt1`. A separate program verifies the Unicode filename and every byte. | The graphical file manager requires a separate test. |
| [SumatraPDF 3.6.1](https://www.sumatrapdfreader.org/download-free-pdf-viewer) | The viewer [renders a two-page file](https://github.com/brianmayclone/anyos/issues/767). Pressing End displays the second page with its own text and graphics. | Toolbar rendering is incomplete. [Runtime keyboard shortcuts](https://github.com/brianmayclone/anyos/issues/777) and [file watching](https://github.com/brianmayclone/anyos/issues/768) still need work. |
| [Notepad++ 8.9.9.1](https://github.com/notepad-plus-plus/notepad-plus-plus/releases) | The portable folder on drive C creates `langs.xml`, initializes tabs and loads toolbar icons. | [Modeless dialog creation](https://github.com/brianmayclone/anyos/issues/48) fails during startup. Editing and saving remain unverified. |
| [WinMerge 2.16.60.2](https://winmerge.org/downloads/) | The desktop device context is available before window creation. Startup now reaches OLE Automation. | [Type library loading](https://github.com/brianmayclone/anyos/issues/761) blocks the [file comparison workflow](https://github.com/brianmayclone/anyos/issues/47). |

## Repeat the 7-Zip test

Use an existing anyOS build with KVM, QEMU, OVMF, LLVM tools and a native
`7zz` command. Extract the official 7-Zip Extra package outside the source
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

## Repeat the SumatraPDF test

Supply the extracted portable x64 executable and an existing anyOS build
with KVM, QEMU and OVMF.

```sh
python3 tests/compat/windows_pdf.py /path/to/SumatraPDF.exe
```

The [runner](../../tests/compat/windows_pdf.py) generates a two-page PDF,
starts WXE in a disposable guest and checks the desktop framebuffer for
a red marker. It sends End and waits for a blue marker to replace the red
one. The build directory retains both screenshots and the serial log.
