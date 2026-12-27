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
def kernel32 ExitProcess@4 GetModuleHandleW@4 Sleep@4
def user32 CreateDialogParamW@20 DestroyWindow@4 GetDlgItem@8 GetClientRect@8 \
    InvalidateRect@12 UpdateWindow@4 PeekMessageW@20 DispatchMessageW@4 FillRect@12 \
    GetDC@4 ReleaseDC@8
def gdi32 CreateSolidBrush@4 DeleteObject@4 SetPixel@16 GetPixel@12
cat >"$work/dialog.rc" <<'RC'
#define SS_OWNERDRAW 13
#define SS_NOPREFIX 0x80
#define BS_OWNERDRAW 11
#define WS_DISABLED 0x08000000
101 DIALOG 0, 0, 210, 105
STYLE 0x90C80000
CAPTION "PE32 owner draw"
BEGIN
    CONTROL "First", 41, "STATIC", SS_OWNERDRAW, 10, 10, 122, 34
    CONTROL "Second", 42, "STATIC", SS_OWNERDRAW | SS_NOPREFIX | WS_DISABLED, 138, 10, 62, 34
    CONTROL "Button", 43, "BUTTON", BS_OWNERDRAW, 10, 52, 190, 22
    LTEXT "Ordinary static", 44, 10, 81, 185, 15
END
RC
llvm-rc /fo "$work/dialog.res" "$work/dialog.rc"
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_static32.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/client.obj" "$work/dialog.res" "$work"/*.lib
