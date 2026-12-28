# App compatibility on anyOS

[Back to anyOS](../README.md) · [Linux](#linux-apps) · [Developer tools](#developer-and-container-tools) · [Windows](#windows-apps) · [Android](#android-apps) · [macOS](#macos-apps) · [Report a result](#updating-this-page)

**685 app and platform combinations** · 234 Linux · 83 Windows · 332 Android · 36 macOS

Reviewed 28 December 2026 on x86-64 development builds. See [native anyOS apps](applications.md) for software that ships with the desktop.

Find the **edition** you want to run. The same application can have very different results on Linux and Windows. Each row describes the task tested in an anyOS guest. Some tests used a newer driver or runtime than the latest release. **The [Android](#android-apps) results do not apply to published versions.**

| Mark | Installable | Usable |
|:---:|---|---|
| **✓** | The package or installer put the app in place on anyOS. | The task in the last column worked. Other features may be missing. |
| **✗** | Setup hit a confirmed blocker. | A known failure prevented the task. |
| **?** | Unverified, bundled, portable or supplied as an extracted directory. | Only startup was checked, or the result is still inconclusive. |

A portable program can earn **? / ✓**. A working installer can earn **✓ / ✗**. Links lead to test procedures, results or open issues. The [Store catalog](../apps/store/catalog.tsv) describes availability separately. You may need to supply an installer, license or additional runtime.

A [regression run](lxe/everyday-apps.md#regression-run) on 22 December 2026 opened 67 Linux applications again.

The [Linux](lxe/everyday-apps.md) and [Windows](wxe/everyday-apps.md) test records include launch results and remaining UI issues. [Applications inside AVM](avm/everyday-apps.md) run under a guest OS and are counted separately, like the [guest systems](avm/guests.md) themselves.

## Linux apps

**LXE · Release candidate** · [Set up Linux](lxe/README.md#setting-up-lxe) · [App Store](app-store.md#installing-software)

| Software | Platform | Installable | Usable | What worked or stopped the test |
|---|---|:---:|:---:|---|
| [0 A.D. 28](https://github.com/brianmayclone/anyos/issues/1185) | Linux · LXE | ? | ✓ | Played [Acropolis Bay](../assets/screenshots/anyos-0ad-lxe.png) and moved a worker with VirGL. [Edge artifacts](https://github.com/brianmayclone/anyos/issues/1327) were reported. |
| [AirSim Blocks 1.8.1](lxe/vulkan.md#airsim-blocks-on-lxe) | Linux · LXE | ? | ✓ | Switched drone cameras in UE4. The optional Venus driver reached 48 FPS at 800×600 without audio. |
| [Ardour 7.3.0](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Imported a WAV file, played it without a gap and saved the session. Choose PulseAudio in its audio setup. Without the change of 28 December 2026 for installed systems it found no sound device. |
| [Arduino 1.8.19](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ? | Opened with readable text after a [fix for patterned fills](https://github.com/brianmayclone/anyos/issues/1991). No sketch was built and no board connected. |
| [Ark 22.12.3](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Opened a TAR.GZ archive and extracted it into a folder. |
| [Atril 1.26.0-2+deb12u4](https://github.com/brianmayclone/anyos/issues/1947) | Linux · LXE | ✓ | ✓ | Displayed a two-page PDF and navigated to the second page. The page counter and color marker matched. |
| [Audacious 4.2](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Opened an OGG file. It played on time after the fix for sound. The sound itself was not heard. |
| [Audacity](../tests/compat/audacity.py) | Linux · LXE | ✓ | ✓ | Played, cut and exported PCM WAV. [Recording](lxe/cli.md#audacity) remains unverified. The helper that checks plug-ins crashes while it ends, as it does on Linux. |
| [Battle for Wesnoth 1.16.9](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Started the tutorial and chose a hero. Up to 0.5.6915 it is missing from the applications. Start it with `lxe gui --user wesnoth-1.16`. |
| [Blender 3.4.1](../tests/compat/blender.py) | Linux · LXE | ✓ | ✓ | Edited a scene and rendered it with Cycles on the CPU. Saved and reopened a scaled cube using [VirGL](https://github.com/brianmayclone/anyos/issues/1995). |
| [Brasero 3.12.3](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ? | Opened its window and closed without a crash. No task was tested. |
| [Caja 1.26.1-1+deb12u1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Renamed a file in place and preserved the extension. |
| [calibre 6.13.0](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ? | Opened its first-run assistant and ended normally after it was closed. No task was tested. |
| [Celluloid 0.20](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✗ | Opened its window, then crashed. mpv must draw into the window of another program, and the [display server of LXE](https://github.com/brianmayclone/anyos/issues/1991) cannot do that yet. The same package runs on Debian. |
| [ChatGPT](https://github.com/brianmayclone/anyos/issues/20) | Linux · LXE | ✓ | ? | Version 26.1212.42035 installed under a standard account and showed its sign-in page. Account access and chat untested. |
| [CherryTree 0.99.48](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Created a page with text, saved it as SQLite file and opened it again. |
| [Chromium 150.0.7871.100](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ? | Opened its start page within ten seconds. No website was tested. |
| [Claude Code](lxe/vendor-desktops.md#claude-code) | Linux · LXE | ✓ | ✓ | Version 2.1.352 installed from the App Store and opened its sign-in menu, also after a restart. Version 2.1.357 from Anthropic's installer was signed in and answered questions in the Terminal. On a real notebook over Wi-Fi it could not reach Anthropic. Fixes for [large packets](https://github.com/brianmayclone/anyos/issues/2278) and [IPv6 addresses](https://github.com/brianmayclone/anyos/issues/2284) are not confirmed there yet. Work on projects untested. |
| [Claude Desktop 19.28495.1](lxe/vendor-desktops.md#compatibility) | Linux · LXE | ✓ | ✓ | Installed from the App Store, signed in with an email code and answered a chat question. The sign-in was kept after closing and reopening the app. A question from the app [hid behind its window](https://github.com/brianmayclone/anyos/issues/2257), which has been changed since but not repeated with Claude. The app warns about the [missing keyring](https://github.com/brianmayclone/anyos/issues/2258). Local code sessions, voice and extensions untested. Goes on in the menu bar after its window has closed, and a notification says so. A click on the icon opens it again. A right click on it shows the menu of the app, and Quit ends the app completely. |
| [Claws Mail 4.1.1](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ? | Opened its window and closed without a crash. No task was tested. |
| [Clementine 1.4.0](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ? | Opened its window. Closing it leaves the player running in the menu bar. No music was played. |
| [Code::Blocks 20.03](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ? | Opened and ended after its dialogs were closed. No task was tested. |
| [CuteCom 0.51.0](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ? | Opened its window and closed without a crash. No task was tested. |
| [darktable 4.2.1](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Opened a photo, made it black and white and exported it as JPEG. Raw files of cameras are untested. |
| [DaVinci Resolve Free 21.2.2](lxe/grid.md#davinci-resolve-free) | Linux · LXE | ✓ | ✗ | Created a persistent timeline in the [editor](../assets/screenshots/anyos-resolve-editor.png) with shared graphics and Grid. [First-frame rendering failed](https://github.com/brianmayclone/anyos/issues/596). Playback and export are open. |
| [DB Browser for SQLite](lxe/README.md#desktop-applications) | Linux · LXE | ✓ | ✓ | Imported CSV, ran SQL, reopened a committed row and checked database integrity. |
| [Dia 0.97.3](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Drew a flowchart with text and saved it. |
| [Diffuse 0.7.7-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Highlighted the first difference in two panes with python3-distutils installed. |
| [digiKam 7.9.0](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ? | Opened its setup dialog at the first start. Photo management was not tested. |
| [Disk Usage Analyzer 43.0](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Measured the home folder and showed it as a chart. |
| [Dolphin 22.12.3](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Opened pictures and created a folder over the menu. The key F10 for a new folder did nothing, and most files have no icon. |
| [DOSBox 0.74](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ? | Opened its window and closed without a crash. No task was tested. |
| [EasyTAG 2.4.3](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ? | Opened its window and closed without a crash. No task was tested. |
| [Emacs 28.2](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Wrote a Lisp file and saved it. |
| [Engrampa 1.26.0-1+deb12u2](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Extracted a TAR file. The document hash matched. |
| [Evince 43.1-2+deb12u1](https://github.com/brianmayclone/anyos/issues/1947) | Linux · LXE | ✓ | ✓ | Navigated to page two of a PDF and back. The rendered color markers matched both pages. |
| [Evolution 3.46.4](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ? | Opened its setup assistant. No mail account was tested. |
| [Eye of GNOME 43.2-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Switched images with the arrow keys and returned to the original. The updated launcher exited cleanly. |
| [Falkon 22.12.1](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ? | Opened its window and closed without a crash. No task was tested. |
| [FeatherPad 1.3.5-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Typed, saved and reopened a new document. The shell confirmed the contents. |
| [feh](../tests/compat/linux_gui.md) | Linux · LXE | ✓ | ✓ | Viewed images and navigated with the keyboard. |
| [File Roller 43.0-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Extracted four TAR members and checked sizes and three hashes. The Dock showed a placeholder icon. |
| [FileZilla 3.63.0-1+deb12u3](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Reopened an FTP profile with password storage disabled. No server connection was tested. |
| [Firefox ESR](../assets/screenshots/anyos-firefox-lxe.png) | Linux · LXE | ✓ | ✓ | Loaded a local page and accepted keyboard input. Firefox reported reduced protection. |
| [FlightGear 2020.3.16](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✗ | Installs, shows its launcher and the Cessna 172P with sound. Without a graphics card it only reaches a few frames per second, too slow to fly. Not tested with a card. |
| [FreeCAD 0.20.2](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Opened an STL part from OpenSCAD, turned the 3D view and saved the document, without a graphics card. Designing a part was not tested. |
| [Fritzing 0.9.6](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Placed a resistor on the breadboard and saved the sketch. |
| [galculator 2.1.4-1.2](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Calculated 7 × 6 and displayed 42. |
| [GCompris 3.1](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ? | Opened its window and closed without a crash. No task was tested. |
| [Geany 1.38-1+b1](https://github.com/brianmayclone/anyos/issues/1947) | Linux · LXE | ✓ | ✓ | Opened a file from Mousepad, added a second line and saved. Both lines were verified in Mousepad and on disk. |
| [gedit 44.2-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Saved and reopened UTF-8 text. The updated X11 display accepted Bell requests and the editor exited cleanly. |
| [Geeqie 1:2.0.1-8+b1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Browsed copies in the temporary directory. Originals under `/opt` showed broken-image symbols. |
| [GHex 43.1-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Changed the first byte from 0x73 to 0x53 using [XInput2](https://github.com/brianmayclone/anyos/issues/1961), saved and reopened the file. |
| [GIMP 2.10](lxe/cli.md#gimp) | Linux · LXE | ✓ | ✓ | [Opened an image](../assets/screenshots/anyos-gimp-lxe.png). Editing and export remain unverified. One installation through the App Store [failed](https://github.com/brianmayclone/anyos/issues/2194). The setup step passed when repeated, and a later installation from the App Store on an NVMe disk passed. A copied picture could still be pasted as a new image after changing to another window. |
| [GNOME 2048 3.38.2-3](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Combined two tiles and scored four points. The full board fit above the Dock at 1024 × 768. |
| [GNOME Calculator 43.0.1](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Calculated a formula with brackets that was typed on the keyboard. |
| [GNOME Character Map 1:15.0.2-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Found U+20AC and displayed €. Some currency glyphs were missing. |
| [GNOME Chess 43.1](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Moved a pawn with the mouse, and the computer answered. A whole game was not played. |
| [GNOME Mines 1:40.1-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Revealed numbered squares and started the timer on an 8 × 8 board. |
| [GNOME Sudoku 1:43.1-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Entered 7 and saw a duplicate highlighted. The board fit above the Dock at 1024 × 768. |
| [GNOME System Monitor 42.0](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✗ | Lists the running Linux programs. Opening Resources crashed it in three of three tries. |
| [GNOME Builder 43.6](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Created a command line project with Git, built it with Meson and ran it. `git`, `meson` and a compiler have to be installed as well. Its lists open with a black edge. |
| [GNOME Text Editor 43.2](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Opened a text file, accepted umlauts from the keyboard and saved a new file. It needs `gsettings-desktop-schemas`, which LXE adds for GTK programs. |
| [GNOME Web 43.1](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Loaded a page with a script and a style sheet inside its own sandbox. The very first start took about a minute until the page appeared. |
| [GNU Octave 7.3.0](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Calculated and drew a sine curve. Drawing needs the package `fonts-freefont-otf`. |
| [GnuCash 4.13](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Created a book with the usual accounts, posted a salary and saved it. |
| [Godot 3.2.3](https://github.com/brianmayclone/anyos/issues/1986) | Linux · LXE | ✓ | ✓ | Installed the Debian package, opened a 3D project and ran a lit cube with F5 over AMD VirGL. A later installation from the App Store on an NVMe disk opened as well. Audio, debugger and text color issues remain. |
| [Google Chrome 159](../tests/compat/linux_chrome.py) | Linux · LXE | ✓ | ✓ | Local navigation and [WebGL 2 via VirGL](../assets/screenshots/anyos-chrome-webgl2.png) passed. [Linux sandbox support is incomplete](lxe/README.md). |
| [GPicView 0.2.5-3+b2](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Switched between two images and back. The expected colors matched. |
| [gThumb 3:3.12.2-3+b1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Clicked both thumbnails and returned to the first image. |
| [GVim 9.0.1378](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Wrote a text and saved it. |
| [Gwenview 22.12.3](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Opened a PNG, rotated it and saved it. |
| [HandBrake 1.6.1](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ? | Opened its window and closed without a crash. No task was tested. |
| [Hedgewars 1.0.2](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Walked through the first steps of the movement training with music and sound, without a graphics card. Matches and network play were not tested. |
| [HexChat 2.16.1](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ? | Opened its window and closed without a crash. No task was tested. |
| [HomeBank 5.6.2](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Opened the example book with its chart, posted a transaction and saved the book under a new name. |
| [Hydrogen 1.2.0](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ? | Opened its window. A message with two buttons does not close with Alt+F4. No task was tested. |
| [IDLE 3.11.2](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Ran Python commands and drew a circle with turtle. |
| [Inkscape](lxe/README.md#desktop-applications) | Linux · LXE | ✓ | ✓ | Moved a rectangle, saved SVG and verified exported PNG pixels. |
| [jEdit 5.5.0](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Wrote a text and saved it. Its icon in the menu bar is an empty white square. |
| [Kate 22.12.3](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Wrote a C file with highlighting, saved it and opened it again. Accepted umlauts and € from the keyboard. Up to 0.5.6915 its dialogs begin in `/`, where nothing can be saved. Choose your home folder there. |
| [KCalc 4:22.12.3-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Calculated 7 × 6. The keypad multiply key was ignored. |
| [Kdenlive](lxe/README.md#desktop-applications) | Linux · LXE | ✓ | ✓ | Drag clips onto the timeline for [full-length H.264/AAC export](https://github.com/brianmayclone/anyos/issues/773). [Quitting after export](https://github.com/brianmayclone/anyos/issues/774) returns to the shell. |
| [KDevelop 22.12.2](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Created a C project from a template, built it with CMake and ran it. `cmake` and `build-essential` have to be installed as well. In versions up to 0.5.6915 its menus only open with the keyboard. |
| [KeePassXC 2.7.4](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Created a database, added an entry and saved. After a new start the password opened it again. Browser connection and security keys are untested. |
| [KiCad](lxe/README.md#desktop-applications) | Linux · LXE | ✓ | ✓ | Saved a two-pad PCB and rotated it in 3D. |
| [KolourPaint 22.12.3](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Drew with pen and rectangle and saved a PNG, which Gwenview opened. |
| [Konsole 22.12.3](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Ran several commands in the shell. |
| [Krita 5.1.5](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Drew on a two-layer image, saved a KRA and reopened it. |
| [KStars 3.6.2](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Showed the sky, searched for Jupiter and centred it. Telescopes were not tested. |
| [LibreCAD 2.2.0](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Drew a rectangle and a circle, saved the drawing as DXF and opened it again. |
| [LibreOffice Calc](https://github.com/brianmayclone/anyos/issues/931) | Linux · LXE | ✓ | ✓ | Saved and reopened [formulas in ODS and XLSX](../tests/compat/libreoffice.py). Macros remain untested. |
| [LibreOffice Draw 7.4.7](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Drew shapes with text and saved an ODG file. |
| [LibreOffice Impress 7.4.7](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✗ | Created slides from a template and saved them. Starting the slide show with F5 crashes the program. |
| [LibreOffice Writer](../tests/compat/libreoffice.py) | Linux · LXE | ✓ | ✓ | Saved and reopened an ODT document. Copied text arrived in the Terminal. After Writer was closed and opened again, it was pasted with its bold part. Copied and pasted within one document, the bold part became normal text, also without the shared clipboard. |
| [LMMS 1.2.2](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Opened a demo song and played it at the right speed. The sound was not heard. |
| [LXImage-Qt 1.2.0-2](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | After a fresh installation the toolbar icons appeared. Switched images by mouse and keyboard. |
| [LXTerminal 0.4.0-2](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Ran `echo 42`, returned to the prompt and exited cleanly. |
| [LyX 2.3.7](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✗ | Text and formulas can be written and saved. LaTeX is not installed with it, so there is no PDF, and a warning about this returns. It crashed once when it was closed while this warning was open. |
| [Marble 22.12.3](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Zoomed and turned the atlas. |
| [MATE Calculator 1.26.0-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Calculated 7 × 6 and displayed 42. |
| [MATE Terminal 1.26.0-2](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Displayed 42 and a new prompt. Exit codes matched Debian Linux, 255 in factory mode and 0 with `--disable-factory`. |
| [Meld 3.22.0-2](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Merged a changed line and saved a file with the expected hash. |
| [MeshLab 2020.09](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Opened an STL cube, turned it, refined it from 12 to 768 faces and saved it, without a graphics card. |
| [Microsoft Teams (Web)](../apps/store/catalog.tsv) | Linux · LXE | ✓ | ? | The Firefox shortcut opened the start page with sign-in. Account access and calls untested. |
| [Minecraft Launcher](lxe/minecraft.md) | Linux · LXE | ✓ | ? | Updated and reached sign-in. Gameplay remains unverified. |
| [Minetest 5.6.1](https://github.com/brianmayclone/anyos/issues/1986) | Linux · LXE | ✓ | ✓ | Entered a world and moved the camera with AMD VirGL. |
| [Mixxx 2.3.3](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Read a folder with music and played a track without a gap. A click on the play button of a deck stops again at once; the key D works. Controllers and recording were not tested. |
| [Mosaic Studio](../examples/compat/mosaic/) | Linux · LXE | ? | ✓ | Edited and saved a pixel-art scene in the sample app. |
| [Mousepad 0.5.10-2](https://github.com/brianmayclone/anyos/issues/1947) | Linux · LXE | ✓ | ✓ | Saved a text file, then reopened it after editing in Geany. The updated launcher returned success on exit. Pasted text that another Linux program had copied. |
| [mpv 0.35.1](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Played a 720p film of 20 seconds with Vulkan over the [graphics service](graphics-api.md#programs-with-windows) without a card. It dropped 20 of 600 pictures. Sound was off. |
| [MuPDF 1.21.1+ds2-1+deb12u1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Navigated a two-page PDF in both directions. |
| [MuseScore 3.2.3](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Wrote notes and saved them. Playback can only be started after the fix for sound, and whether it sounds right was not checked. |
| [MyPaint 2.0.1](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Painted with a brush and saved a PNG file. |
| [NEdit 1:5.7-3](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Edited text, saved and verified the reopened document. |
| [Neverball 1.6.0](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Started the first level, without a graphics card. |
| [OBS Studio 29.0.2](https://github.com/brianmayclone/anyos/issues/2365) | Linux · LXE | ✓ | ✓ | Installed from the App Store. Recorded scenes with a color, text, a picture, a video file and the screen to MKV and MP4, also with a change of the scene while recording. The microphone, the whole screen and the sound of other programs work, each after a question of anyOS. In 100 seconds of desktop audio one gap of 0.03 seconds was found, in 35 seconds three of up to 0.14 seconds; in another recording 0.7 seconds [were silent](https://github.com/brianmayclone/anyos/issues/2424). In a busy virtual machine without a graphics card 1 to 21 percent of the pictures came late with the screen in the scene, in an earlier test up to half of them. Recording a single window and cameras do not work yet. |
| [Okular 22.12.3](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Opened a PDF that Xournal++ had made and showed its page and thumbnail. Printing is untested. |
| [OpenSCAD 2021.01](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Rendered a part from a script, saved it and exported it as STL. |
| [OpenShot 2.6.1](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✗ | Imported a film. Dragging it to the timeline ended the program in two of two tries. |
| [OpenTTD 13.0](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Generated a world and laid rails. It needs the free graphics from `openttd-opengfx` or downloads them after a question. Sound is untested. |
| [PCManFM 1.3.2-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Renamed a file in the dialog and verified the result in Caja. |
| [Picard 2.8.5](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ? | Opened its window and closed without a crash. No task was tested. |
| [Pidgin 2.14.12](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ? | Opened its window and closed without a crash. No task was tested. |
| [Pingus 0.7.6](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Followed the story and started the first level. |
| [Pluma 1.26.0-1+deb12u1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Saved a writable copy with Save As and verified the reopened text. |
| [PrusaSlicer 2.5.0](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Opened an STL cube, sliced it and saved the G-code. Needs the package `locales-all`, which the App Store installs with it. Without it, the program ends at the start. |
| [PuTTY 0.78-2+deb12u2](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Saved and reloaded a local SSH profile. Network login was not tested. |
| [Qalculate! 4.5.1-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Calculated 7 × 6 after the window finished drawing. [Early input can crash the app](https://github.com/brianmayclone/anyos/issues/1952). |
| [qBittorrent 4.5.2](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ? | Opened its window and closed without a crash. No task was tested. |
| [QGIS 3.22.16](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ? | Opened its window and closed without a crash. No task was tested. |
| [qiv 2.3.3-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Switched between images using Space and Backspace. |
| [qpdfview 0.5.0+ds-2](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Navigated to the last PDF page and back with Ctrl+End and Ctrl+Home. |
| [Qt Creator 9.0.2](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ? | Opened its window and closed without a crash. No task was tested. |
| [QTerminal 1.2.0-2](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Ran `echo 42` and returned to the prompt. The Dock icon was a placeholder. |
| [RawTherapee 5.9](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Opened a JPEG, corrected its exposure and saved a new file. Raw files of cameras are untested. |
| [Remmina 1.4.29](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ? | Opened and accepted keys without a crash. Closing the window leaves the program running without a symbol in the menu bar. No remote connection was tested. |
| [Rhythmbox 3.4.6](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ? | Opened its window and closed without a crash. No task was tested. |
| [Ristretto 0.12.4-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Switched images in both directions. Installing Tumbler alongside the viewer restored thumbnails and removed both prompts. |
| [Rosegarden 22.12.1](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✗ | Starts and shows its editor. It needs a JACK sound server to play, which LXE does not have. |
| [rxvt-unicode 9.30-2+b4](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Ran `echo 42` in urxvt and returned to the prompt. |
| [Sakura 3.8.6-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Ran `echo 42`, returned to the prompt and exited cleanly. |
| [SciTE 5.3.3-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Saved four bytes and checked the reopened text. |
| [Scribus 1.5.8](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Created a page with a text frame and saved it. |
| [ScummVM 2.7.0](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ? | Opened its window and closed without a crash. No task was tested. |
| [secret-tool 0.20.5-3 (Debian 12)](../tests/compat/linux_secrets_guest.py) | Linux · LXE | ✓ | ✓ | In an anyOS 0.6.7900 VM, 8 of 21 keyring checks failed across three cold starts. With kernel 0.6.7901, all 21 passed. In a separate run, `/bin/sh` and `/bin/dash` stored distinct test values for the same account and server. Each read its own value after reboot and cleared an entry ([#2258](https://github.com/brianmayclone/anyos/issues/2258)). |
| [Shotcut 22.12.21](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Put a picture on the timeline, saved the project and exported it as MP4. |
| [Slack](../apps/store/catalog.tsv) | Linux · LXE | ✓ | ? | Installed and started from a standard account. Sign-in page verified. Account access untested. |
| [SolveSpace 3.1](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Drew a rectangle, made a solid from it and saved the sketch, without a graphics card. |
| [SpeedCrunch 0.12.0-6](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Calculated 7 × 6 and displayed 42. |
| [Spyder 5.4.2](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ? | Opened its window and closed without a crash. No task was tested. |
| [Steam](https://github.com/brianmayclone/anyos/issues/81) | Linux · LXE | ? | ✗ | Reached the animated loading screen. The helper timed out before sign-in. |
| [Stellarium 0.22.2](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Showed the sky and found Jupiter at about 18 frames per second without a graphics card. Up to 0.5.6915 it has no icon among the applications. Start it with `lxe gui stellarium`. |
| [Strawberry 1.0.14](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ? | Opened its window and closed without a crash. No task was tested. |
| [SuperTux 0.6.3](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Walked in the first level with music and effects, without a graphics card. A whole level was not played. |
| [SuperTuxKart 1.4](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Showed its menu and a race of four computer-driven karts with Vulkan over the [graphics service](graphics-api.md#programs-with-windows) without a card, at 103 and 112 FPS in 800×600. Nobody steered, and sound was off. |
| [sxiv 26-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Switched between images using N and P. |
| [TeXstudio 4.3.1](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ? | Opened its window. A message with two buttons does not close with Alt+F4. No task was tested. |
| [Thunar 4.18.4-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Renamed a file with F2 and verified the new name in PCManFM. |
| [Thunderbird](../assets/screenshots/anyos-thunderbird-lxe.png) | Linux · LXE | ✓ | ? | Account setup opened. Sending and receiving remain untested. |
| [Totem 43.0](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ? | Opened its window and closed without a crash. No task was tested. |
| [Transmission 3.00](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ? | Opened its window and closed without a crash. No task was tested. |
| [Tux Paint 0.9.28](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Drew a line and a shape and saved the picture. |
| [Viewnior 1.6-1+b3](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Switched between two images and back. The expected colors matched. |
| [Visual Studio Code 1.151.0](https://github.com/brianmayclone/anyos/issues/700) | Linux · LXE | ✓ | ✓ | Installed from Discover as a standard user, edited and reopened a Python file. [Extensions remain unverified](lxe/vendor-desktops.md). [Startup crashes](https://github.com/brianmayclone/anyos/issues/2194) on computers with 4 GB of memory are fixed. A later installation on an NVMe disk opened as well. |
| [VLC 3.0.23](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Played a local H.264 video with AAC sound; the recorded tone had the right pitch. The picture opens in a window of its own. In versions up to 0.5.6915 its menus only open with the keyboard. |
| [Warzone 2100 4.3.3](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Commanded six tanks in Fast Play with software rendering, [VirGL](https://github.com/brianmayclone/anyos/issues/1993) and Vulkan over the [graphics service](graphics-api.md) without a card. |
| [Wireshark 4.0.17](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ? | Opened its window and closed without a crash. No task was tested. |
| [wxMaxima 22.12.0](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✗ | Opens and accepts formulas, but never answers. Maxima needs a system call that LXE does not have yet. |
| [Xarchiver 0.5.4.20-2](https://github.com/brianmayclone/anyos/issues/1947) | Linux · LXE | ✓ | ✓ | Opened a TAR file and extracted text via Ctrl+E. The extracted file matched the original and the host reference byte for byte. |
| xclock (x11-apps 7.7+9) | Linux · LXE | ✓ | ✓ | Installed in an anyOS 0.5.7397 VM. The stock X11 server rejected `ListFontsWithInfo`. With the 0.5.7796 LXE build, analog hands and digital time advanced with `-update 1`. Both clocks also advanced with LXE 0.6.8023 in an anyOS 0.6.7900 VM. Xt still warned about missing character sets. |
| [Xfce Terminal 1.0.4-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Ran `echo 42`, returned to the prompt and exited cleanly. |
| [Xfe 1.45-2](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Renamed the only file with F2 and checked the directory from the shell. |
| [xloadimage](../tests/compat/linux_gui.md) | Linux · LXE | ✓ | ✓ | Displayed an image through X11. |
| xlsfonts (x11-utils 7.7+5) | Linux · LXE | ✓ | ✓ | Installed in an anyOS 0.5.7397 VM. The stock X11 server rejected `-l -fn fixed`. With the 0.5.7796 LXE build, the command listed the metrics of the fixed font and returned 0. It also succeeded with LXE 0.6.8023 in an anyOS 0.6.7900 VM. |
| [Xonotic 0.8.6](https://github.com/brianmayclone/anyos/issues/1986) | Linux · LXE | ? | ✓ | Joined Stormkeep with three bots and moved using AMD VirGL. Audio disabled. |
| [Xournal++ 1.1.3](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Drew with the pen, saved the note and exported it as PDF. |
| [Xpdf 3.04+git20220601-1+b2](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Changed PDF pages with Page Down and Page Up, then exited cleanly. |
| [xterm 379-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | In an anyOS 0.5.7397 VM with LXE built from 0.5.7796, [Ctrl+left-click](https://github.com/brianmayclone/anyos/issues/2461) opened the menu and `echo 42` still worked afterwards. The same menu and command worked with LXE 0.6.8023 in an anyOS 0.6.7900 VM in both themes at 100%, 150% and 200%. Xt warned about missing Helvetica and used the fixed font. The Dock icon was a placeholder. |
| [XZoom 0.3](lxe/everyday-apps.md) | Linux · LXE | ✓ | ? | Installed from the App Store, opened and removed again. Its window stays black until screen recording is allowed. Magnifying was not checked. |
| [Zathura 0.5.2-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Navigated a two-page PDF with Shift+G and gg. |
| [Zim 0.75.1](lxe/everyday-apps.md#start-check-with-more-applications) | Linux · LXE | ✓ | ✓ | Created a notebook, wrote a page and found it again after a new start. |

### Developer and container tools

For the native anyOS Rust compiler, see the [acargo test with itoa 1.0.19](crustc/crust-ccargo-api.md#itoa-1019-on-anyos) and [primitive method checks](crustc/crust-ccargo-api.md#primitive-method-checks-on-anyos).

The native anyOS `node` 0.1.0 was tested with Express 5.3.0 in an anyOS 0.5.7397 x86-64 VM.
Before [#2485](https://github.com/brianmayclone/anyos/issues/2485), npm installed Express but
`require("express")` returned an object that could not be called. With the updated runtime,
separate runs using a literal name and a name built from a variable both called `express()`.
A further run registered a GET route for `/foo`. The test did not send an HTTP request or
run on physical hardware.

| Software | Platform | Installable | Usable | What worked or stopped the test |
|---|---|:---:|:---:|---|
| [Android Emulator 37.3.10](lxe/android-studio.md#build-and-run) | Linux · LXE | ✓ | ✓ | Installed by Android Studio. Android 17 started on an AMD processor, and an app was installed and opened. The start is slow, one start ended with an [unexplained kernel panic of the device](https://github.com/brianmayclone/anyos/issues/1968). On Intel processors it is untested. There a virtual device takes all of its memory at once, not step by step. |
| [Android Studio Rabbit 3 2026.2.3 Patch 1](lxe/android-studio.md) | Linux · LXE | ? | ✓ | Set up the SDK, created a project, built an APK and ran the app on a virtual device. **Run** needs 16 GiB of memory. With 10 GiB Android starts, but installing the app fails. |
| [Android SDK Platform 34 and Build Tools 36.0.0](anycode-roadmap.md) | Linux · LXE | ✓ | ✓ | Built a small Android app in Java from anyOS Studio with Android Gradle Plugin 9.5.3 and ran its unit test. The app was not started. |
| [Apache Maven 3.9.16](anycode-roadmap.md) | Linux · LXE | ✓ | ✓ | Built Java projects and ran their tests from anyOS Studio. It loaded its parts from the internet. |
| [Bubblewrap 0.8.0-2+deb12u1 (Debian 12)](https://github.com/brianmayclone/anyos/issues/2481) | Linux · LXE | ? | ✓ | In an anyOS 0.6.7900 VM, a regular user hit `EBUSY` with `--tmpfs /`. With kernel 0.6.7975, the same user listed `/opt` with `/usr/bin/ls` on a merged Debian layout and with `/bin/ls` on separate mounts. Root without a private user namespace still received `EBUSY`. |
| [Cargo](../tests/compat/README.md) | Linux · LXE | ✓ | ✓ | Built and ran a Rust project offline. |
| [clangd 14.0.6](anycode-roadmap.md) | Linux · LXE | ✓ | ✓ | Suggestions, definitions and mistakes for C and C++ in anyOS Studio. |
| [Claude Code for VS Code](anycode-extensions.md) | Linux · LXE | ✓ | ? | Installed in anyOS Studio and opened the sign-in page of its maker. Signing in and working with it are untested. |
| [CMake (Debian 12)](anycode-roadmap.md) | Linux · LXE | ✓ | ✓ | Configured and built C and C++ projects of anyOS Studio and ran their tests. |
| [Code Spell Checker 4.11.2](anycode-extensions.md) | Linux · LXE | ✓ | ✓ | Marked words in anyOS Studio, offered corrections and filled its view in the side bar. |
| [Codex for VS Code 26.51218.51550](anycode-extensions.md) | Linux · LXE | ✓ | ? | Installed in anyOS Studio and opened the sign-in page of its maker. Signing in and working with it are untested. |
| [curl (Debian 12)](anycode-roadmap.md) | Linux · LXE | ✓ | ✓ | Loaded pages over HTTPS and HTTP/2. |
| [DBeaver 26.3.1](https://github.com/brianmayclone/anyos/issues/1991) | Linux · LXE | ? | ✓ | Ran from the extracted archive. Loaded its driver, connected to PostgreSQL, changed a table and showed the result. The archive needs `libgtk-3-0` and `libxtst6`. The chat view has no browser to show itself. |
| [debugpy 1.6.6](anycode-roadmap.md) | Linux · LXE | ✓ | ✓ | Stopped at breakpoints in a Python program, a web request and a test, stepped and showed variables in anyOS Studio. |
| [Docker Engine](https://github.com/brianmayclone/anyos/issues/349) | Linux · LXE | ✓ | ✗ | [Stock daemon startup](https://github.com/brianmayclone/anyos/issues/361) fails an ABI check. A diagnostic configuration ran hello-world twice. |
| [Eclipse IDE for Java 2026-12](https://github.com/brianmayclone/anyos/issues/1991) | Linux · LXE | ? | ✓ | Ran from the extracted archive. Created a Java project and a class, marked a mistake, ran the program and stopped it at a breakpoint with its variables. The archive needs `libgtk-3-0`, `libwebkit2gtk-4.1-0` and `libxtst6`. |
| [Eclipse Java language server 1.64.0](anycode-roadmap.md) | Linux · LXE | ✓ | ✓ | Suggestions, mistakes, formatting and debugging for Java in anyOS Studio. |
| [Eclipse Temurin 25.0.5.1](anycode-roadmap.md) | Linux · LXE | ✓ | ✓ | Built and ran a program and a web service from anyOS Studio, with tests, coverage and debugging. |
| [GCC 12.2.0](anycode-roadmap.md) | Linux · LXE | ✓ | ✓ | Compiled C and C++ projects of anyOS Studio, and the programs ran. |
| [GDB 13.1](anycode-roadmap.md) | Linux · LXE | ✓ | ✓ | Breakpoints, steps, variables and call stacks in anyOS Studio, for programs, drivers and the kernel in a test machine. |
| [Geekbench 7](lxe/cli.md#geekbench-7) | Linux · LXE | ? | ✓ | CPU workloads ran. GPU availability depends on the driver. Online scores require uploading system details. |
| [Git Graph 1.30.0](anycode-extensions.md) | Linux · LXE | ✓ | ✓ | Opened its page with the history of a project in anyOS Studio. |
| [GitHub CLI](../tests/compat/README.md) | Linux · LXE | ✓ | ✓ | Opened local help. Authenticated operations remain untested. |
| [Go 1.27.5](anycode-roadmap.md) | Linux · LXE | ✓ | ✓ | Built and ran programs and a web service from anyOS Studio, with tests, coverage and debugging through GDB. It loaded a module from the internet. |
| [gopls 0.25.0](anycode-roadmap.md) | Linux · LXE | ✓ | ✓ | Built from source in anyOS. Suggestions, mistakes and formatting for Go in anyOS Studio. |
| [Gradle 9.9.4](anycode-roadmap.md) | Linux · LXE | ✓ | ✓ | Built Java projects from anyOS Studio, one of them with two modules, ran their tests with coverage and debugged one of them. It loaded libraries from the internet. |
| [Hex Editor 1.12.0](anycode-extensions.md) | Linux · LXE | ✓ | ✓ | Opened, changed and saved a binary file in anyOS Studio. Undo works. |
| [IntelliJ IDEA 2026.3.2](https://github.com/brianmayclone/anyos/issues/1991) | Linux · LXE | ? | ? | Started from the extracted archive in about 15 seconds up to the license agreement. The open-source build reached the same page. No project was opened. |
| [IPython 8.5.0](anycode-roadmap.md) | Linux · LXE | ✓ | ✓ | Ran the cells of notebooks in anyOS Studio, with questions, stop and suggestions. |
| [JavaScript Debugger 1.151.0](anycode-extensions.md) | Linux · LXE | ✓ | ✓ | Debugged a Node.js program in anyOS Studio. |
| [Markdown Preview Enhanced 0.8.44](anycode-extensions.md) | Linux · LXE | ✓ | ✓ | The preview follows the text while typing in anyOS Studio. Formulas are set wrongly and Mermaid diagrams fail. |
| [.NET SDK 10.0.405](anycode-roadmap.md) | Linux · LXE | ✓ | ✓ | Installed by anyOS Studio. Created, built and ran a C# program. Its language server showed suggestions and mistakes while typing. Large solutions are untested. |
| [Matplotlib 3.6.3](anycode-roadmap.md) | Linux · LXE | ✓ | ✓ | Drew a line chart in a notebook of anyOS Studio. |
| [netcoredbg 3.1.3](anycode-roadmap.md) | Linux · LXE | ✓ | ✓ | Breakpoints, steps and variables of a C# program in anyOS Studio. |
| [Node.js 24.24.0](anycode-roadmap.md) | Linux · LXE | ✓ | ✓ | Ran a web service, its tests and a debug session in anyOS Studio. |
| [npm 11.21.3](anycode-roadmap.md) | Linux · LXE | ✓ | ✓ | Installed the packages of a project and ran its scripts in anyOS Studio. |
| [OpenJDK 17](../apps/store/catalog.tsv) | Linux · LXE | ✓ | ✓ | Compiled and ran small programs. `jstack` and `jcmd` read the state of a running one. |
| [pandas 1.5.3](anycode-roadmap.md) | Linux · LXE | ✓ | ✓ | Read a CSV file, summed it up by group and showed tables in anyOS Studio. |
| [Podman 4.3.1](app-store.md#container-tools) | Linux · LXE | ✓ | ✓ | Alpine, Python and nginx containers [run](../tests/compat/linux_containers.py) with folders, named volumes and other users. Containers use the network of anyOS. `podman build`, `podman exec` and the [default bridge](https://github.com/brianmayclone/anyos/issues/372) do not work yet. |
| [PostgreSQL 15.18](lxe/cli.md#services) | Linux · LXE | ✓ | ✓ | Six clients wrote at once, then the server was killed. It recovered with all sums correct. It goes on in the background and ends in order when anyOS switches off. |
| [Prettier 12.4.0](anycode-extensions.md) | Linux · LXE | ✓ | ✓ | Formatted a file in anyOS Studio. |
| [Pyrefly 1.5.9005](anycode-extensions.md) | Linux · LXE | ✓ | ✓ | Checked Python files in anyOS Studio. |
| [pytest 7.2.1](anycode-roadmap.md) | Linux · LXE | ✓ | ✓ | Ran tests one by one and together from anyOS Studio, also in the debugger. |
| [Python 3.11.2](anycode-roadmap.md) | Linux · LXE | ✓ | ✓ | Ran programs, a Flask web service and an MCP server. pip installed packages over HTTPS. The fix for HTTPS came on 25 December 2026. |
| [Python Debugger 2026.6.0](anycode-extensions.md) | Linux · LXE | ✓ | ✓ | Debugged a program in anyOS Studio that ran in the terminal and took input. |
| [python-lsp-server 1.7.1](anycode-roadmap.md) | Linux · LXE | ✓ | ✓ | Suggestions and mistakes for Python in anyOS Studio. |
| [Rust compiler](../tests/compat/README.md) | Linux · LXE | ✓ | ✓ | Compiled a project through Cargo and ran the result. Version 1.98.0-nightly also built the anyOS kernel in anyOS Studio. |
| [scikit-learn 1.2.1](anycode-roadmap.md) | Linux · LXE | ✓ | ✓ | Trained a model that reads digits, saved it and used it in a program from anyOS Studio. |
| [SQLite 3.40.1](anycode-roadmap.md) | Linux · LXE | ✓ | ✓ | Read a database while anyOS Studio changed it. Its own change was refused until Studio had finished, and the file passed the integrity check. |
| [TypeScript 7.1.2](anycode-roadmap.md) | Linux · LXE | ✓ | ✓ | Found mistakes and gave suggestions in a JavaScript file in anyOS Studio. |
| [VS Code Pets 1.37.0](anycode-extensions.md) | Linux · LXE | ✓ | ✓ | Showed its animated page in anyOS Studio. |
| [Vulkan Tools](lxe/vulkan.md) | Linux · LXE | ✓ | ✓ | Queried the Vulkan device. Check its type to distinguish hardware from software rendering. `vulkaninfo` and `vkcube` also ran over the [graphics service](graphics-api.md#programs-with-windows) of anyOS, without a graphics card. |

## Windows apps

**WXE · Beta** · [Start an EXE or MSI](wxe/README.md) · [Portable app tests](wxe/portable-apps.md) · [32-bit and 64-bit console checks](wxe/pe32.md#consoles)

A [Win64 CRT probe](wxe/dlls.md#win64-search-errors) on anyOS 0.6.7900 with WXE `b8ed8eb7e944` found stale `errno` values for zero, one and two matches (#2562).

The [WXE message loop probes](wxe/waiting.md#tests) passed five runs each in 32 and 64 bits on an anyOS 0.6.7943 VM. These checks are separate from the app counts.

In the [clipboard tests](../tests/compat/windows_clipboard_data.md#guest-results-on-28-december-2026) on anyOS 0.6.7900, text crossed process boundaries in both Windows widths. Other Windows processes could not retrieve file lists or bitmaps after the writer exited (#2522). Both widths read synthetic confidential text. The first PE32 job test stopped before the child started because CreateJobObjectW was missing. A PE32+ parent verified text restrictions for both child widths. The native client probe with `47d941d4f2` rejected a one-line buffer, preserved both URIs after an oversized write and transferred exactly 65536 bytes.

On [anyOS 0.6.8108](../tests/compat/windows_clipboard_data.md#file-lists-on-anyos-068108), PE32 and PE32+ exchanged file lists with the native clipboard and each other after the writer exited. Job restrictions blocked reads and writes in both widths. When a writer offered both formats, the desktop kept the file list in either order. In the [Finder test](../tests/compat/windows_clipboard_data.md#finder-and-windows-file-lists), both widths read the selected paths in order. Finder pasted both files from each width with identical names and contents (#2557). Bitmap transfer between processes still failed (#2522).

The Office marks refer to the **German x64 offline deployment** with the original installer. [Click-to-Run](wxe/office.md) installs the programs and reports that everything is ready. All Office results come from a system without a signed-in account, so activation is untested. Without a license the programs lock editing by hand. Teams uses a separate MSIX package.

| Software | Platform | Installable | Usable | What worked or stopped the test |
|---|---|:---:|:---:|---|
| [0 A.D. 0.28.0](https://github.com/brianmayclone/anyos/issues/1186) | Windows · WXE | ✓ | ✓ | Trained a worker, switched fullscreen modes and played stereo audio. Requires a separate [graphics provider and runtime DLLs](wxe/ui.md). |
| [7-Zip 25.01, MSI package](https://github.com/brianmayclone/anyos/issues/2416) | Windows · WXE | ✓ | ? | The official 64-bit package installed on a system without 7-Zip and over the EXE of the same version. File Manager opened. The package was removed again. Archives were not packed with this copy. A newer package does not replace an older one yet. Checked on 27 December 2026. |
| [7-Zip 26.06](wxe/everyday-apps.md) | Windows · WXE | ✓ | ✓ | The EXE installed. File Manager, GUI worker and CLI packed and extracted identical bytes. A new archive appears at once, the address field takes a typed folder, and the program ends without an error. The CLI unpacked an archive with 512 files (44 MB). The MSI is refused over files of an older version ([#2419](https://github.com/brianmayclone/anyos/issues/2419)). |
| [7-Zip Extra 26.06](../tests/compat/windows_archive.py) | Windows · WXE | ? | ✓ | Compressed and extracted a Unicode filename with the portable CLI. An independent reader verified every byte. |
| [Act of Aggression](https://github.com/brianmayclone/anyos/issues/2377) | Windows · WXE | ✓ | ✓ | Installed by Steam. Fought a skirmish with mouse and keyboard, built a refinery, saved, loaded, quit and started again. 60 frames per second at 1920×1080 in the first minutes of a battle, the limit of the screen, in a virtual machine with Vulkan on an RTX 5090. The game needs a separate Direct3D 11 library for 32-bit programs. The films and the moving background of the menu are missing, because `WMVCore.dll` is not there. The campaign was not tested. |
| [Age of Empires II HD](https://github.com/brianmayclone/anyos/issues/2392) | Windows · WXE | ✓ | ✓ | Installed by Steam and started from there through its launcher, also a second time. Played a random map with new villagers and food, saved, loaded and quit. About 58 pictures per second in a match at 1920×1080 with the system log off, in a virtual machine with VirGL on an RTX 5090. It was clearly slower while other programs kept the host busy. The lower parts of some letters are cut off. A separate [offline test](wxe/steam.md#age-of-empires-ii-hd-offline) of Steam build 3062235 on anyOS 0.6.7941 (kernel and WXE `6bd942b9b97b`) did not confirm a game menu within 150 seconds. |
| [Age of Empires III (2007), Steam](wxe/steam.md#library-and-games) | Windows · WXE | ✓ | ✓ | Installed by Steam. Accepted the product key, played the opening film and a skirmish: settlers gathered food and the town center trained new ones. VirtIO graphics rendered by the processor. Single letters were missing in a dialog [in one of three runs](https://github.com/brianmayclone/anyos/issues/2351). |
| [Age of Empires III Trial](wxe/everyday-apps.md#additional-applications-and-games) | Windows · WXE | ✓ | ✓ | Installed with Express setup, then fought in the campaign with mouse, keyboard and sound at up to 1920×1080 with high detail, in a virtual machine with VirGL on an RTX 5090. On build 0.4.5309, the installed game loaded a skirmish, trained a settler and quit cleanly on VirGL without a graphics card, with many short sound dropouts. On build 0.5.5909 the setup, the desktop icon, a skirmish and quitting worked again without a graphics card. Smooth play needs a [VirGL graphics device](wxe/directx.md#direct3d-9-for-pe32-on-virgl) on a graphics card. |
| [Age of Mythology: Extended Edition](https://github.com/brianmayclone/anyos/issues/2437) | Windows · WXE | ✓ | ✓ | Version 2.8, installed by Steam and started from there through its launcher, also a second time. Played a random map with mouse and keyboard, hunted for food, saved, loaded and quit. 16 to 31 pictures per second in a match, depending on the map, at 1920×1080, in a virtual machine with Vulkan on an RTX 5090, while the computer was busy with other work. The news field of the launcher shows an error message. The campaign and online play were not tested. |
| [Alex Kidd in Miracle World DX](https://github.com/brianmayclone/anyos/issues/2446) | Windows · WXE | ✓ | ✓ | Installed by Steam and started from there, also a second time. Loaded a saved game, walked, jumped and talked with the keyboard, with sound. This was with a test version of a 64-bit driver for the graphics card, in a virtual machine on an RTX 5090: the main menu ran at 46 to 58 pictures per second at 1920×1080. The driver is not part of anyOS yet: without it the processor draws, and the same menu reaches only about 8 pictures per second. |
| [Arma 2](https://github.com/brianmayclone/anyos/issues/2454) | Windows · WXE | ✓ | ✗ | Installed by Steam. An earlier launch reported "Not enough physical memory" when requesting 1.7 GB of shared memory. The BattlEye setup ended early. A [direct offline launch](wxe/steam.md#arma-2-offline) on anyOS 0.6.7941 (kernel and WXE `6bd942b9b97b`, Steam app 33910, manifest build 10796005) ended with an access violation before a menu was confirmed. |
| [AirSim Blocks 1.8.1](wxe/directx.md) | Windows · WXE | ? | ✓ | Drove the car using DXVK 2.7.1 and Venus with separate Visual C++ libraries. Audio disabled. |
| [Audacity 4.0.2](wxe/everyday-apps.md) | Windows · WXE | ? | ✓ | Archive without an installer, unpacked with 7-Zip for Windows. Created a tone, saved the project, exported it as WAV and opened the project again after a new start. Another computer measured 440 Hz in the file. Playing it for 25 seconds had no gaps. Menus have a white edge. Recording, effects and MP3 are untested. |
| [Back to the Future: The Game, episode 1](https://github.com/brianmayclone/anyos/issues/1175) | Windows · WXE | ✓ | ✓ | Installed by Steam. Played the first two scenes with mouse, keyboard, speech and music, saved, quit, started again and loaded the saved game. Mostly 80 to 160 frames per second in a window of about 800×450, in a virtual machine with VirGL on an RTX 5090, while the computer was busy. One scene fell to 13 to 40 for short times. The sound had short gaps while the kernel log was on. |
| [Back to the Future: The Game, episode 2](https://github.com/brianmayclone/anyos/issues/2358) | Windows · WXE | ✓ | ✓ | Installed by Steam. Played the first scene with mouse, speech and music, saved, quit, started again and loaded the saved game. 35 to 60 frames per second at 1024×768 in a window, in a virtual machine with VirGL on an RTX 5090, while the computer was busy. Without a sound card the game ends at the start. |
| [Back to the Future: The Game, episode 3](https://github.com/brianmayclone/anyos/issues/2370) | Windows · WXE | ✓ | ✓ | Installed by Steam. Played the first scene with mouse, speech and music, saved, quit, started again and loaded the saved game. 11 to 58 frames per second at 1024×768 in a window, in a virtual machine with VirGL on an RTX 5090, while the computer was busy. The sound had many very short gaps. Until 26 December 2026 the start ended the whole virtual machine. |
| [Back to the Future: The Game, episode 4](https://github.com/brianmayclone/anyos/issues/1175) | Windows · WXE | ✓ | ✓ | Installed by Steam. Played the first scene with mouse, keyboard and sound, saved, quit, started again and loaded the saved game. The menu ran at 60 frames per second, the scenes mostly at 45 to 60, full screen, in a virtual machine with VirGL on an RTX 5090, while the computer was busy. The sound had some short gaps, mostly while loading. |
| [Back to the Future: The Game, episode 5](https://github.com/brianmayclone/anyos/issues/2397) | Windows · WXE | ✓ | ✓ | Installed by Steam. Played the first scenes with mouse, keyboard and sound, saved, quit, started again and loaded the saved game. Mostly 50 to 60 frames per second, full screen, in a virtual machine with VirGL on an RTX 5090, while the computer was busy. The sound had some short gaps. Until 27 December 2026 the start ended with the message "Application load error" from Steam. |
| [BattleBit Remastered](https://github.com/brianmayclone/anyos/issues/2457) | Windows · WXE | ✓ | ✗ | Installed by Steam. The game does not start: its start program needs .NET Framework 4.8 from Microsoft. With that installed, Easy Anti-Cheat ends, because a Windows function is missing in WXE. Whether Easy Anti-Cheat accepts anyOS after that is not known. |
| [Battlefield 2 demo](wxe/everyday-apps.md#additional-applications-and-games) | Windows · WXE | ✓ | ✓ | Installed from a FAT32 stick by opening the setup in the Finder, started from the desktop icon and from the app launcher, last on build 0.5.6505 with a newer kernel and WXE. Played rounds against bots with mouse, keyboard and sound. At 1920×1080 on VirGL with an RTX 5090, two runs in a virtual machine averaged 42 and 54 FPS. Sound has short dropouts. A dedicated server started with the included launcher ran beside the game on the same computer. The game found it in the list of local servers, joined, walked and fired. Voice chat, play with a second computer and online play are untested. |
| [Battlefield: Bad Company 2](https://github.com/brianmayclone/anyos/issues/2463) | Windows · WXE | ✓ | ✓ | Installed through Steam and launched twice from the library. Played Operation Aurora with sound, crouched, aimed, resumed from a checkpoint and changed resolution in the menu. Multiplayer untested. In a four-core anyOS development VM with experimental kernel and WXE changes (28 December 2026), Direct3D 11 over Vulkan on an RTX 5090 reached 48–97 fps during play at 1920×1080 on High. Kernel logging and a background build were active. [Earlier start on anyOS 0.5.7316](wxe/everyday-apps.md#bad-company-2). The timed run used the Steam version delivered on 28 December 2026. Its Steam build ID and exact guest revision are unknown. |
| [Blender 4.5.18 LTS](../tests/compat/windows_blender.py) | Windows · WXE | ? | ✓ | The portable build rendered with Cycles on the CPU and reopened an edited project in background mode. [OpenGL 4.3 with VirGL](wxe/ui.md#blender-4518-lts-for-windows) displayed the editor and default cube. [Keyboard interaction](https://github.com/brianmayclone/anyos/issues/10) remains under test. |
| [Bud Spencer & Terence Hill: Slaps And Beans](https://github.com/brianmayclone/anyos/issues/2464) | Windows · WXE | ✓ | ✓ | Installed through Steam and launched several times. Selected a character, finished the first fight using the keyboard and opened the pause menu. Sound worked. Saving, controllers and two-player mode untested. In a four-core anyOS development VM with experimental kernel and WXE changes (28 December 2026), Direct3D 11 over Vulkan on an RTX 5090 reached 72–198 fps across gameplay and cutscenes at 1920×1080 with kernel logging enabled. [Earlier start on anyOS 0.5.7316](wxe/everyday-apps.md#slaps-and-beans). The timed run used the Steam version delivered on 28 December 2026. Its Steam build ID and exact guest revision are unknown. |
| [Bud Spencer & Terence Hill: Slaps And Beans 2](https://github.com/brianmayclone/anyos/issues/2548) | Windows · WXE | ? | ✓ | Steam build 13173943 was already installed. On an [anyOS 0.6.7941 test VM](wxe/everyday-apps.md#slaps-and-beans-2) with kernel and WXE from 6bd942b9b9, switched characters by keyboard, fought by the water and paused at the hut. After a restart, Village loaded from the opening raft scene. One launch showed only a 320 × 240 corner of the menu. Checkpoint loading remains unverified. |
| [Crysis single-player demo](wxe/everyday-apps.md#additional-applications-and-games) | Windows · WXE | ✓ | ✓ | Its [setup program](https://github.com/brianmayclone/anyos/issues/2222) installs the game, the Visual C++ 2005 runtime and DirectX. It asks once whether to go on without a Windows Firewall entry. The installed game was started from its menu and the beginning of the first level played at 1920×1080 with mouse, keyboard and sound, mostly at 24 to 44 FPS on VirGL with an RTX 5090. |
| [DB Browser for SQLite 3.13.1](wxe/everyday-apps.md) | Windows · WXE | ? | ✓ | Portable program. Created a database with a table and saved it. SQLite on another computer read the table. A window with three warnings has to be closed at each start, and the lower part of the letters is cut off. |
| [Double Commander 1.2.13](https://github.com/brianmayclone/anyos/issues/2510) | Windows · WXE | ✓ | ✗ | The 64-bit setup ran to its end. The program shows its start picture and then an error, because WXE does not have the folder "This PC" for programs yet. Checked on 28 December 2026. |
| [Endless Sky 0.11.4](https://github.com/brianmayclone/anyos/issues/2538) | Windows · WXE | ? | ✓ | The x64 ZIP build exited with 139 on anyOS 0.6.7900. In the [same VM with WXE b8ed8eb7e944](wxe/everyday-apps.md#endless-sky-0114-for-windows-x64), created a pilot, bought a shuttle and departed New Boston. Steered after reloading. A passenger mission stayed listed across a restart. Some restarts stopped at a [directory error](https://github.com/brianmayclone/anyos/issues/2561). [Missing identifiers in the save](wxe/everyday-apps.md#missing-pilot-save-identifiers) triggered warnings on reload. |
| [Everything 1.4.1.1032](https://github.com/brianmayclone/anyos/issues/2512) | Windows · WXE | ✓ | ✓ | The 64-bit setup installed the program silently (`/S`). It listed the 265 files and folders of `C:\Windows` and found the three with "kernel" in their names. The folder had to be written into its settings file, because OK in the options does not end. The search field is too low. Checked on 28 December 2026. |
| [Fifteen 20261129.8291b01](https://github.com/brianmayclone/anyos/issues/2547) | Windows · WXE | ? | ✓ | Portable x64 puzzle. Played four moves, saved and reloaded after restarting the app in an anyOS 0.6.7900 VM. Undo and redo still worked. [Keyboard selection](wxe/everyday-apps.md#loading-a-puzzle-with-the-keyboard) worked. |
| [FileZilla 3.72.1](wxe/everyday-apps.md) | Windows · WXE | ? | ✓ | Setup reached the license page. In the portable x64 ZIP, opened a local folder and verified one and then two matches with Quick Search. No server connection tested. |
| [Geekbench 7.1.2](wxe/cli.md) | Windows · WXE | ✓ | ✓ | The desktop program shows system information, its menu and dialogs, and its CPU benchmark ran to the end. The free edition uploads its result and shows it only on a web page, which has not been seen in anyOS yet. The Visual C++ runtime has to be in System32. The GPU benchmark is unverified. |
| [GIMP 3.2.8](https://github.com/brianmayclone/anyos/issues/2519) | Windows · WXE | ✓ | ✓ | Installed with its original setup. Made an image, painted with the brush, saved it as XCF, closed it and opened it again. A second start works, too. Export to PNG and JPEG and separate filters do not work yet, because the plug-ins do not start. |
| [Geany 2.1](wxe/everyday-apps.md) (setup, x64) | Windows · WXE | ✓ | ✓ | Installed without questions (`/S`), with its program group and an icon on the desktop. Typed text, copied and pasted it, saved, closed and reopened a file with colors and the list of symbols. Italic text is shown upright. |
| [Git for Windows 2.56.1](https://github.com/brianmayclone/anyos/issues/2408) | Windows · WXE | ? | ✓ | The unmodified `git.exe` created a repository, committed, compared, showed the history and checked it. The setup and remote repositories were not tested. |
| [Godot 4.8](wxe/everyday-apps.md) | Windows · WXE | ? | ✓ | Selected a Label in the 2D scene and read its text in the Inspector. Missing icons, a blank alignment menu and shader errors remain. Saving is unverified. A 3D project with light and shadow runs with Direct3D 12 in a window and in full screen, at 12 to 15 FPS on the processor of a busy computer. |
| [gVim 9.2.1563](wxe/everyday-apps.md) | Windows · WXE | ? | ✓ | Saved, edited and reloaded a text file. Menu and toolbar remain incomplete. |
| [HandBrakeCLI 1.12.0](wxe/everyday-apps.md) | Windows · WXE | ? | ✓ | The console program converted a short video with sound to MKV with x264 and reported no error. The new file was not played. |
| [Inkscape 1.4.4](wxe/everyday-apps.md) | Windows · WXE | ✓ | ✓ | Installed from the x64 EXE. The command line moved a rectangle 40 px, saved SVG, reopened it and rendered a verified PNG. [The graphical editor](https://github.com/brianmayclone/anyos/issues/2505) crashed on the SVG (0xC0000005). New Document in the portable 7z build exited with std::bad_alloc. |
| [IrfanView 4.76](wxe/everyday-apps.md) | Windows · WXE | ✗ | ✓ | [The German setup](https://github.com/brianmayclone/anyos/issues/2506) exited with 0 twice without installing files. In the English ZIP version, opened a 320 × 180 BMP through the picker, rotated it clockwise and reopened the 180 × 320 JPEG copy. Save As appended .jpg to the requested .bmp name. |
| [jq 1.8.2](wxe/everyday-apps.md) | Windows · WXE | ? | ✓ | Extracted `[12, 30, 50]` from a local JSON file and exited successfully. |
| [KeePassXC 2.8.0](wxe/everyday-apps.md) | Windows · WXE | ? | ✓ | Portable program. Created a database, added two entries and saved. After two new starts the password opened it again with both. It warns that it cannot keep its window out of screenshots. Browser connection, automatic typing and security keys are untested. |
| [Krita 6.0.5](wxe/everyday-apps.md) | Windows · WXE | ? | ✓ | Archive without an installer, unpacked with 7-Zip for Windows (4,730 files). Painted on a new picture, saved it as KRA and PNG and opened it again. Animation, plug-ins and a pen were not tested. |
| [LibreOffice 26.8.4](wxe/cli.md#libreoffice) | Windows · WXE | ✗ | ✗ | The installer does not work yet. It says that the package needs features of Windows Installer that anyOS does not support, and leaves nothing behind. Writer of [version 26.8.3.1](https://github.com/brianmayclone/anyos/issues/7) exited during startup. Use LXE to edit documents. |
| [Microsoft .NET Framework 4.8](wxe/managed.md#net-framework-48) | Windows · WXE | ✓ | ✓ | The unmodified offline setup ran to its end without errors. Its C# compiler built small console programs, which ran as 32-bit and 64-bit processes. 64-bit WPF windows and HTTPS work too. One source file was refused with error CS1504, the cause is open. Windows Forms is untested. |
| [Microsoft Excel 16.0.18025.20030](wxe/office.md) | Windows · WXE | ✓ | ? | No account signed in. A script created a workbook with formulas and saved it. A template on the start page opens its preview and downloads ([the earlier crash](https://github.com/brianmayclone/anyos/issues/2325) is fixed), but Excel does not make a workbook from it without a license. With Internet access, 8 of 8 first starts in a fresh profile created a workbook; the longest ran for 5 minutes and saved it. ([A crash there](https://github.com/brianmayclone/anyos/issues/2331) is fixed.) Started with a file, Excel shows the workbook and closes without an error. "Browse" opens a workbook from the disk, and Excel stays usable after switching to another program and back ([it used to hang](https://github.com/brianmayclone/anyos/issues/2456)). "Blank workbook" still creates nothing, probably for lack of a license (28 December 2026). Typing needs a license. In an anyOS 0.5.7746 VM, Excel kept the [Courier New](https://github.com/brianmayclone/anyos/issues/2516) setting for three cells. PDF export failed because no [printer](https://github.com/brianmayclone/anyos/issues/2247) was installed. |
| [Microsoft Office setup 16.0.18025.20140](wxe/office.md) | Windows · WXE | ✓ | ? | The deployment tool exited with code 0 in an anyOS 0.5.6605 VM. In a separate fresh-disk test it downloaded 64-bit Office from Microsoft and finished without an error in under four minutes. Word, Excel, PowerPoint and Outlook then started. No account signed in: Word and PowerPoint opened an empty document but refuse typing, and Excel stayed on its start page (27 December 2026). |
| [Microsoft Office after its update to 16.0.20326.20498](https://github.com/brianmayclone/anyos/issues/2494) | Windows · WXE | ? | ? | No account signed in. In an anyOS 0.5.7353 VM the new Click-to-Run client started from the update directory. The update failed to finish on the released system tested. The update completed with experimental changes. After the update Word opened an empty document, PowerPoint a presentation, Excel its start page and Outlook the account setup. Word, Excel and PowerPoint also closed normally (28 December 2026). |
| [Microsoft Outlook 16.0.18025.20030](https://github.com/brianmayclone/anyos/issues/1020) | Windows · WXE | ✓ | ? | No account signed in. The account setup stayed open for 3 minutes, and the folders of a profile without an account were shown earlier. In an anyOS 0.5.6067 VM the main window filled the screen behind account setup (26 December 2026). Clicking the main window can [hide account setup](https://github.com/brianmayclone/anyos/issues/2356). Mail accounts and writing are untested. |
| [Microsoft PowerPoint 16.0.18025.20030](wxe/office.md) | Windows · WXE | ✓ | ? | No account signed in. A script created a presentation, kept it open for 3 minutes with Internet access and saved it. In the window a new presentation shows its slide, the placeholder text, the notes and the preview, in six of six starts on 26 December 2026. The window [stayed dark](https://github.com/brianmayclone/anyos/issues/2346) in one of four earlier runs. "Browse" [opens the file dialog](https://github.com/brianmayclone/anyos/issues/2455), and a presentation chosen there is shown (28 December 2026). Editing and saving by hand need a license. In an anyOS 0.5.7746 VM, a slide with three text boxes produced a [blank PDF](https://github.com/brianmayclone/anyos/issues/2517). In a separate 0.5.7746 VM test, the PDF showed the rectangle and picture but neither the Courier New nor the Inter text. Both strings survived in the PPTX. PNG export failed. With a window, both exports failed. With the [WXE font changes](https://github.com/brianmayclone/anyos/issues/2516) on 0.5.7746, PowerPoint still measured equal counts of i and W differently in Courier New and omitted text from the PDF. |
| [Microsoft Teams 26334.1703.5459.7547](https://github.com/brianmayclone/anyos/issues/1407) | Windows · WXE | ? | ? | No account signed in. Program and WebView2 runtime were copied to the disk. In an anyOS 0.5.7234 VM, the sign-in field accepted and edited a German sentence. The Microsoft sign-in page stayed open for 5 minutes and took typed text, also umlauts, @ and €; [accents](https://github.com/brianmayclone/anyos/issues/2438) are missing. After the sign-in window was closed, the start page could be used again and "Join a meeting" opened (28 December 2026). Account access and calls are untested. |
| [Microsoft Word 16.0.18025.20030](wxe/office.md) | Windows · WXE | ✓ | ? | No account signed in. A script edited a document for 5 minutes with Internet access and saved it. A script also exported a seven-page document with a picture and a table as [PDF](https://github.com/brianmayclone/anyos/issues/2314); the pages were correct (25 December 2026). The dialog about its new look at the first start no longer [ends the program](https://github.com/brianmayclone/anyos/issues/2428): seven of seven clicks on "OK" led to the start page (27 December 2026). "Browse" [opens the file dialog](https://github.com/brianmayclone/anyos/issues/2455), and a document chosen there is shown (28 December 2026). Typing and saving by hand need a license and are not tested. Automatic saving is unproven. In an anyOS 0.5.7746 VM, Word listed only Inter and embedded it for Courier New. With [updated WXE](https://github.com/brianmayclone/anyos/issues/2516) on the same guest version, Word listed nine logical families. Three 30-character samples in Courier New ended at the same position in Word and in the PDF, which embedded JetBrains Mono NL (28 December 2026). |
| [Media Player Classic Home Cinema 2.8.7](wxe/everyday-apps.md) | Windows · WXE | ✗ | ✗ | [Setup](https://github.com/brianmayclone/anyos/issues/2391) raised C06D007F after language selection. The portable player opens and closes. Play left the logo unchanged across three captures of a silent AVI test. The DirectShow filter graph class was not registered. |
| [Mines 20261129.8291b01](https://github.com/brianmayclone/anyos/issues/2550) | Windows · WXE | ? | ✓ | Portable x64 puzzle. Revealed cells and placed a flag in an anyOS 0.6.7900 VM. Reloading after restarting the game restored the board and flag. [Keyboard selection](wxe/everyday-apps.md#loading-a-puzzle-with-the-keyboard) worked. |
| [Minetest 5.5.1](https://github.com/brianmayclone/anyos/issues/1512) | Windows · WXE | ? | ✓ | The Win64 ZIP needed a prepared world.mt to enter a local Minetest Game world on AMD VirGL. Walked forward and sideways and checked the coordinates. Mouse input caused large camera jumps. An earlier C++ exception did not recur. |
| [Mosaic Studio](../examples/compat/mosaic/) | Windows · WXE | ? | ✓ | Edited and saved the same scene as the Linux sample using software rendering. |
| [Notepad++ 8.9.9.1](wxe/everyday-apps.md) | Windows · WXE | ? | ✓ | Saved and reopened two lines with the complete portable distribution. All 15 bytes matched. Menu and toolbar were missing in that run; version 8.8.5 shows them now. |
| [Notepad++ 8.8.5 (setup, x64)](https://github.com/brianmayclone/anyos/issues/1957) | Windows · WXE | ✓ | ✓ | The unmodified setup ran to its end: license, component tree with opened groups and changed check marks, installation. Its last page started the program. In a later run the same files wrote and saved two lines and searched in them, with menu and toolbar in place, and closed without an error. Plugins and printing are untested. |
| [Notepad++ 8.9.9.1 (setup, 32-bit installer)](https://github.com/brianmayclone/anyos/issues/1957) | Windows · WXE | ✓ | ✓ | The unmodified setup ran to its end in German and started the program. Two lines were written and saved. The menus are complete and in German, with shortcuts, ticks and greyed-out commands, and the Dock shows the icon of the program. The dialog for searching opened, a search was not made. A file that is handed to a second start does not appear in the open window ([#2518](https://github.com/brianmayclone/anyos/issues/2518)). Plugins and printing are untested. |
| [Inno Setup 6.7.4 and 7.1.1](https://github.com/brianmayclone/anyos/issues/2391) | Windows · WXE | ✓ | ? | The original setups of 6.7.4 and 7.1.1, the latter in 32 and 64 bits, install without questions (`/VERYSILENT`). Setups made with both versions also install from the Finder with all their pages, and the installed test program starts. The compiler itself has not been used. The uninstaller removes the program but reports [an error](https://github.com/brianmayclone/anyos/issues/2403). |
| [Git for Windows 2.56.1.2](https://github.com/brianmayclone/anyos/issues/2391) (setup, x64) | Windows · WXE | ✓ | ✓ | The setup completes without questions (`/VERYSILENT`) and runs its scripts. The installed `git.exe` created a repository, committed a file and showed the history. Git Bash hangs at the start. Remote repositories were not tested. |
| [Notepad3 7.26.602.1](wxe/everyday-apps.md) | Windows · WXE | ? | ✓ | Portable program. Opened a text file, typed a word and saved it. The file held the new text. Some pictures of the tool bar have a black background and the status bar is empty. Menus and settings were not tried. |
| [OBS Studio 33.0.3](https://github.com/brianmayclone/anyos/issues/2365) | Windows · WXE | ✓ | ✓ | Installed by an administrator with the official installer, started from the desktop icon. Recorded a color for 33 seconds to MP4, and Video Player plays the file. A text in the chosen size was recorded, too, and the scene is still there after a restart. In a virtual machine without a graphics card on a busy computer, up to 9 percent of the pictures came late, and 49 percent while the computer was overloaded. For other users the program does not start yet, because the Visual C++ runtime [cannot be installed for them](https://github.com/brianmayclone/anyos/issues/2352). It records the microphone and the sound of other programs after anyOS has asked for each: 31 seconds of desktop audio had no gap. There is no camera. Other sources are not tested. |
| [OpenTTD 16.0](wxe/everyday-apps.md) | Windows · WXE | ? | ✓ | Generated a 256×256 map and built track with OpenGFX using both default and sprite fonts. |
| [paint.net 5.2.1](wxe/everyday-apps.md) | Windows · WXE | ✗ | ✗ | Setup and portable ZIP both require Windows 10 21H2 or later. WXE reports build 19041. Neither reached the canvas to draw or save a PNG. |
| [PeaZip 11.5.0](https://github.com/brianmayclone/anyos/issues/2510) | Windows · WXE | ✓ | ✗ | The 64-bit setup ran to its end. The program ends with a stack overflow before its window appears. Checked on 28 December 2026. |
| [PowerShell 7.6.11](wxe/microsoft-payloads.md#powershell) | Windows · WXE | ✓ | ✓ | `wxe install-powershell` downloaded, checked and unpacked the original archive. Ran the script of a setup package and returned its exit code. An interactive session is untested. |
| [PPSSPP 1.19.3, 32-bit](wxe/directx.md#direct3d-11-for-pe32-1) | Windows · WXE | ? | ✓ | Portable folder. Ran a small 3D demo for the PSP in a window with Direct3D 11, without a graphics card and with a virtual one. Commercial games, sound and controllers were not tried. |
| [PuTTY 0.85](https://github.com/brianmayclone/anyos/issues/1955) | Windows · WXE | ? | ✓ | The portable program connected to a Telnet test server. Colors, frames and underlines were right, typed text arrived, and long output scrolled. A saved session appeared in the list. With SSH it reached a server and showed its key. The login with SSH and serial ports were not tested. |
| [qBittorrent 5.3.2](https://github.com/brianmayclone/anyos/issues/2239) | Windows · WXE | ? | ✓ | The 64-bit setup copied all files and then ended with an error, because WXE has no Windows Firewall. The installed program opened its main window and made a torrent file from a folder. Nothing was downloaded or shared. Checked on 28 December 2026. |
| [SQLite CLI 3.55.0](https://github.com/brianmayclone/anyos/issues/1948) | Windows · WXE | ? | ✓ | Stored three rows. Queries returned the expected count of 3 and sum of 92. |
| [Steam](https://github.com/brianmayclone/anyos/issues/1175) | Windows · WXE | ✓ | ✓ | Client of December 2026, 64-bit. Signed in with the QR code, opened the store and the library, installed two games and started them. VirtIO graphics rendered by the processor. |
| [SumatraPDF 3.6.1](../tests/compat/windows_pdf.py) | Windows · WXE | ? | ✓ | In the [anyOS 0.6.7900 VM](wxe/portable-apps.md#repeat-the-sumatrapdf-test), switched pages with the keyboard and zoomed out and back with the toolbar (#736). Ctrl+Minus had no visible effect. Version 3.5.2 also displayed a PDF. Toolbar drawing remains incomplete. |
| [SuperTuxKart 1.5](https://github.com/brianmayclone/anyos/issues/1512) | Windows · WXE | ? | ✓ | Stopped setup at the license page. With the x64 ZIP and AMD VirGL, started a solo Lighthouse race, accelerated across the start line and steered right. Earlier runs stopped on a C++ exception. No full lap tested. |
| [Thrive 2.0.0](https://github.com/brianmayclone/anyos/issues/2353) | Windows · WXE | ? | ✗ | Starts with Direct3D 12 and plays the music of its menu, but the screen stays black. Virtual machine without a graphics card. |
| [TrackMania Nations Forever](https://github.com/brianmayclone/anyos/issues/2265) | Windows · WXE | ? | ✓ | Showed its menus and drove a race with the keyboard in a virtual machine without a graphics card, at about 10 FPS. Needs `d3dx9_30.dll` from Microsoft's DirectX runtime. The complete setup and sound remain to be checked. |
| [Veloren, weekly build of August 2024](https://github.com/brianmayclone/anyos/issues/2271) | Windows · WXE | ? | ✓ | Open-world game with OpenGL (`WGPU_BACKEND=opengl`). Created a world and a character, walked and looked around with sound, all in a virtual machine without a graphics card. There the sound of the world has short gaps, as the processor also draws the picture. Not measured on a graphics card yet. Online play was not tried. |
| [Visual Studio Community 2026](https://github.com/brianmayclone/anyos/issues/570) | Windows · WXE | ✓ | ✓ | Version 18.13.2: the official installer completes the .NET desktop workload on a new system with an NVMe disk, after .NET Framework 4.8. Windows files then take about 13 GB, and a disk of 16 GB was full. The installer failed on a system where the .NET 10 SDK had been unpacked from a ZIP archive to `C:\Program Files\dotnet` before. The IDE opens without an account, creates a C# console project (.NET 10), builds it, opens it again and runs it with Ctrl+F5. The program shows its text in the debug console. Debugging with F5 starts the program, but it does not stop in the line of a breakpoint: an error message appears first, then the debugger stops somewhere else. Editing works with suggestions, and the saved file holds the new line. The IDE closes with an error code. Windows Forms and C++ are untested. |
| [VLC 3.0.24](https://github.com/brianmayclone/anyos/issues/1956) | Windows · WXE | ? | ✓ | Portable player. Played a local H.264 video with AAC sound: the picture moved and the sound card recorded the tone without a gap. Pause, seeking, the playlist, full screen, the file dialog (Ctrl+O), the volume, a new size of the window, closing and a second start work. A thin white edge stays at the bottom of the window ([#2382](https://github.com/brianmayclone/anyos/issues/2382)), and in full screen the controls do not appear. The installer, streams and discs are untested. |
| [WinDirStat 2.9.3](https://github.com/brianmayclone/anyos/issues/2511) | Windows · WXE | ✗ | ? | WXE refuses the 64-bit MSI package. The program from the official archive listed the folders and types of files in `C:\Windows` with their shares, with the folder on the command line. The tree map and the icons are black, and the window that asks for a folder is not visible. Checked on 28 December 2026. |
| [WinMerge 2.16.60.2](https://github.com/brianmayclone/anyos/issues/761) | Windows · WXE | ? | ✓ | Portable program. Compared two text files, went to the next difference, copied it to the other side, saved and closed. Some lines and labels of the window have the wrong color. In the [anyOS 0.6.7900 VM](wxe/portable-apps.md#winmerge-folder-comparison), the two files showed one difference. Opening their folders twice ended with status 139 both times, before any change could be copied ([#2560](https://github.com/brianmayclone/anyos/issues/2560)). Picture comparison remains untested. |
| [X-Plane 12 demo](https://github.com/brianmayclone/anyos/issues/1461) | Windows · WXE | ✓ | ✓ | Reached the SR22 cockpit and opened settings. Ten readings averaged 11 FPS at 1600 × 900 on a guest with [additional Vulkan drivers](https://github.com/brianmayclone/anyos/issues/1514) and an RTX 5090 host. Audio failed to initialize. A full flight remains unverified. |
| [Xonotic 0.8.6](https://github.com/brianmayclone/anyos/issues/1453) | Windows · WXE | ? | ✓ | Joined an [offline match](../assets/screenshots/anyos-xonotic-wxe.png), moved and fired with stereo output. Tested the extracted game with VirGL and updated WXE libraries. |

## Android apps

> **These results do not apply to the published versions of anyOS.** They come from test
> images with the Android system files, which the published versions do not contain. There,
> no Android app can be installed. Only the game Orbit is included.
> [Details](axe/README.md#published-versions)

**AXE · Beta** · [APK installation and launch profiles](axe/README.md)

AXE starts any APK with x86-64 or ARM64 code or without native code. Not every app works. Libraries for ARM64 are translated while they run. Of the Google Play services only [a part](axe/README.md#compatibility) is there, through microG. **Use synthetic data only for authenticator tests.** Tests used software graphics. Apps play sound, and record it after you agree. The [test record](axe/apps.md) also names apps that were only started on a Linux host.

| Software | Platform | Installable | Usable | What worked or stopped the test |
|---|---|:---:|:---:|---|
| [2FAS Auth 6.1.0](../tests/compat/store_twofas.py) | Android · AXE | ✓ | ✓ | Completed onboarding and manual pairing with a synthetic account. [Persistence is limited](axe/2fas.md). Camera pairing and backup remain unverified. |
| [3DMark 2.5.4969](axe/graphics.md#3dmark) | Android · AXE | ? | ✓ | Wild Life, Wild Life Extreme, Solar Bay with ray tracing, Sling Shot and Sling Shot Extreme with OpenGL and with Vulkan ran to their result, at 0.5 to 4 frames per second without a graphics processor. Their Unlimited variants and the stress tests of Wild Life, Wild Life Extreme and Solar Bay did as well. Steel Nomad Light, its Unlimited variant and its stress test did as ARM64 with 16 GB of memory. Its x86-64 code ends with an error. With a virtual graphics card all of these ran to their result as well, Solar Bay only with a corrected software driver on the host (#2323). |
| [Chubby Click 2.7.1](https://github.com/brianmayclone/anyos/issues/2322) | Android · AXE | ✓ | ? | Installed from the App Store. Started the metronome, and its beat display ran. Sound was not checked. |
| [Feudal Tactics 1.5.5](https://github.com/brianmayclone/anyos/issues/965) | Android · AXE | ✓ | ✓ | Recruited units, conquered territory and played a turn against the AI. |
| [Orbit](../tests/compat/axe_guest.py) | Android · AXE | ? | ✓ | Played the bundled APK, scored with pointer input and restored the window from the Dock. |
| [Stratum 1.7.0](https://github.com/brianmayclone/anyos/issues/2218) | Android · AXE | ? | ? | ARM64. .NET for Android. Started and went through all its welcome pages. No account was added. |
| [YASNAC 1.1.5](https://github.com/brianmayclone/anyos/issues/2218) | Android · AXE | ? | ✗ | Asked the Google services whether the device is certified and got an answer: microG no longer offers this check. anyOS is not certified by Google and does not pretend to be. |
| [Exif Notes 1.22.2](https://github.com/brianmayclone/anyos/issues/2218) | Android · AXE | ? | ? | Started and asked for the location service, which anyOS does not have. No note was written. |
| [c:geo 2026.08.05](https://github.com/brianmayclone/anyos/issues/2218) | Android · AXE | ✓ | ✓ | Finished the setup with a folder in Documents. The map showed Paris with streets and names, and dragging and zooming worked. The map comes from OpenStreetMap through the free Google services. Finding caches needs a geocaching account and was not tested. Without such an account, **Nearby** says so in a notification and the app closes itself. |
| [WeatherNaut 2.0](https://github.com/brianmayclone/anyos/issues/2218) | Android · AXE | ? | ? | Loaded and showed weather for its preset place. Searching for a place was not tried. |
| [Disc Tracker 0.28.1](axe/apps.md) | Android · AXE | ? | ✓ | ARM64. Added a disc, which then showed in the collection. |
| [Flicky Bee 1.3](axe/graphics.md) | Android · AXE | ✓ | ✓ | ARM64. Godot with Vulkan. Installed as a package of several APKs, which was made from the original for this test. Opened the menu. The 3D level was played with the original APK, also through the graphics interface of anyOS with a virtual card. On an anyOS 0.6.7945 VM (#2218), an administrator installed the split package. AXE refused to open it with one part missing or replaced by a duplicate of the other part. |
| [GravityMark 1.90](axe/graphics.md) | Android · AXE | ? | ? | ARM64. Vulkan. Showed its menu. The benchmark is too heavy without a graphics processor. |
| [Keycard Pal 1.19.0](https://github.com/brianmayclone/anyos/issues/2218) | Android · AXE | ? | ? | ARM64. React Native. Finished the welcome screen and opened the main menu. The app needs a hardware wallet for its purpose. |
| [Kid3 3.10.2](https://github.com/brianmayclone/anyos/issues/2218) | Android · AXE | ? | ? | ARM64. Qt. Opened the tag editor. No file was edited. |
| [Materializr 1.8.1-beta.1](https://github.com/brianmayclone/anyos/issues/2218) | Android · AXE | ? | ? | ARM64. SDL. Showed its start dialogs, which are made for larger windows. Nothing was modelled. |
| [Phiola 2.16](https://github.com/brianmayclone/anyos/issues/2218) | Android · AXE | ? | ? | ARM64. Browsed folders in the explorer. No playback without audio. |
| [PixEz 0.9.115](https://github.com/brianmayclone/anyos/issues/2218) | Android · AXE | ? | ? | ARM64. Flutter. Went through the first setup pages. No sign-in. |
| [Retro Drawing 0.0.4](https://github.com/brianmayclone/anyos/issues/2218) | Android · AXE | ? | ✓ | ARM64. libGDX. Drew on the canvas. |
| [Square Chess 1.9.0](https://github.com/brianmayclone/anyos/issues/2218) | Android · AXE | ✓ | ✓ | ARM64. Installed from an APK on a system set up from the ISO, then opened. Started a game with evaluation and played a move. The ARM64 chess engine answered. |
| [Shattered Pixel Dungeon 4.0.3](https://github.com/brianmayclone/anyos/issues/965) | Android · AXE | ✓ | ✓ | Selected the warrior, moved and picked up a book. Moving also works through the graphics interface of anyOS with a virtual card. |
| [Unciv 5.0.6](../tests/compat/store_unciv.py) | Android · AXE | ✓ | ✓ | Selected [Quickstart](../assets/screenshots/anyos-unciv-axe.png), generated a world and reached the tutorial. |
| [Binary Eye 1.77.1](axe/apps.md) | Android · AXE | ? | ✓ | Read a QR code from the camera after anyOS had asked, and showed its text. |
| [Camera (Fossify) 1.5.0](axe/apps.md) | Android · AXE | ✓ | ✗ | Earlier test on anyOS 0.5.7397 VM (#2218). Recorded 16.5 s of video with a simulated camera and microphone. The mono AAC-LC track contained the 1 kHz tone after permission and had 714 increasing timestamps. A previous test also took a photo. anyOS 0.6.7945 VM (#2218), standard account. Installed from the Store. The app closed without a window both without a camera and with an emulated USB camera. The system denied camera access to AXE in both Store runs (#2556). The cause of the exit is unknown. The Store confirmed removal. |
| [MuPDF viewer 1.28.5a](axe/apps.md) | Android · AXE | ? | ✓ | ARM64. Read a PDF, chosen in the file dialog of anyOS and opened from the Finder. |
| [NotallyX - Quick Notes/Tasks 7.11.4](axe/apps.md) | Android · AXE | ✓ | ✓ | Wrote a note, saved a backup to the desktop and imported it again. |
| [GoDroid 1.6.1](axe/apps.md) | Android · AXE | ✓ | ✓ | ARM64. Played moves against GNU Go, which runs as an ARM64 program of its own. |
| [Armbat 0.2.1](axe/apps.md) | Android · AXE | ? | ? | ARM64. Opened its empty start page. No app was added. |
| [OsmAnd~ 5.5.4](axe/apps.md) | Android · AXE | ? | ✓ | Loaded the detailed map of Liechtenstein and showed a place in Vaduz. |
| [Fennec F-Droid 162.0.0](axe/apps.md) | Android · AXE | ✓ | ✓ | ARM64. Went through the introduction, entered an address and loaded wikipedia.org. The first page takes about 20 seconds. |
| [Aurora Store 4.8.6](axe/apps.md) | Android · AXE | ? | ? | Went through the setup, restarted itself in the same window and showed its sign-in page. No sign-in. |
| [Wikipedia r/50625-r-2026-12-14](axe/apps.md) | Android · AXE | ✓ | ✓ | Searched, opened the article of the day with its pictures and scrolled in it. |
| [SuperTuxKart 1.4](axe/apps.md) | Android · AXE | ? | ✓ | 3D. Clicked through the menus and drove in the tutorial race with music. |
| [BlockDrop: Block Puzzle 1.0.82](axe/apps.md) | Android · AXE | ? | ✓ | Placed blocks in a running game. |
| [Runny: Pixel Endless Runner 1.0.0](axe/apps.md) | Android · AXE | ? | ✓ | Played a run with music, score and coins. |
| [Infra Arcana 24.0.0.2](axe/apps.md) | Android · AXE | ? | ✓ | Started a journey as a war veteran and walked a few steps by keyboard. |
| [Mindustry 8-fdroid-160.8](axe/apps.md) | Android · AXE | ? | ✓ | 3D. Started a custom game and built a turret. |
| [Couch & Cookies 2.0.1](axe/apps.md) | Android · AXE | ? | ✓ | ARM64. Godot. Solved the first level by drawing a line. |
| [TheXTech 1.7.4.3](axe/apps.md) | Android · AXE | ? | ? | Opened the start screen. |
| [Luanti 5.18.1](axe/apps.md) | Android · AXE | ? | ✓ | 3D. Installed a game from the online catalogue, created a world and looked around in it. |
| [OpenSGolf 0.9.20](axe/apps.md) | Android · AXE | ? | ✓ | Bought a site for a new course and built a tee. |
| [Baby Dots 1.10.0](axe/apps.md) | Android · AXE | ? | ✓ | The moving shapes appear, which is all the app is for. |
| [Lichess 0.32.4](axe/apps.md) | Android · AXE | ? | ✓ | ARM64. Flutter. Opened the puzzle of the day and made a move, which was judged. No game against others. |
| [Matewave: Offline Chess & AI 2.0.0](axe/apps.md) | Android · AXE | ? | ✓ | Played a move against the computer, which answered. |
| [Counted 3.7.0](https://github.com/brianmayclone/anyos/issues/2218) | Android · AXE | ✓ | ✗ | Requires WebView, which the Android 14 test build lacks (#2218). Earlier test with WebView — ARM64. Opened the first introduction page and closed. No expense was entered. |
| [PySolFC 3.7.0](axe/apps.md) | Android · AXE | ✓ | ✓ | ARM64. Python 3.14. Opened a game of Klondike and turned cards of the stock. The first start unpacks the game and takes about 50 seconds, later ones about 15 seconds. |
| [Termux 0.119.0-beta.3](axe/apps.md) | Android · AXE | ? | ✗ | The setup stops because two of its files differ only in letter case. |
| [Thunderbird: Free Your Inbox 26.1](axe/apps.md) | Android · AXE | ? | ? | Went from the welcome page to the page for a new account. |
| [Element X - Secure Chat & Call 26.12.0](axe/apps.md) | Android · AXE | ? | ? | Opened the start page. No sign-in. |
| [VLC 3.7.2](axe/apps.md) | Android · AXE | ✓ | ✓ | anyOS 0.5.7397 VM (#2218). Played a local live AAC stream with its own decoder. The captured left and right tones were distinct. A previous test opened a video from Finder without checking its sound. anyOS 0.6.7945 VM (#2218), standard account. Installed and removed through the Store. The empty video library reopened after skipping the introduction. In separate local HTTP tests, a video-only H.264 clip showed no picture. A clip with a silent AAC track played, paused at frame 132 for three seconds and resumed to frame 177. Both logs reported disabled video. The reason for the different results is unknown. Audio output was not checked. |
| [Organic Maps・Offline Map & GPS 2026.12.02-5-FDroid](axe/apps.md) | Android · AXE | ? | ✓ | Downloaded the world map, moved and enlarged it and opened the details of a country. |
| [LibreTube 32.1](axe/apps.md) | Android · AXE | ? | ✓ | Searched for a video and played it with picture and sound. Two live streams did not play: the app got no address for them. |
| [NewPipe 0.29.3](axe/apps.md) | Android · AXE | ✓ | ✓ | Played a live video with picture and used its controls. |
| [Fossify Calendar 1.12.2](axe/apps.md) | Android · AXE | ✓ | ✓ | Earlier test — Entered an event with a title, the month shows it. anyOS 0.6.7945 VM (#2218), standard account. Installed from the Store. Switched from December 2026 to January 2027 and back. Reopened and removed the app. No events were created in this run. |
| [AntennaPod - Podcast Player 3.13.0](axe/apps.md) | Android · AXE | ? | ✓ | Searched for a podcast and played an episode from the internet with sound. A folder of the user can be added as a podcast, it was not played. |
| [Nextcloud 35.1.1](axe/apps.md) | Android · AXE | ? | ? | Opened the start page. No sign-in. |
| [Tor VPN Beta 1.10.0Beta](axe/apps.md) | Android · AXE | ? | ? | ARM64. Go and Rust. Opened the welcome page. No connection was made. |
| [Element Classic 1.6.62](axe/apps.md) | Android · AXE | ? | ? | Opened the start page and the sign-in page. No sign-in. |
| [LibreOffice Viewer 26.2.7.3](axe/apps.md) | Android · AXE | ? | ✓ | ARM64. Showed a text document that was opened from Finder. |
| [DuckDuckGo Privacy Browser 5.306.0](axe/apps.md) | Android · AXE | ? | ✗ | Requires WebView, which the Android 14 test build lacks (#2218). Earlier test with WebView — Went through the introduction and opened two web pages. |
| [Joplin 3.7.14](axe/apps.md) | Android · AXE | ? | ✓ | Wrote a note, the list shows it. The first start takes about ten seconds. |
| [Breezy Weather 6.2.3_freenet](axe/apps.md) | Android · AXE | ? | ✓ | Searched for a place and showed its weather and the forecast, also after a restart. |
| [Immich 3.4.3](axe/apps.md) | Android · AXE | ? | ? | Flutter. Opened the settings. It needs an own server. |
| [Tusky 33.1](axe/apps.md) | Android · AXE | ? | ? | Opened the sign-in page and its help. No sign-in. |
| [Dolphin Emulator 2603a](axe/apps.md) | Android · AXE | ? | ✗ | Ended at start on a processor with AVX-512, which anyOS did not offer to programs then. Not tried again since anyOS offers it. |
| [Doodle Dudette 1.0.8](axe/apps.md) | Android · AXE | ✓ | ✓ | anyOS 0.6.7945 VM (#2218), standard account. Installed from the Store. Colored a flower red in landscape mode. Reopened and removed the app. Undo was not tested. |
| [Droid-ify 0.7.8](axe/apps.md) | Android · AXE | ? | ? | Loaded the list of apps from the internet, which took about a minute. No app was installed. |
| [K-9 Mail 26.1](axe/apps.md) | Android · AXE | ? | ? | Went from the welcome page to adding an account. No account was added. |
| [Jellyfin 2.7.3](axe/apps.md) | Android · AXE | ? | ? | Opened the search for servers. It needs an own server. |
| [Mastodon 2.13.8](axe/apps.md) | Android · AXE | ? | ? | Loaded the list of servers from the internet. No sign-in. |
| [KeePassDX Passkey Vault 4.6.2](axe/apps.md) | Android · AXE | ? | ✓ | Created a vault on the desktop of anyOS, added an entry, and opened the vault with it again after a restart. |
| [LocalSend 1.19.1](axe/apps.md) | Android · AXE | ✓ | ? | ARM64. Flutter. Took over files that were shared from Finder. Nothing was sent. |
| [Jami 20261208-01](axe/apps.md) | Android · AXE | ? | ? | Opened the page to create an account. No account was created. |
| [OpenCalc 3.2.0](axe/apps.md) | Android · AXE | ✓ | ✓ | anyOS 0.6.7945 VM (#2218), standard account. Installed from the Store, typed 12 + 30 and got 42. Reopened with an empty input field. The Store confirmed removal and showed Get again. |
| [Open Camera 1.57](axe/apps.md) | Android · AXE | ✓ | ✓ | anyOS 0.5.7397 VM (#2218). Recorded 10.6 s of video with a simulated camera and microphone. The mono AAC-LC track contained the 1 kHz tone after permission and had 455 increasing timestamps. A previous test also took a photo. anyOS 0.6.7945 VM with the administrator account (#2218). Installed the local APK and allowed the simulated camera. The preview opened. With both apps running, anyOS asked separately for Audio Recorder’s line input. Video recording was not tested on this build. |
| [Briar 1.5.24](axe/apps.md) | Android · AXE | ? | ? | Created an account that exists only on the computer and opened the contacts. No message was sent. |
| [KOReader v2026.07.1](axe/apps.md) | Android · AXE | ? | ✓ | ARM64. Turned the pages of its quick start guide. |
| [PPSSPP v2.0](axe/apps.md) | Android · AXE | ? | ✓ | Installed a free game from the built-in store and started it. |
| [RetroArch 1.22.2](axe/apps.md) | Android · AXE | ? | ✓ | Loaded a core from the internet, the free game 2048, and played it with the keyboard. |
| [OpenTTD 14.1.rev128](axe/apps.md) | Android · AXE | ? | ✓ | Created a map and started a game, its time runs. |
| [Dicio assistant 4.2](axe/apps.md) | Android · AXE | ? | ? | Opened the start page. Listening was not tried. |
| [SimpleX Chat 7.1.9](axe/apps.md) | Android · AXE | ? | ? | ARM64. Opened the page to create a profile. No profile was created. |
| [Home Assistant 2026.11.1-minimal](axe/apps.md) | Android · AXE | ? | ? | Searched the network for a server. It needs an own server. |
| [KDE Connect 1.37.6](axe/apps.md) | Android · AXE | ? | ? | Opened its menu. No device was paired. |
| [Open Sudoku 5.0.6](axe/apps.md) | Android · AXE | ? | ✓ | Solved a whole puzzle. |
| [Dungeon Crawl Stone Soup 0.35.0-2-g68a83ab4c3](axe/apps.md) | Android · AXE | ? | ✓ | Created a character, explored the first floor by keyboard and met two monsters. |
| [Obtainium 1.7.4](axe/apps.md) | Android · AXE | ? | ✓ | ARM64. Flutter. Added an app by its GitHub address; the current version and its packages were shown. Installing with it was not completed. |
| [OSS Document Scanner 2.00.3.169](axe/apps.md) | Android · AXE | ? | ✓ | Found the sheet in a photo, straightened and cut it out. |
| [LibreTorrent 4.1.1](axe/apps.md) | Android · AXE | ? | ? | Opened the empty list. Nothing was loaded. |
| [Ruffle 0.261214](axe/apps.md) | Android · AXE | ? | ? | Opened the start page. No file was opened. |
| [J2ME Loader 1.9.1](axe/apps.md) | Android · AXE | ? | ? | Opened the start page with a question for its folder. No game was loaded. |
| [GitNex for Forgejo and Gitea 15.1.0](axe/apps.md) | Android · AXE | ? | ? | Opened the sign-in page and its list of providers. No sign-in. |
| [Forkyz 88](axe/apps.md) | Android · AXE | ? | ✓ | Downloaded the crosswords of the day, opened one and entered a letter. |
| [Shader Editor 2.37.0](axe/apps.md) | Android · AXE | ? | ✓ | Showed the source and the moving picture of the example at 60 frames per second. |
| [Amaze File Manager 3.11.5](axe/apps.md) | Android · AXE | ? | ✓ | Created a folder in the shared storage of the app. |
| [App Manager 4.1.1](axe/apps.md) | Android · AXE | ? | ? | Listed itself, the only app that it can see, opened its menu and details. Nothing was changed. |
| [Material Files 1.7.5](axe/apps.md) | Android · AXE | ? | ✓ | Created a file, the list shows it. |
| [WiFiAnalyzer 3.3.1](axe/apps.md) | Android · AXE | ? | ? | Asks for the wireless networks in a dialog of anyOS and lists them. Tested with invented networks, not with a real adapter. Without an adapter the list stays empty and a notification says why. |
| [Just (Video) Player 0.217](axe/apps.md) | Android · AXE | ✓ | ✓ | ARM64. anyOS 0.5.7397 VM (#2218). Installed the APK and opened an Open Camera MP4 from Downloads. The picture moved and the capture contained its 1 kHz tone. The player declined an audio-only M4A. Seeking required dragging the slider in an earlier test. In the anyOS 0.6.7943 VM under the installer’s administrator account (#2218), the HTTPS download failed before installation. Playback could not be retested. |
| [openHAB 3.21.1](axe/apps.md) | Android · AXE | ? | ? | Went through the introduction. It needs an own server. |
| [Pachli for Mastodon 3.11.0](axe/apps.md) | Android · AXE | ? | ? | Opened the sign-in page and its help. No sign-in. |
| [Tasks.org: Open-source To-Do Lists & Reminders 15.14.2](axe/apps.md) | Android · AXE | ? | ✓ | Added a task, the list shows it. |
| [CBG -- Clavierhaus BackGammon 1.0.6](axe/apps.md) | Android · AXE | ? | ✓ | ARM64. Played a turn against GNU Backgammon, it answered. Opens in a wide window. |
| [Librera Reader 10.3.0-fdroid](axe/apps.md) | Android · AXE | ? | ✓ | Opened the included book Alice in Wonderland and showed its first page. A double click on an FB2 book in the Finder opens it in the app. |
| [Brogue CE Android 1.16.0.2](axe/apps.md) | Android · AXE | ? | ✓ | Started a game and walked through the first room. |
| [Mullvad VPN: privacy is a universal right 2026.14](axe/apps.md) | Android · AXE | ? | ? | Opened the sign-in page and the settings. No connection was made. |
| [Proton VPN (non-reproducible builds) 5.22.38.0](axe/apps.md) | Android · AXE | ? | ? | Opened the start page. No sign-in and no connection. |
| [OpenMultiMaps 1.3.0](axe/apps.md) | Android · AXE | ✓ | ✗ | anyOS 0.6.7945 VM (#2218), standard account. Installed from the Store. In two guests the app closed before displaying a map because Android WebView was unavailable. A second Store error dialog interrupted the first removal test. The Store confirmed removal on a later attempt. |
| [OpenKeychain: Easy PGP 6.0.4](axe/apps.md) | Android · AXE | ? | ✓ | Created a key for a test person. |
| [mpv-android 2026-09-17-release](axe/apps.md) | Android · AXE | ? | ✓ | Played a film with sound that was opened from Finder. |
| [2048 Open Fun Game 1.16.4](axe/apps.md) | Android · AXE | ✓ | ✓ | anyOS 0.6.7945 VM (#2218), standard account. Installed from the Store. After three swipes, reopening the game restored the board at move 4 with four points. The Store confirmed removal. |
| [2048 (Privacy Friendly) 1.4.2](axe/apps.md) | Android · AXE | ? | ✓ | Played some moves with swipes and scored. |
| [21Life 9.3.2](axe/apps.md) | Android · AXE | ? | ? | ARM64. Opened the start page with sign-in and quick game. Nothing was played. |
| [99Managers Futsal Edition v1.0.0](axe/apps.md) | Android · AXE | ✓ | ✓ | ARM64. Godot. Created a manager, took over a team and reached the season overview. The first start takes more than 20 seconds. |
| [Arrow Escape: Infinite Puzzle 1.0.16](axe/apps.md) | Android · AXE | ? | ✓ | Sent the first arrows off the board in the first level. |
| [Bati: Fitness RPG 3.1.0](axe/apps.md) | Android · AXE | ✓ | ? | ARM64. Named a village and went on to the questions about training. No training was entered. |
| [Block Blast 1.0.7](axe/apps.md) | Android · AXE | ? | ✓ | Placed a block in the first level and got points for it. |
| [Block Sort - Reassemble Grid 1.0.1](axe/apps.md) | Android · AXE | ? | ✓ | Turned a piece and placed it in the first level. |
| [Cards With Cats 1.6.1](axe/apps.md) | Android · AXE | ? | ✓ | Passed cards to another player in a game of Hearts. |
| [Chess 10.8.0](axe/apps.md) | Android · AXE | ? | ✓ | Moved a pawn by dragging it, the computer answered. |
| [Color Stack: Logic Block Sort 1.0.0](axe/apps.md) | Android · AXE | ? | ✓ | Pushed blocks into two columns of the first level. |
| [Colorgram 1.0.5](axe/apps.md) | Android · AXE | ? | ✓ | Solved the first level. |
| [Como 3.0.1](axe/apps.md) | Android · AXE | ? | ? | Showed the current state from the internet. Its games change Wikimedia projects, so none was played. |
| [Dacit 3.0.7](axe/apps.md) | Android · AXE | ? | ✓ | Hearing training: started two recordings and answered correctly. |
| [Daily Crossword 1.0.2](axe/apps.md) | Android · AXE | ? | ✓ | Entered the first word of the daily puzzle. |
| [Dima Defense ⚔️ 1.4.1](axe/apps.md) | Android · AXE | ? | ✓ | Played the first level of the campaign: placed a figure and let a wave of monsters run. |
| [Easter Eggs 5.8.2](axe/apps.md) | Android · AXE | ? | ? | Opened the entry of a version with its time line. No egg was started. |
| [Echo Tiles - Play Your Music 1.0.2](axe/apps.md) | Android · AXE | ? | ✓ | Flutter. Started the song and played a round, which was lost at the first tiles. |
| [Endless Sky 0.11.4-64](axe/apps.md) | Android · AXE | ? | ✓ | ARM64. Created a pilot, bought and named a ship, went through a conversation, departed and steered in space. |
| [Goose: Tap & Fly Arcade 1.0.1](axe/apps.md) | Android · AXE | ? | ✓ | Played a round up to its end. |
| [HyleX (Entropy / Hyle 7) 1.2.0](axe/apps.md) | Android · AXE | ? | ✓ | Placed a stone in a game against the computer. |
| [Idle Fantasy 2.3.6](axe/apps.md) | Android · AXE | ? | ✓ | Created a character and sent it mining. |
| [Ludo 1.0.5](axe/apps.md) | Android · AXE | ? | ✓ | Rolled the dice in a game against three computer players. |
| [MA Word Maker v2.6.13](axe/apps.md) | Android · AXE | ? | ✓ | ARM64. Solved the first level by swiping over the letters. |
| [Match 3 1.0.18](axe/apps.md) | Android · AXE | ? | ✓ | Swapped fruits in the first level and scored. |
| [Misty Cube: Memory Path Puzzle 1.0.1](axe/apps.md) | Android · AXE | ? | ✓ | Flutter. Moved the cube in the first level. |
| [MoveAPiece: Offline Chess 1.13.0](axe/apps.md) | Android · AXE | ? | ✓ | Played two moves against Stockfish, it answered both. |
| [Nonogram 1.0.10](axe/apps.md) | Android · AXE | ? | ✓ | Solved the first level. |
| [Planes Android 0.5.0.8](axe/apps.md) | Android · AXE | ? | ? | Opened the sign-in page. No sign-in. |
| [Pocket Foundry 0.9.7](axe/apps.md) | Android · AXE | ? | ? | ARM64. Opened, but calls the package from the store a modified copy. It was not continued. |
| [Puzzle Games 2.0.9](axe/apps.md) | Android · AXE | ? | ✓ | Flutter. Scored in a math game. In the puzzle Slitherlink no line appeared after a click or a drag. |
| [Queens 1.0.12](axe/apps.md) | Android · AXE | ? | ✓ | Solved the first level. |
| [Quiet Grid: Logic Puzzles 1.17.0](axe/apps.md) | Android · AXE | ? | ✓ | Played some moves of 2048 with swipes. |
| [Shikaku 1.0.3](axe/apps.md) | Android · AXE | ? | ✓ | Solved the first level. |
| [Torch Client 0.1.16](axe/apps.md) | Android · AXE | ? | ? | ARM64. Opened. It needs game data from another company, which was not loaded. |
| [Unciv 5.0.7](axe/apps.md) | Android · AXE | ? | ✓ | Quick start in German: played a turn of a new game. |
| [Water Sort 1.0.27](axe/apps.md) | Android · AXE | ? | ✓ | Poured a first color into the empty glass. |
| [Aegis Authenticator 3.4.3](../tests/compat/store_axe.py) | Android · AXE | ✓ | ✓ | Set up a vault with a password and added an entry with test data, its code is shown. |
| [AndStatus 62.03](axe/apps.md) | Android · AXE | ? | ? | Opened the page to add an account. No account was added. |
| [AnkiDroid: Flashcards 2.25.3](axe/apps.md) | Android · AXE | ? | ✗ | Requires WebView, which the Android 14 test build lacks (#2218). Earlier test with WebView — Added a card with a front and a back and learned it. |
| [Catima — Loyalty Card Wallet 2.46.1](axe/apps.md) | Android · AXE | ? | ✓ | Added a card with a number and a name. Scanned a QR code with the camera, which filled in a new card. |
| [F-Droid 2.1.0-alpha1](axe/apps.md) | Android · AXE | ? | ? | Loaded the list of apps from the internet and went through the first start. No app was installed. |
| [FairEmail 1.2344](axe/apps.md) | Android · AXE | ? | ? | Opened the welcome page. No account was added. |
| [Fossify Gallery 1.14.3](axe/apps.md) | Android · AXE | ✓ | ✓ | Earlier test — Showed the pictures and videos of the user after the question of anyOS and opened one. Deleting it removed it only in the app, the file of the user stayed. anyOS 0.6.7945 VM (#2218), standard account. Installed from the Store. Denied access to photos and videos twice. The gallery remained empty. Reopened and removed the app. Viewing and zooming were not tested in this run. |
| [Godot Editor 3 3.6.3.stable](axe/apps.md) | Android · AXE | ? | ✓ | ARM64. Created a project, opened it in the editor and added a 3D scene. |
| [Godot Engine 4 (release) 4.7.2.stable](axe/apps.md) | Android · AXE | ? | ✓ | ARM64. Created a project and opened it in the 3D editor, with the Vulkan renderer. |
| [Impress Remote 2.6.1](axe/apps.md) | Android · AXE | ? | ? | Opened the page to add a computer. No computer was connected. |
| [Key Mapper 4.7.2-foss](axe/apps.md) | Android · AXE | ? | ? | Opened the list of key maps. The access it needs is not available. |
| [Markor 2026.10.0](axe/apps.md) | Android · AXE | ✓ | ✓ | Created a note and wrote in it. anyOS 0.6.7945 VM (#2218), standard account. Installed and removed through the Store. Completed the introduction and saw the file list after reopening. Saved “test 7945” in QuickNote and read it back on the third app launch. The VM stayed running. |
| [Neo Store 1.3.3](axe/apps.md) | Android · AXE | ? | ? | Opened the setup. No app was installed. |
| [Nextcloud Notes 35.1.0](axe/apps.md) | Android · AXE | ? | ? | Opened the start page. No account was added. |
| [qBitController 2.3.1](axe/apps.md) | Android · AXE | ? | ? | Opened the page to add a server. No server was added. |
| [Tomato 2.0.1](axe/apps.md) | Android · AXE | ? | ✓ | Started a timer, which counted down. |
| [Tower Collector 3.0.2](axe/apps.md) | Android · AXE | ? | ? | Opened its empty start page. There are no mobile networks. |
| [TrackerControl 2026.11.01](axe/apps.md) | Android · AXE | ? | ? | Opened the introduction. Nothing was protected. |
| [Tuta Mail 373.261126.0](axe/apps.md) | Android · AXE | ? | ✗ | Requires WebView, which the Android 14 test build lacks (#2218). Earlier test with WebView — Opened the sign-in page. No sign-in. |
| [Xtra 2.61.1](axe/apps.md) | Android · AXE | ? | ✓ | Opened a live stream from the internet with its chat. |
| [Mahjong Solitaire 1.0.8](axe/apps.md) | Android · AXE | ? | ✓ | Took a first pair of tiles away. |
| [Mahjong Solitaire 1.5.0](axe/apps.md) | Android · AXE | ? | ✓ | Removed pairs of tiles in the first level. |
| [Audio Recorder 2.6.0](axe/apps.md) | Android · AXE | ✓ | ✓ | anyOS 0.5.7397 VM (#2218). Saved a 13.7 s stereo AAC-LC file at 44.1 kHz and started playback. The recording was silent until the simulated microphone was allowed, then contained its 1 kHz tone. A previous test without a microphone recorded silence. In the anyOS 0.6.7943 VM under the installer’s administrator account (#2218), the App Store installed the app. It opened again after a cold start and reached the M4A settings. anyOS 0.6.7945 VM with the administrator account (#2218). Installed from the Store. With Open Camera using the simulated camera, denying line input produced 9.87 s of silence. After a cold boot, a second 9.73 s recording was silent for the first three seconds and contained the simulated 1 kHz tone on both channels after approval. Both files used stereo AAC-LC at 44.1 kHz. In a separate test, terminating the AXE host cleared the recording indicator. On restart, the app requested access again and saved a recording after approval. |
| [Audio Spectrum Analyzer 3.2](axe/apps.md) | Android · AXE | ? | ✓ | Showed a test tone of 1 kHz at 999.9 Hz. |
| [Tuner (Bill Farmer) 1.58](axe/apps.md) | Android · AXE | ? | ✓ | Showed the note of a test tone. After the recording was refused or stopped in anyOS it heard nothing. |
| [Tuner (Michael Moessner) 10.0.0](axe/apps.md) | Android · AXE | ? | ✓ | Showed the note of a test tone. |
| [Voice Recorder (Fossify) 1.7.5](axe/apps.md) | Android · AXE | ? | ✓ | anyOS 0.5.7397 VM (#2218). Saved a 15 s mono AAC-LC file at 48 kHz in Documents, listed it and played it to the end. The simulated microphone tone began after permission. |
| [Fossify Clock 1.6.0](axe/apps.md) | Android · AXE | ? | ✓ | A timer of four seconds ran out, and its notification appeared on the desktop. |
| [Gramophone 1.1.2](axe/apps.md) | Android · AXE | ? | ✓ | Asked for the music of the user, listed the songs with their covers and played one of them. |
| [Fossify Music Player 1.8.6](axe/apps.md) | Android · AXE | ✓ | ✗ | anyOS 0.5.7397 VM (#2218, [#2535](https://github.com/brianmayclone/anyos/issues/2535)). Installed the APK. Opening an M4A directly closed the window. After permission, the library listed the recording but two playback attempts failed in the media session before decoding. A previous test played a tone while minimized. |
| [Diary 1.105](axe/README.md) | Android · AXE | ✓ | ✗ | Requires WebView, which the Android 14 test build lacks (#2218). Earlier test with WebView — Installed from the App Store, opened, removed and installed again. No entry was written. |
| [KC3ICT Ham Study 1.0.1](axe/README.md) | Android · AXE | ? | ? | Opened its page in a separate process and reacted to a click. No question was answered. |
| [Link Clear 1.1.0](axe/README.md) | Android · AXE | ✓ | ? | Installed from an APK, opened and removed again. No link was cleaned. |
| [uNote 1.9.1](axe/README.md) | Android · AXE | ✓ | ✓ | Installed from an APK, wrote a note, and found it again after the app was closed. |
| [508.dev Soundboard 0.3.0](../tests/axe/drive.c) | Android · AXE | ? | ? | Opened in an automatic check, reacted to a tap and to a new window size. Its main task was not tried. |
| [Alarmetrics 2.7.0](../tests/axe/drive.c) | Android · AXE | ? | ? | Opened in an automatic check, reacted to a tap and to a new window size. Its main task was not tried. |
| [Belarusian for AnySoftKeyboard 5.1.6158](../tests/axe/drive.c) | Android · AXE | ? | ? | Opened in an automatic check, reacted to a tap and to a new window size. Its main task was not tried. |
| [Bitcoin Wallet 11.03](../tests/axe/drive.c) | Android · AXE | ? | ? | Opened in an automatic check, reacted to a tap and to a new window size. Its main task was not tried. |
| [Blokish 3.6](../tests/axe/drive.c) | Android · AXE | ? | ? | Opened in an automatic check, reacted to a tap and to a new window size. Its main task was not tried. |
| [Car Coop 1.0.5](../tests/axe/drive.c) | Android · AXE | ? | ? | Opened in an automatic check and followed a new window size. The tap of the check changed nothing. |
| [Change Detection 3.3](../tests/axe/drive.c) | Android · AXE | ? | ? | Opened in an automatic check, reacted to a tap and to a new window size. Its main task was not tried. |
| [Ching Machine 1.19](../tests/axe/drive.c) | Android · AXE | ? | ? | Opened in an automatic check, reacted to a tap and to a new window size. Its main task was not tried. |
| [DbCleaner for Whatsapp 2.0](../tests/axe/drive.c) | Android · AXE | ? | ? | Opened in an automatic check, reacted to a tap and to a new window size. Its main task was not tried. |
| [Duress 1.0.11](../tests/axe/drive.c) | Android · AXE | ? | ? | Opened in an automatic check, reacted to a tap and to a new window size. Its main task was not tried. |
| [Freifunk-Karte 1.5.1](../tests/axe/drive.c) | Android · AXE | ? | ? | Opened in an automatic check and followed a new window size. The tap of the check changed nothing. |
| [Headi - Your headache diary 1.20.0](../tests/axe/drive.c) | Android · AXE | ? | ? | Opened in an automatic check, reacted to a tap and to a new window size. Its main task was not tried. |
| [Health Disconnect 1.2.4](../tests/axe/drive.c) | Android · AXE | ? | ? | Opened in an automatic check, reacted to a tap and to a new window size. Its main task was not tried. |
| [Héméra 1.2.0](../tests/axe/drive.c) | Android · AXE | ? | ? | Opened in an automatic check, reacted to a tap and to a new window size. Its main task was not tried. |
| [Improvement Roll 1.5.1](../tests/axe/drive.c) | Android · AXE | ? | ? | Opened in an automatic check, reacted to a tap and to a new window size. Its main task was not tried. |
| [LaunchTime Homescreen 0.8.6](../tests/axe/drive.c) | Android · AXE | ? | ? | Opened in an automatic check, reacted to a tap and to a new window size. Its main task was not tried. |
| [Lexica 3.13.1](../tests/axe/drive.c) | Android · AXE | ? | ? | Opened in an automatic check, reacted to a tap and to a new window size. Its main task was not tried. |
| [Libre Librivox listener 3.3.0](../tests/axe/drive.c) | Android · AXE | ? | ? | Opened in an automatic check and followed a new window size. The tap of the check changed nothing. |
| [LinCal 1.3.1](../tests/axe/drive.c) | Android · AXE | ? | ? | Opened in an automatic check and followed a new window size. The tap of the check changed nothing. |
| [MinLauncher 0.1.2](../tests/axe/drive.c) | Android · AXE | ? | ? | Opened in an automatic check and followed a new window size. The tap of the check changed nothing. |
| [OpenKuma 0.5.3](../tests/axe/drive.c) | Android · AXE | ? | ? | Opened in an automatic check, reacted to a tap and to a new window size. Its main task was not tried. |
| [Orgzly Revived 1.26.0](../tests/axe/drive.c) | Android · AXE | ? | ? | Opened in an automatic check, reacted to a tap and to a new window size. Its main task was not tried. |
| [Paperless Native 1.4.0](../tests/axe/drive.c) | Android · AXE | ? | ? | Opened in an automatic check, reacted to a tap and to a new window size. Its main task was not tried. |
| [PaperTerm 0.1.2](../tests/axe/drive.c) | Android · AXE | ? | ? | Opened in an automatic check, reacted to a tap and to a new window size. Its main task was not tried. |
| [Persian for AnySoftKeyboard 5.1.6158](../tests/axe/drive.c) | Android · AXE | ? | ? | Opened in an automatic check, reacted to a tap and to a new window size. Its main task was not tried. |
| [Pie Launcher 1.29.0](../tests/axe/drive.c) | Android · AXE | ? | ? | Opened in an automatic check, reacted to a tap and to a new window size. Its main task was not tried. |
| [Port Knocker 1.0.13](../tests/axe/drive.c) | Android · AXE | ? | ? | Opened in an automatic check, reacted to a tap and to a new window size. Its main task was not tried. |
| [ruNNNpe bridge 0.1.6](../tests/axe/drive.c) | Android · AXE | ? | ? | Opened in an automatic check, reacted to a tap and to a new window size. Its main task was not tried. |
| [Simple Frame 2.3](../tests/axe/drive.c) | Android · AXE | ? | ? | Opened in an automatic check, reacted to a tap and to a new window size. Its main task was not tried. |
| [Sound Center 1.3.0](../tests/axe/drive.c) | Android · AXE | ? | ? | Opened in an automatic check, reacted to a tap and to a new window size. Its main task was not tried. |
| [TagMacro 1.2](../tests/axe/drive.c) | Android · AXE | ? | ? | Opened in an automatic check, reacted to a tap and to a new window size. Its main task was not tried. |
| [Termux:Widget 0.15.0](../tests/axe/drive.c) | Android · AXE | ? | ? | Opened in an automatic check, reacted to a tap and to a new window size. Its main task was not tried. |
| [Time Clock 1.0.1](../tests/axe/drive.c) | Android · AXE | ? | ? | Opened in an automatic check and followed a new window size. The tap of the check changed nothing. |
| [VaultPony 2.1.0](../tests/axe/drive.c) | Android · AXE | ? | ? | Opened in an automatic check, reacted to a tap and to a new window size. Its main task was not tried. |
| [VitoshaPokerOdds 2.0](../tests/axe/drive.c) | Android · AXE | ? | ? | Opened in an automatic check, reacted to a tap and to a new window size. Its main task was not tried. |
| [WallApp 1.1.3](../tests/axe/drive.c) | Android · AXE | ? | ? | Started and kept running in an automatic check, which could not tell whether its picture was complete. |
| [whatIwatch 0.1.4](../tests/axe/drive.c) | Android · AXE | ? | ? | Opened in an automatic check, reacted to a tap and to a new window size. Its main task was not tried. |
| [WriteOn: Simple Notepad 1.8](../tests/axe/drive.c) | Android · AXE | ? | ? | Opened in an automatic check and followed a new window size. The tap of the check changed nothing. |
| [YooFree 1.1.0](../tests/axe/drive.c) | Android · AXE | ? | ? | Opened in an automatic check, reacted to a tap and to a new window size. Its main task was not tried. |
| [SyncUp 1.1.20](https://github.com/brianmayclone/anyos/issues/2218) | Android · AXE | ? | ✓ | ARM64. Added a folder that Syncthing then managed, and it was still there after a second start. Exchanging files with another device was not tried. |
| [NFC Radio 1.5.1-fdroid](https://github.com/brianmayclone/anyos/issues/2218) | Android · AXE | ? | ? | ARM64. Created a folder for music. No sound was played, and there are no NFC tags in anyOS. |
| [croc-app 6.7.0](https://github.com/brianmayclone/anyos/issues/2218) | Android · AXE | ? | ? | ARM64. Started and opened its pages. No file was sent. |
| [PillMate 2.1.1](https://github.com/brianmayclone/anyos/issues/2218) | Android · AXE | ? | ✓ | Logged a dose, which was still counted after a second start. Reminders and the camera were not tried. |
| [Leftovers 1.11.1](https://github.com/brianmayclone/anyos/issues/2218) | Android · AXE | ? | ✓ | Entered an expense with a category. The total was still right after a second start. |
| [Traffic Light 4.0](https://github.com/brianmayclone/anyos/issues/2218) | Android · AXE | ? | ✗ | Starts, but needs access to the usage statistics of all apps, which anyOS does not give. |
| [Miroir 3.1](https://github.com/brianmayclone/anyos/issues/2218) | Android · AXE | ? | ✗ | Starts, but cannot share the screen: an Android app may not record it in anyOS. |
| [Open Recorder 1.0.5](https://github.com/brianmayclone/anyos/issues/2218) | Android · AXE | ? | ✗ | Starts, but cannot record: an Android app may not record the screen in anyOS. |
| [HFUT-Schedule 4.22.1.2](https://github.com/brianmayclone/anyos/issues/2218) | Android · AXE | ? | ? | Started and showed its terms. Its main use needs an account of a university. |
| [OpenBible 3.5.1](https://github.com/brianmayclone/anyos/issues/2218) | Android · AXE | ? | ✓ | Downloaded its index and a translation, read two chapters and kept the place for the next start. Not installed through the App Store in this test. |
| [phiola 2.17](https://github.com/brianmayclone/anyos/issues/2218) | Android · AXE | ? | ✓ | ARM64. Recorded sound, found the file in the folder of recordings and played it. |
| [AndBible: Bible Study 6.0.1295](axe/apps.md) | Android · AXE | ? | ✓ | Loaded the catalog from the internet, installed the Luther Bible of 1912 and scrolled in it. |
| [Easy Diary 1.4.363.202612220](axe/apps.md) | Android · AXE | ? | ✓ | Wrote an entry, it was still there after the second start. |
| [Fossify Documents 1.3.0](axe/apps.md) | Android · AXE | ? | ✓ | Created a text file with the save dialog of anyOS and wrote in it. The file has the text in anyOS, too. |
| [Ghost Commander 1.64.2b6](axe/apps.md) | Android · AXE | ? | ✓ | Went through the folders of the app and created a new one, it was still there after the second start. |
| [Koler 1.7.0](axe/apps.md) | Android · AXE | ? | ? | Opened. It makes phone calls and shows contacts, AXE has neither. The app gets no access and says so. |
| [Money Manager Ex 5.6.3-release](axe/apps.md) | Android · AXE | ? | ✓ | Created a database and an account and booked an expense, the balance was right after the second start. |
| [Myne 5.2.0](axe/apps.md) | Android · AXE | ? | ✓ | Downloaded a book from its catalog and opened it in the built-in reader. |
| [Photok 3.12.0](axe/apps.md) | Android · AXE | ? | ✓ | Created a safe with a test password, unlocked it after the second start, imported a picture and showed it. |
| [Album Jigsaw Puzzle 0.5.0](axe/apps.md) | Android · AXE | ? | ✓ | Opened a folder with a picture, made a puzzle of it and moved pieces to the board with the mouse. |
| [Braincup 3.9.1](axe/apps.md) | Android · AXE | ? | ✓ | Solved the first task of the daily challenge. |
| [Brixy 1.0.0](axe/apps.md) | Android · AXE | ? | ✓ | Slid the first two blocks out of the board. |
| [Bubble Shooter 1.0.2](axe/apps.md) | Android · AXE | ? | ✓ | Aimed with the mouse and popped a whole row. |
| [Calculator M3 1.9.0](axe/apps.md) | Android · AXE | ? | ✓ | Multiplied two numbers. In the small window of a low screen the keys leave no room for the result, a larger window shows it. |
| [Calendula 3.0.0](axe/apps.md) | Android · AXE | ? | ✗ | Opened, but it shows the calendar of Android, which AXE does not have. It stops at the question for access. |
| [Daylight 1.9.0](axe/apps.md) | Android · AXE | ? | ✓ | Rated the day, the entry was still there after the second start. |
| [Dispensa 0.1.25-fdroid](axe/apps.md) | Android · AXE | ? | ✓ | Changed the number of a product in the pantry and saved it. |
| [Flex 2.2.54](axe/apps.md) | Android · AXE | ? | ✓ | Flutter. Added a training set, it was still there after the second start. |
| [Fractal Forge 1.2.2](axe/apps.md) | Android · AXE | ? | ✓ | Opened the Mandelbrot set and zoomed into it with the mouse wheel. |
| [Grit 6.5.6](axe/apps.md) | Android · AXE | ? | ✓ | Added a task, it was still there after the second start. |
| [PaperCraft 0.14.4](axe/apps.md) | Android · AXE | ? | ✓ | Created a notebook, opened it after a new start and drew a line with the mouse. |
| [PennyWise 2.29.0](axe/apps.md) | Android · AXE | ? | ✓ | Booked an expense by hand, it was still there after the second start. It cannot read bank messages, AXE has no SMS. |
| [Principia 2026.12.18](axe/apps.md) | Android · AXE | ? | ✓ | 3D. Loaded a community level from the internet and moved the robot in the rain. |
| [TacticMaster 1.0.46](axe/apps.md) | Android · AXE | ? | ✓ | Played the right first move of a chess puzzle, the computer answered. |
| [Time Tracking 1.7.0](axe/apps.md) | Android · AXE | ? | ✓ | Checked in for work, the day shows the time. |
| [Word Hunter Pocket 1.2.7](axe/apps.md) | Android · AXE | ? | ✗ | Requires WebView, which the Android 14 test build lacks (#2218). Earlier test with WebView — Opened a German book and looked at a word in it. The first page takes about ten seconds. |
| [40C3 Schedule 2.0.1](axe/apps.md) | Android · AXE | ? | ✓ | Loaded the timetable of the congress and opened a talk. |
| [GrooveForge 4.2.0](axe/apps.md) | Android · AXE | ? | ✓ | Flutter. Played notes on the keyboard with the mouse, they were in the recorded sound. |
| [JustChess 2.5](axe/apps.md) | Android · AXE | ✓ | ✓ | anyOS 0.6.7945 VM (#2218), standard account. Installed from the Store. Moved a pawn from e2 to e4. Reopening showed the start page. The Store confirmed removal. |
| [King Pong 2.0.1](axe/apps.md) | Android · AXE | ? | ✗ | Requires WebView, which the Android 14 test build lacks (#2218). Earlier test with WebView — The menu works and the campaign starts, but the field with ball and rackets remains black. It draws on a canvas with `desynchronized`, which AXE cannot show yet. |
| [LibreCrate 0.7.0](axe/apps.md) | Android · AXE | ? | ✓ | Set a password, added a PDF to the encrypted vault and showed it. |
| [Linux Command Library 4.9.3](axe/apps.md) | Android · AXE | ? | ✓ | Searched for a command and got the list of matches. |
| [Minimal Primitives 0.5.24](axe/apps.md) | Android · AXE | ? | ✗ | Requires WebView, which the Android 14 test build lacks (#2218). Earlier test with WebView — 3D in a web page. Solved a level of Towers, uncovered fields of the minesweeper on a sphere and turned it with the mouse. |
| [Offline Currency Converter 0.8.4](axe/apps.md) | Android · AXE | ? | ✓ | Loaded current rates and converted 25 dollars into euros. |
| [Open Keep 6.6.0](axe/apps.md) | Android · AXE | ? | ✗ | Requires WebView, which the Android 14 test build lacks (#2218). Earlier test with WebView — Wrote a note, it was still there after the second start. |
| [PeerTube 3.1.0](axe/apps.md) | Android · AXE | ? | ✓ | Flutter. Listed platforms and played a video with picture and sound. The picture needs AXE from 28 December 2026 and was checked with software drawing and with a virtual graphics card. |
| [RapidSplit 4.2.4](axe/apps.md) | Android · AXE | ? | ✗ | Requires WebView, which the Android 14 test build lacks (#2218). Earlier test with WebView — Web page. Loaded the example tour, looked at its stages, the cost of each car and who pays whom. |
| [Simple Text Editor 1.31.5](axe/apps.md) | Android · AXE | ? | ✓ | Wrote a text and saved it through the file dialog of anyOS. |
| [XFiles 1.8.0](axe/apps.md) | Android · AXE | ? | ✓ | Created a folder, searched for a file and went through the storage. |
| [Z2Term 1.2.144](axe/apps.md) | Android · AXE | ? | ✓ | Ran commands and pipes in the shell of Android, wrote a file and read it again. Its download of a Linux system was not tried. |
| [Agora 2.4.1](axe/apps.md) | Android · AXE | ? | ? | Went through the introduction to the chat. Asking a question needs a key of an AI service, which was not tried. |
| [ArrowLoop 3.4.0](axe/apps.md) | Android · AXE | ? | ✗ | Remains at reading its settings. It brings a server as a separate static ARM64 program, which AXE cannot translate yet. |
| [BeatBridge 1.0.89](axe/apps.md) | Android · AXE | ? | ✗ | Closes itself at once with a message, because AXE offers no Bluetooth to apps. |
| [Clock You 13.0](axe/apps.md) | Android · AXE | ✓ | ✓ | anyOS 0.6.7945 VM (#2218), standard account. Installed from the Store. Reopened the app. In a follow-up test the stopwatch ran and paused at 4.78 s. Accuracy was not measured. The Store confirmed removal. |
| [Cofi 1.22.3](axe/apps.md) | Android · AXE | ? | ✓ | Started the timer of a coffee recipe, it went on to the next step by itself. |
| [Cryptomator 3.2.0](axe/apps.md) | Android · AXE | ? | ? | Went through the welcome pages. Creating a vault needs a license or the trial, which was not started. |
| [KnightLoader 3.2.2](axe/apps.md) | Android · AXE | ? | ? | Opened its start page. It needs a server of its own for downloads. |
| [Suntimes Calendars 0.7.1](axe/apps.md) | Android · AXE | ? | ? | Opened. It is an addition to the app Suntimes, which was not installed. |
| [Thenfold 0.0.16-alpha.2](axe/apps.md) | Android · AXE | ? | ✓ | Wrote a diary entry, it was still there after the second start. |
| [Denaro 2.13.1](axe/apps.md) | Android · AXE | ? | ✓ | Added an account with a balance. |
| [Léon - The URL Cleaner 76](axe/apps.md) | Android · AXE | ? | ✓ | Removed the tracking part of an address. |
| [MeteoCompare 1.28.0](axe/apps.md) | Android · AXE | ? | ✓ | Searched a town and compared the forecasts of nine weather models. |
| [PilcrowMD 1.1.7](axe/apps.md) | Android · AXE | ? | ✓ | Wrote a Markdown file, showed it formatted and saved it to the folder of the user. |
| [Plees Tracker 26.8.3](axe/apps.md) | Android · AXE | ? | ✓ | Started and stopped a sleep, it appears in the list. |
| [ScoreHub 1.22.0](axe/apps.md) | Android · AXE | ? | ? | Listed its games and opened one. No game was scored. |
| [Scottish Tides 0.1.10](axe/apps.md) | Android · AXE | ? | ✓ | Showed the tides of a harbour for the day. |
| [Sleep Noise 1.2.0](axe/apps.md) | Android · AXE | ? | ✓ | Played a noise, it was in the recorded sound. Stopped it. |
| [AgePony 5.4.1](axe/apps.md) | Android · AXE | ? | ? | Created a vault with a password. Nothing was encrypted with it. |
| [CountAway 1.3.0](axe/apps.md) | Android · AXE | ? | ✓ | Added an event, the list counts the days to it. |
| [Cubit 1.11.2](axe/apps.md) | Android · AXE | ? | ✓ | Played the first cube in 3D, free arrows left it and blocked ones bounced back. |
| [Elite Memo Pro 1.3.0-alpha03](axe/apps.md) | Android · AXE | ? | ✓ | Wrote a note and saved it. |
| [LimeLog 1.24.1](axe/apps.md) | Android · AXE | ? | ✗ | Requires WebView, which the Android 14 test build lacks (#2218). Earlier test with WebView — Opened as a guest up to the choice of the language. No training was recorded. |
| [Notes Tech 3.8.0](axe/apps.md) | Android · AXE | ? | ✓ | Wrote a note, it is saved and shown. |
| [Twig 1.19.1](axe/apps.md) | Android · AXE | ? | ? | Showed the folders of the app memory. It is not clear if a new folder was made. |
| [4MyTravels 1.1.4](axe/apps.md) | Android · AXE | ? | ✓ | Created a trip, it is in the list. |
| [Drinkable 1.61.0](axe/apps.md) | Android · AXE | ? | ✗ | Requires WebView, which the Android 14 test build lacks (#2218). Earlier test with WebView — Chose metric units and opened a recipe with picture and amounts. |
| [Episteme 1.0.62-oss](axe/apps.md) | Android · AXE | ? | ✓ | Opened a PDF from the folder of the user and showed its page. |
| [Fence! 2.31](axe/apps.md) | Android · AXE | ? | ? | Showed its table for a round in a wide window. No result was entered. |
| [FingerList 1.2.3](axe/apps.md) | Android · AXE | ? | ? | Asked for the address of a finger server. None was tried. |
| [Jotdown 3.7.0-FOSS](axe/apps.md) | Android · AXE | ? | ✓ | Added a PDF from the folder of the user, it is on the shelf with its first page. |
| [Just Delete Me 3.6](axe/apps.md) | Android · AXE | ? | ? | Showed its list of websites. No link was opened. |
| [MPx Player 2.8.24](axe/apps.md) | Android · AXE | ? | ? | Opened and asked for the videos of the user. Nothing was played. |
| [PipePipe 5.7.1](axe/apps.md) | Android · AXE | ? | ✓ | Showed the suggestions and played a live stream. |
| [Thirukural Daily 1.3.1](axe/apps.md) | Android · AXE | ? | ✓ | Showed the verse of the day in Tamil script. |
| [Zazen Meditation Timer 3.2.5](axe/apps.md) | Android · AXE | ? | ✓ | Started a meditation, the bell was in the recorded sound. |
| [Agenda Tech 1.6.0](axe/apps.md) | Android · AXE | ? | ✓ | Added an appointment, it was in the agenda. |
| [Caravella 2.7.1](axe/apps.md) | Android · AXE | ? | ✓ | Flutter. Created a group, added an expense of 12 euros and saw the new total. |
| [Constanza 1.2.1](axe/apps.md) | Android · AXE | ? | ✓ | Added a habit, it was in the list of today. |
| [Drift 1.2.1](axe/apps.md) | Android · AXE | ? | ✓ | Added a news feed over the network and read an entry. |
| [Freqcast 3.24.0](axe/apps.md) | Android · AXE | ? | ✗ | anyOS 0.5.7397 VM (#2218, [#2536](https://github.com/brianmayclone/anyos/issues/2536)). Saved a local AAC station but reported a network error before requesting the audio in the isolated guest. An earlier online test played an Internet station. |
| [Pocket Prose 0.3](axe/apps.md) | Android · AXE | ? | ✓ | Chose a folder of anyOS and wrote a text, the file was in the folder afterwards. |
| [PriceGrab 0.1.17](axe/apps.md) | Android · AXE | ? | ✓ | Compared two offers and got the cheaper one per kilogram. |
| [Remember 1.32.0](axe/apps.md) | Android · AXE | ? | ✓ | Wrote a note, it was still there after the second start. |
| [Rowtine 1.5.3](axe/apps.md) | Android · AXE | ? | ✗ | Requires WebView, which the Android 14 test build lacks (#2218). Earlier test with WebView — Chose a folder, followed the example instructions, ticked off a row and started the timer. |
| [Yumi Co. Radio 1.1.2312](axe/apps.md) | Android · AXE | ? | ✓ | Played the station and changed the sound with the equalizer. Needs AXE from 28 December 2026, it crashed at random before. |
| [BoxingClock 1.1.0](axe/apps.md) | Android · AXE | ? | ✓ | Started a workout, the countdown went over into the first round. The bell was not heard. |
| [Caffeine Health 3.0.0](axe/apps.md) | Android · AXE | ? | ? | Finished the introduction and opened the overview. No drink was added yet. In a low window the first button is cut off. |
| [Converter NOW 4.7.0](axe/apps.md) | Android · AXE | ✓ | ✓ | anyOS 0.6.7945 VM (#2218), standard account. Installed from the Store. Converted 1 km to 1,000 m and reopened the app. Only length was tested. The Store confirmed removal. |
| [Copypus 1.8.0](axe/apps.md) | Android · AXE | ? | ✓ | Added an entry by hand, it was in the history. |
| [Drink Water! 1.5.0](axe/apps.md) | Android · AXE | ? | ✓ | Added a glass of water, the total and the list changed. |
| [FluxNews 3.0.0](axe/apps.md) | Android · AXE | ? | ? | Asks for a Miniflux server first. None was available. |
| [GeauxWeather 1.0.25](axe/apps.md) | Android · AXE | ? | ✗ | Requires WebView, which the Android 14 test build lacks (#2218). Earlier test with WebView — Searched for a city and got its current weather and the curve of the day. |
| [InterTune 0.13.7](axe/apps.md) | Android · AXE | ? | ? | Finished the introduction and loaded the start page with pictures. No song was played. |
| [Life RPG 1.0.1](axe/apps.md) | Android · AXE | ? | ✓ | Finished the introduction and added a task to the list. |
| [MapFlip 1.5.6](axe/apps.md) | Android · AXE | ? | ✓ | Turned a link of Apple Maps into coordinates. |
| [News Provider 2.7.0](axe/apps.md) | Android · AXE | ? | ✓ | Added a news feed over the network and read an entry. |
| [Office Break 0.10.0](axe/apps.md) | Android · AXE | ? | ✓ | Chose the kind of breaks and started the timer. |
| [S File Encryptor 3.2.1](axe/apps.md) | Android · AXE | ? | ? | Confirmed its notice and opened the main page. No file was encrypted. |
| [SportWetter 0.9.1](axe/apps.md) | Android · AXE | ? | ✓ | Searched for a city, it showed warnings and a rating for running. |
| [SynSound 1.0.10](axe/apps.md) | Android · AXE | ? | ✗ | Requires WebView, which the Android 14 test build lacks (#2218). Earlier test with WebView — Opened the equalizer page. No sound was recorded or changed. |
| [Transistor 4.3.11](axe/apps.md) | Android · AXE | ? | ✓ | anyOS 0.5.7397 VM (#2218). Saved a local live AAC station and played it again after restarting the app. Android’s decoder ran both times. The capture confirmed 440 Hz on the left and 880 Hz on the right. |
| [TuneFriend 2.49](axe/apps.md) | Android · AXE | ? | ✗ | Requires WebView, which the Android 14 test build lacks (#2218). Earlier test with WebView — Asks for a music server first. None was available. |

## macOS apps

**MXE · Beta** · [State and limits](mxe/README.md)

A run on 27 December 2026 used Audacity, Firefox, KeePassXC, MacVim and Transmission again. All passed, Firefox as Intel code, the others as ARM64 code.

| Software | Platform | Installable | Usable | What worked or stopped the test |
|---|---|:---:|:---:|---|
| [Alacritty 0.17.0](https://github.com/brianmayclone/anyos/issues/2224) | macOS · MXE | ? | ? | Universal DMG, anyOS 0.5.7397 and 0.6.7900 VMs with updated MXE. Surf and Finder both opened the [installer](mxe/README.md#checking-downloads). Cancelled at the administrator prompt. Installation and launch remain untested. |
| [Audacity 4.0.2](../tests/compat/mxe_audacity.py) | macOS · MXE | ? | ✓ | ARM64 (translated) and Intel. Generated a tone, played it without gaps and exported it as AIFF. The waveform of a clip stays empty. The ARM64 version also [recorded](../tests/compat/mxe_audacity_record.py) a tone from a synthetic microphone and played it. Plug-ins do not work, the update and account functions are untested. |
| [bat 0.27.0](../tests/compat/mxe_guest.py) | macOS · MXE | ? | ✓ | Intel, command line. Printed a file. |
| [Cyberduck 9.7.0](../tests/compat/mxe_cyberduck.py) | macOS · MXE | ? | ✓ | ARM64 (translated), with its own Java. Connected to an FTP server, listed a folder, renamed a file, downloaded another and quit. The checksum of the file matched. Encrypted connections, uploads, cloud storage, Bonjour and dragging files out are untested or missing; passwords are forgotten when it quits. |
| [darktable 5.8.0](../tests/compat/mxe_darktable.py) | macOS · MXE | ? | ✓ | ARM64 (translated). `darktable-cli` developed a JPEG, which was compared with the source; the window opened the photo in the darkroom, switched a module on and quit. When it is started with a photo, darktable itself rarely stops: its scripts touch the window before the main loop runs. Raw files, OpenCL and the functions with neural networks are untested. |
| [DaVinci Resolve 21.2.2](https://github.com/brianmayclone/anyos/issues/2224) | macOS · MXE | ✓ | ✓ | Free edition, ARM64 (translated) and Intel. Its package installed the four programs and the files that all users share. Imported clips, cut a timeline, saved the project, opened it again after a restart and exported it as H.264 with sound. The Intel half does the same without translation and starts from the launcher. In a virtual machine that shares a graphics card, all pages open and clips play on the Color page, not always at full speed. On the Cut page, clips in DNxHR and ProRes play at full speed with sound, seven minutes in a loop without growing memory. Without a graphics card, playback stutters and the sound has gaps. No real computer was tried. |
| [DB Browser for SQLite 3.13.1](../tests/compat/mxe_sqlitebrowser.py) | macOS · MXE | ✓ | ✓ | ARM64 (translated). The disk image installed with a double click in Downloads, on a system updated from 0.5.6640 to 0.5.6893. Opened a database, ran a statement, saved, quit, opened it again and printed the table on a test printer. Encrypted databases, plots, import and export, and the online part (its TLS library does not start) are untested or missing. |
| [draw.io 33.0.9](https://github.com/brianmayclone/anyos/issues/2224) | macOS · MXE | ✓ | ✓ | ARM64 (translated), built with Electron. Drew a labelled shape and saved the diagram. It closes without an error, also with the keyboard. Export, printing and plug-ins are untested. |
| [fd 10.5.2](../tests/compat/mxe_guest.py) | macOS · MXE | ? | ✓ | Intel, command line. Found a file by its name and started a command with it. |
| [Firefox 162.0.2](../tests/compat/mxe_firefox.py) | macOS · MXE | ✓ | ✓ | Intel and ARM64 (translated); anyOS picks the Intel code of the package. Installed from the disk image in Finder. Took text in a page, downloaded 8 MB with a matching checksum, played a tone, quit and kept the data of the page for the next start. Passed with 2 GB of memory (Intel) and 6 GB (ARM64, which ran out of memory with 3 GB). The ARM64 code also opened Wikipedia and heise.de. The sandbox of Firefox is on. WebAssembly runs. Chinese, Japanese and Korean text shows boxes, because anyOS has no font for it; with such a font in `~/Library/Fonts` it should appear, which was only tested outside anyOS. Video, printing, extensions, updates and Firefox accounts are untested. |
| [GIMP 3.2.8](../tests/compat/mxe_gimp.py) | macOS · MXE | ? | ✓ | ARM64 (translated). Made an image, painted with the brush, saved it as XCF, exported it as PNG and quit. The first start takes about two minutes. Filters, fonts, scripts and printing are untested. |
| [GitHub CLI 2.108.0](../tests/compat/mxe_guest.py) | macOS · MXE | ? | ? | Intel, command line. Only its version was shown. Sign-in and requests are untested. |
| [HandBrake 1.12.0](../tests/compat/mxe_handbrake.py) | macOS · MXE | ? | ✓ | ARM64 (translated). Opened a video, converted it with the preset Fast 1080p30 (x264, AAC) and quit; picture and loudness of the result were compared with the source. The preview player, hardware encoders and discs are untested. |
| [Inkscape 1.4.4](../tests/compat/mxe_inkscape.py) | macOS · MXE | ? | ✓ | ARM64 (translated). The command turned a drawing into PNG and PDF, with the text and its font. In the window a rectangle was drawn and saved. The first window is low and has to be enlarged. Extensions, tracing and printing are untested. |
| [Joplin 3.7.27](https://github.com/brianmayclone/anyos/issues/2224) | macOS · MXE | ✓ | ✓ | ARM64 (translated), built with Electron. Made a notebook and a note; both were there after the next start. Synchronisation, attachments and the web clipper are untested. |
| [jq 1.8.2](../tests/compat/mxe_guest.py) | macOS · MXE | ? | ✓ | Intel, command line. Sorted, calculated and read a field from JSON. |
| [KeePassXC 2.8.0](../tests/compat/mxe_keepassxc.py) | macOS · MXE | ? | ✓ | ARM64 (translated) and Intel. Created a database, added an entry, saved, locked and opened it again. Browser integration, automatic typing and security keys are untested. |
| [LibreOffice 26.8.4](../tests/compat/mxe_libreoffice.py) | macOS · MXE | ? | ✓ | ARM64 (translated). Writer: went through the first start, took a line of text, saved it as ODT in the file dialog of anyOS and quit. The other programs of the package, opening files, printing, macros and extensions are untested. |
| [Logseq 2.0.4](https://github.com/brianmayclone/anyos/issues/2224) | macOS · MXE | ✓ | ✓ | ARM64 (translated). An earlier installation succeeded. In an anyOS 0.5.7732 VM with updated MXE AppKit, wrote two lines in the Demo journal and reopened Logseq. Both lines were still there. MXE offers no spelling suggestions. Sync is untested. Checked the Store listing in a separate 0.5.7397 VM with the updated catalog. |
| [LosslessCut 3.70.2](https://github.com/brianmayclone/anyos/issues/2224) | macOS · MXE | ✓ | ✓ | ARM64 (translated), built with Electron. Opened an H.264 video, cut eight seconds out of it and exported them. Other formats and joining clips are untested. |
| [MacVim 9.2.1252](../tests/compat/mxe_macvim.py) | macOS · MXE | ? | ✓ | ARM64 (translated) and Intel. Wrote, replaced and saved text, read the output of a shell command and scrolled a longer file. Update checks were off. Tabs, printing and plug-ins are untested. |
| [MarkText 0.24.0](https://github.com/brianmayclone/anyos/issues/2224) | macOS · MXE | ✓ | ✓ | ARM64 (translated), built with Electron. Wrote formatted text and saved it as Markdown. Export and printing are untested. |
| [MuseScore Studio 4.7.8](../tests/compat/mxe_musescore.py) | macOS · MXE | ? | ✓ | ARM64 (translated). Opened a MusicXML file, played it (all eight recorded notes were right) and quit. The online services and additional sounds are untested. |
| [Nextcloud 35.0.7](mxe/README.md) | macOS · MXE | ? | ? | Intel. The sign-in page opened. No server was connected, so syncing is untested. Its extension for the file manager needs Swift, which MXE does not have yet. |
| [OBS Studio 33.0.3](https://github.com/brianmayclone/anyos/issues/2365) | macOS · MXE | ✓ | ✓ | ARM64 (translated) and Intel. Installed from the App Store (ARM64) and from both disk images in Finder. Recorded a color and the microphone, after a question of anyOS, for half a minute to MOV without a gap in the sound; the ARM64 version also recorded a video file with its sound. Video Player plays the result. Up to 6 percent of the pictures came late in a virtual machine without a graphics card, and 44 percent in one recording while the computer was overloaded. Text stays invisible, because the font Helvetica is not found. The screen, windows, the sound of other programs and cameras cannot be recorded yet. |
| [pandoc 3.15](../tests/compat/mxe_pandoc.py) | macOS · MXE | ? | ✓ | ARM64 (translated). Turned Markdown with a table and a formula into HTML, DOCX and EPUB. |
| [QOwnNotes 26.12.11](https://github.com/brianmayclone/anyos/issues/2224) | macOS · MXE | ✓ | ✓ | Universal program, used with its Intel half. Wrote a note, it was there after the next start. The keychain does not answer it yet, so it keeps passwords with its own encryption. Nextcloud and the browser extension are untested. |
| [rclone 1.76.1](https://github.com/brianmayclone/anyos/issues/2224) | macOS · MXE | ? | ✓ | ARM64 (translated), command line. Downloaded a file over HTTPS, refused a server with an expired certificate, copied a folder with blanks and umlauts in its name and compared both copies. Cloud storage and mounting are untested. |
| [Rectangle 2.0.7](https://github.com/brianmayclone/anyos/issues/2224) | macOS · MXE | ? | ✗ | Intel. Does not start: it needs the Swift runtime and SwiftUI, which MXE does not have yet. |
| [ripgrep 16.0.0](../tests/compat/mxe_guest.py) | macOS · MXE | ? | ✓ | Intel, command line. Searched a file and a folder. |
| [Shotcut 26.11.15](https://github.com/brianmayclone/anyos/issues/2224) | macOS · MXE | ✓ | ✓ | ARM64 (translated). Played a video with sound in the preview, put it on the timeline and exported 20 seconds as MP4 in 7 seconds. The preview uses Metal. Filters, titles and recording are untested. |
| [TextMate 2.0.23](../tests/compat/mxe_textmate.py) | macOS · MXE | ? | ✓ | ARM64 (translated). Opened a C file with colours, moved with shortcuts of the Mac, typed, saved, quit and opened it again. Windows with web pages (HTML output, help) are missing; bundles that run commands, the file browser and printing are untested. |
| [Transmission 4.1.5](../tests/compat/mxe_transmission.py) | macOS · MXE | ? | ✓ | ARM64 (translated) and Intel. Added a torrent, downloaded 2 MB from a web seed, paused it from the context menu and quit. The checksum of the file matched. Trackers and peers are untested. |
| [UltiMaker Cura 5.14.1](https://github.com/brianmayclone/anyos/issues/2224) | macOS · MXE | ✓ | ? | ARM64 (translated). Starts up to its user agreement, which was not accepted in the test. Loading and slicing a model is untested. |
| [VLC 3.0.24](../tests/compat/mxe_vlc.py) | macOS · MXE | ? | ✓ | ARM64 (translated). Played videos in H.264 and MPEG-4 with AAC sound: the picture moved and the sound card recorded the tone without a gap. Full screen, streams, discs and the browser for media servers are untested. |
| [VSCodium 1.143.17232](https://github.com/brianmayclone/anyos/issues/2224) | macOS · MXE | ✓ | ✓ | ARM64 (translated), built with Electron. Wrote and saved a file and used the terminal inside the editor. Give it 8 GB of memory, with 6 GB it can lose its picture. Extensions, debugging and Git are untested. |

## Test environments

The [desktop and game checks](https://github.com/brianmayclone/anyos/issues/1991) used private snapshots of x86-64 build `ed7c0327fb4e`. [Krita and Warzone](lxe/everyday-apps.md#larger-applications-and-games) ran as a standard Linux user. [OpenTTD and Godot](wxe/everyday-apps.md#additional-applications-and-games) used portable Windows builds. Godot needed the project directory as its working directory and used Vulkan through Venus.

The [AirSim Windows captures](wxe/directx.md#airsim-blocks-on-win64-1990) used build `7d95e555d8aa` with private WXE builds. UE4 selected the NVIDIA GeForce RTX 5090 through Venus for both runs. The guest also exposed VirGL. Use the matching serial log to verify which adapter the engine selected and require all 1,500 frames before excluding the first 500.

```sh
python3 tests/compat/airsim_frames.py frames.csv --expected-frames 1500 --warmup 500 --render-log verify.log
```

## Updating this page

[How we choose and test everyday apps](desktop-app-testing.md)

1. Reproduce the task on a [shared guest baseline](compat-vms.md). Record the commit, app version, package source, graphics backend and any extra drivers or diagnostic flags.
2. [Find or open an issue](https://github.com/brianmayclone/anyos/issues). Describe the last successful action and the first failure. Keep credentials, private paths, raw logs and third-party packages out of the report.
3. Update the two marks independently. Verify saved output by reopening it. Check the [Store catalog](../apps/store/catalog.tsv) and the subsystem guide for stale claims, then update the review date.
4. Run `python3 tests/compat/app_counts.py --write` to refresh counts. Run without `--write` to verify them and see the separate installation and task totals.
