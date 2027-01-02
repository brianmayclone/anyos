# Graphics interface

Programs use one interface for 3D, 2D and computing on the graphics card.
anyOS decides which card does the work. A program and the runtime layers for
Linux (LXE), Windows (WXE), Android (AXE) and macOS (MXE) never load a driver
for a particular card and never ask who made it.

Status: the shared calls exist and serve VMs. Without a card with Vulkan, the
graphics service in the image computes on the processor. With NVIDIA's Windows driver it
uses a physical GeForce RTX 5090, see [Windows drivers](windows-drivers.md#display-drivers).
The tables below say which is which.

## What programs use

| Task | Interface | Notes |
| --- | --- | --- |
| 3D | Vulkan with SPIR-V shaders | OpenGL, OpenGL ES, Direct3D and Metal are translated to it |
| Computing | Vulkan compute | OpenCL can be translated to it. CUDA is not planned |
| 2D | [libgpu](../libs/libgpu/src/lib.rs) | The compositor and native programs, as today |
| No usable card | Vulkan on the processor | Same interface, slower |

Features beyond the common set are Vulkan extensions and limits. A program asks
for them through Vulkan. It must not guess them from the name of the card.

## How it works

```
program → Vulkan library → shared memory → renderer → driver of the card
                              kernel
```

1. The Vulkan library in the program is the same for every card. It is Mesa's
   Venus driver, which writes Vulkan commands into a ring in shared memory.
2. The [kernel](../kernel/src/syscall/vulkan.rs) hands out the memory, keeps
   programs apart, passes on control packets and cleans up after a program.
   It does not interpret shaders, so a bad shader cannot stop the kernel.
3. A renderer reads the ring and runs the commands.

| Renderer | Where | State |
| --- | --- | --- |
| virglrenderer on the host | VMs with VirtIO graphics | In use |
| [Graphics service](../drivers/gpu/service/main.c) in anyOS, driver on the processor | everywhere | In the image, starts on demand. Linux programs and Direct3D 11 of 32-bit Windows programs use it by default, the others do not yet |
| Graphics service in anyOS, open drivers for AMD and Intel | real cards | Planned, on the [kernel modules](gpu-initialisierung.md) |
| Graphics service in anyOS with the Windows driver of the card's maker | real cards | Windows, Linux and Mac programs draw on a GeForce RTX 5090. It also draws the desktop with the glass effect, which was seen on a monitor at the card. If the firmware has started its picture on the card, the monitor stays black so far. Those of AMD and Intel do not draw on a real card yet |
| NVIDIA, open driver | real cards | The [module](gpu-initialisierung.md#nvidia) has no interface for 3D |

The graphics service uses the same command format as the host renderer, so
programs do not notice a difference between a VM and a real card.

### One locked-in worker per program

A driver is large and compiles shaders that come from programs, so it may have
errors that a program can use. The service therefore does not run the driver
itself. It keeps two workers ready. A worker is a Linux process that serves one
instance of one program.

* The [kernel](../kernel/src/drivers/gpu/service.rs) gives a worker only the
  jobs of its instance and accepts answers from nobody else.
* Before its first job, a worker loads the driver and then gives up root and
  every system call that opens files, reaches the network or starts processes.
  It tries four of them and refuses to work if one succeeds.
* It keeps its memory, its threads and the descriptors that are open already.
* When the program closes Vulkan or ends, the kernel ends the worker. It does
  not ask, so an endless shader or a taken over worker cannot stay behind, and
  all its memory returns.
* A program may open 32 instances, all programs together 256. One user gets 192 of
  them and 64 of the 128 places for programs, so that others can still draw. The
  system itself (root) has no limit of its own. The kernel refuses
  a new one before that if half of its own memory is in use or less than 256 MB
  are free. A worker starts the threads that draw and compute with the first
  work, because each needs kernel memory. On 2026-12-26 an instance with a
  device and no work took 23 to 29 MB in a VM with 4 processors. With 16
  processors 32 instances fit; before that change the 27th failed.
* NVIDIA's driver takes about 2 ms to make a semaphore, and OpenGL programs make
  two for each picture. If the first 16 took that long, a thread of the worker
  keeps some ready and destroys the old ones.
* If a card does not come back after a reset, new workers find none. After 30 seconds of
  that the service for it ends, and another card or the processor draws.
* If a worker crashes or hangs, only its program loses the graphics. After ten
  seconds in one job a worker is ended. So is one that leaves a control
  packet without an answer for five seconds.

Only a system process may be the service or bring in workers. A worker may use
as much memory and processor time as its program could use itself. anyOS has no
such limit for programs, and one only for workers would not protect anything. A
driver for a
real card also needs calls to that card, which the list does not allow yet.

### Start and end

The service is `/System/bin/graphics-service`, one static Linux program of
50 MB. It contains Venus from virglrenderer, lavapipe and LLVM, and needs no
Linux installation. [One script](../scripts/build_graphics_service.py) builds it.

* The [kernel starts it](../kernel/src/drivers/gpu/service_start.rs) when the
  first program asks for Vulkan and no virtual card offers it. That took half a
  second in a VM, the next program was ready after 50 ms.
* The kernel starts it with the rights of the system, whoever asks.
* If it ends, programs in it lose the graphics, and the next one that asks
  starts it again. If it could not start at all, programs hear at once for ten
  seconds that there is no Vulkan.
* The watchdog allows the Windows service 30 seconds to register. If it
  stalls, the kernel requests termination. After the process exits, it tries
  the next eligible card and uses the processor if none remain. Each caller
  waits at most 15 seconds for readiness. To test the timeout, compile `tests/compat/windows_graphics_sleep.c`
  as a Windows x64 console program with kernel32 and entry point
  `mainCRTStartup`. Pass that executable as `--service` together with
  `--sleeping-service` to `tests/compat/linux_graphics_card.py` in the model.
* After two minutes without a program it ends. It occupies about 60 MB, which
  its workers share until they compute.

`-DANYOS_GRAPHICS_SERVICE=OFF` leaves it out of the image. The build also leaves
it out, with a message, if clang, lld, git, ninja or Rust's target
`x86_64-unknown-linux-musl` is missing.

Linux programs in LXE find it [without any setting](lxe/vulkan.md#what-runs-where).
The driver of their distribution, which computes in the program itself, stays
behind it as a replacement.

### With a driver that is made for Windows

A graphics driver for Windows brings a Vulkan driver of its own. If it runs, a
second build of the service uses that one for all programs:
`/System/bin/graphics-service.exe`, a Windows program in WXE. It is not proven on
a real card yet.

| Part | Place |
| --- | --- |
| Service and workers | `drivers/gpu/service-windows/main.c` |
| The calls of Linux that Venus needs | `drivers/gpu/service-windows/posix.c` |
| Way into the kernel, service 0x0344 | `kernel/src/syscall/windows/graphics_worker.rs` |
| Choice between both | `kernel/src/drivers/gpu/service_start.rs` |
| Build, with MinGW or clang in `MINGW_CC` | `scripts/build_windows_graphics_service.py` |
| Test in a virtual machine | `tests/compat/windows_graphics_service.py` |
| Test with libgl and Forger, compared with the service for the processor | `tests/graphics/forger_service.py` |

Before advertising a Windows renderer, the service tries to create a device on
the first physical device returned by the Vulkan driver. It asks for one queue
from a nonempty family supporting graphics, preferring graphics and compute
together. This test releases the temporary device and instance. It does not
choose the queues of later Venus clients. If it fails, the existing service
fallback to the processor remains available.

The [host model](../tests/graphics/windows_service_probe.c) checks the queue
choice and failure paths without a driver. It cannot establish that a specific
card creates a device or draws.

The line `vulkan=` in `/System/Drivers/nt.running` names the JSON file of the
Vulkan driver, with a path of Windows. The file belongs to root, and nobody else
may write to it. The driver manager writes it at every start, once the driver in
the kernel works. With several cards, `card=` begins the lines of each.

Intel's Vulkan driver finds its card through DXGI, so in the service that also lists
Intel cards with a running Windows driver. The driver then asks `D3DKMTQueryAdapterInfo` for the OpenGL
library of the card and gives up if that lies in another folder than itself. The answer comes from the
registry, which has the folder in the driver store. Whoever runs from the folder behind that link
gets the name there. Cards of other makers get neither. On a register model of the 8086:9B41 programs get a device this way.
The model runs no shaders, so drawing is not proven, and no real Intel card has done it yet.

Each card has a service of its own, which starts with the first program that needs it. So
in a notebook the desktop draws on the card with the screen, while a game uses the faster
one. Programs get the card that the user has chosen in Settings:

| Choice | Card |
| --- | --- |
| Automatic | the faster one, or the one that saves power while the computer runs from its battery |
| Save power | the one inside the processor |
| Best performance | the separate one |
| a certain card | this one, or the faster one while it is gone |

A single program can have its own choice. The desktop sets `ANYOS_GRAPHICS` to `saving` or
`performance` when it starts one, and everything that this program starts has the same. A
program keeps its card as long as it has an instance or memory there. If a service does not
work with its card, its programs get the next one. If a card crashes, only its programs
lose Vulkan, and the desktop on the other one goes on.

Only the process that the kernel has started can become the service, and only
programs that it has started itself can join as workers. Until its first job a
worker, and with it the Vulkan driver, has the rights of the system, because the
driver still reads its files. Before that job the kernel takes all rights from a
worker: files, network, other programs and new processes. NVIDIA's
driver asks for `nvcuda64.dll` only for some devices, so the worker loads such libraries
before. It may still read the public files of driver packages, because the driver reads
them again for each such device. It cannot change them. It still reaches the
graphics driver, so the checks of the `D3DKMT` functions protect the kernel.

A driver may offer ray tracing and then make no device with it, as NVIDIA's 621.47 does on a
GeForce RTX 5090 (-3, also in a process that is not locked in, cause unknown, #3105). Programs such as Direct3D 12 ask for all that is
offered and would have no device at all. So the service tries it once when it starts and, if that
works, once more in the locked worker. After a refusal it does not name the five `VK_KHR`
extensions for ray tracing to programs. The log has the answers as `a device with ray tracing`.

Programs of Android and macOS, 64-bit Direct3D 11 and libgl bring a renderer for the
processor along, so they use the service only with such a driver.

If no driver loads or finds its card, the service for the processor starts.
The driver in the service sees only the card that was chosen, also if two cards
share one driver package. If one of them fails, the other one still draws.

## Kernel calls

All personalities share these operations. Each has its own way in, with its own
number and its own check of who may call. Only programs with the display
capability get access. A result of zero means unavailable or rejected.

| Operation | a | b | c | instance | Result |
| --- | --- | --- | --- | --- | --- |
| 0 open | 0 | 0 | 0 | 0 | instance |
| 1 close | 0 | 0 | 0 | instance | 1 |
| 2 map | bytes, up to 4 MiB | where to write the resource number | 0 | instance | address |
| 3 control | packet | 16, 24 or 140 bytes | 0 | instance | 1 |
| 4 memory | bytes, up to 256 MiB | where to write the resource number | Vulkan memory object | instance | address |
| 7 capabilities | buffer | 256 | 0, or 1 to ask only for a card, which never starts the service for the processor | 0 | bytes written |
| 7 card service generation | 0 | 0 | 2 | 0 | boot-local registration number, zero if absent. This query never starts a service. |
| 8 free | address | resource number, 0 for the progress page | 0 | instance | 1 |
| 9 numbered | bytes, up to 64 MiB, or 256 MiB with an object | resource number that the program chooses | 0 or Vulkan memory object | instance | address |
| 10 watch | event channel | 0 | 0 | instance | address of the progress page |
| 11 fence | timeline, 0 to 63 | number | 0 | instance | 1 |
| 12 commands | address | bytes, a multiple of 4, up to 64 KiB | 0 | instance | 1, or 2 if there are more |
| 13 exchange | address in what "memory" gave | memory of the program | bytes, plus 1 if it belongs to a file that only this program has mapped | 0 | 1 |

Operation 9 is for virtual machines. The guest writes its own resource numbers
into its commands, so the host must use the same ones. A number is unique within
the program and below 2^31. This works with the graphics service only. On a
virtual card all programs share one set of numbers, and the kernel gives them out.

Operations 10 to 12 carry the commands of a guest. They need the graphics service
as well, and only native programs can watch, because the reports come through
their event channels.

- **Commands** go to the worker as they are, which checks them. The call does not
  wait. If the worker refuses them, the instance is lost. A program with 64 jobs
  or 1 MiB waiting has to wait until the worker has caught up.
- **A fence** asks for a report once everything handed in before is done.
  Timeline 0 follows the commands. The guest binds each other timeline to one of
  its queues, and a fence for one without a queue ends the instance. Numbers of
  a timeline have to rise, others are rejected.
- **The progress page** can only be read. It has the last finished number of each
  timeline as 64 words of 64 bits. The word after them is 1 once the instance is
  lost. The kernel writes the page, so it stays valid until the program frees it,
  also after the instance is closed or its worker has crashed.
- **The event** comes after the number is on the page. Its words are 0x0104, the
  instance, the timeline and the two halves of the number. For a lost instance
  the timeline has all bits set. A full channel may drop events, so programs
  should trust the page. One that was on its way may still arrive just after
  closing. The next instance has another number, so it cannot be mistaken.

Operation 13 lets pages of the program and of the card change places, so nobody has to
copy a picture for each use. The kernel moves the contents along. If another thread writes
to them meanwhile, that part starts again, so nothing is lost.

- Undo it before `munmap`, `madvise` or a `fork`. Pages of a card are not inherited, and
  a child that touches them crashes. `mprotect` does not change them.
- No futex, and no input or output that still runs, may use the memory at that time.
- Memory that another process has as well is refused.

On 2026-12-26 a fence and its report took 78 to 128 microseconds in a VM on a
busy host, with nothing to compute. No real guest has used this yet. A program
that ended twelve times with 32 busy instances left nothing behind.

Programs with a driver of their own for the processor ask with 1. They get 0 if the graphics
service would do the work, and it is not started.

Free takes the pages out of the program and tells the worker to let go of them.
The graphics service supports it, and a program may hold 4096 pieces of memory
there. Pieces without a Vulkan object may take 2 GiB together, and at most a
quarter of the computer's memory. A piece can be freed after its instance is
closed, and it counts until then. On 2026-12-25 a test program used 3000 pieces of 4 MiB after each
other in a VM with 4 GiB, and then 1000 pieces at the same time.

A virtual card supports it too, with 1024 pieces per program. 3DMark
Steel Nomad Light used 467 of them with 10.7 GiB together, in a window of 16 GiB. The pages leave
the program at once. The host drops the memory only when a place or a number is
needed, or after the program has ended, one piece at a time, so that others get
their turn. Taking a mapping out costs QEMU milliseconds,
and the card answers nobody meanwhile. A piece of 4 MiB took 5 ms with the
library while there was room, and 10 ms on average over 1500 pieces. If the program has
moved or removed a part of the memory itself, free returns zero and the place
stays reserved until the program ends. The kernel hands no address in such a
window to a disk or to a guest.

An instance belongs to one address space. A child after `fork` opens its own.

| Way in | State |
| --- | --- |
| Linux, 64 and 32 bits: `syscall(0x4159564e, a, b, c, instance, op, 0)` | Uses the shared operations. Programs of 32 bits get memory below 4 GiB. |
| Windows, 32 and 64 bits: `WxeVenus…` in user32 | Uses the shared operations. Sharing memory between processes exists only on a virtual card. Direct3D 11 of 32-bit programs comes this way |
| Android: the way of Linux, not for isolated processes | Uses the shared operations, tested with a virtual card only |
| Native, 64-bit: `libsyscall::gpu_vulkan`, constants in `libgpu_abi::vulkan` | Uses the shared operations, through [`/Libraries/libvulkan.so`](#native-programs) |
| macOS: the way of Linux, Metal in the host of MXE | Uses the shared operations, tested with a virtual card only |

## Native programs

`/Libraries/libvulkan.so` is the Vulkan library for 64-bit programs of anyOS.
It exports one function, `vkGetInstanceProcAddr`, which returns all others.
`libs/libvulkan_client` opens it. The function goes to the bindings of your
choice, such as the crate `ash` without its standard features:

```rust
let get = libvulkan_client::open()?;
```

It is the same driver that Linux programs use, Venus of Mesa 25.1.9 with
[our changes](../scripts/lxe-mesa/README.md). It needs no C library:
[runtime.c](../libs/libvulkan/runtime.c) gives it memory, locks and time straight
from the kernel. Threads that wait sleep in the kernel call
[`word`](syscalls.md) until the renderer or another thread wakes them.

* A window needs `VK_EXT_headless_surface` with one more structure in `pNext`:
  `libvulkan_client::Window` in Rust, [`VkWindowANYOS`](../libs/libvulkan/vulkan_anyos.h)
  in C. It has a function for the size and one that shows a finished picture,
  which usually copies it into an `anyui::Canvas`. After that, surface and
  swapchain work as everywhere. A new window size leads to `VK_ERROR_OUT_OF_DATE_KHR`.
  Vulkan calls both functions on the thread that asks for the size or presents.
* The library never unloads. It keeps the ring of up to 1024 threads that
  have used Vulkan. Further ones get an error, so programs should keep their
  threads instead of starting new ones for each picture.
* [The build](../scripts/build_native_vulkan.py) needs what the library for Linux
  programs needs. Without it the image has no `libvulkan.so`, and programs must
  handle that.

[The test](../tests/graphics/native_vulkan/build.sh) is the program below, built for anyOS.
On 2026-12-26 it passed six of seven runs with the graphics service, and with the
virtual card on an NVMe disk. The seventh stood still because of an error in
`pthread_create` of our C library, not in Vulkan. After its correction five of five
runs passed. In three alternating boots on a very busy computer the native
program took 2.7 and 3.2 ms per round and the Linux program 2.2 to 3.1 ms, so no
difference can be seen. This comparison was not made on a real card.

### Compared with libgl

[This program](../tests/graphics/vulkan_window/src/main.rs) draws 400 cubes in a window
of 800x600, in turns with Vulkan and with libgl, the way of native programs so far. Then
it compares the pixels, changes the window size and opens Vulkan again.

```sh
tests/graphics/vulkan_window/build.sh OUTPUT
vulkanwindow 4 200     # in the terminal of anyOS: 4 rounds of 200 pictures
```

Median time per picture until the canvas has it, on 2026-12-26 in a virtual machine
with four processors:

| | Vulkan | libgl |
|---|---|---|
| Processor (graphics service, libgl's own renderer) | 5.7 to 6.9 ms | 8.8 to 10.5 ms |
| Virtual card that the processor of the host computes | 1.8 to 2.6 ms | 4.0 to 5.4 ms |

The host was busy, so compare only within a line. In other runs both took up to three times
as long, and Vulkan was faster in each round that was recorded. At most 42 of 480000 pixels
differed by more than 15 of 255 steps. This is one simple scene without textures and shadows.
Forger and other programs still use libgl. This comparison was not made on a real card.

libgl also runs before Vulkan is opened (`libgl alone`). That made no difference beyond
the usual scatter, so an open Vulkan does not slow it down.

With a third number the program first replaces a vertex buffer of so many KiB in each
picture, as for things that move: `vulkanwindow 2 100 3072`. Vulkan writes into memory that
stays mapped, libgl calls `glBufferData`. Median of the rounds with 3 MiB and the virtual card,
three starts with each VirGL driver in turn:

| Start | Vulkan | libgl, driver before 2026-12-26 | libgl, driver since then |
|---|---|---|---|
| 1 | 1.5 to 2.2 ms | 7.9 to 8.7 ms | 3.5 to 6.2 ms |
| 2 | 1.7 to 3.7 ms | 7.1 to 8.7 ms | 4.8 to 14.3 ms |
| 3 | 1.9 to 14.0 ms | 9.5 to 12.0 ms | 8.8 to 20.6 ms |

The host was very busy during the last start and a part of the second one, which hit the
new driver. The best tenth of the pictures scatters less. There the draw call that sends the
3 MiB took 3.0 to 3.9 ms before and 0.6 to 1.1 ms since then, except in two of six runs on
the busy host (8 and 10 ms).

The [driver](../drivers/gpu/virgl/src/buffers.rs) used to send buffers in pieces of 48 KiB
within the commands and waited for each. Now buffers from 64 KiB on go as a transfer of memory in
pieces of 1 MiB, and a program that replaces one in each picture gets three resources in turn.

To compare drivers, start the system again for each one. The kernel loads a library once and
keeps it, so replacing the file changes nothing until then.

### libgl over Vulkan

Programs with libgl, such as Forger, can draw through Vulkan without a change.
[This driver](../drivers/gpu/vulkan/src/lib.rs) has the functions of the other libgl drivers,
and libgl gives it shaders as [SPIR-V](../libs/libgl/src/compiler/backend_spirv.rs). libgl
takes it if a graphics card does the work, also the card of the host behind a virtual one. If the
processor would do the work, libgl takes the driver of the virtual card (VirGL) or its own
renderer, and starts the graphics service only for a card. One word changes that:

```sh
echo vulkan > /System/etc/gl.conf    # Vulkan also on the processor, for all programs
echo old > /System/etc/gl.conf       # never Vulkan
export ANYOS_GL=old                  # programs that this terminal starts, except apps
```

The variable goes before the file. No word, or `card`, is the normal way. Any other word means
never Vulkan. Programs read this when they start.

If the driver finds no Vulkan, libgl takes the next way. If the device is lost,
libgl draws on the processor from the next picture on.

Results of `vulkanwindow 2 100`, median per picture, on 2026-12-26, each way in its own start:

| | libgl without Vulkan | libgl over Vulkan | Vulkan itself |
|---|---|---|---|
| No card, the processor computes | 7.5 to 7.8 ms | 3.1 to 4.1 ms | 3.9 to 4.4 ms |

With a virtual card, libgl over Vulkan took 1.6 to 1.7 ms and Vulkan itself 1.6 to 1.7 ms. The
host was overloaded during the run with the VirGL driver, so there is no fair number for it.
At most 1 of 480000 pixels differed from Vulkan itself.

Forger (`--showcase --fps-log --hour=16 --day=60`) on the virtual card, computed by the busy
processor of the host, 800x600, each way in its own start: median 5 pictures per second
(4 to 6) over Vulkan and 4 (1 to 6) with the VirGL driver. The pictures look the same. With
eight-fold anisotropic filtering, which the VirGL host silently leaves out, Vulkan
reached only 1, so the driver asks for it only if a card does the work.

Without a card, Forger would take Vulkan for a card, turn on all effects and fall from about 39
pictures per second at 400x300 to 4 at 800x600. This is why the processor alone is not enough.

With an RTX 5090 of the host behind the virtual card, on 2026-12-26, with the detailed log of the
kernel on, which can make times longer:

* Forger at 800x600, four times 30 seconds in turns in one VM: median 62 pictures per second both
  ways, which is the limit of Forger. After the first five seconds the lowest second had 49 over
  Vulkan and 40 with VirGL. At the same time of day the pictures look the same.
* `vulkanwindow`, two starts each way: libgl took a median of 0.34 to 0.38 ms over Vulkan and 0.62
  to 1.64 ms with VirGL. The host was busy.
* Forger at 2560x1440 on a very busy host has no clear winner. Medians of six views each, in
  pictures per second: in the tunnel 20 to 60 over Vulkan and 21 to 57 with VirGL, on the train 17
  to 41 over Vulkan and 19 to 46 with VirGL. A quiet host has to repeat this. The picture is
  complete up to 2720x1600.
* GL Demo ran at 61 to 62 pictures per second over Vulkan, which is its limit. `samplerprobe`,
  `textureupload` and `vulkanwindow` passed, and no pixel differed from Vulkan itself.
* In earlier runs the whole guest stood still for up to two seconds, with both drivers and also on
  the empty desktop. The cause is unknown. In the run above it did not happen.

A card that anyOS drives itself has not been tried, as there is no such driver yet.

#### The way of a finished picture

A picture goes from the driver through libgl and the canvas into the window, then to the desktop.
At high resolutions these copies cost more than the commands. [framepath](../tests/graphics/frame_path/src/main.rs)
measures each part with next to nothing to draw:

```sh
tests/graphics/frame_path/build.sh OUTPUT
framepath 1600 860 150     # in the terminal of anyOS: width, height, pictures
```

Two passes over all pixels are gone since 2026-12-26. The driver for Vulkan hands out the
picture where the device put it (`drv_picture_v1`) instead of filling the memory of libgl. The
window has no alpha on the device, so libgl need not make it opaque afterwards. And the canvas checks
rows for transparent pixels in wide steps.

`drv_card_v1` names the card that the open device really belongs to, as in `AdapterInfo::bdf`. It
answers 1 and writes the place, which may be 0. It answers 0 and writes nothing if the processor
draws, or if the driver, the list of cards and the virtual machine do not agree.

On the very busy build computer, without a card, three starts of a VM each way in turn, medians in ms:

| | before | since then |
|---|---|---|
| Window 1600x860, software renderer | 0.73 to 0.86 | 0.34 to 0.46 |
| Window 800x600, software renderer | 0.22 to 0.25 | 0.09 to 0.10 |
| Window 800x600, with Vulkan | 0.31 to 0.38 | 0.11 to 0.21 |
| Window 1600x860, with Vulkan | 1.0 to 2.0 | 0.6 to 1.9 |
| Draw and fetch 1600x860, Vulkan on the processor | 2.4 to 5.3 | 1.6 to 4.2 |

The first three lines improved in each pair. The last two did not, so they prove nothing.
These times were not measured on a real card.

Turn off the detailed log of the kernel before you measure (Settings, General, serial logging).
Test systems often start with it, and it can make times much longer. It was on for the other
times on this page that come from test systems of 2026-12-26, including those with the RTX 5090.
Both ways ran with it, but the times themselves need to be repeated.

The copy into the canvas stays, because programs draw on top of it. `glReadPixels` and
`gl_get_backbuffer` fetch the picture into the memory of libgl when they need it.

Two things in libgl held cards back, whichever driver they have. It never told the driver to
leave out faces that look away (`GL_CULL_FACE`), and each `glClear` also cleared the picture in
memory. Both are corrected, the first one also in the VirGL driver.

`tests/graphics/vulkan_driver/run.sh [LAYERS]` runs the driver on the host with the processor as
the card and compares pixels. With the folder of the validation layer of Vulkan, any error that
it reports is a failure. `SPIRV_VAL=... spirv_shaders` checks the shaders of Forger:

```sh
rustc --edition 2021 --test tests/graphics/spirv_shaders.rs -o build/spirv_shaders
SPIRV_VAL=$(command -v spirv-val) build/spirv_shaders
```

In the guest, `samplerprobe` and `textureupload` from [virgl.md](../tests/graphics/virgl.md)
check it as well.

## Speed and fallback

Both are requirements, not extras.

* Drawing never enters the kernel per command. Program and renderer share the
  ring and the buffers. The kernel is asked for new memory, for a new ring and
  to wake a renderer that sleeps.
* Every step is measured with the same program and the same driver, once with
  and once without the interface. A step that slows programs down is not done.
* Without a usable card the processor computes, behind the same calls.
  The Windows service marks a single CPU device in word 41
  of the 256-byte capabilities block (word 40 is reserved for wakeups).
  The kernel withholds that snapshot only for `ONLY_A_CARD`. Older services
  leave the word zero. A truncated enumeration also leaves it zero because
  a later device might be a GPU.
* A program whose renderer ends gets `VK_ERROR_DEVICE_LOST` from the next call
  that can report errors, about a second later. Nothing waits after that. It may
  destroy everything and open Vulkan again. This is
  [a change to the Venus library](../scripts/lxe-mesa/lost.patch) for renderers that
  wake programs, so for the graphics service. Calls without a result, such as
  questions about memory, leave their output unset then.

## Rules for changes

* An existing path is removed only after the new one is measured to be at least
  as good with the programs that use it.
* New operations are added for everyone, in the shared module.
* Pictures reach a window through one function per layer. Today the processor
  copies them. Buffers without a copy will replace that function's body.
* Waiting uses Vulkan fences and semaphores, and a lost device is a normal
  error that a layer must handle.

## Checks

```sh
rustc --edition 2021 --test tests/graphics/lxe_venus.rs -o /tmp/lxe-venus && /tmp/lxe-venus
rustc --edition 2021 --crate-type rlib --crate-name libgpu_abi libs/libgpu_abi/src/lib.rs --out-dir /tmp
rustc --edition 2021 --test --extern libgpu_abi=/tmp/liblibgpu_abi.rlib tests/graphics/service.rs -o /tmp/service-test && /tmp/service-test
```

The first runs the kernel's real entry code against a recording renderer. It
covers allowed calls, rejected arguments, foreign personalities and missing
rights. The second runs the real code between programs and workers: who gets
which job, who may answer, and what a lost worker or service means.

```sh
tests/graphics/vulkan_probe/build.sh build/vulkan-probe
python3 tests/drivers/module_boot.py --vulkan build/vulkan-probe/host \
    --root build/vulkan-probe/root --run '/bin/vulkan_probe 200' \
    --memory 4096 --log build/vulkan-probe/guest.log
```

This starts anyOS in a VM whose graphics card is computed by the processor of
the host, so no real card is touched. A Linux program squares 4096 numbers in a
compute shader and draws a triangle, and checks every number and every pixel.
1000 rounds passed on 2026-12-25. It says nothing about real cards.

`/bin/long_commands` from the same directory records up to 24 MiB of commands in one
command buffer and checks every word they write, three times with other data. Add
`--expect 'LONG COMMANDS (PASS|FAIL)'` and read the log. It passed on 2026-12-26 with a
virtual card and with the graphics service.

`/bin/many_threads 40` builds pipelines in 40 threads at once. Every thread asks for a
command ring of its own, but the kernel gives a program only some. The other threads
share the main ring. Before, they waited without end. It passed on 2026-12-27 with a
virtual card (up to 200 threads) and with the graphics service. `many_threads 40 kill`
ends while its threads hold the rings, and the next start got rings again.

The same program without a virtual card, computed by the graphics service in
the guest. The program is the one that the build puts into the image:

```sh
python3 tests/drivers/module_boot.py --no-module --root build/vulkan-probe/root \
    --file build/graphics-service/graphics-service=System/bin/graphics-service \
    --run '/bin/vulkan_probe 200' --memory 4096 --log guest.log
```

Measured on 2026-12-25 in one VM on a busy computer, four alternating runs of
500 rounds, median, the driver computes on the processor in both cases:

| | Driver inside the program | Through the service |
| --- | --- | --- |
| Compute and draw, per round | 0.76 ms | 0.61 ms |
| Empty work and back | 52 us | 55 us |

Single runs differ by a factor of two, so this shows that the interface costs
little, not that it is faster. The first version took 1.0 to 1.3 ms, because
both sides polled and a short pause takes at least 1 ms in anyOS. Now both look
for 50 us and then sleep, and the other side [wakes](../scripts/lxe-mesa/wake.patch)
them through the shared page. The driver itself waits for fences.

These numbers are from the version with one process for all programs. One worker
per program was compared with it in alternating boots on a computer with five
times that load, six runs of 300 rounds each: 1.92 ms before and 1.79 ms after
per round, 0.64 and 0.71 ms for empty work, which is within the scatter. The
driver inside the program took 0.13 ms for empty work then. So on an overloaded
computer the way to another process costs much more than on a quiet one.

The program in the image was then compared with a test program that contains
exactly the same driver (Mesa 25.0.7, LLVM 19.1.7). Both ran in turn within one
VM, in five starts with 30 pairs of 400 rounds, on a computer with much other
load (median):

| Work | Driver in the program | Through the service |
|---|---|---|
| Compute and draw, per round | 0.90 ms | 0.92 ms |
| Empty work and back | 28 us | 144 us |

With real work the program was faster without the service in 15 of 30 pairs, so
no cost of the service can be seen there. Empty work takes longer: when one side
has gone to sleep, the next jobs often stay at 100 to 200 us instead of 30 to
40 us, because each side then waits for the other to wake. Two attempts did not
show a gain and were left out: looking for 200 us instead of 50 us before
sleeping, and reading the state of the fence in shared memory before asking the
renderer. These times are not from a real card. Linux programs use the service by
default, the other layers that can bring their own driver for the processor do
not.

### Programs with windows

Debian's unmodified `vulkaninfo` and `vkcube` ran over the service in LXE on
2026-12-25, with the library from [scripts/lxe-mesa](../scripts/lxe-mesa/README.md).
The cube turned in its window on the desktop. It showed 1500 pictures of
500 x 500 at 451 and 480 per second. In turn with that, Debian's own driver for
the processor reached 292 and 359. That driver is older (Mesa 22.3.6 with LLVM
15.0.6), so the numbers do not compare the two ways alone.

To show pictures in windows and to offer Vulkan 1.3, Mesa's Venus library needs
semaphores that are signaled from outside. The driver for the processor cannot
import them. The service then signals them on a queue of the device itself, see
`signal_semaphores` in [its patch](../drivers/gpu/service/virglrenderer.patch).
Before that, programs saw Vulkan 1.2 and no `VK_KHR_swapchain`.

Shaders on the processor read textures texel by texel. For BC7 textures Mesa
unpacked the whole description of a block for every texel, which took about three
quarters of all processor time in Warzone 2100. [Our change](../drivers/gpu/service/mesa.patch)
keeps the last 1024 unpacked blocks of each thread and unpacks whole blocks
faster. Blocks are found by their content, so a changed texture cannot show old
colors. The game went from 7 to about 30 pictures per second at 800 x 600, see
[the measurements](lxe/everyday-apps.md#warzone-2100-433). On the build computer,
19 million texels of random blocks in all modes had the same values as before.
Reading neighbors takes 6 to 10 ns instead of 40 to 60 ns per texel. Reading
every texel at an unrelated place, which no filter does, can take up to 40 percent
longer than before. Other compressed formats are unchanged.

Two more programs of Debian 12 ran on 2026-12-26 in a VM with 4 processors on a
busy host. SuperTuxKart 1.4 drew a whole computer-driven race at 103 and 112
pictures per second in 800 x 600. With Debian's own driver it stood still for
minutes at the start of the race. One processor was busy in code that this driver
generated, the exact cause is open. mpv 0.35.1 played a 720p film and dropped 20
of 600 pictures. mpv refuses drivers for the processor unless the device is named
in `vulkan-device`.

Three programs ran at once in a VM on 2026-12-25. One worker was killed. Its
program noticed it after about a second, the others finished correctly, and a
new program worked. Without the service, programs find no device.

In another run the same day, a working program first lost its worker and then
the whole service. It got `VK_ERROR_DEVICE_LOST` both times, opened Vulkan again
and finished with correct results. Real applications were not tested.
