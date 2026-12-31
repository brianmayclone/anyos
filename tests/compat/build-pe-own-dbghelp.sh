#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-own-dbghelp.sh DIRECTORY
# The directory gets own.exe and its dbghelp.dll, both for 32 bit.
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
names='LoadLibraryW@4 LoadLibraryA@4 LoadLibraryExW@12 GetModuleHandleW@4 GetProcAddress@8 ExitProcess@4'
source="$(dirname "$0")/windows_own_dbghelp.c"
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS $names >"$tmp/kernel32.def"
llvm-dlltool -m i386 -k -d "$tmp/kernel32.def" -l "$tmp/kernel32.lib"
mkdir -p "$1"
compile=(clang --target=i686-pc-windows-msvc -O1 -ffreestanding -fno-stack-protector -fno-builtin -fshort-wchar
    -Wall -Wextra -Werror -c "$source")
link=(lld-link /machine:x86 /safeseh:no /nodefaultlib)
"${compile[@]}" -DLIBRARY -o "$tmp/library.obj"
"${link[@]}" /dll /entry:DllMain /export:OwnHelp /out:"$1/dbghelp.dll" /implib:"$tmp/own.lib" "$tmp/library.obj"
"${compile[@]}" -o "$tmp/main.obj"
"${link[@]}" /entry:mainCRTStartup /subsystem:console /out:"$1/own.exe" "$tmp/main.obj" "$tmp/kernel32.lib"
