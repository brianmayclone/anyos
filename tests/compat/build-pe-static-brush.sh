#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-static-brush.sh OUT64
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
imports() {
    local dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$tmp/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$tmp/$dll.def" -l "$tmp/$dll.lib"
}
imports kernel32 ExitProcess GetModuleHandleW
imports user32 RegisterClassW GetClassInfoW CallWindowProcW DefWindowProcW CreateWindowExW ShowWindow UpdateWindow BeginPaint EndPaint \
    FillRect GetMessageW DispatchMessageW SetTimer
imports gdi32 CreateSolidBrush GetStockObject SetBkMode SetTextColor
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -mno-stack-arg-probe \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_static_brush.c" -o "$tmp/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:windows /out:"$1" "$tmp/test.obj" "$tmp"/*.lib
