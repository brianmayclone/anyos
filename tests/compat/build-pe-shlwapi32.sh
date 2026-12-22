#!/bin/sh
# SPDX-License-Identifier: MIT
set -eu
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 LoadLibraryA@4 GetProcAddress@8 \
    FreeLibrary@4 FindResourceW@12 SizeofResource@8 >"$work/kernel32.def"
cat >"$work/shlwapi.def" <<'DEF'
LIBRARY shlwapi.dll
EXPORTS
CharLowerWrapW@4 @38 NONAME
CompareStringWrapW@24 @45 NONAME
CreateFileWrapW@28 @52 NONAME
FindResourceWrapW@12 @66 NONAME
OutputDebugStringWrapW@4 @115 NONAME
wvsprintfWrapW@12 @150 NONAME
DEF
for dll in kernel32 shlwapi; do
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
done
printf '%s\n' '101 RCDATA { 0x1234, 0x5678 }' >"$work/probe.rc"
llvm-rc /fo "$work/probe.res" "$work/probe.rc"
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_shlwapi32.c" -o "$work/probe.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" \
    "$work/probe.obj" "$work/probe.res" "$work/kernel32.lib" "$work/shlwapi.lib"
ordinals=$(llvm-readobj --coff-imports "$out" | awk '
    $1 == "Name:" { sh = (tolower($2) == "shlwapi.dll") }
    sh && $1 == "Symbol:" { print $2 }
' | tr -d '()' | sort -n | paste -sd ' ' -)
test "$ordinals" = "38 45 52 66 115 150"
