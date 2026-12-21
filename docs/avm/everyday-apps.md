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

The first run used the German Standard Evaluation desktop, build
10.0.20348.587. Setup ran in AVM `84041273f` on anyOS `56a54035ddea` with
one virtual CPU, 2 GiB RAM and a 64 GiB system disk. After a normal Windows
shutdown, the AVM **Eject ISO and start from disk** action booted to the
sign-in screen. The checks below used the same disk with no installer
mounted and the guest shortcut menu from `53a349895`. Versions refer to the
bundled executable or Microsoft Management Console (MMC) host.

| No. | Application | Task | Result |
|---:|---|---|---|
| 1 | Notepad | Save UTF-8 text and reopen it after reboot. | Passed · Notepad 10.0.20348.1 reopened the saved UTF-8 document after a Windows restart. Both lines, including Öäüß, were intact. SHA-256 matched before and after the reboot. |
| 2 | Paint | Draw a shape, save a PNG and inspect it after reopening. | Passed · Paint 10.0.20348.1 saved a 614 × 460 PNG. After clearing and reopening, the drawn region matched pixel for pixel. Relative mouse drift affected the stroke. |
| 3 | File Explorer | Copy a folder, rename a file and verify its contents. | Passed · Explorer 10.0.20348.1 copied a test directory, renamed its UTF-8 file and opened it with both lines intact. |
| 4 | Task Manager | Launch an app and verify its process disappears on exit. | Passed · Task Manager 10.0.20348.1 showed Notepad and removed it after Alt+F4. |
| 5 | Character Map | Copy a non-ASCII character into a text editor. | Passed · Character Map 5.2.3668.0 copied U+00A6 (¦) into Notepad. |
| 6 | On-Screen Keyboard | Type a sentence with the virtual keyboard. | Passed with adjustment · On-Screen Keyboard 10.0.20348.1 typed “es ist gut.” into Notepad after disabling enhanced pointer precision in Windows. |
| 7 | Magnifier | Zoom in and restore the desktop without losing focus. | Passed · Magnifier 10.0.20348.1 enlarged the editor to 200% and returned to 100%. The editor accepted further keystrokes. |
| 8 | Event Viewer | Open a system event and copy its details. | Passed · MMC 10.0.20348.1 opened System event 7036. The copy action transferred both details and XML to Notepad. The event list briefly stopped responding during startup. |
| 9 | Performance Monitor | Graph processor activity while opening another app. | Passed with warning · Performance Monitor 10.00 graphed CPU load through Paint launch. Its separate network counter was unavailable. |
| 10 | Disk Management | Check the boot partition and the virtual disk capacity. | Passed · MMC 10.0.20348.1 showed a 64 GiB disk, 100 MiB system partition, 63.34 GiB C: and 572 MiB recovery partition. The DVD drive was empty. |
| 11 | 7-Zip File Manager | Create and extract a ZIP and compare the files. | Passed · 7-Zip 26.06 x64 installed from the EXE. Its file manager created and extracted a ZIP. All seven files matched the original SHA-256 values. |
| 12 | Notepad++ | Edit two tabs and reopen both saved documents. | Passed · Notepad++ 8.9.9.1 portable saved two edited UTF-8 tabs. Both documents reopened with their individual edits after closing the editor. |
| 13 | SumatraPDF | Navigate and zoom a two-page PDF. | Passed · SumatraPDF 3.5.2 portable displayed both marked pages and zoomed in on the second. |
| 14 | WinMerge | Compare text files and transfer a changed line. | Passed · WinMerge 2.16.60.2 portable transferred the changed lines to the second file. Both saved documents then had identical SHA-256 values. |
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
