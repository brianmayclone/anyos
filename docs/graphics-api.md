# Graphics interface

Programs use one interface for 3D, 2D and computing on the graphics card.
anyOS decides which card does the work. A program and the runtime layers for
Linux (LXE), Windows (WXE), Android (AXE) and macOS (MXE) never load a driver
for a particular card and never ask who made it.

Status: the shared calls exist and serve VMs. The part for real cards is
planned. The tables below say which is which.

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
| Graphics service in anyOS, driver on the processor | everywhere | Planned, first step because it needs no card |
| Graphics service in anyOS, open drivers for AMD and Intel | real cards | Planned, on the [kernel modules](gpu-initialisierung.md) |
| NVIDIA | real cards | Open. The [module](gpu-initialisierung.md#nvidia) has no interface for 3D yet |

The graphics service is one ordinary process without special rights in the
kernel. It uses the same command format as the host renderer, so programs do
not notice a difference between a VM and a real card. If it crashes, programs
get `VK_ERROR_DEVICE_LOST` and the desktop goes on.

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
```

This runs the kernel's real entry code against a recording renderer. It covers
allowed calls, rejected arguments, foreign personalities and missing rights.

```sh
tests/graphics/vulkan_probe/build.sh build/vulkan-probe
python3 tests/drivers/module_boot.py --vulkan build/vulkan-probe/host \
    --root build/vulkan-probe/root --run '/bin/vulkan_probe 200' \
    --memory 4096 --log build/vulkan-probe/guest.log
```

This starts anyOS in a VM whose graphics card is computed by the processor of
the host, so no real card is touched. A Linux program squares 4096 numbers in a
compute shader and draws a triangle, and checks every number and every pixel.
1000 rounds passed on 2026-12-25. It says nothing about real cards or speed.
