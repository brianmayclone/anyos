#!/bin/sh
# SPDX-License-Identifier: MIT
# Run strcmp32.exe in WXE. Exit 0 means both bounded and full comparisons passed.
set -eu
out=${1:?output directory}
mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 LoadLibraryA@4 GetProcAddress@8 \
    FreeLibrary@4 >"$work/kernel32.def"
printf '%s\n' 'LIBRARY shlwapi.dll' EXPORTS StrCmpNIW@12 StrCmpNW@12 \
    StrCmpW@8 StrCmpIW@8 >"$work/shlwapi.def"
for dll in kernel32 shlwapi; do
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_strcmp32.c" -o "$work/probe.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out/strcmp32.exe" \
    "$work/probe.obj" "$work/kernel32.lib" "$work/shlwapi.lib"
llvm-readobj --coff-imports "$out/strcmp32.exe" | awk '
    $1 == "Name:" { sh = (tolower($2) == "shlwapi.dll") }
    sh && $1 == "Symbol:" { present[$2] = 1 }
    END { exit !(present["StrCmpNIW"] && present["StrCmpNW"] && present["StrCmpW"] && present["StrCmpIW"]) }'
