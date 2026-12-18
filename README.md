<div align="center">

<img src="assets/images/logo_bw.png" alt="anyOS" width="240">

**An experimental x86-64 operating system written in Rust and assembly**

[Build and boot](#build-and-boot) · [Desktop](#desktop) · [Test results](#what-runs-today) · [Developer guides](#developer-guides)

</div>

![The anyOS desktop in QEMU with its menu bar, system tray and dock](assets/screenshots/anyos-desktop.png)

anyOS has its own kernel, drivers, window compositor, UI toolkit and applications.
The same desktop hosts native programs, selected Linux ELF binaries through LXE
and Windows PE applications through WXE. The current development and test
target is x86-64. The experimental AArch64 port is on hold.

## Desktop

| Login · Separate profiles | Settings · Account picture |
|:---:|:---:|
| [![Three accounts with individual portraits](assets/screenshots/anyos-login.png)](assets/screenshots/anyos-login.png) | [![Profile and six animal portraits](assets/screenshots/anyos-profile.png)](assets/screenshots/anyos-profile.png) |

Choose one of [six portraits](docs/profile-art.md) or an image file under
**Settings → Profile**. The account picker reads the selection from
[ConfD](docs/confd.md). Reset restores initials.

| AnyCode Studio · Editor | Activity Monitor · Live overview |
|:---:|:---:|
| [![AnyCode Studio with a JavaScript project](assets/screenshots/anyos-studio.png)](assets/screenshots/anyos-studio.png) | [![Activity Monitor with CPU, memory, disk and network graphs](assets/screenshots/anyos-activity.png)](assets/screenshots/anyos-activity.png) |

[Open a project](assets/screenshots/anyos-studio-home.png) in AnyCode Studio
and use Quick Open to jump between files. Activity Monitor can pause its
graphs and remembers the refresh interval for each user.

| Settings · Overview | Dock · Position, size and auto-hide |
|:---:|:---:|
| [![Settings with search, quick access and system information](assets/screenshots/anyos-settings.png)](assets/screenshots/anyos-settings.png) | [![Dock preferences and the live dock](assets/screenshots/anyos-dock-settings.png)](assets/screenshots/anyos-dock-settings.png) |

Settings lists the modes reported by the display driver and lets you
preview a change before saving it. The desktop was tested up to
3840 × 2160 at 200% in KVM. [Display tests](tests/graphics/README.md)
cover the compositor and window controls. Linux X11 and DPI-aware
Windows test programs also rendered at native pixel density.

The [Dock](tests/compat/linux_gui.md#dock-icons) keeps wide and tall artwork
centered at its original proportions, including during magnification.
LXE applications show their Finder bundle icons. Standalone X11 clients
can publish an icon and update it while running.
Windows programs hosted by [WXE](docs/wxe/pe32.md) have a separate
[blue Dock tile](assets/screenshots/anyos-wxe-dock.png). PE32 programs
can replace it with an embedded application icon.

| Forger on a shared GeForce RTX 5090 | Assistant running Qwen locally |
|:---:|:---:|
| [![Forger with reflected scenery and water on the anyOS desktop](assets/screenshots/anyos-forger.png)](assets/screenshots/anyos-forger.png) | [![Assistant answering a question using a local GGUF model](assets/screenshots/anyos-assistant.png)](assets/screenshots/anyos-assistant.png) |

[Forger](tests/graphics/forger.md) uses a fragment shader for water reflections
when available. [Assistant](docs/ai-inferenz.md) runs in user space. The image
ships with a tiny English story model. The Qwen model shown above is installed separately.

| Google Chrome 159 · LXE | Save dialog · Native Notepad |
|:---:|:---:|
| [![Chrome displaying a local chart through LXE](assets/screenshots/anyos-chrome-lxe.png)](assets/screenshots/anyos-chrome-lxe.png) | [![Native file picker with location sidebar](assets/screenshots/anyos-save.png)](assets/screenshots/anyos-save.png) |

[Chrome on LXE](tests/compat/linux_gui.md) opened a local interactive
page, followed a link, filtered records, redrew a canvas and scrolled.
The standard VGA tests used Mesa llvmpipe. With `lxe chrome --virgl`,
Chrome 159 also ran **WebGL 2** on a shared RTX 5090. The test compiled
two shaders, changed the triangle color on keyboard input and checked
pixels inside and outside the triangle. Chrome and the Debian graphics
packages are installed separately. Linux sandbox support remains incomplete.

| Chrome 159 · WebGL 2 through ANGLE | Linux GLX · Shared VirGL |
|:---:|:---:|
| [![Chrome WebGL 2 triangle and pixel readback](assets/screenshots/anyos-chrome-webgl2.png)](assets/screenshots/anyos-chrome-webgl2.png) | [![GLX triangle rendered by the anyOS graphics driver](assets/screenshots/anyos-glx-gpu.png)](docs/lxe/glx.md) |

| Firefox ESR · Local chart | Thunderbird · Account setup |
|:---:|:---:|
| [![Firefox showing a filtered chart in LXE](assets/screenshots/anyos-firefox-lxe.png)](assets/screenshots/anyos-firefox-lxe.png) | [![Thunderbird accepting a sample name in LXE](assets/screenshots/anyos-thunderbird-lxe.png)](assets/screenshots/anyos-thunderbird-lxe.png) |

[Firefox ESR and Thunderbird](docs/lxe/cli.md#firefox-esr-and-thunderbird)
install through the App Store or LXE's Debian package manager. In offline
tests Firefox ran JavaScript, followed a link, filtered the chart and scrolled.
Firefox [warns of reduced protection](https://github.com/brianmayclone/anyos/issues/32).
Thunderbird opened account setup, accepted keyboard input and quit cleanly.
Mail delivery remains untested.

| Mosaic Studio · Linux x86-64 | Mosaic Studio · Windows x64 |
|:---:|:---:|
| [![Linux build of Mosaic Studio displaying a pixel-art sunset via LXE](assets/screenshots/anyos-mosaic-linux.png)](assets/screenshots/anyos-mosaic-linux.png) | [![Windows build of Mosaic Studio displaying the same canvas via WXE](assets/screenshots/anyos-mosaic-windows.png)](assets/screenshots/anyos-mosaic-windows.png) |

These are separate guest captures of the [same editor](examples/compat/mosaic/).
The compatibility tests draw on the canvas, save the image and check the result.

## Applications, remote access and automation

[![App Store with featured apps, categories and Debian titles](assets/screenshots/anyos-store-discover.png)](docs/app-store.md)

The [App Store](docs/app-store.md) combines native anyOS packages and Debian
desktop apps. Browse categories, search by name or start with a featured
app. The store asks before setting up LXE and marks untested Debian entries
as **Experimental**. The catalog syncs from GitHub and also works offline.
Google Chrome appears on the first Discover page. Select your original
Linux amd64 `.deb` to install it. See the [local browsing tests](docs/lxe/cli.md#starting-an-installed-google-chrome).

[Claude Desktop and ChatGPT](docs/lxe/vendor-desktops.md) install from
their original Linux packages and appear in Finder. Both entries carry
the **Tested, limited** badge. Installation passed in anyOS guests.
Neither client has reached a verified sign-in window yet.

The [Minecraft Launcher](docs/lxe/minecraft.md) updated over HTTPS and
displayed the sign-in screen with software rendering and VirGL. Keyboard
navigation opened the Microsoft account prompt. The launcher warned about
older Linux distributions. In a separate [Java 25 and LWJGL test](docs/lxe/java.md),
LXE rendered a triangle using GLSL shaders and played a 440 Hz tone.
Sign-in and gameplay remain [open](https://github.com/brianmayclone/anyos/issues/13).

| Finder · Debian apps | Audacity 3.2.4 · LXE |
|:---:|:---:|
| [![Audacity and Blender next to Calculator in Finder](assets/screenshots/anyos-lxe-applications.png)](docs/lxe/cli.md#desktop-applications-in-finder) | [![Four-second test recording in Audacity on anyOS](assets/screenshots/anyos-audacity-lxe.png)](tests/compat/audacity.py) |

Run `lxe apt install -y audacity` or `lxe apt install -y blender`.
LXE reads Debian desktop entries and places the applications directly in
**Applications**. Finder opens them with the standard permission prompt
and the unprivileged Linux launcher. The [Audacity test](tests/compat/audacity.py)
plays a two-tone WAV through the anyOS AC’97 driver, captures both tones,
cuts the first one and checks the exported audio independently.
[Known limitations](docs/lxe/cli.md#audacity) include capture and plug-in teardown.

LXE can also [start i386 Linux programs](tests/compat/linux_gui.md#linux-i386-compatibility-mode).
The guest tests cover static executables and the Debian 32-bit dynamic
linker. Valve’s original [Steam updater](https://github.com/brianmayclone/anyos/issues/81)
now opens an X11 window. The offline test displayed the full error
message and its OK button. In an online guest, the updater fetched
Valve’s HTTPS manifest, downloaded all 504,927 KB, extracted 13,352
files and installed the update. The second update also completed. The
client started `steamsysinfo`, `steamwebhelper.sh` and the Steam runtime
checks. The initial runtime’s `steam-runtime-check-requirements` and a
Bubblewrap root-bind test now both return 0. LXE handles [private tmpfs
mounts](https://github.com/brianmayclone/anyos/issues/146), [root switches
and recursive binds](https://github.com/brianmayclone/anyos/issues/164)
and [named pipes](https://github.com/brianmayclone/anyos/issues/85) in anyOS.
The [launcher](https://github.com/brianmayclone/anyos/issues/171) keeps
the console updater alive before its first X11 connection. Both updates
complete. The updated runtime passes its sandbox checks with
[read-only directory binds](https://github.com/brianmayclone/anyos/issues/175).
[SteamRT3](https://github.com/brianmayclone/anyos/issues/81) starts its
container and launches the original 64-bit Steam executable. The SDL
updater opens, verifies its files and closes. LXE exposes the current
display through [RandR](https://github.com/brianmayclone/anyos/issues/204).
Steam opens its animated loading screen. The Chromium helper reaches
`BrowserReady`, connects the [WebUI](https://github.com/brianmayclone/anyos/issues/267)
to the client over both loopback sockets and starts localization. We are
investigating a [helper restart](https://github.com/brianmayclone/anyos/issues/292)
and [32-bit window visuals](https://github.com/brianmayclone/anyos/issues/294).
Sign-in and gameplay remain unverified.

| Steam installation verification · LXE | Steam client startup · LXE |
|:---:|:---:|
| [![Steam verifying the installed files in anyOS](assets/screenshots/anyos-steam-verification.png)](assets/screenshots/anyos-steam-verification.png) | [![SteamRT3 loading on the anyOS desktop](assets/screenshots/anyos-steam-progress.png)](assets/screenshots/anyos-steam-progress.png) |

[Earlier updater screenshot](assets/screenshots/anyos-steam-lxe.png) ·
[Guest tests and rendering limits](tests/compat/linux_gui.md#linux-i386-compatibility-mode)

[Local Snap inspection](docs/lxe/cli.md#inspect-a-local-snap) lists files
and reads package metadata without installing the application.

| Blender 3.4.1 · LXE | Cycles · CPU render |
|:---:|:---:|
| [![Blender viewport after scaling the cube and orbiting the view on anyOS](assets/screenshots/anyos-blender-lxe.png)](assets/screenshots/anyos-blender-lxe.png) | [![Blue anyOS key rendered in Blender on LXE](assets/screenshots/anyos-blender-cycles.png)](examples/compat/blender/keycaps.py) |

Run [`lxe blender`](docs/lxe/cli.md#blender) to install and launch Blender.
The [desktop test](tests/compat/blender.py) renders the startup scene with
Cycles, reboots offline, scales the cube and checks the saved project in a
new Blender process. The viewport uses Mesa llvmpipe with OpenGL 4.5.
Both the viewport and the [keyboard render](assets/screenshots/anyos-blender-cycles.png)
ran on the guest CPU. [Blender for WXE](https://github.com/brianmayclone/anyos/issues/10)
is tracked separately.

| LibreOffice Writer · LXE | LibreOffice Calc · LXE |
|:---:|:---:|
| [![Writer with a saved OpenDocument file](assets/screenshots/anyos-writer-lxe.png)](assets/screenshots/anyos-writer-lxe.png) | [![Calc displaying 42 from the formula A1 plus A2](assets/screenshots/anyos-calc-lxe.png)](assets/screenshots/anyos-calc-lxe.png) |

Run [`lxe libreoffice`](docs/lxe/cli.md#libreoffice) to install and open Writer.
Use `lxe libreoffice --calc` for a spreadsheet. On anyOS, Writer saved and
reopened an ODT file and Calc evaluated `=A1+A2` with 12 and 30. Draw and
Impress also opened. On [WXE](docs/wxe/cli.md#libreoffice), the Windows x64
build reports its version. [Windows desktop support is in progress](https://github.com/brianmayclone/anyos/issues/7).

[Microsoft Office installation on WXE](docs/wxe/office.md) remains
in progress. The original [32-bit setup](docs/wxe/pe32.md) verifies
the signed bootstrap and version cabinet, extracts the setup files and
starts the 64-bit Click-to-Run process. That process runs its own C++
exception handlers and creates its local RPC endpoint. With local x64
media it saves installation settings, queues the install task and loads
the original Office UI library. The installer registers `ClickToRunSvc`
in WXE and sets its [access permissions](https://github.com/brianmayclone/anyos/issues/291).
[Service startup](https://github.com/brianmayclone/anyos/issues/287),
installation and interactive use of Word and Excel remain under test.

| GIMP 2.10.34 · LXE | Vulkan cube · LXE |
|:---:|:---:|
| [![A brush stroke in GIMP on anyOS](assets/screenshots/anyos-gimp-lxe.png)](assets/screenshots/anyos-gimp-lxe.png) | [![LunarG cube rendered in an LXE window](assets/screenshots/anyos-vulkan-lxe.png)](assets/screenshots/anyos-vulkan-lxe.png) |

Run `lxe gimp` to install and launch GIMP. The [image test](tests/compat/gimp.py)
opens a checkerboard, paints a line and checks that Undo restores the original
pixels. [WXE](docs/wxe/cli.md) can report the Windows GIMP version. The editor
still stops during DirectWrite initialization. The first run of
[`lxe vulkan --cube`](docs/lxe/vulkan.md) installs the Debian runtime. The cube
uses Mesa's CPU renderer. The separate experimental compute driver translates
a subset of SPIR-V and checks the results on readback.

| UEFI diagnostics | System MCP · Calculator and GPU checks |
|:---:|:---:|
| [![GPU firmware and device tests in the UEFI menu](assets/screenshots/anyos-gpu-boot.png)](docs/gpu-initialisierung.md) | [![Terminal showing firmware staging and a semantic Calculator test](assets/screenshots/anyos-desktop-mcp.png)](assets/screenshots/anyos-desktop-mcp.png) |

- **Desktop automation** is opt-in. The [System MCP tools](docs/ai-inferenz.md#fenster-über-system-mcp-bedienen)
  identify controls by window, role and name. `ai selftest --desktop` rejects
  stale targets and verifies that Calculator displays 12 after entering 7 + 5.
- **[Remote Desktop](docs/rdp.md)** shares the active session with an allowed
  local user. Enable it in Settings for an isolated test network. FreeRDP
  passed bitmap and optional software AVC420 tests. NLA is still pending.
- **[Service recovery](docs/services.md)** restarts the system logger after a
  failure, limits retries and respects an explicit stop.
- **[Native GPU initialization](docs/gpu-initialisierung.md)** targets AMD
  Granite Ridge and NVIDIA GB202. The UEFI image can verify both firmware
  bundles in RAM. The physical adapters still need boot and video queue tests.
  [Hardware encoding](docs/rdp-hardware.md) stays disabled until a live queue
  passes the kernel's frame checks.

See the [x86-64 results](docs/revision-x86_64.md) for benchmark conditions,
[desktop roadmap](docs/roadmaps/desktop.md) for remaining gaps and
[VT-d notes](docs/intel-vtd.md) for the optional E1000 DMA isolation test.

## Anywhere Virtual Machine

[![AVM profiles in the anyOS control center](docs/avm/library.png)](docs/avm-control-center.md)

The [AVM control center](docs/avm-control-center.md) is in the development
build following [0.4.1426](https://github.com/brianmayclone/anyos/releases/tag/v0.4.1426).
Use **+** in the window title bar to add a machine. Click a preview or
name to start it. The gear opens its settings. While a guest is running,
its title bar holds the console switch, keyboard menu and power control.
The guest display fills the client area.
In the [new machine assistant](docs/avm/assistant.png), choose
**Linux → Download Ubuntu Desktop**, download the Windows Server 2022
evaluation ISO or browse for a local ISO. The wizard lets you select a save
location, set RAM and processor count and attach up to two virtual disks.
Use a separate volume for the installers on a default 4 GiB system image.

| Ubuntu Desktop · Setup | Windows Server · Setup |
|:---:|:---:|
| [![Ubuntu language selection in AVM](docs/avm/ubuntu-setup.png)](docs/avm/ubuntu-setup.png) | [![German Windows Setup in AVM](docs/avm/windows-setup.png)](docs/avm/windows-setup.png) |

Both installer images were downloaded and verified in anyOS. On nested
AMD-V, Ubuntu Desktop 26.04.1 LTS reached the
[GNOME live session](docs/avm/ubuntu-desktop.png) and the installer. Windows Server
2022 Evaluation reached the license dialog. Complete installations of
these operating systems are still unverified. A separate test ISO wrote
to two virtual disks and restarted from the first disk.

## Desktop and storage

| Desktop · Per-user files and volumes | Disk Utility · GPT layout |
|:---:|:---:|
| [![Desktop after a cold boot with two dropped documents](assets/screenshots/anyos-desktop-files.png)](assets/screenshots/anyos-desktop-files.png) | [![Disk Utility showing exFAT and CoreFS partitions on a test disk](assets/screenshots/anyos-disk-utility.png)](docs/volume-editing.md) |

Drag documents between Finder and the desktop. ConfD remembers icon
positions for each account. Additional exFAT drives appear under
`/Volumes`. KVM tests cover a second SATA disk and hot-plugged USB storage
on emulated EHCI and xHCI controllers. Physical hardware coverage is limited.

[Disk Utility and fdisk](docs/volume-editing.md) support offline MBR and
GPT editing. The exFAT editor can move data when shrinking a volume.
CoreFS resizing requires free space at the boundary. Back up files first
and use disposable virtual disks while testing.

## Installation and updates

| Installer · Choose the destination | LXE · Optional Linux environment |
|:---:|:---:|
| [![Installer showing a blank virtual disk](assets/screenshots/anyos-install.png)](assets/screenshots/anyos-install.png) | [![Linux environment setup](assets/screenshots/anyos-lxe-setup.png)](assets/screenshots/anyos-lxe-setup.png) |

Use the [latest x86-64 release](https://github.com/brianmayclone/anyos/releases/latest)
in a disposable VM. The installer ISO boots in legacy BIOS mode. Use an
empty virtual disk for installation. The prebuilt UEFI and BIOS images are
compressed with Zstandard and contain a demo administrator without a
password. Keep them on an isolated network. The ISO installer lets you
configure the administrator.

The desktop offers LXE at first sign-in. You can also start LXE Manager
later. Under **Settings → Update**, review the download size and number
of changed files, then install as administrator and restart.
Read the [update guide](docs/system-updates.md) before upgrading.

## Build and boot

Use a Linux host with Git, rustup, CMake, Ninja, Make, NASM, a C/C++ toolchain,
Clang, LLD, LLVM including `llvm-dlltool`, Python 3, Pillow, QEMU for x86 and OVMF.
Keep [CoreFS](https://github.com/corevm-team/corefs) next to the anyOS checkout.
The example uses the CoreFS revision and Rust nightly used for the x86-64 tests.

```bash
git clone https://github.com/corevm-team/corefs.git
git -C corefs checkout --detach 75e0d8a
git clone https://github.com/brianmayclone/anyos.git
cd anyos
rustup toolchain install nightly-2026-06-11 --component rust-src --component llvm-tools-preview
export RUSTUP_TOOLCHAIN=nightly-2026-06-11
cmake -S . -B build -G Ninja -DANYOS_OVMF_CODE=/usr/share/qemu/OVMF.fd -DRUSTUP_EXECUTABLE=OFF
ninja -C build -j 6 image bios-image iso
bash scripts/run.sh --uefi --kvm --std --snapshot
```

Adjust the firmware path for your distribution. The last command requires
access to KVM and runs with standard VGA. Snapshot mode discards guest writes
on exit. Omit `--snapshot` to keep installed packages. Start with a virtual
machine and keep backups of data you care about.

## What runs today

Results below come from QEMU guests across this revision. Hardware and guest
settings vary by test. See the [x86-64 test report](docs/revision-x86_64.md)
for workloads and limitations.

| Area | Tested behavior and limits |
|---|---|
| [AVM](docs/avm-control-center.md) | Tested on nested AMD-V with SeaBIOS, virtual ATA disks, ATAPI CD/DVD, VGA and PS/2 input. Intel hardware and complete guest installations still need verification. |
| Kernel | SMP scheduling up to 64 logical CPUs, NUMA topology, copy-on-write and swap for eligible pages. Sparse high-address tests do not establish operation under a full 1 TiB workload. [Memory and I/O tests](tests/compat/README.md) |
| Graphics | [VirGL](tests/graphics/virgl.md) can share a host GPU. [Forger](tests/graphics/forger.md) runs in a window and fullscreen. The [path tracing preview](tests/graphics/paths.md) uses shaders or the CPU. Dedicated ray-tracing cores remain unused. Direct [AMD](tests/graphics/amd.md) and [NVIDIA](tests/graphics/nvidia.md) support is experimental. |
| Browser | [Surf](docs/surf.md) scored **1.24 ± 0.061** in the latest complete Speedometer 3.1 run under concurrent load. Earlier runs reached **1.45 ± 0.098** and **1.57 ± 0.082** on four vCPUs with standard VGA. The maximized window shows the gauge. Complex layouts and JavaScript performance remain active work. |
| Linux | [LXE](docs/lxe/README.md) bootstraps Debian and runs selected command-line and [X11 applications](tests/compat/linux_gui.md). Smoke tests cover Node.js, gh, rustc and Cargo. Chrome passed repeated local tests on four vCPUs. [WebGL 2](docs/lxe/glx.md) passed on VirGL. Chrome blocks WebGL on llvmpipe. |
| Windows | [WXE](docs/wxe/README.md) runs selected PE32+ and experimental PE32 programs. [Desktop tests](tests/compat/windows_apps.md) cover Wine builds of Notepad and WordPad and a calculator example. Compatibility with arbitrary Windows applications is limited. |
| Local inference | [libinfer](libs/libinfer/README.md) runs supported Llama and Qwen2 GGUF models. In the [Qwen2.5-Coder 1.5B guest test](docs/ai-inferenz.md), three warm 24-token answers took 2.10 s on a shared RTX 5090 with CPU assistance and 8.13 s on the CPU alone. Cold starts vary by prompt. |
| Media | [External codecs](docs/video-codecs.md) provide user-space decoding. See [playback tests](tests/graphics/video.md) for codec and performance limits. |
| Notebooks | The [notebook hardware guide](docs/notebook-hardware.md) covers firmware display handoff, Ethernet, USB and PS/2 input, and the remaining work on internal touchpads and Wi-Fi. |
| Drivers | [External PCI drivers](docs/externe-treiber.md) carry their own match rules. The [example module](examples/drivers/pci_identity/README.md) builds on the host and under LXE. Many drivers still live in the kernel. |

## Developer guides

The kernel lives in `kernel/`, user-space libraries in `libs/`, system
services and the compositor in `system/`, graphical apps in `apps/` and
command-line tools in `bin/`. The build assembles the guest filesystem from
`sysroot/` and the compiled artifacts.

- [Guest compatibility suite](tests/compat/README.md) · [Graphics](tests/graphics/README.md) · [GPU compute](tests/graphics/compute.md) · [Browser tests](tests/browser/README.md)
- [Assistant and MCP](docs/ai-inferenz.md) · [JavaScript execution](libs/libjs/EXECUTION.md) · [Surf and WebView](docs/surf.md)

<details>
<summary>Kernel, service and library references</summary>

- [Syscall Reference](docs/syscalls.md) · [Standard Library API](docs/stdlib-api.md) · [confd](docs/confd.md)
- [Kernel Configuration](docs/kernel-config.md) · [LXE](docs/lxe/README.md) · [WXE](docs/wxe/README.md)
- [libimage API](docs/libimage-api.md) · [libfont API](docs/libfont-api.md) · [librender API](docs/librender-api.md)
- [libcompositor API](docs/libcompositor-api.md) · [libgl API](docs/libgl-api.md) · [libm API](docs/libm-api.md)
- [libdb API](docs/libdb-api.md) · [libzip API](docs/libzip-api.md) · [libsvg API](docs/libsvg-api.md)
- [libjs API](docs/libjs-api.md) · [libwebview API](docs/libwebview-api.md) · [Services](docs/services.md)
- [CoreFS](docs/corefs.md)

</details>

## Contributing

Build your change, run the relevant guest tests and include the guest configuration
and results in your pull request. Use rustfmt for Rust and NASM syntax for x86 assembly.
Include a screenshot for visible desktop changes.

## License

anyOS is distributed under the [MIT License](LICENSE). Third-party software
and model data retain their own licenses, including
[FFmpeg](third_party/ffmpeg/COPYING.LGPLv2.1) and
[TinyStories](sysroot/System/Library/Models/README.txt).

## Contact

**Christian Moeller** — [c.moeller.ffo@gmail.com](mailto:c.moeller.ffo@gmail.com) · [brianmayclone@googlemail.com](mailto:brianmayclone@googlemail.com)

---

<div align="center">
<sub>Built with curiosity and a lot of coffee. If you're learning OS development, I hope this codebase helps you on your journey.</sub>
</div>
