# LXE Documentation

**Beta testing**

`lxe` is the Linux Experience Extension for anyOS. It runs selected Linux
x86-64 and i386 binaries on the anyOS kernel without starting a Linux VM.

LXE stores its Debian environment in an anyOS directory. To boot a
separate guest operating system with its own kernel, use the
[AVM control center](../avm-control-center.md).

The [guest tests](../../tests/compat/README.md) cover Debian setup,
package extraction, execution after reboot and tools including Node.js,
gh and Rust. The [X11 tests](../../tests/compat/linux_gui.md) exercise
desktop applications. Chrome 159 passed local navigation, keyboard, canvas
and scrolling checks on one and four virtual CPUs. Mesa llvmpipe
passed the direct GLX pixel tests. [GLX on LXE](glx.md) also supports
experimental indirect rendering and direct Mesa virpipe through the
anyOS driver. Chrome blocked WebGL on llvmpipe. With `lxe chrome --virgl`
it passed a WebGL 2 shader and pixel readback test on a shared RTX 5090.
The Chrome tests use local pages only. Linux sandbox support is incomplete.

## Setting up LXE

Open **LXE Manager** under **Applications → Management**, choose
**Install LXE and app** from a Linux app in the [App Store](../app-store.md),
or run `lxe setup` in Terminal. All three use the same Debian bootstrap.
Once it finishes, run `lxe run /usr/bin/apt --version` to check the
installed APT binary.

An incomplete cached Debian index can leave APT visible while one of its
dependencies is missing. During setup, LXE retries once with a fresh index
if it cannot resolve the package plan or prefetch archives from a cached
list. It can still try individual downloads when a plan is available.
If setup keeps failing, check access to the configured Debian mirror and
available disk space. Run `lxe setup` in Terminal to identify the failing
package. Refreshing Store metadata alone does not rebuild the Debian
dependency index. This retry covers initial setup, not general repair of
installed packages.

### Desktop applications

