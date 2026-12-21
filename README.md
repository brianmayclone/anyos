<div align="center">

<img src="assets/images/logo_bw.png" alt="anyOS" width="240">

# anyOS - your choice - your freedom!

**One desktop for native, Linux, Windows and Android apps.**

[Download anyOS](https://github.com/brianmayclone/anyos/releases/latest) · [Check app compatibility](docs/app-compatibility.md) · [Try it in a VM](#try-anyos) · [Documentation](docs/README.md)

</div>

[![A match of 0 A.D. running in a Linux window on the anyOS desktop, with the Dock and menu bar visible](assets/screenshots/anyos-0ad-lxe.png)](assets/screenshots/anyos-0ad-lxe.png)

*0 A.D. on Acropolis Bay. The Linux game runs through LXE in an anyOS window.*

anyOS is an independent, open-source x86-64 operating system with its own
kernel, drivers and window compositor. Start a Blender render, read a PDF
in the Windows edition of SumatraPDF or ask Quick Search to find an important
email. Selected apps from all four platforms share the same kernel and desktop.

[Explore the desktop](#desktop) · [Create](#create-on-anyos) · [Play](#games) · [Local AI](#local-ai-and-system-mcp) · [Performance](#performance) · [Remote access](#virtual-machines-and-remote-access)

## One desktop, four app formats

| Platform | Try it on anyOS | How it runs |
|---|---|---|
| [Native anyOS](docs/applications.md) | Browse with Surf, edit code in AnyCode Studio, read mail in anyMail. | Native apps use anyOS services and the anyUI toolkit. |
| [Linux · LXE](docs/lxe/README.md) · Beta | Edit a Blender scene or reopen a spreadsheet in LibreOffice Calc. | LXE loads Linux ELF programs and provides a Debian environment. |
| [Windows · WXE](docs/wxe/README.md) · Alpha | Read a PDF in SumatraPDF or join an offline Xonotic match. | WXE loads Windows PE programs and implements Win32 APIs. |
| [Android · AXE](docs/axe/README.md) · Experimental | Play a turn of Feudal Tactics or explore a dungeon. | AXE opens supported APKs in desktop windows using app-specific runtime profiles. |

**[Find your software in the compatibility matrix →](docs/app-compatibility.md)**

Check installation and usability independently for [Linux](docs/app-compatibility.md#linux-apps),
[Windows](docs/app-compatibility.md#windows-apps) and [Android](docs/app-compatibility.md#android-apps).

The screenshots and measurements here come from development builds in VMs.
Release images may have different capabilities.

## Desktop

Open the **App Store** from the Dock. Choose **Get** on a Linux app and the
Store offers to prepare LXE if needed. Installed desktop apps appear in
[Finder → Applications](assets/screenshots/anyos-lxe-applications.png).
To run a Windows program, [double-click its EXE](docs/wxe/README.md#running-a-program). For supported MSI packages,
Finder lets you review the destination and file count before installing.

| Discover in the App Store | Visual Studio Code running through LXE |
|:---:|:---:|
| [![Discover in the App Store](assets/screenshots/anyos-store-vscode.png)](assets/screenshots/anyos-store-vscode.png) | [![Visual Studio Code running through LXE](assets/screenshots/anyos-vscode-lxe.png)](assets/screenshots/anyos-vscode-lxe.png) |

Each account keeps its own desktop layout. [Move or resize the Dock](assets/screenshots/anyos-dock-settings.png)
and preview display changes before applying them. The desktop has been
[tested at 4K with 200% scaling](tests/graphics/README.md).

[AnyCode Studio](assets/screenshots/anyos-studio.png) brings project search, Quick Open
and Git into one native editor. [Open a project](docs/applications.md#open-a-project)
to see which native, Linux and Windows tools are available. [Visual Studio Code](docs/lxe/vendor-desktops.md)
is also available in Discover. The Linux edition saved and reopened a Python
file with syntax highlighting intact.

### A closer look at your hardware

Open [Device Manager](docs/device-manager.md) to search by hardware ID,
check which driver is bound and see where a driver is missing. In
[Settings → Devices → Printers](docs/printing.md), choose a nearby printer
and let anyOS check whether it accepts PDF or PostScript.

| Device Manager showing the display adapter | Activity Monitor tracking system load |
|:---:|:---:|
| [![Device Manager showing the display adapter](assets/screenshots/anyos-device-manager.png)](assets/screenshots/anyos-device-manager.png) | [![Activity Monitor tracking system load](assets/screenshots/anyos-activity.png)](assets/screenshots/anyos-activity.png) |

### Surf, the native browser

Surf runs its own [JavaScript engine](docs/libjs-api.md) and [web renderer](docs/libwebview-api.md).
On BILD and SPIEGEL,
you can open privacy settings, scroll through purposes and return to the
notice. On 20 Minuten, the action buttons stay visible as the list scrolls.
On [YouTube](https://github.com/brianmayclone/anyos/issues/771), **More options**
opens the personalization settings. Video playback remains under test.

[Compare Surf with Chrome](tests/browser/live-sites.md) · [Follow browser development](https://github.com/brianmayclone/anyos/issues/79)

## Create on anyOS

### From a scene to a finished render

Open Blender, orbit the viewport and save your project. The blue anyOS key
below was rendered in Cycles on the virtual machine’s CPU. You can
[recreate the scene](examples/compat/blender/keycaps.py) with
[Blender on LXE](docs/lxe/cli.md#blender).

| Blender viewport | Cycles render |
|:---:|:---:|
| [![The Blender viewport after scaling the cube and rotating the view](assets/screenshots/anyos-blender-lxe.png)](assets/screenshots/anyos-blender-lxe.png) | [![Close-up of the blue anyOS key on a keyboard rendered with Cycles](assets/screenshots/anyos-blender-cycles.png)](assets/screenshots/anyos-blender-cycles.png) |

Open an image in [GIMP](assets/screenshots/anyos-gimp-lxe.png), trim a WAV in
[Audacity](assets/screenshots/anyos-audacity-lxe.png) or write a document in
[LibreOffice](assets/screenshots/anyos-writer-lxe.png). These Linux apps install
separately. The [Linux app guide](docs/lxe/cli.md) covers installation and launch options.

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

### One project, two editions

The [Mosaic Studio sample](examples/compat/mosaic/) builds for both Linux
and Windows. Both versions edited and saved the same pixel-art scene.

| Linux executable · LXE | Windows executable · WXE |
|:---:|:---:|
| [![Mosaic Studio for Linux](assets/screenshots/anyos-mosaic-linux.png)](assets/screenshots/anyos-mosaic-linux.png) | [![Mosaic Studio for Windows](assets/screenshots/anyos-mosaic-windows.png)](assets/screenshots/anyos-mosaic-windows.png) |

## Games

**0 A.D.** runs in both its [Linux](https://github.com/brianmayclone/anyos/issues/1185)
and [Windows](https://github.com/brianmayclone/anyos/issues/1186) editions.
In the Windows test we selected the civic centre, trained a worker and
switched between fullscreen and windowed play. The game used the optional
[VirGL graphics provider](docs/wxe/ui.md#verification).

**Xonotic** ran an [offline match with stereo sound](https://github.com/brianmayclone/anyos/issues/1453)
through WXE. In the [Android section of the Store](docs/axe/README.md#play-the-f-droid-games),
choose **Unciv** and select **Quickstart** to generate a world. The tested
Android games discard saves on exit. To try the bundled [Orbit sample](assets/screenshots/anyos-axe-orbit.png),
run `axe play` and click the moving planet.

| Xonotic · Windows edition on WXE | Unciv · Android edition on AXE |
|:---:|:---:|
| [![Xonotic · Windows edition on WXE](assets/screenshots/anyos-xonotic-wxe.png)](assets/screenshots/anyos-xonotic-wxe.png) | [![Unciv · Android edition on AXE](assets/screenshots/anyos-unciv-axe.png)](assets/screenshots/anyos-unciv-axe.png) |

Linux and Windows apps can also [play audio together](tests/audio/README.md).
The test captured both applications in one stereo output stream.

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
The local model picks a sentence from each preview. The runner treats
message text as data.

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

A separate
[Windows graphics test](docs/wxe/ui.md#verification) compared the same
0 A.D. scene at 1600 × 1200. The game counter averaged **39.91 FPS** with
VirGL on an RTX 5090 and **4.00 FPS** with llvmpipe. A later VirGL run
averaged 29.18 FPS. These counters measure the game engine.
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

Choose directory setup in the installer or open **Settings → Profile → AD / LDAP**
as the local administrator. Enter a domain, username and password to
[join Active Directory](docs/directory-login.md#join-active-directory).
anyOS discovers the controller, creates the computer account and sets up
a private home for the user. It checks current group membership at sign-in and
[refreshes console sign-in rights from SYSVOL](docs/directory-login.md#automatic-computer-policy).
WXE receives the account identity without the password.

In Finder, press **Ctrl+L** and enter `\\server\share` to open a
[network folder](docs/smb.md). Private SMB2 connections require signing.
Finder asks before following a DFS referral and requests a separate sign-in
for a private destination. Guest mounts are visible to all local accounts.

## App compatibility

[**Browse all software tests →**](docs/app-compatibility.md)

| In development | Latest verified milestone | Still open |
|---|---|---|
| [Microsoft Word](docs/wxe/office.md) | The document window, ribbon and [File → Open](assets/screenshots/anyos-word-open-wxe.png) appear. | Existing documents fail to open. |
| [Microsoft Teams for Windows](https://github.com/brianmayclone/anyos/issues/1407) | The extracted client starts logging and initializes COM. | The client has yet to display its first window. |
| [X-Plane 12](https://github.com/brianmayclone/anyos/issues/1461) | The Windows demo reaches the SR22 cockpit with [additional graphics drivers](https://github.com/brianmayclone/anyos/issues/1514). | Audio and frame rate need work. The test guest averaged 11 FPS. |

## Try anyOS

1. Download an [x86-64 release](https://github.com/brianmayclone/anyos/releases/latest) and create a disposable VM. For a disk image, decompress it with Zstandard and select the matching UEFI or BIOS firmware. **The demo administrator has no password. Keep the VM isolated.**
2. For a fresh installation, boot the installer ISO with an empty virtual disk. Choose the language and keyboard layout, review the target and create your own administrator account. Remove the ISO before rebooting.
3. Open the App Store from the Dock or press **Alt+R** and type **Terminal**. Check [app compatibility](docs/app-compatibility.md) before installing third-party software.

The [offline installer tests](https://github.com/brianmayclone/anyos/issues/1221)
reached the desktop after reboot under both UEFI and legacy BIOS. The tested
media prepared LXE and WXE and checked the AXE runtime without a network connection.

[Installation screen](assets/screenshots/anyos-installer-welcome.png) · [System updates](docs/system-updates.md) · [Notebook hardware](docs/notebook-hardware.md)

## Build and boot

[Build from source](docs/README.md#build-and-boot) · [Explore the architecture](docs/architecture.md) · [Run the tests](docs/README.md#testing) · [Contribute](docs/README.md#contributing)

anyOS is distributed under the [MIT License](LICENSE). Third-party software
and model data retain their own licenses, including
[FFmpeg](third_party/ffmpeg/COPYING.LGPLv2.1),
[Qwen2.5](sysroot/System/Library/Models/Qwen-NOTICE.txt) and
[TinyStories](sysroot/System/Library/Models/README.txt).
