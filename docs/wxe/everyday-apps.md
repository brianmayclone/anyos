# Everyday Windows apps on anyOS

[Compatibility list](../app-compatibility.md) · [Test queue](https://github.com/brianmayclone/anyos/issues/1948)

These tests use Windows x64 applications in WXE on anyOS. A portable
application can demonstrate a working task without testing its installer.
The results below distinguish the two paths.

## Tested applications

| # | Application and version | Installation | Launch | Task and result | Visible limitations |
|---:|---|---|---|---|---|
| 1 | SumatraPDF 3.5.2 | Portable EXE | Yes | Passed 4 of 4 page checks in a two-page PDF using Page Down, Home and End. | Blank toolbar area. |
| 2 | 7-Zip 26.06 | EXE installed to `C:\7-Zip`. The MSI was rejected. | CLI, GUI worker and File Manager opened. | Installed `7z.exe` and `7zG.exe` each packed and extracted a 15-byte file. Both outputs matched exactly. | The File Manager client area stayed dark. The GUI worker was launched with arguments. |
| 3 | Notepad++ 8.9.9.1 | Portable ZIP, all 221 files matched, including bundled plug-ins. | Yes | Typed two lines, saved with Ctrl+S, closed with Ctrl+W and reopened with Ctrl+O. A separate reader verified all 15 bytes including both CRLF line endings. | Tab and text visible. Menu and toolbar missing. Plug-in operations untested. |

## Candidates awaiting this round

These are planned checks. Each application occupies one position regardless
of package format, edition or architecture. Versions and test results are
recorded above once the application has been exercised.

| # | Application | Planned task |
|---:|---|---|
| 4 | PuTTY | Open and adjust a local terminal profile. |
| 5 | VLC | Play a local video with audio and seek. |
| 6 | WinSCP | Browse a local directory in the file manager. |
| 7 | FileZilla | Open a local folder and filter its contents. |
| 8 | KeePass | Create and reopen a disposable database with fictitious entries. |
| 9 | Greenshot | Capture a region and save it as PNG. |
| 10 | IrfanView | Rotate a test image and export a copy. |
| 11 | WinMerge | Compare two files and transfer a change. |
| 12 | PeaZip | Create and extract an archive. |
| 13 | Bandizip | Inspect and test a sample ZIP. |
| 14 | jq | Transform a JSON document and check the result. |
| 15 | Everything | Search an explicitly indexed test directory. |
| 16 | Double Commander | Copy a file between two panes. |
| 17 | FreeCommander | Rename a local text document. |
| 18 | Total Commander | Compare a pair of sample files. |
| 19 | Q-Dir | Navigate separate folders in adjacent panels. |
| 20 | FreeFileSync | Preview changes between two test directories. |
| 21 | Notepad2 | Edit and reopen a UTF-8 document. |
| 22 | CMake | Configure a minimal project and generate a build file. |
| 23 | AkelPad | Open a document and edit two lines. |
| 24 | Geany | Open a source file and use syntax highlighting. |
| 25 | Vim | Save a document in the Windows editor. |
| 26 | Emacs | Create a text file and reopen it. |
| 27 | Zim | Create a notebook and follow a link. |
| 28 | AbiWord | Edit and save a formatted document. |
| 29 | FocusWriter | Save and reopen a document. |
| 30 | PDF-XChange Editor | Open a PDF and zoom into a page. |
| 31 | Foxit PDF Reader | Jump to a page and search text. |
| 32 | MuPDF | Display a PDF and switch pages. |
| 33 | XnView MP | Browse a test folder and resize an image. |
| 34 | FastStone Image Viewer | Crop an image and save a copy. |
| 35 | JPEGView | Open images and step to the next file. |
| 36 | Paint.NET | Draw a shape and save a PNG. |
| 37 | Pinta | Draw a line and export an image. |
| 38 | ShareX | Save a local screenshot with uploads disabled. |
| 39 | Audacity | Generate a tone and export a WAV. |
| 40 | foobar2000 | Play a local audio file and pause. |
| 41 | AIMP | Open a playlist and seek in a track. |
| 42 | Media Player Classic Home Cinema | Play a video and toggle fullscreen. |
| 43 | mpv | Open a video and pause playback. |
| 44 | HandBrake | Transcode a short video. |
| 45 | Graphviz | Render a local graph to SVG. |
| 46 | DB Browser for SQLite | Create a table and reopen the database. |
| 47 | SQLite CLI | Insert and query rows in a local database. |
| 48 | HxD | Edit one byte in a scratch file. |
| 49 | ExifTool | Read the dimensions and metadata of a local image. |
| 50 | WinDirStat | Scan a test folder and inspect its treemap. |

## Reproducing the checks

Use a private overlay of the shared x86-64 UEFI image. This round used
`56a54035ddea` with four virtual CPUs, 6 GiB RAM and a 1024 × 768 display.
The source disk remains read-only. The applications are supplied separately.
The Notepad++ and 7-Zip setup tests additionally used the kernel from
`72a539dfd`. The 7-Zip setup test used WXE from `8a0c78ea4`.

- [PDF navigation](../../tests/compat/windows_pdf.py) checks the initial
  page and each subsequent keyboard action against red and blue page markers.
- [Archive round trip](../../tests/compat/windows_archive.py) with
  `--default-threads` checks the Unicode path `Grüße Welt.txt` and the seven
  UTF-8 bytes of its contents with an independent Win64 reader.

See the [portable app test guide](portable-apps.md) for prerequisites.
