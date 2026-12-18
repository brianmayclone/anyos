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
