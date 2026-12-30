#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Build the PE32 drawing and DDE parameter probe without a Windows SDK.
set -euo pipefail
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
imports() {
    local dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
imports kernel32 ExitProcess@4
imports user32 PackDDElParam@12 UnpackDDElParam@16 ReuseDDElParam@20 FreeDDElParam@8 \
    CreateWindowExW@48 DestroyWindow@4 GetDC@4 ReleaseDC@8 FillRect@12 CreateCaret@16 \
    GetCaretPos@4 SetCaretPos@8 ShowCaret@4 HideCaret@4 DestroyCaret@0 \
    LockWindowUpdate@4 IsCharLowerW@4 TabbedTextOutW@32 GetTabbedTextExtentW@20 GrayStringW@36
imports gdi32 CreateCompatibleDC@4 CreateCompatibleBitmap@12 CreateHatchBrush@8 CreateSolidBrush@4 \
    DeleteDC@4 DeleteObject@4 SelectObject@8 GetObjectType@4 GetLayout@4 GetPixel@12 SetBkColor@8 \
    SetBoundsRect@12 GetBoundsRect@12 SetMetaFileBitsEx@8 GetMetaFileBitsEx@12 CopyMetaFileW@8 DeleteMetaFile@4
imports msimg32 TransparentBlt@44
clang --target=i686-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_drawing32.c" -o "$work/test.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /safeseh:no \
    /out:"$out" "$work/test.obj" "$work"/*.lib
