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
