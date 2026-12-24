#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
out=${1:-erase64.exe}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() {
    local dll=$1
    shift
    printf '%s\n' "LIBRARY $dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
library kernel32.dll ExitProcess GetModuleHandleW
library gdi32.dll CreateSolidBrush GetPixel
library user32.dll RegisterClassExW CreateWindowExW CreateDialogIndirectParamW DefWindowProcW SendMessageW UpdateWindow \
    InvalidateRect BeginPaint EndPaint GetDC ReleaseDC DestroyWindow FillRect
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -mno-stack-arg-probe -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_erase.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" "$work/test.obj" \
    "$work/kernel32.dll.lib" "$work/gdi32.dll.lib" "$work/user32.dll.lib"
