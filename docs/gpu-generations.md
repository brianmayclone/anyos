# GPU support by generation

Use `gpuinfo --adapters` to identify a card, its PCI address and its role.
A notebook may boot on an integrated display even when a discrete GPU is
present. [Programs draw on the faster card](../tests/graphics/routing.md#who-draws) that has a
renderer. [The adapter inventory](../kernel/src/drivers/gpu/adapters.rs)
includes PCI display controllers of class 03, including unbound devices.
An entry alone does not give the compositor permission to submit work.

* **Generic** means PCI enumeration only. Hex values identify selected
  device IDs, never a guaranteed retail SKU or an entire series.
* **Firmware** requires a valid linear 32-bit framebuffer belonging to
  the display adapter. The driver preserves that mode. New modes, a
  second output and hotplug each require separate validation.
* **Probe** means the driver must acquire an idle engine, complete work
  and verify the resulting pixels before it enables hardware 2D.
* **Open** means there is no verified native path for that feature.
  Compute, encoding, Linux host tests and VirGL results do not count as
  native 3D. A dash in the evidence column means no device test is recorded.

## AMD

The [opt-in AMD boot check](gpu-initialisierung.md#amd) can read the GC,
MP0 and MMHUB versions without enabling the video encoder. It requires a
single matching adapter and a valid VRAM discovery table.
The [Radeon driver](../drivers/gpu/amd/radeon.rs) checks both PCI ID and
graphics IP before selecting a compute program. The [program tests](../tests/graphics/amd.md)
cover 18 LLVM targets. The listed GC mappings apply to mobile and
desktop variants only when both identifiers match. The new families still
need their own firmware startup, isolated address space and queue provisioning.

| Generation and examples | PCI ID, vendor 1002 | Display | Accelerated 2D | Native 3D | Evidence |
| --- | --- | --- | --- | --- | --- |
| RDNA 4 Navi 48, RX 9070 / 9070 XT / GRE | 7550 | Firmware | Open | Open | gfx1201 build and queue model |
| RDNA 4 Navi 44, RX 9060 XT | 7590 | Firmware | Open | Open | gfx1200 build and queue model |
| RDNA 3.5 Strix Halo, 8060S / 8050S | 1586 | Firmware | Open | Open | gfx1151 build, shader upload and timeout model |
| RDNA 3.5 Strix Point, 890M / 880M | 150e | Firmware | Open | Open | gfx1150 build, shader upload and timeout model |
| RDNA 3.5 Krackan, 840M / 860M | 1114 | Firmware | Open | Open | gfx1152 build and queue model |
| RDNA 3 Navi 31, RX 7900 XT / XTX / GRE / 7900M | 744c | Firmware | Open | Open | gfx1100 instruction emulator, 80 AQL dispatches |
| RDNA 3 Navi 32, RX 7700 XT / 7800 XT | 747e | Firmware | Open | Open | gfx1101 build and queue model |
| RDNA 3 Navi 33, RX 7600 / 7600M / 7700S | 73f0, 7480, 7483 | Firmware | Open | Open | gfx1102 build and queue model |
| RDNA 3 Phoenix and Phoenix 2, including 780M | 15bf, 15c8 | Firmware | Open | Open | gfx1103 build, Phoenix timeout model |
| RDNA 2 Navi 21, RX 6800 / 6900 XT / 6950 XT | 73a5, 73af, 73bf | Firmware | Open | Open | gfx1030 build and queue model |
| RDNA 2 Navi 22, RX 6700 XT / 6800M | 73df | Firmware | Open | Open | gfx1031 build |
| RDNA 2 Navi 23, RX 6600 / 6600M / 6800S | 73ef, 73ff | Firmware | Open | Open | gfx1032 build |
| RDNA 2 Navi 24, RX 6400 / 6500 XT / 6500M | 7424, 743f | Firmware | Open | Open | gfx1034 build |
| RDNA 2 Rembrandt, 680M | 1681 | Firmware | Open | Open | gfx1035 build |
| RDNA 2 Raphael / Granite Ridge | 164e, 13c0 | Firmware | Open | Open | gfx1036 build, [Granite Ridge queue model](../tests/graphics/amd_gfx1036.rs) |
| RDNA 1 Navi 10, RX 5600 XT / 5700 XT | 731f | Firmware | Open | Open | gfx1010 build and queue model |
| RDNA 1 Navi 12, Pro 5600M | 7360 | Firmware | Open | Open | gfx1011 build and queue model |
| RDNA 1 Navi 14, RX 5500 / 5500M | 7340 | Firmware | Open | Open | gfx1012 build and queue model |
| GCN, including Vega APUs, Polaris and selected HD 8000 | Generic | Firmware | Open | Open | — |
| Earlier Radeon HD and Radeon X families | Generic | Firmware | Open | Open | — |
| RV100, Radeon VE / 7000 | 5159 | Firmware | Probe | Open | [Emulated RV100](../tests/graphics/amd.md), 786,432 pixels compared |

The [RDNA 2 tests](../tests/graphics/amd.md#vorbereitung-von-rdna-2)
cover six distinct compute firmware files and inactive v10 queue images.
For RDNA 3 and 3.5 the [firmware checks](../tests/graphics/amd.md#prüfung-der-gc11-firmware)
cover eight GC versions and 24 files. They run on the CPU.

The legacy Radeon HD 8000 series and the modern 800M integrated GPUs
require different drivers. [AMD's specifications](https://rocm.docs.amd.com/en/docs-7.2.2/reference/gpu-arch-specs.html)
identify integrated models and their compiler targets.

## Intel

[The BLT allowlist](../drivers/gpu/intel/blt.rs) is authoritative.
It only starts from the entry "Intel 2D acceleration test" of the start menu.
The [submission models](../tests/graphics/intel_blt.md) exercise
ownership and completion. Physical readback is still pending.
[Gen11](https://www.intel.com/content/dam/develop/external/us/en/documents/the-architecture-of-intel-processor-graphics-gen11-r1new.pdf)
uses an enhanced submission queue. Xe devices still need a separate
command and power-management path.

The table describes the drivers inside the kernel. Intel's open i915 driver is
also [built as a module](gpu-initialisierung.md). An image can include it, and
then only the start menu entry "Intel 3D driver test" loads it.
On a [register model](../tests/drivers/intel_gpu.py) of Comet Lake (8086:9b41)
it drives a DisplayPort monitor or a notebook panel, sets the brightness and
shows the anyOS desktop, fills and copies memory with the copy engine, also for a Linux program through
`/dev/dri/renderD128`. Mesa's OpenGL and Vulkan drivers, 64-bit and 32-bit, start there, submit
work and present their buffers in windows on the desktop, but the model does not
draw, so no 3D picture has been checked. The desktop lets the card
[copy its finished frame](gpu-initialisierung.md#kopieren-für-den-desktop) to the screen, on Gen8 to
Gen12.0 with a shared cache. The model also takes the ID of a Skylake HD Graphics 530 (8086:191b):
the notebook panel, its brightness, other resolutions and suspend were checked there as well.
On a real HD Graphics 530 (8086:1912) in a desktop computer the driver showed the desktop and copied it to
the screen memory without a wrong pixel, and Mesa drew a test picture for a Linux program. No monitor was
connected there. Other generations were not started at all.

The usual start keeps the picture of the firmware on every Intel chip. The kernel's own blitter
and hardware pointer start only from their entries in the start menu.

AMD's open amdgpu driver is built the same way. The image contains it with AMD's firmware for
Radeon cards and Ryzen graphics since 2016. The normal start does not use it, only the start
menu entry "AMD 3D driver test" loads it for that one start. On a
[model](../tests/drivers/amd_gpu.py) of an RX 6000 card (1002:73bf) it shows the anyOS desktop
through AMD's display engine code, and its copy engines fill and copy memory, also for Linux
programs through `/dev/dri` and for the desktop. The model has no 3D or
power control and accepts every command to the display processor. Neither a picture nor copying
for programs has been checked on AMD hardware. [amd_start.py](../tests/drivers/amd_start.py) starts whole
images on the model: the usual start leaves the card alone.

| Generation | PCI recognition, vendor 8086 | Display | Accelerated 2D | Native 3D | Evidence |
| --- | --- | --- | --- | --- | --- |
| Gen5 and earlier | Generic | Firmware | Open | Open | — |
| Gen6 Sandy Bridge | Selected IDs | Firmware | Ring probe | Open | Register model |
| Gen7 Ivy Bridge | Selected IDs | Firmware | Ring probe | Open | Register model |
| Gen7.5 Haswell | Selected GT1/GT2 IDs | Firmware | Ring probe | Open | Register model |
| Gen8 Core Broadwell | Selected IDs | Firmware | Execlists probe | Open | Register model |
| Gen9 Core Skylake | Selected IDs | Firmware | Execlists probe | Open | Register model |
| Gen9.5 Core Kaby, Coffee and Comet Lake | Selected IDs | Firmware | Execlists probe | Open | Register model |
| Atom variants and Gen10 | Generic | Firmware | Open | Open | — |
| Gen11 Ice Lake | Selected Iris Plus and UHD IDs | Firmware | ELSQ probe | Open | Register model |
| Xe LP Tiger Lake | Generic | Firmware | Open | Open | — |
| Xe LP Alder and Raptor Lake | Selected [AUX IDs](../drivers/gpu/intel/aux.rs) | Firmware, active SST route only for AUX | Open | Open | Physical USB-C dock test pending |
| Arc, newer integrated Xe and Xe2 | Generic | Firmware | Open | Open | — |

## NVIDIA

[NVIDIA's current](https://developer.nvidia.com/cuda/gpus) and
[legacy](https://developer.nvidia.com/cuda/gpus/legacy) processor tables
distinguish architectures. The [anyOS bootstrap](../kernel/src/drivers/gpu/video/probe.rs)
also checks the chipset. Notebook variants and different GPUs from the
same retail series cannot inherit the desktop firmware path.

| Generation | PCI recognition, vendor 10de | Display | Accelerated 2D | Native 3D | Evidence |
| --- | --- | --- | --- | --- | --- |
| Maxwell, GTX 900 / 900M | GM107/200/204/206 | Firmware | Open | Open | Fused memory partition model |
| Pascal, GTX 10 | GP102/104/106/107 | Firmware | Open | Open | Encoded VRAM model |
| Turing, GTX 16 / RTX 20 | TU102/104/106/116/117 | Firmware | Open | Open | Encoded VRAM model |
| Ampere, RTX 30 | GA102/103/104/106/107 | Firmware | Open | Open | MiB register model |
| Ada, RTX 40 | AD102/103/104/106/107 | Firmware | Open | Open | MiB register model and [NVENC object model](../drivers/gpu/nvidia/encode/rm.rs) |
| Blackwell, RTX 50 | GB202/203/205/206/207 | Firmware | Open | Open | MiB register model, [RTX 5090 Linux shader test and offline GSP model](../tests/graphics/nvidia.md) |

The [driver](../drivers/gpu/nvidia/identity.rs) lists 226 individual desktop
and notebook IDs from the [PCI database](https://pci-ids.ucw.cz/read/PC/10de). On 24 December
2026 it was compared with the names in NVIDIA's open driver 595.112.07, from Turing on.
Device Manager shows their [product names](../libs/libdevices/src/nvidia.rs).
With one matching function, `gpu=nvidia` checks the
[chipset in BAR0](https://codebrowser.dev/linux/linux/drivers/gpu/drm/nouveau/nvkm/engine/device/base.c.html)
before and after reading capacity. For example, desktop RTX 5090
(`2b85`, GB202) and laptop RTX 5090 (`2c18`, GB203) must match different
chips. Only `2b85` qualifies for the existing FSP checks.

The [Pascal and Turing memory controller](https://codebrowser.dev/linux/linux/drivers/gpu/drm/nouveau/nvkm/subdev/fb/gp102.c.html)
encodes a magnitude, scale and optional one-sixteenth reduction.
[Ampere and Ada](https://codebrowser.dev/linux/linux/drivers/gpu/drm/nouveau/nvkm/subdev/fb/ga102.c.html)
and [Blackwell](https://codebrowser.dev/linux/linux/drivers/gpu/drm/nouveau/nvkm/subdev/fb/gb202.c.html)
use a capacity in MiB. Maxwell reads the active memory controllers.
[GM107](https://codebrowser.dev/linux/linux/drivers/gpu/drm/nouveau/nvkm/subdev/fb/ramgf108.c.html)
exposes their total count. [GM2xx](https://codebrowser.dev/linux/linux/drivers/gpu/drm/nouveau/nvkm/subdev/fb/ramgm200.c.html)
reports a count per partition. The driver excludes fused-off groups
before [summing the remaining controllers](https://codebrowser.dev/linux/linux/drivers/gpu/drm/nouveau/nvkm/subdev/fb/ramgf100.c.html).
Unknown, unstable or
unreadable values stay unavailable. These are host register-model tests.
They do not demonstrate anyOS running on a physical GeForce.

## Reproducing the checks

Run the following from the source root. The optional GFX1100 ISA emulator
and firmware checks have separate [instructions](../tests/graphics/amd.md).
The [hybrid guest](../tests/graphics/routing.md) exercises the display and
render split using Bochs and VirGL.

```sh
mkdir -p build/gpu-check
python3 drivers/gpu/amd/codegen.py --check
rustc --edition 2021 -O --test tests/graphics/amd.rs -o build/gpu-check/drivers
build/gpu-check/drivers
rustc --edition 2021 -O --test tests/compositor_pixels.rs -o build/gpu-check/pixels
build/gpu-check/pixels
```

For physical verification record the PCI address, device ID, boot display
owner, active pitch and mode, engine self-test, completed operations and
a pixel comparison. Repeat on the same display with acceleration unavailable
to check CPU recovery. Report 3D and video separately.