Use the [App Store](../app-store.md) or install Debian packages with
`lxe apt install -y <package>`. Visible desktop entries appear directly in
[Finder](cli.md#desktop-applications-in-finder). Check the tested workflows
for [Audacity](cli.md#audacity), [Blender](cli.md#blender),
[LibreOffice](cli.md#libreoffice), [Google Chrome](cli.md#starting-an-installed-google-chrome),
[Firefox ESR and Thunderbird](cli.md#firefox-esr-and-thunderbird),
[Java 25 and LWJGL](java.md), [Android Studio](android-studio.md),
[Minecraft Launcher](minecraft.md) and
[ChatGPT and Claude](vendor-desktops.md).

For [XBoard](https://github.com/brianmayclone/anyos/issues/483), the Store
also installs the Fairy-Max chess engine. The equivalent Terminal command
is `lxe apt install -y xboard fairymax`. If XBoard was installed earlier
and reports a missing engine, install `fairymax` and reopen XBoard.

For Ristretto the Store also installs Tumbler. If the image viewer reports
a missing thumbnail service, run `lxe apt install -y tumbler` and restart
Ristretto. The viewer can open full images without the service.

The Store's [companion list](../../apps/store/debian-companions.tsv)
pairs each desktop package with a recommended Debian package needed by
its default configuration. Each row contains two tab-separated package IDs. A
program can have several rows: KDevelop and GNOME Builder bring a compiler
and their build tools this way.

The [Debian desktop tests](https://github.com/brianmayclone/anyos/issues/735)
cover these additional workflows on x86-64.

| Package | Verified in anyOS | Remaining checks |
| --- | --- | --- |
| `inkscape` | Open an SVG, drag a rectangle, save and export the edited file to PNG. The exported pixels matched the new position. | Complex documents and extensions |
| `sqlitebrowser` | Create a database in Home, import CSV using the mouse or keyboard, run SQL and read back a committed row after restart. SQLite’s integrity check passed. | Large imports and simultaneous writers |
| `kicad` | Create a project, edit and save a two-pad PCB, then rotate and zoom the board in 3D. | The test covered a copper trace, drill holes and silkscreen. Component models and hardware acceleration remain unverified. |
| `kdenlive` | Import a clip, insert its video and audio on the timeline and render an H.264/AAC MP4. | Drag the clip to the timeline to keep every frame. [Quitting after export](https://github.com/brianmayclone/anyos/issues/774) returns to the shell. |

Kdenlive requires a [session bus](https://github.com/brianmayclone/anyos/issues/750).
LXE starts it automatically when you open the installed desktop entry with
`lxe desktop-run org.kde.kdenlive.desktop`. The first launch
reports missing MediaInfo and Frei0r packages. Choose **OK** to continue
without their optional features.

In Kdenlive 22.12.3, selecting the project bin clip and pressing **V**
[omitted the last frame](https://github.com/brianmayclone/anyos/issues/773)
of a two-second, 320 × 240 test clip at 25 fps. The saved MLT render script
contained all 50 frames in the bin. Both timeline tracks ended at 1.920 s
(frame 48) and the full-project export requested frames 0 through 48.
The MP4 decoded to those 49 frames with 1.962 s of AAC audio. A direct MLT
render of the source retained all 50 frames.

**Drag the clip from the project bin to the start of the first video track**
to include the entire clip. With this method both tracks ended at 1.960 s
(frame 49). Kdenlive requested frames 0 through 49 and the exported MP4
decoded to all 50 frames with 2.005 s of AAC audio. To repeat the measurement,
use **Generate Script** and **Render to File** on the same timeline and
check the files with [lxe_kdenlive.py](../../tests/compat/lxe_kdenlive.py).

After export, close the render dialog and press **Ctrl+Q**. Save the
project if you want to keep editing it. In the test with **Do Not Save**,
the editor and both render workers returned status 0. The private D-Bus
session also stopped. Closing an empty project worked as well.

To verify cleanup, run `ps -ax` when the shell returns and include its
output in the guest serial log. Use `--log serial.log` with the export
check above or `python3 tests/compat/lxe_kdenlive.py --empty-log serial.log`
for the empty project.

### DaVinci Resolve Free

[![DaVinci Resolve Free editor with the anyOS menu bar and Dock](../../assets/screenshots/anyos-resolve-editor.png)](../../assets/screenshots/anyos-resolve-editor.png)

The Full HD capture above shows the editor running in an anyOS VM.
The two captures below show project creation and the timeline dialog
in a separate 1024 × 768 session.

| Project Manager | Create New Timeline |
|:---:|:---:|
| [![Start a new local project in Resolve](../../assets/screenshots/anyos-resolve-project.png)](../../assets/screenshots/anyos-resolve-project.png) | [![Resolve timeline settings in the editor](../../assets/screenshots/anyos-resolve-timeline.png)](../../assets/screenshots/anyos-resolve-timeline.png) |

Version 21.2.2 for Linux installs in a Debian Bookworm LXE guest. The
vendor installer writes to `/opt/resolve`. Running `lxe apps` publishes
**DaVinci Resolve** in Applications with its own icon. The installed
executable matched the unpacked file by SHA-256 and survived a cold boot.

On a root-owned installation, prepare these two directories once during
setup. The first launch otherwise exits with status zero before showing
a window. Keep the installation tree owned by the installer.

```sh
lxe run /bin/mkdir -p "/opt/resolve/Apple Immersive/Calibration" /opt/resolve/Immersive/Canon/STMap
lxe gui --user /opt/resolve/bin/resolve
```

**Quick Setup works.** The welcome assistant accepted the HD preset,
media folder and keyboard layout. Resolve then loaded video plug-ins
and initialized Fairlight. The standard VGA guest used llvmpipe and
aborted before the project manager appeared.

With the optional [Grid OpenCL driver](grid.md) and its GLX buffer
transfer enabled in a [shared GPU guest](glx.md), **Resolve 21.2.2
opened the editing workspace**. Resolve created an OpenGL 4.5 context
on AMD Raphael through VirGL and Mesa 25.0.7 from Bookworm backports.
It selected the virtual Grid device for OpenCL and reused the DVIP
context. The test boot used an explicit ICD selection. The stock
VGA configuration does not provide this setup. The project database
retained the new timeline after exit. Resolve still aborts when
[rendering the first frame](https://github.com/brianmayclone/anyos/issues/596).
Playback and export remain unverified. See [OpenCL support](https://github.com/brianmayclone/anyos/issues/508)
and [the compatibility issue](https://github.com/brianmayclone/anyos/issues/488)
for the current result. The installer is available separately from
[Blackmagic Design](https://www.blackmagicdesign.com/event/davinciresolvedownload).

### Desktop scaling

`lxe gui` exposes the primary display in physical X11 pixels. Setup dimensions
in millimetres describe the selected effective DPI. The root window supplies
`RESOURCE_MANAGER` with `Xft.dpi`, XSETTINGS with `Xft/DPI` and the GDK integer
window factor and unscaled font resolution. The EWMH work area accounts for
desktop insets. X11 drawables use a device-pixel canvas with a logical AnyUI
window around it. The bridge converts pointer coordinates back to X11 units.

On desktop changes, clients selecting PropertyChangeMask receive updates for
changed root properties. Applications that cache the initial geometry or ignore
Xft and XSETTINGS may require a restart or their own scale setting. There is
no per-monitor XRandR emulation. See the [DPI tests](../../tests/compat/README.md#dpi).

### Window size

Windows of Linux programs can be resized with the mouse and maximized with the
green button. The limits in `WM_NORMAL_HINTS` apply: a window with a fixed size
has no green button. While the edge is dragged, a program gets at most 20 new
sizes per second. The [test](../../tests/compat/linux_resize.py) also covers a
program that draws slowly.

### Qt desktop integration

When installing Qt GUI applications that use Qt D-Bus, LXE includes the
session bus daemon. For graphical sessions with Adwaita icons installed,
the launcher selects Qt’s GNOME platform theme unless the caller has set
`QT_QPA_PLATFORMTHEME`. This lets Qt find standard toolbar icons without
requiring a full GNOME desktop.

### Keyboard and pointer input

Each LXE display exposes a keyboard and a pointer through core X11 and
a subset of XInput 2.0. GTK 4 clients can query the device pair and select
key, button, motion and focus events. The bridge keeps input private to
the application display. It does not expose host-wide input or touch
devices. Visible pointers use the native cursor artwork.

The desktop applies the keyboard layout. Programs see one fixed keymap,
through the core requests and XKB alike. Its third and fourth levels hold
the other characters of the desktop's layouts, such as umlauts and the euro
sign. AltGr is the key that selects the third level.

Older GDK builds can read an uninitialized modifier table on their first
XI2 key press without XKB. LXE therefore sets `GDK_CORE_DEVICE_EVENTS=1`
for graphical launches. GTK 3 then uses core events. GTK 4 still uses XI2.
Use the normal `lxe gui <program>` launch path, which provides this default.

The display has no RENDER and no MIT-SHM extension. GTK 3 would fetch the
pixels below every blended picture and send them back. LXE therefore sets
`GDK_RENDERING=image`: GTK 3 draws a frame in its own memory and sends only the
result. A frame with 20 blended pictures took 16 ms instead of 65 ms. Other
values can be set with `lxe gui /usr/bin/env GDK_RENDERING=similar <program>`.

The [libXi probe](../../tests/compat/linux_x11_xi2.c) checks discovery,
selection and pointer coordinates. Build it on Linux with the X11 and
libXi development packages, then run it through `lxe gui --user` in a
guest with those runtime libraries.

```sh
cc -O2 -Wall -Wextra tests/compat/linux_x11_xi2.c -lX11 -lXi -o xi2-test
xvfb-run -a ./xi2-test
```

## Documents

- [Kernel Extensions](kernel-extensions.md)
  describes the kernel-side ABI personality, Linux syscall dispatch, ELF
  loader, memory layout, Linux base path translation and current compatibility
  boundaries.
- [CLI and Linux Base](cli.md)
  describes `/System/bin/lxe`, Linux base initialization, Debian package installation,
  configuration keys and the download/extract pipeline.
- [Vulkan on LXE](vulkan.md)
- [Offline GPU compute](grid.md)
  covers device discovery, Mesa software rendering, X11 presentation and
  the compute and readback test.
- [Debugging](debugging.md)
  describes the current diagnostics for missing syscalls, loader failures,
  package downloads, gzip/tar extraction and Linux process crashes.
- [anyOS roadmap](../roadmaps/anyos-roadmap.md) covers future priorities.
  See [tested applications](../app-compatibility.md) for current results.

## Current Scope

The main supported path is one Debian 12 Bookworm amd64 Linux base
bootstrapped from `deb.debian.org`. The [i386 tests](../../tests/compat/linux_gui.md#linux-i386-compatibility-mode)
stage the 32-bit interpreter and libraries separately. A default installation
does not yet resolve Debian multiarch packages automatically.

```sh
lxe setup
lxe apt install -y <package>
lxe run /usr/bin/<tool> [args...]
```

The kernel can load dynamic glibc binaries through `PT_INTERP`, build a
Linux-style initial stack with `argc`/`argv`/`envp`/`auxv`, dispatch a growing
subset of Linux syscalls and translate Linux paths into the active lxe Linux
base.

The implementation is still intentionally narrow. Unsupported syscalls return
Linux `-ENOSYS`; known compatibility shims are added only when a real binary
needs them and when the anyOS behavior can be made explicit.

## Main Components

| Area | Files |
| --- | --- |
| CLI entry point | `bin/lxe/src/main.rs` |
| Core library | `libs/liblxecore/src` |
| CLI config / confd manifest | `libs/liblxecore/src/config.rs` |
| CLI model types | `libs/liblxecore/src/model.rs` |
| Linux syscall dispatch | `kernel/src/syscall/linux/` |
| lxe spawn syscall | `kernel/src/syscall/handlers/process.rs` |
| ELF32 and ELF64 headers / Linux initial stack | `kernel/src/task/loader/elf.rs`, `kernel/src/task/loader/linux.rs` |
| ABI personality | `kernel/src/task/abi.rs`, scheduler thread state |
| VMA / mmap allocation | `kernel/src/memory/vma.rs`, `kernel/src/memory/user_vmap.rs` |

## Design Rules

- A process is either native anyOS or `LinuxX86_64`; the Linux path is selected
  by kernel thread ABI personality.
- Linux compatibility uses Linux errno semantics: syscall errors are returned
  as negative errno values in `RAX`.
- Linux paths are never allowed to escape the active lxe Linux base.
- The Linux base is ordinary anyOS filesystem content under
  `/System/var/lxe/rootfs`.
- Debian package maintainer scripts are not executed by `lxe`.
- Package symlinks are preserved as symlinks. If symlink creation or
  verification fails, package extraction fails instead of copying the target
  over the link. Hardlinks are materialized because the package archive does
  not currently have a native hardlink operation in the anyOS fs API.
- `lxe init` does not run runtime repair after bootstrap; broken Linux links
  must be fixed in the symlink-aware loader/VFS path instead of by copying
  libraries over package metadata.
- Installed-package markers must prove their payload paths still exist. Stale
  markers are ignored so a half-written Linux base cannot be reported as a
  complete bootstrap.
- `lxe init` writes `<paths/db>/bootstrap-state` while it runs. The file is
  recomputed from validated package markers and lists installed, missing and
  failed bootstrap seed packages so a later `lxe init` can continue.
- `lxed` keeps the state of the whole environment in `confd` under
  `services/lxe/state/installation`: `missing`, `changing` (it is being set up,
  repaired or deleted), `incomplete` or `ready`. It looks at the disk when it
  starts and after each change, also when the program that made the change was
  killed. Only `lxed` writes this value. Programs that need Linux ask
  `liblxecore::readiness::ready()` and offer `lxe setup` first if it is not
  ready. The App Store, LXE Manager, LXE Shell and anyOS Studio do so.
- The CLI reads policy and paths from `confd` via the `services/lxe`
  manifest. Built-in defaults exist so a system can bootstrap without a
  pre-existing config tree.

## Fast Smoke Flow

```sh
lxe status
lxe init
lxe run /usr/bin/uname -m
```

During active development, also watch the serial log for lines beginning with:

```text
lxe linux:
lxe linux brk:
lxe linux mmap:
lxe linux sbrk:
```

Those lines come from the kernel Linux-ABI bridge and usually identify the next
missing syscall, memory mapping issue or loader assumption.
