#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-erase.sh OUTPUT64 [OUTPUT32]
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
declare -A names=(
    [kernel32]='ExitProcess@4 GetModuleHandleW@4 Sleep@4'
    [msimg32]='AlphaBlend@44'
    [gdi32]='CreateCompatibleDC@4 CreateDIBSection@24 DeleteDC@4 CreateSolidBrush@4 GetPixel@12 SetPixel@16 SetPixelV@16 PatBlt@24 BitBlt@36 StretchBlt@44 StretchDIBits@52 SaveDC@4 RestoreDC@8
        CreatePen@12 SelectObject@8 DeleteObject@4 MoveToEx@16 LineTo@12 GetCurrentPositionEx@8 SetBkMode@8 Rectangle@20
        Polygon@12 Polyline@12 ExtFloodFill@20 IntersectClipRect@20 ExcludeClipRect@20 PtVisible@12 RectVisible@8'
    [user32]='RegisterClassExW@4 CreateWindowExW@48 CreateDialogIndirectParamW@20 DefWindowProcW@16 SendMessageW@16 UpdateWindow@4
        PeekMessageW@20 DispatchMessageW@4 GetUpdateRect@12 DrawFocusRect@8 InvertRect@8
        InvalidateRect@12 BeginPaint@8 EndPaint@8 GetDC@4 ReleaseDC@8 DestroyWindow@4 FillRect@12 FrameRect@12 SetWindowLongW@12 CallWindowProcW@20'
)
build() { # OUTPUT target machine link
    for dll in "${!names[@]}"; do
        list=${names[$dll]}
        if [[ $4 == x64 ]]; then list=$(sed 's/@[0-9]*//g' <<<"$list"); fi
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS $list >"$work/$dll.def"
        llvm-dlltool -m "$3" -k -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$2-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -mno-stack-arg-probe -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_erase.c" -o "$work/test.obj"
    lld-link /machine:"$4" /safeseh:no /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" "$work/test.obj" "$work"/*.lib
}
build "${1:-erase64.exe}" x86_64 i386:x86-64 x64
if [[ -n ${2:-} ]]; then build "$2" i686 i386 x86; fi
