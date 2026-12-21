# Desktop applications in AVM guests

[AVM setup](../avm-control-center.md) · [Installation tests](https://github.com/brianmayclone/anyos/issues/1945) · [Guest application tests](https://github.com/brianmayclone/anyos/issues/1949)

These are 50 planned checks on installed operating systems. None of the
entries below establish compatibility with WXE or LXE. Start the guest from
its virtual disk with the installation ISO detached. Record the guest build,
AVM revision, app version, installation method and launch result for each
run. Use synthetic documents and local test services. Keep failures visible
and repeat the same task after a fix.

A dash means untested. Mark a task as passed only after verifying the output.
Note rendering, input and shutdown problems separately. Bundled tools can
pass a task without receiving credit for a separate installation.

## Windows Server 2022 Desktop Experience

| No. | Application | Task | Result |
|---:|---|---|---|
| 1 | Notepad | Save UTF-8 text and reopen it after reboot. | — |
| 2 | Paint | Draw a shape, save a PNG and inspect it after reopening. | — |
| 3 | File Explorer | Copy a folder, rename a file and verify its contents. | — |
| 4 | Task Manager | Launch an app and verify its process disappears on exit. | — |
| 5 | Character Map | Copy a non-ASCII character into a text editor. | — |
| 6 | On-Screen Keyboard | Type a sentence with the virtual keyboard. | — |
| 7 | Magnifier | Zoom in and restore the desktop without losing focus. | — |
| 8 | Event Viewer | Open a system event and copy its details. | — |
| 9 | Performance Monitor | Graph processor activity while opening another app. | — |
| 10 | Disk Management | Check the boot partition and the virtual disk capacity. | — |
| 11 | 7-Zip File Manager | Create and extract a ZIP and compare the files. | — |
| 12 | Notepad++ | Edit two tabs and reopen both saved documents. | — |
| 13 | SumatraPDF | Navigate and zoom a two-page PDF. | — |
| 14 | WinMerge | Compare text files and transfer a changed line. | — |
| 15 | KeePass | Reopen a synthetic database and verify an edited entry. | — |
| 16 | Greenshot | Capture a selected region and verify its size. | — |
| 17 | FreeCommander | Copy a directory between panes and compare contents. | — |
| 18 | Everything | Find a newly created test file by name. | — |
| 19 | VLC | Play a local audio/video clip and seek. | — |
| 20 | Audacity | Generate a tone and reopen the exported WAV. | — |
| 21 | Paint.NET | Composite two layers and verify the exported image. | — |
| 22 | PDFsam Basic | Split a PDF and verify the page counts. | — |
| 23 | FileZilla | Round-trip a file through a private test server. | — |
| 24 | WinSCP | Transfer a directory to a private fixture and compare files. | — |
| 25 | Firefox | Submit a local test form and verify the response. | — |

## Linux desktop

Use a documented distribution and desktop environment. An installer shell
alone does not qualify as a desktop boot.

| No. | Application | Task | Result |
|---:|---|---|---|
| 26 | Mousepad | Save Unicode text, close and reopen it. | — |
| 27 | Geany | Find and replace text across two files. | — |
| 28 | Gedit | Undo an edit and verify the saved result. | — |
| 29 | Kate | Split the view and edit two documents. | — |
| 30 | Xarchiver | Extract a TAR and compare the output. | — |
| 31 | File Roller | Create a ZIP and verify its contents. | — |
| 32 | Thunar | Copy a directory and verify a renamed file. | — |
| 33 | PCManFM | Browse two tabs and move a test file. | — |
| 34 | Evince | Navigate a marked PDF and return to page one. | — |
| 35 | Atril | Rotate a page and reset the view. | — |
| 36 | Okular | Search a PDF and jump to a match. | — |
| 37 | Eye of GNOME | Zoom and move between two images. | — |
| 38 | Ristretto | Change images using keyboard shortcuts. | — |
| 39 | Gwenview | Crop a copy and verify its dimensions. | — |
| 40 | GThumb | Resize and export an image. | — |
| 41 | Drawing | Draw and reopen a saved canvas. | — |
| 42 | Inkscape | Edit a shape and export to PNG. | — |
| 43 | Galculator | Calculate a known value and copy the result. | — |
| 44 | Xfce Terminal | Run a command in a second tab and copy the output. | — |
| 45 | Xfce Task Manager | Verify a process appears and exits. | — |
| 46 | Xfce Screenshooter | Capture the active window and inspect the file. | — |
| 47 | MPV | Seek in a local clip and check audio and video. | — |
| 48 | Audacious | Play and reorder a two-track playlist. | — |
| 49 | Transmission GTK | Open a local torrent paused and inspect its file list. | — |
| 50 | GNOME Mines | Reveal cells, set a flag and start a new board. | — |
