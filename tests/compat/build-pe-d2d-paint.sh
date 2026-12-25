#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess >"$work/kernel32.def"
printf '%s\n' 'LIBRARY d3d11.dll' EXPORTS D3D11CreateDevice >"$work/d3d11.def"
printf '%s\n' 'LIBRARY d2d1.dll' EXPORTS D2D1CreateFactory >"$work/d2d1.def"
for dll in kernel32 d3d11 d2d1; do
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_d2d_paint.c" -o "$work/paint.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$1" "$work/paint.obj" "$work/kernel32.lib" "$work/d3d11.lib" "$work/d2d1.lib"
