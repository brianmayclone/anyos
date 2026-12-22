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
def kernel32 ExitProcess@4 CreateThread@24 WaitForSingleObject@8 GetExitCodeThread@8 CloseHandle@4 GetTickCount@0
def user32 RegisterClassExA@4 RegisterClassExW@4 CreateWindowExA@48 CreateWindowExW@48 \
    DestroyWindow@4 DefWindowProcA@16 DefWindowProcW@16 GetWindowTextA@12 GetWindowTextLengthA@4 \
    GetDlgItemTextA@16 SetDlgItemTextA@12 GetWindowTextW@12 IsWindowUnicode@4 PeekMessageW@20
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_dialogtext32.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/client.obj" "$work"/*.lib
