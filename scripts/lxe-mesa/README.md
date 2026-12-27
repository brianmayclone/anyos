# Vulkan library of Linux programs

Linux programs reach the [graphics interface of anyOS](../../docs/graphics-api.md)
through Mesa's Venus library. It uses the anyOS syscall and needs a
display-capable LXE process. The virtual card or the graphics service computes.
Mesa sends the finished pictures to LXEGUI over X11 with a copy.

The build of anyOS makes the library and puts it into the image together with
the graphics service. How programs find it is described in
[Vulkan on LXE](../../docs/lxe/vulkan.md#what-runs-where).

## Build

```sh
scripts/build_lxe_vulkan.py build/lxe-vulkan
```

[The script](../build_lxe_vulkan.py) needs clang, ninja, pkg-config, dpkg-deb,
patch and curl. It builds Mesa 25.1.9 with these changes:

| File | Purpose |
|---|---|
| `venus.patch`, `vn_renderer_lxe.c` | Talk to the anyOS kernel instead of a DRM device |
| `wake.patch` | Wake the other side directly instead of polling |
| `lost.patch` | Report a lost device when the renderer ends |
| `commands.patch` | Build long command buffers from blocks of at most 4 MiB, because the kernel refuses larger ones |
| `rings.patch` | Threads beyond the command rings that the kernel gives a program share the main one, instead of waiting without end |
| `device.patch` | Come before the driver of the distribution |
| `picture.patch` | Hand finished pictures to the X server in shared memory |

It builds against the Debian 12 packages in `packages.json`, and
for programs of 32 bits against those in `packages-i386.json`. Each one is
checked against its SHA-256. They come from Debian's archive of old packages,
so they stay available after updates. The library needs only packages that
Debian's own Vulkan drivers need too. xcb-util-keysyms is linked in, because
those drivers do not bring it.

## Limits

Only coherent host-visible mappings up to 256 MiB are supported. Command
buffers use mappings of at most 4 MiB. The
[graphics service](../../docs/graphics-api.md#kernel-calls) and virtual cards
take memory back while the program runs. External memory handles, direct scanout
and renderer sync objects are unavailable. The render server reported live
objects on exit in the AirSim test. New monitors
are not noticed by programs that draw without a window system, because Debian's
drivers do not bring libudev.
