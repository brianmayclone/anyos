# App compatibility on anyOS

[Linux · LXE](#linux-apps) · [Windows · WXE](#windows-apps) · [Android · AXE](#android-apps) · [Updating this page](#updating-this-page)

**Evidence reviewed on 19 December 2026.** These results come from individual x86-64 anyOS guest tests across several builds. Choose the edition of the app carefully. For example, LibreOffice Calc on Linux saved and reopened spreadsheets. The Windows build passed a version check.

| Test depth | What the test established |
| --- | --- |
| **Workflow** | A specific task succeeded. The result column describes exactly what was checked. |
| **Launch** | A window appeared or a console program responded. |
| **Install** | The package was installed. No usable window was confirmed. |
| **Blocked** | Setup or startup stopped before the intended result. |

The [App Store badges](app-store.md#installing-software) describe the scope of testing for [catalog entries](../apps/store/catalog.tsv). A limited app can complete a useful task. Some tests use separately supplied installers, portable binaries or diagnostic configurations.

## Linux apps

**LXE · Beta testing** · [Setup and requirements](lxe/README.md#setting-up-lxe)

| App | Depth | Verified result | Limits |
| --- | --- | --- | --- |
| [LibreOffice Writer and Calc](../tests/compat/libreoffice.py) | Workflow | Saved and reopened an ODT document and a formula in both ODS and XLSX. [Calc retained the cell value when the selection moved](https://github.com/brianmayclone/anyos/issues/931). | [Spreadsheet checks](https://github.com/brianmayclone/anyos/issues/568) cover specific files. Complex workbooks and macros remain unverified. |
| [Visual Studio Code 1.151.0](lxe/vendor-desktops.md) | Workflow | [Installed from Discover](https://github.com/brianmayclone/anyos/issues/700) under a standard account. Opened the editor, edited and saved text. | Startup can be slow. Extensions remain unverified. |
| [Blender 3.4.1](../tests/compat/blender.py) | Workflow | Edited the scene in the viewport. Cycles rendered on the guest CPU. | The [tested setup](lxe/cli.md#blender) used llvmpipe. No GPU render was verified. |
| [GIMP 2.10](lxe/cli.md#gimp) | Launch | Installed the Debian package and [opened an image](../assets/screenshots/anyos-gimp-lxe.png). | The initial plug-in scan can take time. |
| [Inkscape](lxe/README.md#desktop-applications) | Workflow | Moved a rectangle, saved the SVG and checked the exported PNG pixels. | Complex documents and extensions remain untested. |
| [Audacity](../tests/compat/audacity.py) | Workflow | Opened, played, cut and exported a PCM WAV. | [No microphone capture](lxe/cli.md#audacity). The plug-in helper can fault on exit. |
| [Kdenlive](lxe/README.md#desktop-applications) | Workflow | Placed video and audio on the timeline and rendered H.264/AAC to MP4. | [Frame count](https://github.com/brianmayclone/anyos/issues/773) and [exit after export](https://github.com/brianmayclone/anyos/issues/774) need further checks. |
| [DaVinci Resolve Free 21.2.2](lxe/README.md#davinci-resolve-free) | Workflow | Installed the vendor build, opened the [Full HD editor](../assets/screenshots/anyos-resolve-editor.png) and created a timeline that persisted after exit. | Requires the tested [shared GPU and Grid configuration](lxe/grid.md#davinci-resolve-free). [First-frame rendering failed](https://github.com/brianmayclone/anyos/issues/596). Playback and export remain unverified. |
| [KiCad](lxe/README.md#desktop-applications) | Workflow | Created a project, saved a two-pad PCB and rotated the board in 3D. | Component models and hardware acceleration remain unverified. |
| [DB Browser for SQLite](lxe/README.md#desktop-applications) | Workflow | Imported CSV, ran SQL and read a committed row after restart. The integrity check passed. | Large imports and concurrent writers remain untested. |
| [Chrome and Firefox ESR](../apps/store/catalog.tsv) | Workflow | Loaded local pages. Firefox accepted keyboard input. | Firefox reported reduced protection. These checks cover local content only. |
| [Thunderbird](../apps/store/catalog.tsv) | Launch | Opened account setup. | Sending and receiving mail remain untested. |
| [ChatGPT and Claude Desktop](lxe/vendor-desktops.md) | Install | Verified packages, Finder launchers and icons. | [Claude exited before opening a window. No ChatGPT window appeared during the test](https://github.com/brianmayclone/anyos/issues/20). |
| [Minecraft Launcher](lxe/minecraft.md) | Launch | The launcher updated and reached sign-in. | Gameplay remains unverified. |
| [Steam](https://github.com/brianmayclone/anyos/issues/81) | Launch | Reached the animated loading screen. | The helper timed out before sign-in. Gameplay remains unverified. |

### Container tools

Both tools have [Store entries](../apps/store/catalog.tsv). The [container tests](../tests/compat/linux_containers.py) distinguish pulling an image from running its payload.

| Tool | Verified result | Limits |
| --- | --- | --- |
| [Podman 4.3.1](app-store.md#container-tools) | Pulled `hello-world` with VFS storage, retained the image across reboot and ran it with `--network none`. | [Default bridge creation](https://github.com/brianmayclone/anyos/issues/372) still blocks the normal run. |
| [Docker Engine](https://github.com/brianmayclone/anyos/issues/349) | Two diagnostic boots printed the `hello-world` greeting and returned zero using VFS and no bridge. | The test used a one-time version-check diagnostic. [Stock daemon startup](https://github.com/brianmayclone/anyos/issues/361) still fails the Linux ABI check. |

## Windows apps

**WXE · Alpha testing** · [Run a Windows application](wxe/cli.md) · [Repeat the portable app tests](wxe/portable-apps.md)

| App | Depth | Verified result | Limits |
| --- | --- | --- | --- |
| [Mosaic Studio](../examples/compat/mosaic/) | Workflow | Edited the [same scene](../assets/screenshots/anyos-mosaic-windows.png) as the Linux build using the Windows executable. | This is an anyOS sample with a software renderer. |
| [7-Zip Extra 26.06](../tests/compat/windows_archive.py) | Workflow | Compressed and extracted a Unicode filename with default threading. A separate reader checked every byte. | Console edition only. |
| [SumatraPDF 3.6.1](../tests/compat/windows_pdf.py) | Workflow | Rendered two pages. Page Down, Home and End changed the visible page as expected. | Toolbar drawing is incomplete. [File watching](https://github.com/brianmayclone/anyos/issues/768) remains unverified. |
| [Notepad++ 8.9.9.1](https://github.com/brianmayclone/anyos/issues/736) | Blocked | A separate run without optional plug-ins showed the first document tab. | The intact release stops at [NppConverter](https://github.com/brianmayclone/anyos/issues/786). [Editor input](https://github.com/brianmayclone/anyos/issues/800) remains open. |
| [WinMerge 2.16.60.2](https://github.com/brianmayclone/anyos/issues/761) | Blocked | Reached OLE Automation during startup. | Type library loading blocks a file comparison. |
| [LibreOffice 26.8.3.1](wxe/cli.md#libreoffice) | Launch | The original console binary printed its version and exited successfully. | The Windows desktop workflow remains experimental. |
| [GIMP 2.10.34](wxe/cli.md) | Launch | The console version check ran. | The GUI stops at DirectWrite initialization. |
| [Microsoft Office x64](../tests/compat/windows_office.py) | Blocked | The German offline Click-to-Run deployment completed `INTEGRATE_INSTALL` and reported **100%** progress after the [registry fix](https://github.com/brianmayclone/anyos/issues/986). | The launcher returned zero. Background completion remains unverified. [Word](wxe/office.md#testing-word-and-excel-separately) shows its blue startup window and reports error 6. Excel exits without a workbook. PowerPoint reports insufficient resources after its splash screen. Outlook stops during MAPI initialization. |
| [Visual Studio Community 2026](https://github.com/brianmayclone/anyos/issues/570) | Blocked | The bootstrapper requested .NET Framework 4.7.2 or later. Separate prerequisite installers passed [cached-patch detection](https://github.com/brianmayclone/anyos/issues/714). | Both prerequisite runs reached a [PE32 memory allocation blocker](https://github.com/brianmayclone/anyos/issues/715). The IDE has not launched. |

## Android apps

**AXE · Experimental** · [Runtime and installation](axe/README.md)

The Store can install a verified APK even when AXE has no matching launch profile. Google Play services are unavailable. **Use synthetic accounts only for authenticator tests.**

| App | Depth | Verified result | Limits |
| --- | --- | --- | --- |
| [Orbit](../tests/compat/axe_guest.py) | Workflow | Played the bundled APK, scored with pointer input, restored the window from the Dock and closed it. | Bundled native sample. |
| [Aegis 3.4.3](../tests/compat/store_axe.py) | Launch | Installed the F-Droid build and opened an interactive empty vault. | Session data disappears on exit. |
| [2FAS Auth 6.1.0](../tests/compat/store_twofas.py) | Workflow | Completed onboarding and manual pairing with a synthetic account using the publisher’s APK. | The [encrypted local test profile](axe/2fas.md) has limited persistence. Camera pairing and cloud backup remain unverified. |
| [Unciv 5.0.6](https://github.com/brianmayclone/anyos/issues/941) | Workflow | Selected a language, started Quickstart, generated a world and reached the tutorial. | Short offline session. |
| [Feudal Tactics 1.5.5](https://github.com/brianmayclone/anyos/issues/965) | Workflow | Recruited units, conquered territory and played a turn against the AI. | Tutorial session only. |
| [Shattered Pixel Dungeon 4.0.3](https://github.com/brianmayclone/anyos/issues/965) | Workflow | Selected the warrior, moved and picked up a book. | Opening sequence only. |

The [three F-Droid game tests](../tests/compat/store_unciv.py) used software graphics without audio or networking. **Closing the window discards saves and settings** for all three games.

## Updating this page

1. Reproduce the task on a [shared guest baseline](compat-vms.md). Record the resolved commit, app version, package source, graphics backend and any overlays or diagnostic flags in the tracking issue.
2. Link the test or issue and describe the last observable result. Verify saved output by reopening it. For installers, check the final exit status and launch the installed application before claiming completion.
3. Review the [Store catalog](../apps/store/catalog.tsv) and the relevant subsystem guide. Keep a stock configuration separate from diagnostic runs. Update the review date and retain any unresolved blocker.
