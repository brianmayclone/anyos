#!/bin/sh
# SPDX-License-Identifier: MIT
# Run the resulting PE32 console probe in WXE. Expect exit 0.
# Checks the built-in device. Run with WXE_D3D9_PROVIDER=builtin.
set -eu
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
def() {
    dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
def kernel32 ExitProcess@4 GetModuleHandleW@4
def d3d9 Direct3DCreate9@4
def user32 RegisterClassExW@4 DefWindowProcW@16 CreateWindowExW@48 DestroyWindow@4
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_d3d9_texture32.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/client.obj" "$work"/*.lib
