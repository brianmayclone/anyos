#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
out=${1:-dcomp64.exe}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() {
    local dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
library kernel32 ExitProcess Sleep
library user32 RegisterClassExW CreateWindowExW DefWindowProcW PeekMessageW DispatchMessageW DestroyWindow \
    GetDesktopWindow GetDC ReleaseDC FillRect
library gdi32 GetPixel CreateSolidBrush
library dxgi CreateDXGIFactory1
library d3d11 D3D11CreateDevice
library dcomp DCompositionCreateDevice
clang --target=x86_64-pc-windows-msvc -std=gnu11 -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -Wno-deprecated-non-prototype -Wno-strict-prototypes \
    -c "$(dirname "$0")/windows_dcomp.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" "$work/test.obj" "$work"/*.lib
