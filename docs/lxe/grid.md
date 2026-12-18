# Offline GPU compute in LXE

`lxe-grid` runs a small subset of offline-compiled OpenCL C kernels and
OpenGL compute shaders through [native Grid v1](../../tests/graphics/compute.md).
It accepts SPIR-V, translates it into bounded integer operations in the
Linux process, then submits those operations to the anyOS kernel. The
kernel validates the program and copies back the result. If the driver
cannot run the grid, the command fails.

This tool works independently of OpenCL platform registration and OpenGL
context creation. It does not expose a device to Resolve or change the
reported OpenGL version. To test the OpenCL loader and an installed ICD,
use the [separate device probe](../../tests/compat/README.md#opencl-in-lxe).

## Run the sample

Linux x86-64 builds install the tool in the LXE root filesystem under
`/usr/local/bin/lxe-grid`. The CMake target is `lxe-grid`. Check the
active anyOS driver with `gpuinfo --grid`. A successful readback is
required before trying the samples.

On the build machine, compile the two sample programs with Clang 21
with the SPIR-V backend, glslang and SPIRV-Tools. Both samples multiply
each word by 17, add the index, then XOR the result with `0x81008001`.

```sh
clang -target spirv64 -cl-std=CL1.2 -O2 -c tests/compat/linux_grid_il.cl -o kernel.spv
glslangValidator -G tests/compat/linux_grid_il.comp -o shader.spv
spirv-val kernel.spv
spirv-val --target-env opengl4.5 shader.spv
python3 -c 'import struct; open("data.u32","xb").write(struct.pack("<4096I", *range(4096)))'
```

Place the three files in `/opt` inside the Linux guest. Choose fresh
output names in a writable directory. Run these commands in anyOS.

```sh
lxe run --user /usr/local/bin/lxe-grid cl /opt/kernel.spv /opt/data.u32 /tmp/cl.u32 transform 64
lxe run --user /usr/local/bin/lxe-grid gl /opt/shader.spv /opt/data.u32 /tmp/gl.u32
```

The OpenCL arguments specify the entry point and local width. The
OpenGL module uses `main` and its declared local size. Input and output
consist of little-endian unsigned 32-bit words. The first three output
words for this example are `81008001`, `81008013` and `81008025` in hex.

## Limits

- One entry, one dimension, zero global offset and one in-place buffer.
  The only supported address is the current invocation's own word.
- OpenCL uses a single `__global uint *` argument. The frontend recognizes
  the Physical32 and Physical64 Kernel layouts from the tested compiler.
  OpenGL uses a single storage buffer at binding zero.
- Up to 14 operations including constants. Integer addition, subtraction,
  multiplication, bitwise operations and logical shifts are supported.
  Branches, images, atomics, local memory and barriers are unsupported.
- At most 64 KiB of SPIR-V and 16 MiB of input. The word count must be a
  multiple of the local width (1–256) with 1–65,535 groups.

## Regression test

`tests/compat/linux_grid_il.sh /path/to/ilprobe` builds an LXE executable
and runs its compiler checks on the host. The test compares the translated
Grid programs and rejects a wrong entry, invalid workgroup sizes,
truncated input and incorrect indexing. Place the executable in `/opt`
and run `lxe run --user /opt/ilprobe` for the GPU checks. Each of three
dispatches must match a CPU reference for all 4,096 words and leave an
extra guard word untouched.

## Isolated OpenCL driver preview

The optional Grid ICD lets a Linux client use the normal OpenCL loader to
discover a verified Grid device and submit the same offline Kernel IL.
It publishes a platform only after a successful 64-word hardware readback
with an intact guard. A virtual adapter keeps its virtual designation.
No OpenCL conformance version is claimed.

This preview supports one context device, synchronous in-order queues,
read/write buffers, completion events, and single-argument kernels with a
local width of 64. The driver accepts the restricted SPIR-V subset through
`clCreateProgramWithIL`. Online OpenCL C compilation, profiling and full
GL sharing remain unavailable. Keep the driver out of the system-wide
vendor directory.

The ICD can transfer rectangles through a 2D view of an existing
read/write buffer. A guest test wrote a 64 × 64 image, ran a Grid kernel
on the same buffer and read the result through the image view. All 4,096
values matched and the guard word remained intact. The view accepts
unsigned 8-, 16- and 32-bit R, normalized 8-bit RGBA and BGRA, and
floating-point RGBA. Query `CL_DEVICE_IMAGE_PITCH_ALIGNMENT` for the
required row alignment in pixels. Kernels still take buffers. Standalone
images, image instructions and samplers remain unsupported, so
`CL_DEVICE_IMAGE_SUPPORT` stays false.

In addition to the CLI's word kernels, the ICD accepts a single
`__global uchar *` or `__global ushort *` buffer indexed by global ID.
Each element occupies a separate 32-bit lane during hardware execution.
The queue stages just the active prefix, then copies the low byte or
halfword back on success. Narrow arithmetic supports addition,
subtraction, multiplication, AND, OR and XOR. Arbitrary pointers, mixed
widths and narrow shifts remain unsupported. This subset does not
advertise `cl_khr_byte_addressable_store`.

Build on Linux x86-64 with OpenCL headers, the ICD loader development
package, Clang with a SPIR-V backend, SPIRV-Tools and Python 3.

```sh
tests/compat/lxe_cl_icd.sh build/anyos-cl
```

Stage the generated directory at `/opt/anyos-cl` inside the Linux guest.
Install `ocl-icd-libopencl1` and `clinfo` in LXE. In a Linux shell under
the standard LXE user, select this driver only for the test process.

```sh
OCL_ICD_VENDORS=/opt/anyos-cl/vendors clinfo -l
OCL_ICD_VENDORS=/opt/anyos-cl/vendors /opt/anyos-cl/loaderprobe
```

The loader probe creates a context, queue, program and kernel. It verifies
that retaining and releasing the root device leaves it available with
a reference count of one. It links the write, dispatch and read commands
with events and checks the result
against the CPU reference. In the AMD-backed VirGL guest, `clinfo` found
one virtual GPU and the probe passed all 4,096 words and the guard.
The same probe also verified two rounds of 4,096 byte and halfword
updates each, including overflow and three untouched trailing bytes.
Resolve requires the GLX variant below to create its DVIP context.

### Optional GLX buffer transfer

The GLX variant requires OpenGL and X11 development headers and libraries.
Build it into a fresh directory, then stage that directory as
`/opt/anyos-cl` in the same Linux guest.

```sh
GRID_GLX=1 tests/compat/lxe_cl_icd.sh build/anyos-cl-glx
```

Create `/opt/anyos-cl/run-glx.sh` in the guest with the following content.

```sh
export OCL_ICD_VENDORS=/opt/anyos-cl/vendors
exec /opt/anyos-cl/glxprobe
```

Use `lxe gui --user --virgl /bin/sh /opt/anyos-cl/run-glx.sh` in anyOS.
The test requires Mesa with direct OpenGL 4.5 on the active virtual GPU.

The bridge supports one GL buffer per acquire or release. The importing
GLX context and display must be current on the calling thread at each
handoff. Both APIs must use the single LXE VirGL adapter. The driver
rejects mapped buffers, immutable storage without dynamic updates and
duplicate imports of a live GL name. Keep the GL allocation alive and
unchanged until the CL object is released. Do not access it from OpenGL
while the compute queue owns it.

Acquisition finishes pending GL work and reads the buffer into staging
memory. Release uploads the results and waits for GL completion. This
costs a round trip through host-visible memory. Textures, renderbuffers,
unrelated contexts and shared-context groups are unsupported. The
driver leaves `cl_khr_gl_sharing` out of its extension list.

In the AMD-backed VirGL guest, the GLX probe passed two consecutive
GL → Grid → GL transfers of 4,096 words and preserved the guard word.

### DaVinci Resolve Free

With [Resolve 21.2.2 installed](README.md#davinci-resolve-free), use
the GLX test environment above and replace the final line of the guest
script with `exec /opt/resolve/bin/resolve`. This keeps the driver local
to the application. The test used Mesa 25.0.7 from Bookworm backports
and a standard LXE user on AMD-backed VirGL.

Resolve selected OpenCL, initialized the player and scopes and displayed
the project manager. After [increasing the VirGL command capacity](https://github.com/brianmayclone/anyos/issues/567),
the guest accepted a 34,680-word submission during project creation
and Fusion uploaded its 32-byte buffer successfully. The
[display stride fix](https://github.com/brianmayclone/anyos/issues/579)
handled a 1,345 × 760 BGRA transfer with 5,380 bytes per shared row and
5,440 bytes per display row. Resolve opened the editor, accepted Save
and created a timeline. A read-only check of the project database
confirmed the timeline and its project association. DVIP hit an
[alignment assertion](https://github.com/brianmayclone/anyos/issues/596)
on the first frame.
DVIP still reports missing `cl_khr_byte_addressable_store`. Media processing
and export remain unverified. See [the application report](https://github.com/brianmayclone/anyos/issues/488).
