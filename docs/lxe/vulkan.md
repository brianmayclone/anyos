# Vulkan on LXE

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

The [Mesa package](https://packages.debian.org/bookworm/amd64/mesa-vulkan-drivers/filelist)
includes the Lavapipe software driver. A device named `llvmpipe` with
`deviceType = PHYSICAL_DEVICE_TYPE_CPU` executes shaders on the CPU.
Its results cannot measure GPU performance. The same software path is
available when running anyOS directly on a PC. It does not depend on
host Vulkan libraries or a hypervisor.

On the standard VGA anyOS test VM, the loader reported version
`1.3.239` and a single CPU device with API version `1.3.230` and Mesa
`22.3.6` (LLVM `15.0.6`). The compute test read back all 4,096 expected
values. The cube test saw changing frames on the desktop and a clean
exit on Escape. Physical hardware remains untested.

For desktop applications, Mesa's [X11 software presentation path](https://raw.githubusercontent.com/chaotic-cx/mesa-mirror/mesa-22.3.6/src/vulkan/wsi/wsi_common_x11.c)
can send completed images through X11 PutImage to LXEGUI. The native
anyOS compositor then presents the window through the active display
driver. An accelerated compositor alone does not accelerate the shader.
The [LXEGUI Present implementation](../../bin/lxegui/src/x11/present.rs)
supports event subscriptions, configure notifications and immediate
pixmap copies. Fences, scheduled presentation and direct scanout are
unavailable. The copy counter measures completed copies. LXEGUI also
supports creating, updating, querying and releasing the XFixes regions
Mesa uses to track swapchain damage.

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
