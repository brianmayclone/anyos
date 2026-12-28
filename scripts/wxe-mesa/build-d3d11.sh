#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-d3d11.sh WORKDIR : the Direct3D 11 provider for PE32+ programs.
#   provider/wxe-d3d11.dll   DXVK, Direct3D 11 on Vulkan
#   provider/wxe-vulkan.dll  lavapipe, Mesa's Vulkan on the processor
#   provider/wxe-vulkan-card.dll  Venus, the Vulkan interface of anyOS, only with a card
# lavapipe compiles shaders with LLVM, which is linked in. A finished LLVM
# stays in ANYOS_CACHE, because it only changes with its version.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
cache=${ANYOS_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/anyos}/wxe-d3d11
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
unpack() { # NAME DIRECTORY [MEMBER...]
    rm -rf "$2" && mkdir -p "$2"
    tar -xf "$cache/$1" --strip-components=1 -C "$2" "${@:3}"
}
github=https://github.com
fetch llvm-project-19.1.7.src.tar.xz 82401fea7b79d0078043f7598b835284d6650a75b93e64b6f761ea7b63097501 \
    $github/llvm/llvm-project/releases/download/llvmorg-19.1.7/llvm-project-19.1.7.src.tar.xz
fetch mesa-25.0.7.tar.xz 592272df3cf01e85e7db300c449df5061092574d099da275d19e97ef0510f8a6 \
    https://archive.mesa3d.org/mesa-25.0.7.tar.xz
# The driver for the card is newer. Direct3D 12 needs maintenance6.
fetch mesa-25.1.9.tar.xz 412df33a1bb3c785ed698555a3972118a37c458e7accf6ae53f4bb87b3db454a \
    https://archive.mesa3d.org/mesa-25.1.9.tar.xz
fetch directx-headers-1.614.1.tar.gz 344eb454c979ea68d8255d82c818bf7daf01f5109d26ac104f9911d18fae3b21 \
    $github/microsoft/DirectX-Headers/archive/refs/tags/v1.614.1.tar.gz
fetch dxvk-2.7.1.tar.gz 4966be884da4a1ded7e38ee018caef5626bd06bbd0853715084b1a1644aaaf02 \
    $github/doitsujin/dxvk/archive/refs/tags/v2.7.1.tar.gz
fetch vulkan-headers-234c4b73.tar.gz b5dc57fc79fade0a2bc563bdbacf4f0902d0144c5ba85e9e162ab2995f9ac2ea \
    $github/KhronosGroup/Vulkan-Headers/archive/234c4b7370a8ea3239a214c9e871e4b17c89f4ab.tar.gz
fetch spirv-headers-8b246ff7.tar.gz cfeed5f9a97d12a9761a26e7f5bd10fedb1a8ce92033075151ae3bc7206fc229 \
    $github/KhronosGroup/SPIRV-Headers/archive/8b246ff75c6615ba4532fe4fde20f1be090c3764.tar.gz
fetch libdisplay-info-275e6459.tar.gz c83c3e600f90a3ac98932e9259de62ad8ad3a65dd5efb1d2abcb1e4d1c8f494a \
    $github/doitsujin/libdisplay-info/archive/275e6459c7ab1ddd4b125f28d0440716e4888078.tar.gz

# windres starts the compiler under its short name, which a system with only
# the -posix variant lacks.
mkdir -p bin
for tool in gcc g++; do
    ln -sf "$(command -v x86_64-w64-mingw32-$tool-posix)" "bin/x86_64-w64-mingw32-$tool"
done
export PATH=$work/bin:$PATH

llvm=$cache/llvm-19.1.7-$({ sed -n '/^build_llvm/,/^}/p' "$here/build-d3d11.sh"; cat "$here/llvm-config.sh"
    x86_64-w64-mingw32-g++-posix -dumpfullversion; } | sha256sum | cut -c1-16)
