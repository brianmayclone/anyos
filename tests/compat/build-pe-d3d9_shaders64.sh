#!/bin/sh
# SPDX-License-Identifier: MIT
# Build the 64-bit probe for Direct3D 9 with shaders. It needs a graphics card and the
# provider from the image, see docs/wxe/directx.md. Expect exit 0.
set -eu
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
def() {
    dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
}
def kernel32 ExitProcess GetModuleHandleW
def d3d9 Direct3DCreate9
def user32 RegisterClassExW DefWindowProcW CreateWindowExW
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fshort-wchar -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_d3d9_shaders64.c" -o "$work/client.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/client.obj" "$work"/*.lib
