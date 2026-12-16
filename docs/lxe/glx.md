# GLX on LXE

The LXE display provides an experimental subset of the
[GLX 1.4 protocol](https://registry.khronos.org/OpenGL/specs/gl/glx1.4.pdf).
The word *direct* in GLX describes where the client dispatches GL commands.
It does not tell you which processor rendered the scene.

| Launch | GL command execution | How the window reaches anyOS |
|---|---|---|
| `lxe gui /path/to/client` | Mesa in the Linux process, tested with CPU llvmpipe | X11 PutImage and the native compositor |
| `lxe gui --indirect /path/to/client` | LXE translates a subset of legacy GLX Render commands into the anyOS graphics driver | Driver readback to the X11 window and the native compositor |

Both examples use absolute **Linux** paths. The optional switch sets
`LIBGL_ALWAYS_INDIRECT=1` for the launched application only. A program
that ignores this Mesa setting can still choose a different backend.
The command does not change installed drivers or system-wide settings.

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
python3 tests/graphics/shared_gpu.py --host-gpu nvidia --image build/lxe-glx/guest.img --glx
```

For manual operation, boot the prepared image with VirGL and run
`lxe gui --indirect /opt/glxgpu` in the anyOS terminal. Press Space after
each of the two colored frames. The program checks the vendor, renderer,
a background pixel and four interpolated colors per frame. The test
harness separately samples the desktop after each swap. A final burst
of 120 swaps ends with XSync and a read of the X11 front buffer.
The elapsed time covers the burst, including readback. It is not a
display FPS measurement.

The RTX 5090 run returned `anyOS virgl indirect GLX`. Both desktop
captures matched, and the client and launcher exited successfully.
The 448 × 256 burst took 51 ms before eliminating an extra CPU buffer
copy and 58, 55 and 68 ms afterwards in separate runs under concurrent load. These
observations do not establish a speedup. The GPU remained shared via
the host's EGL context. A different VirGL host can use a CPU renderer.

## Implementation and limits

* [The server](../../bin/lxegui/src/x11/glx.rs) exposes a TrueColor
  visual and one double-buffered configuration, tracks contexts and
  drawable IDs per connection, and supports offscreen pbuffers.
  The X11 root publishes the desktop geometry separately from
  [the usable work area](https://specifications.freedesktop.org/wm/latest/ar01s03.html).
* [Indirect rendering](../../bin/lxegui/src/x11/indirect.rs) requires an
  isolated graphics context, shader creation and a successful color probe.
  The implementation supports a single current indirect context, an
  identity transform, colored triangles, strips and fans, clear,
  viewport, a subset of depth state, RGBA8 reads and swaps. It uses
  server-owned shaders. General fixed-function lighting, texture
  operations, client shaders, shared indirect contexts and RenderLarge
  are unavailable. Choose the ordinary launcher for other applications.
* Normal swaps read into X11's backing store. If an earlier
  `glReadPixels` already synchronized the frame, the window takes
  ownership of that buffer. The native canvas and compositor still
  consume host-visible pixels. A shared GPU surface and synchronization
  would be needed to remove the GPU-to-CPU readback.
* The direct path was tested with Debian Mesa, including a 64 × 48
  pbuffer and matching back and front pixels. Chrome's ANGLE used Mesa
  llvmpipe. Chrome's local HTML, keyboard, canvas and scroll tests passed.
  The separate WebGL test remains blocked by Chrome's renderer policy.
  The legacy indirect path cannot provide Chrome's modern GL context.
  Review [the current isolation limits](../../tests/compat/linux_gui.md#current-isolation-limits)
  before running Linux programs.
