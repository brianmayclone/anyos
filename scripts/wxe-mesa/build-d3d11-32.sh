#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-d3d11-32.sh WORKDIR : the Direct3D 11 provider for PE32 programs.
#   provider/d3d11_32.dll, dxgi_32.dll   DXVK, Direct3D 11 on Vulkan
#   provider/vulkan_32.dll               Venus, the Vulkan interface of anyOS
# No driver for a card is in here. The kernel passes the work to the virtual
# card or to the graphics service, see docs/graphics-api.md.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
cache=${ANYOS_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/anyos}/wxe-d3d11
jobs=${JOBS:-8}
mkdir -p "$1" "$cache"
cd "$1"
work=$PWD

# Versions and checksums are those of the 64-bit provider.
eval "$(sed -n '/^fetch()/,/^}/p; /^unpack()/,/^}/p; /^github=/p; /^fetch /{N; /llvm\|mesa-25\.0\.7/!p}' "$here/build-d3d11.sh")"

# windres starts the compiler under its short name, which a system with only
# the -posix variant lacks.
mkdir -p bin
for tool in gcc g++; do
    ln -sf "$(command -v i686-w64-mingw32-$tool-posix)" "bin/i686-w64-mingw32-$tool"
done
export PATH=$work/bin:$PATH

unpack directx-headers-1.614.1.tar.gz directx
rm -rf venus && mkdir venus
ln -s "$cache/mesa-25.1.9.tar.xz" venus/
WXE_ARCH=i686 DIRECTX_INCLUDE=$work/directx/include JOBS=$jobs bash "$here/build-venus.sh" venus >/dev/null

unpack dxvk-2.7.1.tar.gz dxvk
patch --fuzz=0 -s -p1 -d dxvk <"$here/dxvk.patch"
patch --fuzz=0 -s -p1 -d dxvk <"$here/dxvk-memory.patch"
unpack vulkan-headers-234c4b73.tar.gz dxvk/include/vulkan
unpack spirv-headers-8b246ff7.tar.gz dxvk/include/spirv
unpack libdisplay-info-275e6459.tar.gz dxvk/subprojects/libdisplay-info
rm -rf d3d11
meson setup d3d11 dxvk --cross-file="$here/mingw32.ini" --buildtype=release \
    -Denable_d3d8=false -Denable_d3d9=false -Denable_d3d10=false >/dev/null
ninja -C d3d11 -j "$jobs" src/d3d11/d3d11.dll src/dxgi/dxgi.dll

mkdir -p provider
i686-w64-mingw32-strip -o provider/vulkan_32.dll venus/provider/libvulkan_virtio.dll
i686-w64-mingw32-strip -o provider/d3d11_32.dll d3d11/src/d3d11/d3d11.dll
i686-w64-mingw32-strip -o provider/dxgi_32.dll d3d11/src/dxgi/dxgi.dll
cp dxvk/LICENSE provider/dxvk.txt
cp venus/mesa-25.1.9/docs/license.rst provider/mesa.rst
