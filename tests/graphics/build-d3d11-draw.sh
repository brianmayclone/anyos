#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-d3d11-draw.sh OUTPUT.exe
# Needs the x86-64 MinGW compiler and vkd3d-compiler.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
for stage in vs:vertex ps:pixel; do
    name=${stage#*:}
    vkd3d-compiler -x hlsl -b dxbc-tpf -p "${stage%%:*}_4_0" -e "$name" -o "$work/$name" "$here/windows_d3d11_draw.hlsl"
    echo "static const unsigned char ${name}_code[] = {$(od -An -v -tu1 "$work/$name" | tr -s ' ' ',' | sed 's/^,//;s/$/,/')};"
done >"$work/windows_d3d11_draw.h"
x86_64-w64-mingw32-gcc-posix -Os -Wall -Wextra -Werror -ffreestanding -fno-builtin -mno-stack-arg-probe -nostdlib -I"$work" \
    "$here/windows_d3d11_draw.c" -Wl,-e,mainCRTStartup -lkernel32 -luser32 -lgdi32 -o "$1"
