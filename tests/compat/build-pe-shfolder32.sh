#!/bin/sh
# SPDX-License-Identifier: MIT
# Run folder32.exe on a WXE guest. Exit 0 means both entry points work.
set -eu
out=$1
mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 LoadLibraryA@4 GetProcAddress@8 \
    FreeLibrary@4 >"$work/kernel32.def"
printf '%s\n' 'LIBRARY shfolder.dll' EXPORTS SHGetFolderPathW@20 >"$work/shfolder.def"
for dll in kernel32 shfolder; do
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_shfolder32.c" -o "$work/probe.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out/folder32.exe" \
    "$work/probe.obj" "$work/kernel32.lib" "$work/shfolder.lib"
llvm-readobj --coff-imports "$out/folder32.exe" | awk '
    $1 == "Name:" { sh = (tolower($2) == "shfolder.dll") }
    $1 == "Symbol:" && $2 == "SHGetFolderPathW" { wide = sh }
    $1 == "Symbol:" && $2 == "SHGetFolderPathA" { ansi = 1 }
    END { exit !(wide && !ansi) }'
