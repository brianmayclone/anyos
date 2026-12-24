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
def kernel32 ExitProcess@4 CreateFileW@28 WriteFile@20 CloseHandle@4 DeleteFileW@4 CompareStringW@24
def ole32 CoInitialize@4 CoCreateInstance@20
def winmm mmioOpenW@12 mmioClose@8 mmioRead@12 mmioSeek@12 mmioDescend@16 mmioAscend@12
def user32 CreateAcceleratorTableW@8 DestroyAcceleratorTable@4 RegisterClassW@4 CreateWindowExW@48 \
    DestroyWindow@4 DefWindowProcW@16 SendMessageW@16 SetWindowPos@28
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_setup_game32.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/client.obj" "$work"/*.lib
