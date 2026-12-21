# Choosing desktop apps to test

[Compatibility results](app-compatibility.md) · [Linux test queue](https://github.com/brianmayclone/anyos/issues/1947) · [Windows test queue](https://github.com/brianmayclone/anyos/issues/1948)

This round focuses on small and medium desktop programs people use to edit
files, read documents and manage archives. We prioritize common packages and
gaps in our test coverage. Office suites and large games have separate tests.

## Test scope

The [LXE](lxe/everyday-apps.md) and [WXE](wxe/everyday-apps.md) lists each cover 50 applications. Count each program once
per team, even when comparing several versions or installation methods.
The [AVM guest checks](avm/everyday-apps.md) cover 25 Windows and 25 Linux
applications after booting from virtual disk. Report those separately from
the two compatibility layers. An app tested on several platforms contributes
one result per environment.

## How we chose the first candidates

These figures are a snapshot from 21 December 2026. A place in this list
means the app is a candidate. Only the [results table](app-compatibility.md)
records what actually worked on anyOS.

The [Debian Popularity Contest](https://popcon.debian.org/) reports
voluntary submissions. We used the [vote column](https://popcon.debian.org/by_vote)
to identify packages used regularly on participating systems. For VLC the
executable package is more informative than the metapackage.

| Debian package | Regular use reports |
|---|---:|
| evince | 23,003 |
| file-roller | 20,061 |
| vlc-bin | 14,814 |
| mousepad | 5,336 |
| xarchiver | 4,583 |
| ristretto | 3,747 |
| filezilla | 2,092 |
| geany | 2,033 |

The [Chocolatey package directory](https://community.chocolatey.org/packages)
reports cumulative downloads. One machine may download several updates.
We count one package per program and keep wrapper packages separate from
their installer dependencies. These counts cannot establish Windows market
share or be compared directly with Debian votes.

| Windows package | Downloads, rounded |
|---|---:|
| notepadplusplus.install | 48.4 million |
| 7zip.install | 45.9 million |
| vlc | 22.6 million |
| putty.install | 6.9 million |
| filezilla | 6.4 million |
| winscp.install | 5.6 million |
| keepass | 4.2 million |
| sumatrapdf.install | 3.0 million |

## What counts as a working app

Record the build, package version, installation route and first visible
window. Check input, dialogs, missing icons, text rendering and clean exit.
For each app, test a task that produces a verifiable result.

- **Editor** — save a file with non-ASCII text, close the app and reopen the file.
- **Archiver** — create and extract an archive, then compare the contents byte for byte.
- **Viewer** — open a known document, change pages or zoom and verify the displayed content.
- **Media player** — verify moving video, audible playback and seeking.

Record a portable build separately when the installer has not been tested.
A successful command-line check does not verify the graphical application.
