#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
out=${1:-layered64.exe}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() {
    local dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
}
library kernel32 ExitProcess GetLastError GetModuleHandleW Sleep CreateThread WaitForSingleObject GetExitCodeThread
library user32 RegisterClassExW DefWindowProcW CreateWindowExW ShowWindow DestroyWindow GetWindowRect GetClientRect FillRect GetDC ReleaseDC UpdateLayeredWindow UpdateLayeredWindowIndirect
library gdi32 CreateCompatibleDC CreateDIBSection SelectObject CreateSolidBrush DeleteObject DeleteDC
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -fno-builtin -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_layered.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:windows /out:"$out" "$work/test.obj" \
    "$work/kernel32.lib" "$work/user32.lib" "$work/gdi32.lib"
