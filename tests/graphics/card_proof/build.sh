#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build.sh VULKAN_HEADERS OUTPUT_DIR: proof-d3d11.exe, proof-d3d12.exe, proof-vulkan.exe, proof-opengl.exe and proof-speed.exe, 64 bits, or 32 with such a compiler. device-parts.exe only for 64 bits.
# MINGW_CC: compiler with its options, by default x86_64-w64-mingw32-gcc-posix. GLSLANG: by default glslangValidator.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
read -ra cc <<<"${MINGW_CC:-x86_64-w64-mingw32-gcc-posix}"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$2"
for shader in cube.vert cube.frag work.vert work.frag speed.comp; do
    "${GLSLANG:-glslangValidator}" -V --target-env vulkan1.0 --vn "${shader/./_}" -o "$work/$shader.h" "$here/$shader" >/dev/null
done
flags=(-O2 -s -static -Wall -Wextra -Wno-missing-field-initializers -I "$work" -I "$1")
"${cc[@]}" "${flags[@]}" "$here/main.c" "$here/d3d11.c" -o "$2/proof-d3d11.exe" -ld3d11 -ldxgi -ld3dcompiler_47 -luser32 -lgdi32
"${cc[@]}" "${flags[@]}" "$here/main.c" "$here/d3d12.c" -o "$2/proof-d3d12.exe" -ldxgi -ld3dcompiler_47 -luser32 -lgdi32
"${cc[@]}" "${flags[@]}" "$here/main.c" "$here/vulkan.c" -o "$2/proof-vulkan.exe" -luser32 -lgdi32
"${cc[@]}" "${flags[@]}" "$here/main.c" "$here/opengl.c" -o "$2/proof-opengl.exe" -lopengl32 -luser32 -lgdi32
"${cc[@]}" "${flags[@]}" "$here/speed.c" -o "$2/proof-speed.exe"
if "${cc[@]}" -dM -E - </dev/null | grep -q __x86_64__; then
    "${cc[@]}" "${flags[@]}" -fno-strict-aliasing "$here/device_parts.c" -o "$2/device-parts.exe"
fi
