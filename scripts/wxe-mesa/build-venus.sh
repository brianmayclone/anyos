#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Optional external Venus provider. Does not install into a guest.
# WXE_ARCH=i686 builds the driver for PE32 applications.
# WXE_ONLY_A_CARD=1 builds one that offers nothing without a graphics card.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
arch=${WXE_ARCH:-x86_64}
case $arch in
    x86_64) bits=64 ;;
    i686) bits=32 ;;
    *) echo 'WXE_ARCH must be x86_64 or i686.' >&2; exit 1 ;;
esac
work=${1:-build/wxe-venus$([[ $bits == 64 ]] || echo 32)}
headers=$(realpath "${DIRECTX_INCLUDE:-/usr/include}")
test -r "$headers/directx/d3d12.h" && test -d "$headers/dxguids" || {
    echo 'Point DIRECTX_INCLUDE at the include directory of DirectX-Headers.' >&2
    exit 1
}
mkdir -p "$work"
cd "$work"
source_dir=mesa-25.0.7
archive=$source_dir.tar.xz
if [[ ! -e $archive ]]; then
    curl -fLSs "https://archive.mesa3d.org/$archive" -o "$archive.part"
    mv "$archive.part" "$archive"
fi
echo "592272df3cf01e85e7db300c449df5061092574d099da275d19e97ef0510f8a6  $archive" | sha256sum -c -
if [[ ! -d $source_dir ]]; then
    tmp=$(mktemp -d ./unpack.XXXXXXXX)
    trap 'rm -rf "$tmp"' EXIT
    tar -xf "$archive" -C "$tmp"
    patch --fuzz=0 -p1 -d "$tmp/$source_dir" <"$here/venus.patch"
    cp -R "$headers"/{directx,dxguids} "$tmp/$source_dir/include/"
    sha256sum "$here/venus.patch" >"$tmp/$source_dir/.wxe-patch"
    mv "$tmp/$source_dir" .
fi
sha256sum --check "$source_dir/.wxe-patch" || {
    echo 'Start in a fresh build directory after changing the patch.' >&2
    exit 1
}
cp "$here/vn_renderer_wxe.c" "$here/wxe_memory.h" "$here/wxe_semaphore.h" "$source_dir/src/virtio/vulkan/"
if [[ $bits == 32 ]]; then
    # Win32 entry points are stdcall. Upstream omits the attribute from the
    # definitions because the 64-bit ABI has a single calling convention.
    sed -i -E 's/^(VkResult )?(vn_[A-Z][A-Za-z0-9]*\()/\1VKAPI_CALL \2/' "$source_dir"/src/virtio/vulkan/{*.c,wxe_*.h}
    sed -i -E 's/^(vk_icd[A-Za-z]*\()/VKAPI_CALL \1/' "$source_dir/src/virtio/vulkan/vn_icd.c"
    sed -i "s/^static PFN_vkVoidFunction$/static VKAPI_ATTR PFN_vkVoidFunction VKAPI_CALL/" "$source_dir/src/virtio/vulkan/vn_wsi.c"
fi
if [[ $bits == 32 ]]; then
    exports=(vk_icdGetInstanceProcAddr=vk_icdGetInstanceProcAddr@8
        vk_icdNegotiateLoaderICDInterfaceVersion=vk_icdNegotiateLoaderICDInterfaceVersion@4)
else
    exports=(vk_icdGetInstanceProcAddr vk_icdNegotiateLoaderICDInterfaceVersion)
fi
printf '%s\n' EXPORTS "${exports[@]}" >"$source_dir/src/virtio/vulkan/wxe.def"
meson setup out "$source_dir" ${WXE_ONLY_A_CARD:+-Dc_args=-DANYOS_ONLY_A_CARD} --buildtype=release --cross-file="$here/mingw$bits.ini" \
    -Dgallium-drivers= -Dplatforms=windows -Dglx=disabled \
    -Dvulkan-drivers=virtio -Dllvm=disabled -Degl=disabled -Dgles1=disabled -Dgles2=disabled \
    -Dzlib=disabled -Dzstd=disabled -Dshared-glapi=disabled -Dbuild-tests=false --wrap-mode=nofallback
ninja -C out -j "${JOBS:-6}" src/virtio/vulkan/libvulkan_virtio.dll
mkdir -p provider
cp out/src/virtio/vulkan/libvulkan_virtio.dll provider/
sed "s/\"library_arch\": \"64\"/\"library_arch\": \"$bits\"/" "$here/venus.json" >provider/venus.json
if [[ $bits == 32 || -n ${WXE_ONLY_A_CARD:-} ]]; then
    exit 0
fi
x86_64-w64-mingw32-gcc-posix -Os -ffreestanding -nostdlib -I"$source_dir/include" \
    "$here/../../tests/graphics/windows_venus_present.c" -Wl,-e,mainCRTStartup \
    -lkernel32 -luser32 -o provider/present.exe
x86_64-w64-mingw32-gcc-posix -Os -ffreestanding -nostdlib -I"$source_dir/include" \
    -DTEST_EXTERNAL_MEMORY "$here/../../tests/graphics/windows_venus_present.c" \
    -Wl,-e,mainCRTStartup -lkernel32 -luser32 -o provider/sharing.exe
x86_64-w64-mingw32-gcc-posix -Os -ffreestanding -nostdlib -I"$source_dir/include" \
    -DTEST_EXTERNAL_MEMORY -DTEST_MULTIPLE_INSTANCES "$here/../../tests/graphics/windows_venus_present.c" \
    -Wl,-e,mainCRTStartup -lkernel32 -luser32 -o provider/instances.exe
x86_64-w64-mingw32-gcc-posix -Os -ffreestanding -nostdlib -I"$source_dir/include" \
    -DTEST_COMMAND_REUSE "$here/../../tests/graphics/windows_venus_present.c" \
    -Wl,-e,mainCRTStartup -lkernel32 -luser32 -o provider/reuse.exe
x86_64-w64-mingw32-gcc-posix -Os -ffreestanding -nostdlib -I"$source_dir/include" \
    -DTEST_BUFFER_MIB=128u "$here/../../tests/graphics/windows_venus_present.c" \
    -Wl,-e,mainCRTStartup -lkernel32 -luser32 -o provider/large.exe
x86_64-w64-mingw32-gcc-posix -Os -ffreestanding -nostdlib -I"$source_dir/include" \
    -DTEST_BUFFER_MIB=256u "$here/../../tests/graphics/windows_venus_present.c" \
    -Wl,-e,mainCRTStartup -lkernel32 -luser32 -o provider/large256.exe
x86_64-w64-mingw32-gcc-posix -Os -ffreestanding -nostdlib -I"$source_dir/include" \
    -DTEST_BUFFER_MIB=256u -DTEST_HIGH_MAPPING "$here/../../tests/graphics/windows_venus_present.c" \
    -Wl,-e,mainCRTStartup -lkernel32 -luser32 -o provider/high.exe
