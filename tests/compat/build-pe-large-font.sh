#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
clang --target=x86_64-pc-windows-msvc -ffreestanding -fshort-wchar -fno-stack-protector -O1 \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_large_font.c" -o "$work/font.obj"
lib() {
    { echo "LIBRARY $1.dll"; echo EXPORTS; tr ' ' '\n' <<<"$2"; } >"$work/$1.def"
    lld-link /lib /machine:x64 "/def:$work/$1.def" "/out:$work/$1.lib"
}
lib kernel32 "ExitProcess"
lib user32 "CreateWindowExW DestroyWindow FillRect"
lib gdi32 "CreateCompatibleDC CreateFontW SelectObject GetStockObject CreateDIBSection GetCharWidth32W \
GetCharABCWidthsW GetTextExtentPoint32W GetTextMetricsW GetGlyphOutlineW SetTextColor SetBkMode SetMapMode \
DeleteObject GdiFlush TextOutW SetWindowExtEx SetViewportExtEx"
lld-link /nodefaultlib /entry:mainCRTStartup /subsystem:windows /timestamp:0 "/out:$1" \
    "$work/font.obj" "$work/kernel32.lib" "$work/user32.lib" "$work/gdi32.lib"