build_llvm() { # PREFIX
    local flags=() option
    unpack llvm-project-19.1.7.src.tar.xz llvm-src llvm-project-19.1.7.src/{llvm,cmake,third-party}
    for option in ENABLE_{ZLIB,ZSTD,LIBXML2,LIBEDIT,RTTI,ASSERTIONS} BUILD_{TOOLS,UTILS} \
        INCLUDE_{TESTS,EXAMPLES,BENCHMARKS,DOCS}; do
        flags+=("-DLLVM_$option=OFF")
    done
    cmake -S llvm-src/llvm -B llvm-build -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_SYSTEM_NAME=Windows \
        -DCMAKE_C_COMPILER=x86_64-w64-mingw32-gcc-posix -DCMAKE_CXX_COMPILER=x86_64-w64-mingw32-g++-posix \
        -DCMAKE_RC_COMPILER=x86_64-w64-mingw32-windres -DCMAKE_INSTALL_PREFIX="$1" \
        -DLLVM_TARGETS_TO_BUILD=X86 -DLLVM_TARGET_ARCH=X86_64 \
        -DLLVM_HOST_TRIPLE=x86_64-w64-windows-gnu -DLLVM_DEFAULT_TARGET_TRIPLE=x86_64-w64-windows-gnu \
        -DCMAKE_C_FLAGS='-ffunction-sections -fdata-sections' \
        -DCMAKE_CXX_FLAGS='-ffunction-sections -fdata-sections' \
        '-DCROSS_TOOLCHAIN_FLAGS_NATIVE=-DCMAKE_C_COMPILER=cc;-DCMAKE_CXX_COMPILER=c++' "${flags[@]}" >/dev/null
    ninja -C llvm-build -j "$jobs" llvm-libraries >/dev/null
    ninja -C llvm-build install-llvm-libraries install-llvm-headers >/dev/null
    mkdir -p "$1/bin"
    install -m 755 "$here/llvm-config.sh" "$1/bin/llvm-config"
    cp llvm-src/llvm/LICENSE.TXT "$1/"
    rm -rf llvm-src llvm-build
}
if [[ ! -e $llvm/LICENSE.TXT ]]; then
    part=$(mktemp -d "$llvm.XXXXXXXX")
    trap 'rm -rf "$part"' EXIT
    build_llvm "$part"
    mv -T "$part" "$llvm" 2>/dev/null || [[ -e $llvm/LICENSE.TXT ]]
fi

unpack mesa-25.0.7.tar.xz mesa
patch --fuzz=0 -s -p1 -d mesa <"$here/lavapipe.patch"
cp "$here/disk_cache_windows.c" mesa/src/util/
unpack directx-headers-1.614.1.tar.gz directx
cp -R directx/include/{directx,dxguids} mesa/include/
sed "/^windres=/a llvm-config='$llvm/bin/llvm-config'" "$here/mingw64.ini" >lavapipe.ini
off=()
for option in glx egl gles1 gles2 shared-glapi zlib zstd expat xmlconfig shared-llvm; do off+=("-D$option=disabled"); done
# Compiled shaders stay on the disk. They only fit the same driver, built by the
# same compiler.
build=$({ cat "$here"/{build-d3d11.sh,lavapipe.patch,disk_cache_windows.c,llvm-config.sh,mingw64.ini}
    x86_64-w64-mingw32-gcc-posix --version; } | sha256sum | cut -c1-32)
rm -rf lavapipe
meson setup lavapipe mesa -Dc_args="-DANYOS_BUILD=$build" --cross-file=lavapipe.ini --buildtype=release -Db_ndebug=true \
    -Dplatforms=windows -Dgallium-drivers=llvmpipe -Dvulkan-drivers=swrast -Dllvm=enabled -Dcpp_rtti=false \
    -Dopengl=false -Dbuild-tests=false -Dvideo-codecs= "${off[@]}" --wrap-mode=nofallback >/dev/null
ninja -C lavapipe -j "$jobs" src/gallium/targets/lavapipe/vulkan_lvp.dll >/dev/null

rm -rf venus && mkdir venus
ln -s "$cache/mesa-25.1.9.tar.xz" venus/
WXE_ARCH=x86_64 WXE_ONLY_A_CARD=1 DIRECTX_INCLUDE=$work/directx/include JOBS=$jobs bash "$here/build-venus.sh" venus >/dev/null

unpack dxvk-2.7.1.tar.gz dxvk
patch --fuzz=0 -s -p1 -d dxvk <"$here/dxvk.patch"
unpack vulkan-headers-234c4b73.tar.gz dxvk/include/vulkan
unpack spirv-headers-8b246ff7.tar.gz dxvk/include/spirv
unpack libdisplay-info-275e6459.tar.gz dxvk/subprojects/libdisplay-info
rm -rf d3d11
meson setup d3d11 dxvk --cross-file="$here/mingw64.ini" --buildtype=release \
    -Denable_d3d8=false -Denable_d3d9=false -Denable_d3d10=false >/dev/null
ninja -C d3d11 -j "$jobs" src/d3d11/d3d11.dll >/dev/null

mkdir -p provider
x86_64-w64-mingw32-strip -o provider/wxe-vulkan.dll lavapipe/src/gallium/targets/lavapipe/vulkan_lvp.dll
x86_64-w64-mingw32-strip -o provider/wxe-vulkan-card.dll venus/provider/libvulkan_virtio.dll
x86_64-w64-mingw32-strip -o provider/wxe-d3d11.dll d3d11/src/d3d11/d3d11.dll
cp dxvk/LICENSE provider/dxvk.txt
cp mesa/docs/license.rst provider/mesa.rst
cp "$llvm/LICENSE.TXT" provider/llvm.txt
