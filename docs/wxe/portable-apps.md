# Portable Windows applications on WXE

These x64 tests run inside offline anyOS guests. The project tracks the
[application workflows](https://github.com/brianmayclone/anyos/issues/736)
separately from individual Windows API fixes.

| Application | Verified behavior | Remaining work |
| --- | --- | --- |
| [7-Zip Extra 26.06](https://www.7-zip.org/download.html) | The console program lists codecs and completes an LZMA2 archive round trip with [default threading](https://github.com/brianmayclone/anyos/issues/747) and `-mmt1`. A separate program verifies the Unicode filename and every byte. | The graphical file manager requires a separate test. |
| [SumatraPDF 3.6.1](https://www.sumatrapdfreader.org/download-free-pdf-viewer) | Startup passes the shell path helpers. | A missing [GDI+ compositing quality API](https://github.com/brianmayclone/anyos/issues/742) stops the viewer before a page appears. |
| [Notepad++ 8.9.9.1](https://github.com/notepad-plus-plus/notepad-plus-plus/releases) | The complete portable folder on drive C creates `langs.xml` and reaches window initialization. | [Tab control creation](https://github.com/brianmayclone/anyos/issues/746) fails during `WM_CREATE`. |
| [WinMerge 2.16.60.2](https://winmerge.org/downloads/) | Startup passes local memory reallocation. | A [C++ exception](https://github.com/brianmayclone/anyos/issues/47) ends the process before the comparison window opens. |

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
