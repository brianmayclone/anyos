#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS Sleep@4 GetModuleHandleA@4 CreateFileW@28 WriteFile@20 \
    CloseHandle@4 DeleteFileW@4 ExitProcess@4 >"$work/kernel32.def"
printf '%s\n' 'LIBRARY user32.dll' EXPORTS SendMessageW@16 GetDlgItem@8 LoadImageW@24 DestroyIcon@4 GetSysColor@4 \
    EndDialog@8 DialogBoxParamW@20 >"$work/user32.def"
printf '%s\n' 'LIBRARY gdi32.dll' EXPORTS GetObjectW@12 DeleteObject@4 \
    CreateCompatibleDC@4 SelectObject@8 GetPixel@12 DeleteDC@4 >"$work/gdi32.def"
for dll in kernel32 user32 gdi32; do
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
done
cat >"$work/dialog.rc" <<'RC'
101 DIALOG 0, 0, 174, 62
STYLE 0x90C80000
CAPTION "Bitmap"
BEGIN
    CONTROL 303, 1000, "Static", 0x5000004E, 10, 6, 120, 48
    CONTROL "", 1001, "Static", 0x50000043, 136, 6, 32, 32
END
303 2
BEGIN
    40L, 1L, 1L, 1, 24, 0L, 4L, 0L, 0L, 0L, 0L, 0x00123456L
END
RC
(cd "$work" && llvm-rc /fo dialog.res dialog.rc)
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_bitmap32.c" -o "$work/bitmap.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/bitmap.obj" "$work/dialog.res" "$work"/*.lib
