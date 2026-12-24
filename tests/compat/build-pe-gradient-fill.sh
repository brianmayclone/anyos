#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-gradient-fill.sh PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
imports() {
    printf '%s\n' "LIBRARY $1.dll" EXPORTS "${@:2}" >"$work/$1.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$1.def" -l "$work/$1.lib"
}
imports msimg32 GradientFill TransparentBlt
imports gdi32 GdiGradientFill GdiTransparentBlt GdiAlphaBlend CreateCompatibleDC CreateDIBSection SelectObject CreateRectRgn SelectClipRgn
imports kernel32 GetLastError ExitProcess
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_gradient_fill.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 \
    /out:"$1" "$work/test.obj" "$work/kernel32.lib" "$work/gdi32.lib" "$work/msimg32.lib"
