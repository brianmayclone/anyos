# Minecraft Java Edition on LXE

**The launcher works on x86-64. Gameplay is unverified.** The Debian Bookworm guest starts OpenJDK
17.0.19 and the official Minecraft Launcher 2.1.3 bootstrap. The bootstrap
downloaded the launcher over HTTPS and started its updated executable.
The executable fetched the browser runtime and created its local profile.
The updated launcher (3.46.10-2.6.12, Chromium Embedded Framework 127)
rendered its sign-in screen on the anyOS desktop with both llvmpipe and
VirGL. Tab and Shift+Tab moved focus between the language selector and
account controls. Enter on Sign In opened Microsoft's email or phone
prompt. Testing stopped before any account information was entered. The
launcher displayed a warning about support for older Linux distributions.
Track [launcher progress](https://github.com/brianmayclone/anyos/issues/13)
and [GLFW window setup](https://github.com/brianmayclone/anyos/issues/18).

[![The official Minecraft sign-in screen running on the anyOS desktop through LXE](../../assets/screenshots/anyos-minecraft-launcher.png)](../../assets/screenshots/anyos-minecraft-launcher.png)

## Installation

Set up LXE in LXE Manager. Save the official Debian package from the
[Minecraft download page](https://www.minecraft.net/en-us/download)
as /Downloads/Minecraft.deb on the anyOS volume, or substitute its actual
anyOS path. Run these commands in the anyOS terminal.

~~~sh
lxe apt install -y base-files libc-bin coreutils dash bash default-jre libgtk-3-0 libnspr4 libnss3 libxss1 libxtst6 libx11-xcb1 libgbm1 libasound2 wget libcurl4 fontconfig fonts-dejavu-core ca-certificates libopengl0 libgl1-mesa-dri libglx-mesa0
lxe apt install -y libegl1 libsecret-1-0 hostname libvulkan1 mesa-vulkan-drivers libudev1
lxe pkg install /Downloads/Minecraft.deb
lxe run --user /usr/bin/java -version
lxe gui --user /usr/bin/minecraft-launcher
~~~

The package's desktop entry appears as **Minecraft Launcher** directly in
Applications. The updater uses a private Linux home. Keep the network
connected and allow space for the launcher's own runtime and game files.
If you installed an earlier set of prerequisites, run
`lxe apt install -y libopengl0`. The updated launcher needs Debian's
`libOpenGL.so.0` in addition to the GLX implementation.

## Try a world manually

The [official Java Edition demo](https://help.minecraft.net/hc/en-us/articles/4408948974989-Minecraft-Java-Edition-Demo-Mode-)
requires a Microsoft account. Players who do not own the game can try
single-player Survival for about 100 minutes after signing in.

Open Minecraft Launcher in Applications, select **Sign In** and complete
the Microsoft prompt yourself. Choose Java Edition and start the demo or
the full game. Check that the world loads, the mouse turns the camera,
movement and jumping respond, and block sounds play. Save and reopen the
world in the same session. For [issue #13](https://github.com/brianmayclone/anyos/issues/13),
record only the game version, renderer, performance observations and the
technical outcome. Keep account information and logs private.

For a disposable desktop on a Linux host with KVM and QEMU's GTK frontend,
use a fresh output directory and a local copy of the official Debian package.

~~~sh
python3 tests/compat/minecraft.py --interactive --output /tmp/lxe-play \
    --launcher-deb /path/to/Minecraft.deb
~~~

The first run installs the package on a 12 GiB virtual disk. To reuse that
installation, run the following command.

~~~sh
python3 tests/compat/minecraft.py --interactive --image /tmp/lxe-play/guest.img
~~~

The interactive VM uses VirGL and SDL audio by default. For standard VGA
use `--software`. If needed, select `--audio-backend pipewire`, `pa` or
`alsa`. The interactive desktop disables
the test monitor and serial output and takes no screenshots or audio
recordings. **Closing this VM discards all changes made in the session**,
including account state, downloads and saved worlds.

## Runtime details

* [Java Edition 26.1](https://www.minecraft.net/en-us/article/minecraft-java-edition-26-1)
  requires Java 25 and includes Microsoft's build of OpenJDK. Leave the
  launcher's Java selection at its default. Debian's OpenJDK 17 test covers
  the system Java command. The separate [Java 25 and LWJGL checks](java.md)
  run independently of the launcher and keep Debian's alternatives intact.
* Linux x86-64 processes can handle synchronous page faults using SIGSEGV
  and resume via ucontext. This lets HotSpot complete its CPU checks.
* The read-only NETLINK_ROUTE interface dumps expose the anyOS loopback and
  primary interface to glibc. Listeners can subscribe to primary link,
  IPv4 and IPv6 address changes. Duplicated descriptors share a cursor.
  If subscribed updates fall out of the 32-entry history, the next read
  reports `ENOBUFS` so clients can refresh their snapshot. Network
  configuration stays in anyOS.
* Linux device monitors can subscribe to native USB registration and
  removal through NETLINK_KOBJECT_UEVENT. The test compares libudev's
  kernel monitor to an independent raw netlink socket. LXE does not
  run a Linux udev daemon or execute udev rules.
* During Debian ca-certificates installation or repair, LXE builds a
  missing /etc/ssl/certs/ca-certificates.crt from the package's Mozilla
  certificate list. An existing bundle remains untouched. When
  /etc/ca-certificates.conf exists, only explicitly selected entries are
  included and exclusions win. Keep TLS certificate verification enabled.
* LXEGUI keeps the local X11 display available when an updater closes
  its first window and the next client starts in the same launch.
  GTK and Chromium use multiple X11 connections. They share atom names,
  route window properties and translate coordinates across connections.
  BIG-REQUESTS accepts extended X11 frames up to 2 MiB.
* The VirGL endpoint serves up to eight Mesa clients on one display.
  Each stream owns its resource table and uses separate VirGL subcontexts.
  In the launcher test three clients connected before the first full frame.
* Linux unmapping of unrelated memory leaves the framebuffer untouched.
  At 1440×900, fbdev reports 5,184,000 bytes for the visible pixels while
  anyOS allocates shared memory in whole pages.
* GLFW uses the available GLX driver. Check the renderer reported by the
  Java probe before attributing results to hardware. The separate GLFW
  Vulkan availability check only detects a loader with an ICD. Use
  [lxe vulkan](vulkan.md) to identify Vulkan devices.

## Graphics verification

The Java GLFW test created a core context, cleared two frames to different
colors and verified both pixels with GL readback. The standard VGA guest
reported OpenGL 4.5 on llvmpipe. On a shared NVIDIA render node the same
command automatically selected VirGL and reported OpenGL 4.1. Both runs
used Mesa 22.3.6. After installing `libvulkan1` and `mesa-vulkan-drivers`,
GLFW detected a Vulkan loader and ICD on both opens. This check also
succeeds on a software Vulkan implementation.
These tests cover the JVM graphics path. Actual Minecraft frame rates
and native NVIDIA initialization on physical hardware remain unverified.

## Audio verification

The Debian OpenAL Soft 1.19.1 library played two generated tones through the
default ALSA output. An offline anyOS guest test measured 440.0 Hz and
660.0 Hz in separate one-second intervals at the AC’97 output. This checks
the audio path independently of Minecraft. In-game sound and physical
speaker output remain unverified.

## Reproduce

On a Linux host with a built anyOS image, KVM, a C compiler, libudev.so.1
and development files for OpenGL and GLFW, use a fresh output directory.

~~~sh
python3 tests/compat/minecraft.py --output /tmp/lxe-java --usb-hotplug
~~~

Add `--openal` for the separate audio test. The host needs OpenAL development
files and the [anyOS ALSA plug-in](cli.md) must be present in the image.
Only the offline audio test captures the generated playback.

Add `--controls` to check input in a separate GLFW window. The probe holds W,
uses both mouse buttons and captures relative movement across the window edge
with `GLFW_CURSOR_DISABLED`. Alt+R opens the anyOS Runner. The test checks
that GLFW releases W when focus leaves the window, then accepts keyboard
and mouse input again after focus returns. This covers input delivery
independently of the game.

The test installs Debian dependencies and runs signal, interface, libudev
and Java checks. An fbdev probe checks that unmapping other memory retains
the current framebuffer. The optional `--usb-hotplug` flag adds an xHCI controller
and attaches and removes a mouse after the guest subscribes to changes.
The Java source exercises native threads, direct buffers and JNI.
The graphics check requests an OpenGL 3.3 core context, reads back two
colors and swaps buffers. It closes the display, initializes GLFW again
and repeats the test in a second window. Adding
`--launcher-deb /path/to/Minecraft.deb` checks the online update, handoff
to the downloaded client and startup log. Inspect the screenshots before
and after Shift+Tab to verify keyboard focus without opening a login flow.
Use `--host-gpu` with a supported render node to test the shared EGL path.
Sign-in remains manual. Keep launcher binaries, game files, logs and
account data private.
