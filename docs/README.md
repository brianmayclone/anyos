# anyOS documentation

[Wiki: short guides for users and developers](wiki/Home.md) · [Desktop tour](https://get-anyos.com/) · [Try anyOS](../README.md#try-anyos) · [Build and boot](#build-and-boot) · [Testing](#testing) · [Roadmap](roadmaps/anyos-roadmap.md)

## Using anyOS

| I want to… | Start here |
|---|---|
| Set up a desktop | [Dock](dock.md) · [Account pictures](profile-art.md) · [Applications](applications.md) · [System updates](system-updates.md) · [Releases](releases.md) |
| Check app compatibility | [Installation and usability](app-compatibility.md) · [Linux](app-compatibility.md#linux-apps) · [Windows](app-compatibility.md#windows-apps) · [Android](app-compatibility.md#android-apps) · [macOS](app-compatibility.md#macos-apps) |
| Configure a managed desktop | [Join Active Directory](directory-login.md#join-active-directory) · [Automatic console policy](directory-login.md#automatic-computer-policy) · [LDAP](directory-login.md#advanced-ldap-and-manual-profiles) · [Network folders](smb.md) |
| Prepare an installer with drivers | [Install-Preparation for Windows, macOS and Linux](install-preparation.md) |
| Use anyOS from the installer medium without installation | [Live system](live-system.md) |
| Install apps | [App Store](app-store.md) · [Signed packages](packages.md) · [Open installed Linux apps in Finder](lxe/cli.md#desktop-applications-in-finder) |
| Run Linux software | [LXE setup](lxe/README.md) · [App guides](lxe/cli.md) · [OpenGL](lxe/glx.md) |
| Run Android apps and games | [AXE preview and compatibility](axe/README.md) |
| Run macOS apps | [MXE state and limits](mxe/README.md) · [Tested apps](app-compatibility.md#macos-apps) |
| Open a Windows executable | [WXE](wxe/README.md) · [Office setup status](wxe/office.md) |
| Check notebook hardware | [Built-in keyboard and touchpad](notebook-hardware.md#installer-input) · [Graphics and hybrid systems](notebook-hardware.md#graphics-on-multi-gpu-systems) · [GPU diagnostics in German](gpu-initialisierung.md) |
| Start a guest OS | [AVM control center](avm-control-center.md) · [Boot profiles and hardware](avm.md) · [Guest app tests](avm/everyday-apps.md) |
| Make and show presentations, open PPTX files | [anyPresenter](anypresenter.md) |
| Calculate with tables, open XLSX and ODS files | [anyCal](anycal.md) · [Spreadsheet files](spreadsheet-formats.md) |
| Search for files, its index and who sees what | [Search for files](searchd-api.md) |
| Run a task from Quick Search | [Local tasks and anyMail](runner-tasks.md) · [System MCP tools and app registration](mcp-registry.md) |
| Work with local AI | [Assistant and System MCP](ai-inferenz.md) · [Inference engine](../libs/libinfer/README.md) |
| Connect remotely | [Remote Desktop](rdp.md) |
| Check hardware support | [Notebook hardware](notebook-hardware.md) · [Coverage by maker](hardware-coverage.md) · [Notebook input and management engines](notebook-input-coverage.md) · [GPU initialization](gpu-initialisierung.md) |

## Build and boot

[Build anyOS step by step](building.md) covers new and existing checkouts and
common problems. This is the short version.

Use an x86-64 Linux host. The setup script checks the required packages, the
pinned Rust nightly. Without an option it changes nothing. With
`--install` it adds what is missing and asks before it uses the package manager.

```bash
git clone https://github.com/brianmayclone/anyos.git
cd anyos
bash scripts/setup_toolchain.sh --install
bash scripts/build.sh
bash scripts/run.sh --kvm --std --snapshot
```

`build.sh` creates the UEFI disk image of the complete system, including the
Android and macOS runtimes and Direct3D for Windows programs. Their first build
compiles LLVM and Mesa and takes long. Finished parts stay in `~/.cache/anyos`.
When tools for Direct3D or the macOS runtime are missing, the build stops and
names the parts. Add `--iso` for an installer or `--all` for every image, and
`--jobs N` to limit parallel jobs.

Measured on a new Ubuntu 26.04 virtual machine with 8 virtual CPUs and 12 GB of
memory: setup took 2 to 3 minutes and the first `build.sh --all` 43 and 52 minutes in
two runs, with up to 7 GB of memory in use. The build folder grew to 16 GB, and `~/.cache` and
`~/.rustup` to 5 GB together. Keep 30 GB free. AMD's graphics driver needs a
network during the build. Without one the build continues and names the missing
driver at the end.

For quick work on the kernel or native apps, `build.sh --basic` leaves out these
runtimes, Direct3D, the local AI model and the offline Debian base. The result is
not the complete system.

The last command requires access to KVM and runs with standard VGA. Snapshot mode
discards guest writes on exit. Omit `--snapshot` to keep installed packages. Start
with a virtual machine and keep backups of data you care about.

## Testing

Start a fresh guest after rebuilding an image. Record the firmware, virtual CPU
count, memory, display adapter and host graphics backend with your results.

- [Compatibility](../tests/compat/README.md) covers guest setup and application checks.
- [Linux desktop apps](../tests/compat/linux_gui.md) cover input, windows and rendering.
- [Voices and music of Forger](forger-stimmen.md): cast, recording and licences.
- [Forger campaign](forger-kampagne.md): plan of the story, its decisions and the reckoned playing time (German).
- [Windows graphics drivers](graphics-driver-testing.md): try the driver of a card in a VM.
- [Graphics](../tests/graphics/README.md) includes [Forger](../tests/graphics/forger.md), [VirGL](../tests/graphics/virgl.md) and [compute](../tests/graphics/compute.md).
- [x86-64 regression checks](revision-x86_64.md) cover the kernel, desktop and graphics.
- [Browser tests](../tests/browser/README.md) cover Surf and the web engine.

## Architecture and APIs

The [architecture overview](architecture.md) introduces the kernel and user
space. System services and the compositor live in [system](../system/).
Look in [apps](../apps/) for desktop applications, [bin](../bin/) for
command-line tools and [libs](../libs/) for shared libraries.

- [Syscall Reference](syscalls.md) · [Standard Library API](stdlib-api.md) · [confd](confd.md) · [Folders of a user](user-folders.md) · [File versions](filesystem-versions.md) · [Commands from other systems](aos.md)
- [Kernel Configuration](kernel-config.md) · [LXE](lxe/README.md) ([architecture](lxe/architecture.md)) · [WXE](wxe/README.md) ([architecture](wxe/architecture.md))
- [libimage API](libimage-api.md) · [libfont API](libfont-api.md) · [librender API](librender-api.md)
- [libcompositor API](libcompositor-api.md) · [libgl API](libgl-api.md) · [libm API](libm-api.md)
- [libdb API](libdb-api.md) · [libzip API](libzip-api.md) · [libopc](libopc.md) · [libole](libole.md) · [libdocx](libdocx.md) · [libodt](libodt.md) · [libmsdoc](libmsdoc.md) · [libiwork](libiwork.md) · [libpdf API](libpdf-api.md) · [librtf](librtf.md) · [anyPage and its libraries](anypage.md#structure) · [libsvg API](libsvg-api.md) · [libsynth API](libsynth-api.md) · [libtpm](libtpm.md) · [Spreadsheet files](spreadsheet-formats.md)
- [libjs API](libjs-api.md) · [libwebview API](libwebview-api.md) · [Services](services.md) · [Recording](capture.md)
- [CPU scheduling and power profiles](scheduler-power-management.md)
- [Folders and documents](project-structure.md) · [Program templates and common patterns](app-templates.md) · [Terminal features](terminal-features.md) · [Rendering tests on the host](surf-host.md)
- Plans: [Surf performance](roadmaps/surf-performance.md) · [Raspberry Pi](roadmaps/raspberry-pi.md) · [AnyStream](roadmaps/anystream.md) · [anySky](roadmaps/anysky.md) · [anyPage](roadmaps/anypage.md) · [anyPresenter](roadmaps/anypresenter.md) · [CoreVM archive](roadmaps/corevm-archive.md) · [anyCal](roadmaps/anycal.md)
- [anyui](libanyui/anyui-api.md) · [Surf and WebView](surf.md) · [JavaScript execution](../libs/libjs/EXECUTION.md)

## Contributing

Search [GitHub Issues](https://github.com/brianmayclone/anyos/issues) for the
affected feature. Include steps to reproduce the problem, the expected result
and the actual result. Keep personal information and private logs out of reports.

Link the issue in your pull request, describe the change and include the guest
configuration and test results. Add a screenshot for visible desktop changes.
Use rustfmt for Rust and NASM syntax for x86 assembly.
