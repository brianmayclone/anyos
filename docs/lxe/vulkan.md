# Vulkan on LXE

How this fits into the graphics of anyOS: [one interface for every card](../graphics-api.md).

Run `lxe vulkan` in an anyOS terminal. The first launch needs network
access. It installs the Vulkan loader, Mesa drivers and Vulkan tools in
the active Debian base, refreshes the loader cache and runs
`vulkaninfo --summary` as an unprivileged Linux user.

| Command | Purpose |
|---|---|
| `lxe vulkan --setup` | Install the runtime without starting a client |
| `lxe vulkan` | Show Vulkan devices, types, drivers and API versions |
| `lxe vulkan --cube` | Open the Vulkan cube demo on the anyOS desktop. Press Escape to close it. |
| `gpuinfo --grid` | Verify integer dispatch and readback through the native anyOS API |
| `lxe vulkan --compute` | Inspect only the experimental anyOS compute driver |
| `lxe vulkan --compute /opt/my-program` | Run an installed Linux program with that driver |
| `lxe run --user /opt/my-compute-app` | Run an installed Linux compute program |
| `lxe gui --user /opt/my-x11-app` | Run an installed Vulkan X11 application |

Use absolute Linux paths for your applications. The runtime persists
across reboots. By default, the Vulkan loader discovers the
installed drivers and each application chooses its physical device.

The unprivileged launcher sets `XDG_RUNTIME_DIR` to `.runtime` inside the
private Linux profile. Both directories must belong to the Linux user,
be actual directories and have mode `0700`. LXE does not currently clean
this directory at logout. Keep application data in the usual profile
directories and remove runtime sockets on exit.

## What runs where

