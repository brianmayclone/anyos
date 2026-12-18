#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
source_dir=$(dirname "$0")
imports() {
    local dll=$1
    shift
    printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll" > "$tmp/$dll.def"
    printf ' %s\n' "$@" >> "$tmp/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$tmp/$dll.def" -l "$tmp/$dll.lib"
}
imports kernel32 ExitProcess GetModuleHandleW GetStdHandle WriteFile Sleep
imports user32 RegisterClassExW CreateWindowExW DefWindowProcW DestroyWindow ShowWindow \
    GetDC ReleaseDC GetDpiForWindow SetProcessDPIAware FillRect DrawTextW \
    SendMessageW PeekMessageW DispatchMessageW GetWindowTextW SetWindowTextW GetFocus
imports gdi32 CreateSolidBrush DeleteObject CreateFontW SelectObject SetBkMode \
    SetTextColor TextOutW GetTextExtentPoint32W GetTextMetricsW GetDeviceCaps
clang --target=x86_64-pc-windows-msvc -ffreestanding -fno-stack-protector -Wall -Werror \
    -c "$source_dir/windows_visual.c" -o "$tmp/visual.obj"
lld-link /entry:mainCRTStartup /subsystem:console /nodefaultlib /out:"${1:-visual.exe}" \
    "$tmp/visual.obj" "$tmp/"*.lib
