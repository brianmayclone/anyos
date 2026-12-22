#!/bin/sh
# SPDX-License-Identifier: MIT
# Run the resulting PE32 console probe in WXE. Expect exit 0.
set -eu
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 >"$work/kernel32.def"
printf '%s\n' 'LIBRARY gdi32.dll' EXPORTS CreateCompatibleDC@4 DeleteDC@4 DeleteObject@4 \
    CreateCompatibleBitmap@12 SelectObject@8 GetPixel@12 PatBlt@24 SetMapMode@8 SetWindowOrgEx@16 SetViewportOrgEx@16 GetWindowOrgEx@8 \
    GetStockObject@4 GetCurrentObject@8 SaveDC@4 RestoreDC@8 >"$work/gdi32.def"
for dll in kernel32 gdi32; do
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_origin32.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/client.obj" "$work/kernel32.lib" "$work/gdi32.lib"
