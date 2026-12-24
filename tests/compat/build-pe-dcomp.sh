#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
# build-pe-dcomp.sh [OUTPUT.exe [2|backdrop]] : the first or the second
# generation, or a composition tree behind transparent content
out=${1:-dcomp64.exe}
name=windows_dcomp${2:-}
[[ ${2:-} == backdrop ]] && name=windows_backdrop
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() {
    local dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
library kernel32 ExitProcess Sleep CreateThread
library user32 RegisterClassExW CreateWindowExW DefWindowProcW PeekMessageW DispatchMessageW DestroyWindow \
    GetDesktopWindow GetDC ReleaseDC FillRect SetWindowPos SetLayeredWindowAttributes
library combase RoInitialize RoActivateInstance
library gdi32 GetPixel CreateSolidBrush
library dxgi CreateDXGIFactory1
library d3d11 D3D11CreateDevice
library dcomp DCompositionCreateDevice DCompositionCreateDevice3
clang --target=x86_64-pc-windows-msvc -std=gnu11 -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -Wno-deprecated-non-prototype -Wno-strict-prototypes \
    -c "$(dirname "$0")/$name.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" "$work/test.obj" "$work"/*.lib
