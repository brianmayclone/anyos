# Minecraft Java Edition on LXE

**Tested with limitations on x86-64.** The Debian Bookworm guest starts OpenJDK
17.0.19 and the official Minecraft Launcher 2.1.3 bootstrap. The bootstrap
reached the official update service over HTTPS and started staging files.
The interactive sign-in window, game runtime, audio and gameplay still need
verification. Use a licensed account only through the official launcher.
Track [launcher progress](https://github.com/brianmayclone/anyos/issues/13)
and [GLFW window setup](https://github.com/brianmayclone/anyos/issues/18).

## Installation

Set up LXE in LXE Manager. Save the official Debian package from the
[Minecraft download page](https://www.minecraft.net/en-us/download)
as /Downloads/Minecraft.deb on the anyOS volume, or substitute its actual
anyOS path. Run these commands in the anyOS terminal.

~~~sh
lxe apt install -y base-files libc-bin coreutils dash bash default-jre libgtk-3-0 libnspr4 libnss3 libxss1 libxtst6 libx11-xcb1 libgbm1 libasound2 wget libcurl4 fontconfig fonts-dejavu-core ca-certificates libgl1-mesa-dri libglx-mesa0
lxe pkg install /Downloads/Minecraft.deb
lxe run --user /usr/bin/java -version
lxe gui --user /usr/bin/minecraft-launcher
~~~

The package's desktop entry appears as **Minecraft Launcher** directly in
Applications. The updater uses a private Linux home. Keep the network
connected and allow space for the launcher's own runtime and game files.

## Runtime details

* LXE follows Debian's default-java selection for the Java command and
  preserves user alternatives. Minecraft versions may require a separate
  Java runtime provided by the official launcher.
* Linux x86-64 processes can handle synchronous page faults using SIGSEGV
  and resume via ucontext. This lets HotSpot complete its CPU checks.
* The read-only NETLINK_ROUTE interface dumps expose the anyOS loopback and
  primary interface to glibc. Network configuration stays in anyOS.
* During Debian ca-certificates installation or repair, LXE builds a
  missing /etc/ssl/certs/ca-certificates.crt from the package's Mozilla
  certificate list. An existing bundle remains untouched. When
  /etc/ca-certificates.conf exists, only explicitly selected entries are
  included and exclusions win. Keep TLS certificate verification enabled.
* GLFW uses the available GLX driver. Check the renderer reported by the
  Java probe before attributing results to hardware. The separate GLFW
  Vulkan availability check only detects a loader with an ICD. Use
  [lxe vulkan](vulkan.md) to identify Vulkan devices.

## Graphics verification

The Java GLFW test created a core context, cleared two frames to different
colors and verified both pixels with GL readback. The standard VGA guest
reported OpenGL 4.5 on llvmpipe. On a shared NVIDIA render node the same
command automatically selected VirGL and reported OpenGL 4.1. Both runs
used Mesa 22.3.6. GLFW found no Vulkan ICD in that Linux installation.
These tests cover the JVM graphics path. Actual Minecraft frame rates
and native NVIDIA initialization on physical hardware remain unverified.

## Reproduce

On a Linux host with a built anyOS image, KVM, a C compiler and development
files for OpenGL and GLFW, use a fresh output directory.

~~~sh
python3 tests/compat/minecraft.py --output /tmp/lxe-java
~~~

The test installs Debian dependencies and runs signal, interface and Java
checks. The Java source exercises native threads, direct buffers and JNI.
The graphics check requests an OpenGL 3.3 core context, reads back two
colors and swaps buffers. Adding --launcher-deb /path/to/Minecraft.deb
enables online updater observation and a screenshot. Sign-in remains
manual. Keep launcher binaries, game files, logs and account data private.
