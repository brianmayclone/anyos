#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-own-dbghelp.sh DIRECTORY [32|64]
# The directory gets own.exe, which loads the library while it runs,
# imports.exe, which imports it, and their dbghelp.dll. 32 bit by default.
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
names='LoadLibraryW@4 LoadLibraryA@4 LoadLibraryExW@12 GetModuleHandleW@4 GetProcAddress@8 ExitProcess@4'
case ${2:-32} in
  32) target=i686 machine=x86 tool=(-m i386 -k) safe=(/safeseh:no) ;;
  64) target=x86_64 machine=x64 tool=(-m i386:x86-64) safe=() names=$(sed 's/@[0-9]*//g' <<<"$names") ;;
  *) echo "32 or 64" >&2; exit 2 ;;
esac
source="$(dirname "$0")/windows_own_dbghelp.c"
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS $names >"$tmp/kernel32.def"
llvm-dlltool "${tool[@]}" -d "$tmp/kernel32.def" -l "$tmp/kernel32.lib"
mkdir -p "$1"
compile=(clang "--target=$target-pc-windows-msvc" -O1 -ffreestanding -fno-stack-protector -fno-builtin -fshort-wchar
    -Wall -Wextra -Werror -c "$source")
link=(lld-link "/machine:$machine" "${safe[@]}" /nodefaultlib)
"${compile[@]}" -DLIBRARY -o "$tmp/library.obj"
"${link[@]}" /dll /entry:DllMain /export:OwnHelp /out:"$1/dbghelp.dll" /implib:"$tmp/own.lib" "$tmp/library.obj"
"${compile[@]}" -o "$tmp/main.obj"
"${link[@]}" /entry:mainCRTStartup /subsystem:console /out:"$1/own.exe" "$tmp/main.obj" "$tmp/kernel32.lib"
"${compile[@]}" -DIMPORTS -o "$tmp/imports.obj"
"${link[@]}" /entry:mainCRTStartup /subsystem:console /out:"$1/imports.exe" "$tmp/imports.obj" "$tmp/kernel32.lib" "$tmp/own.lib"
