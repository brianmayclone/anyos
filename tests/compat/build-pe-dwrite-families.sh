#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-dwrite-families.sh OUT32 OUT64. MINGW_INCLUDE is the folder of windows.h.
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY KERNEL32.dll' EXPORTS ExitProcess@4 lstrcmpW@8 >"$tmp/kernel32.def"
printf '%s\n' 'LIBRARY DWRITE.dll' EXPORTS DWriteCreateFactory@12 >"$tmp/dwrite.def"
for target in i686 x86_64; do
    arch=i386 output=$1 flags=(/safeseh:no /entry:start)
    if [[ $target == x86_64 ]]; then
        arch=i386:x86-64 output=$2 flags=(/entry:start)
        printf '%s\n' 'LIBRARY GDI32.dll' EXPORTS CreateCompatibleDC CreateFontIndirectW SelectObject GetFontData \
            EnumFontFamiliesExW EnumFontFamiliesW GetTextFaceW GetOutlineTextMetricsW GetGlyphIndicesW GetFontUnicodeRanges DeleteDC DeleteObject >"$tmp/gdi32.def"
        printf '%s\n' 'LIBRARY USP10.dll' EXPORTS ScriptGetCMap ScriptShape ScriptPlace ScriptFreeCache >"$tmp/usp10.def"
        sed -i -E 's/@[0-9]+$//' "$tmp"/*.def
    fi
    for def in "$tmp"/*.def; do llvm-dlltool -m "$arch" -k -d "$def" -l "${def%.def}.lib"; done
    clang --target="$target-w64-windows-gnu" -isystem "${MINGW_INCLUDE:-/usr/share/mingw-w64/include}" -Os -ffreestanding -fno-builtin \
        -fno-stack-protector -mno-stack-arg-probe -Wall -Wextra -Werror -c "$(dirname "$0")/windows_dwrite_families.c" -o "$tmp/test.obj"
    lld-link /nodefaultlib /subsystem:console "${flags[@]}" /out:"$output" "$tmp/test.obj" "$tmp"/*.lib
done
