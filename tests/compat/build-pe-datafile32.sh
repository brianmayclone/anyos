#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Copy both files into C:\game. data32.exe should exit 0. Exit 90 means DllMain ran.
set -euo pipefail
mkdir -p "${1:?output directory}"
out=$(cd "$1" && pwd)
src=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cd "$tmp"
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 LoadLibraryExA@12 LoadLibraryExW@12 \
    GetProcAddress@8 GetModuleHandleW@4 FindResourceW@12 SizeofResource@8 LoadResource@8 \
    LockResource@4 FreeLibrary@4 >kernel32.def
llvm-dlltool -m i386 -k -d kernel32.def -l kernel32.lib
printf '%s\n' '1 VERSIONINFO' 'FILEVERSION 7,8,9,10' 'BEGIN' 'END' >side.rc
llvm-rc /fo side.res side.rc
flags=(--target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror)
clang "${flags[@]}" -c "$src/windows_datafile32.c" -o main.obj
clang "${flags[@]}" -DSIDECAR -c "$src/windows_datafile32.c" -o side.obj
lld-link /machine:x86 /nodefaultlib /dll /entry:DllMain@12 /export:Entry=_DllMain@12 \
    /implib:side.lib /out:"$out/side32.dll" side.obj side.res kernel32.lib
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out/data32.exe" main.obj kernel32.lib
