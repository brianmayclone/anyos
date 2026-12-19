<div align="center">

<img src="assets/images/logo_bw.png" alt="anyOS" width="240">

## anyOS - your choice - your freedom!

[Download anyOS](https://github.com/brianmayclone/anyos/releases/latest) · [Take the tour](#one-desktop-four-app-formats) · [System MCP](#local-ai-and-system-mcp) · [Performance](#performance) · [Check compatibility](#app-compatibility) · [Documentation](docs/README.md)

</div>

[![The anyOS desktop with a sunset over the bay, the menu bar and the Dock](assets/screenshots/anyos-desktop.png)](assets/screenshots/anyos-desktop.png)

**anyOS is an independent, open-source desktop operating system for x86-64.**
It has its own kernel, drivers, window compositor and apps, built in Rust and assembly.
Open a Linux project in Blender, edit code in a native app and run Windows software
alongside them. When you need a complete guest OS, create a virtual machine in AVM.

This tour shows the development build in virtual machines. Features can arrive on
`main` before the next release. For a first look, [start in a disposable VM](#try-anyos).

## One desktop, four app formats

Native apps, compatible Linux and Windows programs and the first Android game share the anyOS kernel.
LXE and WXE translate system calls and provide the libraries and services these
apps expect. AVM can boot a separate guest kernel from an ISO image.

| Choose | For | How it runs |
|---|---|---|
| [Native anyOS](docs/applications.md) | AnyCode Studio, Surf, Assistant | Apps use the anyOS system interfaces and the anyui toolkit. |
| [LXE](docs/lxe/README.md) · Beta testing | Blender, GIMP, LibreOffice | The Linux Experience Extension loads Linux ELF programs from a Debian environment. |
| [WXE](docs/wxe/README.md) · Alpha testing | The Windows edition of Mosaic Studio | The Windows Experience Extension loads PE applications and provides Win32 APIs. |
| [AXE](docs/axe/README.md) · Experimental | Orbit | Android Extension Experience loads the game’s native x86-64 library from a bundled APK. |
| [AVM](docs/avm-control-center.md) | An Ubuntu live session | Anywhere Virtual Machine gives the guest its own virtual CPU, memory, disks and display. |

## Desktop

Choose a portrait at sign-in, arrange documents on the desktop and place the
Dock where you want it. Each account keeps its own layout. Preview a display
mode in Settings before you commit to it. The desktop has been
[tested at 4K with 200% scaling](tests/graphics/README.md) in KVM.

| Personal profiles | Dock settings |
|:---:|:---:|
| [![Sign-in screen with three account portraits](assets/screenshots/anyos-login.png)](assets/screenshots/anyos-login.png) | [![Adjust the Dock position, size and auto-hide behavior](assets/screenshots/anyos-dock-settings.png)](assets/screenshots/anyos-dock-settings.png) |

### Play Orbit on the desktop

Open **App Store → Discover → Orbit · AXE test** and click the moving planet to
score. Switch to another window and return through the Dock. This first
[AXE preview](docs/axe/README.md) runs one bundled game on x86-64.

[![Orbit running in an anyOS window over the App Store](assets/screenshots/anyos-axe-orbit.png)](assets/screenshots/anyos-axe-orbit.png)

### From the App Store to Finder

Search native packages and Debian apps together. Choose **Get** and the
[App Store](docs/app-store.md) offers to set up the Linux environment if needed.
Follow the download and unpacking progress at the bottom of the window.
Open your new desktop app from **Applications**, alongside the apps that shipped with anyOS.

| Discover apps | Follow an installation |
|:---:|:---:|
| [![Featured titles and categories in the App Store](assets/screenshots/anyos-store-discover.png)](assets/screenshots/anyos-store-discover.png) | [![The Store downloading packages for feh with the progress bar at 19 percent](assets/screenshots/anyos-store-progress.png)](assets/screenshots/anyos-store-progress.png) |

[See Blender and Audacity in Finder](assets/screenshots/anyos-lxe-applications.png) · [How the Store labels compatibility](docs/app-store.md#installing-software)

## Create on anyOS

### From a scene to a finished render

Open Blender, orbit the viewport and save your project. The blue anyOS key
below was rendered in Cycles on the virtual machine’s CPU. You can
[recreate the scene](examples/compat/blender/keycaps.py) with
[Blender on LXE](docs/lxe/cli.md#blender).

| Blender viewport | Cycles render |
|:---:|:---:|
| [![The Blender viewport after scaling the cube and rotating the view](assets/screenshots/anyos-blender-lxe.png)](assets/screenshots/anyos-blender-lxe.png) | [![Close-up of the blue anyOS key on a keyboard rendered with Cycles](assets/screenshots/anyos-blender-cycles.png)](assets/screenshots/anyos-blender-cycles.png) |

Edit an image in [GIMP](assets/screenshots/anyos-gimp-lxe.png), trim a WAV in
[Audacity](assets/screenshots/anyos-audacity-lxe.png) or write a document in
[LibreOffice](assets/screenshots/anyos-writer-lxe.png). These Linux apps install
separately. The [compatibility guide](docs/lxe/cli.md) covers tested workflows and limitations.

### Visual Studio Code on anyOS

Find **Visual Studio Code** next to Blender in the App Store’s Discover
view. The [Microsoft Linux package](docs/lxe/vendor-desktops.md) runs
through LXE and appears in Finder’s Applications folder. In version
1.151.0, we saved a Python file, closed its tab and reopened it with
syntax highlighting intact.

| Featured in the App Store | Editing in Visual Studio Code |
|:---:|:---:|
| [![Discover featuring Blender and Visual Studio Code](assets/screenshots/anyos-store-vscode.png)](assets/screenshots/anyos-store-vscode.png) | [![VS Code with a line of Python in a new tab on the anyOS desktop](assets/screenshots/anyos-vscode-lxe.png)](assets/screenshots/anyos-vscode-lxe.png) |

### DaVinci Resolve on anyOS

[![DaVinci Resolve 21 open on the anyOS desktop in Full HD with the Media Pool, viewer, timeline and Dock](assets/screenshots/anyos-resolve-editor.png)](assets/screenshots/anyos-resolve-editor.png)

[DaVinci Resolve Free 21.2.2](docs/lxe/README.md#davinci-resolve-free)
opens its editor at 1920 × 1080 on anyOS through LXE. In a separate
session, we saved a project and created an empty timeline. The project
database retained the timeline after Resolve closed.

[Create a project](assets/screenshots/anyos-resolve-project.png) ·
[New timeline dialog](assets/screenshots/anyos-resolve-timeline.png) ·
[Shared GPU setup](docs/lxe/grid.md#davinci-resolve-free)

Resolve still stops while [rendering the first frame](https://github.com/brianmayclone/anyos/issues/596).
Playback and export remain unverified.

### A pixel editor in two editions

The Linux and Windows builds of [Mosaic Studio](examples/compat/mosaic/) use
different system interfaces to draw the same sunset. Both builds can edit
the canvas and save the image. Select either capture to see the full desktop.

| Linux on LXE | Windows on WXE |
|:---:|:---:|
| [![Linux edition of Mosaic Studio editing a pixel-art sunset](assets/screenshots/anyos-mosaic-linux.png)](assets/screenshots/anyos-mosaic-linux.png) | [![Windows edition of Mosaic Studio editing the same scene](assets/screenshots/anyos-mosaic-windows.png)](assets/screenshots/anyos-mosaic-windows.png) |

## Built into the desktop

**AnyCode Studio** opens a project folder and puts Quick Open, search and
Git tools next to your editor. **Activity Monitor** shows how CPU, memory,
disk and network use change as you work. Pause the graphs to inspect a spike.

| AnyCode Studio | Activity Monitor |
|:---:|:---:|
| [![Editing a JavaScript color palette in AnyCode Studio](assets/screenshots/anyos-studio.png)](assets/screenshots/anyos-studio.png) | [![CPU, memory, disk and network graphs in Activity Monitor](assets/screenshots/anyos-activity.png)](assets/screenshots/anyos-activity.png) |

## Local AI and System MCP

Press **Alt+R**. Type **Terminal** to find the app, or **Terminal öffnen**
to ask anyOS to open it. Choose **Mit lokaler Intelligenz ausführen** to
run the task. Long requests wrap as you type. If the task is unclear,
choose **Bearbeiten** to return to your original text.

For a guided example, enter **Mailkonto verwalten**. Pick an action,
enter the address and review the steps under **Verlauf**. You can cancel
before anyOS creates the local profile.

| Choose an action | Review the steps before confirming |
|:---:|:---:|
| [![Quick Search asks whether to create or display a profile](assets/screenshots/anyos-mcp-choice.png)](assets/screenshots/anyos-mcp-choice.png) | [![Task history and confirmation for a local demo profile](assets/screenshots/anyos-mcp-history.png)](assets/screenshots/anyos-mcp-history.png) |

### From a question to the original email

Try **Zeige mir meine neuesten und wichtigsten Mails als Zusammenfassung**.
Quick Search uses up to ten inbox previews already stored in anyMail.
Choose **Wichtigste** to put flagged and high-priority messages first,
or **Neueste** to sort by date. Select a message to preview it, then
choose **In anyMail** to read the original.

| Ask in Quick Search | Preview a message | Open the original in anyMail |
|:---:|:---:|:---:|
| [![Quick Search wraps the inbox request over two lines](assets/screenshots/anyos-mcp-search.png)](assets/screenshots/anyos-mcp-search.png) | [![Quick Search previews a project approval request](assets/screenshots/anyos-mcp-preview.png)](assets/screenshots/anyos-mcp-preview.png) | [![The same request open in the anyMail demo inbox](assets/screenshots/anyos-mcp-source.png)](assets/screenshots/anyos-mcp-source.png) |

These captures use sample messages. A [new local profile](docs/runner-tasks.md#try-it-with-anymail)
starts empty. Connecting a mail provider is a separate step.

### How it works

The desktop routes requests through **System MCP** (Model Context Protocol).
Apps register the tools they provide. Built-in read-only views report which
apps are running and expose selected controls for the current user. When you select a message, the system
starts the anyMail service on demand and asks it to open that message.
The local model picks a sentence from each preview. Message text cannot
issue commands.

**LibInfer** runs Qwen2.5 0.5B Instruct on the device. Automatic loading
requires 1,536 MiB of free memory. You can turn it off in **Settings →
General → Local model for System MCP**.

[Try local tasks](docs/runner-tasks.md) · [Explore System MCP](docs/mcp-registry.md) · [Control Calculator by role and name](docs/ai-inferenz.md#fenster-über-system-mcp-bedienen)

## Performance

**Forger** renders a voxel landscape with light and trees reflected in the water.
**Assistant** can split local language model inference between CPU and GPU.
Both use the anyOS graphics stack to access a shared GPU through VirGL.

| Assistant with a local model | Forger with shared GPU rendering |
|:---:|:---:|
| [![Assistant answering a question about operating systems](assets/screenshots/anyos-assistant.png)](docs/ai-inferenz.md) | [![Light and trees reflected in a lake in Forger](assets/screenshots/anyos-forger.png)](tests/graphics/forger.md) |

| Measured in anyOS | Workload | Test environment |
|---|---|---|
| [**2.04 ± 0.056 points**](assets/screenshots/anyos-surf-speedometer.png) | [Speedometer 3.1 in Surf](docs/revision-x86_64.md#speedometer-31), ten iterations | KVM, 4 vCPUs, 4 GiB RAM, no other test guests |
| **61.8 FPS** on average | [Forger](tests/graphics/virgl.md) at 800×600, 932 frames over 15.08 seconds after warm-up | Radeon Granite Ridge, VirGL, KVM, 4 vCPUs, 2 GiB RAM |
| **34.35 tokens/s** with GPU and CPU, **8.85 tokens/s** on CPU alone | [Qwen2.5-Coder 1.5B Q8_0](docs/ai-inferenz.md#wiederholte-anfragen-auf-der-rtx-5090), three warm responses of 24 tokens each, including prompt processing | GeForce RTX 5090, VirGL, KVM, 4 vCPUs, 8 GiB RAM |

The model produced identical responses on both paths. Cold starts vary by prompt.
These measurements cover virtual machines with shared host graphics. See the
[physical GPU guide](docs/gpu-initialisierung.md) for the current state of AMD
and NVIDIA drivers on bare metal.

## Virtual machines and remote access

Create a machine in [AVM](docs/avm-control-center.md), choose installation media
and assign memory, processors and disks. On nested AMD-V, Ubuntu reached a live
desktop and Windows Server reached its license dialog. Complete guest installations
remain unverified.

| AVM library | Ubuntu live session in AVM |
|:---:|:---:|
| [![AVM control center with virtual machine previews](docs/avm/library.png)](docs/avm/library.png) | [![The Ubuntu desktop running in an AVM window](docs/avm/ubuntu-desktop.png)](docs/avm/ubuntu-desktop.png) |

Connect to Windows Server from [Remote Desktop](docs/rdp.md) with Network
Level Authentication. For Kerberos, enter the full server name and sign in
as `user@domain`. The client remembers the approved certificate for that
server and port. To share the active anyOS desktop, an administrator can
enable the separate RDP service in Settings. That service still requires
an isolated network because it lacks NLA.

### Directory accounts and shared folders

Administrators can [provision LDAP or Active Directory accounts](docs/directory-login.md)
with private home directories and a required group. The login screen checks
the directory over LDAPS. WXE can report the signed-in user's domain name
without passing their password to Windows apps.

In Finder, press **Ctrl+L** and enter `\\server\share` to open a
[network folder](docs/smb.md). Private SMB2 connections require signing.
Public guest mounts are visible to all local users. Finder asks before
following a guest DFS referral.

## App compatibility

Check each [Store listing](docs/app-store.md#installing-software) for the tested
workflow and known limits. The [guest tests](tests/compat/README.md) cover
specific operations for each app.

| App or environment | What works today |
|---|---|
| [Linux Experience Extension](docs/lxe/README.md) | LXE runs selected Linux x86-64 and i386 programs. Both the Store and LXE Manager recovered from an incomplete Debian package list and installed the base environment. |
| [LibreOffice](docs/lxe/cli.md#libreoffice) | Writer saved and reopened an ODT document. Calc saved and reopened the same formula in both ODS and XLSX files. |
| [Chrome and Firefox](tests/compat/linux_gui.md) | Both browsers ran interactive local pages. Chrome also rendered WebGL 2 with VirGL. Linux sandbox support is incomplete. |
| [Podman](docs/app-store.md#container-tools) | Podman pulled and unpacked the official `hello-world` image. It remained available after reboot. Podman creates a private loopback network. Startup stops when the [CNI plugin requests a bridge](https://github.com/brianmayclone/anyos/issues/372). With `--network none`, [Podman ran the container](https://github.com/brianmayclone/anyos/issues/476), printed `Hello from Docker!` and exited with code 0. |
| [Docker Engine](docs/app-store.md#container-tools) | Stock Docker requires Linux ABI 3.10 or newer. A diagnostic guest pulled and registered the image. The furthest run stopped while [loading the seccomp filter](https://github.com/brianmayclone/anyos/issues/477). |
| [Snap](docs/lxe/cli.md#inspect-a-local-snap) | Inspect a local archive and list its files. Installing and running Snap apps remains unsupported. |
| [Android Extension Experience](docs/axe/README.md) | Orbit supports animation, pointer input and window focus. The Store can inspect external APKs. Installing them and running Android authenticators remain open. |
| [Windows Experience Extension](docs/wxe/README.md) | Finder opens compatible Windows programs and installs [simple MSI packages](docs/wxe/README.md#windows-installer-packages) through WXE. [Microsoft Office](docs/wxe/office.md) setup extracts files but installation remains incomplete. |
| [Steam](https://github.com/brianmayclone/anyos/issues/81) and [Minecraft Launcher](docs/lxe/minecraft.md) | Steam reaches its loading screen. Minecraft Launcher reaches sign-in. Gameplay remains unverified. |

## Try anyOS

1. Download the [latest x86-64 release](https://github.com/brianmayclone/anyos/releases/latest).
2. For a quick preview, decompress a disk image with Zstandard and attach it to a disposable VM with matching UEFI or BIOS firmware. **The demo administrator has no password. Keep the VM isolated.**
3. For a fresh installation, boot the installer ISO in legacy BIOS mode, select an empty virtual disk and configure your own administrator account.

[Installation screen](assets/screenshots/anyos-install.png) · [System updates](docs/system-updates.md) · [Notebook hardware](docs/notebook-hardware.md)

## Build and boot

[Build from source](docs/README.md#build-and-boot) · [Explore the architecture](docs/architecture.md) · [Run the tests](docs/README.md#testing) · [Contribute](docs/README.md#contributing)

anyOS is distributed under the [MIT License](LICENSE). Third-party software
and model data retain their own licenses, including
[FFmpeg](third_party/ffmpeg/COPYING.LGPLv2.1),
[Qwen2.5](sysroot/System/Library/Models/Qwen-NOTICE.txt) and
[TinyStories](sysroot/System/Library/Models/README.txt).
