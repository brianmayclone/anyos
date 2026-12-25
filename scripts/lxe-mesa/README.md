# Optional LXE Vulkan driver for Venus

This Linux x86-64 ICD uses the anyOS Venus syscall introduced in
c07569891. It requires a display-capable LXE process and the
[Venus VM configuration](../../docs/lxe/vulkan.md#hardware-vulkan-in-an-lxe-test-vm).
The host runs Vulkan commands. Mesa sends the resulting images to LXEGUI
over X11 using a CPU copy. This does not enable physical notebook GPUs
when booting anyOS directly.

## Build and stage

Build in a Linux environment compatible with the guest glibc. The test
used Debian bookworm headers and libraries. Install a recent Meson,
Ninja, GCC and G++, pkg-config, Python Mako, PyYAML, packaging, bison,
flex, curl, patch, xz-utils and the development packages for Vulkan,
libdrm, zlib, zstd, X11-XCB, xshmfence and XCB (DRI3, Present, RandR,
Sync, XFixes, SHM and Keysyms).

```sh
scripts/lxe-mesa/build-venus.sh build/lxe-venus
```

The script verifies the Mesa 25.0.7 archive and builds from a fresh
temporary tree. Copy both lxe.json and libvulkan_lxe.so from the output
directory to /opt/venus inside the Linux rootfs of a private overlay.
Keep both files together and install the matching runtime dependencies.
The test needed libxcb-keysyms1 in addition to the desktop runtime.
Run these commands from the anyOS terminal after setting up LXE.

```sh
lxe vulkan --setup
lxe apt install -y libxcb-keysyms1
lxe run --user /usr/bin/env VK_DRIVER_FILES=/opt/venus/lxe.json VK_ICD_FILENAMES=/opt/venus/lxe.json /usr/bin/vulkaninfo --summary
lxe gui --user /usr/bin/env VK_DRIVER_FILES=/opt/venus/lxe.json VK_ICD_FILENAMES=/opt/venus/lxe.json /usr/bin/vkcube
```

Set the variables only for the process under test. Check both the driver
name and the physical device selected by the application. Venus can
enumerate host software devices alongside physical GPUs.

## Limits

Only coherent host-visible mappings up to 256 MiB are supported.
Command buffers use mappings of at most 4 MiB. The
[graphics service](../../docs/graphics-api.md#kernel-calls) takes memory back at
once. With a virtual card, resources are retained until process teardown, so
long sessions can exhaust the mapping slots.
External memory handles, direct scanout and renderer sync objects are
unavailable. The render server reported live objects on exit in the
AirSim test. This is an experimental provider, disabled by default.
