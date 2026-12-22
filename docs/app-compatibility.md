# App compatibility on anyOS

[Back to anyOS](../README.md) · [Linux](#linux-apps) · [Developer tools](#developer-and-container-tools) · [Windows](#windows-apps) · [Android](#android-apps) · [Report a result](#updating-this-page)

**126 app and platform combinations** · 89 Linux · 31 Windows · 6 Android

Reviewed 21 December 2026 on x86-64 development builds. See [native anyOS apps](applications.md) for software that ships with the desktop.

Find the **edition** you want to run. The same application can have very different results on Linux and Windows. Each row describes the task tested in an anyOS guest. Some tests used a newer driver or runtime than the latest release.

| Mark | Installable | Usable |
|:---:|---|---|
| **✓** | The package or installer put the app in place on anyOS. | The task in the last column worked. Other features may be missing. |
| **✗** | Setup hit a confirmed blocker. | A known failure prevented the task. |
| **?** | Unverified, bundled, portable or supplied as an extracted directory. | Only startup was checked, or the result is still inconclusive. |

A portable program can earn **? / ✓**. A working installer can earn **✓ / ✗**. Links lead to test procedures, results or open issues. The [Store catalog](../apps/store/catalog.tsv) describes availability separately. You may need to supply an installer, license or additional runtime.

The [Linux](lxe/everyday-apps.md) and [Windows](wxe/everyday-apps.md) test records include launch results and remaining UI issues. [Applications inside AVM](avm/everyday-apps.md) run under a guest OS and are counted separately.

## Linux apps

**LXE · Beta** · [Set up Linux](lxe/README.md#setting-up-lxe) · [App Store](app-store.md#installing-software)

| Software | Platform | Installable | Usable | What worked or stopped the test |
|---|---|:---:|:---:|---|
| [0 A.D. 28](https://github.com/brianmayclone/anyos/issues/1185) | Linux · LXE | ? | ✓ | Played [Acropolis Bay](../assets/screenshots/anyos-0ad-lxe.png) and moved a worker with VirGL. [Edge artifacts](https://github.com/brianmayclone/anyos/issues/1327) were reported. |
| [AirSim Blocks 1.8.1](lxe/vulkan.md#airsim-blocks-on-lxe) | Linux · LXE | ? | ✓ | Switched drone cameras in UE4. The optional Venus driver reached 48 FPS at 800×600 without audio. |
| [Atril 1.26.0-2+deb12u4](https://github.com/brianmayclone/anyos/issues/1947) | Linux · LXE | ✓ | ✓ | Displayed a two-page PDF and navigated to the second page. The page counter and color marker matched. |
| [Audacity](../tests/compat/audacity.py) | Linux · LXE | ✓ | ✓ | Played, cut and exported PCM WAV. [Recording](lxe/cli.md#audacity) remains unverified. The plug-in helper can fault on exit. |
| [Blender 3.4.1](../tests/compat/blender.py) | Linux · LXE | ✓ | ✓ | Edited a scene and rendered it with Cycles on the CPU. Saved and reopened a scaled cube using [VirGL](https://github.com/brianmayclone/anyos/issues/1995). |
| [Caja 1.26.1-1+deb12u1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Renamed a file in place and preserved the extension. |
| [ChatGPT Desktop](https://github.com/brianmayclone/anyos/issues/20) | Linux · LXE | ✓ | ? | Sign-in screen verified. Account access and chat untested. |
| [Claude Desktop](lxe/vendor-desktops.md) | Linux · LXE | ✓ | ? | Welcome screen and cookie choices verified. Sign-in untested. |
| [DaVinci Resolve Free 21.2.2](lxe/grid.md#davinci-resolve-free) | Linux · LXE | ✓ | ✗ | Created a persistent timeline in the [editor](../assets/screenshots/anyos-resolve-editor.png) with shared graphics and Grid. [First-frame rendering failed](https://github.com/brianmayclone/anyos/issues/596). Playback and export are open. |
| [DB Browser for SQLite](lxe/README.md#desktop-applications) | Linux · LXE | ✓ | ✓ | Imported CSV, ran SQL, reopened a committed row and checked database integrity. |
| [Diffuse 0.7.7-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Highlighted the first difference in two panes with python3-distutils installed. |
| [Engrampa 1.26.0-1+deb12u2](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Extracted a TAR file. The document hash matched. |
| [Evince 43.1-2+deb12u1](https://github.com/brianmayclone/anyos/issues/1947) | Linux · LXE | ✓ | ✓ | Navigated to page two of a PDF and back. The rendered color markers matched both pages. |
| [Eye of GNOME 43.2-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Switched images with the arrow keys and returned to the original. The updated launcher exited cleanly. |
| [FeatherPad 1.3.5-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Typed, saved and reopened a new document. The shell confirmed the contents. |
| [feh](../tests/compat/linux_gui.md) | Linux · LXE | ✓ | ✓ | Viewed images and navigated with the keyboard. |
| [File Roller 43.0-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Extracted four TAR members and checked sizes and three hashes. The Dock showed a placeholder icon. |
| [FileZilla 3.63.0-1+deb12u3](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Reopened an FTP profile with password storage disabled. No server connection was tested. |
| [Firefox ESR](../assets/screenshots/anyos-firefox-lxe.png) | Linux · LXE | ✓ | ✓ | Loaded a local page and accepted keyboard input. Firefox reported reduced protection. |
| [galculator 2.1.4-1.2](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Calculated 7 × 6 and displayed 42. |
| [Geany 1.38-1+b1](https://github.com/brianmayclone/anyos/issues/1947) | Linux · LXE | ✓ | ✓ | Opened a file from Mousepad, added a second line and saved. Both lines were verified in Mousepad and on disk. |
| [gedit 44.2-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Saved and reopened UTF-8 text. The updated X11 display accepted Bell requests and the editor exited cleanly. |
| [Geeqie 1:2.0.1-8+b1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Browsed copies in the temporary directory. Originals under `/opt` showed broken-image symbols. |
| [GHex 43.1-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Changed the first byte from 0x73 to 0x53 using [XInput2](https://github.com/brianmayclone/anyos/issues/1961), saved and reopened the file. |
| [GIMP 2.10](lxe/cli.md#gimp) | Linux · LXE | ✓ | ✓ | [Opened an image](../assets/screenshots/anyos-gimp-lxe.png). Editing and export remain unverified. |
| [GNOME 2048 3.38.2-3](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Combined two tiles and scored four points. The full board fit above the Dock at 1024 × 768. |
| [GNOME Character Map 1:15.0.2-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Found U+20AC and displayed €. Some currency glyphs were missing. |
| [GNOME Mines 1:40.1-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Revealed numbered squares and started the timer on an 8 × 8 board. |
| [GNOME Sudoku 1:43.1-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Entered 7 and saw a duplicate highlighted. The board fit above the Dock at 1024 × 768. |
| [Godot 3.2.3](https://github.com/brianmayclone/anyos/issues/1986) | Linux · LXE | ✓ | ✓ | Installed the Debian package, opened a 3D project and ran a lit cube with F5 over AMD VirGL. Audio, debugger and text color issues remain. |
| [Google Chrome 159](../tests/compat/linux_chrome.py) | Linux · LXE | ✓ | ✓ | Local navigation and [WebGL 2 via VirGL](../assets/screenshots/anyos-chrome-webgl2.png) passed. [Linux sandbox support is incomplete](lxe/README.md). |
| [GPicView 0.2.5-3+b2](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Switched between two images and back. The expected colors matched. |
| [gThumb 3:3.12.2-3+b1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Clicked both thumbnails and returned to the first image. |
| [Inkscape](lxe/README.md#desktop-applications) | Linux · LXE | ✓ | ✓ | Moved a rectangle, saved SVG and verified exported PNG pixels. |
| [KCalc 4:22.12.3-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Calculated 7 × 6. The keypad multiply key was ignored. |
| [Kdenlive](lxe/README.md#desktop-applications) | Linux · LXE | ✓ | ✓ | Drag clips onto the timeline for [full-length H.264/AAC export](https://github.com/brianmayclone/anyos/issues/773). [Quitting after export](https://github.com/brianmayclone/anyos/issues/774) returns to the shell. |
| [KiCad](lxe/README.md#desktop-applications) | Linux · LXE | ✓ | ✓ | Saved a two-pad PCB and rotated it in 3D. |
| [Krita 5.1.5](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Drew on a two-layer image, saved a KRA and reopened it. |
| [LibreOffice Calc](https://github.com/brianmayclone/anyos/issues/931) | Linux · LXE | ✓ | ✓ | Saved and reopened [formulas in ODS and XLSX](../tests/compat/libreoffice.py). Macros remain untested. |
| [LibreOffice Writer](../tests/compat/libreoffice.py) | Linux · LXE | ✓ | ✓ | Saved and reopened an ODT document. |
| [LXImage-Qt 1.2.0-2](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | After a fresh installation the toolbar icons appeared. Switched images by mouse and keyboard. |
| [LXTerminal 0.4.0-2](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Ran `echo 42`, returned to the prompt and exited cleanly. |
| [MATE Calculator 1.26.0-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Calculated 7 × 6 and displayed 42. |
| [MATE Terminal 1.26.0-2](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Displayed 42 and a new prompt. Exit codes matched Debian Linux, 255 in factory mode and 0 with `--disable-factory`. |
| [Meld 3.22.0-2](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Merged a changed line and saved a file with the expected hash. |
| [Microsoft Teams Web](../apps/store/catalog.tsv) | Linux · LXE | ✓ | ✗ | The Firefox shortcut installs. The page stayed blank or closed before sign-in. |
| [Minecraft Launcher](lxe/minecraft.md) | Linux · LXE | ✓ | ? | Updated and reached sign-in. Gameplay remains unverified. |
| [Minetest 5.6.1](https://github.com/brianmayclone/anyos/issues/1986) | Linux · LXE | ✓ | ✓ | Entered a world and moved the camera with AMD VirGL. |
| [Mosaic Studio](../examples/compat/mosaic/) | Linux · LXE | ? | ✓ | Edited and saved a pixel-art scene in the sample app. |
| [Mousepad 0.5.10-2](https://github.com/brianmayclone/anyos/issues/1947) | Linux · LXE | ✓ | ✓ | Saved a text file, then reopened it after editing in Geany. The updated launcher returned success on exit. |
| [MuPDF 1.21.1+ds2-1+deb12u1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Navigated a two-page PDF in both directions. |
| [NEdit 1:5.7-3](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Edited text, saved and verified the reopened document. |
| [PCManFM 1.3.2-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Renamed a file in the dialog and verified the result in Caja. |
| [Pluma 1.26.0-1+deb12u1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Saved a writable copy with Save As and verified the reopened text. |
| [PuTTY 0.78-2+deb12u2](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Saved and reloaded a local SSH profile. Network login was not tested. |
| [Qalculate! 4.5.1-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Calculated 7 × 6 after the window finished drawing. [Early input can crash the app](https://github.com/brianmayclone/anyos/issues/1952). |
| [qiv 2.3.3-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Switched between images using Space and Backspace. |
| [qpdfview 0.5.0+ds-2](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Navigated to the last PDF page and back with Ctrl+End and Ctrl+Home. |
| [QTerminal 1.2.0-2](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Ran `echo 42` and returned to the prompt. The Dock icon was a placeholder. |
| [Ristretto 0.12.4-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Switched images in both directions. Installing Tumbler alongside the viewer restored thumbnails and removed both prompts. |
| [rxvt-unicode 9.30-2+b4](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Ran `echo 42` in urxvt and returned to the prompt. |
| [Sakura 3.8.6-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Ran `echo 42`, returned to the prompt and exited cleanly. |
| [SciTE 5.3.3-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Saved four bytes and checked the reopened text. |
| [Slack](../apps/store/catalog.tsv) | Linux · LXE | ✓ | ✗ | The official Linux package installs. Slack exits before sign-in. |
| [SpeedCrunch 0.12.0-6](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Calculated 7 × 6 and displayed 42. |
| [Steam](https://github.com/brianmayclone/anyos/issues/81) | Linux · LXE | ? | ✗ | Reached the animated loading screen. The helper timed out before sign-in. |
| [sxiv 26-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Switched between images using N and P. |
| [Thunar 4.18.4-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Renamed a file with F2 and verified the new name in PCManFM. |
| [Thunderbird](../assets/screenshots/anyos-thunderbird-lxe.png) | Linux · LXE | ✓ | ? | Account setup opened. Sending and receiving remain untested. |
| [Viewnior 1.6-1+b3](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Switched between two images and back. The expected colors matched. |
| [Visual Studio Code 1.151.0](https://github.com/brianmayclone/anyos/issues/700) | Linux · LXE | ✓ | ✓ | Installed from Discover as a standard user, edited and reopened a Python file. [Extensions remain unverified](lxe/vendor-desktops.md). |
| [Warzone 2100 4.3.3](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Commanded six tanks in Fast Play with software rendering and [VirGL](https://github.com/brianmayclone/anyos/issues/1993). |
| [Xarchiver 0.5.4.20-2](https://github.com/brianmayclone/anyos/issues/1947) | Linux · LXE | ✓ | ✓ | Opened a TAR file and extracted text via Ctrl+E. The extracted file matched the original and the host reference byte for byte. |
| [Xfce Terminal 1.0.4-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Ran `echo 42`, returned to the prompt and exited cleanly. |
| [Xfe 1.45-2](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Renamed the only file with F2 and checked the directory from the shell. |
| [xloadimage](../tests/compat/linux_gui.md) | Linux · LXE | ✓ | ✓ | Displayed an image through X11. |
| [Xonotic 0.8.6](https://github.com/brianmayclone/anyos/issues/1986) | Linux · LXE | ? | ✓ | Joined Stormkeep with three bots and moved using AMD VirGL. Audio disabled. |
| [Xpdf 3.04+git20220601-1+b2](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Changed PDF pages with Page Down and Page Up, then exited cleanly. |
| [xterm 379-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Displayed the output of `echo 42`. The Dock icon was a placeholder. |
| [Zathura 0.5.2-1](lxe/everyday-apps.md) | Linux · LXE | ✓ | ✓ | Navigated a two-page PDF with Shift+G and gg. |

### Developer and container tools

| Software | Platform | Installable | Usable | What worked or stopped the test |
|---|---|:---:|:---:|---|
| [Cargo](../tests/compat/README.md) | Linux · LXE | ✓ | ✓ | Built and ran a Rust project offline. |
| [Docker Engine](https://github.com/brianmayclone/anyos/issues/349) | Linux · LXE | ✓ | ✗ | [Stock daemon startup](https://github.com/brianmayclone/anyos/issues/361) fails an ABI check. A diagnostic configuration ran hello-world twice. |
| [Geekbench 7](lxe/cli.md#geekbench-7) | Linux · LXE | ? | ✓ | CPU workloads ran. GPU availability depends on the driver. Online scores require uploading system details. |
| [GitHub CLI](../tests/compat/README.md) | Linux · LXE | ✓ | ✓ | Opened local help. Authenticated operations remain untested. |
| [Node.js](../tests/compat/README.md) | Linux · LXE | ✓ | ✓ | Ran JavaScript timers and local file operations. |
| [OpenJDK 17](../apps/store/catalog.tsv) | Linux · LXE | ? | ? | Java runtime smoke test only. |
| [Podman 4.3.1](app-store.md#container-tools) | Linux · LXE | ✓ | ✓ | Pulled hello-world with VFS storage, rebooted and [ran it offline](../tests/compat/linux_containers.py) with `--network none`. [Default bridge setup](https://github.com/brianmayclone/anyos/issues/372) is blocked. |
| [Rust compiler](../tests/compat/README.md) | Linux · LXE | ✓ | ✓ | Compiled a project through Cargo and ran the result. |
| [Vulkan Tools](lxe/vulkan.md) | Linux · LXE | ✓ | ✓ | Queried the Vulkan device. Check its type to distinguish hardware from software rendering. |

## Windows apps

**WXE · Alpha** · [Start an EXE or MSI](wxe/README.md) · [Portable app tests](wxe/portable-apps.md)

The Office installation marks refer to the **German x64 offline deployment**. [Click-to-Run](wxe/office.md) published the programs and a launcher run returned zero at 100%. Background completion and activation remain unverified. Teams uses a separate MSIX package.

| Software | Platform | Installable | Usable | What worked or stopped the test |
|---|---|:---:|:---:|---|
| [0 A.D. 0.28.0](https://github.com/brianmayclone/anyos/issues/1186) | Windows · WXE | ✓ | ✓ | Trained a worker, switched fullscreen modes and played stereo audio. Requires a separate [graphics provider and runtime DLLs](wxe/ui.md). |
| [7-Zip 26.06](wxe/everyday-apps.md) | Windows · WXE | ✓ | ✓ | The EXE installed. File Manager, GUI worker and CLI packed and extracted identical bytes. File Manager needed a restart to show the archive. A close-time error and MSI failure remain. |
| [7-Zip Extra 26.06](../tests/compat/windows_archive.py) | Windows · WXE | ? | ✓ | Compressed and extracted a Unicode filename with the portable CLI. An independent reader verified every byte. |
| [Age of Empires III Trial](https://github.com/brianmayclone/anyos/issues/1989) | Windows · WXE | ✗ | ? | The scripting runtime installs and survives a reboot. The unmodified installer now opens the [welcome dialog](https://github.com/brianmayclone/anyos/issues/2072) through [service activation](https://github.com/brianmayclone/anyos/issues/2065) and [file moniker registration](https://github.com/brianmayclone/anyos/issues/2068). Menu bar and dock stay visible. The [original artwork](https://github.com/brianmayclone/anyos/issues/2092) appears on the welcome and selection pages. The [welcome text](https://github.com/brianmayclone/anyos/issues/2094) fits. The [selection page](https://github.com/brianmayclone/anyos/issues/2095) displays Express Install, Custom Install and Install for All Users. Express stages the full MSI, decompresses 653,125,467 bytes and starts the [InstallShield execute sequence](https://github.com/brianmayclone/anyos/issues/2099). [RegisterMsiServer](https://github.com/brianmayclone/anyos/issues/2106) now passes its callback to the installer service. Both [script generation callbacks](https://github.com/brianmayclone/anyos/issues/2120) succeed. The [installer](https://github.com/brianmayclone/anyos/issues/2121) writes age3.exe, the game archives and the MSI cache. [PE32 MsiGetMode](https://github.com/brianmayclone/anyos/issues/2122) and the [SHLWAPI resource lookup](https://github.com/brianmayclone/anyos/issues/2126) now resolve. MSXML4 now loads [resource modules](https://github.com/brianmayclone/anyos/issues/2127) and executes [registry directives](https://github.com/brianmayclone/anyos/issues/2129). [MSXML4 registration](https://github.com/brianmayclone/anyos/issues/2131) succeeds. A fresh [Express installation](https://github.com/brianmayclone/anyos/issues/2133) now completes with exit 0 after Finish, including the outer installer. [Progress artwork](https://github.com/brianmayclone/anyos/issues/2124) is still missing. After reboot, [registration and the actual installation directory differ](https://github.com/brianmayclone/anyos/issues/2167). An earlier install without completed registration passes [MSXML activation](https://github.com/brianmayclone/anyos/issues/2139) and [folder lookup](https://github.com/brianmayclone/anyos/issues/2143), shows the [centered splash](https://github.com/brianmayclone/anyos/issues/2157), initializes Havok with the [offline DirectPlay helper](https://github.com/brianmayclone/anyos/issues/2155) and passes [private font registration](https://github.com/brianmayclone/anyos/issues/2156) and [SleepEx](https://github.com/brianmayclone/anyos/issues/2160). It creates an [800×600 fullscreen device](https://github.com/brianmayclone/anyos/issues/2162) and an [explicit depth buffer](https://github.com/brianmayclone/anyos/issues/2165), then exits with an access violation while loading textures. [DirectDraw](https://github.com/brianmayclone/anyos/issues/2151) and [DxDiag](https://github.com/brianmayclone/anyos/issues/2152) probes pass. The [D3D9 probe](https://github.com/brianmayclone/anyos/issues/2145) draws software triangles with depth and stencil tests. Gameplay and frame rate are untested. The [MSI host test](https://github.com/brianmayclone/anyos/issues/1994) staged 306 files and verified 305 active destinations in a temporary directory. |
| [AirSim Blocks 1.8.1](wxe/directx.md) | Windows · WXE | ? | ✓ | Drove the car using DXVK 2.7.1 and Venus with separate Visual C++ libraries. Audio disabled. |
| [Blender 4.5.18 LTS](../tests/compat/windows_blender.py) | Windows · WXE | ? | ✓ | The portable build rendered with Cycles on the CPU and reopened an edited project in background mode. [OpenGL 4.3 with VirGL](wxe/ui.md#blender-4518-lts-for-windows) displayed the editor and default cube. [Keyboard interaction](https://github.com/brianmayclone/anyos/issues/10) remains under test. |
| [Geekbench 7.1.2](wxe/cli.md) | Windows · WXE | ? | ? | WXE checks for the Visual C++ runtime. A complete benchmark run remains unverified. |
| [GIMP 2.10.34](wxe/cli.md) | Windows · WXE | ? | ✗ | The console reports its version. The GUI stops at DirectWrite initialization. |
| [Godot 4.8](wxe/everyday-apps.md) | Windows · WXE | ? | ✓ | Selected a Label in the 2D scene and read its text in the Inspector. Missing icons, a blank alignment menu and shader errors remain. Saving is unverified. |
| [gVim 9.2.1563](wxe/everyday-apps.md) | Windows · WXE | ? | ✓ | Saved, edited and reloaded a text file. Menu and toolbar remain incomplete. |
| [jq 1.8.2](wxe/everyday-apps.md) | Windows · WXE | ? | ✓ | Extracted `[12, 30, 50]` from a local JSON file and exited successfully. |
| [LibreOffice 26.8.3.1](wxe/cli.md#libreoffice) | Windows · WXE | ? | ✗ | The version check passes. [Writer](https://github.com/brianmayclone/anyos/issues/7) exits during startup. Use LXE to edit documents. |
| [Microsoft Excel](wxe/office.md) | Windows · WXE | ✓ | ✗ | A resource error blocks the workbook. |
| [Microsoft Outlook](https://github.com/brianmayclone/anyos/issues/1020) | Windows · WXE | ✓ | ✗ | Stops during MAPI initialization. |
| [Microsoft PowerPoint](wxe/office.md) | Windows · WXE | ✓ | ✗ | A resource error blocks the presentation. |
| [Microsoft Teams](https://github.com/brianmayclone/anyos/issues/1407) | Windows · WXE | ? | ✗ | The extracted client passes [NCrypt checks](https://github.com/brianmayclone/anyos/issues/1531) and starts logging. No window appears. Guest registration remains unverified. |
| [Microsoft Word](https://github.com/brianmayclone/anyos/issues/1202) | Windows · WXE | ✓ | ✗ | The ribbon and [File → Open](../assets/screenshots/anyos-word-open-wxe.png) appear. Opening DOCX, RTF and TXT still fails. |
| [Minetest 5.5.1](https://github.com/brianmayclone/anyos/issues/1512) | Windows · WXE | ? | ✗ | A C++ exception during startup stops the game. |
| [Mosaic Studio](../examples/compat/mosaic/) | Windows · WXE | ? | ✓ | Edited and saved the same scene as the Linux sample using software rendering. |
| [Notepad++ 8.9.9.1](wxe/everyday-apps.md) | Windows · WXE | ? | ✓ | Saved and reopened two lines with the complete portable distribution. All 15 bytes matched. Menu and toolbar were missing. |
| [OpenTTD 16.0](wxe/everyday-apps.md) | Windows · WXE | ? | ✓ | Generated a 256×256 map and built track with OpenGFX using both default and sprite fonts. |
| [PuTTY 0.85](https://github.com/brianmayclone/anyos/issues/1955) | Windows · WXE | ? | ? | The host label persisted after switching from Session to Bell and back. Remote login remains untested. |
| [SQLite CLI 3.55.0](https://github.com/brianmayclone/anyos/issues/1948) | Windows · WXE | ? | ✓ | Stored three rows. Queries returned the expected count of 3 and sum of 92. |
| [Steam](https://github.com/brianmayclone/anyos/issues/1175) | Windows · WXE | ✓ | ✗ | Setup completed. SteamWebHelper exits and the client window stays empty. |
| [SumatraPDF 3.6.1](../tests/compat/windows_pdf.py) | Windows · WXE | ? | ✓ | Rendered two pages and navigated with the keyboard. Toolbar drawing remains incomplete. |
| [SuperTuxKart 1.5](https://github.com/brianmayclone/anyos/issues/1512) | Windows · WXE | ? | ✗ | The same exception handling problem as Minetest stops startup. |
| [Visual Studio Community 2026](https://github.com/brianmayclone/anyos/issues/570) | Windows · WXE | ✗ | ✗ | The .NET Framework prerequisite reached a [PE32 allocation failure](https://github.com/brianmayclone/anyos/issues/715). |
| [VLC 3.0.24](https://github.com/brianmayclone/anyos/issues/1956) | Windows · WXE | ? | ✗ | The Windows player stopped during startup before a local clip could be opened. |
| [WinMerge 2.16.60.2](https://github.com/brianmayclone/anyos/issues/761) | Windows · WXE | ? | ✗ | OLE type library loading blocks a file comparison. |
| [X-Plane 12 demo](https://github.com/brianmayclone/anyos/issues/1461) | Windows · WXE | ✓ | ✓ | Reached the SR22 cockpit and opened settings. Ten readings averaged 11 FPS at 1600 × 900 on a guest with [additional Vulkan drivers](https://github.com/brianmayclone/anyos/issues/1514) and an RTX 5090 host. Audio failed to initialize. A full flight remains unverified. |
| [Xonotic 0.8.6](https://github.com/brianmayclone/anyos/issues/1453) | Windows · WXE | ? | ✓ | Joined an [offline match](../assets/screenshots/anyos-xonotic-wxe.png), moved and fired with stereo output. Tested the extracted game with VirGL and updated WXE libraries. |

## Android apps

**AXE · Experimental** · [APK installation and launch profiles](axe/README.md)

AXE needs a matching runtime profile to launch an APK. Google Play services are unavailable. **Use synthetic data only for authenticator tests.** The three F-Droid game tests used software graphics without networking or audio. Closing these games discards saves and settings.

| Software | Platform | Installable | Usable | What worked or stopped the test |
|---|---|:---:|:---:|---|
| [2FAS Auth 6.1.0](../tests/compat/store_twofas.py) | Android · AXE | ✓ | ✓ | Completed onboarding and manual pairing with a synthetic account. [Persistence is limited](axe/2fas.md). Camera pairing and backup remain unverified. |
| [Aegis 3.4.3](../tests/compat/store_axe.py) | Android · AXE | ✓ | ? | Opened an interactive empty vault. Session data disappears on exit. |
| [Feudal Tactics 1.5.5](https://github.com/brianmayclone/anyos/issues/965) | Android · AXE | ✓ | ✓ | Recruited units, conquered territory and played a turn against the AI. |
| [Orbit](../tests/compat/axe_guest.py) | Android · AXE | ? | ✓ | Played the bundled APK, scored with pointer input and restored the window from the Dock. |
| [Shattered Pixel Dungeon 4.0.3](https://github.com/brianmayclone/anyos/issues/965) | Android · AXE | ✓ | ✓ | Selected the warrior, moved and picked up a book. |
| [Unciv 5.0.6](../tests/compat/store_unciv.py) | Android · AXE | ✓ | ✓ | Selected [Quickstart](../assets/screenshots/anyos-unciv-axe.png), generated a world and reached the tutorial. |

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
