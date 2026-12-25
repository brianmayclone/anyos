#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-d3d12.sh WORKDIR : the Direct3D 12 provider for PE32+ programs.
#   provider/d3d12.dll, provider/d3d12core.dll  vkd3d-proton, Direct3D 12 on Vulkan
# It uses wxe-vulkan.dll, which build-d3d11.sh makes.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
cache=${ANYOS_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/anyos}/wxe-d3d12
jobs=${JOBS:-8}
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
github=https://github.com
fetch vkd3d-proton-3.2-16ff748b.tar.gz 14daab9ce224b1b613e03413d2a4da6ba05fa3f564f3af2adb3d51523f31d033 \
    $github/HansKristian-Work/vkd3d-proton/archive/16ff748bd71a8662ac993fdf66f79370357608c4.tar.gz
fetch dxil-spirv-7ce4a2d2.tar.gz 94886d30708cfcd1dfd3704543a5364712d44e28d7dffccf0eaa9c1b7727a10f \
    $github/HansKristian-Work/dxil-spirv/archive/7ce4a2d2aae92fd4a078c10a59178bafa0668af0.tar.gz
fetch dxbc-spirv-ffb2ce3d.tar.gz e18c95c4784b32e447dccc3d61d731c26103ceb8850ba5911eb8f5b1b56178a4 \
    $github/doitsujin/dxbc-spirv/archive/ffb2ce3d07acbeebcc0599a6de97c6972a5cea4e.tar.gz
fetch spirv-headers-f88a2d76.tar.gz 028424e4934f2ed8567319939e79d0a87e529ac7c504501b8b406f98598bdadd \
    $github/KhronosGroup/SPIRV-Headers/archive/f88a2d766840fc825af1fc065977953ba1fa4a91.tar.gz
fetch spirv-headers-f6f78c71.tar.gz 310e2629c52ec63e37dcb01588283a685b639d4c01522bc91b282fd3b737c581 \
    $github/KhronosGroup/SPIRV-Headers/archive/f6f78c717057ac7f5f3ea021f3f962aaf9d4da7e.tar.gz
fetch vulkan-headers-ee2ec5fd.tar.gz df7a152381a7fdaf98e36de7716b8d6d6ead776764bc76d1a1aef9049d1bca89 \
    $github/KhronosGroup/Vulkan-Headers/archive/ee2ec5fd83dafce291024683b50dc89219333076.tar.gz

# windres starts the compiler under its short name, which a system with only
# the -posix variant lacks.
mkdir -p bin
for tool in gcc g++; do
    ln -sf "$(command -v x86_64-w64-mingw32-$tool-posix)" "bin/x86_64-w64-mingw32-$tool"
done
export PATH=$work/bin:$PATH

# The archives come without the submodules.
unpack vkd3d-proton-3.2-16ff748b.tar.gz src
unpack dxil-spirv-7ce4a2d2.tar.gz src/subprojects/dxil-spirv
unpack dxbc-spirv-ffb2ce3d.tar.gz src/subprojects/dxil-spirv/subprojects/dxbc-spirv
unpack spirv-headers-f88a2d76.tar.gz src/khronos/SPIRV-Headers
unpack spirv-headers-f6f78c71.tar.gz src/subprojects/dxil-spirv/third_party/spirv-headers
unpack vulkan-headers-ee2ec5fd.tar.gz src/khronos/Vulkan-Headers
patch --fuzz=0 -s -p1 -d src <"$here/vkd3d.patch"
sed "/^windres=/a widl='x86_64-w64-mingw32-widl'" "$here/mingw64.ini" >vkd3d.ini
rm -rf d3d12
# Its version comes from git, which must not find the repository around this.
export GIT_CEILING_DIRECTORIES=$work
meson setup d3d12 src --cross-file=vkd3d.ini --buildtype=release --wrap-mode=nofallback >/dev/null
ninja -C d3d12 -j "$jobs" libs/d3d12/d3d12.dll libs/d3d12core/d3d12core.dll >/dev/null

mkdir -p provider
for library in d3d12 d3d12core; do
    x86_64-w64-mingw32-strip -o "provider/$library.dll" "d3d12/libs/$library/$library.dll"
done
cp src/LICENSE provider/vkd3d-proton.txt
cp src/subprojects/dxil-spirv/LICENSE.MIT provider/dxil-spirv.txt
cp src/subprojects/dxil-spirv/subprojects/dxbc-spirv/LICENSE provider/dxbc-spirv.txt
