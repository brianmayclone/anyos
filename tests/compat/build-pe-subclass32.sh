#!/bin/sh
# SPDX-License-Identifier: MIT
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
def kernel32 ExitProcess@4 CreateThread@24 WaitForSingleObject@8 GetExitCodeThread@8 \
    CloseHandle@4 GetCurrentThreadId@0 GetTickCount@0
def user32 RegisterClassExA@4 CreateWindowExA@48 DestroyWindow@4 DefWindowProcA@16 \
    SetWindowLongA@12 GetWindowLongA@8 CallWindowProcA@20 PeekMessageW@20 \
    InvalidateRect@12 UpdateWindow@4 BeginPaint@8 EndPaint@8
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_subclass32.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/client.obj" "$work"/*.lib
