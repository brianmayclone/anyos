# GLX on LXE

The LXE display provides an experimental subset of the
[GLX 1.4 protocol](https://registry.khronos.org/OpenGL/specs/gl/glx1.4.pdf).
The word *direct* in GLX describes where the client dispatches GL commands.
It does not tell you which processor rendered the scene.

| Launch | GL command execution | How the window reaches anyOS |
|---|---|---|
| `lxe gui /path/to/client` | Automatic Mesa selection in the Linux process | X11 PutImage and the native compositor |
| `lxe gui /path/to/client` with a graphics card that a [driver module](../gpu-initialisierung.md) runs | Mesa's driver for the card in the Linux process | The card's buffers through DRI3 and Present, copied by the processor |
| `lxe gui /path/to/client` with a graphics card that runs with [a driver made for Windows](../windows-drivers.md) | Mesa translates to Vulkan (Zink) in the Linux process, the [graphics service](../graphics-api.md) draws on the card | X11 and the native compositor |
| `lxe gui --indirect /path/to/client` | LXE sends a legacy GLX subset to an isolated anyOS graphics driver or the native libgl software rasterizer | Buffer readback to the X11 window and the native compositor |
| `lxe gui --virgl /path/to/client` | Mesa virpipe in the Linux process sends Gallium commands to a native VirGL context | DMA readback, X11 PutImage and the native compositor |

When `/dev/dri/renderD128` exists, the display listens on the local socket
`/tmp/.X11-unix/X<number>` instead of TCP. Only this socket can carry the
descriptors of buffers, so only there LXE offers DRI3 1.2, Present 1.2 and
SYNC 3.1. Buffers are linear with 32 bits per pixel. Present counts 60 pictures
per second, whatever the monitor does. SYNC has fences and plain counters, but
no alarms, and a client cannot wait in it. A client cannot present to a window
of another connection. Other cards and options keep the TCP display.

The default checks for a native isolated VirGL context, a usable capset,
a free local Mesa endpoint and the guest DRI module. If any of these are
unavailable, the Linux driver loader chooses the renderer. Standard VGA
uses llvmpipe. To request software GL explicitly, use
`lxe gui --user --software /path/to/client`. An explicit `--virgl` request
reports initialization failures. The selection applies before the program
starts. LXE does not restart an application that fails to create its own
context. Vulkan uses the installed [ICD manifests](vulkan.md) independently.

For the graphics service, Mesa needs both `zink_dri.so` and the anyOS
Vulkan manifest. When the Linux root also has an i386 DRI directory, LXE
checks both files for that architecture as well. A 64-bit application can
start a 32-bit process. The session helper tries a GLX context on a
one-pixel offscreen surface in a separate process. If the context fails,
the probe crashes or it times out, the helper selects software OpenGL
before starting the application once. Explicit renderer settings take
precedence. Vulkan applications still choose their own device.

For each user and Linux root the session helper remembers the result in
`/dev/shm` until the graphics service registers again or the machine
reboots. Even a temporary failure under load can therefore keep OpenGL on
the CPU until the next registration. Kernels without a registration number
and sessions with alternate Vulkan driver lists, library paths or preloaded
libraries skip this cache. Concurrent first launches may both probe.

With automatic selection, the first session without a cached result runs
the probe even when the executable is a script or only starts another
program. The choice applies to the whole session, including plugins and
child processes. The parent polls the probe for up to ten seconds, sends
SIGKILL on timeout and allows up to 200 ms to collect its exit status.

In an earlier CPU model run, the first glxinfo launch took 856 ms with
the probe. Six warm starts per mode in alternating order had a median of
133 ms with the cached choice and 113 ms with explicit software GL.
This measured lxegui startup to program exec, excluding the first frame.
Individual launches varied. These figures predate the change to probe
on the first session regardless of the executable.

The probe uses the session helper's 64-bit libraries. It cannot catch
a later error in the application, including an incompatible 32-bit library.
Launch paths without the session helper keep Mesa's default selection.
Use `glxinfo -B` to check the actual renderer for each architecture.

The [model test](../../tests/compat/linux_graphics_card.py) runs vulkaninfo,
vkcube and glxgears. It first runs a shell script that starts glxinfo,
then glxinfo directly and then the script again. All three must select
the same Zink renderer. Add `--i386` for a multiarch image with Debian's
`glxgears.i386-linux-gnu`, `glxinfo.i386-linux-gnu`, 32-bit Mesa, the Vulkan
loader and the i686 anyOS ICD. With `--apps`, the test also checks the
renderer of `es2_info` and runs the `glmark2` build scene twice. Mesa uses
24 depth bits with zero stencil bits by default for this scene and eight
stencil bits when requested. Indirect contexts accept the same request using their fixed
buffer. The model presents a software Vulkan driver
as a card. Frame rates from this run only describe that model.

For a separate lifetime test, build `tests/compat/linux_zink_stall.c` with
`cc -fPIC -shared` as `libGL.so.1` and pass its path to `--stall` on a fresh
model boot. This exercises an ignored alarm, software fallback, idle
retirement and a new probe on the next service registration.

Use absolute **Linux** paths for programs outside the usual binary directories. The `--indirect` switch sets
`LIBGL_ALWAYS_INDIRECT=1` for the launched application only. A program
that ignores this Mesa setting can still choose a different backend.
The command does not change installed drivers or system-wide settings.

### Indirect rendering without a hardware context

When a client asks for indirect GLX, LXE first tries the isolated graphics
driver. If initialization or the 4 × 4 pixel test fails, LXE releases that
device before opening [libgl](../../libs/libgl/src/lib.rs) in CPU mode.
The software path compiles its own fixed shaders, draws to a private color
and depth buffer and passes the same pixel test before accepting the
context. It reports `anyOS libgl software indirect GLX` as its renderer.
This path needs the Linux client GLX libraries and works independently
of a Linux DRI module. It provides the same limited command set as the
hardware path. Applications requiring newer OpenGL still need direct Mesa.

To check the fallback on a standard VGA guest, install Pillow on the
build host and use a disk staged with the current `linux_glx_gpu.c`.

```sh
python3 tests/compat/linux_glx.py --cpu-fallback --output build/lxe-glx-cpu
```

Both i386 and x86-64 Mesa clients passed in fresh 768 MiB VGA guests
using the local client libraries. The test checked the renderer name,
two desktop captures, transformed geometry, the front buffer after
120 swaps and an offset viewport after destroying and recreating the
context. A separate i386 application with no Linux DRI module also
reached the CPU path automatically and verified matching front and
back pixels. These results cover the GLX probes only.

### Direct Mesa rendering

`--virgl` sets `GALLIUM_DRIVER=virpipe` for one launch. The [native
endpoint](../../libs/libvirpipe/src/lib.rs) negotiates Mesa vtest v2 or v0 on
`/tmp/.virgl_test` in the guest. The LXE socket listener accepts descendants
of the launcher, including the user helper after it drops privileges.
The display requests VirGL2 from virtio-gpu and falls back to the original
308-byte capset on older devices and kernels. It limits the response to
supported commands and storage modes. It maps Linux
resource handles to its context's resources, submits complete commands
and releases the resources on disconnect. On the shared RTX 5090, Mesa
reported `GLXGPU direct vendor=Mesa/X.org renderer=virgl`. Measure guest swap calls
including IPC separately from the displayed frame rate.

This path supports up to eight concurrent Mesa streams and a subset of
VirGL packets. Contiguous base-level transfers use DMA. Inline uploads
handle partial regions, row padding, mip levels and individual slices.
Readback supports one uncompressed slice at a time. For nonzero mip
levels or slices, the GPU copies the requested rectangle into a temporary
2D surface in the same context before DMA. Unsupported
operations fail the launch. The display, IPC and X11 copies still cost
time. The GLX client does not own the physical device. Keep the default
path on graphics backends without isolated VirGL contexts.

### Testing a dense scene in 0 A.D.

On a VirGL desktop, install Debian Bookworm's 0 A.D. 0.0.26 and launch
the game with a fresh user profile.

```sh
lxe apt install -y 0ad
lxe gui --user --virgl /usr/games/0ad -conf=windowed:true -conf=xres:944 -conf=yres:620 -nosound -quickstart
```

Choose Single Player, Matches, then Acropolis Bay. Select the civic
centre, train a worker, press Escape, tap the left arrow and drag a box
around the workers. Repeat after five minutes. Check that the selected
units appear in the bottom panel and respond to new selections. Watch
the guest log for a rejected resource or a closed VirGL stream.

[Issue #1939](https://github.com/brianmayclone/anyos/issues/1939) reproduced
when Mesa requested a 32 KiB texture with 512 live mappings. A vtest v2
stream now charges six of its 4,096 units for a plain 2D texture up to
512 × 512 or a buffer up to 256 KiB. Larger objects, persistent buffers
and temporary layer copies cost eight units. Each shared mapping still
has a 32 MiB limit, with 512 MiB total per stream. System-wide file
descriptor availability may limit concurrent clients sooner.

A plain 2D texture may have up to 8192 × 8192 texels, the size of a large
atlas in newer games. It costs four times as much as one of 4096 × 4096.
Uploads of more than 32 MiB over the socket or pipe pass to the device in
bands of about 1 MiB, up to 256 MiB for one image.

### What a VirGL measurement covers

The anyOS VirtIO GPU driver owns the guest context, command queue and
transfer buffers. The host renderer executes the submitted commands on
the GPU selected for the virtual machine. A successful VirGL run verifies
this virtual device path. Bare-metal support for a physical GPU requires
a separate test with its native driver.

The LXE endpoint sizes each inline upload to the smaller of the driver's
submission limit and the VirGL packet limit. It reuses staging memory per
connection and clears padding in the final word. The command stream uses
a local Unix socket. The X11 client sends the resulting image over IPv4
loopback. A 1366 × 850 image at four bytes per pixel carries 4,644,400
bytes before X11 headers, or about 266 MiB/s at 60 frames per second.

Measure frame intervals during gameplay as well as the application's FPS
counter. A completed DMA readback precedes X11 presentation and compositor
scanout. Record the resolution, workload, renderer and concurrent guests
when comparing runs.

## Reproducing the driver test

[![A Linux GLX client drawing a triangle through the anyOS driver](../../assets/screenshots/anyos-glx-gpu.png)](../../assets/screenshots/anyos-glx-gpu.png)

Run the [GLX setup test](../../tests/compat/linux_gui.md#linux-glx-under-lxe)
from the repository root with Linux X11 and GL development headers
installed. Use a fresh output directory. It builds both Linux clients,
bootstraps Debian, installs `libgl1`, `libglx-mesa0` and
`libgl1-mesa-dri`, runs `lxe ldconfig` and checks direct GLX on standard VGA.
The [indirect client](../../tests/compat/linux_glx_gpu.c) is installed at
`/opt/glxgpu` in that same Linux root.

```sh
python3 tests/compat/linux_glx.py --pbuffer --output build/lxe-glx
```

With a shared NVIDIA render node on a Linux KVM host, the optional test
boots this image in a disposable, offline snapshot.

```sh
python3 tests/graphics/shared_gpu.py --host-gpu nvidia --image build/lxe-glx/guest.img --glx --virpipe
python3 tests/graphics/shared_gpu.py --host-gpu amd --image build/lxe-glx/guest.img --virpipe-compute
```

The optional `--virpipe-compute` test also requests a direct core profile,
checks the last pixel of a 16,384 × 1 framebuffer, dispatches four GLSL
work groups and checks all 32 shader storage buffer values. The maximum
2D axis is 16,384 when supported by the device. Each allocation still
has a 16,777,216-texel budget across samples and layers.

| Shared EGL renderer | Mesa | Core and compatibility | Vertex uniform blocks | ES |
| --- | --- | --- | --- | --- |
| GeForce RTX 5090 | 22.3.6 | 4.2 | 13 | 3.2 |
| Radeon Raphael | 22.3.6 | 4.3 | 14 | 3.2 |
| GeForce RTX 5090 | 25.0.7 | 4.2 | 13 | 3.2 |
| Radeon Raphael | 25.0.7 | 4.5 | 14 | 3.2 |

Both GPUs passed the compute and framebuffer checks without version overrides.
OpenGL 4.3 requires 14 vertex uniform blocks. The vtest transport in Mesa
22.3.6 lacks coherent persistent mappings required for OpenGL 4.4.
A successful GL compute dispatch does not register an OpenCL device.

### OpenGL 4.5 on shared AMD graphics

Use the matching Debian Bookworm backports packages for Mesa 25.0.7
(`libglx-mesa0`, `libgl1-mesa-dri`, `mesa-libgallium`, `libgbm1` and
the corresponding libdrm dependencies). Rebuild the Linux GLX client
above before running the stricter check.

```sh
python3 tests/graphics/shared_gpu.py --host-gpu amd --image build/lxe-glx/guest.img --virpipe-gl45
```

This requires creation of a 4.5 core context. It creates a 3 MiB buffer
with direct state access, keeps its last page mapped and checks two
CPU-to-shader-to-CPU round trips after `glFinish` without remapping.
The last page lies beyond the kernel's 2 MiB staging area.

The native endpoint shares fixed-size anonymous files via `SCM_RIGHTS`
and Linux `MAP_SHARED`. It enables persistent storage only on a v2
stream whose renderer reports buffer storage. At submission boundaries
it uploads mapped data and publishes GPU changes before replying to
client fences. This costs a DMA round trip per persistent buffer.
It is a staged implementation with a 32 MiB persistent budget and
128 MiB total shared storage per stream. The ordinary v0 transport
remains available to older kernels. These results apply to VirGL with
a shared render node. Bare-metal OpenGL and full conformance testing
remain separate work.

For manual operation, boot the prepared image with VirGL and run
`lxe gui --indirect /opt/glxgpu` in the anyOS terminal. Press Space after
each of the two colored frames. The program checks the vendor, renderer,
a background pixel and four interpolated colors per frame. The test
harness separately samples the desktop after each of these two swaps.

The third frame runs automatically. It uses an orthographic projection
and rotates a scaled triangle by 90 degrees on the right. After restoring
the modelview matrix, the client translates a quad to the left. It checks
the matrix values, restored stack depth, three interpolated colors, both
halves of the quad and the clear region between the shapes. The checks
read the back buffer before swapping. Look for
`GLXGPU transformed triangle and quad PASS` in the guest log.

A final burst of 120 swaps ends with XSync and a read of the X11 front
buffer. The time covers the burst and driver readback. Monitor refresh
and compositor presentation rates require separate measurements.

The RTX 5090 run returned `anyOS virgl indirect GLX`. Both desktop
captures matched, the transformed frame passed all six pixel checks,
and the client and launcher exited successfully. The GPU remained shared via the
host's EGL context. A different VirGL host can use a CPU renderer.

## Matrix and protocol checks

The [wire tests](../../tests/compat/linux_glx_transform.rs) use a recording
driver and require no display. They check the uniform and index data
submitted by the GLX renderer, stack limits and error handling, typed
query replies, matrix order, axis normalization and perspective clip
coordinates. Run from the repository root.

```sh
d=$(mktemp -d)
rustc --edition 2021 --test tests/compat/linux_glx_transform.rs -o "$d/transform"
"$d/transform" >"$d/transform.log" 2>&1
cat "$d/transform.log"
```

## Implementation and limits

* [The server](../../bin/lxegui/src/x11/glx.rs) exposes two double-buffered
  TrueColor framebuffer configurations. RGB24 is the default. ARGB32
  preserves transparency for clients drawing their own window edges.
  The server tracks context and drawable IDs per connection and supports
  offscreen pbuffers for both formats. At map time, LXE honors explicit
  Motif decoration flags and the EWMH splash type. Managed borderless
  windows can take focus. Override-redirect popups do not take focus.
  LXE fits oversized managed borderless ARGB windows and splash screens
  to the work area, keeping the original X11 pixel buffer and mapping
  pointer coordinates back to that buffer.
  The X11 root publishes the desktop geometry separately from
  [the usable work area](https://specifications.freedesktop.org/wm/latest/ar01s03.html).
* [Indirect rendering](../../bin/lxegui/src/x11/indirect.rs) requires
  shader creation and a successful color probe. The software renderer
  permits one active context per launcher process. The implementation
  supports one current indirect context per X11 connection, colored
  triangles, strips, fans and quads, clear, viewport, a subset of
  depth state, RGBA8 reads and swaps. Each complete quad becomes two
  indexed triangles. The GL version string identifies an experimental
  subset. Full OpenGL conformance remains untested.
* [Matrix state](../../bin/lxegui/src/x11/indirect/transform.rs) supports
  modelview and projection stacks with 32 and 8 entries, respectively.
  Both start at identity. Supported operations include push, pop,
  load, multiply, rotation, scaling, translation, ortho and frustum.
  The server postmultiplies in double precision and uploads the combined
  projection × modelview matrix as 16 floats when the state changes.
  The driver's vertex shader transforms each vertex in homogeneous
  coordinates. The renderer supports boolean, integer, float and double
  queries for these matrices and their stack state.
* General fixed-function lighting, texture
  operations, client shaders, shared indirect contexts and RenderLarge
  are unavailable. Choose the ordinary launcher for other applications.
* Normal swaps read into X11's backing store. If an earlier
  `glReadPixels` already synchronized the frame, the window takes
  ownership of that buffer. The native canvas and compositor still
  consume host-visible pixels. A shared GPU surface and synchronization
  would be needed to remove the GPU-to-CPU readback.
* The direct path was tested with Debian Mesa, including a 64 × 48
  pbuffer and matching back and front pixels. Chrome's ANGLE used Mesa
  llvmpipe on standard VGA. Chrome's renderer policy blocked WebGL there.
* The direct VirGL run created a separate ES profile, reported OpenGL ES
  3.0 and returned the expected pixel. The legacy indirect implementation
  serves a smaller set of applications.

## Pictures in shared memory

The X11 server offers MIT-SHM 1.1, without shared pixmaps. A program puts
its picture into a segment of `shmget`, and the server reads it there. The
kernel maps the segment with the rights of the program at the other end of
the connection, not with those of the server. If that fails, the program
gets an error and sends its pictures over the connection.

A picture of 800 × 600 took 1.9 ms over the connection before, since both
sides looked for data only once per millisecond. Now data wakes them up: the
picture takes 1.2 to 1.4 ms over the connection and 0.25 to 0.3 ms in shared
memory. Measured in a virtual machine on a busy computer.

The [Vulkan library of anyOS](../../scripts/lxe-mesa/README.md) hands its
pictures over the same way. In six pairs of runs in one guest, `vkcube` at
800 × 600 took 1.7 ms per picture instead of 2.1 ms. If the X server offers no
shared memory, the library sends the pictures over the connection.

## Chrome WebGL 2

With Chrome and the [local test page](../../tests/compat/chrome_webgl.html)
installed, `lxe chrome --virgl /opt/webgl.html` passed on the shared
RTX 5090. The guest showed `WebGL 2.0 (OpenGL ES 3.0 Chromium)` and
`ANGLE (Mesa/X.org, virgl, OpenGL 4.1)`. The shader test verified the
triangle and background using `gl.readPixels`, then checked red and blue
frames in the desktop scanout. Chrome and the X11 server exited with code
zero. These checks cover an isolated, local page. See the [test
instructions](../../tests/compat/linux_gui.md) for graphics requirements
and Linux sandbox limitations.
  Review [the current isolation limits](../../tests/compat/linux_gui.md#current-isolation-limits)
  before running Linux programs.
