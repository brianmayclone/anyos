#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-window-calls.sh PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() { # dll names...
    local dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
}
library kernel32 ExitProcess GetLastError
library gdi32 CreateCompatibleDC DeleteDC CreateDIBSection SelectObject DeleteObject CreateHalftonePalette \
    GetPaletteEntries CreateEllipticRgn CreatePolyPolygonRgn PtInRegion GetMetaRgn BeginPath EndPath GetPath SetICMMode \
    GetColorAdjustment GetCharWidth32W GetCharWidthFloatW SetMapMode SetWindowExtEx GetWindowExtEx ScaleWindowExtEx
library user32 DrawCaption GrayStringW PrintWindow CreateWindowExW DestroyWindow RealChildWindowFromPoint CreateMenu \
    DestroyMenu GetMenuInfo DdeInitializeW
library dwmapi DwmRegisterThumbnail DwmSetIconicLivePreviewBitmap
library uxtheme SetWindowThemeAttribute BeginPanningFeedback
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
    -fshort-wchar -Wall -Wextra -Werror -c "$(dirname "$0")/windows_window_calls.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 /out:"$1" \
    "$work"/{test.obj,kernel32.lib,gdi32.lib,user32.lib,dwmapi.lib,uxtheme.lib}
