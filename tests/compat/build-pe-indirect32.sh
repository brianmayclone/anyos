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
def kernel32 ExitProcess@4 GetModuleHandleW@4 GetProcessHeap@0 HeapAlloc@12 HeapFree@12
def gdi32 GetTextExtentPoint32W@16 GetCurrentObject@8 GetObjectW@12 SelectObject@8 CreateCompatibleDC@4 DeleteDC@4 GetPixel@12 PatBlt@24
def user32 GetDC@4 ReleaseDC@8 GetClientRect@8 MapDialogRect@8 CreateDialogIndirectParamA@20 CreateDialogIndirectParamW@20 \
    DialogBoxIndirectParamA@20 DialogBoxIndirectParamW@20 GetDlgItem@8 SendMessageW@16 \
    GetWindowTextW@12 EndDialog@8 DestroyWindow@4 IsWindow@4 IsIconic@4 IsZoomed@4 \
    RegisterClassExW@4 DefWindowProcW@16 CreateWindowExW@48 GetParent@4 GetFocus@0 SetFocus@4 GetClassNameA@12 GetClassNameW@12
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_indirect32.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/client.obj" "$work"/*.lib
