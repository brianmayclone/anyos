<div align="center">

<a href="https://get-anyos.com/"><img src="assets/images/logo_bw.png" alt="anyOS" width="200"></a>

# anyOS - your choice - your freedom!

**[Explore anyOS at get-anyos.com](https://get-anyos.com/)** · [Download](https://github.com/brianmayclone/anyos/releases/latest) · [App compatibility](docs/app-compatibility.md) · [Roadmap](docs/roadmaps/anyos-roadmap.md) · [Documentation](docs/README.md)

</div>

anyOS is an open-source x86-64 operating system with its own kernel, drivers
and window compositor. Native apps share the desktop with selected Linux,
Windows and Android apps. You can edit code in Visual Studio Code for Linux
and open a PDF in SumatraPDF for Windows from the same Dock.

<p align="center">
  <a href="https://get-anyos.com/"><img src="assets/screenshots/anyos-finder-desktop.png" width="880" alt="The anyOS desktop with Finder open to Applications in icon view and the Dock below"></a>
</p>

## Try anyOS

1. Download the [latest installer ISO](https://github.com/brianmayclone/anyos/releases/latest/download/anyos-x86_64.iso) and attach it to a virtual machine with an empty disk.
2. Boot from the ISO, choose your language and keyboard, and create an administrator account. Check the target disk before confirming. Remove the ISO before restarting.
3. Open the **App Store** from the Dock or press **Alt+R** to open Quick Search.

Prebuilt VM images use a demo administrator with no password. Keep those VMs isolated.

Visit [get-anyos.com](https://get-anyos.com/) for product videos and the installation walkthrough.
For individual apps, the [compatibility table](docs/app-compatibility.md) lists installation,
tested workflows and known limitations separately.

Installing on a notebook? Check [keyboard, touchpad and display support](docs/notebook-hardware.md)
before choosing a target disk. For a full guest OS, the [AVM guide](docs/avm-control-center.md#windows-server-from-virtual-disk)
covers Windows Server installation and startup from a virtual disk.

## Inside the system

| Component | What it provides |
| --- | --- |
| [Kernel and drivers](docs/architecture.md) | Process scheduling, memory management, filesystems and device support. |
| [Desktop and anyUI](docs/libanyui/anyui-api.md) | Windows, controls and event handling for [native applications](docs/applications.md). |
| [System MCP](docs/mcp-registry.md) | Connects [local assistant tasks](docs/runner-tasks.md) to tools registered by apps. |
| [LXE](docs/lxe/README.md) · Beta | A Debian environment for Linux ELF applications. |
| [WXE](docs/wxe/README.md) · Alpha | A Windows PE loader and Win32 APIs. |
| [AVM](docs/avm-control-center.md) | Runs a guest operating system in a window with its own virtual disk. |
| [AXE](docs/axe/README.md) · Experimental | Desktop windows and runtime profiles for selected Android APKs. |

## Build and contribute

After updating a checkout that previously built ASL, stop active builds and preview stale outputs with `./cleanup_repository.sh --dry-run`. Run `./cleanup_repository.sh` to archive them under `build/cleanup.XXXXXXXX`, then run `cmake -S . -B build -G Ninja && ninja -C build`. VM images and local sources stay in place.

Start with the [build and boot guide](docs/README.md#build-and-boot).
See [Testing](docs/README.md#testing) for regression checks and [Contributing](docs/README.md#contributing)
for the development workflow. Track bugs and feature requests in [GitHub Issues](https://github.com/brianmayclone/anyos/issues).

## License

anyOS is distributed under the [MIT License](LICENSE). Third-party software
and model data retain their own licenses, including
[FFmpeg](third_party/ffmpeg/COPYING.LGPLv2.1),
[Qwen2.5](sysroot/System/Library/Models/Qwen-NOTICE.txt) and
[TinyStories](sysroot/System/Library/Models/README.txt).
