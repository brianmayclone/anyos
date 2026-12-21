# Everyday Windows apps on anyOS

[Compatibility list](../app-compatibility.md) · [Test queue](https://github.com/brianmayclone/anyos/issues/1948)

These tests use Windows x64 applications in WXE on anyOS. A portable
application can demonstrate a working task without testing its installer.
The results below distinguish the two paths.

| Application | Package and installation | What worked | Remaining issues |
|---|---|---|---|
| SumatraPDF 3.5.2 | Portable EXE. Installer untested. | Displayed both pages of a generated PDF. Page Down, Home and End reached the expected pages, with 4 of 4 color checks passing. | The toolbar area was blank. |
| 7-Zip Extra 26.06 | Portable console build. No installer required. | Extracted a fixture, packed it again with default threading, tested and extracted the new archive. All four commands and a separate reader exited successfully. | This test covers the console application only. |
| Notepad++ 8.9.9.1 | Portable x64 ZIP. All 221 files matched the distribution, including the bundled plug-ins. | Typed two lines, saved with Ctrl+S, closed with Ctrl+W and reopened with Ctrl+O. A separate reader verified all 15 bytes and both CRLF line endings. | The document tab and text were visible, but the menu and toolbar were missing. Plug-in operations remain untested. |

## Reproducing the checks

Use a private overlay of the shared x86-64 UEFI image. This round used
`56a54035ddea` with four virtual CPUs, 6 GiB RAM and a 1024 × 768 display.
The source disk remains read-only. The applications are supplied separately.
The Notepad++ test additionally used the kernel from `72a539dfd`.

- [PDF navigation](../../tests/compat/windows_pdf.py) checks the initial
  page and each subsequent keyboard action against red and blue page markers.
- [Archive round trip](../../tests/compat/windows_archive.py) with
  `--default-threads` checks the Unicode path `Grüße Welt.txt` and the seven
  UTF-8 bytes of its contents with an independent Win64 reader.

See the [portable app test guide](portable-apps.md) for prerequisites.