Programs see two devices as soon as Debian's
[Mesa package](https://packages.debian.org/bookworm/amd64/mesa-vulkan-drivers/filelist)
is installed.

| Device | Who computes |
|---|---|
| `Virtio-GPU Venus (...)` | The [graphics interface of anyOS](../graphics-api.md): a virtual card, or the graphics service on the processor. The name in brackets says which. |
| `llvmpipe (...)` | Debian's Lavapipe, on the processor in the program itself |

The device of anyOS comes first, so programs that take the first one use it.
Nothing has to be set. At each program start LXE
[puts the library in place](../../libs/liblxecore/src/rootfs/graphics.rs) if it
is missing or older than the one of the system. Its files are
`/usr/local/lib/anyos/libvulkan_anyos.so` and
`/usr/local/share/vulkan/icd.d/anyos.x86_64.json`, where no Debian package
writes. A program with `VK_DRIVER_FILES` keeps its own choice.

Programs of 32 bits have a library of their own, in `/usr/local/lib/anyos/i386`
with `anyos.i686.json`. It appears once Debian's `mesa-vulkan-drivers:i386` is
installed, and goes when that package goes. Both libraries come and go
independently. In a VM the cube test of 32 bits took 1.8 to 5.0 ms per picture
at 800 × 600, and 2.2 to 3.9 ms with Debian's own driver, so there is no clear
difference on the processor.

A device with `deviceType = PHYSICAL_DEVICE_TYPE_CPU` executes shaders on the
processor. Its results cannot measure GPU performance. Both work when anyOS
runs directly on a PC. They do not depend on host Vulkan libraries or a
hypervisor.

Before the library was part of the system, the loader on the standard VGA test VM reported version
`1.3.239` and a single CPU device with API version `1.3.230` and Mesa
`22.3.6` (LLVM `15.0.6`). The compute test read back all 4,096 expected
values. The cube test saw changing frames on the desktop and a clean
exit on Escape. Physical hardware remains untested.

For desktop applications, Mesa's [X11 software presentation path](https://raw.githubusercontent.com/chaotic-cx/mesa-mirror/mesa-22.3.6/src/vulkan/wsi/wsi_common_x11.c)
can send completed images through X11 PutImage to LXEGUI. The library of
anyOS puts them into [shared memory](glx.md) instead. The native
anyOS compositor then presents the window through the active display
driver. An accelerated compositor alone does not accelerate the shader.
The [LXEGUI Present implementation](../../bin/lxegui/src/x11/present.rs)
supports event subscriptions, configure notifications and immediate
pixmap copies. Fences, scheduled presentation and direct scanout are
unavailable. The copy counter measures completed copies. LXEGUI also
supports creating, updating, querying and releasing the XFixes regions
Mesa uses to track swapchain damage.

## Hardware Vulkan in an LXE test VM

The [Vulkan library of anyOS](../../scripts/lxe-mesa/README.md) also reaches a
virtual card. Use a host with a working Vulkan driver and a Venus-capable QEMU
and virglrenderer.

The test used the [compatibility VM](../compat-vms.md) with KVM, four
virtual CPUs and 6 GiB of shared RAM. Select the host render node for
the desired adapter. The render server must belong to the compatible
virglrenderer installation. If it is outside the default search path,
set `RENDER_SERVER_EXEC_PATH` to the absolute path of
`virgl_render_server` in the environment that starts QEMU.

For a manual launch, the following arguments replace the normal CPU,
memory and graphics arguments. Keep the existing firmware, private
disk and input configuration. Set `RENDER_NODE` to the selected DRM
render node and `RAM_PATH` to a new file in a private temporary directory
on a filesystem with room for the guest RAM.

```sh
-enable-kvm -cpu host -smp 4 -m 6144 \
-display "egl-headless,rendernode=${RENDER_NODE}" -vga none \
-device virtio-vga-gl,xres=1024,yres=768,blob=on,hostmem=2G,venus=on \
-object "memory-backend-file,id=ram,size=6144M,mem-path=${RAM_PATH},share=on" \
-machine memory-backend=ram
```

The headless display requires a separate viewing channel, as used by
the VM preview. Check the kernel log for the Venus protocol capset and
instance version. Then run `vulkaninfo --summary` and check the application's device log independently. In the
hardware run with Mesa 25.0.7, UE selected an NVIDIA GeForce RTX 5090
as device 0. Device indices can change between configurations.

## AirSim Blocks on LXE

The Linux build of Microsoft AirSim Blocks 1.8.1 runs a packaged Unreal
Engine 4.27.2 application. This test covers the FlyingExampleMap scene
and camera controls. It does not cover the editor, drone flight or
the AirSim API.

1. Run `lxe vulkan`. Check the device name, type and driver. A Venus
   capability in the kernel boot log alone does not establish that the
   application can see or use a hardware Vulkan device.
2. Extract the Linux package into a directory owned by the Linux user,
   keeping the `Blocks` and `Engine` directories together. The example
   assumes that `/home/lxe-0/ue` contains both. Use your actual LXE home
   directory. AirSim writes settings under `Documents/AirSim` and UE
   writes its configuration under `Blocks/Saved`. A read-only installation
   in `/opt` caused a directory creation failure at level startup.
3. Keep the executable bit on `Blocks/Binaries/Linux/Blocks` and launch
   the executable from the anyOS terminal.

```sh
lxe gui --user /home/lxe-0/ue/Blocks/Binaries/Linux/Blocks Blocks -windowed -ResX=800 -ResY=600 -stdout -NoSplash
```

For the hardware test, start a VM [with a virtual card](#hardware-vulkan-in-an-lxe-test-vm).
Disable audio to isolate the rendering path.

```sh
lxe gui --user /home/lxe-0/ue/Blocks/Binaries/Linux/Blocks Blocks -windowed -ResX=800 -ResY=600 -stdout -NoSplash -nosound
```

In the output, check `LogVulkanRHI` for the device number, driver name
and the selected device. Look for an 800×600 render target. Wait until
the drone and its shadow appear. Press F1 twice to show and hide help.
F selects the onboard camera, B returns to the external camera and M
activates manual camera controls. Try Page Up and D to raise and turn
the camera. These movements do not move the drone.

### Measuring the same scene

Use the same profile, viewport, starting view, guest memory and virtual
CPU count for each comparison. Allow the initial shader work to settle
before timing. Toggle help on and off, leave the external camera still
for five seconds on the GPU or 30 seconds on llvmpipe, then toggle help again. In this build each F1 press logs
`Set new viewmode: Wireframe` even though debug views are disabled.
Subtract the frame numbers and timestamps of the second and third
markers. The counter wraps at 1,000. Keep each interval shorter than
1,000 frames and add 1,000 to a negative difference. Repeat with shorter
intervals if a marker is lost or the wrap count is uncertain. Divide
total frames by total elapsed seconds to estimate engine throughput.
This does not measure the monitor's refresh rate.

The reference VM used 6 GiB of RAM and the Debian Mesa 22.3.6 drivers.
The kernel detected a VirtIO GPU Venus capability with a 2 GiB aperture,
but both `vulkaninfo` and UE selected llvmpipe (LLVM 15.0.6). With the
default quality settings, four virtual CPUs produced 71 frames in 30.595
seconds (2.32 FPS), including a five-second thread synchronization delay.
Eight produced 62 frames in 30.872 seconds (2.01 FPS). With four virtual
CPUs and lighter settings, llvmpipe produced 188 frames in 30.894 seconds
(6.09 FPS). To reproduce the lighter profile, close the application, turn
off VSync and set the following values in
`Blocks/Saved/Config/LinuxNoEditor/GameUserSettings.ini`.

```ini
[ScalabilityGroups]
sg.ResolutionQuality=100.000000
sg.ViewDistanceQuality=2
sg.AntiAliasingQuality=1
sg.ShadowQuality=1
sg.PostProcessQuality=0
sg.TextureQuality=2
sg.EffectsQuality=0
sg.FoliageQuality=1
sg.ShadingQuality=0

[/Script/Engine.GameUserSettings]
bUseVSync=False
```

In a separate 800×600 run at default quality, UE selected the RTX 5090
through Mesa 25.0.7 Venus. With four virtual CPUs and `-nosound`, six warm intervals of
roughly five seconds each with help closed yielded 1,463 frames in
30.370 seconds. That is **48.17 FPS** overall, with interval averages
from 44.35 to 50.62 FPS. These measurements cover a stationary camera
in the initial scene. Audio and sampling intervals differed between the
hardware and software tests.

If closing the window stalls during audio shutdown, retry with
`-nosound` to isolate the audio path. One run logged two audio mixer
timeouts. Subsequent runs with sound also exited normally.

## Experimental anyOS compute driver

On x86-64 Linux, CMake automatically builds the [ICD](../../bin/lxe/linux/vulkan/icd.c)
when the Vulkan development headers are installed. For a local SDK, set
`VULKAN_SDK` or configure with `-DLXE_VULKAN_INCLUDE_DIR=/path/to/include`.
Build the image as usual. The `lxe-vulkan-icd` build target stages just the
Linux shared object and its manifest in `/usr/local/lib` in the LXE rootfs.
The ICD links to libc. It has no host GPU library dependency.

`--compute` checks the driver capability before installing packages, then
sets [VK_DRIVER_FILES](https://docs.vulkan.org/loader/latest/LoaderDriverInterface.html)
for the unprivileged child alone. The manifest lives outside normal loader
search paths. A missing ICD or unverified queue produces an error. The
device identifies itself as `anyOS Compute (experimental)`. It reports
the active adapter's PCI IDs. VirtIO uses [type VIRTUAL_GPU](https://docs.vulkan.org/refpages/latest/refpages/source/VkPhysicalDeviceType.html).
If the kernel has no device classification the ICD reports `OTHER`.
The loader interface uses Vulkan 1.0 entry points. This implementation
covers a small subset and has no Vulkan conformance claim.

The [compiler](../../bin/lxe/linux/vulkan/compute.c) lowers a straight-line
SPIR-V compute entry point named `main` to a bounded [anyOS program](../../libs/libgpu_abi/src/grid.rs)
once per shader module. It supports a one-dimensional dispatch with 1–256
lanes per group, up to 65,535 groups and a single coherent uint32 storage
buffer at set 0, binding 0. Each invocation can read and write its own
element indexed by `gl_GlobalInvocationID.x`. The program has room for
14 literals and operations combined. Arithmetic includes addition,
subtraction, multiplication, bitwise operations and logical shifts.
One compute push constant range can contain up to 128 bytes of aligned
32-bit values. Each dispatch records the values it uses, including
partial updates. A later push leaves earlier commands unchanged. Scalar
uint32 specialization constants are resolved at pipeline creation. The
same 14-instruction limit applies to constant loads and arithmetic.
The device has a 16 MiB allocation budget. Submissions complete
synchronously. The ICD handles [copies](https://docs.vulkan.org/refpages/latest/refpages/source/vkCmdCopyBuffer.html),
[fills](https://docs.vulkan.org/refpages/latest/refpages/source/vkCmdFillBuffer.html)
and [updates](https://docs.vulkan.org/refpages/latest/refpages/source/vkCmdUpdateBuffer.html)
in coherent guest memory in submission order. Only shader dispatches
go through the kernel compute interface.
Graphics, images, branching, floating point and general shaders are
unavailable. The default Geekbench and desktop paths retain their normal
device discovery.

Both LXE and native applications reach the [same kernel API](../../tests/graphics/compute.md).
The kernel validates the program and the active buffer range. With a
capable VirGL device the anyOS driver emits [TGSI](https://docs.mesa3d.org/gallium/tgsi.html)
and submits compute commands to that device. It keeps one isolated
context for reuse by the same address space, shader operations and
buffer size. Literal values are uploaded separately for each dispatch.
Changing owner, program shape or size evicts that context. Submission
failures and process teardown also discard it. The host driver handles
physical GPU execution in this VM configuration. The [direct AMD path](../../tests/graphics/amd.md)
uses AMD machine code and AQL packets. Its physical queue setup is still
missing. Neither backend publishes the capability until it reads back
the expected result of a small compute job.

## Regression test

Build the anyOS x86-64 image first. The Linux test host needs a C
compiler, Vulkan development headers and `glslangValidator` (Debian
packages `libvulkan-dev` and `glslang-tools`), plus the existing
[desktop test prerequisites](../../tests/compat/linux_gui.md).

```sh
python3 tests/compat/linux_vulkan.py --output build/lxe-vulkan
```

Use a fresh output directory. The test compiles a Linux client and its
compute shader, stages them on a disposable anyOS disk, installs the
runtime in LXE and reboots into an offline snapshot. It compares the
device summary with the actual compute devices, checks all 4,096 words
after dispatch and reads back changing desktop frames from the cube demo.
Use `--compute-only` to skip the window check. To repeat verification
without another installation, pass `--image build/lxe-vulkan/guest.img`
and a separate output directory.

To include the experimental path, choose an accessible render node with
`--host-gpu amd` or `--host-gpu nvidia`. The first run below also stages
`/opt/vktest`, `/opt/gridtest`, `/opt/paramtest` and `/opt/vkperf`.
The parameter test changes push constants between two dispatches and
specializes two IDs. The performance test warms up the queue and reports
the median of seven batches of 64 synchronous 4,096-word operations.
It verifies the final result of every batch. This measures a narrow
dispatch and readback workload. The second boots the same image with
standard VGA and checks that selecting the ICD explicitly fails. Both
runs exercise the normal loader and the X11 cube afterwards.

```sh
tests/compat/lxe_vk_icd.sh
python3 tests/compat/linux_vulkan.py --anyos-compute --host-gpu amd --output build/lxe-grid
python3 tests/compat/linux_vulkan.py --no-anyos-compute --image build/lxe-grid/guest.img --output build/lxe-vga
```

The shell test replaces the final syscall with a recording transport on
the build host. The VM tests compare the computed output for each shader
inside LXE and check a 524,352-word transfer via the native API.
