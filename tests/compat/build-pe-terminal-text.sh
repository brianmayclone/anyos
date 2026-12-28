#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-terminal-text.sh PE32+.exe
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
declare -A names=(
    [kernel32]='CreateFileW CloseHandle GetLastError ExitProcess GetCommState SetCommBreak WaitNamedPipeA'
    [gdi32]='CreateCompatibleDC CreateCompatibleBitmap CreatePalette SelectObject CreateFontA GetCharWidthA GetCharABCWidthsFloatA
        GetTextExtentExPointA GetTextExtentPoint32A GetCharacterPlacementW GetGlyphIndicesW SetPaletteEntries GetPaletteEntries
        GetGlyphOutlineW GetCharWidthI GetCharABCWidthsI GetTextExtentPointI UpdateColors'
)
for dll in "${!names[@]}"; do
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS ${names[$dll]} >"$tmp/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$tmp/$dll.def" -l "$tmp/$dll.lib"
done
clang --target=x86_64-pc-windows-msvc -O1 -ffreestanding -fno-stack-protector -fno-builtin -fshort-wchar -mno-stack-arg-probe \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_terminal_text.c" -o "$tmp/main.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" "$tmp/main.obj" "$tmp"/*.lib
