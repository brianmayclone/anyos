#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-d3d9-64.sh WORKDIR : the Direct3D 9 provider for PE32+ programs.
#   provider/d3d9_64.dll   DXVK, Direct3D 9 on the Vulkan driver of build-d3d11.sh
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
cache=${ANYOS_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/anyos}/wxe-d3d11
jobs=${JOBS:-8}
mkdir -p "$1" "$cache"
cd "$1"
work=$PWD

# The sources and their checksums are listed once, in build-d3d11.sh.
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
github=https://github.com
. <(sed -n '/^fetch \(dxvk\|vulkan-headers\|spirv-headers\|libdisplay-info\)-/,/^    /p' "$here/build-d3d11.sh")

mkdir -p bin
for tool in gcc g++; do
    ln -sf "$(command -v x86_64-w64-mingw32-$tool-posix)" "bin/x86_64-w64-mingw32-$tool"
done
export PATH=$work/bin:$PATH

unpack dxvk-2.7.1.tar.gz dxvk
patch --fuzz=0 -s -p1 -d dxvk <"$here/dxvk.patch"
unpack vulkan-headers-234c4b73.tar.gz dxvk/include/vulkan
unpack spirv-headers-8b246ff7.tar.gz dxvk/include/spirv
unpack libdisplay-info-275e6459.tar.gz dxvk/subprojects/libdisplay-info
rm -rf d3d9
meson setup d3d9 dxvk --cross-file="$here/mingw64.ini" --buildtype=release \
    -Denable_d3d8=false -Denable_d3d10=false -Denable_d3d11=false -Denable_dxgi=false >/dev/null
ninja -C d3d9 -j "$jobs" src/d3d9/d3d9.dll >/dev/null

mkdir -p provider
x86_64-w64-mingw32-strip -o provider/d3d9_64.dll d3d9/src/d3d9/d3d9.dll
cp dxvk/LICENSE provider/dxvk.txt
