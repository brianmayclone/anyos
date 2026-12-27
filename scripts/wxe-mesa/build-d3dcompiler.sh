#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-d3dcompiler.sh WORKDIR : the shader compiler of Direct3D for Windows programs.
#   provider/d3dcompiler_47.dll    vkd3d, HLSL to the byte code of Direct3D, PE32+
#   provider/d3dcompiler_47_32.dll the same for PE32
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
cache=${ANYOS_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/anyos}/wxe-d3dcompiler
jobs=${JOBS:-8}
mkdir -p "$1" "$cache"
cd "$1"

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
fetch vkd3d-2.2.tar.xz 6f8cdbfc52e36eb74ab6aff42b1e958c3d9af912ab8f23d16d63711f2bab051b \
    https://dl.winehq.org/vkd3d/source/vkd3d-2.2.tar.xz
fetch spirv-headers-f88a2d76.tar.gz 028424e4934f2ed8567319939e79d0a87e529ac7c504501b8b406f98598bdadd \
    https://github.com/KhronosGroup/SPIRV-Headers/archive/f88a2d766840fc825af1fc065977953ba1fa4a91.tar.gz
fetch vulkan-headers-ee2ec5fd.tar.gz df7a152381a7fdaf98e36de7716b8d6d6ead776764bc76d1a1aef9049d1bca89 \
    https://github.com/KhronosGroup/Vulkan-Headers/archive/ee2ec5fd83dafce291024683b50dc89219333076.tar.gz
unpack vkd3d-2.2.tar.xz src
unpack spirv-headers-f88a2d76.tar.gz spirv
unpack vulkan-headers-ee2ec5fd.tar.gz vulkan
# d3dcompiler.def alone says what is visible. Everything else falls away.
sed -i 's/__declspec(dll\(im\|ex\)port)//' src/include/vkd3d_types.h

# Only the compiler and the functions around it are needed. The rest of vkd3d is
# Direct3D 12, so its own build with all its requirements is left out.
shader=src/libs/vkd3d-shader
mkdir -p generated provider
perl "$shader/make_spirv" src/include/private/spirv.core.grammar.json >generated/spirv_grammar.h
echo '#define VKD3D_VCS_ID ""' >generated/vkd3d_version.h
cat >generated/config.h <<'EOF'
#define PACKAGE_NAME "vkd3d"
#define PACKAGE_VERSION "2.2"
#define PACKAGE_STRING "vkd3d 2.2"
#define HAVE_BUILTIN_ADD_OVERFLOW 1
#define HAVE_BUILTIN_CLZ 1
#define HAVE_BUILTIN_CTZ 1
#define HAVE_BUILTIN_POPCOUNT 1
#define HAVE_ATOMIC_EXCHANGE_N 1
#define HAVE_SYNC_ADD_AND_FETCH 1
#define HAVE_SYNC_BOOL_COMPARE_AND_SWAP 1
#define HAVE__STRTOD_L 1
#define HAVE_SPIRV_UNIFIED1_SPIRV_H 1
#define HAVE_SPIRV_UNIFIED1_GLSL_STD_450_H 1
#define HAVE_VULKAN_VULKAN_H 1
EOF
for name in hlsl preproc; do
    bison -Wno-other -d -o "generated/$name.tab.c" "$shader/$name.y"
    flex -o "generated/$name.yy.c" "$shader/$name.l"
done

# vkd3d-utils also has functions of Direct3D 12. Nobody can reach them here, but the
# linker wants to know what they call.
for name in create_device serialize_root_signature serialize_versioned_root_signature \
    create_root_signature_deserializer create_versioned_root_signature_deserializer set_log_callback; do
    echo "int vkd3d_$name(void) { return (int)0x80004001; }"
done >generated/direct3d12.c

compile() { # TARGET OUTPUT
    local gcc=$1-w64-mingw32-gcc-posix objects=objects-$1 source
    mkdir -p "$objects"
    for source in "$shader"/*.c generated/*.c src/libs/vkd3d-common/*.c src/libs/vkd3d-utils/*.c "$here/d3dcompiler.c"; do
        echo "$source"
    done | xargs -P "$jobs" -I{} sh -c '"$0" -std=gnu11 -O2 -ffunction-sections -fdata-sections -w \
        -D_WIN32_WINNT=0x0a00 -DCOBJMACROS -DCONST_VTABLE -DHAVE_CONFIG_H -D__USE_MINGW_ANSI_STDIO=1 \
        -Igenerated -Isrc/include/private -Isrc/include -I'"$shader"' -Ispirv/include -Ivulkan/include \
        -c "$2" -o "$1/$(basename "$2" .c).o"' "$gcc" "$objects" {}
    "$1-w64-mingw32-windres" "$here/d3dcompiler.rc" "$objects/version.o"
    "$gcc" -shared -static -static-libgcc -s -Wl,--gc-sections,--kill-at,--enable-stdcall-fixup \
        -o "provider/$2" "$objects"/*.o "$here/d3dcompiler.def"
}
compile x86_64 d3dcompiler_47.dll
compile i686 d3dcompiler_47_32.dll
cat src/COPYING src/LICENSE >provider/vkd3d.txt
