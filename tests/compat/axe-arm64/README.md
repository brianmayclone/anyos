# Android apps on ARM64

Needs an ARM64 computer with Linux, clang, lld, debugfs and QEMU.

```
python3 scripts/arm64/build-axe-tree.py .work/axe-arm64 --sample
IMAGE_SIZE_MIB=2048 scripts/arm64/build-image.sh --axe .work/axe-arm64 --output build/arm64/anyos-axe.img
python3 tests/compat/axe-arm64/window.py
```

The first command downloads the Android 14 system image, the NDK, the Java
compiler and D8, all with fixed checksums. Whoever runs it accepts the license
of the Android SDK. `ANYOS_AXE_OFFLINE=1` uses the cache only. The tree and the
image are for this computer. They do not belong in the repository.

`window.py` signs in, opens the clock of the system image with `axe window`
and counts the pixels of its background on the desktop.

`vulkan.py NDK` computes and draws with the Vulkan driver of the tree and
checks every number and pixel. NDK is the folder
`toolchains/llvm/prebuilt/linux-x86_64` of the NDK, the shaders need
`glslangValidator`. `inside.c` runs one program of the tree without an app.

Open: the Vulkan driver for a virtual graphics card (Venus), shared services
such as microG and packages of the Store.

## MXE Metal on ARM64 Lavapipe

With an existing AXE cache and Android tree, run offline on ARM64 Linux.
Use the NDK folder described above, clang with lld, llvm-ar, llvm-as
compatible with LLVM 19, and Python 3.11 or later.

```
python3 tests/compat/axe-arm64/metal.py "$NDK" --cache "$CACHE" --tree "$AXE/tree"
```

This builds the C++ backend in `system/mxe/metal` as `libmetal.a` and
links a standalone test in `build/arm64/metal`. It assembles the AIR in
`tests/mxe/metal/shaders.ll`, dispatches 512 threads, checks 16 workgroup
sums and compares all 4096 pixels of a rendered triangle and its background.
The test links directly to the cached software driver and checks for llvmpipe.

Use `--image build/arm64/anyos-axe.img` to run in QEMU on a temporary
copy of a disk with the full AXE tree. Use `--kernel` and `--mkimage`
to override the default tools in `build/arm64`. Without `--tree` or
`--image`, the script only builds the test.

The AXE LLVM and Lavapipe libraries use Android Bionic. A static MXE host
needs separate ARM64 musl builds of LLVM, Clang and Mesa. The current
`scripts/build_mxe_mesa.py` targets x86-64 musl. This probe bypasses the
Mach-O framework, process memory imports and online MSL compiler. It
does not exercise DaVinci Resolve.
