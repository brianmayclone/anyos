#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-vulkan-loader.sh WORKDIR : the Vulkan loader of Khronos for Windows programs.
#   provider/vulkan-1.dll     PE32+
#   provider/vulkan-1_32.dll  the same for PE32
set -euo pipefail
cache=${ANYOS_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/anyos}/wxe-vulkan-loader
version=1.4.307
mkdir -p "$1" "$cache"
cd "$1"
work=$PWD

fetch() { # NAME SHA256 URL
    if [[ ! -e $cache/$1 ]]; then
        curl -fLSs "$3" -o "$cache/$1.part.$$"
        mv "$cache/$1.part.$$" "$cache/$1"
    fi
    echo "$2  $cache/$1" | sha256sum --check --quiet
}
unpack() { # NAME DIRECTORY
    rm -rf "$2" && mkdir -p "$2"
    tar -xf "$cache/$1" --strip-components=1 -C "$2"
}
khronos=https://github.com/KhronosGroup
fetch vulkan-loader-$version.tar.gz 661f7b7d1536538420771372dd8050f2d224fcf3a023f31d66ea76d8af7b911e \
    $khronos/Vulkan-Loader/archive/refs/tags/v$version.tar.gz
fetch vulkan-headers-$version.tar.gz 6e8445bc12c1e2702c27f4f02d1a057fb83f40cc56c6a8e4583141d4eaad90d4 \
    $khronos/Vulkan-Headers/archive/refs/tags/v$version.tar.gz
unpack vulkan-loader-$version.tar.gz src
unpack vulkan-headers-$version.tar.gz headers
cmake -S headers -B headers-build -G Ninja -DCMAKE_INSTALL_PREFIX="$work/include-root" >/dev/null
cmake --install headers-build >/dev/null

# MinGW has no winres.h, and windres starts the compiler under its short name.
mkdir -p bin include provider
echo '#include <windows.h>' >include/winres.h
for arch in x86_64 i686; do
    ln -sf "$(command -v $arch-w64-mingw32-gcc-posix)" bin/$arch-w64-mingw32-gcc
done
export PATH=$work/bin:$PATH

compile() { # ARCH OUTPUT GAS [FLAG...]
    cmake -S src -B "build-$1" -G Ninja -DCMAKE_BUILD_TYPE=Release -DBUILD_TESTS=OFF \
        -DCMAKE_SYSTEM_NAME=Windows -DCMAKE_SYSTEM_PROCESSOR="$1" -DUSE_GAS="$3" \
        -DCMAKE_C_COMPILER="$1-w64-mingw32-gcc-posix" \
        -DCMAKE_RC_COMPILER="$1-w64-mingw32-windres" -DCMAKE_RC_FLAGS="-I $work/include" \
        -DCMAKE_C_FLAGS="${*:4}" -DCMAKE_SHARED_LINKER_FLAGS="-static -static-libgcc -s" \
        -DVULKAN_HEADERS_INSTALL_DIR="$work/include-root"
    ninja -C "build-$1" -j "${JOBS:-8}"
    cp "build-$1/loader/vulkan-1.dll" "provider/$2"
}
compile x86_64 vulkan-1.dll ON
# The assembly of the loader does not know the names of 32-bit Windows. It only
# forwards functions of extensions that are newer than the loader.
compile i686 vulkan-1_32.dll OFF -march=i686 -msse2 -mfpmath=sse -mstackrealign
cp src/LICENSE.txt provider/vulkan-loader.txt
