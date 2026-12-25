# Graphics interface

Programs use one interface for 3D, 2D and computing on the graphics card.
anyOS decides which card does the work. A program and the runtime layers for
Linux (LXE), Windows (WXE), Android (AXE) and macOS (MXE) never load a driver
for a particular card and never ask who made it.

Status: the shared calls exist and serve VMs. The graphics service computes on
the processor in tests, but is not in the image yet. Real cards are planned.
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
| [Graphics service](../drivers/gpu/service/main.c) in anyOS, driver on the processor | everywhere | Works in tests, not in the image |
| Graphics service in anyOS, open drivers for AMD and Intel | real cards | Planned, on the [kernel modules](gpu-initialisierung.md) |
| NVIDIA | real cards | Open. The [module](gpu-initialisierung.md#nvidia) has no interface for 3D yet |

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
* If a worker crashes or hangs, only its program loses the graphics. After ten
  seconds in one job a worker is ended.

Only a system process may be the service or bring in workers. A worker may use
as much memory and processor time as its program could use itself. anyOS has no
such limit for programs, and one only for workers would not protect anything. A
driver for a
real card also needs calls to that card, which the list does not allow yet.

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
| 7 capabilities | buffer | 256 | 0 | 0 | bytes written |

An instance belongs to one address space. A child after `fork` opens its own.

| Way in | State |
| --- | --- |
| Linux, 64-bit: `syscall(0x4159564e, a, b, c, instance, op, 0)` | Uses the shared operations |
| Windows: `WxeVenus…` in user32 | Same operations and sharing between processes, own code so far |
| Android, macOS, native programs | Planned |

## Speed and fallback

Both are requirements, not extras.

* Drawing never enters the kernel per command. Program and renderer share the
  ring and the buffers. The kernel is asked for new memory, for a new ring and
  to wake a renderer that sleeps.
* Every step is measured with the same program and the same driver, once with
  and once without the interface. A step that slows programs down is not done.
* Without a usable card the processor computes, behind the same calls. If a
  card fails, programs are to see a lost device. When they open it again, they get
  the processor.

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
rustc --edition 2021 --test tests/graphics/service.rs -o /tmp/service-test && /tmp/service-test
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

The same program without a virtual card, computed by the graphics service in
the guest, needs a Linux root directory with the service, Mesa's lavapipe and
their libraries. The service gets the drivers to try as arguments. `drivers/gpu/service/build.sh` builds the
service. Then:

```sh
python3 tests/drivers/module_boot.py --no-module --root DIR --memory 4096 \
    --run '& /bin/graphics_service /lib/x86_64-linux-gnu/libvulkan_lvp.so' \
    --run '/bin/vulkan_probe 200' --log guest.log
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

Three programs ran at once in a VM on 2026-12-25. One worker was killed. Its
program noticed it after about a second, the others finished correctly, and a
new program worked. Without the service, programs find no device. Known gap: a
program that loses its worker is ended instead of getting
`VK_ERROR_DEVICE_LOST`.
