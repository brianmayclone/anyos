#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-gdip-text.sh [OUT64 [OUT32]]
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
kernel32=(ExitProcess:4)
gdi32=(CreateCompatibleDC:4 CreateDIBSection:24 SelectObject:8 GdiFlush:0)
gdiplus=(GdiplusStartup:12 GdipCreateFontFamilyFromName:12 GdipGetGenericFontFamilySansSerif:4
    GdipDeleteFontFamily:4 GdipGetFamilyName:12 GdipGetEmHeight:12 GdipGetLineSpacing:12 GdipCreateFont:20
    GdipCreateFontFromLogfontW:12 GdipGetLogFontW:12 GdipGetFamily:8 GdipGetFontSize:8 GdipGetFontStyle:8
    GdipGetFontHeightGivenDPI:12 GdipDeleteFont:4 GdipCreateStringFormat:12 GdipStringFormatGetGenericTypographic:4
    GdipSetStringFormatAlign:8 GdipGetStringFormatAlign:8 GdipDeleteStringFormat:4 GdipMeasureString:36
    GdipDrawString:28 GdipCreateFromHDC:8 GdipDeleteGraphics:4 GdipCreateSolidFill:8
    GdipSetStringFormatMeasurableCharacterRanges:12 GdipGetStringFormatMeasurableCharacterRangeCount:8
    GdipMeasureCharacterRanges:32 GdipCreateRegion:4 GdipGetRegionBounds:12 GdipDeleteRegion:4)
build() {
    local triple=$1 machine=$2 link=$3 entry=$4 out=$5 dll item
    for dll in kernel32 gdi32 gdiplus; do
        local -n list=$dll
        {
            printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll"
            for item in "${list[@]}"; do
                if [ "$link" = x86 ]; then printf '%s@%s\n' "${item%:*}" "${item#*:}"; else printf '%s\n' "${item%:*}"; fi
            done
        } >"$work/$dll.def"
        llvm-dlltool -m "$machine" -k -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$triple" -Os -ffreestanding -fno-stack-protector -mno-stack-arg-probe -fno-builtin -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_gdip_text.c" -o "$work/test.obj"
    lld-link /machine:"$link" /nodefaultlib /safeseh:no /entry:"$entry" /subsystem:console /out:"$out" "$work/test.obj" \
        "$work/kernel32.lib" "$work/gdi32.lib" "$work/gdiplus.lib"
}
build x86_64-pc-windows-msvc i386:x86-64 x64 mainCRTStartup "${1:-gdiptext64.exe}"
build i686-pc-windows-msvc i386 x86 mainCRTStartup "${2:-gdiptext32.exe}"
